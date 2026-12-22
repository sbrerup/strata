//! Bring linked copies up to date with their source, after a look at every difference.

use crate::gui::controls;
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::{Editor, Tab};
use crate::gui::ghost;
use crate::gui::jobs::Task;
use crate::gui::parts::{self, turned};
use crate::gui::theme::{self, font};
use crate::gui::widgets::line;
use egui::{Align2, Color32, Ui, Vec2, vec2};
use std::sync::Arc;
use std::time::Instant;
use strata_assets::Look;
use strata_core::parts::{Part, PartChanges, compare_copies, update_copies};
use strata_core::{Area, Id, Pos, Result, World, coords, local, section};
use strata_core::{amount, copies};
use strata_edit::{CORAL, MINT, Mark, Outline};
use strata_render::{Loose, LooseVertex, Mode};

/// More changed blocks than this are only outlined, copy by copy.
const MOST_SHOWN: usize = 150_000;
const PLACED: &str = "updates";
const REMOVED: &str = "updates removed";
const ROW: f32 = 28.0;
const EQUAL: &str = "All copies match the source";

/// What is different in the copies of a part, and how it looks in the view.
struct Found {
    part: Part,
    revision: i64,
    changes: PartChanges,
    anchor: Pos,
    placed: Arc<Vec<LooseVertex>>,
    removed: Arc<Vec<LooseVertex>>,
}
fn compare(mut w: World, part: Part, join: bool, look: &Look) -> Result<Found> {
    let revision = w.revision;
    let changes = compare_copies(&w, &part, join)?;
    let anchor = section(part.source.lo) * 16;
    let (placed, removed) = Default::default();
    let mut found = Found { part, revision, changes, anchor, placed, removed };
    if !(1..=MOST_SHOWN).contains(&found.changes.total()) {
        return Ok(found);
    }
    // Update a copy of the project and see which blocks are not what they were.
    w.begin("Preview");
    update_copies(&mut w, &found.part, join)?;
    let (mut placed, mut removed) = (Vec::new(), Vec::new());
    for (key, before) in w.active.take().iter().flat_map(|e| &e.changes) {
        let now = w.chunks.get(key);
        for i in 0..4096 {
            let old = before.as_ref().map_or(Id::AIR, |c| c.at(i));
            let new = now.map_or(Id::AIR, |c| c.at(i));
            if old != new {
                let list = if new.is_air() { &mut removed } else { &mut placed };
                list.push((*key * 16 + local(i), if new.is_air() { old } else { new }));
            }
        }
    }
    let vertices = |cells| Arc::new(ghost::vertices(look, ghost::cells(cells, anchor)));
    (found.placed, found.removed) = (vertices(placed), vertices(removed));
    Ok(found)
}

