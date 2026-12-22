//! Pictures and pixel lookups drawn by the processor, with no window or graphics card.
//!
//! The camera has no perspective, so every side of a model stays a parallelogram. The
//! picture is drawn at twice its size and averaged down. Work is shared between threads
//! by rows, and faces keep their order in each row, so the result is always the same.

use crate::furnish::{Decal, Furnisher, Surface};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;
use std::sync::Arc;
use strata_assets::{Face, Model, TILE, shade};
use strata_core::format::Picture;
use strata_core::survey::survey;
use strata_core::world::{Chunk, Chunks};
use strata_core::{Area, DIRS, Id, Intent, Pos, Result, Survey, World, fail, local, offset, section};

/// The names of straight views, in the order of `DIRS`. Each looks from that side.
pub const SIDES: [&str; 6] = ["east", "west", "top", "bottom", "south", "north"];
/// Behind every picture.
pub const BACKGROUND: [u8; 3] = [0x27, 0x2e, 0x38];
const MAX_CELLS: usize = 500_000;
const MAX_STATES: usize = 1024;
const MAX_GLASS: usize = 1_500_000;

/// Where a picture is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// From above a corner, after this many quarter turns.
    Turn(u8),
    /// Straight at one side, an index into `SIDES`.
    Side(u8),
}
impl View {
    pub fn turn(quarters: i64) -> Result<Self> {
        match quarters {
            0..=3 => Ok(Self::Turn(quarters as u8)),
            _ => fail!("Choose a rotation from 0 to 3 quarter-turns."),
        }
    }
    pub fn side(name: &str) -> Result<Self> {
        match SIDES.iter().position(|s| *s == name) {
            Some(i) => Ok(Self::Side(i as u8)),
            None => fail!("Choose an elevation from {}.", SIDES.join(", ")),
        }
    }
    /// A number of quarter turns or the name of a side.
    pub fn from_json(value: &Value) -> Result<Self> {
        match value.as_str() {
            Some(name) => Self::side(name),
            None => Self::turn(value.as_i64().unwrap_or(-1)),
        }
    }
    pub fn to_json(self) -> Value {
        match self {
            Self::Turn(n) => n.into(),
            Self::Side(i) => SIDES[usize::from(i) % 6].into(),
        }
    }
    /// "90°" or "south".
    pub fn caption(self) -> String {
        match self {
            Self::Turn(n) => format!("{}°", u32::from(n) * 90),
            Self::Side(i) => SIDES[usize::from(i) % 6].into(),
        }
    }
}

struct Camera {
    /// From the scene toward the viewer.
    eye: Vec3,
    right: Vec3,
    down: Vec3,
    center: Vec3,
    scale: f32,
    middle: Vec3,
}
impl Camera {
    fn new(span: Pos, view: View, width: usize, height: usize) -> Self {
        let (eye, right) = match view {
            View::Side(i) => {
                let eye = DIRS[usize::from(i) % 6].as_vec3();
                (eye, if eye.y != 0.0 { Vec3::X } else { Vec3::Y.cross(eye) })
            }
            View::Turn(n) => {
                let mut eye = Vec3::new(0.85, 0.79, 1.0).normalize();
                for _ in 0..n % 4 {
                    eye = Vec3::new(eye.z, eye.y, -eye.x);
                }
                (eye, Vec3::Y.cross(eye).normalize())
            }
        };
        let (down, span) = (right.cross(eye), span.as_vec3());
        let (w, h) = (width as f32, height as f32);
        let scale = 0.93 * (w / span.dot(right.abs())).min(h / span.dot(down.abs()));
        Self { eye, right, down, center: span * 0.5, scale, middle: Vec3::new(w * 0.5, h * 0.5, 0.0) }
    }
    fn project(&self, p: Vec3) -> Vec3 {
        let d = p - self.center;
        self.middle
            + Vec3::new(self.scale * d.dot(self.right), self.scale * d.dot(self.down), d.dot(self.eye))
    }
    fn sees(&self, normal: Vec3) -> bool {
        normal.dot(self.eye) > 0.0
    }
}

