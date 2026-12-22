//! Two pads to draw on: the cross-section of a path, and its points on a map.

use super::live::Map as Chart;
use crate::gui::blocks::pictures::Pictures;
use crate::gui::editor::Editor;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, dashed};
use egui::{
    Align2, Color32, ColorImage, CursorIcon, PointerButton, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2,
};
use std::sync::Arc;
use strata_build::paths::{MAX_POINTS, MapView, Mark, Path};
use strata_core::{Area, Id, Map, Pos};

const BACK: u32 = 0x1a_22_2b;

#[derive(Default)]
pub struct ProfilePad {
    pictures: Pictures,
}
impl ProfilePad {
    /// Left paints and right erases, also while dragging.
    pub fn show(&mut self, ui: &mut Ui, ed: &Editor, path: &mut Path, brush: Id, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
        let response = response.on_hover_cursor(CursorIcon::Crosshair).named("modelProfile");
        ui.painter().rect_filled(rect, 6.0, theme::rgb(BACK));
        let (width, height) = (path.width, path.height);
        let scale = ui.ctx().pixels_per_point();
        let room = (size - Vec2::splat(6.0)) / vec2(width as f32, height as f32);
        // Whole pixels, so all cells and gaps are alike.
        let unit = ((room.x.min(room.y).min(40.0) * scale).floor() / scale).max(1.0);
        let corner = rect.center() - vec2(width as f32, height as f32) * unit / 2.0;
        let corner = ((corner.to_vec2() * scale).round() / scale).to_pos2();
        let cell = |p: Pos2| {
            let at = ((p - corner) / unit).floor();
            let (x, y) = (at.x as i32, height - 1 - at.y as i32);
            (at.min_elem() >= 0.0 && x < width && y >= 0).then_some((y * width + x) as usize)
        };
        if response.is_pointer_button_down_on()
            && let Some(at) = response.interact_pointer_pos()
        {
            let (moved, erase) =
                ui.input(|i| (i.pointer.delta(), i.pointer.button_down(PointerButton::Secondary)));
            let id = if erase { Id::AIR } else { brush };
            // A quick stroke leaves no gaps.
            let steps =
                if response.dragged() { (moved.length() / unit * 2.0).ceil().min(400.0) } else { 0.0 };
            for i in 0..=steps as i32 {
                let back = moved * (i as f32 / steps.max(1.0));
                if let Some(i) = cell(at - back) {
                    path.profile[i] = id;
                }
            }
        }
        let hovered = response.hover_pos().and_then(cell);
        let side = (unit * scale).round() as u32;
        let seen = path.profile.iter().copied().filter(|id| !id.is_air());
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, seen, &[]);
        let gap = 1.0 / scale.floor().max(1.0);
        for (i, id) in path.profile.iter().enumerate() {
            let (x, y) = (i as i32 % width, i as i32 / width);
            let min = corner + vec2(x as f32, (height - 1 - y) as f32) * unit;
            let place = Rect::from_min_size(min, Vec2::splat(unit));
            let color = if x == (width - 1) / 2 { 0x35_4d_5c } else { 0x28_34_3f };
            let inside = Rect::from_min_max(place.min, place.max - Vec2::splat(gap));
            ui.painter().rect_filled(inside, 0.0, theme::rgb(color));
            if !id.is_air() {
                self.pictures.paint(ui, *id, place.center());
            }
            if hovered == Some(i) && unit > 6.0 {
                let edge = Stroke::new(1.0, theme::ACCENT);
                ui.painter().rect_stroke(inside, 0.0, edge, egui::StrokeKind::Inside);
            }
        }
    }
}

