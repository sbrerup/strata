//! The map of one level. The cells are one small picture, so a level of 512 × 512 cells costs
//! no more than a small one. The wheel zooms at the pointer, and dragging moves the map.

use super::rgb;
use crate::gui::theme::{self, font};
use crate::gui::viewport::notches;
use crate::gui::widgets::Name;
use egui::scroll_area::{DragScroll, ScrollSource};
use egui::{
    Align2, Color32, ColorImage, CursorIcon, Event, Galley, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2,
};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use strata_core::Id;
use strata_plan::layers::{
    BACKGROUND, GRID, LETTER, LayerIndex, LayerSheet, REFERENCE, axis_labels, color, dimmed, label_space,
    letters,
};

/// Room for the coordinates: left and top, right and bottom.
const EDGE: [Vec2; 2] = [vec2(58.0, 46.0), vec2(14.0, 14.0)];
const LARGEST: f32 = 48.0;
/// Cells get letters from this size on, and lines between all of them from the other.
const WITH_LETTERS: f32 = 10.0;
const WITH_LINES: f32 = 5.0;

#[derive(Default)]
pub struct Map {
    sheet: Arc<LayerSheet>,
    index: Arc<LayerIndex>,
    /// One pixel for a cell, and the highlighted state it was painted for.
    cells: Option<TextureHandle>,
    painted: Option<Id>,
    /// Physical pixels for a cell. None fits the level into the map.
    side: Option<i32>,
    now: i32,
    /// How far the map is scrolled, in points.
    offset: Vec2,
    /// Zoom from the buttons, around the middle.
    wanted: Option<bool>,
}
impl Map {
    pub fn take(&mut self, sheet: Arc<LayerSheet>, index: Arc<LayerIndex>) {
        (self.sheet, self.index, self.cells) = (sheet, index, None);
    }
    pub fn fit(&mut self) {
        (self.side, self.offset) = (None, Vec2::ZERO);
    }
    pub fn zoom(&mut self, larger: bool) {
        self.wanted = Some(larger);
    }
    /// Gives the state of a cell that was clicked, or air beside all of them.
    pub fn show(&mut self, ui: &mut Ui, size: Vec2, focus: Option<Id>, message: &str) -> Option<Id> {
        let (_, all) = ui.allocate_space(size);
        ui.painter().rect_filled(all, 6.0, rgb(BACKGROUND));
        ui.painter().rect_stroke(all, 6.0, Stroke::new(1.0, theme::LINE), StrokeKind::Inside);
        if !message.is_empty() || self.sheet.cells.is_empty() {
            let text = ui.painter().layout(message.into(), font(13.0, 400), theme::MUTED, size.x - 40.0);
            ui.painter().galley(all.center() - text.size() / 2.0, text, theme::MUTED);
            ui.interact(all, ui.scope_id().with("map"), Sense::hover()).named("layerMap");
            return None;
        }
        let scale = ui.ctx().pixels_per_point();
        let place = Rect::from_min_max(all.min + EDGE[0], all.max - EDGE[1]);
        let count = self.sheet.area.size();
        let count = vec2(count.x as f32, count.z as f32);
        let largest = (LARGEST * scale).round() as i32;
        let whole = (place.size() * scale / count).min_elem().floor() as i32;
        let whole = whole.clamp(1, largest);
        let before = self.side.unwrap_or(whole);
        let inner = ui.interact(place, ui.scope_id().with("map"), Sense::CLICK | Sense::DRAG);
        self.steer(ui, &inner, place, (before, largest), scale);
        self.now = self.side.unwrap_or(whole);

        // The same arithmetic gives the place of every cell and of its lines and letters.
        let side = self.now as f32 / scale;
        let full = count * side;
        let free = (place.size() - full).max(Vec2::ZERO) / 2.0;
        self.offset = self.offset.clamp(Vec2::ZERO, (full - place.size()).max(Vec2::ZERO));
        let origin = place.min + free - self.offset;
        let origin = pos2((origin.x * scale).round() / scale, (origin.y * scale).round() / scale);
        let map = Rect::from_min_size(origin, full);
        let seen = map.intersect(place);
        self.paint(ui, map, seen, side, focus);
        self.axes(ui, all, map, seen, side);
        self.bars(ui, place, full);

        let at = ui.input(|i| i.pointer.hover_pos()).filter(|p| seen.contains(*p) && inner.hovered());
        let lo = self.sheet.area.lo;
        let cell = |p: Pos2| {
            let c = ((p - origin) / side).floor().min(count - Vec2::splat(1.0));
            (lo.x + c.x as i32, lo.z + c.y as i32)
        };
        let over = at.map(cell);
        let id = over.map_or(Id::AIR, |(x, z)| self.sheet.at(x, z));
        if inner.dragged() {
            ui.set_cursor_icon(CursorIcon::Grabbing);
        } else {
            if !id.is_air() {
                ui.set_cursor_icon(CursorIcon::PointingHand);
            }
            if let Some(text) = over.and_then(|(x, z)| self.sheet.tooltip(x, z)) {
                beside_pointer(ui, &text);
            }
        }
        let clicked = inner.clicked();
        inner.named("layerMap");
        clicked.then_some(id)
    }
    /// Wheel, buttons and dragging.
    fn steer(
        &mut self,
        ui: &Ui,
        inner: &egui::Response,
        place: Rect,
        (now, largest): (i32, i32),
        scale: f32,
    ) {
        if inner.dragged() {
            self.offset -= inner.drag_delta();
        }
        let mut turned = 0.0;
        if inner.hovered() {
            ui.input(|i| {
                for event in &i.events {
                    if let Event::MouseWheel { unit, delta, .. } = event {
                        turned += notches(*unit, *delta, f64::from(scale));
                    }
                }
            });
        }
        let mut at = ui.input(|i| i.pointer.hover_pos()).unwrap_or(place.center());
        let mut steps = turned.round() as i32;
        if steps == 0 && turned != 0.0 {
            steps = turned.signum() as i32;
        }
        if let Some(larger) = self.wanted.take() {
            (steps, at) = (if larger { 1 } else { -1 }, place.center());
        }
        if steps == 0 {
            return;
        }
        let mut side = now;
        for _ in 0..steps.unsigned_abs().min(8) {
            side = if steps > 0 { (side * 3 / 2).max(side + 1) } else { side * 2 / 3 };
            side = side.clamp(1, largest);
        }
        if side == now {
            return;
        }
        // What is under the pointer stays there.
        let count = self.sheet.area.size();
        let full = vec2(count.x as f32, count.z as f32) * now as f32 / scale;
        let free = (place.size() - full).max(Vec2::ZERO) / 2.0;
        let cell = (at - place.min - free + self.offset) * scale / now as f32;
        let grown = vec2(count.x as f32, count.z as f32) * side as f32 / scale;
        let free = (place.size() - grown).max(Vec2::ZERO) / 2.0;
        self.offset = cell * side as f32 / scale + free - (at - place.min);
        self.side = Some(side);
    }
    fn paint(&mut self, ui: &Ui, map: Rect, seen: Rect, side: f32, focus: Option<Id>) {
        if self.cells.is_none() || self.painted != focus {
            let picture = picture(&self.sheet, &self.index, focus);
            self.painted = focus;
            match &mut self.cells {
                Some(cells) => cells.set(picture, TextureOptions::NEAREST),
                None => {
                    self.cells = Some(ui.ctx().load_texture("layer", picture, TextureOptions::NEAREST));
                }
            }
        }
        let Some(cells) = &self.cells else { return };
        let painter = ui.painter().with_clip_rect(seen.intersect(ui.clip_rect()));
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        painter.image(cells.id(), map, whole, Color32::WHITE);

        let lo = self.sheet.area.lo;
        let first = ((seen.min - map.min) / side).floor();
        let last = ((seen.max - map.min) / side).ceil();
        let thin = 1.0 / ui.ctx().pixels_per_point();
        let line = |world: i32| {
            Some(if world.rem_euclid(5) == 0 { 145 } else { 60 })
                .filter(|a| *a == 145 || side >= WITH_LINES)
                .map(|a| Color32::from_rgba_unmultiplied(7, 11, 16, a))
        };
        for i in first.x as i32..=last.x as i32 {
            if let Some(color) = line(lo.x + i) {
                let x = map.min.x + i as f32 * side;
                painter.rect_filled(Rect::from_x_y_ranges(x..=x + thin, seen.y_range()), 0.0, color);
            }
        }
        for i in first.y as i32..=last.y as i32 {
            if let Some(color) = line(lo.z + i) {
                let y = map.min.y + i as f32 * side;
                painter.rect_filled(Rect::from_x_y_ranges(seen.x_range(), y..=y + thin), 0.0, color);
            }
        }
        if side < WITH_LETTERS {
            return;
        }
        let ink = rgb(LETTER);
        let face = font(if side < 14.0 { 9.0 } else { 11.0 }, 550);
        let mut known: FxHashMap<Id, Option<Arc<Galley>>> = FxHashMap::default();
        for z in first.y as i32..last.y as i32 {
            for x in first.x as i32..last.x as i32 {
                let id = self.sheet.at(lo.x + x, lo.z + z);
                if id.is_air() {
                    continue;
                }
                let text = known.entry(id).or_insert_with(|| {
                    let text = letters(self.index.symbol(id));
                    let text = painter.layout_no_wrap(text, face.clone(), ink);
                    (text.size().x <= side - 1.0).then_some(text)
                });
                if let Some(text) = text {
                    let middle = map.min + (vec2(x as f32, z as f32) + Vec2::splat(0.5)) * side;
                    painter.galley(middle - text.size() / 2.0, text.clone(), ink);
                }
            }
        }
    }
    /// Coordinates at the upper and left edge of what is in sight.
    fn axes(&self, ui: &Ui, all: Rect, map: Rect, seen: Rect, side: f32) {
        let color = theme::rgb(0xb1_bd_cd);
        let area = self.sheet.area;
        let size = area.size();
        let cell = (side.floor() as i32).max(1);
        let painter = ui.painter();
        for i in axis_labels(area.lo.x, size.x, label_space(area), cell) {
            let x = map.min.x + (i as f32 + 0.5) * side;
            if (seen.min.x..=seen.max.x).contains(&x) {
                let at = pos2(x, seen.min.y - 9.0);
                let text = (area.lo.x + i).to_string();
                painter.text(at, Align2::CENTER_CENTER, text, font(11.0, 400), color);
            }
        }
        for i in axis_labels(area.lo.z, size.z, 15, cell) {
            let y = map.min.y + (i as f32 + 0.5) * side;
            if (seen.min.y..=seen.max.y).contains(&y) {
                let at = pos2(seen.min.x - 9.0, y);
                let text = (area.lo.z + i).to_string();
                painter.text(at, Align2::RIGHT_CENTER, text, font(11.0, 400), color);
            }
        }
        let bold = font(12.0, 700);
        let top = seen.min.y - 27.0;
        let middle = seen.center().x.min(all.max.x - 60.0).max(all.min.x + 60.0);
        painter.text(
            pos2(middle, top),
            Align2::CENTER_CENTER,
            "North ↑     X →",
            bold.clone(),
            theme::ACCENT,
        );
        painter.text(pos2(seen.min.x - 9.0, top), Align2::RIGHT_CENTER, "Z ↓", bold, theme::ACCENT);
    }
    /// Bars for scrolling when not everything fits. They take no room from the map.
    fn bars(&mut self, ui: &mut Ui, place: Rect, full: Vec2) {
        if full.x <= place.width() + 0.5 && full.y <= place.height() + 0.5 {
            return;
        }
        let rect = Rect::from_min_max(place.min, place.max + EDGE[1] - Vec2::splat(2.0));
        let more = rect.size() - place.size();
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("bars"));
        child.spacing_mut().scroll.floating = true;
        let source = ScrollSource { scroll_bar: true, drag: DragScroll::Never, mouse_wheel: false };
        let area = egui::ScrollArea::both()
            .id_salt("map")
            .auto_shrink(false)
            .scroll_source(source)
            .scroll_offset(self.offset);
        let out = area.show(&mut child, |ui| ui.allocate_space(full + more));
        self.offset = out.state.unclamped_offset();
    }
}
fn picture(sheet: &LayerSheet, index: &LayerIndex, focus: Option<Id>) -> ColorImage {
    let size = sheet.area.size();
    let shade = |id: Id| {
        let plain = color(index.symbol(id));
        rgb(if focus.is_some_and(|f| f != id) { dimmed(plain) } else { plain })
    };
    let colors: FxHashMap<Id, Color32> = sheet.types.iter().map(|(id, _)| (*id, shade(*id))).collect();
    let (ground, below) = (rgb(GRID), rgb(REFERENCE));
    // Neighbors are mostly the same block.
    let mut last = (Id::AIR, ground);
    let pixel = |(i, id): (usize, &Id)| {
        if id.is_air() {
            return if sheet.below.get(i).is_some_and(|b| !b.is_air()) { below } else { ground };
        }
        if *id != last.0 {
            last = (*id, colors.get(id).copied().unwrap_or(ground));
        }
        last.1
    };
    let pixels = sheet.cells.iter().enumerate().map(pixel).collect();
    ColorImage::new([size.x as usize, size.z as usize], pixels)
}
/// An explanation that follows the pointer, at once.
fn beside_pointer(ui: &Ui, text: &str) {
    let id = ui.scope_id().with("map hint");
    let mut hint =
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id, egui::PopupAnchor::Pointer).gap(14.0);
    hint.popup = hint.popup.frame(
        egui::Frame::new()
            .fill(theme::TIP)
            .stroke(Stroke::new(1.0, theme::rgb(0x47_4e_59)))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(9, 6)),
    );
    hint.show(|ui| {
        ui.set_max_width(460.0);
        ui.colored_label(Color32::WHITE, text)
    });
}
