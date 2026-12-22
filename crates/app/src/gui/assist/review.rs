//! The review of a proposal: the design in 3D, what it changes, and what the checks found.
//! Nothing in the project changes before the user applies it.

use super::cards::Cards;
use super::found::Found;
use super::{Source, beside, codex, link, reading, says, steps};
use crate::gui::controls::{check_with, combo, field, muted};
use crate::gui::dialog::{Answer, Dialog, Message, entered};
use crate::gui::dialogs::alternatives::route::show_route;
use crate::gui::editor::{Editor, Tab};
use crate::gui::jobs::Task;
use crate::gui::second::Second;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line, vertical_line};
use egui::{Align2, Context, Key, Rect, RichText, Ui, UiBuilder, Vec2, pos2, vec2};
use glam::DVec2;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use strata_assist::{Plan, accept, plan_file, planner};
use strata_core::survey::survey;
use strata_core::{Area, Result, Tag, World, copies};
use strata_edit::pick::{Scene, no_boxes};

pub const ID: &str = "assistReview";
/// The steps to continue with later, as a plan inside the project.
pub const PENDING: &str = "AssistCommission";
pub const MOST_PENDING: usize = 64 * 1024;
const SIDE: f32 = 344.0;
const VIEWS: [(&str, &str); 3] =
    [("Before", "assistBefore"), ("Preview", "assistPreview"), ("Changes", "assistChanges")];
const PREVIEW: usize = 1;
const CHANGES: usize = 2;

/// Work of this length is not worth a word about it.
const PATIENCE: f64 = 0.2;