/// The columns a plan touches as a picture that is no finer than the pad.
pub struct Footprint {
    area: Area,
    /// Columns of blocks for each of its pixels, along both axes.
    step: i32,
    image: Arc<ColorImage>,
}
impl Footprint {
    pub fn of(marks: &Map<Mark>) -> Self {
        let mut area = Area::EMPTY;
        marks.keys().for_each(|p| area.add(*p));
        if !area.valid() {
            return Self { area, step: 1, image: Arc::default() };
        }
        let size = area.size();
        let step = (size.x / 960).max(size.z / 480) + 1;
        let [w, h] = [size.x, size.z].map(|n| (n as usize).div_ceil(step as usize));
        let mut strongest: Vec<Option<Mark>> = vec![None; w * h];
        for (p, mark) in marks {
            let at = (*p - area.lo) / step;
            let pixel = &mut strongest[at.z as usize * w + at.x as usize];
            *pixel = (*pixel).max(Some(*mark));
        }
        // Several pixels for each, so none looks wider than others.
        let times = (960 / w.max(h * 2)).clamp(1, 4);
        let pixels = (0..h * times).flat_map(|y| {
            let row = &strongest[y / times * w..][..w];
            row.iter().flat_map(move |mark| {
                let [r, g, b] = mark.map_or([0; 3], Mark::color);
                let color = if mark.is_some() { Color32::from_rgb(r, g, b) } else { Color32::TRANSPARENT };
                std::iter::repeat_n(color, times)
            })
        });
        let image = ColorImage::new([w * times, h * times], pixels.collect());
        Self { area, step, image: Arc::new(image) }
    }
    /// The columns that the whole picture covers, which can be a few more than were touched.
    fn covers(&self) -> (Pos, Pos) {
        let size = self.area.size();
        let whole = |n: i32| (n + self.step - 1) / self.step * self.step;
        (self.area.lo, Pos::new(whole(size.x), 0, whole(size.z)))
    }
}