/// Compare the copies of the chosen part with it.
pub fn open(ed: &mut Editor) {
    let Some(part) = parts::chosen(ed).filter(|p| !p.copies.is_empty()).cloned() else { return };
    if ed.parts.comparing.is_none() {
        start(ed, part);
    }
}
fn comparison(ed: &Editor, part: Part) -> impl FnOnce() -> Result<Found> + Send + use<> {
    let (join, look) = (ed.tools.settings.connect, ed.assets.look());
    let mut w = ed.world.snapshot();
    w.revision = ed.world.revision;
    move || compare(w, part, join, &look)
}
/// The part as the project has it now.
fn current(ed: &Editor, uid: &str) -> Option<Part> {
    ed.world.parts.iter().find(|p| p.uid == uid && !p.copies.is_empty()).cloned()
}
fn start(ed: &mut Editor, part: Part) {
    ed.parts.comparing = Some(Instant::now());
    let project = ed.projects;
    ed.later(comparison(ed, part), move |ed, found| {
        if ed.projects != project {
            return;
        }
        ed.parts.comparing = None;
        // Whoever went on to something else does not want to be interrupted.
        if ed.tab != Tab::Parts || ed.play.is_some() || ed.dialogs.any() {
            return;
        }
        match found {
            Err(e) => ed.warn(e.to_string()),
            Ok(found) if found.revision != ed.world.revision => {
                if let Some(part) = current(ed, &found.part.uid) {
                    start(ed, part);
                }
            }
            Ok(found) if found.changes.total() == 0 => ed.toast(EQUAL),
            Ok(found) => {
                show(ed, &found);
                ed.show_dialog(Updates { found, again: Task::default(), positions: 0, chosen: None });
            }
        }
    });
}
/// The changed blocks as they will be, the ones that will go, and which copies they are in.
fn show(ed: &mut Editor, found: &Found) {
    let part = &found.part;
    let changed = found.changes.per_copy.iter().enumerate().filter(|(_, n)| **n > 0);
    let edges = |i: usize| Outline::Cells(part.copy_area(i));
    let mark = |(i, _): (usize, &usize)| Mark { outline: edges(i), color: MINT, fill: 0.0, opacity: 0.8 };
    let mut marks: Vec<_> = changed.map(mark).collect();
    if found.placed.is_empty() && found.removed.is_empty() {
        marks.iter_mut().for_each(|m| (m.fill, m.color) = (0.12, CORAL));
    }
    ed.marks.insert(PLACED, marks);
    for (name, vertices, mode) in
        [(PLACED, &found.placed, Mode::Placing), (REMOVED, &found.removed, Mode::Removing)]
    {
        let vertices = vertices.clone();
        let loose = Loose {
            anchor: found.anchor,
            vertices,
            mode,
            opacity: 1.0,
            reticle: glam::Vec2::ZERO,
            through: false,
            held: None,
        };
        ed.previews.insert(name, loose);
    }
}

