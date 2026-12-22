//! The selection as numbers.

use crate::gui::controls::{Number, take_keys, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, line};
use egui::{Align2, Ui, Vec2, vec2};
use strata_core::{Area, LIMIT, Pos};
use strata_edit::{Color, MINT, Mark, Outline};

struct Bounds {
    /// The first corner and the opposite one, in any order.
    corners: [Pos; 2],
    /// Whether the box runs down from the first corner. A size of 1 does not show it.
    down: [bool; 3],
}
pub fn open(ed: &mut Editor) {
    let planes = &ed.tools.planes;
    let area = ed.world.selection.unwrap_or_else(|| ed.world.bounds());
    let area = if area.valid() { area } else { plane_box(planes.axis, planes.origin) };
    ed.show_dialog(Bounds { corners: [area.lo, area.hi], down: [false; 3] });
}
/// The piece of the work plane that a new selection starts with.
fn plane_box(axis: usize, origin: Pos) -> Area {
    let mut size = Pos::splat(10);
    size[axis] = 1;
    Area::sized(origin.min(Pos::splat(LIMIT - 10)), size)
}
/// Show a box in the view while a dialog talks about it.
pub(super) fn mark(ed: &mut Editor, name: &'static str, areas: impl IntoIterator<Item = Area>, color: Color) {
    let selection = ed.world.selection;
    // The selection has its own outline already.
    let areas = areas.into_iter().filter(|a| color != MINT || Some(*a) != selection);
    let mark = |area| Mark { outline: Outline::Cells(area), color, fill: 0.06, opacity: 1.0 };
    ed.marks.insert(name, areas.map(mark).collect());
}
/// X, Y and Z next to each other over the whole width. X takes the keys at first.
pub(super) fn coordinates(
    ui: &mut Ui,
    fresh: bool,
    names: [&str; 3],
    value: &mut Pos,
    range: impl Fn(usize) -> std::ops::RangeInclusive<i32>,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let part = (ui.available_width() + 14.0) / 3.0;
        for (axis, name) in names.into_iter().enumerate() {
            let (_, rect) = ui.allocate_space(vec2(18.0, HEIGHT));
            let letter = ["X", "Y", "Z"][axis];
            line(ui, rect.left_center(), Align2::LEFT_CENTER, letter, font(13.0, 550), theme::TEXT, 18.0);
            let field = Number { live: true, centered: true, ..Number::whole(name, range(axis)) };
            let (_, place) = ui.allocate_space(vec2(part - 32.0, HEIGHT));
            let response = field.show_in(ui, &mut value[axis], Some(place));
            if fresh && axis == 0 {
                take_keys(&response, &value[axis].to_string());
            }
            if axis < 2 {
                ui.add_space(14.0);
            }
        }
    });
}
impl Dialog for Bounds {
    fn id(&self) -> &'static str {
        "boundsDialog"
    }
    fn title(&self) -> String {
        "Selection bounds".into()
    }
    fn size(&self) -> Vec2 {
        vec2(520.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        const CAPTION: f32 = 116.0;
        let gap = 12.0;
        let width = (ui.available_width() - CAPTION - 3.0 * gap) / 3.0;
        let row = |ui: &mut Ui, text: &str, bold: bool, mut field: Box<dyn FnMut(&mut Ui, usize) + '_>| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let (_, rect) = ui.allocate_space(vec2(CAPTION, HEIGHT));
                let (font, color) =
                    if bold { (font(13.0, 650), theme::TEXT) } else { (font(13.0, 400), theme::MUTED) };
                line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font, color, CAPTION);
                (0..3).for_each(|axis| field(ui, axis));
            });
        };
        let letters = |ui: &mut Ui, axis: usize| {
            let (_, rect) = ui.allocate_space(vec2(width, HEIGHT - 10.0));
            let letter = ["X", "Y", "Z"][axis];
            line(ui, rect.center(), Align2::CENTER_CENTER, letter, font(15.0, 650), theme::TEXT, width);
        };
        row(ui, "", false, Box::new(letters));
        let fresh = ed.dialogs.fresh;
        for (corner, (text, names)) in self.corners.iter_mut().zip([
            ("First corner", ["firstX", "firstY", "firstZ"]),
            ("Opposite corner", ["oppositeX", "oppositeY", "oppositeZ"]),
        ]) {
            let field = |ui: &mut Ui, axis: usize| {
                let (_, place) = ui.allocate_space(vec2(width, HEIGHT));
                let number =
                    Number { live: true, centered: true, ..Number::whole(names[axis], -LIMIT..=LIMIT) };
                let response = number.show_in(ui, &mut corner[axis], Some(place));
                if fresh && names[axis] == "firstX" {
                    take_keys(&response, &corner[axis].to_string());
                }
            };
            row(ui, text, false, Box::new(field));
        }
        let [first, opposite] = &mut self.corners;
        let down = &mut self.down;
        let field = |ui: &mut Ui, axis: usize| {
            let (_, place) = ui.allocate_space(vec2(width, HEIGHT));
            let names = ["sizeX", "sizeY", "sizeZ"];
            let number =
                Number { live: true, centered: true, ..Number::whole(names[axis], 1..=2 * LIMIT + 1) };
            if opposite[axis] != first[axis] {
                down[axis] = opposite[axis] < first[axis];
            }
            let before = 1 + (opposite[axis] - first[axis]).abs();
            let mut size = before;
            number.show_in(ui, &mut size, Some(place));
            if size != before {
                // It grows in the direction that the box already has.
                let by = if down[axis] { 1 - size } else { size - 1 };
                opposite[axis] = (first[axis] + by).clamp(-LIMIT, LIMIT);
            }
        };
        row(ui, "Size in blocks", true, Box::new(field));
        tiny(ui, "Changing size keeps the first corner fixed.");

        let area = Area::new(self.corners[0], self.corners[1]);
        mark(ed, "bounds", [area], MINT);
        match (Footer { primary: "Select", ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                ed.with(|tools, cx| tools.select(cx.world, Some(area)));
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove("bounds");
    }
}
