//! What floats over the view: the bar at the top left, the hotbar and short notes.

use super::commands::{CAMERAS, WORKPLANES};
use super::controls::Number;
use super::editor::{Editor, Frame};
use super::icons::{self, Icon};
use super::theme::{self, font};
use super::widgets::{Button, Name, icon_button, line, tip, vertical_line};
use super::{dialogs, menu};
use egui::{Align2, Color32, CursorIcon, Event, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use strata_core::Id;
use strata_core::LIMIT;
use strata_edit::camera::Mode;

pub fn show(ed: &mut Editor, ui: &mut Ui, _: &Frame) {
    if ed.play.is_none() {
        view_bar(ed, ui);
    }
    let bar = hotbar(ed, ui);
    toast(ed, ui, bar.min.y);
}

/// How much of the bar fits.
struct Room {
    camera: bool,
    speed: Option<String>,
}
fn view_bar(ed: &mut Editor, ui: &mut Ui) {
    let area = ui.max_rect();
    let camera = &ed.tools.camera;
    let (free, mode, speed) = (camera.free(), camera.mode, camera.speed);
    let planes = ed.tools.planes;
    let plane = ["YZ", "XZ", "XY"][planes.axis];
    let letter = ["X", "Y", "Z"][planes.axis];
    let clip =
        if planes.cut && planes.axis != 1 { format!("Y ≤ {}", planes.origin.y) } else { "Clip Y".into() };
    let depth = format!("{letter} {}", planes.depth());

    let camera = |on: bool| Button {
        text: if on { mode_name(mode) } else { "" },
        name: "cameraButton",
        icon: Some((Icon::Box, 17.0)),
        after: Some((Icon::Down, 13.0)),
        ..Button::default()
    };
    let text_width = |ui: &Ui, text: &str| {
        ui.painter().layout_no_wrap(text.to_owned(), font(13.0, 550), Color32::WHITE).size().x
    };
    let depth_width = (text_width(ui, &depth) + 32.0).max(72.0).ceil();
    let plane_width = text_width(ui, plane) + 13.0 + 6.0 + 20.0;
    let clip_width = text_width(ui, &clip) + 20.0;
    let measure = |ui: &Ui, room: &Room| {
        let speed = room.speed.as_ref().map_or(0.0, |t| text_width(ui, t) + 17.0 + 6.0 + 20.0 + 2.0);
        // Camera, speed, three switches, the plane and its depth, Clip Y, dividers and gaps.
        camera(room.camera).width(ui)
            + 20.0
            + speed
            + 3.0 * 34.0
            + plane_width
            + depth_width
            + clip_width
            + 45.0
    };
    let most = (area.width() - 150.0).max(454.0);
    let mut room = Room { camera: true, speed: free.then(|| format!("{speed} blocks/s")) };
    if measure(ui, &room) > most {
        room.speed = free.then(|| speed.to_string());
    }
    if measure(ui, &room) > most {
        room.camera = false;
    }
    if measure(ui, &room) > most {
        room.speed = None;
    }

    let bar = Rect::from_min_size(area.min + vec2(18.0, 18.0), vec2(measure(ui, &room), 40.0));
    // The bar itself takes clicks, so that none falls through to the build.
    ui.interact(bar, ui.scope_id().with("viewBar"), Sense::CLICK | Sense::DRAG);
    let edge = Stroke::new(1.0, theme::FLOAT_LINE);
    ui.painter().rect(bar, 8.0, theme::FLOAT, edge, StrokeKind::Inside);
    let mut x = bar.min.x + 4.0;
    let mut place = |width: f32| {
        let rect = Rect::from_min_size(Pos2::new(x, bar.min.y + 5.0), vec2(width, 30.0));
        x += width + 2.0;
        rect
    };
    let hint = if free {
        "Free cam  ·  F5\nWASD to fly. Space to rise. Shift to descend.\nCtrl + arrows to look. Alt + arrows to \
         move a selection.\nCtrl + scroll changes speed. F7 opens camera settings."
            .to_owned()
    } else {
        format!("Camera view  ·  {}", mode_name(mode))
    };
    let button = camera(room.camera);
    let rect = place(button.width(ui) + 20.0);
    let response = Button { tip: &hint, ..button }.show(ui, rect);
    menu::under(ed, &response, CAMERAS);
    if let Some(text) = &room.speed {
        let hint = "Free cam speed in blocks per second  ·  Ctrl + scroll\nCamera settings  ·  F7";
        let button = Button {
            text,
            name: "cameraSpeed",
            icon: Some((Icon::Speed, 17.0)),
            tip: hint,
            ..Button::default()
        };
        let rect = place(button.width(ui) + 20.0);
        if button.show(ui, rect).clicked() {
            dialogs::camera::open(ed);
        }
    }
    let divider = |ui: &Ui, rect: Rect| {
        vertical_line(ui, rect.center().x, bar.min.y + 10.0..bar.max.y - 10.0, theme::FLOAT_LINE);
    };
    divider(ui, place(9.0));
    if icon_button(ui, place(34.0), Icon::Grid, 17.0, ed.grid, true, "Toggle grid").clicked() {
        ed.grid ^= true;
    }
    if icon_button(ui, place(34.0), Icon::Sun, 17.0, ed.shadows, true, "Toggle shadows").clicked() {
        ed.shadows ^= true;
    }
    let hint = "Frame build or selection  ·  F";
    if icon_button(ui, place(34.0), Icon::Focus, 17.0, false, true, hint).clicked() {
        ed.tools.fit(&ed.world, false);
    }
    divider(ui, place(9.0));
    let button = Button {
        text: plane,
        name: "workplane",
        icon: Some((Icon::Down, 13.0)),
        tip: "Change the drawing plane without rotating the camera. Use F2, F3 or F4 to align.",
        ..Button::default()
    };
    let response = button.show(ui, place(plane_width));
    menu::under(ed, &response, WORKPLANES);
    let (before, mut value) = (format!("{letter} "), f64::from(planes.depth()));
    let number = Number {
        name: "workplaneCoordinate",
        before: &before,
        range: f64::from(-LIMIT)..=f64::from(LIMIT),
        centered: true,
        live: true,
        tip: "Workplane coordinate  ·  [ and ]   ·   Hold Ctrl to target the grid",
        ..Number::default()
    };
    number.show_at(ui, &mut value, Some(place(depth_width)));
    if value as i32 != planes.depth() {
        ed.tools.planes.set_depth(value as i32);
    }
    let hint = format!(
        "Hide blocks above Y {}  ·  Y\nBrushes, shapes and connected fill skip hidden blocks.\nPastes must fit \
         below the cut. Selection commands use their full bounds.\nChange the height in the workplane menu.",
        planes.origin.y
    );
    let button = Button { text: &clip, name: "clipY", checked: planes.cut, tip: &hint, ..Button::default() };
    if button.show(ui, place(clip_width)).clicked() {
        ed.tools.planes.cut ^= true;
    }
}
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Free => "Free cam",
        Mode::Perspective => "Perspective",
        Mode::Orthographic => "Orthographic",
    }
}