/// The pixels of one tile or decal.
#[derive(Clone)]
enum Image {
    Tile(Arc<Vec<u8>>),
    Decal(Arc<Decal>),
}
impl Image {
    fn pixels(&self) -> (&[u8], usize, usize) {
        match self {
            Self::Tile(t) => (t, TILE, TILE),
            Self::Decal(d) => (&d.picture.rgba, d.picture.width as usize, d.picture.height as usize),
        }
    }
}
/// A projected face. One corner and two edges place it on the picture.
struct Quad {
    corner: Vec3,
    dx: Vec3,
    dy: Vec3,
    /// Turn a pixel relative to the corner into a position on the face.
    along: Vec2,
    across: Vec2,
    uv: Vec2,
    u: Vec2,
    v: Vec2,
    light: [f32; 4],
    image: u32,
}
struct Hit {
    depth: f32,
    s: f32,
    t: f32,
    color: [u8; 4],
}
impl Quad {
    fn new(camera: &Camera, face: &Face, at: Vec3, light: [f32; 4], image: u32) -> Option<Self> {
        let corner = camera.project(at + face.p[0]);
        let dx = camera.project(at + face.p[1]) - corner;
        let dy = camera.project(at + face.p[3]) - corner;
        let det = dx.x * dy.y - dy.x * dx.y;
        if !det.is_finite() || det.abs() < 1e-6 {
            return None;
        }
        Some(Self {
            corner,
            dx,
            dy,
            along: Vec2::new(dy.y / det, -dy.x / det),
            across: Vec2::new(-dx.y / det, dx.x / det),
            uv: face.uv[0],
            u: face.uv[1] - face.uv[0],
            v: face.uv[3] - face.uv[0],
            light,
            image,
        })
    }
    fn extent(&self) -> (Vec2, Vec2) {
        let corner = self.corner.truncate();
        let (dx, dy) = (self.dx.truncate(), self.dy.truncate());
        let (lo, hi) = (dx.min(Vec2::ZERO) + dy.min(Vec2::ZERO), dx.max(Vec2::ZERO) + dy.max(Vec2::ZERO));
        (corner + lo, corner + hi)
    }
    /// The face at a point, when it is there, not hidden and not see-through.
    fn hit(&self, image: (&[u8], usize, usize), at: Vec2, nearest: f32) -> Option<Hit> {
        let r = at - self.corner.truncate();
        let (s, t) = (self.along.dot(r), self.across.dot(r));
        if s.min(t) < -0.00001 || s.max(t) > 1.00001 {
            return None;
        }
        let depth = self.corner.z + self.dx.z * s + self.dy.z * t;
        if depth < nearest {
            return None;
        }
        let uv = (self.uv + self.u * s + self.v * t).clamp(Vec2::ZERO, Vec2::splat(0.999_999));
        let (pixels, w, h) = image;
        let i = ((uv.y * h as f32) as usize * w + (uv.x * w as f32) as usize) * 4;
        let color: [u8; 4] = pixels.get(i..i + 4)?.try_into().ok()?;
        (color[3] >= 21).then_some(Hit { depth, s, t, color })
    }
    /// Columns of a row that may touch the face, a little generous.
    fn columns(&self, y: f32, width: usize) -> std::ops::Range<usize> {
        let (mut lo, mut hi) = (0.0f32, width as f32);
        for slope in [self.along, self.across] {
            let start = slope.y * (y - self.corner.y) - slope.x * self.corner.x;
            if slope.x.abs() > 1e-9 {
                let (a, b) = (-start / slope.x, (1.0 - start) / slope.x);
                lo = lo.max(a.min(b) - 1.5);
                hi = hi.min(a.max(b) + 1.5);
            }
        }
        if lo < hi { lo as usize..(hi.ceil() as usize).min(width) } else { 0..0 }
    }
}

