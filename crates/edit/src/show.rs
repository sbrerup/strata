//! What the view draws for the tool: the preview, outlines, the label and the gizmo.

use crate::aim::{Same, Stage};
use crate::brush::Brush;
use crate::camera::View;
use crate::input::Tool;
use crate::orient::placement_hint;
use crate::plane::Planes;
use crate::sketch::{self, Run, Sketch, fills};
use crate::stamp::MOST_JOINED;
use crate::tool::{Anchor, Gesture, Settings, ToolState};
use glam::{DVec2, DVec3};
use std::sync::Arc;
use strata_core::connect::{auto_connects, partner};
use strata_core::survey::site_block;
use strata_core::{Area, Clip, DIRS, Id, Pos, World, coords, dims, reading_order};

/// Red, green, blue and alpha.
pub type Color = [u8; 4];
pub const MINT: Color = [0x66, 0xe9, 0xc2, 255];
pub const CORAL: Color = [0xff, 0x8b, 0x80, 255];
pub const SKY: Color = [0x90, 0xc9, 0xff, 255];
pub const GOLD: Color = [0xff, 0xcf, 0x77, 255];
const FLASH: Color = [0xcd, 0xff, 0xec, 255];
const SELECTION: Color = [0xff, 0xcc, 0x68, 255];
const PROTECTED: Color = [0xd0, 0x90, 0xff, 255];
const CONFLICT: Color = [0xff, 0x68, 0x5e, 255];
const PROBLEM: Color = [0xff, 0x79, 0x72, 255];
const SUPPORT: Color = [0x70, 0xaa, 0xff, 255];
/// X, Y and Z.
pub const AXES: [Color; 3] = [[0xfb, 0x7c, 0x81, 255], [0x85, 0xd6, 0x98, 255], [0x70, 0xaa, 0xff, 255]];
/// The fill of a box, as a part of full strength.
const BOX_FILL: f32 = 32.0 / 255.0;

/// More cells than this are shown as an outline only.
const MOST_CELLS: usize = 180_000;
const MOST_PASTED: i64 = 95_000;
const MOST_CHECKED: i64 = 100_000;
const MOST_CONFLICTS: usize = 64;

const FLASH_TIME: f64 = 0.165;
const FADE_TIME: f64 = 0.155;
/// A preview that moves to another height waits this long, and then appears.
const RISE_WAIT: f64 = 0.09;
const RISE_TIME: f64 = 0.13;

/// One cell of a preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostCell {
    /// Relative to the anchor of the preview.
    pub at: Pos,
    pub id: Id,
    /// A bit for every direction of `DIRS` in which the preview has no other cell. Faces
    /// that a neighbor covers are drawn only where their bit is set.
    pub open: u8,
}
/// The blocks that a click would place, or take away.
#[derive(Clone, Debug)]
pub struct Ghost {
    pub anchor: Pos,
    /// From the bottom up. Full blocks with others on all sides are left out, because
    /// nothing of them shows.
    pub cells: Arc<Vec<GhostCell>>,
    pub erase: bool,
    /// Drawn through whatever is in front.
    pub through: bool,
    /// Another number means other cells. Moving the anchor alone keeps it.
    pub version: u64,
}
/// What the cells of a preview depend on. A brush or a paste looks the same everywhere.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GhostCause {
    Brush { id: Id, brush: Brush, above: i32 },
    Paste(Same<Clip>),
    Here(Box<Here>),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Here {
    stage: Stage,
    tool: Tool,
    settings: Settings,
    planes: Planes,
    anchor: Option<Anchor>,
    focus: Pos,
    id: Id,
    erase: bool,
    plan: Vec<(Pos, Id)>,
}

