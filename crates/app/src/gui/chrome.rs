//! The fixed parts of the window: header, tool rail and status bar.

use super::commands::{self, EXPORT, MENUS};
use super::editor::{Editor, Frame, WindowAction};
use super::icons::{self, Icon};
use super::menu;
use super::theme::{self, font};
use super::widgets::{Button, Kind, Name, horizontal_line, icon_button, line, square, tip, vertical_line};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use strata_core::amount;
use strata_core::dims;
use strata_edit::Tool;
use strata_platform::Caption;

pub const HEADER: f32 = 58.0;
pub const RAIL: f32 = 72.0;
pub const STATUS: f32 = 33.0;
const CAPTION_BUTTON: f32 = 46.0;

/// Where the header can be clicked. The rest of it moves the window.
#[derive(Debug, Default)]
pub struct Header {
    /// The header is the title bar, with buttons to close the window and so on.
    pub ours: bool,
    controls: Vec<Rect>,
    maximize: Option<Rect>,
    /// Alt was pressed alone, or with the letter of a menu.
    pub open: Option<usize>,
}
impl Header {
    pub fn begin(&mut self) {
        self.controls.clear();
        self.maximize = None;
    }
    pub fn caption(&self, scale: f64) -> Caption {
        let n = |v: f32| (f64::from(v) * scale).round() as i32;
        let pixels = |r: &Rect| [n(r.min.x), n(r.min.y), n(r.max.x) - n(r.min.x), n(r.max.y) - n(r.min.y)];
        Caption {
            height: n(HEADER),
            controls: self.controls.iter().map(pixels).collect(),
            maximize: self.maximize.as_ref().map_or([0; 4], pixels),
        }
    }
}

