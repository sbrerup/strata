//! What the tool in hand can be set to, below the library.

use super::commands;
use super::controls::{self, Number};
use super::dialogs;
use super::editor::Editor;
use super::icons::{self, Icon};
use super::theme::{self, font};
use super::widgets::{Button, Kind, Name, icon_button, line};
use egui::{Align2, Rect, Ui, UiBuilder, pos2, vec2};
use strata_core::dims;
use strata_edit::Tool;

/// One row from left to right.
enum Row {
    Hint(String),
    /// The same, smaller.
    Tiny(&'static str),
    Buttons(Vec<Action>),
    Check(&'static str, fn(&mut Editor) -> &mut bool),
    Brush,
    Shape,
    Height,
    Mirror,
}
struct Action {
    text: String,
    icon: Option<Icon>,
    name: &'static str,
    run: fn(&mut Editor),
}
fn action(text: impl Into<String>, name: &'static str, run: fn(&mut Editor)) -> Action {
    Action { text: text.into(), icon: None, name, run }
}
/// The same as the entry of a menu, in fewer words.
macro_rules! command {
    ($text:literal, $id:literal) => {
        action($text, $id, |ed| {
            if let Some(c) = commands::find($id).filter(|c| (c.when)(ed)) {
                (c.run)(ed);
            }
        })
    };
}

const GAP: f32 = 10.0;
const HEADER: f32 = 20.0;

fn rows(ed: &Editor) -> Vec<Row> {
    let free = ed.tools.camera.free();
    let hint = |text: &str| Row::Hint(text.to_owned());
    let rotate = || command!("Rotate", "rotate");
    let flip = || command!("Flip X", "mirrorX");
    match ed.tools.tool() {
        Tool::Select => {
            let Some(area) = ed.world.selection else {
                let bounds = command!("Set selection bounds…", "selectionBounds");
                return vec![
                    hint("Click two opposite corners in the viewport. Press N to enter exact coordinates."),
                    Row::Buttons(vec![Action { icon: Some(Icon::Edit), ..bounds }]),
                ];
            };
            let bounds = action(
                format!("{}   ·   Bounds", dims(area.size())),
                "selectionBounds",
                dialogs::bounds::open,
            );
            let part = command!("Save part…", "savePart");
            vec![
                Row::Buttons(vec![Action { icon: Some(Icon::Edit), ..bounds }]),
                Row::Buttons(vec![
                    command!("Copy", "copy"),
                    command!("Fill", "fillSelection"),
                    command!("Delete", "delete"),
                ]),
                Row::Buttons(vec![rotate(), flip(), command!("Stack…", "stackCopies")]),
                Row::Tiny(if free {
                    "Move with Alt + arrows or Alt + PgUp / PgDn"
                } else {
                    "Move with arrows and Page Up / Down"
                }),
                Row::Buttons(vec![
                    command!("Move by…", "moveByOffset"),
                    Action { icon: Some(Icon::Layers), ..part },
                ]),
            ]
        }
        Tool::Hand if free => vec![hint(
            "Left drag to orbit. Right drag to look around. Middle drag to pan. Use the arrows or WASD to \
             fly.",
        )],
        Tool::Hand => vec![hint(
            "Left drag to orbit. Middle drag to pan. Hold right mouse and use WASD, Q and E to fly. Press \
             F5 for free cam.",
        )],
        Tool::Pick => vec![hint(
            "Click a block to use its material and state. Alt-click samples from any drawing tool.",
        )],
        Tool::Fill => vec![hint(
            "Click a block to replace its connected neighbors of the same state. A selection limits the fill.",
        )],
        Tool::Build | Tool::Erase => vec![Row::Brush, Row::Shape, Row::Mirror],
        Tool::Paint => vec![
            Row::Check("Preserve compatible states", |ed| &mut ed.tools.settings.preserve_paint),
            Row::Brush,
            Row::Shape,
            Row::Mirror,
        ],
        Tool::Line => vec![hint("Click the first and the last block"), Row::Mirror],
        Tool::Box | Tool::Cylinder | Tool::Sphere => {
            vec![hint("Click two opposite corners"), Row::Height, Row::Mirror]
        }
        Tool::Paste => {
            let clipboard = &ed.tools.clipboard;
            let mut rows = vec![
                Row::Hint(format!("{}    ·    Click to stamp", dims(clipboard.size))),
                Row::Buttons(vec![action(
                    "Place by coordinates…",
                    "placeByCoordinates",
                    dialogs::paste_at::open,
                )]),
                Row::Check("Clear all gaps", |ed| &mut ed.tools.settings.include_air),
            ];
            if !clipboard.world.intent.is_empty() {
                rows.push(Row::Tiny("Explicit clear cells always apply"));
            }
            if !clipboard.world.parts.is_empty() {
                rows.push(Row::Check("Keep parts and links", |ed| &mut ed.tools.settings.include_parts));
            }
            rows.push(Row::Buttons(vec![rotate(), flip(), command!("Flip Z", "mirrorZ")]));
            rows
        }
        Tool::Detail => vec![
            Row::Hint(format!(
                "Click a block or object to edit it. Drag furniture to move. Hold {} while dragging to \
                 change height.",
                if free { "Q" } else { "Shift" }
            )),
            Row::Buttons(vec![command!("Furnishings and lighting…", "furnishings")]),
            Row::Check("Show detail labels", |ed| &mut ed.details.labels),
        ],
    }
}
fn text(ui: &Ui, text: &str, size: f32, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    ui.painter().layout(text.to_owned(), font(size, 400), color, width)
}
impl Row {
    fn height(&self, ui: &Ui, width: f32) -> f32 {
        match self {
            Self::Hint(t) => text(ui, t, 13.0, theme::MUTED, width).size().y.ceil(),
            Self::Tiny(t) => text(ui, t, 12.0, theme::TINY, width).size().y.ceil(),
            Self::Check(..) => 20.0,
            Self::Buttons(_) | Self::Brush | Self::Shape | Self::Height => 30.0,
            Self::Mirror => 34.0,
        }
    }
    fn show(self, ed: &mut Editor, ui: &mut Ui, rect: Rect) {
        let y = rect.center().y;
        let caption = |ui: &Ui, text: &str| {
            line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(13.0, 400), theme::MUTED, 200.0)
        };
        match self {
            Self::Hint(t) => {
                let galley = text(ui, &t, 13.0, theme::MUTED, rect.width());
                ui.painter().galley(rect.min, galley, theme::MUTED);
            }
            Self::Tiny(t) => {
                let galley = text(ui, t, 12.0, theme::TINY, rect.width());
                ui.painter().galley(rect.min, galley, theme::TINY);
            }
            Self::Buttons(all) => {
                let gap = 8.0;
                let width = (rect.width() - gap * (all.len() - 1) as f32) / all.len() as f32;
                for (i, a) in all.into_iter().enumerate() {
                    let at = pos2(rect.min.x + i as f32 * (width + gap), rect.min.y);
                    let icon = a.icon.map(|i| (i, 15.0));
                    let button =
                        Button { text: &a.text, icon, kind: Kind::Boxed, name: a.name, ..Button::default() };
                    if button.show(ui, Rect::from_min_size(at, vec2(width, rect.height()))).clicked() {
                        (a.run)(ed);
                    }
                }
            }
            Self::Check(text, flag) => {
                ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                    controls::check(ui, flag(ed), text);
                });
            }
            Self::Brush => brush(ed, ui, rect, caption(ui, "Brush size").max.x),
            Self::Shape => {
                caption(ui, "Shape");
                let mut right = rect.max.x;
                for (round, text, icon) in [(true, "Round", Icon::Sphere), (false, "Cube", Icon::Box)] {
                    let checked = ed.tools.settings.brush.round == round;
                    let button = Button {
                        text,
                        icon: Some((icon, 16.0)),
                        kind: Kind::Boxed,
                        checked,
                        ..Button::default()
                    };
                    let width = (button.width(ui) + 22.0).ceil();
                    let place = Rect::from_min_max(pos2(right - width, rect.min.y), pos2(right, rect.max.y));
                    if button.show(ui, place).clicked() {
                        ed.tools.settings.brush.round = round;
                    }
                    right -= width + 8.0;
                }
            }
            Self::Height => {
                let left = caption(ui, "Height / depth").max.x + 10.0;
                let field = Number {
                    centered: true,
                    tip: "Extends along the workplane normal when both corners share its coordinate",
                    ..Number::whole("shapeHeight", 1..=8192)
                };
                let place = Rect::from_min_size(pos2(left, rect.min.y), vec2(82.0, 30.0));
                let mut height = f64::from(ed.tools.settings.height);
                field.show_at(ui, &mut height, Some(place));
                ed.tools.settings.height = height as i32;
                let width = 24.0 + text(ui, "Hollow", 13.0, theme::TEXT, 100.0).size().x;
                let place = Rect::from_min_size(pos2(rect.max.x - width, y - 10.0), vec2(width + 1.0, 20.0));
                ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                    controls::check(ui, &mut ed.tools.settings.hollow, "Hollow");
                });
            }
            Self::Mirror => {
                caption(ui, "Mirror");
                mirror(ed, ui, rect);
            }
        }
    }
}
fn brush(ed: &mut Editor, ui: &mut Ui, rect: Rect, left: f32) {
    const HINT: &str = "Odd diameters keep the brush centered on one block";
    let radius = &mut ed.tools.settings.brush.radius;
    let place = Rect::from_min_max(pos2(rect.max.x - 53.0, rect.min.y), rect.max);
    let line = Rect::from_min_max(pos2(left + 6.0, rect.center().y - 12.0), place.left_bottom());
    let width = line.width() - 4.0;
    ui.scope_builder(UiBuilder::new().max_rect(line), |ui| {
        controls::slider(ui, "brushRadius", radius, 0..=24, width);
    });
    let mut size = f64::from(*radius * 2 + 1);
    let field = Number { step: 2.0, centered: true, tip: HINT, ..Number::whole("brushSize", 1..=49) };
    field.show_at(ui, &mut size, Some(place));
    // An even size becomes the odd one below it.
    *radius = (size as i32 - 1) / 2;
}
/// A plane at half steps, such as "12" or "-3.5".
pub fn half(twice: i32) -> String {
    format!("{:.*}", (twice % 2 != 0) as usize, f64::from(twice) * 0.5)
}
fn mirror(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let button = Rect::from_min_max(pos2(rect.max.x - 34.0, rect.min.y), rect.max);
    if icon_button(ui, button, Icon::Axis, 14.0, false, true, "Set mirror planes…").clicked() {
        dialogs::mirror::open(ed);
    }
    let m = &mut ed.tools.settings.mirror;
    let mut right = button.min.x - 8.0;
    for (axis, name, on, twice) in
        [("Z", "mirrorAtZ", &mut m.z, m.twice.z), ("X", "mirrorAtX", &mut m.x, m.twice.x)]
    {
        let at = half(twice);
        let label = if at.len() <= 6 { format!("{axis} {at}") } else { axis.to_owned() };
        let width = 24.0 + text(ui, &label, 13.0, theme::TEXT, 200.0).size().x;
        let place = Rect::from_min_size(pos2(right - width, rect.center().y - 10.0), vec2(width + 1.0, 20.0));
        let hint = format!("Mirror around {axis} = {at}. Use half steps between blocks.");
        ui.scope_builder(UiBuilder::new().max_rect(place).id_salt(name), |ui| {
            controls::check_with(ui, on, &label, &hint).named(name);
        });
        right -= width + 13.0;
    }
}