/// Mark the sides of each cell that no other one covers, and leave out what cannot be
/// seen. The cells come sorted.
pub(crate) fn open_sides(cells: Vec<(Pos, Id)>, anchor: Pos) -> Vec<GhostCell> {
    let mut out: Vec<_> =
        cells.into_iter().map(|(p, id)| GhostCell { at: p - anchor, id, open: 0b11_1111 }).collect();
    let key = |p: Pos| (p.y, p.z, p.x);
    for direction in [0, 2, 4] {
        // The neighbors come in the same order as the cells, so one pass finds them all.
        let mut next = 0;
        for i in 0..out.len() {
            let beside = out[i].at + DIRS[direction];
            while next < out.len() && key(out[next].at) < key(beside) {
                next += 1;
            }
            if out.get(next).is_some_and(|c| c.at == beside) {
                out[i].open &= !(1 << direction);
                out[next].open &= !(2 << direction);
            }
        }
    }
    out.retain(|c| c.open != 0 || !fills(c.id));
    out
}

/// What happened last, for a short flash and a faint next preview.
#[derive(Clone, Debug, Default)]
pub(crate) struct Feedback {
    area: Option<Area>,
    stamp: Vec<(Pos, Id)>,
    removed: bool,
    /// Where the pointer was and the spot in the build under it, until one of them moves on.
    pub resting: Option<(DVec2, DVec3)>,
    since: Option<u64>,
}
impl Feedback {
    pub fn new(
        area: Area,
        stamp: Vec<(Pos, Id)>,
        removed: bool,
        resting: Option<(DVec2, DVec3)>,
        now: u64,
        settings: &Settings,
    ) -> Self {
        let since = (!settings.reduce_motion).then_some(now);
        Self { area: Some(area), stamp, removed, resting, since }
    }
    fn age(&self, now: u64) -> Option<f64> {
        self.since.map(|t| now.saturating_sub(t) as f64 * 1e-9)
    }
    pub fn running(&self, now: u64) -> bool {
        self.age(now).is_some_and(|age| age < FLASH_TIME)
    }
}

