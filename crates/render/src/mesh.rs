//! Turns sections of blocks into faces for the graphics card.
//!
//! A face is eight bytes: its cell, how dark each corner is, the section it belongs
//! to, and which of a shared table of quads it looks like. A build uses few distinct
//! quads however large it is.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use rustc_hash::FxHashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Mutex, OnceLock};
use strata_assets::{Assets, Face};
use strata_core::world::{Chunk, Chunks};
use strata_core::{Area, DIRS, Id, Intent, Pos, Survey, World, local, offset, section};

pub const SUN: Vec3 = Vec3::new(-0.444_228, 0.807_687, 0.387_69);

/// Bits 0–11 cell, 12–19 two bits of shade for each corner, 20 survey terrain,
/// 21–31 and the top 12 of the second word the section slot, then the quad.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq, Eq)]
pub struct FaceBits(pub [u32; 2]);
impl FaceBits {
    fn new(cell: usize, shade: u32, terrain: bool, quad: u32) -> Self {
        Self([cell as u32 | shade << 12 | u32::from(terrain) << 20, quad])
    }
    /// Faces are made before their section has a slot.
    pub fn in_slot(self, slot: u32) -> Self {
        Self([self.0[0] | slot << 21, self.0[1] | (slot >> 11) << 20])
    }
}
pub const MAX_SLOTS: u32 = 1 << 23;
/// As many as `FaceBits` can tell apart. A resource pack may ask for more.
const MAX_QUADS: usize = 1 << 20;
/// Faces of one section, 32 MiB. Only a pack with thousands of faces for one block has more.
const MOST_FACES: usize = 1 << 22;

/// One entry of the shared table, as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct Quad {
    /// Corner position and U.
    pub corners: [[f32; 4]; 4],
    pub v: [f32; 4],
    pub light: f32,
    pub shadow: f32,
    pub layer: u32,
    pub unused: u32,
}
#[derive(Clone, Copy, Debug)]
struct Side {
    quad: u32,
    cull: Option<u8>,
    /// For each corner, whether it lies on the high side of the two axes along the face.
    high: [(bool, bool); 4],
}
/// The faces of one block state, ready for meshing.
#[derive(Debug)]
pub struct Shape {
    sides: Vec<Side>,
    pub solid: bool,
    pub glass: bool,
    pub bright: bool,
    pub emission: u8,
}

/// Light on a face from its direction alone.
pub fn sunlight(normal: Vec3, bright: bool) -> f32 {
    if bright {
        1.32
    } else {
        0.691 + 0.307 * normal.dot(SUN).max(0.0) + 0.09 * normal.y + 0.065 * normal.z.max(0.0)
    }
}
/// The two axes along a face that looks along `cull`.
fn along(cull: usize) -> (usize, usize) {
    let a = (cull / 2 + 1) % 3;
    (a, (a + 1) % 3)
}

#[derive(Default)]
struct Table {
    quads: Vec<Quad>,
    index: FxHashMap<[u32; 24], u32>,
}
/// The shared quads and the shape of every state met so far, for one set of assets.
pub struct Shapes {
    assets: Arc<Assets>,
    pub generation: u64,
    by_id: Box<[OnceLock<Arc<Shape>>]>,
    table: Mutex<Table>,
}
impl Shapes {
    pub fn new(assets: Arc<Assets>) -> Self {
        Self {
            generation: assets.generation(),
            assets,
            by_id: std::iter::repeat_with(OnceLock::new).take(1 << 16).collect(),
            table: Mutex::default(),
        }
    }
    pub fn get(&self, id: Id) -> &Arc<Shape> {
        self.by_id[id.0 as usize].get_or_init(|| {
            let model = self.assets.model(id);
            let sides = model.faces.iter().filter_map(|f| self.side(f, model.bright)).collect();
            Arc::new(Shape {
                sides,
                solid: model.solid,
                glass: model.glass,
                bright: model.bright,
                emission: model.emission,
            })
        })
    }
    /// None when the table is full.
    fn side(&self, f: &Face, bright: bool) -> Option<Side> {
        let corner = |i: usize| [f.p[i].x, f.p[i].y, f.p[i].z, f.uv[i].x];
        let quad = Quad {
            corners: [corner(0), corner(1), corner(2), corner(3)],
            v: [f.uv[0].y, f.uv[1].y, f.uv[2].y, f.uv[3].y],
            light: sunlight(f.normal, bright),
            shadow: if bright { 0.0 } else { 0.84 },
            layer: f.texture.into(),
            unused: 0,
        };
        let mut table = self.table.lock().expect("quad table");
        let next = table.quads.len();
        let index = match table.index.entry(bytemuck::cast(quad)) {
            Entry::Occupied(known) => *known.get(),
            Entry::Vacant(_) if next == MAX_QUADS => return None,
            Entry::Vacant(free) => *free.insert(next as u32),
        };
        if index as usize == next {
            table.quads.push(quad);
        }
        let (a, b) = along(f.cull.unwrap_or(0).into());
        Some(Side { quad: index, cull: f.cull, high: f.p.map(|p| (p[a] > 0.5, p[b] > 0.5)) })
    }
    /// Quads added after the first `known`.
    pub fn quads_since(&self, known: usize) -> Vec<Quad> {
        self.table.lock().expect("quad table").quads[known..].to_vec()
    }
    pub fn quad_count(&self) -> usize {
        self.table.lock().expect("quad table").quads.len()
    }
}

