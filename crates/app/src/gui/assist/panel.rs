//! The Assist page of the column at the right.

use super::examples::examples;
use super::review::{self, MOST_PENDING, PENDING};
use super::{BUSY, Source, beside, codex, problem, says, unfinished};
use crate::gui::controls::{combo, text_area, tiny};
use crate::gui::dialogs;
use crate::gui::editor::Editor;
use crate::gui::icons::Icon;
use crate::gui::jobs::Files;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line, tip};
use egui::{Align2, Key, Label, Modifiers, Rect, RichText, Sense, Ui, pos2, vec2};
use strata_assist::codex::reference;
use strata_assist::{plan_file, planner, read};
use strata_core::block::title;
use strata_core::parts::source_part;
use strata_core::{Result, Tag, dims, fail};

const PROVIDERS: [&str; 2] = ["Codex", "Offline commands"];
const CODEX: usize = 0;
const OFFLINE: usize = 1;
/// Settings name them, so that their order can change.
const PROVIDER: &str = "assist/provider";
const NAMES: [&str; 2] = ["codex", "offline"];
const MOST_IMAGE: u64 = 128 * 1024 * 1024;

/// A picture that shows what is wanted.
pub struct Reference {
    /// As PNG, without anything the file says about itself.
    pub image: Vec<u8>,
    /// Its main materials.
    pub palette: Vec<String>,
}
#[derive(Default)]
pub struct Panel {
    prompt: String,
    /// The page was asked for just now.
    pub opened: bool,
    /// The prompt takes the keyboard.
    pub focus: bool,
    /// The last message, and whether it is about a problem.
    pub status: Option<(String, bool)>,
    pub reference: Option<Reference>,
    planning: bool,
}
impl Panel {
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}
fn provider(ed: &Editor) -> usize {
    if ed.settings.text(PROVIDER) == Some(NAMES[CODEX]) { CODEX } else { OFFLINE }
}
/// Codex has to know who asks before it can be asked.
fn needs_account(ed: &Editor) -> bool {
    provider(ed) == CODEX && ed.assist.codex.account.is_none()
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    if std::mem::take(&mut ed.assist.panel.opened) {
        // The keys go straight to a proposal that waits. A click only wants to see the page.
        if ed.assist.link.ready && !ui.input(|i| i.pointer.any_released()) {
            super::review_agent(ed);
        } else {
            ed.assist.panel.focus = true;
        }
    }
    let area = egui::ScrollArea::vertical().id_salt("assist").auto_shrink(false);
    area.show(ui, |ui| {
        let margin = egui::Margin { left: 15, right: 15, top: 9, bottom: 14 };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| content(ed, ui));
    });
}
fn content(ed: &mut Editor, ui: &mut Ui) {
    let width = ui.available_width();
    let notes =
        Button { text: "Project notes", name: "assistMemory", kind: Kind::Boxed, ..Button::default() };
    let (_, rect) = ui.allocate_space(vec2(width, HEIGHT));
    let left = rect.max.x - notes.width(ui) - 20.0;
    let at = rect.left_center();
    line(ui, at, Align2::LEFT_CENTER, "Strata Assist", font(15.0, 650), theme::BRIGHT, left - at.x);
    if notes.show(ui, Rect::from_min_max(pos2(left, rect.min.y), rect.max)).clicked() {
        super::notes::open(ed);
    }
    // One line, whatever is selected, so that nothing below it moves.
    let (name, size) = scope(ed);
    let (_, row) = ui.allocate_space(vec2(width, 16.0));
    let text = |text: &str, x: f32, room: f32| {
        let at = pos2(x, row.center().y);
        line(ui, at, Align2::LEFT_CENTER, text, font(12.0, 400), theme::TINY, room).max.x
    };
    let end = text(&name, row.min.x, if size.is_empty() { width } else { width - 112.0 });
    text(&size, end, row.max.x - end);
    let scope = name + &size;
    let whole = ui.interact(row, ui.scope_id().with("scope"), Sense::hover());
    says(tip(whole, &scope), "assistScope", &scope);
    agents(ed, ui);
    ui.add_space(4.0);

    let hint = "Describe a change or ask about the build…";
    let mut prompt = std::mem::take(&mut ed.assist.panel.prompt);
    let field = text_area(ui, "assistPrompt", &mut prompt, hint, vec2(width, 112.0));
    ed.assist.panel.prompt = prompt;
    if std::mem::take(&mut ed.assist.panel.focus) {
        field.request_focus();
    }
    let mut go = field.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    ui.horizontal(|ui| {
        let image = Button { text: "Image…", name: "assistImage", kind: Kind::Boxed, ..Button::default() };
        let mut chosen = provider(ed);
        let room = beside(ui, &image);
        let before = ui.cursor().min;
        if combo(ui, "assistProvider", &mut chosen, &PROVIDERS, room) {
            ed.settings.set(PROVIDER, NAMES[chosen]);
            ed.assist.panel.status = None;
        }
        let place = Rect::from_min_size(before, vec2(room, HEIGHT));
        let hover = ui.interact(place, ui.scope_id().with("provider tip"), Sense::hover());
        tip(hover, "Choose how Strata plans edits. Each model request requires your approval.");
        if image.add(ui).clicked() {
            choose_image(ed);
        }
    });
    if provider(ed) == CODEX {
        account(ed, ui);
    }
    if let Some(reference) = &ed.assist.panel.reference {
        let names: Vec<_> = reference.palette.iter().map(|id| title(short(id))).collect();
        let text = format!("Reference · {}", names.join(", "));
        if with_button(ui, "assistReference", &text, theme::TINY, "Remove", "assistRemove", "") {
            ed.assist.panel.reference = None;
        }
    }
    let connects = needs_account(ed);
    let kind = if ed.assist.link.ready { Kind::Boxed } else { Kind::Primary };
    let run_button = Button {
        text: if connects { "Connect Codex" } else { "Preview proposal" },
        name: "assistRun",
        kind,
        font: font(13.0, 700),
        enabled: !ed.assist.panel.planning,
        ..Button::default()
    };
    go |= run_button.wide(ui, width).clicked();
    if go && !ed.assist.panel.planning {
        run(ed);
    }
    if ed.world.extensions.contains_key(PENDING) {
        let text = "Continue commission…";
        if (Button { text, name: "assistResume", kind: Kind::Boxed, ..Button::default() })
            .wide(ui, width)
            .clicked()
        {
            continue_commission(ed);
        }
    }
    if let Some((text, wrong)) = &ed.assist.panel.status {
        let color = if *wrong { theme::PROBLEM } else { theme::ACCENT };
        let label = Label::new(RichText::new(text).color(color)).wrap().selectable(true);
        says(ui.add(label), "assistStatus", text);
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Try a request").font(font(13.0, 600)).color(theme::BRIGHT));
    for (i, (text, request)) in examples(&ed.world, ed.tools.survey().is_some()).into_iter().enumerate() {
        let name = format!("assistExample{i}");
        let button = Button { name: &name, kind: Kind::Boxed, tip: request, ..Button::default() };
        let response = button.wide(ui, width);
        let at = response.rect.left_center() + vec2(11.0, 0.0);
        line(ui, at, Align2::LEFT_CENTER, text, font(13.0, 550), theme::TEXT, width - 22.0);
        if response.clicked() {
            request.clone_into(&mut ed.assist.panel.prompt);
            (ed.assist.panel.focus, ed.assist.panel.status) = (true, None);
        }
    }
    ui.add_space(4.0);
    tiny(
        ui,
        match (provider(ed), connects) {
            (CODEX, true) => {
                "Use Codex with your ChatGPT plan. Connect with your existing sign-in or sign in through your \
                 browser."
            }
            (CODEX, false) => {
                "Ctrl+Enter to preview. Review what you send to Codex and approve any changes in 3D."
            }
            _ => {
                "Type a command or paste a JSON plan. Ctrl+Enter previews it locally. Each accepted proposal is \
                 one undo step."
            }
        },
    )
    .named("assistExplanation");
}
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}
/// What a request is about, and its size.
fn scope(ed: &Editor) -> (String, String) {
    let w = &ed.world;
    match w.selection {
        Some(area) => {
            let part = source_part(w, area).map_or("Selection", |i| &w.parts[i].name);
            (part.to_owned(), format!("   ·   {}", dims(area.size())))
        }
        None if w.count > 0 || ed.tools.survey().is_some() => {
            ("Whole project · select a region to edit".into(), String::new())
        }
        None => ("Blank site · structures start at 0, 0, 0".into(), String::new()),
    }
}
/// The way in for agents. When one has a proposal, looking at it comes before everything else.
/// The row is always there, so nothing moves when that happens.
fn agents(ed: &mut Editor, ui: &mut Ui) {
    let hint = "Let a local agent inspect this open project and submit a draft for review";
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
    if ed.assist.link.ready {
        let small = Rect::from_min_size(pos2(row.max.x - HEIGHT, row.min.y), vec2(HEIGHT, HEIGHT));
        let review = Button {
            text: "Review agent proposal…",
            name: "assistLocalReview",
            icon: Some((Icon::Assist, 16.0)),
            kind: Kind::Primary,
            font: font(13.0, 700),
            ..Button::default()
        };
        if review.show(ui, Rect::from_min_max(row.min, pos2(small.min.x - 6.0, row.max.y))).clicked() {
            super::review_agent(ed);
        }
        let settings = Button {
            icon: Some((Icon::Settings, 17.0)),
            name: "assistLocalSettings",
            kind: Kind::Boxed,
            tip: "Local agent…",
            ..Button::default()
        };
        if settings.show(ui, small).clicked() {
            dialogs::agents::open(ed);
        }
        return;
    }
    let connected = ed.assist.link.connected;
    let button = Button {
        text: if connected { "Local agent · Connected…" } else { "Local agent…" },
        name: "assistLocalSettings",
        icon: Some((Icon::Assist, 16.0)),
        icon_color: connected.then_some(theme::ICON_ON),
        kind: Kind::Boxed,
        tip: hint,
        ..Button::default()
    };
    if button.show(ui, row).clicked() {
        dialogs::agents::open(ed);
    }
}
fn account(ed: &mut Editor, ui: &mut Ui) {
    let Some(name) = ed.assist.codex.account.as_ref().map(|(name, _)| name.clone()) else { return };
    let hint = "Disconnect Strata and keep Codex signed in on this computer.";
    if with_button(ui, "assistConnected", &name, theme::ACCENT, "Disconnect", "assistDisconnect", hint) {
        codex::disconnect(ed);
    }
}
/// A line of text that ends with a button.
fn with_button(
    ui: &mut Ui,
    name: &str,
    text: &str,
    color: egui::Color32,
    action: &str,
    id: &str,
    hint: &str,
) -> bool {
    let button = Button { text: action, name: id, kind: Kind::Boxed, tip: hint, ..Button::default() };
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
    let left = rect.max.x - button.width(ui) - 20.0;
    let room = left - rect.min.x - 8.0;
    line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(12.0, 550), color, room);
    let place = Rect::from_min_max(rect.min, pos2(left - 8.0, rect.max.y));
    says(tip(ui.interact(place, ui.scope_id().with(name), Sense::hover()), text), name, text);
    button.show(ui, Rect::from_min_max(pos2(left, rect.min.y), rect.max)).clicked()
}

