//! Where the mirrors of the brushes stand. The view shows them while they are set.

use crate::gui::controls::{Number, check, note, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use crate::gui::widgets::{Button, Kind, Name};
use egui::{Rect, Ui, UiBuilder, Vec2, vec2};
use strata_core::LIMIT;
use strata_edit::mirror::Mirror;

struct Planes {
    /// What Cancel brings back.
    before: Option<Mirror>,
}
pub fn open(ed: &mut Editor) {
    let before = Some(ed.tools.settings.mirror);
    ed.show_dialog(Planes { before });
}
impl Dialog for Planes {
    fn id(&self) -> &'static str {
        "mirrorDialog"
    }
    fn title(&self) -> String {
        "Mirror planes".into()
    }
    fn size(&self) -> Vec2 {
        vec2(450.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        note(ui, "Use whole blocks for odd widths and half steps for even widths.", theme::TEXT);
        tiny(ui, "0 passes through block 0.  0.5 falls between blocks 0 and 1.");
        ui.add_space(2.0);
        let m = &mut ed.tools.settings.mirror;
        for (text, name, on, twice) in [
            ("Mirror X", "mirrorPlaneX", &mut m.x, &mut m.twice.x),
            ("Mirror Z", "mirrorPlaneZ", &mut m.z, &mut m.twice.z),
        ] {
            ui.horizontal(|ui| {
                let (_, place) = ui.allocate_space(vec2(82.0, 30.0));
                let place = Rect::from_center_size(place.center(), vec2(82.0, 20.0));
                let mut left = ui.new_child(UiBuilder::new().max_rect(place).id_salt(text));
                check(&mut left, on, text);
                let limit = f64::from(LIMIT);
                let mut at = f64::from(*twice) * 0.5;
                let field = Number {
                    name,
                    range: -limit..=limit,
                    step: 0.5,
                    decimals: 1,
                    live: true,
                    width: ui.available_width(),
                    ..Number::default()
                };
                field.show_float(ui, &mut at);
                *twice = (at * 2.0).round() as i32;
            });
        }
        let selection = ed.world.selection;
        let area = selection.unwrap_or_else(|| ed.world.bounds());
        if area.valid() {
            let text = if selection.is_some() { "Center on selection" } else { "Center on build" };
            let button = Button { text, kind: Kind::Boxed, ..Button::default() };
            let width = ui.available_width();
            if button.wide(ui, width).named("centerMirrors").clicked() {
                let middle = area.lo + area.hi;
                let twice = &mut ed.tools.settings.mirror.twice;
                (twice.x, twice.z) = (middle.x, middle.z);
            }
        }
        match Footer::default().show(ui) {
            Pressed::Primary => {
                self.before = None;
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
    fn closed(&mut self, ed: &mut Editor) {
        if let Some(before) = self.before {
            ed.tools.settings.mirror = before;
        }
    }
}