const SIDES: f32 = 17.0;
const TOP: f32 = 15.0;
const BOTTOM: f32 = 17.0;

/// How much room the options of this tool take.
pub fn height(ed: &Editor, ui: &Ui, width: f32) -> f32 {
    let inside = width - 2.0 * SIDES;
    let rows: f32 = rows(ed).iter().map(|row| GAP + row.height(ui, inside)).sum();
    TOP + HEADER + rows + BOTTOM
}
pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let area = ui.max_rect();
    let (left, right) = (area.min.x + SIDES, area.max.x - SIDES);
    let tool = ed.tools.tool();
    let mut y = area.min.y + TOP;
    let middle = y + HEADER / 2.0;
    icons::paint(ui, super::chrome::tool_icon(tool), pos2(left + 8.5, middle), 17.0, theme::ACCENT);
    let title = format!("{} tool", tool.name());
    line(ui, pos2(left + 26.0, middle), Align2::LEFT_CENTER, &title, font(15.0, 650), theme::TEXT, 220.0);
    let letter = tool.letter().to_string();
    line(ui, pos2(right, middle), Align2::RIGHT_CENTER, &letter, font(12.0, 400), theme::TINY, 40.0);
    y += HEADER;
    for row in rows(ed) {
        y += GAP;
        let height = row.height(ui, right - left);
        row.show(ed, ui, Rect::from_min_max(pos2(left, y), pos2(right, y + height)));
        y += height;
    }
}