/// Where the next block was last shown. Passing over other blocks on the way to the next
/// place must not make it hop up and down.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rise {
    /// The height, and the surface by its axis and layer.
    at: Option<(i32, (usize, i32))>,
    /// When the height changed.
    since: Option<u64>,
}
impl Rise {
    pub fn on(cell: Pos, normal: Pos) -> Self {
        let axis = (0..3).find(|a| normal[*a] != 0).unwrap_or(1);
        Self { at: Some((cell.y, (axis, cell[axis]))), since: None }
    }
    /// Along one surface the height may change freely.
    fn follow(&mut self, cell: Pos, normal: Pos, now: u64) {
        let next = Self::on(cell, normal);
        let hops = self.at.zip(next.at).is_some_and(|(a, b)| a.0 != b.0 && a.1 != b.1);
        *self = Self { since: if hops { Some(now) } else { self.since }, ..next };
    }
    /// From 0 to 1 while the preview appears at its new height.
    fn shown(&self, now: u64) -> f64 {
        let Some(since) = self.since else { return 1.0 };
        let t = ((now.saturating_sub(since) as f64 * 1e-9 - RISE_WAIT) / RISE_TIME).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
    pub fn running(&self, now: u64) -> bool {
        self.shown(now) < 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    /// The twelve edges around the cells of a box.
    Cells(Area),
    /// The outer contour of a block's model as the eye sees it.
    Block(Pos, Id),
    /// One side of a box of a block.
    Face {
        lo: DVec3,
        hi: DVec3,
        normal: Pos,
    },
    Line(DVec3, DVec3),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub outline: Outline,
    pub color: Color,
    /// How much of the color fills the inside, 0 to 1.
    pub fill: f32,
    pub opacity: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub color: Color,
}
/// In physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gizmo {
    pub center: DVec2,
    /// The ends of the positive arms. The negative ones lie opposite.
    pub tips: [DVec2; 3],
    pub hover: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// The thin cross with an open center.
    Precise,
    OpenHand,
    ClosedHand,
    Pointing,
}

pub(crate) fn sorted(mut cells: Vec<(Pos, Id)>) -> Vec<(Pos, Id)> {
    cells.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
    cells
}

impl ToolState {
    pub(crate) fn update_ghost(&mut self, w: &World) {
        self.update_conflicts(w);
        let Some(cause) = self.ghost_cause(w) else {
            (self.ghost, self.ghost_cause) = (None, None);
            return;
        };
        let (focus, through) = (self.aim.focus, self.aim.through && self.single());
        if self.ghost_cause.as_ref() == Some(&cause) {
            if let Some(ghost) = &mut self.ghost {
                (ghost.anchor, ghost.through) = (focus, through);
            }
            return;
        }
        let mut sketch = std::mem::take(&mut self.sketch);
        let cells = self.ghost_cells(w, &mut sketch).unwrap_or_default();
        self.sketch = sketch;
        self.ghost_cause = Some(cause);
        let erase = self.aim.erasing;
        if let Some(ghost) = self.ghost.as_mut().filter(|g| *g.cells == cells) {
            // Even ground looks the same from cell to cell.
            (ghost.anchor, ghost.through, ghost.erase) = (focus, through, erase);
            self.sketch.spare = cells;
            return;
        }
        self.ghost_version += 1;
        let (cells, version) = (Arc::new(cells), self.ghost_version);
        let new = (!cells.is_empty()).then_some(Ghost { anchor: focus, cells, erase, through, version });
        let old = std::mem::replace(&mut self.ghost, new);
        self.sketch.spare = old.and_then(|g| Arc::try_unwrap(g.cells).ok()).unwrap_or_default();
    }
    /// None when nothing is shown.
    fn ghost_cause(&self, w: &World) -> Option<GhostCause> {
        let (aim, s) = (&self.aim, &self.settings);
        let shows = self.tool == Tool::Paste || self.tool.is_brush() || self.tool.is_shape();
        let idle = matches!(self.gesture, Gesture::Idle) && !self.pan_key;
        if aim.hit.is_none() || !shows || !idle || aim.sampling || aim.issue.is_some() {
            return None;
        }
        if self.tool == Tool::Paste {
            let shown = self.clipboard.world.count <= MOST_PASTED;
            return shown.then(|| GhostCause::Paste(Same(self.clipboard.clone())));
        }
        if self.area(aim).volume() * self.mirror().copies() as f64 > MOST_CELLS as f64 {
            return None;
        }
        let plain = self.tool == Tool::Build && !self.single() && !aim.erasing;
        let area = self.area(aim);
        let plain = plain && strata_core::legal(area.lo) && strata_core::legal(area.hi);
        if plain && !s.mirror.is_on() && !auto_connects(aim.id) {
            let above = (self.planes.ceiling() - aim.focus.y).min(s.brush.radius);
            return Some(GhostCause::Brush { id: aim.id, brush: s.brush, above });
        }
        Some(GhostCause::Here(Box::new(Here {
            stage: Stage::of(w),
            tool: self.tool,
            settings: *s,
            planes: self.planes,
            anchor: self.anchor,
            focus: aim.focus,
            id: aim.id,
            erase: aim.erasing,
            plan: aim.plan.cells.clone(),
        })))
    }
    /// The very cells that a click would write, sorted from the bottom up.
    fn ghost_cells(&self, w: &World, sketch: &mut Sketch) -> Option<Vec<GhostCell>> {
        let aim = &self.aim;
        if self.tool == Tool::Paste {
            let mut cells = Vec::with_capacity(self.clipboard.world.count as usize);
            self.clipboard.visit(|p, id| cells.push((p + aim.focus, id)));
            return Some(open_sides(sorted(cells), aim.focus));
        }
        let site = self.land().site();
        if self.single() {
            let shown = |(p, id): &(Pos, Id)| (*p, if id.is_air() { site_block(w, site, *p) } else { *id });
            let cells = aim.plan.cells.iter().map(shown).filter(|(_, id)| !id.is_air());
            return Some(open_sides(cells.collect(), aim.focus));
        }
        let ink = self.ink(aim);
        let runs: Vec<Run> = if self.tool.is_brush() {
            self.settings.brush.runs(aim.focus).collect()
        } else {
            sketch::runs(self.shape_cells(aim).ok()?)
        };
        let count = runs.iter().map(|(_, n)| *n as usize).sum::<usize>() * ink.mirror.copies();
        let joins = self.settings.connect && !aim.erasing && auto_connects(aim.id) && count <= MOST_JOINED;
        if !joins && self.tool != Tool::Line {
            return Some(sketch.draw(&ink, &runs, (w, site), aim.focus));
        }
        let scene = self.scene(w, &crate::pick::no_boxes);
        let blocks = scene.reader();
        let cells = runs.into_iter().flat_map(sketch::cells);
        let cells = ink.preview(cells, MOST_CELLS, &|p| blocks.get(p), joins)?;
        Some(open_sides(sorted(cells), aim.focus))
    }
    fn update_conflicts(&mut self, w: &World) {
        let hidden = self.tool != Tool::Paste || self.aim.hit.is_none() || self.land().site().is_none();
        if hidden || self.clipboard.world.count > MOST_CHECKED {
            (self.conflicts, self.conflict_cause) = Default::default();
            return;
        }
        let cause = Some((Same(self.clipboard.clone()), self.aim.focus, Stage::of(w)));
        if self.conflict_cause != cause {
            self.conflicts = self.find_conflicts(w);
            self.conflict_cause = cause;
        }
    }
    fn find_conflicts(&self, w: &World) -> Vec<Pos> {
        let land = self.land();
        let scene = self.scene(w, &crate::pick::no_boxes);
        let blocks = scene.reader();
        let blocked = |p: Pos, id: Id| {
            let there = blocks.get(p);
            land.protects(p) || (!there.is_air() && there != id)
        };
        let mut cells = Vec::new();
        self.clipboard.visit(|p, id| {
            let p = p + self.aim.focus;
            if blocked(p, id) {
                cells.push((p, id));
            }
        });
        if cells.len() > MOST_CONFLICTS {
            cells.select_nth_unstable_by_key(MOST_CONFLICTS, |(p, _)| reading_order(*p));
            cells.truncate(MOST_CONFLICTS);
        }
        sorted(cells).into_iter().map(|(p, _)| p).collect()
    }
    /// The blocks to draw in front of the pointer, as of the last `refresh`.
    pub fn ghost(&self) -> Option<&Ghost> {
        self.ghost.as_ref().filter(|_| !self.steering() && self.strength() > 0.0)
    }
    /// How strong the preview is. After a click in Build, only the block just placed is
    /// shown until the pointer moves on.
    pub fn strength(&self) -> f64 {
        if !self.single() || !matches!(self.gesture, Gesture::Idle) {
            return 1.0;
        }
        let f = &self.feedback;
        match f.resting {
            Some(_) if self.tool == Tool::Build => 0.0,
            Some(_) => {
                let t = f.age(self.now).map_or(1.0, |age| (age / FADE_TIME).min(1.0));
                0.14 + 0.86 * t * t * (3.0 - 2.0 * t)
            }
            None => self.rise.shown(self.now),
        }
    }
    /// After every look at a new target.
    pub(crate) fn follow_height(&mut self) {
        let aim = &self.aim;
        let places = self.tool == Tool::Build && self.single() && !aim.sampling && !aim.through;
        if !places || self.settings.reduce_motion {
            self.rise = Rise::default();
        } else if let (Some(hit), None) = (aim.hit, self.feedback.resting) {
            self.rise.follow(aim.focus, hit.normal, self.now);
        }
    }

