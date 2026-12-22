//! What the large building tools share: a plan that follows every change of its settings, the
//! blocks it would place and remove in the view, a map from above, and the last lines.

use super::super::site::list::says;
use super::super::site::model::{Before, Model, mark};
use crate::gui::blocks::picker::{Entry, Picker};
use crate::gui::controls::{Number, check_with, note};
use crate::gui::dialog::{Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::ghost;
use crate::gui::jobs::Task;
use crate::gui::second::Second;
use crate::gui::theme::{self};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, tip};
use egui::{
    Color32, ColorImage, Painter, Rect, Response, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use glam::{DVec2, DVec3};
use rustc_hash::FxHashSet;
use std::cell::Cell as Flag;
use std::rc::Rc;
use std::sync::Arc;
use strata_assets::Look;
use strata_assets::catalog;
use strata_build::managed::{Cell, Writes};
use strata_core::format::Picture;
use strata_core::{Area, DIRS, Id, Pos, Result, Survey, World, block};
use strata_edit::camera::Camera;
use strata_edit::plane::Planes;
use strata_edit::{GOLD, GhostCell, Mark};
use strata_render::{Loose, Mode};

/// A plan made on another thread. The last one stays until the next is ready, and while one is
/// made, only the newest settings wait for their turn.
pub struct Live<S, T> {
    task: Task<T>,
    wanted: Option<(S, i64)>,
    asked: bool,
    pub shown: Option<T>,
    pub problem: String,
    /// The builder accepts what this plan breaks. Any change takes that back.
    pub agree: bool,
    /// Apply was pressed before the plan for the last change was ready.
    soon: bool,
    pub applied: Applied,
}
impl<S, T> Default for Live<S, T> {
    fn default() -> Self {
        Self {
            task: Task::default(),
            wanted: None,
            asked: false,
            shown: None,
            problem: String::new(),
            agree: false,
            soon: false,
            applied: Applied::default(),
        }
    }
}
/// What a change does to the project, for the consent and the button.
pub trait Effect {
    /// The text of the agreement it needs.
    fn consent(&self) -> Option<&str>;
    fn any(&self) -> bool;
}
impl<S: Clone + PartialEq + Send + 'static, T: Effect + Send + 'static> Live<S, T> {
    /// Call it in every frame, after the settings may have changed. True when there is a new
    /// plan or a new problem.
    pub fn follow(
        &mut self,
        ed: &Editor,
        now: &S,
        work: impl FnOnce(&World, &Look, S) -> Result<T> + Send + 'static,
    ) -> bool {
        let arrived = match self.task.poll() {
            Some(Ok(plan)) => {
                (self.shown, self.problem) = (Some(plan), String::new());
                true
            }
            Some(Err(e)) => {
                // What was planned last stays in sight, but cannot be applied.
                self.problem = e.0;
                true
            }
            None => false,
        };
        let revision = ed.world.revision;
        if self.wanted.as_ref().is_none_or(|(s, r)| s != now || *r != revision) {
            self.wanted = Some((now.clone(), revision));
            (self.asked, self.agree, self.soon) = (false, false, false);
        }
        // An edit that waits for its answer is not a state to plan on.
        if !self.asked && !self.task.running() && ed.world.active.is_none() {
            self.asked = true;
            let (mut w, look, now) = (ed.world.snapshot(), ed.assets.look(), now.clone());
            w.selection = ed.world.selection;
            self.task = ed.task(move || work(&w, &look, now));
        }
        arrived
    }
    /// The settings became these because of the plan, so it still fits them.
    pub fn agree_on(&mut self, now: &S) {
        if let Some((wanted, _)) = &mut self.wanted {
            wanted.clone_from(now);
        }
    }
    /// The plan does not show the last change yet.
    pub fn waiting(&self) -> bool {
        self.task.running() || !self.asked
    }
    pub fn allowed(&self) -> bool {
        let agreed = |p: &T| p.any() && (p.consent().is_none() || self.agree);
        self.problem.is_empty() && self.shown.as_ref().is_some_and(agreed)
    }
    /// Whether to apply the plan now. A press that comes before the plan is ready counts as
    /// soon as it is, unless something has to be accepted first.
    pub fn pressed(&mut self, pressed: bool) -> bool {
        self.soon |= pressed;
        if !self.soon || self.waiting() {
            return false;
        }
        self.soon = false;
        self.allowed()
    }
}

/// Set once the change is kept, which can be after questions. Then the dialog closes.
#[derive(Clone, Default)]
pub struct Applied(Rc<Flag<bool>>);
impl Applied {
    pub fn yet(&self) -> bool {
        self.0.get()
    }
    /// One undo step. The view frames what was selected when `fit` is set.
    pub fn apply(&self, ed: &mut Editor, name: &str, fit: bool, change: impl FnOnce(&mut World) -> Result) {
        let done = self.clone();
        ed.apply_then(name, change, move |ed| {
            done.0.set(true);
            if fit {
                ed.tools.fit(&ed.world, false);
            }
        });
    }
}

/// The project with a plan carried out. It is made on another thread while the preview is
/// looked at, because a whole district takes longer than the button may hold the window.
#[derive(Default)]
pub struct Ahead(Task<(World, i64)>);
impl Ahead {
    /// Call it for every new plan. One that is already out of date is not carried out.
    pub fn start<P: Send + Sync + 'static>(
        &mut self,
        ed: &Editor,
        (plan, newest): (&Arc<P>, bool),
        work: fn(&mut World, &P) -> Result,
    ) {
        self.0 = Task::default();
        if !newest {
            return;
        }
        let (mut w, plan, revision) = (ed.world.snapshot(), plan.clone(), ed.world.revision);
        w.selection = ed.world.selection;
        self.0 = ed.task(move || {
            w.edit("", |w| work(w, &plan))?;
            Ok((w, revision))
        });
    }
    /// The same change, from the finished project if there is one already.
    pub fn apply<P>(&mut self, w: &mut World, plan: &Arc<P>, work: fn(&mut World, &P) -> Result) -> Result {
        match self.0.poll() {
            Some(Ok((done, revision))) if revision == w.revision => {
                w.adopt(&done)?;
                w.selection = done.selection;
                Ok(())
            }
            _ => work(w, plan),
        }
    }
}

