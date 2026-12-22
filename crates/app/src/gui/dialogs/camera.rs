//! How fast the camera turns and flies, and how wide it sees.

use crate::gui::controls::{Number, heading, muted, slider};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use egui::Ui;
use std::ops::RangeInclusive;
use strata_edit::camera::{Camera, FIELD_OF_VIEW, SENSITIVITY, SPEED};

struct Settings {
    values: [i32; 3],
}
type Row = (&'static str, &'static str, &'static str, RangeInclusive<i32>, &'static str);
const ROWS: [Row; 3] = [
    ("mouseSensitivity", "Mouse sensitivity", "%", SENSITIVITY, "Turn speed in orbit, Free cam and Play."),
    (
        "flightSpeed",
        "Free cam speed",
        " blocks/s",
        SPEED,
        "Hold Ctrl and scroll to adjust speed in the viewport.",
    ),
    (
        "fieldOfView",
        "Field of view",
        "°",
        FIELD_OF_VIEW,
        "Lower angles make blocks look larger in Free cam and Play.",
    ),
];
fn values(c: &Camera) -> [i32; 3] {
    [c.sensitivity, c.speed, c.field_of_view]
}
pub fn open(ed: &mut Editor) {
    let values = values(&ed.tools.camera);
    ed.show_dialog(Settings { values });
}
impl Dialog for Settings {
    fn id(&self) -> &'static str {
        "cameraDialog"
    }
    fn title(&self) -> String {
        "Camera settings".into()
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        for (value, (name, title, after, range, hint)) in self.values.iter_mut().zip(ROWS) {
            heading(ui, title);
            ui.horizontal(|ui| {
                let width = ui.available_width() - 118.0 - ui.spacing().item_spacing.x;
                slider(ui, &format!("{name}Slider"), value, range.clone(), width);
                Number { after, width: 118.0, ..Number::whole(name, range) }.show(ui, value);
            });
            muted(ui, hint);
            ui.add_space(6.0);
        }
        match (Footer { left: &[("Reset defaults", true)], ..Footer::default() }).show(ui) {
            Pressed::Left(_) => self.values = values(&Camera::default()),
            Pressed::Primary => {
                let c = &mut ed.tools.camera;
                [c.sensitivity, c.speed, c.field_of_view] = self.values;
                return false;
            }
            Pressed::Cancel => return false,
            Pressed::None => {}
        }
        true
    }
}