pub fn header(ed: &mut Editor, ui: &mut Ui, frame: &Frame) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, theme::HEADER);
    let y = area.center().y;
    let buttons = if ed.header.ours { 3.0 * CAPTION_BUTTON } else { 0.0 };
    // Where the window's own buttons take space, the rest gives way a little earlier.
    let free = area.width() - buttons;
    let mut x = area.min.x + 18.0;
    icons::paint(ui, Icon::Logo, Pos2::new(x + 13.0, y), 26.0, Color32::WHITE);
    x += 35.0;
    if free >= 1082.0 {
        let at = Pos2::new(x, y);
        x = line(ui, at, Align2::LEFT_CENTER, "Strata", font(20.0, 750), theme::BRIGHT, 200.0).max.x + 19.0;
        vertical_line(ui, x, 11.0..47.0, theme::LINE);
        x += 13.0;
    }
    let mut menus = Vec::new();
    let open = ed.header.open.take();
    for (i, (name, list)) in MENUS.iter().enumerate() {
        let id = ui.scope_id().with(*name);
        let up = egui::Popup::is_id_open(ui.ctx(), id.with("popup"));
        let button = Button { text: name, checked: up, ..Button::default() };
        let rect = Rect::from_min_size(Pos2::new(x, y - 15.0), vec2(button.width(ui) + 20.0, 30.0));
        let response = button.show(ui, rect);
        if open == Some(i) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
        }
        ed.header.controls.push(rect);
        x = rect.max.x + 3.0;
        menus.push((response, *list));
    }
    menu::bar(ed, ui, &menus);

    let small = free < 962.0;
    let mut right = area.max.x - if ed.header.ours { 8.0 + buttons } else { 16.0 };
    let mut place = |width: f32, height: f32, gap: f32| {
        let rect = Rect::from_min_size(Pos2::new(right - width, y - height / 2.0), vec2(width, height));
        right = rect.min.x - gap;
        rect
    };
    let export = place(if small { 35.0 } else { 106.0 }, 35.0, 9.0);
    let save = place(if small { 35.0 } else { 87.0 }, 35.0, 14.0);
    let (redo, undo) = (place(34.0, 34.0, 5.0), place(34.0, 34.0, 10.0));
    let play = place(71.0, 30.0, 10.0);
    vertical_line(ui, save.min.x - 8.0, 11.0..47.0, theme::LINE);
    ed.header.controls.extend([export, save, redo, undo, play]);
    let text = |t| if small { "" } else { t };
    let export = Button {
        text: text("Export"),
        name: "Export",
        icon: Some((Icon::Export, 18.0)),
        kind: Kind::Primary,
        font: font(13.0, 700),
        tip: "Export the build, selection, image or plan",
        ..Button::default()
    }
    .show(ui, export);
    menu::under(ed, &export, EXPORT);
    let save = Button {
        text: text("Save"),
        name: "Save",
        icon: Some((Icon::Save, 18.0)),
        kind: Kind::Boxed,
        tip: "Save project   ·   Ctrl+S",
        ..Button::default()
    }
    .show(ui, save);
    if save.clicked() {
        ed.save(false);
    }
    let play = Button {
        text: "Play",
        icon: Some((Icon::Play, 16.0)),
        kind: Kind::Boxed,
        icon_color: Some(theme::ACCENT),
        tip: "Build in first person  ·  F6\nEsc pauses. Press F6 again to return with your edits.",
        ..Button::default()
    }
    .show(ui, play);
    if play.clicked() {
        super::play::toggle(ed);
    }
    for (id, rect) in [("undo", undo), ("redo", redo)] {
        let c = commands::find(id).expect("a command");
        let enabled = (c.when)(ed);
        let hint = if enabled { format!("{}   ·   {}", (c.text)(ed), c.keys) } else { c.why.to_owned() };
        let icon = c.icon.map(|i| (i, 18.0));
        if (Button { icon, enabled, name: id, tip: &hint, ..Button::default() }).show(ui, rect).clicked() {
            (c.run)(ed);
        }
    }
    document_name(ed, ui, x, play.rect.min.x, y);
    if ed.header.ours {
        caption_buttons(ed, ui, frame);
    }
}
/// The name of the project between the menus and Play. It opens the details.
fn document_name(ed: &mut Editor, ui: &mut Ui, from: f32, to: f32, y: f32) {
    let room = (to - from - 34.0).min(260.0) - 24.0;
    if room < 30.0 {
        return;
    }
    let dot = if ed.modified() { "  •" } else { "" };
    let text = format!("{}{dot}", middle_cut(ui, ed.title(), room - if dot.is_empty() { 0.0 } else { 16.0 }));
    let button = Button { text: &text, icon: Some((Icon::Box, 16.0)), ..Button::default() };
    let rect = Rect::from_center_size(Pos2::new((from + to) / 2.0, y), vec2(button.width(ui) + 20.0, 30.0));
    let unsaved = if ed.modified() { "  ·  Unsaved changes" } else { "" };
    let hint = format!("{}{unsaved}\nEdit project details", ed.title());
    ed.header.controls.push(rect);
    if (Button { name: "Project details", tip: &hint, ..button }).show(ui, rect).clicked() {
        super::dialogs::project::open(ed);
    }
}
/// A name on one line. A long one keeps its beginning and its end.
fn middle_cut(ui: &Ui, text: &str, width: f32) -> String {
    let fits =
        |t: &str| ui.painter().layout_no_wrap(t.to_owned(), font(13.0, 550), theme::TEXT).size().x <= width;
    let letters: Vec<char> = text.chars().take(400).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let whole = String::from_iter(&letters);
    if fits(&whole) {
        return whole;
    }
    let cut = |n: usize| {
        let (head, tail) = (n.div_ceil(2), n / 2);
        letters[..head].iter().chain(&['…']).chain(&letters[letters.len() - tail..]).collect::<String>()
    };
    let (mut few, mut many) = (0, letters.len() - 1);
    while few < many {
        let n = (few + many).div_ceil(2);
        if fits(&cut(n)) { few = n } else { many = n - 1 }
    }
    cut(few)
}
/// Minimize, maximize and close, as Windows draws them.
fn caption_buttons(ed: &mut Editor, ui: &mut Ui, frame: &Frame) {
    let area = ui.max_rect();
    let color = if frame.active { theme::TEXT } else { theme::DISABLED };
    for (i, name) in ["Minimize", "Maximize", "Close"].into_iter().enumerate() {
        let x = area.max.x - CAPTION_BUTTON * (3 - i) as f32;
        let rect = Rect::from_min_size(Pos2::new(x, area.min.y), vec2(CAPTION_BUTTON, HEADER));
        let (hover, down) = if i == 1 {
            // The system handles this one, so that its menu for arranging windows appears.
            ed.header.maximize = Some(rect);
            frame.maximize
        } else {
            ed.header.controls.push(rect);
            let r = ui.interact(rect, ui.scope_id().with(name), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            if r.clicked() {
                if i == 0 { ed.actions.push(WindowAction::Minimize) } else { ed.quit() }
            }
            (r.hovered(), r.is_pointer_button_down_on())
        };
        let red = theme::rgb(0xc4_2b_1c);
        let fill = match (i, hover, down) {
            (_, false, _) => Color32::TRANSPARENT,
            (2, _, true) => red.gamma_multiply(0.85),
            (2, ..) => red,
            (_, _, true) => theme::CONTROL,
            _ => theme::CONTROL_HOVER,
        };
        let p = ui.painter();
        p.rect_filled(rect, 0.0, fill);
        let stroke = Stroke::new(1.0, if i == 2 && hover { Color32::WHITE } else { color });
        let c = rect.center().round();
        let half = 5.0;
        match i {
            0 => drop(p.line_segment([c - vec2(half, 0.0), c + vec2(half, 0.0)], stroke)),
            1 if frame.maximized => {
                p.rect_stroke(square(c + vec2(-1.0, 1.0), 8.0), 1.0, stroke, StrokeKind::Middle);
                let (a, b) = (c + vec2(-2.0, -5.0), c + vec2(5.0, 2.0));
                p.line_segment([a, Pos2::new(b.x, a.y)], stroke);
                p.line_segment([Pos2::new(b.x, a.y), b], stroke);
            }
            1 => drop(p.rect_stroke(square(c, 10.0), 1.0, stroke, StrokeKind::Middle)),
            _ => {
                p.line_segment([c + vec2(-half, -half), c + vec2(half, half)], stroke);
                p.line_segment([c + vec2(half, -half), c + vec2(-half, half)], stroke);
            }
        }
    }
}

const TOOLS: [(Tool, Icon, &str); 12] = [
    (Tool::Select, Icon::Select, "Select two opposite corners"),
    (Tool::Hand, Icon::Hand, "Drag to orbit the build"),
    (Tool::Build, Icon::Build, "Right-click to place, left-click to break"),
    (Tool::Erase, Icon::Erase, "Remove blocks"),
    (Tool::Paint, Icon::Paint, "Change the material of existing blocks"),
    (Tool::Pick, Icon::Pick, "Sample a block and its state"),
    (Tool::Fill, Icon::Fill, "Replace connected matching blocks"),
    (Tool::Line, Icon::Line, "Draw between two points"),
    (Tool::Box, Icon::Box, "Build a rectangular volume"),
    (Tool::Cylinder, Icon::Cylinder, "Build an elliptical cylinder"),
    (Tool::Sphere, Icon::Sphere, "Build an ellipsoid"),
    (Tool::Detail, Icon::Settings, "Inspect or drag furniture"),
];
pub fn tool_icon(tool: Tool) -> Icon {
    match tool {
        Tool::Paste => Icon::Paste,
        _ => TOOLS.iter().find(|t| t.0 == tool).map_or(Icon::Build, |t| t.1),
    }
}
pub fn rail(ed: &mut Editor, ui: &mut Ui, _: &Frame) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, theme::WINDOW);
    let count = TOOLS.len() as f32;
    let height = ((area.height() - 7.0 - 16.0 - 48.0) / count - 2.0).clamp(38.0, 55.0).floor();
    let window = ui.ctx().content_rect().height();
    let side = if window < 730.0 {
        16.0
    } else if window < 820.0 {
        18.0
    } else {
        21.0
    };
    let mut y = area.min.y + 7.0;
    let middle = area.min.x + 36.0;
    for (i, (tool, icon, hint)) in TOOLS.into_iter().enumerate() {
        if i == 2 || i == 7 {
            horizontal_line(ui, area.min.x + 7.0..area.min.x + 65.0, y + 3.0, theme::LINE);
            y += 8.0;
        }
        let rect = Rect::from_min_size(Pos2::new(area.min.x + 7.0, y), vec2(58.0, height));
        let checked = ed.tools.tool() == tool;
        let hint = format!("{hint}  ·  {}", tool.letter());
        if (Button { name: tool.name(), checked, tip: &hint, ..Button::default() }).show(ui, rect).clicked() {
            ed.choose_tool(tool);
        }
        let color = if checked { theme::ICON_ON } else { theme::ICON };
        icons::paint(ui, icon, rect.center() - vec2(0.0, 8.0), side, color);
        let text = if checked { theme::CHECKED_TEXT } else { theme::RAIL };
        let at = Pos2::new(middle, rect.center().y + 7.0 + height * 0.14);
        line(ui, at, Align2::CENTER_CENTER, tool.name(), font(11.0, 550), text, 58.0);
        y += height + 2.0;
    }
    let help = square(Pos2::new(middle, area.max.y - 24.0), 34.0);
    if icon_button(ui, help, Icon::Help, 14.0, false, true, "Controls  ·  F1").clicked() {
        super::guide::open(ed);
    }
}

