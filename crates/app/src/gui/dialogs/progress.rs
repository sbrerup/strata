//! Construction progress: a survey of the site as it is now, compared with the design and with
//! what was agreed before, and packages of the work that is left.

mod align;
mod archive;

use super::materials::table::{Column, Did, Sort, Table, View, ordered, words};
use super::materials::work::{FEET, Feet, Latest, Quiet, Working, state_of, total};
use super::revisions::{saved_view, without_connections};
use super::site::model::{BESIDE, Before, Model, boxes, mark};
use crate::gui::controls::{caption, combo, tiny};
use crate::gui::dialog::{Answer, Dialog, Message};
use crate::gui::editor::Editor;
use crate::gui::icons::Icon;
use crate::gui::jobs::Files;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line};
use egui::{Align2, Color32, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2};
use rustc_hash::FxHashMap;
use std::path::Path;
use std::sync::Arc;
use strata_core::format::{load_file, write_file};
use strata_core::objects::delivery_bounds;
use strata_core::survey::attached_survey;
use strata_core::{Area, Error, Pos, World, fail};
use strata_core::{amount, number};
use strata_edit::GOLD;
use strata_edit::plane::Planes;
use strata_plan::reconcile::{
    Agreement, Alignment, COPY_NOTICE, Completion, Decision, Difference, Filter, SiteReview, WorkPackage,
    archive_items, check_copy_path, reconcile_site, resolve_site,
};
use strata_plan::revisions::Checkpoint;

const NAME: &str = "Construction progress";
/// The formats of a build, for a survey or a copy of the site.
const BUILDS: [&str; 3] = ["strata", "bp", "litematic"];
const COLUMNS: [Column; 6] = [
    words("Status", 130.0),
    words("X, Y, Z", 118.0),
    words("Last agreed", 0.0),
    words("Incoming site", 0.0),
    words("Current design", 0.0),
    words("Action", 158.0),
];
const DETAILS: f32 = 74.0;
/// More boxes than this say nothing, and take time in every frame.
const MOST_BOXES: usize = 240;
/// The most rows whose texts are kept.
const MOST_TEXTS: usize = 2_000;
/// So many rows are asked at once what may be done with them.
const PORTION: usize = 1_024;
/// The buttons for the chosen rows.
const CHOICES: [Decision; 4] = [Decision::Adopt, Decision::Preserve, Decision::Clear, Decision::Repair];

type State = (u64, i64);
#[derive(Default)]
struct Compared {
    review: SiteReview,
    /// The design that was compared.
    world: World,
    problem: String,
}
impl Compared {
    fn of(world: World) -> Self {
        match reconcile_site(&world) {
            Ok(review) => Self { review, world, problem: String::new() },
            Err(Error(problem)) => Self { review: SiteReview::default(), world, problem },
        }
    }
    fn list(&self, filter: Filter, sort: Sort) -> Vec<u32> {
        let cells = &self.review.cells;
        let rows: Vec<u32> = self.review.matching(filter).into_iter().map(|i| i as u32).collect();
        match sort {
            Some((0, _)) => ordered(rows, sort, |a, b, _| cells[a].status.cmp(&cells[b].status)),
            Some((1, _)) => ordered(rows, sort, |a, b, _| {
                let place = |i: usize| (cells[i].at.x, cells[i].at.y, cells[i].at.z);
                place(a).cmp(&place(b))
            }),
            Some((column, down)) => {
                let text = |i: u32| std::mem::take(&mut self.review.row(&self.world, i as usize)[column]);
                let mut rows: Vec<(String, u32)> = rows.into_iter().map(|i| (text(i), i)).collect();
                rows.sort_by(|a, b| if down { b.0.cmp(&a.0) } else { a.0.cmp(&b.0) });
                rows.into_iter().map(|r| r.1).collect()
            }
            None => rows,
        }
    }
    /// The same row in this comparison.
    fn find(&self, d: &Difference) -> Option<usize> {
        let cells = &self.review.cells;
        let place = |p: Pos| (p.y, p.z, p.x);
        let first = cells.partition_point(|c| place(c.at) < place(d.at));
        let same = |c: &Difference| (c.objects, c.change.is_some()) == (d.objects, d.change.is_some());
        let here = cells[first..].iter().take_while(|c| c.at == d.at);
        here.enumerate().find(|(_, c)| same(c)).map(|(i, _)| first + i)
    }
}