pub struct Choice {
    pub plan: Plan,
    /// How many of its steps to take. 0 for all.
    stage: usize,
    /// Of the plan as it was last looked into.
    pub found: Option<Result<Arc<Found>>>,
    task: Task<Arc<Found>>,
}
impl Choice {
    fn new(plan: Plan) -> Self {
        Self { plan, stage: 0, found: None, task: Task::default() }
    }
    fn selected(&self) -> Plan {
        let mut plan = self.plan.clone();
        if self.stage > 0 {
            plan.steps.truncate(self.stage);
        }
        plan
    }
    /// The result, unless a newer one is on its way.
    pub fn ready(&self) -> Option<&Arc<Found>> {
        self.found.as_ref().filter(|_| !self.task.running())?.as_ref().ok()
    }
    pub fn title(&self) -> String {
        short(self.plan.title.as_deref().unwrap_or("Proposal"), 80)
    }
}
/// One line of at most so many letters.
pub fn short(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// What another dialog or thread has for an open review.
pub enum News {
    Plans(String, Vec<Plan>),
    Steps(Plan),
    Problem(String),
    /// Apply it, although that replaces the steps that were saved before.
    Agreed,
}
pub type Inbox = Rc<RefCell<Option<News>>>;

pub struct Review {
    question: String,
    source: Source,
    /// The main materials of a reference picture, for refinements.
    palette: Vec<String>,
    first: Plan,
    choices: Vec<Choice>,
    chosen: usize,
    cards: Cards,
    /// The project that the plans are about.
    world: Arc<World>,
    about: (i64, i64, Option<Area>),
    which: usize,
    keep: bool,
    angles: bool,
    followup: String,
    refining: Task<Vec<Plan>>,
    problem: Option<String>,
    copied: Option<f64>,
    waiting: Option<f64>,
    /// What the 3D picture shows.
    shown: Option<(Arc<Found>, usize)>,
    /// It shows the project as it is, because the plan cannot be shown.
    bare: bool,
    refit: bool,
    inbox: Inbox,
    approved: Option<Arc<Found>>,
    ctx: Option<Context>,
}

/// A copy that the engine takes for the project itself.
pub fn copy(w: &World) -> World {
    let mut copy = w.snapshot();
    (copy.selection, copy.serial, copy.revision) = (w.selection, w.serial, w.revision);
    copy
}
fn about(w: &World) -> (i64, i64, Option<Area>) {
    (w.revision, w.serial, w.selection)
}
pub fn open(ed: &mut Editor, source: Source, question: String, plans: Vec<Plan>, palette: Vec<String>) {
    let Some(first) = plans.first().cloned() else { return };
    let mut second = Second::new(ed.world.snapshot());
    let camera = &ed.tools.camera;
    (second.camera.yaw, second.camera.pitch) =
        if starts_empty(ed) { (-2.62, 0.49) } else { (camera.yaw, camera.pitch) };
    (second.camera.sensitivity, second.camera.field_of_view) = (camera.sensitivity, camera.field_of_view);
    second.fresh = false;
    ed.second = Some(second);
    let mut review = Review {
        question: short(&question, 220),
        source,
        palette,
        first,
        choices: vec![],
        chosen: 0,
        cards: Cards::default(),
        world: Arc::new(copy(&ed.world)),
        about: about(&ed.world),
        which: PREVIEW,
        keep: true,
        angles: false,
        followup: String::new(),
        refining: Task::default(),
        problem: None,
        copied: None,
        waiting: None,
        shown: None,
        bare: false,
        refit: true,
        inbox: Inbox::default(),
        approved: None,
        ctx: None,
    };
    review.set_plans(ed, plans);
    ed.show_dialog(review);
}
fn starts_empty(ed: &Editor) -> bool {
    ed.world.count == 0 && ed.tools.survey().is_none()
}

fn look_at(second: &mut Second, area: Area, ui: &Ui, size: Vec2) {
    if !area.valid() {
        return;
    }
    let scale = f64::from(ui.ctx().pixels_per_point());
    second.camera.size = DVec2::new(f64::from(size.x), f64::from(size.y)) * scale;
    second.camera.scale = scale;
    second.camera.fit(area, None, &second.planes, false);
    let site = survey(&second.world).ok().flatten();
    let scene = Scene { world: &second.world, site: site.as_deref(), boxes: &no_boxes };
    second.camera.distance *= scene.clear_part(&second.camera, &second.planes, area);
    second.camera.settle();
}

impl Review {
    fn set_plans(&mut self, ed: &Editor, plans: Vec<Plan>) {
        self.choices = plans.into_iter().map(Choice::new).collect();
        self.chosen = 0;
        self.cards = Cards::new(ed, &self.choices);
        if self.cards.fit() {
            (0..self.choices.len()).for_each(|i| self.look_into(ed, i));
        } else {
            self.look_into(ed, 0);
        }
    }
    /// Work out what an option would do as it is now.
    fn look_into(&mut self, ed: &Editor, i: usize) {
        let choice = &mut self.choices[i];
        let (world, look, plan) = (self.world.clone(), ed.assets.look(), choice.selected());
        choice.task = ed.task(move || Found::new(&world, &plan, &look).map(Arc::new));
        self.problem = None;
        self.refit |= i == self.chosen;
    }
    fn choose(&mut self, ed: &Editor, i: usize) {
        self.chosen = i;
        self.problem = None;
        self.refit = true;
        if self.choices[i].found.is_none() && !self.choices[i].task.running() {
            self.look_into(ed, i);
        }
    }
    fn choice(&self) -> &Choice {
        &self.choices[self.chosen]
    }
    fn receive(&mut self, ed: &mut Editor, now: f64) {
        for choice in &mut self.choices {
            if let Some(found) = choice.task.poll() {
                choice.found = Some(found);
            }
        }
        if about(&ed.world) != self.about {
            // It changed underneath, so everything about it is out of date.
            (self.world, self.about) = (Arc::new(copy(&ed.world)), about(&ed.world));
            self.choices.iter_mut().for_each(|c| c.found = None);
            self.look_into(ed, self.chosen);
        }
        if let Some(plans) = self.refining.poll() {
            match plans {
                Ok(plans) if !plans.is_empty() => {
                    self.question = short(&self.followup, 220);
                    self.followup.clear();
                    self.set_plans(ed, plans);
                }
                Ok(_) => {}
                Err(e) => self.problem = Some(e.0),
            }
        }
        match self.inbox.take() {
            Some(News::Plans(question, plans)) if !plans.is_empty() => {
                self.question = short(&question, 220);
                self.followup.clear();
                self.set_plans(ed, plans);
            }
            Some(News::Steps(plan)) => {
                let title = plan.title.clone().unwrap_or_else(|| "Edited plan".into());
                self.choices[self.chosen] = Choice::new(Plan { title: Some(title), ..plan });
                self.cards = Cards::default();
                self.look_into(ed, self.chosen);
            }
            Some(News::Problem(text)) => self.problem = Some(text),
            Some(News::Agreed) => self.approved = self.choice().ready().cloned(),
            _ => {}
        }
        let busy = self.choice().task.running() || self.refining.running();
        self.waiting = if busy { Some(self.waiting.unwrap_or(now)) } else { None };
    }
    /// Working on it for long enough to say so.
    fn takes_time(&self, ui: &Ui, now: f64) -> bool {
        let Some(since) = self.waiting else { return false };
        let left = since + PATIENCE - now;
        if left > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        left <= 0.0
    }

    fn left(&mut self, ui: &mut Ui, ed: &mut Editor, now: f64) {
        let ready = self.choice().ready().cloned();
        let editable = ready.as_ref().is_some_and(|f| f.preview.editable);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, (text, name)) in VIEWS.into_iter().enumerate() {
                let enabled = editable || (i == PREVIEW && ready.is_some());
                let checked = i
                    == if editable {
                        self.which
                    } else if self.bare {
                        0
                    } else {
                        PREVIEW
                    };
                let button = Button { text, name, kind: Kind::Boxed, checked, enabled, ..Button::default() };
                if button.add(ui).clicked() {
                    self.which = i;
                }
            }
            let frame = Button {
                text: "Frame",
                name: "assistFrame",
                kind: Kind::Boxed,
                enabled: ready.is_some(),
                ..Button::default()
            };
            ui.add_space(beside(ui, &frame) + 8.0);
            if frame.add(ui).clicked() {
                self.refit = true;
            }
        });
        let (width, most) = (ui.available_width(), ui.available_height());
        let cards = self.cards.fit() && self.wide_enough(ui);
        let below = if cards { 24.0 + super::cards::HEIGHT + 8.0 } else { 24.0 };
        let size = vec2(width, (most - below).max(80.0));
        self.draw(ed, ui, size);
        let place = ed.show_second(ui, size).named("assistViewport").rect;
        if self.shown.is_none() && !self.bare {
            // Nothing half done: the picture comes with the result.
            ui.painter().rect_filled(place, 0.0, theme::LIST);
            let text = if self.takes_time(ui, now) { "Checking the proposal…" } else { "" };
            let font = font(13.0, 400);
            ui.painter().text(place.center(), Align2::CENTER_CENTER, text, font, theme::MUTED);
        }
        let hint = match (&self.choice().found, &self.shown) {
            (Some(Err(_)), _) => "Try another option or refine the request.".into(),
            (_, Some((found, CHANGES))) => format!(
                "Blue outlines mark additions or replacements. Red marks removals. Showing {} changed cells.",
                found.total()
            ),
            _ => "Drag to orbit   ·   Middle drag to pan   ·   Scroll to zoom".into(),
        };
        let (_, row) = ui.allocate_space(vec2(width, 16.0));
        line(ui, row.left_center(), Align2::LEFT_CENTER, &hint, font(12.0, 400), theme::TINY, width);
        if cards && let Some(i) = self.cards.show(ui, ed, &self.choices, self.chosen) {
            self.choose(ed, i);
        }
    }
    /// Cards need room beside each other.
    fn wide_enough(&self, ui: &Ui) -> bool {
        let screen = ui.ctx().content_rect();
        screen.width() - 32.0 >= 1090.0 && screen.height() - 40.0 >= 640.0
    }
    /// Bring the 3D picture up to date.
    fn draw(&mut self, ed: &mut Editor, ui: &Ui, size: Vec2) {
        let Some(second) = &mut ed.second else { return };
        let Some(found) = self.choices[self.chosen].ready() else {
            let failed = matches!(self.choices[self.chosen].found, Some(Err(_)));
            if failed && !std::mem::replace(&mut self.bare, true) {
                second.replace(self.world.snapshot());
                (second.marks, second.loose) = (vec![], vec![]);
                if self.shown.take().is_none() {
                    look_at(second, self.world.bounds(), ui, size);
                }
            }
            return;
        };
        self.bare = false;
        let which = if found.preview.editable { self.which } else { PREVIEW };
        let current = matches!(&self.shown, Some((f, w)) if Arc::ptr_eq(f, found) && *w == which);
        if !current {
            let world = if which == 0 { &found.preview.baseline } else { &found.preview.model };
            second.replace(world.snapshot());
            second.marks = if which == 0 { vec![] } else { found.route.clone() };
            second.loose.clear();
            if which == CHANGES {
                second.marks.extend_from_slice(&found.marks);
                second.loose.extend_from_slice(&found.loose);
            }
            self.shown = Some((found.clone(), which));
        }
        if std::mem::take(&mut self.refit) {
            look_at(second, found.frame, ui, size);
        }
    }

    /// False once the proposal is applied or discarded.
    fn right(&mut self, ui: &mut Ui, ed: &mut Editor, now: f64) -> bool {
        let width = ui.available_width();
        let ready = self.choice().ready().cloned();
        ui.horizontal(|ui| {
            let copied = self.copied.is_some_and(|at| now < at + 1.8);
            let copy = Button {
                text: if copied { "Copied" } else { "Copy plan" },
                name: "assistCopyPlan",
                kind: Kind::Boxed,
                enabled: ready.is_some(),
                tip: "Copy the reviewed steps as reusable JSON. No changes are applied.",
                ..Button::default()
            };
            let room = width - 98.0;
            let (_, rect) = ui.allocate_space(vec2(room - 8.0, HEIGHT));
            let at = rect.left_center();
            line(ui, at, Align2::LEFT_CENTER, "Review proposal", font(15.0, 650), theme::BRIGHT, room);
            if copy.wide(ui, 98.0).clicked()
                && let Some(found) = &ready
            {
                ui.ctx().copy_text(found.preview.plan.to_value().to_string());
                self.copied = Some(now);
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(1.85));
            }
        });
        if self.choices.len() == 1 {
            let title = RichText::new(self.choice().title()).font(font(13.0, 600)).color(theme::BRIGHT);
            ui.add(egui::Label::new(title).wrap()).named("assistTitle");
        }
        says(muted(ui, &self.question), "assistQuestion", &self.question);
        if self.choices.len() > 1 && !(self.cards.fit() && self.wide_enough(ui)) {
            let list = self.choices.iter().enumerate().map(|(i, c)| format!("{}   {}", i + 1, c.title()));
            let mut chosen = self.chosen;
            if combo(ui, "assistAlternatives", &mut chosen, &list.collect::<Vec<_>>(), width) {
                self.choose(ed, chosen);
            }
        }
        ui.horizontal(|ui| {
            let edit =
                Button { text: "Edit steps…", name: "assistEdit", kind: Kind::Boxed, ..Button::default() };
            let count = self.choice().plan.steps.len();
            if count > 1 {
                let items: Vec<_> = std::iter::once(format!("All {count} steps"))
                    .chain((1..count).map(|i| format!("Through step {i}")))
                    .collect();
                let mut stage = self.choice().stage;
                if combo(ui, "assistStage", &mut stage, &items, beside(ui, &edit)) {
                    self.choices[self.chosen].stage = stage;
                    self.look_into(ed, self.chosen);
                }
            }
            if edit.add(ui).clicked() {
                steps::open(ed, self.world.clone(), &self.choice().plan, self.inbox.clone());
            }
        });
        let editable = ready.as_ref().is_some_and(|f| f.preview.editable);
        if editable && self.remaining().is_some() {
            check_with(ui, &mut self.keep, "Save remaining steps in project", "").named("assistKeep");
        }
        self.links(ui, ed);
        self.findings(ui, now);
        self.refinement(ui, ed);
        self.last_row(ui, ed, ready)
    }
    fn links(&mut self, ui: &mut Ui, ed: &Editor) {
        // The last result, so that the box stays while the next one is worked out.
        let found = self.choice().found.as_ref().and_then(|f| f.as_ref().ok());
        let Some((step, count)) = found.and_then(|f| f.link()) else { return };
        let Some(item) = self.choices[self.chosen].plan.steps.get_mut(step) else { return };
        let mut on = item["linked"] == true;
        let text = format!("Include {} · step {}", copies(count as i64, "linked "), step + 1);
        if check_with(ui, &mut on, &text, "").named("assistLinked").clicked() {
            item["linked"] = on.into();
            self.look_into(ed, self.chosen);
        }
    }
    fn findings(&mut self, ui: &mut Ui, now: f64) {
        let slow = self.takes_time(ui, now);
        let (impact, color, text) = match (&self.problem, &self.choice().found) {
            (Some(problem), Some(Ok(found))) => (problem.clone(), theme::PROBLEM, &*found.findings),
            (Some(problem), Some(Err(e))) => (problem.clone(), theme::PROBLEM, &*e.0),
            (Some(problem), None) => (problem.clone(), theme::PROBLEM, ""),
            (_, Some(Err(e))) => ("This option needs a revision".into(), theme::PROBLEM, &*e.0),
            _ if slow => ("Checking the proposal…".into(), theme::MUTED, ""),
            (_, Some(Ok(found))) => (found.impact(), theme::ACCENT, &*found.findings),
            _ => (" ".into(), theme::MUTED, ""),
        };
        let impact_text = RichText::new(&impact).font(font(13.0, 600)).color(color);
        says(ui.add(egui::Label::new(impact_text).wrap()), "assistImpact", &impact);
        let below = HEIGHT + 8.0 + 34.0 + if self.asks_codex() { 28.0 } else { 0.0 };
        let height = (ui.available_height() - below - 8.0).max(98.0);
        reading(ui, "assistFindings", text, vec2(ui.available_width(), height));
    }
    /// Refinements go where the proposal came from.
    fn asks_codex(&self) -> bool {
        self.source == Source::Codex && self.choice().ready().is_some_and(|f| f.preview.editable)
    }
    fn refinement(&mut self, ui: &mut Ui, ed: &mut Editor) {
        if self.asks_codex() {
            let text = "Send two preview angles with refinement";
            check_with(ui, &mut self.angles, text, "").named("assistAngles");
        }
        ui.horizontal(|ui| {
            let refine = Button {
                text: "Refine",
                name: "assistRefine",
                kind: Kind::Boxed,
                enabled: !self.refining.running(),
                ..Button::default()
            };
            let width = beside(ui, &refine);
            let hint = "Try another variation…";
            let field = field(ui, "assistFollowup", &mut self.followup, hint, width);
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if refine.add(ui).clicked() || (entered && !self.refining.running()) {
                self.refine(ed);
                if entered {
                    field.request_focus();
                }
            }
        });
    }
    fn refine(&mut self, ed: &mut Editor) {
        self.problem = None;
        let prompt = self.followup.trim().to_owned();
        if prompt.is_empty() {
            self.problem = Some("Enter a refinement first.".into());
            return;
        }
        let ready = self.choice().ready().cloned();
        let plan = self.choice().selected();
        if self.source == Source::Codex {
            let error = match &self.choice().found {
                Some(Err(e)) => json!({"validationError": short(&e.0, 1024)}),
                _ => json!({}),
            };
            let report = ready.as_ref().map_or(error, |f| f.preview.report.clone());
            let angles = ready.filter(|f| self.angles && f.preview.editable);
            let request = codex::Refinement { prompt, plan, report, palette: self.palette.clone(), angles };
            codex::refine(ed, request, self.inbox.clone());
            return;
        }
        let world = self.world.clone();
        self.refining = ed.task(move || match ready.filter(|f| f.preview.editable) {
            Some(found) => planner::follow_up(&found.preview.model, &prompt, &plan),
            None => planner::plans(&world, &prompt, Some(&plan)),
        });
    }
    fn last_row(&mut self, ui: &mut Ui, ed: &mut Editor, ready: Option<Arc<Found>>) -> bool {
        let enabled = ready.is_some() && !self.refining.running();
        // The last known words, so the button does not blink while it is worked out again.
        let known = self.choice().found.as_ref().and_then(|f| f.as_ref().ok());
        let action = known.map_or("Apply".into(), |f| f.action());
        let mut stays = true;
        let mut apply = false;
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 34.0));
        let discard =
            Button { text: "Discard", name: "assistDiscard", kind: Kind::Boxed, ..Button::default() };
        let left = Rect::from_min_size(row.min, vec2(discard.width(ui) + 26.0, row.height()));
        if discard.show(ui, left).clicked() {
            stays = false;
        }
        let button = Button {
            text: &action,
            name: "assistApply",
            kind: Kind::Primary,
            font: font(13.0, 700),
            enabled,
            ..Button::default()
        };
        let right = Rect::from_min_max(pos2(left.max.x + 8.0, row.min.y), row.max);
        apply |= says(button.show(ui, right), "assistApply", &action).clicked();
        // Enter belongs to a control that has the focus, or that just had it.
        let free = ui.memory(|m| m.focused()).is_none() && self.problem.is_none();
        apply |= enabled && free && self.followup.is_empty() && entered(ui);
        if let (true, Some(found)) = (apply && enabled, ready) {
            stays = self.approve(ed, found);
        }
        stays && self.approved.is_none()
    }
    /// The steps that are left out, when there is a point in keeping them.
    fn remaining(&self) -> Option<Plan> {
        let choice = self.choice();
        (choice.stage > 0).then(|| plan_file::remaining(&self.world, &choice.plan, choice.stage))?
    }
    fn saved(&self) -> Option<Vec<u8>> {
        let rest = self.remaining().filter(|_| self.keep)?;
        Some(rest.to_value().to_string().into_bytes())
    }
    /// False when it can be applied now.
    fn approve(&mut self, ed: &mut Editor, found: Arc<Found>) -> bool {
        if let Some(rest) = self.saved().filter(|_| found.preview.editable) {
            if rest.len() > MOST_PENDING {
                self.problem = Some("Use a smaller plan before saving remaining steps.".into());
                return true;
            }
            if self.source != Source::Commission && ed.world.extensions.contains_key(PENDING) {
                let text = "Replace the remaining steps of the previous commission?";
                let message = Message::new("Continue later", text).buttons("Replace", "Cancel").careful();
                let inbox = self.inbox.clone();
                ed.ask(message.id("assistLater"), move |_, answer| {
                    if answer == Answer::Yes {
                        inbox.replace(Some(News::Agreed));
                    }
                });
                return true;
            }
        }
        self.approved = Some(found);
        false
    }
}
impl Dialog for Review {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Strata Assist · Review proposal".into()
    }
    fn size(&self) -> Vec2 {
        vec2(1240.0, 762.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let now = ui.input(|i| i.time);
        self.ctx = Some(ui.ctx().clone());
        self.receive(ed, now);
        if self.approved.is_some() {
            return false;
        }
        let (_, all) = ui.allocate_space(ui.available_size());
        let edge = all.max.x - SIDE;
        let left = Rect::from_min_max(all.min, pos2(edge - 32.0, all.max.y));
        let right = Rect::from_min_max(pos2(edge, all.min.y), all.max);
        vertical_line(ui, edge - 16.0, all.min.y - 16.0..all.max.y + 16.0, theme::LINE);
        let column = |ui: &mut Ui, rect: Rect, name: &str| {
            let mut column = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
            column.set_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
            column
        };
        self.left(&mut column(ui, left, "left"), ed, now);
        self.right(&mut column(ui, right, "right"), ed, now)
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.second = None;
        let Some(found) = self.approved.take() else { return };
        let ctx = self.ctx.take();
        let route = move |ed: &mut Editor, found: &Found| {
            if let (Some(route), Some(ctx)) = (found.preview.routes.last(), ctx) {
                show_route(ed, &ctx, route);
            }
        };
        if !found.preview.editable {
            return route(ed, &found);
        }
        let (rest, continuing) = (self.saved(), self.source == Source::Commission);
        let revised = found.preview.plan != self.first;
        let empty = starts_empty(ed);
        let name = format!("Assist · {}", self.choice().title());
        let applied = found.clone();
        let change = |w: &mut World| {
            accept(w, &found.preview)?;
            let extensions = w.extensions_mut();
            if let Some(rest) = rest {
                extensions.insert(PENDING.into(), Tag::Bytes(rest));
            } else if continuing {
                extensions.remove(PENDING);
            }
            Ok(())
        };
        ed.apply_then(&name, change, move |ed| {
            let preview = &applied.preview;
            link::applied(ed, revised, preview.plan.steps.len(), preview.report.clone());
            super::say(ed, "Applied in one edit. Use Ctrl+Z in the viewport to undo.");
            if ed.tab != Tab::Assist {
                ed.toast("Applied in one edit   ·   Ctrl+Z to undo");
            }
            let area = if empty { ed.tools.shown_bounds(&ed.world) } else { preview.extent };
            if empty {
                ed.look_from(-2.62, 0.49);
            }
            if area.valid() {
                ed.tools.camera.fit(area, None, &ed.tools.planes, false);
            }
            route(ed, &applied);
        });
    }
}
