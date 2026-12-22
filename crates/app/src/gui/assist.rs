//! Assist: changes to the build from a short command, from the user's own Codex, or from an
//! agent on this computer such as Claude Code. Every one of them is reviewed in 3D first.

mod cards;
mod codex;
mod examples;
mod found;
mod link;
mod notes;
mod panel;
mod review;
mod steps;

pub use codex::{Client, Tell};
pub use link::{activated, allow, allowed, retry, share};

use super::editor::{Editor, Tab};
use super::theme::{self, font};
use super::widgets::Button;
use egui::{Response, Ui, Vec2};
use std::path::PathBuf;
use strata_assist::{Plan, plan_file};

const BUSY: &str = "Finish the current edit first.";

/// Where a proposal came from decides how it is refined, and what follows once it is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Commands,
    Codex,
    Agent,
    /// The steps that were left out of an earlier proposal.
    Commission,
}
#[derive(Default)]
pub struct State {
    link: link::Link,
    panel: panel::Panel,
    codex: codex::State,
}

/// Ctrl+K: look at the proposal that waits, or describe a change.
pub fn open(ed: &mut Editor) {
    if !ed.dialogs.any() {
        ed.show_tab(Tab::Assist);
        ed.assist.panel.opened = true;
    }
}
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    panel::show(ed, ui);
}
pub fn tick(ed: &mut Editor) {
    link::tick(ed);
    codex::tick(ed);
}
impl Editor {
    /// What a frame does before it draws, for a window that nobody sees.
    pub fn unseen(&mut self) {
        self.run_jobs();
        tick(self);
        self.tend();
    }
}
/// Another project was opened.
pub fn loaded(ed: &mut Editor) {
    ed.second = None;
    ed.assist.panel.forget();
    codex::give_up(ed);
    link::renew(ed);
}
/// An agent has read this project. The tab says so.
pub fn connected(ed: &Editor) -> bool {
    ed.assist.link.connected
}
/// An agent waits for the user to look at its proposal.
pub fn ready(ed: &Editor) -> bool {
    ed.assist.link.ready
}
/// What the panel says under its button.
fn say(ed: &mut Editor, text: &str) {
    ed.assist.panel.status = Some((text.to_owned(), false));
}
fn problem(ed: &mut Editor, text: impl Into<String>) {
    ed.assist.panel.status = Some((text.into(), true));
}

/// Look at what an agent proposes.
pub fn review_agent(ed: &mut Editor) {
    ed.assist.panel.status = None;
    if unfinished(ed) {
        return problem(ed, BUSY);
    }
    link::hush(ed);
    match ed.assist.link.take() {
        Ok(plan) => {
            let title: String = ed.world.title.chars().take(100).collect();
            let question = format!("Local agent proposal · {title}");
            review::open(ed, Source::Agent, question, vec![plan], vec![]);
        }
        Err(e) => {
            ed.show_tab(Tab::Assist);
            problem(ed, e.0);
        }
    }
}
fn unfinished(ed: &Editor) -> bool {
    ed.world.active.is_some() || ed.tools.busy() || ed.tools.waiting()
}
/// Look at a plan that was saved as a file.
pub fn review_file(ed: &mut Editor, path: PathBuf) {
    if unfinished(ed) || ed.play.is_some() {
        return ed.toast("Finish the current edit or Play session before reviewing a plan.");
    }
    ed.show_tab(Tab::Assist);
    ed.assist.panel.status = None;
    let project = ed.projects;
    ed.later(
        move || plan_file::open(&path),
        move |ed, plan| match plan {
            _ if ed.projects != project => {}
            Ok(plan) => review_plan(ed, plan),
            Err(e) => problem(ed, e.0),
        },
    );
}
fn review_plan(ed: &mut Editor, plan: Plan) {
    let question = format!("Local plan · {}", plan.title.as_deref().unwrap_or("Review changes"));
    review::open(ed, Source::Commands, question, vec![plan], vec![]);
}

/// Text to read and to copy from, in a box that scrolls. The first line and those after a gap
/// are headings.
fn reading(ui: &mut Ui, name: &str, text: &str, size: Vec2) -> Response {
    let (_, rect) = ui.allocate_space(size);
    let edge = egui::Stroke::new(1.0, theme::rgb(0x3c_46_53));
    ui.painter().rect(rect, 6.0, theme::TEXT_AREA, edge, egui::StrokeKind::Inside);
    let mut job = egui::text::LayoutJob::default();
    let mut heads = !text.starts_with('{');
    for line in text.split_inclusive('\n') {
        let (weight, color) = if heads { (600, theme::BRIGHT) } else { (400, theme::TEXT) };
        job.append(line, 0.0, egui::TextFormat::simple(font(13.0, weight), color));
        heads = line.trim().is_empty();
    }
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(1.0)).id_salt(name));
    let area = egui::ScrollArea::vertical().id_salt(name).auto_shrink(false);
    area.show(&mut inside, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(job).wrap().selectable(true));
        });
    });
    says(ui.interact(rect, ui.scope_id().with((name, "box")), egui::Sense::hover()), name, text)
}
/// What a button at the end of a row leaves for the rest.
pub(super) fn beside(ui: &Ui, button: &Button) -> f32 {
    (ui.available_width() - (button.width(ui) + 20.0).ceil() - ui.spacing().item_spacing.x).max(0.0)
}
/// A text that is found by its name and by what it says.
fn says(response: Response, name: &str, what: &str) -> Response {
    use super::widgets::Name;
    response.named(&format!("{name}: {what}")).named(name)
}