struct Progress {
    filter: usize,
    comparing: Latest<(State, usize, Sort), (Arc<Compared>, Vec<u32>)>,
    /// None until the first comparison is there.
    of: Option<State>,
    compared: Arc<Compared>,
    can_copy: bool,
    archived: bool,
    table: Table,
    texts: FxHashMap<usize, [String; 6]>,
    /// What the chosen rows allow, and their details.
    able: [bool; 4],
    details: String,
    locate: bool,
    working: Working,
    model: Option<Model>,
    before: Before,
    planes: Planes,
}
pub fn open(ed: &mut Editor) {
    ed.finish_stroke();
    let dialog = Progress {
        filter: 0,
        comparing: Latest::default(),
        of: None,
        compared: Arc::default(),
        can_copy: false,
        archived: false,
        table: Table::new("siteDifferences", &COLUMNS),
        texts: FxHashMap::default(),
        able: [false; 4],
        details: String::new(),
        locate: false,
        working: Working::default(),
        model: None,
        before: Before::of(ed),
        planes: ed.tools.planes,
    };
    ed.show_dialog(dialog);
}
impl Progress {
    fn compare(&mut self, ed: &mut Editor) {
        let (state, sort) = (state_of(ed), self.table.sort());
        let done = self.comparing.want(ed, (state, self.filter, sort), || {
            let known = self.of.filter(|of| *of == state).map(|_| self.compared.clone());
            let (w, filter) = (ed.world.snapshot(), Filter::ALL[self.filter]);
            move || {
                let compared = known.unwrap_or_else(|| Arc::new(Compared::of(w)));
                let rows = compared.list(filter, sort);
                Ok((compared, rows))
            }
        });
        match done {
            Some(Ok((compared, rows))) => {
                self.take(state, compared, rows);
                self.outline(ed);
            }
            Some(Err(e)) => self.working.say(e.0),
            None => {}
        }
    }
    fn take(&mut self, state: State, compared: Arc<Compared>, rows: Vec<u32>) {
        if Arc::ptr_eq(&compared, &self.compared) {
            self.table.set(rows);
        } else {
            let cells = &self.compared.review.cells;
            let same = |i: usize| compared.find(cells.get(i)?);
            let chosen: Vec<usize> = self.table.all_chosen().into_iter().filter_map(same).collect();
            let current = self.table.chosen().and_then(same);
            self.table.refill(rows, &chosen, current);
            self.can_copy = compared.review.can_save_copy();
            self.archived =
                archive_items(&compared.world).is_ok_and(|items| items.iter().any(|item| !item.package));
            self.compared = compared;
            self.texts.clear();
        }
        self.of = Some(state);
        self.picked();
    }
    /// Other rows are chosen.
    fn picked(&mut self) {
        let Compared { review, world, .. } = &*self.compared;
        let rows = self.table.all_chosen();
        // In portions: the first one that refuses ends it. None is a single row, unless only one is
        // chosen, because an installed object goes alone.
        let count = rows.len();
        let portion = |i: usize| &rows[i.min(count.saturating_sub(2))..count.min(i + PORTION)];
        let all = |choice| (0..count).step_by(PORTION).all(|i| review.available(portion(i), choice));
        self.able = CHOICES.map(|choice| count > 0 && all(choice));
        self.details = match rows[..] {
            [row] => review.details(world, row),
            _ => String::new(),
        };
    }
    fn row(&self) -> Option<&Difference> {
        self.compared.review.cells.get(self.table.chosen()?)
    }
    /// Mark the chosen places.
    fn outline(&self, ed: &mut Editor) {
        let cells = &self.compared.review.cells;
        let places = self.table.each_chosen().take(2_048).filter_map(|i| cells.get(i)).map(|d| d.at);
        let marks = boxes(places).into_iter().take(MOST_BOXES).map(|b| mark(b, GOLD, 0.2)).collect();
        ed.marks.insert("progress", marks);
    }
    /// Bring the last chosen place into sight.
    fn look(&self, ui: &Ui, ed: &mut Editor) {
        self.outline(ed);
        if let (Some(model), Some(d)) = (&self.model, self.row()) {
            let at = Area::at(d.at);
            ed.tools.planes = self.planes;
            if ed.tools.planes.hides(d.at) {
                ed.tools.planes.cut = false;
            }
            model.frame(ui, ed, at, 9.0);
        }
    }
    fn leave(&self, ed: &mut Editor) {
        if ed.marks.remove("progress").is_some() {
            self.before.restore(ed);
        }
    }