const BAND: usize = 32;
/// The picture at twice its final size.
struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 3]>,
    depth: Vec<f32>,
}
impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        let cells = width * height;
        Self { width, height, pixels: vec![BACKGROUND; cells], depth: vec![f32::NEG_INFINITY; cells] }
    }
    fn paint(&mut self, quads: &[Quad], images: &[Image], blend: bool) {
        let (width, height) = (self.width, self.height);
        let rows = |q: &Quad| {
            let (lo, hi) = q.extent();
            let clamped = |y: f32| y.clamp(0.0, height as f32) as usize;
            if hi.x < 0.0 || lo.x > width as f32 { 0..0 } else { clamped(lo.y)..clamped(hi.y + 1.0) }
        };
        let mut bands: Vec<Vec<u32>> = vec![Vec::new(); height.div_ceil(BAND)];
        for (i, q) in quads.iter().enumerate() {
            let rows = rows(q);
            if !rows.is_empty() {
                bands[rows.start / BAND..=(rows.end - 1) / BAND].iter_mut().for_each(|b| b.push(i as u32));
            }
        }
        let size = width * BAND;
        let strips = self.pixels.par_chunks_mut(size).zip(self.depth.par_chunks_mut(size));
        strips.zip(bands).enumerate().for_each(|(band, ((pixels, depth), list))| {
            let top = band * BAND;
            for i in list {
                let q = &quads[i as usize];
                let image = images[q.image as usize].pixels();
                let rows = rows(q);
                for y in rows.start.max(top)..rows.end.min(top + BAND) {
                    let middle = y as f32 + 0.5;
                    let start = (y - top) * width;
                    for x in q.columns(middle, width) {
                        let near = &mut depth[start + x];
                        let Some(hit) = q.hit(image, Vec2::new(x as f32 + 0.5, middle), *near) else {
                            continue;
                        };
                        let px = &mut pixels[start + x];
                        *px = shade(q, &hit, blend.then_some(*px));
                        if !blend {
                            *near = hit.depth;
                        }
                    }
                }
            }
        });
    }
    /// Average two by two pixels into one.
    fn finish(self) -> Picture {
        let (w, h) = (self.width / 2, self.height / 2);
        let mut rgba = vec![255; w * h * 4];
        rgba.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
            for (x, to) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let at = 2 * (y * self.width + x);
                let from = [at, at + 1, at + self.width, at + self.width + 1].map(|i| self.pixels[i]);
                for c in 0..3 {
                    to[c] = (from.iter().map(|p| u32::from(p[c])).sum::<u32>() / 4) as u8;
                }
            }
        });
        Picture { width: w as u32, height: h as u32, rgba }
    }
}
/// The final color. Matches the shader of the 3D view.
fn shade(q: &Quad, hit: &Hit, under: Option<[u8; 3]>) -> [u8; 3] {
    let mix = |a: f32, b: f32, t: f32| a * (1.0 - t) + b * t;
    let light = mix(mix(q.light[0], q.light[1], hit.s), mix(q.light[3], q.light[2], hit.s), hit.t);
    let [r, g, b, a] = hit.color.map(f32::from);
    let lit = Vec3::new(r, g, b) * light * Vec3::new(1.09, 1.065, 1.02);
    let mut out = Vec3::splat(lit.dot(Vec3::new(0.22, 0.7, 0.08))).lerp(lit, 1.12);
    if let Some(under) = under {
        out = Vec3::from(under.map(f32::from)).lerp(out, a / 255.0);
    }
    out.clamp(Vec3::ZERO, Vec3::splat(255.0)).to_array().map(|c| c as u8)
}

/// Cells along each side of a section and its neighbors.
const PAD: i32 = 18;
const PADDED: usize = (PAD * PAD * PAD) as usize;