/// How close the pointer has to be to a point.
const NEAR: f32 = 12.0;
#[derive(Default)]
pub struct MapPad {
    chart: Chart,
    view: Option<MapView>,
    drag: Option<usize>,
}
impl MapPad {
    pub fn set(&mut self, ui: &Ui, footprint: &Footprint) {
        self.chart.set(ui, &footprint.image);
    }
    /// Another path is shown, which is no reason to glide to it.
    pub fn rest(&mut self) {
        (self.view, self.drag) = (None, None);
    }
    /// True when a point was added, moved or removed.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        points: &mut Vec<Pos>,
        footprint: Option<&Footprint>,
        size: Vec2,
        still: bool,
    ) -> bool {
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
        let response = response.named("modelMap");
        let view = self.follow(ui, points, footprint, size, still);
        let on = |p: Pos| {
            let [x, y] = view.place(p);
            rect.min + vec2(x as f32, y as f32)
        };
        let under = |at: Pos2, y: i32| {
            let at = at - rect.min;
            view.cell([f64::from(at.x), f64::from(at.y)], y)
        };
        let near = |at: Pos2, points: &[Pos]| points.iter().position(|p| on(*p).distance(at) < NEAR);

        let before = points.clone();
        let pointer = response.interact_pointer_pos();
        let (pressed, second) =
            ui.input(|i| (i.pointer.any_pressed(), i.pointer.button_pressed(PointerButton::Secondary)));
        if let Some(at) = pointer.filter(|_| pressed && response.is_pointer_button_down_on()) {
            match near(at, points) {
                Some(i) if second => drop(points.remove(i)),
                Some(i) => self.drag = Some(i),
                None if ui.input(|i| i.pointer.primary_pressed()) && points.len() < MAX_POINTS => {
                    self.drag = Some(points.len());
                    points.push(under(at, points.last().map_or(0, |p| p.y)));
                }
                None => {}
            }
        } else if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = None;
        } else if let (Some(at), Some(p)) = (pointer, self.drag.and_then(|i| points.get_mut(i)))
            && ui.input(|i| i.pointer.delta()) != Vec2::ZERO
        {
            *p = under(at, p.y);
        }

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 6.0, theme::rgb(BACK));
        if let Some(footprint) = footprint.filter(|f| f.area.valid()) {
            let (lo, size) = footprint.covers();
            let half = Vec2::splat(view.zoom as f32 / 2.0);
            let place =
                Rect::from_min_size(on(lo) - half, vec2(size.x as f32, size.z as f32) * view.zoom as f32);
            self.chart.paint(&painter, place);
        }
        let way: Vec<Pos2> = points.iter().map(|p| on(*p)).collect();
        for line in way.windows(2) {
            dashed(&painter, line[0], line[1], Stroke::new(1.0, Color32::WHITE), 5.0, 4.0);
        }
        let hovered = response.hover_pos().and_then(|at| near(at, points));
        for (i, at) in way.iter().enumerate() {
            let on = self.drag == Some(i) || (self.drag.is_none() && hovered == Some(i));
            let fill = theme::rgb(if on { 0x2c_6a_5c } else { 0x24_33_44 });
            painter.circle(*at, 10.0, fill, Stroke::new(1.2, Color32::WHITE));
            let text = (i + 1).to_string();
            painter.text(*at, Align2::CENTER_CENTER, text, font(11.5, 600), Color32::WHITE);
        }
        painter.text(rect.min + vec2(8.0, 6.0), Align2::LEFT_TOP, "↑ N", font(12.0, 550), theme::BRIGHT);
        if response.hovered() || self.drag.is_some() {
            ui.ctx().set_cursor_icon(match (self.drag, hovered) {
                (Some(_), _) => CursorIcon::Grabbing,
                (_, Some(_)) => CursorIcon::Grab,
                _ => CursorIcon::Crosshair,
            });
        }
        *points != before
    }
    /// Everything in sight. It rests while a point is dragged, and glides afterwards.
    fn follow(
        &mut self,
        ui: &Ui,
        points: &[Pos],
        footprint: Option<&Footprint>,
        size: Vec2,
        still: bool,
    ) -> MapView {
        let mut seen = points.to_vec();
        seen.extend(footprint.filter(|f| f.area.valid()).iter().flat_map(|f| [f.area.lo, f.area.hi]));
        let goal = MapView::fit(&seen, None, [f64::from(size.x), f64::from(size.y)]);
        let mut view = self.view.unwrap_or(goal);
        if self.drag.is_none() && view != goal {
            let dt = f64::from(ui.input(|i| i.unstable_dt).min(0.03));
            let part = if still { 1.0 } else { 1.0 - (-dt / 0.05).exp() };
            // The middle of the pad glides, not the far origin.
            let middle = [f64::from(size.x) / 2.0, f64::from(size.y) / 2.0];
            let center = |v: &MapView| [0, 1].map(|i| (middle[i] - v.origin[i]) / v.zoom);
            let (from, to) = (center(&view), center(&goal));
            let zoom = view.zoom * (goal.zoom / view.zoom).powf(part);
            let origin = [0, 1].map(|i| middle[i] - (from[i] + (to[i] - from[i]) * part) * zoom);
            let left = (0..2).map(|i| (from[i] - to[i]).abs() * zoom).fold(0.0, f64::max);
            let near = left < 0.3 && (goal.zoom / zoom).ln().abs() < 0.002;
            view = if near { goal } else { MapView { zoom, origin } };
            ui.ctx().request_repaint();
        }
        self.view = Some(view);
        view
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_has_a_small_picture() {
        let marks: Map<Mark> = (0..4000).map(|x| (Pos::new(x, 0, x / 2), Mark::Added)).collect();
        let f = Footprint::of(&marks);
        assert!(f.image.resolution()[0] <= 960 && f.step == 5, "{:?} {}", f.image.resolution(), f.step);
        assert_eq!(f.covers(), (Pos::ZERO, Pos::new(4000, 0, 2000)));
        let one = Footprint::of(&[(Pos::ZERO, Mark::Skipped)].into_iter().collect());
        assert_eq!((one.image.resolution(), one.step), ([4, 4], 1));
        assert!(!Footprint::of(&Map::default()).area.valid());
    }
}
