//! What signs, banners, chests, frames, stands and displays hold: the panel that edits them,
//! and the captions over the build.

mod art;
mod captions;
mod fields;
mod forms;
mod lighting;
mod panel;

use super::editor::Editor;
use super::outline::Eye;
use strata_core::Pos;
use strata_details::inspect::Target;

#[derive(Default)]
pub struct State {
    /// Objects and blocks with contents have captions in the view.
    pub labels: bool,
    /// What the open panel says about its changes.
    pub said: Said,
    captions: captions::Captions,
    art: art::Art,
}
/// The change list of the panel, and its message or problem.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub changes: String,
    pub message: String,
}
impl Said {
    fn remember(&mut self, changes: &str, message: &str) {
        for (kept, now) in [(&mut self.changes, changes), (&mut self.message, message)] {
            if kept != now {
                *kept = now.to_owned();
            }
        }
    }
}
/// Open the panel for an object, or for a cell and what is in it.
pub fn inspect(ed: &mut Editor, object: Option<usize>, cell: Pos) {
    let normal = ed.tools.aim().hit.filter(|h| h.on_block()).map(|h| h.normal);
    panel::open(ed, Some(Target { cell, normal, object }));
}
/// Open the panel for whatever is selected, or for new furniture.
pub fn furnish(ed: &mut Editor) {
    panel::open(ed, None);
}
/// Dots and captions over the build.
pub fn overlay(ed: &Editor, painter: &egui::Painter, eye: &Eye) {
    ed.details.captions.draw(ed, painter, eye, ed.details.labels);
}
