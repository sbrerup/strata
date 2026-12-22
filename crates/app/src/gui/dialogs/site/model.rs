//! The model behind a dialog that shows its results in the view: turn it beside the dialog,
//! bring a place into sight, and draw what differs.

use crate::gui::editor::Editor;
use crate::gui::ghost;
use crate::gui::viewport::notches;
use egui::{Context, CursorIcon, Event, PointerButton, Pos2, Rect, Ui};
use glam::{DVec2, DVec3};
use rustc_hash::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;
use strata_assets::Look;
use strata_core::{Area, Id, Pos};
use strata_edit::camera::Camera;
use strata_edit::pick::{Scene, no_boxes};
use strata_edit::plane::Planes;
use strata_edit::{CORAL, Color, GOLD, MINT, Mark, Outline};
use strata_render::{Loose, Mode};

/// The view turns as long as this exists. Right or left drag turns, middle drag slides, the
/// wheel zooms: the same as without a dialog, except that no tool builds.
pub struct Model(Rc<RefCell<Steering>>);
#[derive(Default)]
struct Steering {
    held: Option<PointerButton>,
    /// Where the camera glides to: its target and distance.
    goal: Option<(DVec3, f64)>,
}
/// What the bars over the view take from its upper and lower edge.
const TOOLBAR: f32 = 62.0;
const HOTBAR: f32 = 76.0;
/// Such a dialog opens at the right, over the panel that waits anyway. The view stays in sight.
pub const BESIDE: f32 = 1.0;
impl Model {
    pub fn new(ui: &Ui, ed: &mut Editor) -> Self {
        let steering = Rc::new(RefCell::new(Steering::default()));
        let (mine, ctx) = (Rc::downgrade(&steering), ui.ctx().clone());
        // Before the view is drawn, so its outlines and blocks move together.
        ed.jobs.push(Box::new(move |ed| match mine.upgrade() {
            Some(steering) => {
                steering.borrow_mut().steer(&ctx, ed);
                false
            }
            None => true,
        }));
        Self(steering)
    }
    /// The dialog hides the middle of an area that has room beside it.
    pub fn covers(&self, ui: &Ui, ed: &Editor, area: Area) -> bool {
        let Some((view, dialog, Some(_))) = around(ui, ed) else { return false };
        let at = ed.tools.camera.settled(&ed.tools.planes).project(area.center());
        let at = at.map(|p| p / f64::from(ui.ctx().pixels_per_point()));
        !at.is_some_and(|p| {
            let p = view.min + egui::vec2(p.x as f32, p.y as f32);
            view.contains(p) && !dialog.contains(p)
        })
    }
    /// Glide to an area, into the largest part of the view that the dialog leaves free. False
    /// when it covers everything.
    pub fn frame(&self, ui: &Ui, ed: &mut Editor, area: Area, nearest: f64) -> bool {
        let Some((view, _, beside)) = around(ui, ed) else { return false };
        let free = beside.unwrap_or(view);
        let (tools, scale) = (&ed.tools, f64::from(ui.ctx().pixels_per_point()));
        let pixels = |v: egui::Vec2| DVec2::new(f64::from(v.x), f64::from(v.y)) * scale;
        let mut to = tools.camera;
        to.size = pixels(free.size());
        to.fit(area, None, &tools.planes, false);
        // The lens spans the height of the whole view, not only of the free part.
        to.distance = (to.distance * f64::from(view.height() / free.height())).max(nearest);
        (to.size, to.target) = (tools.camera.size, area.center());
        to.pan(pixels(free.center() - view.center()));
        let site = tools.survey().filter(|_| tools.settings.show_site).map(|s| &**s);
        let scene = Scene { world: &ed.world, site, boxes: &no_boxes };
        let near = scene.clear_part(&to, &tools.planes, area);
        to.target = area.center() + (to.target - area.center()) * near;
        to.distance *= near;
        self.0.borrow_mut().goal = Some((to.target, to.distance));
        ui.ctx().request_repaint();
        beside.is_some()
    }
}
impl Steering {
    fn steer(&mut self, ctx: &Context, ed: &mut Editor) {
        let Some(view) = ed.viewport.rect else { return };
        let over = |p: Pos2| view.contains(p) && ctx.layer_id_at(p).is_none();
        let (moved, at, dt, events) =
            ctx.input(|i| (i.pointer.delta(), i.pointer.hover_pos(), i.unstable_dt, i.events.clone()));
        let scale = f64::from(ctx.pixels_per_point());
        let open = egui::Popup::is_any_open(ctx);
        let mut steps = 0.0;
        for event in &events {
            match event {
                Event::PointerButton { pos, button, pressed: true, .. } if over(*pos) && !open => {
                    self.held = self.held.or(Some(*button));
                }
                Event::PointerButton { button, pressed: false, .. } if self.held == Some(*button) => {
                    self.held = None;
                }
                Event::MouseWheel { unit, delta, .. } if !open && at.is_some_and(over) => {
                    steps += notches(*unit, *delta, scale);
                }
                Event::PointerGone | Event::WindowFocused(false) => self.held = None,
                _ => {}
            }
        }
        if self.held.is_some() {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if !open && at.is_some_and(over) {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }
        let still = ed.tools.settings.reduce_motion;
        let camera = &mut ed.tools.camera;
        if let (Some(button), true) = (self.held, moved != egui::Vec2::ZERO) {
            let moved = DVec2::new(f64::from(moved.x), f64::from(moved.y));
            if button == PointerButton::Middle {
                self.goal = None;
                camera.pan(moved * scale);
            } else {
                camera.turn_mouse(moved, false);
            }
        }
        if let (true, Some(at)) = (steps != 0.0, at) {
            self.goal = None;
            camera.smooth = !still;
            let pixel = (at - view.min) * scale as f32;
            camera.zoom(steps, DVec2::new(f64::from(pixel.x), f64::from(pixel.y)) - 0.5, None);
        }
        if let Some((target, distance)) = self.goal {
            let part = if still { 1.0 } else { 1.0 - (-f64::from(dt.min(0.03)) / 0.055).exp() };
            camera.settle();
            camera.target += (target - camera.target) * part;
            camera.distance += (distance - camera.distance) * part;
            let left = camera.target.distance(target) + (camera.distance - distance).abs();
            if left < distance * 1e-3 {
                (camera.target, camera.distance) = (target, distance);
                self.goal = None;
            }
            ctx.request_repaint();
        }
    }
}
/// The view, the dialog over it, and the largest part of the view that it leaves free.
fn around(ui: &Ui, ed: &Editor) -> Option<(Rect, Rect, Option<Rect>)> {
    let view = ed.viewport.rect?;
    let dialog = ui.ctx().memory(|m| m.area_rect(ui.layer_id().id)).unwrap_or(Rect::NOTHING);
    let mut clear = view;
    (clear.min.y, clear.max.y) = (view.min.y + TOOLBAR, view.max.y - HOTBAR);
    Some((view, dialog, free_part(clear, dialog)))
}
/// The side of the view beside, above or below a dialog where a square is largest. None when
/// too little is left to see anything.
fn free_part(view: Rect, dialog: Rect) -> Option<Rect> {
    let mut left = view;
    left.max.x = dialog.min.x.min(view.max.x);
    let mut right = view;
    right.min.x = dialog.max.x.max(view.min.x);
    let mut above = view;
    above.max.y = dialog.min.y.min(view.max.y);
    let mut below = view;
    below.min.y = dialog.max.y.max(view.min.y);
    let room = |r: &Rect| r.width().min(r.height());
    let best = [left, right, below, above].into_iter().max_by(|a, b| room(a).total_cmp(&room(b)));
    best.filter(|r| room(r) >= 90.0)
}

/// How the view was before a dialog changed it.
#[derive(Clone, Copy)]
pub struct Before {
    camera: Camera,
    planes: Planes,
    site: bool,
}
impl Before {
    pub fn of(ed: &Editor) -> Self {
        Self { camera: ed.tools.camera, planes: ed.tools.planes, site: ed.tools.settings.show_site }
    }
    pub fn restore(self, ed: &mut Editor) {
        let mut camera = self.camera;
        (camera.size, camera.scale) = (ed.tools.camera.size, ed.tools.camera.scale);
        (ed.tools.camera, ed.tools.planes, ed.tools.settings.show_site) = (camera, self.planes, self.site);
    }
}

pub fn mark(area: Area, color: Color, fill: f32) -> Mark {
    Mark { outline: Outline::Cells(area), color, fill, opacity: 1.0 }
}
/// The boxes that cells fill together, from the bottom up.
pub fn boxes(cells: impl IntoIterator<Item = Pos>) -> Vec<Area> {
    let mut cells: Vec<Pos> = cells.into_iter().collect();
    cells.sort_unstable_by_key(|p| (p.y, p.z, p.x));
    let mut runs: Vec<Area> = Vec::new();
    for p in cells {
        match runs.last_mut() {
            Some(run) if (run.lo.y, run.lo.z) == (p.y, p.z) && p.x <= run.hi.x + 1 => run.hi.x = p.x,
            _ => runs.push(Area::at(p)),
        }
    }
    // Rows that are alike become a floor, and floors a block.
    for axis in [2, 1] {
        let mut last: FxHashMap<(Pos, Pos), usize> = FxHashMap::default();
        let mut joined: Vec<Area> = Vec::with_capacity(runs.len());
        for run in runs {
            let (mut lo, mut hi) = (run.lo, run.hi);
            (lo[axis], hi[axis]) = (0, 0);
            let at = last.entry((lo, hi)).or_insert(usize::MAX);
            match joined.get_mut(*at) {
                Some(before) if before.hi[axis] + 1 == run.lo[axis] => before.hi[axis] = run.hi[axis],
                _ => {
                    *at = joined.len();
                    joined.push(run);
                }
            }
        }
        runs = joined;
    }
    runs
}
/// See-through blocks at these cells: to come, or going away.
pub fn blocks(look: &Look, cells: Vec<(Pos, Id)>, removed: bool) -> Option<Loose> {
    let anchor = cells.first()?.0;
    let vertices = ghost::vertices(look, ghost::cells(cells, anchor));
    let mode = if removed { Mode::Removing } else { Mode::Placing };
    Some(Loose { anchor, vertices: vertices.into(), mode, opacity: 1.0, ..Loose::default() })
}

/// What differs between two designs, ready to draw. Made on another thread.
#[derive(Default)]
pub struct Differences {
    pub added: Vec<(Pos, Id)>,
    /// With the block that is there now.
    pub changed: Vec<(Pos, Id)>,
    /// With the block that was there.
    pub removed: Vec<(Pos, Id)>,
}
/// More boxes than this say nothing, and take time in every frame.
const MOST_BOXES: usize = 240;
/// The names under which an editor keeps the drawings of `Differences`.
pub const SHOWN: [&str; 2] = ["difference", "difference removed"];
pub struct Drawing {
    marks: Vec<Mark>,
    blocks: [Option<Loose>; 2],
}
impl Differences {
    pub fn draw(self, look: &Look) -> Drawing {
        let mut found = Vec::new();
        for (cells, color) in [(&self.added, MINT), (&self.changed, GOLD), (&self.removed, CORAL)] {
            found.extend(boxes(cells.iter().map(|c| c.0)).into_iter().map(|b| (b, color)));
        }
        found.sort_by(|a, b| b.0.volume().total_cmp(&a.0.volume()));
        found.truncate(MOST_BOXES);
        let marks = found.into_iter().map(|(area, color)| mark(area, color, 0.08)).collect();
        let now = self.added.into_iter().chain(self.changed).collect();
        Drawing::new(look, marks, now, self.removed)
    }
}
impl Drawing {
    /// Outlines, blocks to come and blocks going away.
    pub fn new(look: &Look, marks: Vec<Mark>, placed: Vec<(Pos, Id)>, removed: Vec<(Pos, Id)>) -> Self {
        Self { marks, blocks: [blocks(look, placed, false), blocks(look, removed, true)] }
    }
    pub fn show(self, ui: &Ui, ed: &mut Editor) {
        hide(ed);
        // The view was drawn before the dialog.
        ui.ctx().request_repaint();
        ed.marks.insert(SHOWN[0], self.marks);
        for (name, loose) in SHOWN.into_iter().zip(self.blocks) {
            loose.map(|loose| ed.previews.insert(name, loose));
        }
    }
}
/// Remove the drawings of `Differences`.
pub fn hide(ed: &mut Editor) {
    ed.marks.remove(SHOWN[0]);
    SHOWN.iter().for_each(|name| drop(ed.previews.remove(name)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_share_a_box() {
        let area = |a: [i32; 3], b: [i32; 3]| Area::new(Pos::from_array(a), Pos::from_array(b));
        let cells = area([0, 0, 0], [4, 2, 3]).cells().chain(area([7, 0, 0], [7, 0, 0]).cells());
        assert_eq!(boxes(cells), [area([0, 0, 0], [4, 2, 3]), area([7, 0, 0], [7, 0, 0])]);
        // An L stays two boxes, and nothing is counted twice.
        let bent = area([0, 0, 0], [2, 0, 0]).cells().chain(area([0, 0, 1], [0, 0, 1]).cells());
        let found = boxes(bent.chain([Pos::ZERO]));
        assert_eq!(found.iter().map(|b| b.volume()).sum::<f64>(), 4.0);
        assert!(boxes([]).is_empty());
    }
    #[test]
    fn the_free_part_is_beside_the_dialog() {
        let rect = |x0, y0, x1, y1| Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
        let view = rect(73.0, 59.0, 1600.0, 1000.0);
        assert_eq!(free_part(view, rect(590.0, 240.0, 1330.0, 690.0)).unwrap().max.x, 590.0);
        assert_eq!(free_part(view, Rect::NOTHING), Some(view));
        let small = rect(73.0, 59.0, 662.0, 636.0);
        assert_eq!(free_part(small, rect(45.0, 20.0, 935.0, 633.0)), None);
        assert_eq!(free_part(small, rect(120.0, 150.0, 860.0, 460.0)).unwrap().min.y, 460.0);
    }
}