    fn import(&self, ed: &mut Editor) {
        if attached_survey(&ed.world).is_err() {
            let reason = "Attach the original site before importing progress.";
            return ed.ask(Message::new(NAME, reason), |_, _| ());
        }
        let files = Files::open("Choose a complete survey").filter("Build files", &BUILDS);
        let working = self.working.clone();
        ed.choose_file(files.within(ed.settings.folder("lastDirectory")), move |ed, path| {
            if let Some(folder) = path.parent() {
                ed.settings.set("lastDirectory", folder.to_string_lossy().into_owned());
            }
            let w = ed.world.snapshot();
            let load = move || {
                let incoming = load_file(&path)?.world;
                if incoming.count == 0 {
                    fail!("Choose a survey that contains the complete terrain.");
                }
                Ok((Alignment::suggested(&w, &incoming)?, incoming))
            };
            working.start(ed, "Reading the survey…", NAME, load, |ed, (alignment, incoming)| {
                align::open(ed, alignment, incoming);
            });
        });
    }
    fn agree(&self, ed: &mut Editor) {
        let working = self.working.clone();
        let message = Message::new("Agree baseline", Agreement::QUESTION).buttons("Agree", "Cancel");
        ed.ask(message, move |ed, answer| {
            if answer != Answer::Yes {
                return;
            }
            let w = ed.world.snapshot();
            working.start(
                ed,
                "Agreeing…",
                NAME,
                move || Agreement::new(&w),
                |ed, agreement| {
                    ed.apply("Agree site survey", |w| {
                        agreement.add(w);
                        Ok(())
                    });
                },
            );
        });
    }
    fn approve(&self, ed: &mut Editor) {
        let working = self.working.clone();
        ed.show_dialog(align::Naming::new(move |ed: &mut Editor, name: String| {
            let (w, view) = (ed.world.snapshot(), saved_view(ed));
            let make = move || Checkpoint::new(&w, &name, true, &view);
            working.start(ed, "Approving…", NAME, make, |ed, checkpoint| {
                ed.apply("Approve construction design", |w| {
                    checkpoint.add(w);
                    Ok(())
                });
            });
        }));
    }
    fn issue(&self, ed: &mut Editor) {
        let (w, compared) = (ed.world.snapshot(), self.compared.clone());
        let make = move || {
            let package = WorkPackage::new(&w)?;
            let question = compared.review.issue_question(&package.world)?;
            Ok((package, question))
        };
        self.working.start(ed, "Preparing the work package…", NAME, make, |ed, (package, question)| {
            let message =
                Message::new("Issue work package", question).buttons("Issue package", "Cancel").careful();
            ed.ask(message, |ed, answer| {
                if answer != Answer::Yes {
                    return;
                }
                let (id, before) = (package.id.clone(), ed.world.revision);
                let same = id.clone();
                let add = |w: &mut World| {
                    package.add(w);
                    Ok(())
                };
                ed.apply_then("Issue work package", add, move |ed| archive::open(ed, Some(&id)));
                // Nothing changes when the archive has the same package already.
                if ed.world.revision == before && !ed.tools.waiting() {
                    archive::open(ed, Some(&same));
                }
            });
        });
    }
    fn save_copy(&self, ed: &mut Editor) {
        let title = "Save complete site copy · Never paste over an existing installation";
        let files = Files::save(title, "corrected-site.strata".into()).filter("Site copies", &BUILDS);
        let (w, compared) = (ed.world.snapshot(), self.compared.clone());
        let write = move |path: &Path| {
            check_copy_path(path)?;
            let copy = compared.review.corrected_copy(&w)?;
            write_file(&copy, path, delivery_bounds(&copy), None)
        };
        self.working.save(ed, files, NAME, write, |ed, (), path| {
            ed.ask(Message::new("Saved complete site copy", COPY_NOTICE), |_, _| ());
            format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy())
        });
    }
    fn decide(&self, ed: &mut Editor, choice: Decision) {
        let (compared, rows) = (self.compared.clone(), self.table.all_chosen());
        let change = match rows[..] {
            [row] => compared.review.cells.get(row).and_then(|d| compared.review.change(d)),
            _ => None,
        };
        let question = change.map(|c| c.instructions());
        let act = move |ed: &mut Editor| {
            without_connections(ed, |ed| {
                ed.apply("Review site changes", |w| resolve_site(w, &compared.review, &rows, choice));
            });
        };
        let Some(question) = question else { return act(ed) };
        let message = Message::new("Confirm installed object", question)
            .note(
                "Confirm this exact object belongs to the installation. Only the separate copy will change.",
            )
            .buttons("Confirm", "Cancel")
            .careful();
        ed.ask(message, move |ed, answer| {
            if answer == Answer::Yes {
                act(ed);
            }
        });
    }

    fn top(&mut self, ui: &mut Ui, ed: &mut Editor) {
        let idle = !self.working.busy();
        let mut row = Feet::line(ui);
        let button = |text, name, enabled| Button { text, name, enabled, ..Button::default() };
        if row.left(ui, button("Import survey…", "importSurvey", idle)) {
            self.import(ed);
        }
        if row.left(ui, button("Archive…", "Archive…", self.archived)) {
            archive::open(ed, None);
        }
        let can = idle && self.compared.review.can_agree();
        if row.left(ui, button("Agree baseline…", "agreeBaseline", can)) {
            self.agree(ed);
        }
        row.end(ui, 170.0, |ui| {
            ui.add_enabled_ui(!self.compared.review.cells.is_empty(), |ui| {
                combo(ui, "reviewFilter", &mut self.filter, &Filter::ALL.map(Filter::label), 170.0);
            });
        });
        row.end(ui, 40.0, |ui| {
            caption(ui, "Show", 40.0);
        });
    }
    fn totals(&self, ui: &mut Ui) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 20.0));
        let width = rect.width() / 5.0;
        for (i, status) in Completion::ALL.into_iter().enumerate() {
            let text = self.compared.review.total(status);
            let at = rect.left_center() + vec2(i as f32 * width, 0.0);
            let place = line(ui, at, Align2::LEFT_CENTER, &text, font(14.0, 600), color(status), width - 8.0);
            ui.interact(place, ui.scope_id().with(("total", i)), Sense::hover()).named(&text);
        }
    }
    fn differences(&mut self, ui: &mut Ui, ed: &mut Editor, height: f32) {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        let Compared { review, world, .. } = &*self.compared;
        let filter = Filter::ALL[self.filter];
        let shape = View {
            size: vec2(ui.available_width(), height),
            many: true,
            opens: true,
            empty: if self.of.is_some() { review.empty_text(filter) } else { "" },
            ..View::default()
        };
        if self.texts.len() > MOST_TEXTS {
            self.texts.clear();
        }
        let texts = &mut self.texts;
        let top = ui.cursor().min.y;
        let did = self.table.show(ui, shape, |cell| {
            let text = &texts.entry(cell.row).or_insert_with(|| review.row(world, cell.row))[cell.column];
            if cell.column == 0 {
                cell.color = color(review.cells[cell.row].status);
            }
            // The box below has the whole names.
            cell.text(text.strip_prefix("minecraft:").unwrap_or(text));
        });
        if self.table.len() == 0 && !review.cells.is_empty() && self.filter != 1 {
            let button = Button { text: "Show all cells", kind: Kind::Boxed, ..Button::default() };
            let size = vec2(button.width(ui) + 24.0, HEIGHT);
            let middle = egui::pos2(ui.max_rect().center().x, top + height / 2.0 + 52.0);
            if button.show(ui, egui::Rect::from_center_size(middle, size)).clicked() {
                self.filter = 1;
            }
        }
        match did {
            Did::Choose => {
                self.picked();
                self.look(ui, ed);
                // The buttons for the rows stand below and are drawn after this.
            }
            Did::Open => self.locate = true,
            _ => {}
        }
    }
    fn facts(&self, ui: &mut Ui) {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), DETAILS));
        ui.painter().rect_filled(rect, 6.0, theme::LIST);
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        let text = match self.table.count() {
            _ if !self.details.is_empty() => &*self.details,
            0 if self.table.len() > 0 => "Select a row to see its details. Ctrl and Shift select more.",
            _ => "",
        };
        let mut inside =
            ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 7.0))).id_salt("facts"));
        let area = egui::ScrollArea::vertical().id_salt(self.table.chosen()).auto_shrink(false);
        area.show(&mut inside, |ui| tiny(ui, text));
        let said = ui.interact(rect, ui.scope_id().with("details"), Sense::hover());
        said.named(&format!("changeDetails: {text}")).named("changeDetails");
    }
    /// Buttons for the chosen rows. True to go to the place and close.
    fn actions(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let installed = self.row().is_some_and(|d| d.change.is_some());
        let ready = !self.comparing.running();
        let mut row = Feet::line(ui);
        let locate = Button {
            text: "Locate",
            icon: Some((Icon::Focus, 16.0)),
            enabled: self.table.count() == 1,
            ..Button::default()
        };
        let go = row.left(ui, locate);
        let (clear, clear_tip, repair) = if installed {
            let tip = "Remove only this survey object in the separate corrected copy.";
            ("Confirm removal", tip, "Confirm replacement")
        } else {
            let tip = "Mark a withdrawn block for explicit removal in the draft.";
            ("Mark for removal", tip, "Schedule repair")
        };
        let texts = [
            ("Adopt into draft", "adoptChanges", ""),
            ("Keep as context", "keepAsContext", ""),
            (clear, "markRemoval", clear_tip),
            (repair, "scheduleRepair", ""),
        ];
        for (i, (text, name, tip)) in texts.into_iter().enumerate() {
            let enabled = self.able[i] && ready;
            if row.left(ui, Button { text, name, tip, enabled, ..Button::default() }) {
                self.decide(ed, CHOICES[i]);
            }
        }
        let (count, chosen) = (self.table.len(), self.table.count());
        let text = match (count, chosen) {
            _ if self.compared.review.cells.is_empty() => String::new(),
            (0, _) => "No matches".into(),
            (1, _) | (_, 0 | 1) => amount(count as i64, "row"),
            _ => format!("{} of {} selected", number(chosen as i64), number(count as i64)),
        };
        row.end(ui, 200.0, |ui| total(ui, "reviewCount", &text));
        go
    }
}
fn color(status: Completion) -> Color32 {
    let [r, g, b] = status.color();
    Color32::from_rgb(r, g, b)
}
impl Dialog for Progress {
    fn id(&self) -> &'static str {
        "reconcileDialog"
    }
    fn title(&self) -> String {
        NAME.into()
    }
    fn size(&self) -> Vec2 {
        vec2(948.0, 610.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.leave(ed);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.top(ui, ed);
        self.compare(ed);
        self.totals(ui);
        let review = &self.compared.review;
        let heading = match self.of {
            _ if self.comparing.slow(ui) => "Comparing the site with the design…".into(),
            None => String::new(),
            _ if !self.compared.problem.is_empty() => self.compared.problem.clone(),
            _ => review.heading(),
        };
        Quiet::new(ui, &heading, 1).show(ui, "reviewHeading");
        let words = match self.working.text() {
            Some(text) => text,
            None if self.of.is_none() => String::new(),
            None => review.note(),
        };
        let note = Quiet::new(ui, &words, 2);
        let below = 8.0 + DETAILS + 8.0 + HEIGHT + 8.0 + note.height + 8.0 + FEET;
        self.differences(ui, ed, ui.available_height() - below);
        self.facts(ui);
        let go = self.actions(ui, ed) || std::mem::take(&mut self.locate);
        note.show(ui, "reviewNote");
        if go && let Some(d) = self.row() {
            let at = d.at;
            self.leave(ed);
            ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(at))));
            if ed.tools.planes.hides(at) {
                ed.tools.planes.cut = false;
            }
            ed.tools.fit(&ed.world, false);
            return false;
        }

        let review = &self.compared.review;
        let ready = !self.working.busy() && !self.comparing.running();
        let (approve, issue, changes) =
            (review.can_approve(), review.can_issue(), !review.changes.is_empty());
        let mut feet = Feet::new(ui);
        let button = |text, name, enabled| Button { text, name, enabled, ..Button::default() };
        if feet.left(ui, button("Approve design…", "Approve design…", ready && approve)) {
            self.approve(ed);
        }
        if changes && feet.left(ui, button("Save corrected copy…", "correctedCopy", ready && self.can_copy))
        {
            self.save_copy(ed);
        }
        let issue = Button {
            kind: Kind::Primary,
            ..button("Issue remaining work…", "issueRemaining", ready && issue)
        };
        if feet.right(ui, issue) {
            self.issue(ed);
        }
        !feet.right(ui, button("Close", "Close", true))
    }
}