/// What the view shows besides the design.
#[derive(Clone, Default)]
pub struct Backdrop {
    pub survey: Option<Arc<Survey>>,
    /// Blocks above this height are hidden.
    pub ceiling: Option<i32>,
}
/// A section with everything around it, held without locks or copies.
pub struct Job {
    pub key: Pos,
    design: [Option<Arc<Chunk>>; 27],
    terrain: Option<Box<[Option<Arc<Chunk>>; 27]>>,
    intent: Intent,
    ceiling: i32,
}
impl Job {
    /// None when the section shows nothing.
    pub fn new(w: &World, backdrop: &Backdrop, key: Pos) -> Option<Self> {
        let ceiling = backdrop.ceiling.unwrap_or(i32::MAX);
        let terrain = backdrop.survey.as_ref().map(|s| &s.terrain.chunks);
        let any = w.chunks.contains_key(&key) || terrain.is_some_and(|t| t.contains_key(&key));
        if !any || key.y * 16 > ceiling {
            return None;
        }
        let around = |chunks: &Chunks| {
            let mut near = [const { None }; 27];
            for (slot, k) in near.iter_mut().zip(Area::new(key - 1, key + 1).cells()) {
                *slot = chunks.get(&k).cloned();
            }
            near
        };
        let intent = if terrain.is_some() {
            w.intent.clipped(Area::new(key * 16 - 1, key * 16 + 16), Pos::ZERO)
        } else {
            Intent::default()
        };
        Some(Self {
            key,
            design: around(&w.chunks),
            terrain: terrain.map(|t| Box::new(around(t))),
            intent,
            ceiling,
        })
    }
}
/// Whether the ceiling changes how this section looks. Others are only shown or hidden.
pub fn cuts(key: Pos, ceiling: Option<i32>) -> bool {
    ceiling.is_some_and(|y| (key.y * 16..key.y * 16 + 16).contains(&y))
}

#[derive(Debug, Default, PartialEq)]
pub struct SectionMesh {
    pub opaque: Vec<FaceBits>,
    pub glass: Vec<FaceBits>,
    /// Center in cells of this section, and light level.
    pub lamps: Vec<(Vec3, f32)>,
}

const PAD: usize = 18;
const STEP: [isize; 6] = [1, -1, 324, -324, 18, -18]; // In the order of `DIRS`.

/// Build the faces of one section. Runs on any thread.
pub fn mesh(job: &Job, shapes: &Shapes) -> SectionMesh {
    let lo = job.key * 16;
    // Copy the section and one cell around it, so the loop below never looks anything up.
    let mut ids = [Id::AIR; PAD * PAD * PAD];
    let mut from_terrain = [false; PAD * PAD * PAD];
    let mut i = 0;
    for y in -1..17 {
        if lo.y + y > job.ceiling {
            break;
        }
        for z in -1..17 {
            for x in -1..17 {
                let p = Pos::new(x, y, z);
                let near = (section(p) + 1).dot(Pos::new(1, 9, 3)) as usize;
                let o = offset(p);
                let mut id = job.design[near].as_ref().map_or(Id::AIR, |c| c.at(o));
                if let (true, Some(terrain)) = (id.is_air(), &job.terrain) {
                    let below = terrain[near].as_ref().map_or(Id::AIR, |c| c.at(o));
                    if !below.is_air() && !job.intent.clears(lo + p) {
                        id = below;
                        from_terrain[i] = true;
                    }
                }
                ids[i] = id;
                i += 1;
            }
        }
    }
    let mut out = SectionMesh::default();
    let solid = |i: usize| {
        let id = ids[i];
        !id.is_air() && shapes.get(id).solid
    };
    let mut last: Option<(Id, &Arc<Shape>)> = None;
    for o in 0..4096 {
        let p = local(o);
        let at = (p.x as usize + 1) + (p.z as usize + 1) * PAD + (p.y as usize + 1) * PAD * PAD;
        let id = ids[at];
        if id.is_air() {
            continue;
        }
        let shape = match last {
            Some((known, shape)) if known == id => shape,
            _ => {
                let shape = shapes.get(id);
                last = Some((id, shape));
                shape
            }
        };
        if shape.emission > 0 {
            out.lamps.push((p.as_vec3() + 0.5, shape.emission.into()));
        }
        // Which of the six neighbors hide a side, looked up once per block.
        let mut hidden = 0u8;
        for (d, step) in STEP.iter().enumerate() {
            let next = ids[at.wrapping_add_signed(*step)];
            let covers = !next.is_air() && (shapes.get(next).solid || (shape.glass && next == id));
            hidden |= u8::from(covers) << d;
        }
        if hidden == 63 && shape.sides.iter().all(|s| s.cull.is_some()) {
            continue;
        }
        let list = if shape.glass { &mut out.glass } else { &mut out.opaque };
        if list.len() + shape.sides.len() > MOST_FACES {
            break;
        }
        for side in &shape.sides {
            let mut shade = 0;
            if let Some(cull) = side.cull {
                let cull = usize::from(cull);
                if hidden >> cull & 1 == 1 {
                    continue;
                }
                if !shape.bright {
                    let front = at.wrapping_add_signed(STEP[cull]);
                    let (a, b) = along(cull);
                    for (corner, (ha, hb)) in side.high.iter().enumerate() {
                        let da = if *ha { STEP[a * 2] } else { STEP[a * 2 + 1] };
                        let db = if *hb { STEP[b * 2] } else { STEP[b * 2 + 1] };
                        let (x, y) =
                            (solid(front.wrapping_add_signed(da)), solid(front.wrapping_add_signed(db)));
                        let both = x && y;
                        let c = u32::from(x)
                            + u32::from(y)
                            + u32::from(both || solid(front.wrapping_add_signed(da + db)));
                        shade |= c << (corner * 2);
                    }
                }
            }
            list.push(FaceBits::new(o, shade, from_terrain[at], side.quad));
        }
    }
    out
}

