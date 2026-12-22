//! Move the selection by a number of blocks.

use super::bounds::{coordinates, mark};
use crate::gui::controls::muted;
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use egui::Ui;
use strata_core::{LIMIT, Pos, coords};
use strata_edit::MINT;

struct Shift(Pos);

pub fn open(ed: &mut Editor) {
    if ed.world.selection.is_none() {
        return ed.toast("Select a region first  ·  V");
    }
    ed.show_dialog(Shift(Pos::ZERO));
}
impl Dialog for Shift {
    fn id(&self) -> &'static str {
        "moveDialog"
    }
    fn title(&self) -> String {
        "Move by offset".into()
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let Some(area) = ed.world.selection else { return false };
        let range = |axis: usize| -LIMIT - area.lo[axis]..=LIMIT - area.hi[axis];
        coordinates(ui, ed.dialogs.fresh, ["moveX", "moveY", "moveZ"], &mut self.0, range);
        muted(ui, &format!("New origin    {}", coords(area.lo + self.0, "  ")));
        mark(ed, "shift", [area.moved(self.0)], MINT);
        match (Footer { primary: "Move", ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let by = self.0;
                if by != Pos::ZERO {
                    ed.with(|tools, cx| tools.move_selection(cx, by));
                }
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove("shift");
    }
}