/// The blocks to draw: the design over its survey, cut at the edges of an area.
struct Site<'a> {
    design: &'a World,
    survey: Option<&'a Survey>,
    area: Area,
}
impl Site<'_> {
    /// Occupied cells of a section, and whether each belongs to the survey.
    fn blocks(&self, key: Pos, mut each: impl FnMut(Id)) {
        let whole = self.area.contains(Area::of_section(key));
        let design = self.design.chunks.get(&key);
        let inside = |i: usize| whole || self.area.has(key * 16 + local(i));
        for (_, id) in design.into_iter().flat_map(|c| c.blocks()).filter(|(i, _)| inside(*i)) {
            each(id);
        }
        let below = self.survey.and_then(|s| s.terrain.chunks.get(&key));
        for (i, id) in below.into_iter().flat_map(|c| c.blocks()).filter(|(i, _)| inside(*i)) {
            let free = design.is_none_or(|c| c.at(i).is_air());
            if free && !self.design.intent.clears(key * 16 + local(i)) {
                each(id);
            }
        }
    }
    fn sections(&self) -> Vec<Pos> {
        let within = self.area.sections();
        let survey = self.survey.map(|s| s.terrain.chunks.keys());
        let all = self.design.chunks.keys().chain(survey.into_iter().flatten()).copied();
        let mut keys: Vec<Pos> = all.filter(|k| within.has(*k)).collect();
        keys.sort_unstable_by_key(|k| (k.y, k.z, k.x));
        keys.dedup();
        keys
    }
    /// A section and one cell around it, so that drawing never looks anything up.
    fn around(&self, key: Pos) -> Around {
        let near = |chunks: &Chunks| -> [Option<Arc<Chunk>>; 27] {
            let mut keys = Area::new(key - 1, key + 1).cells();
            std::array::from_fn(|_| keys.next().and_then(|k| chunks.get(&k).cloned()))
        };
        let design = near(&self.design.chunks);
        let lo = key * 16;
        let below = self.survey.map(|s| {
            let intent = self.design.intent.clipped(Area::new(lo - 1, lo + 16), Pos::ZERO);
            (near(&s.terrain.chunks), intent)
        });
        let none = Intent::default();
        let (survey, intent) = below.as_ref().map_or((None, &none), |(near, i)| (Some(near), i));
        let mut out = Around { ids: [Id::AIR; PADDED], terrain: [false; PADDED] };
        let mut i = 0;
        for (y, z) in (-1..17).flat_map(|y| (-1..17).map(move |z| (y, z))) {
            for x in -1..17 {
                let p = Pos::new(x, y, z);
                if self.area.has(lo + p) {
                    let slot = (section(p) + 1).dot(Pos::new(1, 9, 3)) as usize;
                    let at = |near: &[Option<Arc<Chunk>>; 27]| {
                        near[slot].as_ref().map_or(Id::AIR, |c| c.at(offset(p)))
                    };
                    out.ids[i] = at(&design);
                    if let (true, Some(survey)) = (out.ids[i].is_air(), survey) {
                        let id = at(survey);
                        if !id.is_air() && !intent.clears(lo + p) {
                            (out.ids[i], out.terrain[i]) = (id, true);
                        }
                    }
                }
                i += 1;
            }
        }
        out
    }
}
struct Around {
    ids: [Id; PADDED],
    terrain: [bool; PADDED],
}
impl Around {
    fn index(p: Pos) -> usize {
        ((p.y + 1) * PAD * PAD + (p.z + 1) * PAD + p.x + 1) as usize
    }
}

/// Everything needed to draw one area from one side.
struct Shot<'a> {
    site: Site<'a>,
    camera: Camera,
    sections: Vec<(Pos, usize)>,
    models: Vec<Option<Arc<Model>>>,
    images: Vec<Image>,
    /// Where each texture tile lies in `images`.
    tiles: FxHashMap<u16, u32>,
    surfaces: Vec<(Vec3, Surface, u32)>,
    warnings: Vec<&'static str>,
}
/// A face ready to project: the face, its cell in the area, light by corner, see-through.
type Emit<'a> = dyn FnMut(&Face, Pos, [f32; 4], bool) + 'a;