/// The names of the drawings in the view.
const DRAWN: [&str; 2] = ["plan", "plan removed"];
/// Blocks to come and blocks going away, ready to draw. Made on another thread.
#[derive(Clone, Default)]
pub struct Ghosts {
    blocks: [Option<Loose>; 2],
    pub marks: Vec<Mark>,
}
impl Ghosts {
    pub fn of(w: &World, survey: Option<&Survey>, look: &Look, writes: &Writes) -> Self {
        let before = |p: Pos| match (w.get(p), survey) {
            (id, Some(s)) if id.is_air() => s.terrain.get(p),
            (id, _) => id,
        };
        let after = |p: Pos| match writes.get(&p) {
            Some(c) if !c.block.is_air() || c.clear || survey.is_none() => c.block,
            Some(_) => survey.map_or(Id::AIR, |s| s.terrain.get(p)),
            None => before(p),
        };
        let (mut placed, mut removed) = (Vec::new(), Vec::new());
        for p in writes.keys() {
            let (old, new) = (before(*p), after(*p));
            if !new.is_air() && new != old {
                placed.push((*p, new));
            } else if new.is_air() && !old.is_air() {
                removed.push((*p, old));
            }
        }
        Self {
            blocks: [
                loose(look, placed, &after, Mode::Placing),
                loose(look, removed, &before, Mode::Removing),
            ],
            marks: Vec::new(),
        }
    }
    /// An outline around one place that needs a look.
    pub fn point(mut self, at: Option<Pos>) -> Self {
        self.marks.extend(at.map(|p| mark(Area::at(p), GOLD, 0.16)));
        self
    }
    pub fn show(&self, ui: &Ui, ed: &mut Editor) {
        hide(ed);
        for (name, loose) in DRAWN.into_iter().zip(&self.blocks) {
            loose.clone().map(|loose| ed.previews.insert(name, loose));
        }
        ed.marks.insert(DRAWN[0], self.marks.clone());
        // The view was drawn before the dialog.
        ui.ctx().request_repaint();
    }
}
pub fn hide(ed: &mut Editor) {
    DRAWN.iter().for_each(|name| drop(ed.previews.remove(name)));
    ed.marks.remove(DRAWN[0]);
}
/// Only the sides that are in sight once all of it is done, or the floor of a district would
/// draw its whole fill.
fn loose(look: &Look, cells: Vec<(Pos, Id)>, around: &dyn Fn(Pos) -> Id, mode: Mode) -> Option<Loose> {
    let anchor = cells.first()?.0;
    let covers = |p: Pos, id: Id| {
        let next = around(p);
        next == id && look.model(id).glass || !next.is_air() && look.model(next).solid
    };
    let mut seen: Vec<GhostCell> = Vec::with_capacity(cells.len() / 2);
    for (p, id) in cells {
        let open = (0..6).filter(|i| !covers(p + DIRS[*i], id)).fold(0, |bits, i| bits | 1 << i);
        if open != 0 || !look.model(id).solid {
            seen.push(GhostCell { at: p - anchor, id, open });
        }
    }
    // From the top, because the largest previews have a limit and the deepest cells matter least.
    seen.sort_unstable_by_key(|c| (-c.at.y, -c.at.z, -c.at.x));
    let vertices = ghost::vertices(look, seen);
    // Drawn from the bottom up, or a floor would show through its roof more than the roof itself.
    let vertices: Vec<_> = vertices.rchunks_exact(6).flatten().copied().collect();
    Some(Loose { anchor, vertices: vertices.into(), mode, opacity: 1.0, ..Loose::default() })
}