    /// The tool shows what it would do at the pointer.
    fn hovers(&self) -> bool {
        let gone = matches!(&self.gesture, Gesture::Stroke(s) if s.gap);
        let shown = self.tool != Tool::Hand && self.strength() > 0.0;
        self.aim.hit.is_some() && !gone && !self.steering() && !self.pan_key && shown
    }
    fn tint(&self) -> Color {
        let aim = &self.aim;
        if aim.erasing || aim.issue.is_some() {
            CORAL
        } else if aim.sampling || aim.through {
            SKY
        } else if self.tool == Tool::Select {
            GOLD
        } else {
            MINT
        }
    }
    /// Outlines in the order they are drawn, over the build and the preview.
    pub fn marks(&self, w: &World) -> Vec<Mark> {
        let mut out = Vec::new();
        let mut put = |outline, color, fill, opacity| out.push(Mark { outline, color, fill, opacity });
        let aim = &self.aim;
        if let Some(site) = self.land().site() {
            for area in &site.protected {
                put(Outline::Cells(*area), PROTECTED, 0.0, 1.0);
            }
            for p in &self.conflicts {
                put(Outline::Cells(Area::at(*p)), CONFLICT, BOX_FILL, 1.0);
            }
        }
        if let Some(area) = w.selection {
            put(Outline::Cells(area), SELECTION, BOX_FILL, 1.0);
        }
        if let Gesture::Move(m) = &self.gesture
            && let Some(spot) = m.spot.as_ref().filter(|s| s.footprint.valid())
        {
            let color = if spot.problem.is_none() { MINT } else { PROBLEM };
            put(Outline::Cells(spot.footprint), color, BOX_FILL, 1.0);
            if let Some(p) = spot.support {
                put(Outline::Cells(Area::at(p)), SUPPORT, 0.0, 1.0);
            }
        }
        let idle = matches!(self.gesture, Gesture::Idle);
        if self.tool == Tool::Detail && idle && !aim.sampling {
            let object = aim.object.and_then(|i| self.known.footprints.areas().get(i)).copied();
            if let Some(area) = object.or(aim.hit.map(|h| Area::at(h.cell))) {
                put(Outline::Cells(area), MINT, BOX_FILL, 1.0);
            }
        }
        let f = &self.feedback;
        if let (Some(age), Some(area)) = (f.age(self.now).filter(|age| *age < FLASH_TIME), f.area) {
            let left = (1.0 - age / FLASH_TIME) as f32;
            let color = if f.removed { CORAL } else { FLASH };
            if f.stamp.is_empty() {
                put(Outline::Cells(area), color, BOX_FILL, left * left);
            }
            for (p, id) in &f.stamp {
                put(Outline::Block(*p, *id), color, 0.21, left * left);
            }
        }
        if !self.hovers() || (self.tool == Tool::Detail && !aim.sampling) {
            return out;
        }
        let tint = self.tint();
        let visible = |p| site_block(w, self.land().site(), p);
        let Some(hit) = aim.hit else { return out };
        if aim.sampling {
            if hit.on_block() {
                put(Outline::Block(hit.cell, visible(hit.cell)), SKY, 0.16, 1.0);
            }
            return out;
        }
        if self.single() && aim.issue.is_none() {
            if let Gesture::Stroke(stroke) = &self.gesture {
                if stroke.last.is_empty() {
                    put(Outline::Cells(Area::at(aim.focus)), tint, 0.0, 1.0);
                }
                for (p, id) in &stroke.last {
                    put(Outline::Block(*p, *id), tint, 0.12, 1.0);
                }
                return out;
            }
            let opacity = self.strength() as f32;
            for (p, id) in &aim.plan.cells {
                let id = if id.is_air() { visible(*p) } else { *id };
                if id.is_air() {
                    put(Outline::Cells(Area::at(*p)), tint, 0.0, opacity);
                } else {
                    put(Outline::Block(*p, id), tint, if aim.erasing { 0.13 } else { 0.0 }, opacity);
                }
            }
            return out;
        }
        // Outlines remain even for edits that are too large for a preview.
        let mirror = self.mirror();
        match self.anchor.filter(|_| self.tool == Tool::Line) {
            Some(anchor) => {
                let middle = |p: Pos| p.as_dvec3() + 0.5;
                for i in 0..4 {
                    if (i & 1 != 0 && !mirror.x) || (i & 2 != 0 && !mirror.z) {
                        continue;
                    }
                    let (a, b) = (mirror.image(anchor.cell, i), mirror.image(aim.focus, i));
                    put(Outline::Line(middle(a), middle(b)), tint, 0.0, 1.0);
                }
            }
            None => {
                let opacity = self.strength() as f32;
                for area in mirror.areas(self.area(aim)) {
                    put(Outline::Cells(area), tint, BOX_FILL, opacity);
                }
                let places = self.tool == Tool::Build && !aim.erasing && self.settings.pair;
                if let Some(pair) = partner(aim.id).filter(|_| places && self.single()) {
                    for area in mirror.areas(Area::at(aim.focus + pair.offset)) {
                        put(Outline::Cells(area), tint, BOX_FILL, opacity);
                    }
                }
            }
        }
        if let Some(anchor) = self.anchor {
            put(Outline::Cells(Area::at(anchor.cell)), tint, 0.0, 1.0);
        }
        out
    }