/// Bounds of what is drawn, for framing and for the light.
pub fn shown_bounds(w: &World, survey: Option<&Survey>) -> Area {
    let mut b = w.bounds();
    if let Some(s) = survey {
        b.include(s.terrain.bounds());
    }
    b
}

const _: () = assert!(DIRS.len() == STEP.len());

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    fn shapes() -> Shapes {
        Shapes::new(Assets::without_client())
    }
    fn faces(w: &World, backdrop: &Backdrop, shapes: &Shapes) -> usize {
        let keys = w.sorted_sections();
        let jobs = keys.iter().filter_map(|k| Job::new(w, backdrop, *k));
        jobs.map(|j| mesh(&j, shapes)).map(|m| m.opaque.len() + m.glass.len()).sum()
    }

    #[test]
    fn only_the_outside_is_drawn() {
        let mut w = World::default();
        for p in Area::new(Pos::splat(-10), Pos::splat(9)).cells() {
            w.put(p, block("stone")).unwrap();
        }
        let shapes = shapes();
        assert_eq!(faces(&w, &Backdrop::default(), &shapes), 6 * 400);
        assert_eq!(shapes.quad_count(), 6);
        let cut = Backdrop { ceiling: Some(-1), ..Backdrop::default() };
        assert_eq!(faces(&w, &cut, &shapes), 2 * 400 + 4 * 20 * 10);
    }
    #[test]
    fn a_model_with_far_too_many_faces() {
        let side = Side { quad: 0, cull: None, high: [(false, false); 4] };
        let sides = vec![side; 100_000];
        let monster = Shape { sides, solid: false, glass: false, bright: false, emission: 0 };
        let (shapes, id) = (shapes(), block("strata_check:monster"));
        assert!(shapes.by_id[id.0 as usize].set(Arc::new(monster)).is_ok());
        let mut w = World::default();
        w.edit("Fill", |w| w.fill(Area::new(Pos::ZERO, Pos::splat(15)), id)).unwrap();
        assert_eq!(faces(&w, &Backdrop::default(), &shapes), 4_100_000);
    }
    #[test]
    fn corners_darken_across_sections() {
        let mut w = World::default();
        w.put(Pos::new(15, 0, 15), block("stone")).unwrap();
        w.put(Pos::new(16, 1, 16), block("stone")).unwrap();
        let shapes = shapes();
        let job = Job::new(&w, &Backdrop::default(), Pos::ZERO).unwrap();
        let m = mesh(&job, &shapes);
        let shades: Vec<_> = m.opaque.iter().map(|f| (f.0[0] >> 12 & 255).count_ones()).collect();
        assert_eq!(
            (m.opaque.len(), shades.iter().sum::<u32>()),
            (6, 3),
            "one corner of each face that sees it"
        );
    }
    #[test]
    fn slots_and_quads_pack() {
        let f = FaceBits::new(4095, 255, true, 0xf_ffff).in_slot(MAX_SLOTS - 1);
        assert_eq!(f.0, [u32::MAX, u32::MAX]);
        let g = FaceBits::new(1, 0, false, 7).in_slot(5000);
        assert_eq!((g.0[0] >> 21 | (g.0[1] >> 20) << 11, g.0[1] & 0xf_ffff), (5000, 7));
        assert!((SUN - Vec3::new(-0.55, 1.0, 0.48).normalize()).length() < 1e-4);
    }
}