/// The view behind a dialog: it can be turned, glides to what is planned, and comes back.
pub struct Scenery {
    model: Option<Model>,
    before: Option<Before>,
    framed: Area,
}
impl Scenery {
    pub fn new(ed: &Editor) -> Self {
        Self { model: None, before: Some(Before::of(ed)), framed: Area::EMPTY }
    }
    pub fn open(&mut self, ui: &Ui, ed: &mut Editor) {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
    }
    /// Bring an area into sight. The view rests while the last area still frames this one.
    pub fn look_at(&mut self, ui: &Ui, ed: &mut Editor, area: Area) {
        let side = |a: Area| a.size().max_element();
        let rests = self.framed.valid() && self.framed.contains(area) && side(area) * 3 >= side(self.framed);
        if !area.valid() || rests {
            return;
        }
        if let Some(model) = &self.model {
            self.framed = area;
            model.frame(ui, ed, area, 9.0);
        }
    }
    /// The same, when the dialog covers what could be seen beside it.
    pub fn uncover(&mut self, ui: &Ui, ed: &mut Editor, area: Area) {
        if self.model.as_ref().is_some_and(|m| m.covers(ui, ed, area)) {
            self.look_at(ui, ed, area);
        }
    }
    /// Without `keep` the view is as it was before the dialog. Only the first call counts.
    pub fn close(&mut self, ed: &mut Editor, keep: bool) {
        self.model = None;
        hide(ed);
        if let Some(before) = self.before.take().filter(|_| !keep) {
            before.restore(ed);
        }
    }
}