/// The size of one slot in a view of this size.
pub fn slot_size(view: egui::Vec2) -> f32 {
    (view.x / 11.0).min(view.y / 12.0).floor().clamp(42.0, 66.0)
}
/// A picture of a block, drawn at exactly the pixels it gets.
pub fn block_icon(ed: &Editor, ui: &Ui, id: Id, center: Pos2, side: f32, tint: Color32) {
    let scale = ui.ctx().pixels_per_point();
    let pixels = (side * scale).round().max(1.0);
    let key = egui::Id::unique(("block", id, pixels as u32, ed.assets.generation()));
    let texture: Option<egui::TextureHandle> = ui.data(|d| d.get_temp(key));
    let texture = texture.unwrap_or_else(|| {
        let picture = ed.assets.icon(id, pixels as u32);
        let size = [picture.width as usize, picture.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
        let made = ui.ctx().load_texture(id.name(), image, egui::TextureOptions::NEAREST);
        ui.data_mut(|d| d.insert_temp(key, made.clone()));
        made
    });
    let corner = ((center - vec2(side, side) / 2.0).to_vec2() * scale).round() / scale;
    let rect = Rect::from_min_size(corner.to_pos2(), vec2(pixels, pixels) / scale);
    ui.painter().image(texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), tint);
}
fn slot_id(slot: usize) -> egui::Id {
    egui::Id::unique("hotbar").with(slot)
}
/// Whether Tab reached one of the slots.
pub fn slot_has_keys(ui: &Ui) -> bool {
    ui.memory(|m| m.focused().is_some_and(|id| (0..9).any(|slot| slot_id(slot) == id)))
}
fn hotbar(ed: &mut Editor, ui: &mut Ui) -> Rect {
    let area = ui.max_rect();
    let side = slot_size(area.size());
    let corner = Pos2::new(area.center().x - 4.5 * side, area.max.y - side - 22.0).round();
    let bar = Rect::from_min_size(corner, vec2(9.0 * side, side));
    let playing = ed.play.is_some();
    if !playing {
        // No click falls through, also not beside the slots.
        ui.interact(bar, ui.scope_id().with("hotbar"), Sense::CLICK | Sense::DRAG);
    }
    let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(132, 155, 175, 125));
    let back = Color32::from_rgba_unmultiplied(16, 21, 28, 230);
    ui.painter().rect(bar, 10.0, back, edge, StrokeKind::Inside);
    for slot in 0..9 {
        let id = ed.tools.hotbar[slot];
        let rect = Rect::from_min_size(corner + vec2(slot as f32 * side, 0.0), vec2(side, side));
        let (mut hovered, mut focused) = (false, false);
        if !playing {
            let name = format!("slot{}", slot + 1);
            let r = ui.interact(rect, slot_id(slot), Sense::click());
            r.widget_info(|| {
                let label = format!("Slot {} · {}", slot + 1, id.title());
                egui::WidgetInfo::selected(egui::Role::Button, true, ed.tools.slot == slot, label)
            });
            (hovered, focused) = (r.hovered(), r.has_focus());
            // On the press, not the release, so it feels instant.
            let pressed = |b| hovered && ui.input(|i| i.pointer.button_pressed(b));
            if pressed(egui::PointerButton::Primary) || r.clicked() {
                ed.with(|tools, cx| tools.choose_slot(cx.world, slot));
            }
            let f = |e: &Event| {
                matches!(e, Event::Key { key: Key::F, pressed: true, repeat: false, modifiers, .. }
                    if modifiers.is_none())
            };
            if pressed(egui::PointerButton::Secondary) || focused && ui.input(|i| i.events.iter().any(f)) {
                super::blocks::toggle_favorite(ed, id);
            }
            if hovered {
                ed.hovered = Some(id);
            }
            let state: Vec<_> = id.given().iter().map(|(k, v)| format!("{k}={v}")).collect();
            let state = state.join(", ");
            let favorite = super::blocks::is_favorite(ed, id);
            let last =
                if favorite { "Right-click to remove from favorites" } else { "Right-click to favorite" };
            let state = if state.is_empty() { String::new() } else { format!("{state}\n") };
            let hint = format!("Slot {}   ·   {}\n{state}{last}", slot + 1, id.title());
            tip(r.on_hover_cursor(CursorIcon::PointingHand), &hint).named(&name);
        }
        let active = ed.tools.slot == slot;
        let (mut line_color, mut width) = (theme::rgb(0x39_3f_49), 1.0);
        let mut fill = theme::rgb(0x27_2b32);
        if hovered {
            (line_color, fill) = (theme::rgb(0x95_a4_b9), theme::rgb(0x3b_41_4b));
        }
        if active {
            (line_color, width, fill) = (theme::rgb(0x73_ef_ca), 1.8, theme::rgb(0x25_47_3f));
        }
        if focused {
            (line_color, width) = (theme::rgb(0xc1_dd_ff), 2.0);
        }
        let tile = rect.shrink(3.0);
        ui.painter().rect(tile, 6.0, fill, Stroke::new(width, line_color), StrokeKind::Inside);
        block_icon(ed, ui, id, rect.center() + vec2(1.0, 3.0), side - 17.0, Color32::WHITE);
        let color = if active { theme::rgb(0x73_ef_ca) } else { theme::rgb(0xbc_c7_d5) };
        let at = rect.min + vec2(8.0, 3.0);
        line(ui, at, Align2::LEFT_TOP, &(slot + 1).to_string(), font(11.0, 700), color, 20.0);
        if active {
            let mark = Rect::from_center_size(Pos2::new(rect.center().x, rect.max.y - 6.5), vec2(17.0, 3.0));
            ui.painter().rect_filled(mark, 1.5, color);
        }
        if super::blocks::is_favorite(ed, id) {
            star(ui, rect.right_top() + vec2(-11.0, 11.0));
        }
    }
    bar
}
/// Marks a favorite.
pub fn star(ui: &Ui, center: Pos2) {
    ui.painter().circle_filled(center, 7.5, theme::rgb(0x18_1e_25));
    icons::paint(ui, Icon::Star, center, 11.0, theme::GOLD);
}