struct Updates {
    found: Found,
    /// The next comparison, after somebody else changed the project.
    again: Task<Found>,
    /// 1 while the changed positions are listed instead of the copies.
    positions: usize,
    chosen: Option<usize>,
}
impl Dialog for Updates {
    fn id(&self) -> &'static str {
        "reviewUpdatesDialog"
    }
    fn title(&self) -> String {
        "Review linked copies".into()
    }
    fn size(&self) -> Vec2 {
        vec2(540.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    /// Beside what it shows in the view.
    fn side(&self) -> f32 {
        1.0
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove(PLACED);
        ed.previews.remove(PLACED);
        ed.previews.remove(REMOVED);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if !self.keep_up(ed) {
            return false;
        }
        let width = ui.available_width();
        let which = copies(self.found.part.copies.len() as i64, "linked ");
        controls::heading(ui, &format!("Update {which} of “{}”?", self.found.part.name));
        self.figures(ui, width);
        controls::muted(
            ui,
            "Copies will match the source, including empty cells. Protected exceptions stay in place. Other \
             local edits will be overwritten.",
        );
        ui.add_space(4.0);
        let sample = &self.found.changes.sample;
        let first = format!("Changed positions (first {})", sample.len());
        let positions = if self.found.changes.total() > sample.len() { &first } else { "Changed positions" };
        if controls::choice(ui, &mut self.positions, &[("Copies", None), (positions, None)]) {
            self.chosen = None;
        }
        let list = self.list(ui, width);
        if let Some(area) = list {
            beside(ed, ui, area);
        }
        let enabled = !self.again.running();
        let footer = Footer { primary: "Update copies", enabled, careful: true, ..Footer::default() };
        match footer.show(ui) {
            Pressed::Primary => {
                let (part, join) = (self.found.part.clone(), ed.tools.settings.connect);
                ed.apply("Update linked copies", move |w| update_copies(w, &part, join));
                false
            }
            Pressed::Cancel => false,
            _ => true,
        }
    }
}
impl Updates {
    /// Compare again when the project changed behind the dialog. False when nothing is left to do.
    fn keep_up(&mut self, ed: &mut Editor) -> bool {
        match self.again.poll() {
            Some(Ok(found)) => {
                self.found = found;
                show(ed, &self.found);
            }
            Some(Err(e)) => {
                ed.warn(e.to_string());
                return false;
            }
            None => {}
        }
        if self.found.revision != ed.world.revision && !self.again.running() {
            let Some(part) = current(ed, &self.found.part.uid) else { return false };
            self.again = ed.task(comparison(ed, part));
        }
        if self.found.changes.total() == 0 {
            ed.toast(EQUAL);
        }
        self.found.changes.total() > 0
    }
    fn figures(&self, ui: &mut Ui, width: f32) {
        let c = &self.found.changes;
        let figures = [
            (c.added, "addition", theme::MINT),
            (c.replaced, "replacement", theme::GOLD),
            (c.removed, "removal", theme::CORAL),
            (c.objects, "object", theme::SKY),
        ];
        let (_, rect) = ui.allocate_space(vec2(width, 22.0));
        let mut x = rect.min.x;
        for (n, one, color) in figures {
            let color = if n > 0 { color } else { theme::MUTED };
            let at = egui::pos2(x, rect.center().y);
            let text = amount(n as i64, one);
            x = line(ui, at, Align2::LEFT_CENTER, &text, font(13.0, 600), color, rect.max.x - x).max.x + 20.0;
        }
    }
    /// The copies or the positions. Gives the place that was clicked.
    fn list(&mut self, ui: &mut Ui, width: f32) -> Option<Area> {
        let (part, changes) = (&self.found.part, &self.found.changes);
        let positions = self.positions == 1;
        let rows = if positions { changes.sample.len() } else { part.copies.len() };
        // Both lists are as high as the one of the copies, so that nothing below them moves.
        let size = vec2(width, (part.copies.len() as f32).clamp(3.0, 9.0) * ROW + 2.0);
        let name = if positions { "changedPositions" } else { "changedCopies" };
        let hit = controls::rows(ui, name, size, ROW, rows, self.chosen, |ui, i, rect, color| {
            let y = rect.center().y;
            let text = |x: f32, align: Align2, text: &str, color: Color32, width: f32| {
                let at = egui::pos2(rect.min.x + x, y);
                line(ui, at, align, text, font(13.0, 400), color, width);
            };
            if positions {
                return text(10.0, Align2::LEFT_CENTER, &coords(changes.sample[i], "   "), color, 300.0);
            }
            let copy = &part.copies[i];
            let n = changes.per_copy.get(i).copied().unwrap_or(0);
            let quiet = if self.chosen == Some(i) { color } else { theme::MUTED };
            text(10.0, Align2::LEFT_CENTER, &format!("Copy {}", i + 1), color, 72.0);
            text(84.0, Align2::LEFT_CENTER, &coords(copy.at, "  "), quiet, 116.0);
            let turn = if copy.orientation == 0 { "0°".into() } else { turned(copy.orientation) };
            text(204.0, Align2::LEFT_CENTER, &turn, quiet, 88.0);
            let right = rect.width() - 12.0;
            let edited = if n > 0 { color } else { quiet };
            text(right, Align2::RIGHT_CENTER, &amount(n as i64, "change"), edited, 98.0);
            let kept = copy.overrides.len();
            if kept > 0 {
                text(right - 100.0, Align2::RIGHT_CENTER, &amount(kept as i64, "exception"), quiet, 90.0);
            }
        });
        let i = controls::row_of(&hit?);
        self.chosen = Some(i);
        if positions { changes.sample.get(i).map(|p| Area::at(*p)) } else { Some(part.copy_area(i)) }
    }
}
/// Frame an area in the part of the view that the dialog does not cover.
pub fn beside(ed: &mut Editor, ui: &Ui, area: Area) {
    let Some(view) = ed.viewport.rect else { return };
    let dialog = ui.max_rect().expand(18.0);
    let (left, right) = (dialog.min.x - view.min.x, view.max.x - dialog.max.x);
    let free = left.max(right).clamp(0.0, view.width());
    let camera = &mut ed.tools.camera;
    if free < 120.0 {
        return camera.fit(area, None, &ed.tools.planes, false);
    }
    // As if the view were only as wide as what is free, then moved over there.
    let full = camera.size.x;
    camera.size.x = f64::from(free / view.width()) * full;
    camera.fit(area, None, &ed.tools.planes, false);
    let side = if left >= right { -1.0 } else { 1.0 };
    camera.pan(glam::DVec2::new(side * (full - camera.size.x) / 2.0, 0.0));
    camera.size.x = full;
}