/// A map for the screen, made on another thread. Several pixels stand for each column of blocks,
/// so all of them look equally wide at any size.
pub fn chart(picture: &Picture) -> Arc<ColorImage> {
    let size = [picture.width as usize, picture.height as usize];
    if size[0] * size[1] == 0 || size.iter().any(|n| *n > 8192) {
        return Arc::default();
    }
    let times = (1024 / size[0].max(size[1])).clamp(1, 4);
    let small = ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
    let large = [size[0] * times, size[1] * times];
    let pixels = (0..large[1]).flat_map(|y| {
        let row = &small.pixels()[y / times * size[0]..][..size[0]];
        row.iter().flat_map(move |c| std::iter::repeat_n(*c, times))
    });
    Arc::new(ColorImage::new(large, pixels.collect()))
}
/// A map from above.
#[derive(Default)]
pub struct Map(Option<TextureHandle>);
impl Map {
    pub fn set(&mut self, ui: &Ui, image: &Arc<ColorImage>) {
        let seen = image.resolution()[0] * image.resolution()[1] > 0;
        self.0 = seen.then(|| ui.ctx().load_texture("map", image.clone(), TextureOptions::LINEAR));
    }
    pub fn paint(&self, painter: &Painter, place: Rect) {
        if let Some(texture) = &self.0 {
            let all = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture.id(), place, all, Color32::WHITE);
        }
    }
    /// The picture in the middle of a dark field, as large as it fits, and its place.
    pub fn show(&self, ui: &mut Ui, name: &str, size: Vec2, sense: Sense) -> (Response, Rect) {
        let (rect, response) = ui.allocate_exact_size(size, sense);
        ui.painter().rect_filled(rect, 6.0, theme::rgb(0x20_29_32));
        let mut place = Rect::from_center_size(rect.center(), Vec2::ZERO);
        if let Some(texture) = &self.0 {
            let (room, picture) = (size - vec2(8.0, 8.0), texture.resolution_vec2());
            let zoom = (room.x / picture.x).min(room.y / picture.y);
            place = Rect::from_center_size(rect.center(), picture * zoom);
            let scale = ui.ctx().pixels_per_point();
            let corner = (place.min.to_vec2() * scale).round() / scale;
            place = Rect::from_min_size(corner.to_pos2(), place.size());
            self.paint(ui.painter(), place);
        }
        (response.named(name), place)
    }
}