fn toast(ed: &mut Editor, ui: &Ui, above: f32) {
    let now = ui.input(|i| i.time);
    let Some(note) = &mut ed.note else { return };
    let age = now - *note.since.get_or_insert(now);
    let left = note.seconds - age;
    if left <= 0.0 {
        ed.note = None;
        return;
    }
    // It stands still, then fades, so frames are drawn only at its end.
    let fade = if ed.tools.settings.reduce_motion { 0.0 } else { 0.12 };
    let part = if left < fade { (left / fade) as f32 } else { 1.0 };
    let wait = if left > fade { left - fade } else { 0.0 };
    ui.ctx().request_repaint_after_secs(wait as f32);
    let area = ui.max_rect();
    let most = (area.width() - 48.0).clamp(120.0, 680.0) - 38.0;
    let color = theme::rgb(0xe5_ff_f7);
    let mut job = egui::text::LayoutJob::simple(note.text.clone(), font(13.0, 400), color, most);
    job.halign = egui::Align::Center;
    let galley = ui.painter().layout_job(job);
    let size = galley.size() + vec2(32.0, 18.0);
    let rect = Rect::from_center_size(Pos2::new(area.center().x, above - 13.0 - size.y / 2.0), size);
    let back = Color32::from_rgba_unmultiplied(15, 22, 30, 242).gamma_multiply(part);
    let edge = Stroke::new(1.0, theme::rgb(0x46_6a_61).gamma_multiply(part));
    ui.painter().rect(rect, 7.0, back, edge, StrokeKind::Inside);
    let at = Pos2::new(rect.center().x, rect.min.y + 9.0);
    ui.painter().galley_with_override_text_color(at, galley, color.gamma_multiply(part));
}
