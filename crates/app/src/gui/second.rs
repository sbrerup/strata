//! A second 3D picture, inside a dialog or panel: a proposal to look at from all sides.

use super::editor::Editor;
use super::outline::{self, Eye};
use super::viewport::notches;
use egui::{CursorIcon, Event, PointerButton, Rect, Response, Sense, TextureId, Ui, Vec2};
use glam::DVec2;
use strata_core::{Area, Set, World};
use strata_edit::Mark;
use strata_edit::camera::{Camera, Mode};
use strata_edit::plane::Planes;
use strata_render::{Loose, View};

/// Put one into `Editor::second` while it is needed.
pub struct Second {
    pub world: World,
    pub camera: Camera,
    pub planes: Planes,
    /// Drawn over the build.
    pub marks: Vec<Mark>,
    /// See-through blocks, such as what goes away.
    pub loose: Vec<Loose>,
    pub show_site: bool,
    /// Sections that changed. A new one starts with all of them.
    pub(super) dirty: Set,
    pub(super) fresh: bool,
    pub(super) size: (u32, u32),
    /// The picture fills this much of the texture.
    pub(super) texture: Option<(TextureId, Vec2)>,
}
impl Second {
    pub fn new(world: World) -> Self {
        let mut camera = Camera::default();
        camera.mode = Mode::Perspective;
        Self {
            dirty: world.chunks.keys().copied().collect(),
            world,
            camera,
            planes: Planes::default(),
            marks: Vec::new(),
            loose: Vec::new(),
            show_site: true,
            fresh: true,
            size: (0, 0),
            texture: None,
        }
    }
    /// Show another build from the same place. Only what differs is drawn again.
    pub fn replace(&mut self, world: World) {
        // Shading reaches across to the neighbors.
        let near = |key| Area::new(key - 1, key + 1).cells();
        self.dirty.extend(self.world.unshared(&world).flat_map(near));
        self.world = world;
    }
    /// `like` is the main view: the same light, and the grid when it has one.
    pub(super) fn view(&self, like: &View) -> View {
        let v = self.camera.view(&self.planes);
        View {
            size: self.size,
            eye: v.eye,
            target: v.target,
            right: v.right.as_vec3(),
            up: v.up.as_vec3(),
            forward: v.forward.as_vec3(),
            half_span: v.half_span as f32,
            distance: v.distance,
            ortho: v.flat,
            free: false,
            playing: false,
            grid: like.grid,
            shadows: like.shadows,
            night: like.night,
            plane_axis: 1,
            plane_depth: self.planes.origin.y,
            mirror_x: None,
            mirror_z: None,
            ceiling: self.planes.cut.then_some(self.planes.origin.y),
        }
    }
}
impl Editor {
    /// Show the second picture here. Dragging turns it, the right button pans, the wheel zooms.
    pub fn show_second(&mut self, ui: &mut Ui, size: Vec2) -> Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
        let look = self.assets.look();
        let Some(s) = &mut self.second else { return response };
        let scale = f64::from(ui.ctx().pixels_per_point());
        let whole = |n: f32| (f64::from(n) * scale).round();
        let (x0, y0, x1, y1) = (whole(rect.min.x), whole(rect.min.y), whole(rect.max.x), whole(rect.max.y));
        s.size = ((x1 - x0).max(1.0) as u32, (y1 - y0).max(1.0) as u32);
        s.camera.size = DVec2::new(x1 - x0, y1 - y0).max(DVec2::ONE);
        s.camera.scale = scale;
        if std::mem::take(&mut s.fresh) {
            s.camera.fit(s.world.bounds(), Some(&s.world), &s.planes, true);
            s.camera.settle();
        }
        let moved = response.drag_delta();
        let moved = DVec2::new(f64::from(moved.x), f64::from(moved.y));
        if response.dragged_by(PointerButton::Primary) {
            s.camera.turn_mouse(moved, false);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if response.dragged() {
            s.camera.pan(moved * scale);
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if let Some(at) = response.hover_pos() {
            let pixel = DVec2::new(f64::from(at.x) * scale - x0, f64::from(at.y) * scale - y0) - 0.5;
            let mut steps = 0.0;
            ui.input_mut(|i| {
                i.events.retain(|e| {
                    let Event::MouseWheel { unit, delta, .. } = e else { return true };
                    steps += notches(*unit, *delta, scale);
                    false
                });
                i.smooth_scroll_delta = Vec2::ZERO;
            });
            if steps != 0.0 {
                s.camera.zoom(steps, pixel, None);
            }
        }
        s.camera.ease(ui.input(|i| f64::from(i.unstable_dt)));
        if s.camera.easing() {
            ui.ctx().request_repaint();
        }
        // Whole pixels, so the picture is copied as it is.
        let corner = egui::pos2((x0 / scale) as f32, (y0 / scale) as f32);
        let at = Rect::from_min_max(corner, egui::pos2((x1 / scale) as f32, (y1 / scale) as f32));
        if let Some((texture, part)) = s.texture {
            let part = Rect::from_min_size(egui::Pos2::ZERO, part);
            ui.painter().image(texture, at, part, egui::Color32::WHITE);
        } else {
            ui.ctx().request_repaint();
        }
        let view = s.camera.view(&s.planes);
        let eye = Eye { view: &view, corner, scale };
        outline::draw(&ui.painter_at(rect), &eye, &look, &s.marks);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Pos, block};

    #[test]
    fn only_what_differs_is_drawn_again() {
        let mut w = World::default();
        let far = [Pos::ZERO, Pos::new(100, 0, 0), Pos::new(200, 0, 0)];
        far.iter().for_each(|p| w.put(*p, block("minecraft:stone")).unwrap());
        let mut second = Second::new(w.snapshot());
        second.dirty.clear();
        second.replace(w.snapshot());
        assert!(second.dirty.is_empty());
        w.put(far[1], block("minecraft:air")).unwrap();
        w.put(Pos::new(300, 0, 0), block("minecraft:stone")).unwrap();
        second.replace(w);
        let mut changed: Vec<_> = second.dirty.iter().map(|key| key.x).collect();
        changed.sort_unstable();
        changed.dedup();
        assert_eq!((second.dirty.len(), changed), (54, vec![5, 6, 7, 17, 18, 19]));
    }
}