impl<'a> Shot<'a> {
    fn new(f: &Furnisher, site: Site<'a>, view: View, width: usize, height: usize) -> Result<Self> {
        let area = site.area;
        if !area.valid() {
            fail!("Select a non-empty region to render.");
        }
        let count = |key: &Pos| {
            let (mut cells, mut states, mut last) = (0, FxHashSet::default(), Id::AIR);
            site.blocks(*key, |id| {
                cells += 1;
                if id != last {
                    states.insert(id);
                    last = id;
                }
            });
            (*key, cells, states)
        };
        let counted: Vec<_> = site.sections().par_iter().map(count).collect();
        if counted.iter().map(|c| c.1).sum::<usize>() > MAX_CELLS {
            fail!("Render a smaller region (up to 500,000 occupied cells).");
        }
        let states: FxHashSet<Id> = counted.iter().flat_map(|c| &c.2).copied().collect();
        if states.len() > MAX_STATES {
            fail!("Render a region with fewer distinct block states.");
        }
        let mut states: Vec<Id> = states.into_iter().collect();
        states.sort_unstable();
        let look = f.look();
        let loaded: Vec<_> = states.par_iter().map(|id| look.model(*id).clone()).collect();
        let scene = f.scene(site.design, site.survey, area);
        let mut models = vec![None; states.last().map_or(0, |id| usize::from(id.0) + 1)];
        let (mut tiles, mut images) = (FxHashMap::default(), Vec::new());
        let mut tile = |index: u16| {
            *tiles.entry(index).or_insert_with(|| {
                images.push(Image::Tile(look.tile(index)));
                images.len() as u32 - 1
            })
        };
        for (id, model) in states.iter().zip(loaded) {
            for face in &model.faces {
                tile(face.texture);
            }
            models[usize::from(id.0)] = Some(model);
        }
        let camera = Camera::new(area.size(), view, width, height);
        let mut seen: Vec<(Vec3, Surface, u32)> = Vec::new();
        for piece in &scene.pieces {
            let at = (piece.at - area.lo).as_vec3();
            for s in piece.piece.surfaces.iter().filter(|s| camera.sees(s.face.normal)) {
                let image = if s.decal.is_none() { tile(s.face.texture) } else { u32::MAX };
                seen.push((at, s.clone(), image));
            }
        }
        let mut decals: FxHashMap<u32, u32> = FxHashMap::default();
        for (_, s, image) in &mut seen {
            if let Some(d) = &s.decal {
                *image = *decals.entry(d.id).or_insert_with(|| {
                    images.push(Image::Decal(d.clone()));
                    images.len() as u32 - 1
                });
            }
        }
        let mut warnings = scene.warnings;
        if !f.has_client() {
            warnings.push("No client assets found. Using built-in shapes and placeholder textures.");
        }
        if look.full() {
            warnings.push("Some textures exceed the editor atlas limit.");
        }
        let sections = counted.into_iter().filter(|c| c.1 > 0).map(|c| (c.0, c.1)).collect();
        Ok(Self { site, camera, sections, models, images, tiles, surfaces: seen, warnings })
    }
    fn model(&self, id: Id) -> Option<&Arc<Model>> {
        self.models.get(usize::from(id.0))?.as_ref()
    }
    /// Pass on the faces of a section that the camera can see and no neighbor covers.
    fn section(&self, key: Pos, emit: &mut Emit) {
        let around = self.site.around(key);
        let solid = |p: Pos| self.model(around.ids[Around::index(p)]).is_some_and(|m| m.solid);
        for p in Area::sized(Pos::ZERO, Pos::splat(16)).cells() {
            let id = around.ids[Around::index(p)];
            let Some(model) = self.model(id).filter(|_| !id.is_air()) else { continue };
            let terrain = around.terrain[Around::index(p)];
            for face in model.faces.iter().filter(|f| self.camera.sees(f.normal)) {
                if let Some(cull) = face.cull {
                    let next = p + DIRS[usize::from(cull)];
                    if shade::covered(id, model.glass, around.ids[Around::index(next)], solid(next)) {
                        continue;
                    }
                }
                let light = shade::shades(face, model.bright, terrain, |d| solid(p + d));
                emit(face, key * 16 + p - self.site.area.lo, light, model.glass);
            }
        }
    }
    fn draw(&self, width: usize, height: usize) -> Result<Picture> {
        let mut canvas = Canvas::new(width, height);
        let mut glass: Vec<(f32, Quad)> = Vec::new();
        let depth = |face: &Face, at: Vec3| (at + (face.p[0] + face.p[2]) * 0.5).dot(self.camera.eye);
        // A few sections at a time, so that a large region needs little memory.
        let mut rest = &self.sections[..];
        while !rest.is_empty() {
            let mut cells = 0;
            let full = rest.iter().position(|(_, n)| {
                cells += n;
                cells > 1 << 16
            });
            let (batch, later) = rest.split_at(full.map_or(rest.len(), |i| i + 1));
            rest = later;
            let faces = |(key, _): &(Pos, usize)| {
                let (mut solid, mut clear) = (Vec::new(), Vec::new());
                self.section(*key, &mut |face, cell, light, see_through| {
                    let (at, image) = (cell.as_vec3(), self.tiles[&face.texture]);
                    let Some(quad) = Quad::new(&self.camera, face, at, light, image) else { return };
                    if see_through {
                        clear.push((depth(face, at), quad));
                    } else {
                        solid.push(quad);
                    }
                });
                (solid, clear)
            };
            for (solid, clear) in batch.par_iter().map(faces).collect::<Vec<_>>() {
                canvas.paint(&solid, &self.images, false);
                glass.extend(clear);
            }
            if glass.len() > MAX_GLASS {
                break;
            }
        }
        let mut solid = Vec::new();
        for (at, s, image) in &self.surfaces {
            let Some(quad) = Quad::new(&self.camera, &s.face, *at, [s.light(); 4], *image) else { continue };
            if s.blend {
                glass.push((depth(&s.face, *at), quad));
            } else {
                solid.push(quad);
            }
        }
        if glass.len() > MAX_GLASS {
            fail!("Render a smaller area with fewer transparent faces.");
        }
        canvas.paint(&solid, &self.images, false);
        glass.par_sort_by(|a, b| a.0.total_cmp(&b.0));
        let glass: Vec<Quad> = glass.into_iter().map(|(_, q)| q).collect();
        canvas.paint(&glass, &self.images, true);
        Ok(canvas.finish())
    }
    fn pick(&self, pixels: &[[u32; 2]]) -> Vec<Pick> {
        // The middle of a pixel lies on a corner of the larger picture.
        let points: Vec<Vec2> =
            pixels.iter().map(|[x, y]| Vec2::new((2 * x + 1) as f32, (2 * y + 1) as f32)).collect();
        let miss = (f32::NEG_INFINITY, Pick::Nothing);
        let probe = |best: &mut Vec<(f32, Pick)>, quad: Option<Quad>, found: Pick| {
            let Some(quad) = quad else { return };
            let (lo, hi) = quad.extent();
            for (point, best) in points.iter().zip(best) {
                if point.cmplt(lo).any() || point.cmpgt(hi).any() {
                    continue;
                }
                if let Some(hit) = quad.hit(self.images[quad.image as usize].pixels(), *point, best.0) {
                    *best = (hit.depth, found);
                }
            }
        };
        let section = |(key, _): &(Pos, usize)| {
            let mut best = vec![miss; points.len()];
            self.section(*key, &mut |face, cell, light, _| {
                let quad = Quad::new(&self.camera, face, cell.as_vec3(), light, self.tiles[&face.texture]);
                probe(&mut best, quad, Pick::Block { at: cell + self.site.area.lo, normal: face.normal });
            });
            best
        };
        let mut best = vec![miss; points.len()];
        for found in self.sections.par_iter().map(section).collect::<Vec<_>>() {
            for (best, new) in best.iter_mut().zip(found) {
                if new.1 != Pick::Nothing && new.0 >= best.0 {
                    *best = new;
                }
            }
        }
        for (at, s, image) in &self.surfaces {
            probe(&mut best, Quad::new(&self.camera, &s.face, *at, [1.0; 4], *image), Pick::Detail);
        }
        best.into_iter().map(|(_, p)| p).collect()
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Rendering {
    pub picture: Picture,
    /// Each sentence once.
    pub warnings: Vec<&'static str>,
}
/// What a pixel shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Nothing,
    Block {
        at: Pos,
        normal: Vec3,
    },
    /// Text, a pattern or an object, which is not a cell of its own.
    Detail,
}

/// Draw an area of a project with its survey. Blocks beyond the area are cut away.
pub fn render(f: &Furnisher, w: &World, area: Area, view: View, size: (u32, u32)) -> Result<Rendering> {
    let site = survey(w)?;
    draw(f, Site { design: w, survey: site.as_deref(), area }, view, size)
}
fn draw(f: &Furnisher, site: Site, view: View, size: (u32, u32)) -> Result<Rendering> {
    let (w, h) = (size.0 as usize * 2, size.1 as usize * 2);
    let shot = Shot::new(f, site, view, w, h)?;
    Ok(Rendering { picture: shot.draw(w, h)?, warnings: shot.warnings })
}
/// What the picture from `render` shows at some of its pixels, without drawing it.
/// Glass counts as solid where its texture can be seen.
pub fn pick(
    f: &Furnisher,
    w: &World,
    area: Area,
    view: View,
    size: (u32, u32),
    pixels: &[[u32; 2]],
) -> Result<(Vec<Pick>, Vec<&'static str>)> {
    let site = survey(w)?;
    let site = Site { design: w, survey: site.as_deref(), area };
    let shot = Shot::new(f, site, view, size.0 as usize * 2, size.1 as usize * 2)?;
    Ok((shot.pick(pixels), shot.warnings))
}
/// The 512 by 512 picture inside an exported file, and notes for the builder. It shows
/// the design alone, never the survey. An empty design has no picture.
pub fn export_picture(f: &Furnisher, w: &World, area: Area) -> (Option<Picture>, Vec<String>) {
    if w.count == 0 && w.entities.is_empty() {
        return (None, Vec::new());
    }
    if w.count > 500_000 {
        return (None, vec!["No thumbnail for designs over 500,000 blocks.".into()]);
    }
    match draw(f, Site { design: w, survey: None, area }, View::Turn(2), (512, 512)) {
        Ok(r) => (Some(r.picture), r.warnings.into_iter().map(str::to_owned).collect()),
        Err(e) => (None, vec![format!("No export thumbnail. {e}")]),
    }
}