fn run(ed: &mut Editor) {
    ed.assist.panel.status = None;
    if unfinished(ed) {
        return problem(ed, BUSY);
    }
    if needs_account(ed) {
        return codex::connect(ed);
    }
    let prompt = ed.assist.panel.prompt.trim().to_owned();
    if prompt.is_empty() {
        ed.assist.panel.focus = true;
        return problem(ed, "Describe an edit or choose an example.");
    }
    if provider(ed) == CODEX {
        return codex::ask(ed, prompt);
    }
    ed.assist.panel.planning = true;
    let (world, project) = (review::copy(&ed.world), ed.projects);
    let palette = ed.assist.panel.reference.as_ref().map_or(vec![], |r| r.palette.clone());
    let (request, colors) = (prompt.clone(), palette.clone());
    let plan = move || {
        let mut context = read::context(&world, None)?;
        if !colors.is_empty() {
            context["referencePalette"] = colors.into();
        }
        planner::plans_with(&context, &request, None)
    };
    ed.later(plan, move |ed, plans| {
        if ed.projects != project {
            return;
        }
        ed.assist.panel.planning = false;
        match plans {
            Err(e) => problem(ed, e.0),
            Ok(plans) => {
                let first = plans.first().and_then(|p| p.title.as_deref()).unwrap_or("Review changes");
                let pasted = prompt.starts_with('{');
                let question = if pasted { format!("Local plan · {first}") } else { prompt };
                review::open(ed, Source::Commands, question, plans, palette);
            }
        }
    });
}
fn continue_commission(ed: &mut Editor) {
    ed.assist.panel.status = None;
    if unfinished(ed) {
        return problem(ed, BUSY);
    }
    let read = || -> Result<_> {
        match ed.world.extensions.get(PENDING) {
            Some(Tag::Bytes(bytes)) if (1..=MOST_PENDING).contains(&bytes.len()) => plan_file::read(bytes),
            _ => fail!("Invalid saved commission."),
        }
    };
    match read() {
        Ok(plan) => {
            let question = "Review remaining steps against the current project.".into();
            review::open(ed, Source::Commission, question, vec![plan], vec![]);
        }
        Err(e) => problem(ed, e.0),
    }
}
fn choose_image(ed: &mut Editor) {
    let files = Files::open("Choose a design reference").filter("Images", &["png", "jpg", "jpeg", "webp"]);
    ed.choose_file(files, |ed, path| {
        let (assets, project) = (ed.assets.clone(), ed.projects);
        let open = move || {
            let size = std::fs::metadata(&path).map_or(0, |m| m.len());
            let bytes = if size <= MOST_IMAGE { std::fs::read(&path).unwrap_or_default() } else { vec![] };
            let picture = reference::open(&bytes)?;
            let palette = reference::palette(&picture, &assets);
            Ok(Reference { image: picture.png()?, palette })
        };
        ed.later(open, move |ed, reference| match reference {
            _ if ed.projects != project => {}
            Ok(reference) => (ed.assist.panel.reference, ed.assist.panel.status) = (Some(reference), None),
            Err(e) => problem(ed, e.0),
        });
    });
}
