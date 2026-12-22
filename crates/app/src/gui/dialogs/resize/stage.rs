//! The view of a proposal, with its line along the axis, the handle at the end of it and
//! outlines around linked places.

use super::super::modeling::live::enclose;
use super::super::site::model::mark;
use super::Proposal;
use crate::gui::editor::Editor;
use crate::gui::outline::Eye;
use crate::gui::second::Second;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, dashed};
use egui::{Align2, Color32, CursorIcon, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};
use glam::{DVec2, DVec3};
use strata_build::resize::{Mode, Resize, dragged_length};
use strata_core::{Area, Id, World};
use strata_edit::camera::View;
use strata_edit::pick::Scene;
use strata_edit::{MINT, Mark};

/// How close the pointer has to be to the handle.
const NEAR: f32 = 18.0;
/// More places than this get plain outlines, which are quick to draw.
const DASHED: usize = 40;

#[derive(Default)]
pub struct Stage {
    /// What should be in sight, what the camera was set to show, and where it glides to.
    wanted: Option<Area>,
    framed: Option<Area>,
    goal: Option<(DVec3, f64)>,
    held: Option<Held>,
    /// The column where marking the middle began.
    marking: Option<i32>,
}
/// The handle while it is dragged.
struct Held {
    length: i32,
    from: Pos2,
    /// One block along the axis, on the screen.
    block: DVec2,
}
fn double(v: Vec2) -> DVec2 {
    DVec2::new(f64::from(v.x), f64::from(v.y))
}
/// The new area. While its plan is still made, it is where the plan will most likely put it.
fn area_of(spec: &Resize, shown: Option<&Proposal>) -> Area {
    let axis = spec.axis;
    let mut area = spec.area;
    if let Some(p) = shown.filter(|p| p.spec.axis == axis) {
        if p.spec == *spec {
            return p.resized.area;
        }
        area = p.resized.area;
        if !p.resized.linked.is_empty() && spec.center_linked && axis != 1 {
            area.lo[axis] = spec.area.lo[axis] - (spec.length - spec.area.size()[axis]) / 2;
        }
    }
    area.hi[axis] = area.lo[axis] + spec.length - 1;
    area
}
impl Stage {
    /// Show another proposal.
    pub fn take(&mut self, ed: &mut Editor, shown: Option<&Proposal>) {
        let (Some(second), Some(p)) = (&mut ed.second, shown) else { return };
        second.replace(p.resized.world.snapshot());
        let more = p.resized.linked.iter().skip(DASHED);
        second.marks = more.map(|area| Mark { opacity: 0.67, ..mark(*area, MINT, 0.0) }).collect();
        let mut all = p.resized.area;
        p.resized.linked.iter().for_each(|area| all.include(*area));
        self.wanted = Some(all);
    }
    fn frame(&mut self, second: &Second, area: Area) {
        if self.framed != Some(area) {
            self.framed = Some(area);
            let mut to = second.camera;
            enclose(&mut to, area, &second.planes);
            self.goal = Some((to.target, to.distance));
        }
    }
    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, spec: &mut Resize, shown: Option<&Proposal>) {
        let rect = ui.available_rect_before_wrap();
        self.prepare(ui, ed, rect.size(), spec.area);
        ui.painter().rect_filled(rect, 6.0, theme::rgb(0x20_29_32));
        let before = ed.second.as_ref().map(|s| (s.camera.target, s.camera.distance));
        ed.show_second(ui, rect.size()).named("resizeView");
        let Some(second) = &ed.second else { return };
        if before.is_some_and(|b| b != (second.camera.target, second.camera.distance)) {
            // Whoever moves the view has it.
            self.goal = None;
        }
        let view = second.camera.view(&second.planes);
        let scale = f64::from(ui.ctx().pixels_per_point());
        let corner = ((rect.min.to_vec2() * scale as f32).round() / scale as f32).to_pos2();
        let eye = Eye { view: &view, corner, scale };

        self.mark(ui, ed, rect, &eye, &view, spec);
        let area = area_of(spec, shown);
        let along = |at: i32| {
            let mut p = area.lo.as_dvec3() + area.size().as_dvec3() / 2.0;
            p[spec.axis] = f64::from(area.lo[spec.axis] + at);
            eye.at(p)
        };
        let painter = ui.painter_at(rect);
        let linked = shown.map_or(&[][..], |p| &p.resized.linked);
        linked.iter().take(DASHED).for_each(|area| dashes(&painter, &eye, *area));

        let n = spec.length;
        let (low, high) = if spec.mode == Mode::Roof { (0, 0) } else { (spec.start.min(n), spec.end.min(n)) };
        let (gold, mint) = (theme::rgb(0xff_d1_88), theme::rgb(0x5c_e9_c2));
        for (from, to, color) in [(0, low, gold), (low, n - high, mint), (n - high, n, gold)] {
            if let (true, Some(a), Some(b)) = (from < to, along(from), along(to)) {
                painter.line_segment([a, b], Stroke::new(5.0, color));
                painter.circle_filled(a, 2.5, color);
            }
        }
        let (Some(start), Some(end)) = (along(0), along(n)) else { return };
        let block = double(end - start) / f64::from(n.max(1));
        self.handle(ui, rect, end, block, spec, linked);
        let on = self.held.is_some()
            || ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| p.distance(end) < NEAR);
        let fill = theme::rgb(if on { 0x1f_a0_8c } else { 0x15_7e_6d });
        painter.circle(end, 10.0, fill, Stroke::new(2.0, Color32::WHITE));
        painter.text(end + vec2(15.0, -4.0), Align2::LEFT_BOTTOM, n, font(13.0, 600), Color32::WHITE);
    }
    /// The project as it is, until the first proposal is there.
    fn prepare(&mut self, ui: &Ui, ed: &mut Editor, size: Vec2, area: Area) {
        let still = ed.tools.settings.reduce_motion;
        if ed.second.is_none() {
            let mut second = Second::new(ed.world.snapshot());
            let scale = f64::from(ui.ctx().pixels_per_point());
            let c = &mut second.camera;
            (c.size, c.scale) = (double(size) * scale, scale);
            second.show_site = ed.tools.settings.show_site;
            second.fresh = false;
            self.frame(&second, area);
            if let Some((target, distance)) = self.goal.take() {
                (second.camera.target, second.camera.distance) = (target, distance);
            }
            ed.second = Some(second);
        }
        let Some(second) = &mut ed.second else { return };
        // The view rests while the handle is held.
        if let Some(area) = self.wanted.filter(|_| self.held.is_none()) {
            self.frame(second, area);
        }
        let Some((target, distance)) = self.goal else { return };
        let dt = f64::from(ui.input(|i| i.unstable_dt).min(0.03));
        let part = if still { 1.0 } else { 1.0 - (-dt / 0.055).exp() };
        let camera = &mut second.camera;
        camera.settle();
        camera.target += (target - camera.target) * part;
        camera.distance += (distance - camera.distance) * part;
        if camera.target.distance(target) + (camera.distance - distance).abs() < distance * 1e-3 {
            (camera.target, camera.distance) = (target, distance);
            self.goal = None;
        }
        ui.ctx().request_repaint();
    }
    /// Dragging the handle changes the length by as many blocks as the pointer moves along the axis.
    fn handle(&mut self, ui: &Ui, view: Rect, end: Pos2, block: DVec2, spec: &mut Resize, linked: &[Area]) {
        let place = Rect::from_center_size(end, Vec2::splat(2.0 * NEAR));
        if !view.intersects(place) && self.held.is_none() {
            return;
        }
        let response = ui.interact(place.intersect(view), ui.scope_id().with("handle"), Sense::DRAG);
        let response = response.named("resizeHandle");
        if response.hovered() || self.held.is_some() {
            ui.ctx().set_cursor_icon(if self.held.is_some() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        if !response.is_pointer_button_down_on() {
            self.held = None;
            return;
        }
        let Some(at) = response.interact_pointer_pos() else { return };
        let held = self.held.get_or_insert(Held { length: spec.length, from: at, block });
        // A section that grows to both sides needs twice as much to keep up with the pointer.
        let both = !linked.is_empty() && spec.center_linked && spec.axis != 1;
        let moved = double(at - held.from) * if both { 2.0 } else { 1.0 };
        if let Some(length) = dragged_length(held.length, moved, held.block) {
            spec.length = length;
        }
    }
    /// Shift and drag over the build: the columns between both ends become the middle.
    fn mark(&mut self, ui: &Ui, ed: &Editor, rect: Rect, eye: &Eye, view: &View, spec: &mut Resize) {
        if self.marking.is_none() && !ui.input(|i| i.modifiers.shift) {
            return;
        }
        let over = ui.interact(rect, ui.scope_id().with("mark"), Sense::DRAG);
        if over.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        if !over.is_pointer_button_down_on() {
            self.marking = None;
            return;
        }
        let (Some(at), Some(second)) = (over.interact_pointer_pos(), &ed.second) else { return };
        let look = ed.assets.look();
        let boxes = |id: Id, show: &mut dyn FnMut(&[(glam::Vec3, glam::Vec3)])| show(&look.model(id).pick);
        let world: &World = &second.world;
        let scene = Scene { world, site: None, boxes: &boxes };
        let ray = view.ray(double(at - eye.corner) * eye.scale - 0.5);
        let hit = scene.trace(&ray, view.reach(&ray), scene.bounds(), i32::MAX);
        if let Some(hit) = hit.filter(|hit| spec.area.has(hit.cell)) {
            let column = hit.cell[spec.axis] - spec.area.lo[spec.axis];
            spec.mark_middle(*self.marking.get_or_insert(column), column);
        }
    }
}
/// A dashed box.
fn dashes(painter: &Painter, eye: &Eye, area: Area) {
    let (lo, hi) = (area.lo.as_dvec3(), area.hi.as_dvec3() + 1.0);
    let corner = |i: usize| DVec3::from_array([0, 1, 2].map(|k| if i & 1 << k == 0 { lo[k] } else { hi[k] }));
    let stroke = Stroke::new(1.5, Color32::from_rgba_unmultiplied(119, 238, 210, 170));
    for (i, k) in (0..8).flat_map(|i| (0..3).map(move |k| (i, k))).filter(|(i, k)| i & 1 << k == 0) {
        if let (Some(a), Some(b)) = (eye.at(corner(i)), eye.at(corner(i | 1 << k))) {
            dashed(painter, a, b, stroke, 6.0, 4.0);
        }
    }
}