/// The end of a dialog: what the plan does, and below it the agreement beside the buttons.
pub struct End<'a> {
    /// Names the text and the agreement.
    pub names: [&'a str; 2],
    /// The room for the text, so nothing moves when it changes.
    pub lines: usize,
    /// Other buttons, with what they do.
    pub left: &'a [(&'a str, &'a str)],
    pub primary: &'a str,
}
/// Of a line of text.
const LINE: f32 = 17.0;
impl End<'_> {
    pub fn height(&self) -> f32 {
        self.lines as f32 * LINE + 8.0 + 6.0 + 8.0 + HEIGHT + 2.0
    }
    pub fn show<S: Clone + PartialEq + Send + 'static, T: Effect + Send + 'static>(
        self,
        ui: &mut Ui,
        live: &mut Live<S, T>,
        summary: &str,
    ) -> Pressed {
        let width = ui.available_width();
        let (_, place) = ui.allocate_space(vec2(width, self.lines as f32 * LINE));
        let (text, color) = match live.problem.as_str() {
            "" => (summary, theme::TEXT),
            problem => (problem, theme::PROBLEM),
        };
        let mut words = ui.new_child(UiBuilder::new().max_rect(place).id_salt(self.names[0]));
        words.spacing_mut().scroll.floating = true;
        // The rare text that needs more room can be scrolled.
        let area = egui::ScrollArea::vertical().max_height(place.height()).auto_shrink(false);
        area.show(&mut words, |ui| says(note(ui, text, color), self.names[0], text));

        let (mut x, top) = (place.min.x, ui.cursor().min.y + 6.0);
        let mut hints = Vec::new();
        for (text, hint) in self.left {
            let width = Button { text, kind: Kind::Boxed, ..Button::default() }.width(ui) + 24.0;
            hints.push((Rect::from_min_size(pos2(x, top), vec2(width, HEIGHT)), *hint));
            x += width + 8.0;
        }
        let plan = live.shown.as_ref().filter(|_| live.problem.is_empty());
        let consent = plan.and_then(Effect::consent).map(str::to_owned);
        if let Some(text) = consent {
            let room = Rect::from_min_max(pos2(x, top + 6.0), pos2(x + 330.0, top + HEIGHT));
            let mut child = ui.new_child(UiBuilder::new().max_rect(room).id_salt(self.names[1]));
            check_with(&mut child, &mut live.agree, &text, "").named(self.names[1]);
        }
        let left: Vec<_> = self.left.iter().map(|b| (b.0, true)).collect();
        let footer =
            Footer { left: &left, primary: self.primary, enabled: live.allowed(), ..Footer::default() };
        let pressed = footer.show(ui);
        for (i, (place, hint)) in hints.into_iter().enumerate() {
            tip(ui.interact(place, ui.scope_id().with(("hint", i)), Sense::hover()), hint);
        }
        pressed
    }
}
/// A whole number that counts while it is typed, because the plan follows it.
pub fn whole(ui: &mut Ui, field: Number, value: &mut i32, place: Option<Rect>) -> Response {
    Number { live: true, ..field }.show_in(ui, value, place)
}
/// A chooser for one block. The likely ones come first, then all others.
pub struct Blocks {
    picker: Picker,
    ids: Vec<Id>,
}
impl Blocks {
    /// `first` is chosen. The block in hand and the hotbar follow it.
    pub fn new(ed: &Editor, first: Id) -> Self {
        const USUAL: [&str; 6] = ["dirt", "stone", "grass_block", "gravel", "stone_bricks", "cobblestone"];
        let mut titles = FxHashSet::default();
        let near = [first, ed.tools.settings.selected].into_iter().chain(ed.tools.hotbar);
        let mut ids: Vec<Id> = near.chain(USUAL.map(block)).filter(|id| !id.is_air()).collect();
        let mut known = FxHashSet::default();
        ids.retain(|id| {
            known.insert(*id) && (titles.insert(id.title()) || *id == first || id.name().contains('['))
        });
        ids.extend(catalog().iter().copied().filter(|id| !titles.contains(&id.title())));
        let entries = ids.iter().map(|id| Entry { text: id.title(), icon: *id }).collect();
        Self { picker: Picker::new(entries), ids }
    }
    pub fn show(&mut self, ed: &Editor, ui: &mut Ui, name: &str, width: f32, value: &mut Id) -> Response {
        let before = self.picker.chosen().map(|i| self.ids[i]);
        if before.is_some_and(|id| id != *value) && !value.is_air() {
            *self = Self::new(ed, *value);
        }
        let response = self.picker.show(ed, ui, name, width);
        if let Some(i) = self.picker.chosen() {
            *value = self.ids[i];
        }
        response
    }
}
/// Everything that differs between two versions of a project.
pub fn changes(before: &World, after: &World) -> Writes {
    let mut writes = Writes::default();
    for key in before.unshared(after) {
        for p in Area::of_section(key).cells() {
            let id = after.get(p);
            if id != before.get(p) {
                writes.insert(p, Cell { block: id, ..Cell::default() });
            }
        }
    }
    writes
}
/// A small build for a picture of this size in points, seen as large as it fits.
pub fn small(ui: &Ui, world: World, size: Vec2) -> Second {
    let mut second = Second::new(world);
    let (all, scale) = (second.world.bounds(), f64::from(ui.ctx().pixels_per_point()));
    let c = &mut second.camera;
    (c.size, c.scale) = (DVec2::new(f64::from(size.x), f64::from(size.y)) * scale, scale);
    enclose(c, all, &second.planes);
    second.fresh = false;
    second
}
/// Move a camera of the second picture to or from its target until the whole area just
/// fits. There are no toolbars around that picture to leave room for.
pub fn enclose(camera: &mut Camera, area: Area, planes: &Planes) {
    camera.fit(area, None, planes, false);
    camera.target = area.center();
    let (lo, hi) = (area.lo.as_dvec3(), area.hi.as_dvec3() + 1.0);
    let corners =
        (0..8).map(|i| DVec3::from_array([0, 1, 2].map(|k| if i & 1 << k == 0 { lo[k] } else { hi[k] })));
    for _ in 0..12 {
        let view = camera.view(planes);
        let aside = |p| view.project(p).map_or(4.0, |at| ((at / view.size) * 2.0 - 1.0).abs().max_element());
        camera.distance *= (corners.clone().map(aside).fold(0.0, f64::max) / 0.9).clamp(0.6, 2.0);
    }
}
