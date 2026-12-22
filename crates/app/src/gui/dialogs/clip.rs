//! Hide everything above a height.

use crate::gui::controls::{Number, muted};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use egui::{Ui, Vec2};
use strata_core::LIMIT;

struct Clip(i32);

pub fn open(ed: &mut Editor) {
    let y = ed.tools.planes.origin.y;
    ed.show_dialog(Clip(y));
}
impl Dialog for Clip {
    fn id(&self) -> &'static str {
        "clipDialog"
    }
    fn title(&self) -> String {
        "Clip Y".into()
    }
    fn size(&self) -> Vec2 {
        Vec2::new(300.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        muted(ui, "Hide blocks above Y");
        let width = ui.available_width();
        Number { width, ..Number::whole("clipHeight", -LIMIT..=LIMIT) }.show(ui, &mut self.0);
        match (Footer { primary: "Apply", ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                (ed.tools.planes.origin.y, ed.tools.planes.cut) = (self.0, true);
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
}