    /// The words beside the pointer.
    pub fn label(&self, w: &World) -> Option<Label> {
        const GIZMO: [&str; 3] =
            ["Right   ·   YZ   ·   F4", "Top   ·   XZ   ·   F2", "Front   ·   XY   ·   F3"];
        let aim = &self.aim;
        let label = |text: String, color| (!text.is_empty()).then_some(Label { text, color });
        if let Gesture::Move(m) = &self.gesture {
            return match m.problem() {
                Some(problem) => label(problem.to_owned(), CORAL),
                None => label(format!("Move   {}", coords(m.by, ", ")), MINT),
            };
        }
        if let Some(axis) = aim.gizmo.filter(|_| matches!(self.gesture, Gesture::Idle)) {
            return label(GIZMO[axis].to_owned(), AXES[axis]);
        }
        if !self.hovers() || (self.tool == Tool::Detail && !aim.sampling) || self.strength() < 0.5 {
            return None;
        }
        if let Some(issue) = aim.issue {
            return label(issue.to_owned(), CORAL);
        }
        let there = site_block(w, self.land().site(), aim.focus);
        let mut hint = self.hint(w, there);
        if aim.through {
            let mut grid = format!("Grid   {}", self.planes.label());
            let idle = !matches!(self.gesture, Gesture::Stroke(_));
            if idle && self.tool == Tool::Build && !there.is_air() && !aim.erasing {
                grid += &format!("   ·   Replace {}", there.title());
            }
            if !hint.is_empty() {
                grid += "   ·   ";
            }
            hint = grid + &hint;
        }
        label(hint, self.tint())
    }
    fn hint(&self, w: &World, there: Id) -> String {
        let aim = &self.aim;
        if aim.sampling {
            return if aim.on_block() { format!("Pick   ·   {}", there.title()) } else { String::new() };
        }
        if self.single() {
            if let Gesture::Stroke(stroke) = &self.gesture {
                let moved = stroke.start != stroke.at;
                return if moved { dims(Area::new(stroke.start, stroke.at).size()) } else { String::new() };
            }
            let build = self.tool == Tool::Build;
            let blank = w.count == 0 && self.known.survey.is_none();
            return if self.tool == Tool::Paint && there.is_air() {
                "Paint existing blocks".to_owned()
            } else if build && blank && !aim.erasing && !aim.through {
                format!("Right-click to place   ·   {}", aim.id.title())
            } else if aim.erasing && self.tool != Tool::Erase {
                if there.is_air() { "Erase".to_owned() } else { format!("Erase   ·   {}", there.title()) }
            } else if !aim.merge.is_air() {
                format!("Merge   ·   {}", aim.id.title())
            } else if build && aim.on_block() {
                placement_hint(aim.id)
            } else {
                String::new()
            };
        }
        let area = self.area(aim);
        let mut hint = String::new();
        if self.anchor.is_some() || self.tool == Tool::Paste || self.tool.is_brush() {
            hint = if aim.erasing { "Erase   ·   ".to_owned() } else { hint } + &dims(area.size());
        }
        if self.planes.cut && area.hi.y > self.planes.ceiling() && self.tool != Tool::Select {
            hint += &format!("   ·   Clipped at Y {}", self.planes.origin.y);
        }
        if self.anchor.is_some() {
            hint += "   ·   Esc cancels";
        }
        hint
    }
    /// The upper left corner of a label of this size, all in physical pixels. The label of
    /// a single block stays beside it. None when the view is too small for one.
    pub fn label_place(&self, size: DVec2) -> Option<DVec2> {
        let scale = self.camera.scale.max(0.1);
        let view = self.camera.size / scale;
        let pointer = self.pointer? / scale;
        let size = size / scale;
        if view.x < 90.0 || view.y < 170.0 {
            return None;
        }
        let mut at = pointer + DVec2::new(19.0, 21.0);
        let idle = matches!(self.gesture, Gesture::Idle);
        if self.single() && self.aim.hit.is_some() && idle {
            let (mut left, mut right) = (pointer.x - 19.0, pointer.x + 19.0);
            let shown = self.camera.view(&self.planes);
            for i in 0..8 {
                let corner = DVec3::new(f64::from(i & 1), f64::from(i >> 1 & 1), f64::from(i >> 2));
                if let Some(p) = shown.project(self.aim.focus.as_dvec3() + corner) {
                    left = left.min(p.x / scale - 10.0);
                    right = right.max(p.x / scale + 10.0);
                }
            }
            if right + size.x < view.x - 10.0 && right < pointer.x + 170.0 {
                at.x = right;
            } else if left > size.x + 10.0 && left > pointer.x - 170.0 {
                at.x = left - size.x;
            }
        }
        if at.x + size.x > view.x - 10.0 {
            at.x = pointer.x - 18.0 - size.x;
        }
        at.x = at.x.max(10.0);
        let bottom = view.y - (view.y / 12.0).floor().clamp(42.0, 66.0) - 31.0;
        if at.y + size.y > bottom {
            at.y = (pointer.y - 18.0).min(bottom) - size.y;
        }
        at.y = at.y.max(72.0);
        Some((at * scale).round())
    }
    fn arms(&self, view: &View) -> (DVec2, [DVec2; 3]) {
        let scale = self.camera.scale;
        let center = DVec2::new(self.camera.size.x - 64.0 * scale, 70.0 * scale);
        (center, DVec3::AXES.map(|a| center + DVec2::new(view.right.dot(a), -view.up.dot(a)) * 36.0 * scale))
    }
    /// The axis whose ball is under a point.
    pub(crate) fn gizmo_at(&self, at: DVec2) -> Option<usize> {
        let (_, tips) = self.arms(&self.camera.view(&self.planes));
        tips.iter().position(|tip| tip.distance(at) < 13.0 * self.camera.scale)
    }
    pub fn gizmo(&self) -> Gizmo {
        let (center, tips) = self.arms(&self.camera.view(&self.planes));
        let hover = self.aim.gizmo.filter(|_| matches!(self.gesture, Gesture::Idle));
        Gizmo { center, tips, hover }
    }
    pub fn cursor(&self) -> Cursor {
        if self.steering() {
            Cursor::ClosedHand
        } else if self.aim.gizmo.is_some() && !self.busy() {
            Cursor::Pointing
        } else if (self.tool == Tool::Hand || self.pan_key) && !self.busy() {
            Cursor::OpenHand
        } else {
            Cursor::Precise
        }
    }
}