/// Words with the keys that do them, such as `[("Esc", "Done")]`.
type Hints = &'static [(&'static str, &'static str)];
fn hints(ed: &Editor) -> Hints {
    use strata_edit::tool::Gesture;
    let (tools, free) = (&ed.tools, ed.tools.camera.free());
    let target = tools.aim().hit.is_some();
    if ed.blocks.grid.mark.is_some() {
        return &[("Enter", "Equip"), ("F", "Favorite"), ("Esc", "Back")];
    }
    if ed.hovered.is_some() {
        return &[("Click", "Equip"), ("Right-click", "Favorite")];
    }
    match (tools.gesture(), tools.tool()) {
        (Gesture::Stroke(_), _) => &[("Release", "Finish"), ("Esc", "Cancel")],
        (_, Tool::Build) if free => &[("Left", "Break"), ("Right", "Place"), ("Middle drag", "Look")],
        (_, Tool::Build) => &[("Left", "Break"), ("Right", "Place"), ("Middle drag", "Orbit")],
        (_, Tool::Paste) if target => &[("R", "Rotate"), ("X / Z", "Mirror"), ("Esc", "Done")],
        (_, Tool::Select) if tools.anchor().is_some() => &[("Click", "Opposite corner"), ("Esc", "Cancel")],
        (_, Tool::Select) if target => &[("Click", "First corner"), ("N", "Exact bounds")],
        _ if free => &[("Right drag", "Look"), ("WASD", "Fly"), ("Space / Shift", "Up / down")],
        _ => &[("Right drag", "Orbit"), ("Middle drag", "Pan"), ("Scroll", "Zoom")],
    }
}
pub fn status(ed: &mut Editor, ui: &mut Ui, _: &Frame) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, theme::HEADER);
    let y = area.center().y;
    let small = || font(12.0, 400);
    let show = |ui: &Ui, x: f32, icon: Icon, color: Color32, text: &str| {
        icons::paint(ui, icon, Pos2::new(x + 7.5, y), 15.0, color);
        line(ui, Pos2::new(x + 23.0, y), Align2::LEFT_CENTER, text, small(), theme::TINY, 420.0).max.x
    };
    let divider = |ui: &Ui, x: f32| {
        vertical_line(ui, x + 12.0, area.min.y + 9.0..area.max.y - 9.0, theme::LINE);
        x + 25.0
    };
    let hover = |ui: &mut Ui, from: f32, to: f32, name: &str, text: &str| {
        let rect = Rect::from_x_y_ranges(from..=to, area.y_range());
        let r = ui.interact(rect, ui.scope_id().with(name), Sense::hover());
        tip(r, text).named(name);
    };
    let start = area.min.x + 17.0;
    let count = ed.world.count;
    let blocks = amount(count, "block");
    let end = show(ui, start, Icon::Box, theme::ACCENT, &blocks);
    hover(ui, start, end, "blockCount", &blocks);
    let x = divider(ui, end);
    let bounds = ed.world.bounds();
    let size = dims(if bounds.valid() { bounds.size() } else { strata_core::Pos::ZERO });
    let end = show(ui, x, Icon::Ruler, theme::ICON, &size);
    hover(ui, x, end, "buildSize", "Build dimensions in blocks   ·   X × Y × Z");
    let x = divider(ui, end);
    icons::paint(ui, Icon::Axis, Pos2::new(x + 7.5, y), 15.0, theme::ICON);
    let aim = ed.tools.aim();
    let cell = aim.hit.map(|_| aim.focus);
    // The digits all have the same width, so the numbers stand still while they change.
    let digit = ui.painter().layout_no_wrap("0".into(), small(), theme::TINY).size().x;
    let mut at = x + 23.0;
    for axis in 0..3 {
        let letter = ["X", "Y", "Z"][axis];
        line(ui, Pos2::new(at, y), Align2::LEFT_CENTER, letter, small(), theme::PLACEHOLDER, 20.0);
        let text = cell.map_or("—".into(), |p| p[axis].to_string());
        let slot = digit * text.len().max(5) as f32;
        line(ui, Pos2::new(at + 13.0, y), Align2::LEFT_CENTER, &text, small(), theme::TINY, 200.0);
        at += 13.0 + slot + 10.0;
    }
    hover(ui, x, at - 10.0, "coordinates", "Coordinates of the current tool target");

    let mut right = area.max.x - 16.0;
    for (key, verb) in hints(ed).iter().rev() {
        let text = line(ui, Pos2::new(right, y), Align2::RIGHT_CENTER, verb, small(), theme::TINY, 200.0);
        let width = ui.painter().layout_no_wrap((*key).into(), font(11.0, 550), theme::TEXT).size().x + 12.0;
        let cap = Rect::from_min_size(Pos2::new(text.min.x - 7.0 - width, y - 9.0), vec2(width, 18.0));
        let edge = Stroke::new(1.0, theme::CONTROL_LINE);
        ui.painter().rect(cap, 4.0, theme::CONTROL_OFF, edge, StrokeKind::Inside);
        line(ui, cap.center(), Align2::CENTER_CENTER, key, font(11.0, 550), theme::RAIL, width);
        right = cap.min.x - 16.0;
    }
    icons::paint(ui, Icon::Mouse, Pos2::new(right - 4.0, y), 15.0, theme::ICON);
    // The block under the pointer, not the empty cell that a new one would go into.
    let pointed = aim.hit.filter(|h| h.on_block()).map(|h| ed.tools.block_at(&ed.world, h.cell));
    if let Some(id) = ed.hovered.or(pointed).filter(|id| !id.is_air()) {
        let room = right - 22.0 - at;
        let rect = line(ui, Pos2::new(at, y), Align2::LEFT_CENTER, &id.title(), small(), theme::TINY, room);
        hover(ui, rect.min.x, rect.max.x, "blockName", id.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_on_one_line() {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert_eq!(middle_cut(ui, "Mill\r\nby the\tstream", 400.0), "Mill  by the stream");
            let cut = middle_cut(ui, &"begin\n end".repeat(9_000), 90.0);
            assert!(cut.starts_with("begin ") && cut.contains('…') && cut.ends_with(" end"), "{cut}");
        });
        out.textures_delta.clear();
    }
}
