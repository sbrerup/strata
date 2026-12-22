//! Everything on the graphics card for one build, and drawing it.

use crate::faces::{FaceStore, Range};
use crate::mesh::{Backdrop, FaceBits, Job, MAX_SLOTS, Quad, SectionMesh, Shapes, cuts, mesh, shown_bounds};
use crate::textures::{Decals, Tiles};
use crate::view::{Floor, Sun, View};
use crate::{Gpu, gpu};
use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_core::{Area, Pos, Set, World};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;
const SHADOW_SIDE: u32 = 3072;
/// Edits of up to this many sections are on screen in the very next frame.
const AT_ONCE: usize = 27;
const LAMPS: usize = 32;
/// The first slots belong to the loose geometry of the current frame.
const LOOSE_SLOTS: usize = 16;

/// A corner of geometry that is not a block: furniture, previews, chips.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct LooseVertex {
    /// Relative to the lower corner of its anchor cell.
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// Brightness, and how much of the sun's shadow applies.
    pub light: [f32; 2],
    /// Tile, or -1 - n for decal n.
    pub layer: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Plain,
    Placing,
    Removing,
    Playing,
}
/// Geometry for one frame, drawn after the build.
#[derive(Clone, Debug, Default)]
pub struct Loose {
    pub anchor: Pos,
    /// Six for each quad. Previews show only the sides from which a quad runs clockwise.
    /// Keep the same list for as long as nothing changes, and it is sent only once.
    pub vertices: Arc<Vec<LooseVertex>>,
    pub mode: Mode,
    pub opacity: f32,
    /// Crosshair position and half the picture's height in pixels, for `Mode::Playing`.
    pub reticle: Vec2,
    /// Visible through blocks in front.
    pub through: bool,
    /// Held in the hand: drawn over everything, from a camera of its own.
    pub held: Option<Mat4>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub sections: usize,
    pub drawn: usize,
    pub faces: u64,
    /// Sections still being prepared.
    pub waiting: usize,
}

struct Section {
    slot: u32,
    opaque: Option<Range>,
    glass: Option<Range>,
    lamps: Vec<(Vec3, f32)>,
    /// The ceiling it was cut at, if that changes its look.
    cut: Option<i32>,
    /// Something changed since it was last asked for.
    stale: bool,
    /// Its last request, so that late results are dropped.
    epoch: u32,
}
struct Fixture {
    anchor: Pos,
    /// The middle of what it shows, from the anchor, and how far that reaches.
    middle: Vec3,
    reach: Vec3,
    slot: u32,
    buffer: wgpu::Buffer,
    opaque: u32,
    glass: u32,
}
type Done = (Pos, u32, SectionMesh);

/// An error with one block leaves out its section. On a thread of rayon it would end the program.
fn safely(job: &Job, shapes: &Shapes) -> SectionMesh {
    catch_unwind(AssertUnwindSafe(|| mesh(job, shapes))).unwrap_or_default()
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view: [f32; 16],
    sun: [f32; 16],
    base: [i32; 4],
    lit: u32,
    night: u32,
    lamp_count: u32,
    unused: u32,
    lamps: [[f32; 4]; LAMPS],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Look {
    view: [f32; 16],
    reticle: [f32; 2],
    mode: u32,
    opacity: f32,
    pad: [u32; 44], // Dynamic offsets come in steps of 256 bytes.
}

#[derive(Clone)]
struct Pipelines {
    background: wgpu::RenderPipeline,
    block: wgpu::RenderPipeline,
    block_glass: wgpu::RenderPipeline,
    block_shadow: wgpu::RenderPipeline,
    loose: wgpu::RenderPipeline,
    loose_glass: wgpu::RenderPipeline,
    loose_shadow: wgpu::RenderPipeline,
    preview: wgpu::RenderPipeline,
    preview_through: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
}
#[derive(Clone)]
struct Layouts {
    scene: wgpu::BindGroupLayout,
    shadow: wgpu::BindGroupLayout,
    look: wgpu::BindGroupLayout,
    floor: wgpu::BindGroupLayout,
    present: wgpu::BindGroupLayout,
}
struct Targets {
    /// The part in use. The textures may be larger.
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolved: wgpu::Texture,
    present: wgpu::BindGroup,
}
/// A buffer that is replaced by a larger one when it fills up.
struct Growing {
    buffer: wgpu::Buffer,
    usage: wgpu::BufferUsages,
    label: &'static str,
}
impl Growing {
    fn new(device: &wgpu::Device, label: &'static str, size: u64, usage: wgpu::BufferUsages) -> Self {
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        });
        Self { buffer, usage, label }
    }
    /// True when the buffer was replaced and is empty again.
    fn fit(&mut self, device: &wgpu::Device, size: u64) -> bool {
        let grow = size > self.buffer.size();
        if grow {
            *self = Self::new(device, self.label, size.next_power_of_two(), self.usage);
        }
        grow
    }
}

pub struct Scene {
    assets: Arc<Assets>,
    shapes: Arc<Shapes>,
    backdrop: Backdrop,
    sections: FxHashMap<Pos, Section>,
    fixtures: FxHashMap<u64, Fixture>,
    faces: FaceStore,
    origins: Vec<[i32; 4]>,
    free_slots: Vec<u32>,
    changed_slots: Vec<u32>,
    waiting: Vec<Pos>,
    in_flight: usize,
    /// Counts requests. It goes on after `clear`, because some may still be under way.
    epochs: u32,
    done: (Sender<Vec<Done>>, Receiver<Vec<Done>>),
    wake: Arc<dyn Fn() + Send + Sync>,

    layouts: Layouts,
    pipelines: Pipelines,
    globals: wgpu::Buffer,
    floor: wgpu::Buffer,
    looks: Growing,
    origin_buffer: Growing,
    quads: Growing,
    quads_known: usize,
    corners: wgpu::Buffer,
    loose: Growing,
    /// What `loose` holds.
    loose_sent: Vec<Arc<Vec<LooseVertex>>>,
    tiles: Tiles,
    decals: Decals,
    samplers: [wgpu::Sampler; 2],
    shadow_target: wgpu::TextureView,
    shadow_group: wgpu::BindGroup,
    scene_group: wgpu::BindGroup,
    look_group: wgpu::BindGroup,
    floor_group: wgpu::BindGroup,
    targets: Option<Targets>,
    room: (u32, u32),

    bounds: Area,
    /// The sun of the shadow map on the card, or None when it must be drawn again.
    shadow_drawn: Option<Sun>,
    changes: u64,
    stats: Stats,
}

/// What scenes of the same textures share.
struct Common {
    layouts: Layouts,
    pipelines: Pipelines,
    tiles: Tiles,
    shapes: Arc<Shapes>,
}
impl Scene {
    /// `wake` is called from other threads when more of the build is ready to show.
    pub fn new(gpu: &Gpu, assets: Arc<Assets>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let layouts = Layouts::new(&gpu.device);
        let common = Common {
            pipelines: Pipelines::new(&gpu.device, &layouts),
            layouts,
            tiles: Tiles::new(&gpu.device),
            shapes: Arc::new(Shapes::new(assets.clone())),
        };
        Self::with(gpu, assets, wake, common)
    }
    /// An empty scene that shares its textures and shapes with this one, so it is there at once.
    pub fn beside(&self, gpu: &Gpu) -> Self {
        let common = Common {
            layouts: self.layouts.clone(),
            pipelines: self.pipelines.clone(),
            tiles: self.tiles.clone(),
            shapes: self.shapes.clone(),
        };
        Self::with(gpu, self.assets.clone(), self.wake.clone(), common)
    }
    fn with(gpu: &Gpu, assets: Arc<Assets>, wake: Arc<dyn Fn() + Send + Sync>, common: Common) -> Self {
        let Common { layouts, pipelines, tiles, shapes } = common;
        let device = &gpu.device;
        let buffer = |label, size, usage| Growing::new(device, label, size, usage).buffer;
        let globals = buffer("globals", size_of::<Globals>() as u64, wgpu::BufferUsages::UNIFORM);
        let floor = buffer("floor", size_of::<Floor>() as u64, wgpu::BufferUsages::UNIFORM);
        let corners = buffer("corners", 12, wgpu::BufferUsages::INDEX);
        gpu.queue.write_buffer(&corners, 0, bytemuck::cast_slice(&[0u16, 1, 2, 2, 3, 0]));
        let looks = Growing::new(device, "looks", 256 * LOOSE_SLOTS as u64, wgpu::BufferUsages::UNIFORM);
        let origin_buffer = Growing::new(device, "origins", 1 << 16, wgpu::BufferUsages::STORAGE);
        let quads =
            Growing::new(device, "quads", size_of::<Quad>() as u64 * 4096, wgpu::BufferUsages::STORAGE);
        let loose = Growing::new(device, "loose", 1 << 16, wgpu::BufferUsages::VERTEX);
        let decals = Decals::new(device);
        let sampler = |address, min| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                mag_filter: wgpu::FilterMode::Nearest,
                min_filter: min,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        let samplers = [
            sampler(wgpu::AddressMode::Repeat, wgpu::FilterMode::Nearest),
            sampler(wgpu::AddressMode::ClampToEdge, wgpu::FilterMode::Linear),
        ];
        let shadow_target = target(device, "shadow", (SHADOW_SIDE, SHADOW_SIDE), DEPTH, 1, true)
            .create_view(&Default::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_group = group(
            device,
            &layouts.shadow,
            &[
                wgpu::BindingResource::TextureView(&shadow_target),
                wgpu::BindingResource::Sampler(&shadow_sampler),
            ],
        );
        let floor_group = group(device, &layouts.floor, &[floor.as_entire_binding()]);
        let look_group = look_group(device, &layouts, &looks);
        let scene_group =
            scene_group(device, &layouts, &globals, &origin_buffer, &quads, &tiles, &decals, &samplers);
        Self {
            shapes,
            assets,
            backdrop: Backdrop::default(),
            sections: FxHashMap::default(),
            fixtures: FxHashMap::default(),
            faces: FaceStore::default(),
            origins: vec![[0; 4]; LOOSE_SLOTS],
            free_slots: Vec::new(),
            changed_slots: Vec::new(),
            waiting: Vec::new(),
            in_flight: 0,
            epochs: 0,
            done: channel(),
            wake,
            layouts,
            pipelines,
            globals,
            floor,
            looks,
            origin_buffer,
            quads,
            quads_known: 0,
            corners,
            loose,
            loose_sent: Vec::new(),
            tiles,
            decals,
            samplers,
            shadow_target,
            shadow_group,
            scene_group,
            look_group,
            floor_group,
            targets: None,
            room: (0, 0),
            bounds: Area::EMPTY,
            shadow_drawn: None,
            changes: 0,
            stats: Stats::default(),
        }
    }
    pub fn shapes(&self) -> &Arc<Shapes> {
        &self.shapes
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    /// Bytes reserved for faces.
    pub fn memory(&self) -> u64 {
        self.faces.reserved()
    }

    fn changed(&mut self) {
        self.shadow_drawn = None;
        self.changes += 1;
    }
    fn slot(&mut self, anchor: Pos) -> u32 {
        let slot = self.free_slots.pop().unwrap_or_else(|| {
            self.origins.push([0; 4]);
            self.origins.len() as u32 - 1
        });
        assert!(slot < MAX_SLOTS, "too many sections");
        self.origins[slot as usize] = [anchor.x, anchor.y, anchor.z, 0];
        self.changed_slots.push(slot);
        slot
    }
    fn drop_section(&mut self, key: Pos) {
        if let Some(s) = self.sections.remove(&key) {
            self.faces.remove(s.opaque);
            self.faces.remove(s.glass);
            self.free_slots.push(s.slot);
            self.changed();
        }
    }
    /// Forget the build, for example when another project opens.
    pub fn clear(&mut self) {
        let keys: Vec<_> = self.sections.keys().copied().collect();
        keys.into_iter().for_each(|k| self.drop_section(k));
        let keys: Vec<_> = self.fixtures.keys().copied().collect();
        keys.into_iter().for_each(|k| self.remove_fixture(k));
        self.decals.clear();
        self.waiting.clear();
        self.backdrop = Backdrop::default();
    }

    /// Bring the card up to date with the build. Small edits are complete when this
    /// returns. Large ones arrive over the next frames, nearest first, and what was
    /// there before stays visible until then. True when the picture changes.
    pub fn update(&mut self, gpu: &Gpu, w: &World, dirty: &mut Set, backdrop: &Backdrop, eye: DVec3) -> bool {
        let before = self.changes;
        if self.shapes.generation != self.assets.generation() {
            // Every texture and model is new, so nothing on the card can stay.
            let keys: Vec<_> = self.sections.keys().copied().collect();
            keys.into_iter().for_each(|k| self.drop_section(k));
            self.waiting.clear();
            self.shapes = Arc::new(Shapes::new(self.assets.clone()));
            self.quads_known = 0;
            self.tiles = Tiles::new(&gpu.device);
            self.regroup(gpu);
            dirty.extend(self.all_sections(w, backdrop));
        }
        let site = |b: &Backdrop| b.survey.as_ref().map(Arc::as_ptr);
        let mut wanted: Vec<Pos> = Vec::new();
        if site(backdrop) != site(&self.backdrop) {
            dirty.extend(self.all_sections(w, backdrop));
            dirty.extend(self.all_sections(w, &self.backdrop));
        }
        let content = |k: &Pos| {
            w.chunks.contains_key(k)
                || backdrop.survey.as_ref().is_some_and(|s| s.terrain.chunks.contains_key(k))
        };
        let shown = |k: &Pos| backdrop.ceiling.is_none_or(|y| k.y * 16 <= y);
        let bounds_may_change = !dirty.is_empty();
        for key in dirty.drain() {
            if !content(&key) {
                self.drop_section(key);
                continue;
            }
            if !self.sections.contains_key(&key) {
                let slot = self.slot(key * 16);
                let empty = Section {
                    slot,
                    opaque: None,
                    glass: None,
                    lamps: Vec::new(),
                    cut: None,
                    stale: true,
                    epoch: 0,
                };
                self.sections.insert(key, empty);
            }
            let s = self.sections.get_mut(&key).expect("just made");
            s.stale = true;
            if shown(&key) {
                wanted.push(key);
            }
        }
        if backdrop.ceiling != self.backdrop.ceiling {
            let cut = |k: Pos| backdrop.ceiling.filter(|_| cuts(k, backdrop.ceiling));
            let changed = self.sections.iter().filter(|(k, s)| shown(k) && !s.stale && s.cut != cut(**k));
            wanted.extend(changed.map(|(k, _)| *k));
            wanted.extend(self.sections.iter().filter(|(k, s)| s.stale && shown(k)).map(|(k, _)| *k));
            self.changed();
        }
        self.backdrop = backdrop.clone();
        if bounds_may_change {
            self.bounds = shown_bounds(w, backdrop.survey.as_deref());
        }

        wanted.sort_unstable_by_key(|k| (k.y, k.z, k.x));
        wanted.dedup();
        if wanted.len() <= AT_ONCE {
            let jobs: Vec<_> = wanted.into_iter().filter_map(|k| self.job(w, k)).collect();
            let shapes = &self.shapes;
            let made: Vec<Done> =
                jobs.into_par_iter().map(|(job, epoch)| (job.key, epoch, safely(&job, shapes))).collect();
            made.into_iter().for_each(|d| self.accept(gpu, d));
        } else {
            for key in &wanted {
                if let Some(s) = self.sections.get_mut(key) {
                    s.stale = true;
                }
            }
            self.waiting.extend(wanted);
            let near = |k: &Pos| (k.as_dvec3() * 16.0 + 8.0).distance_squared(eye);
            self.waiting.sort_unstable_by(|a, b| {
                near(b).total_cmp(&near(a)).then_with(|| b.to_array().cmp(&a.to_array()))
            });
            self.waiting.dedup();
        }
        // Take what other threads finished, but never so much that a frame is late.
        let mut budget = 8 << 20;
        while budget > 0
            && let Ok(batch) = self.done.1.try_recv()
        {
            self.in_flight -= 1;
            for d in batch {
                budget -= ((d.2.opaque.len() + d.2.glass.len()) * 8) as i64;
                self.accept(gpu, d);
            }
        }
        let threads = rayon::current_num_threads();
        while self.in_flight < threads * 3 && !self.waiting.is_empty() {
            let from = self.waiting.len().saturating_sub(8);
            let keys: Vec<_> = self.waiting.drain(from..).rev().collect();
            let jobs: Vec<_> = keys.into_iter().filter_map(|k| self.job(w, k)).collect();
            if jobs.is_empty() {
                continue;
            }
            self.in_flight += 1;
            let (shapes, send, wake) = (self.shapes.clone(), self.done.0.clone(), self.wake.clone());
            rayon::spawn_fifo(move || {
                let batch = jobs.iter().map(|(job, epoch)| (job.key, *epoch, safely(job, &shapes))).collect();
                if send.send(batch).is_ok() {
                    wake();
                }
            });
        }
        self.stats.waiting = self.waiting.len() + self.in_flight;
        self.stats.sections = self.sections.len();
        self.upload(gpu);
        self.changes != before
    }
    fn all_sections(&self, w: &World, backdrop: &Backdrop) -> Vec<Pos> {
        let site = backdrop.survey.iter().flat_map(|s| s.terrain.chunks.keys());
        w.chunks.keys().chain(site).copied().collect()
    }
    fn job(&mut self, w: &World, key: Pos) -> Option<(Job, u32)> {
        let s = self.sections.get_mut(&key)?;
        s.stale = false;
        self.epochs = self.epochs.wrapping_add(1);
        s.epoch = self.epochs;
        s.cut = self.backdrop.ceiling.filter(|_| cuts(key, self.backdrop.ceiling));
        let epoch = s.epoch;
        Some((Job::new(w, &self.backdrop, key)?, epoch))
    }
    fn accept(&mut self, gpu: &Gpu, (key, epoch, made): Done) {
        let Some(s) = self.sections.get_mut(&key).filter(|s| s.epoch == epoch) else { return };
        let in_slot = |f: Vec<FaceBits>| f.into_iter().map(|f| f.in_slot(s.slot)).collect::<Vec<_>>();
        let (opaque, glass) = (in_slot(made.opaque), in_slot(made.glass));
        // The old ranges are freed first. The card reads them only after these writes,
        // which it receives in order.
        self.faces.remove(s.opaque.take());
        self.faces.remove(s.glass.take());
        s.opaque = self.faces.add(&gpu.device, &gpu.queue, &opaque);
        s.glass = self.faces.add(&gpu.device, &gpu.queue, &glass);
        if s.opaque.is_none() && !opaque.is_empty() || s.glass.is_none() && !glass.is_empty() {
            gpu.no_room();
        }
        s.lamps = made.lamps;
        self.changed();
    }
    /// Send what the new faces refer to: quads, origins and textures.
    fn upload(&mut self, gpu: &Gpu) {
        let (device, queue) = (&gpu.device, &gpu.queue);
        self.tiles.update(queue, &self.assets);
        let mut regroup = false;
        let count = self.shapes.quad_count();
        if count > self.quads_known {
            let bytes = size_of::<Quad>() as u64;
            if self.quads.fit(device, count as u64 * bytes) {
                self.quads_known = 0;
                regroup = true;
            }
            let new = self.shapes.quads_since(self.quads_known);
            queue.write_buffer(
                &self.quads.buffer,
                self.quads_known as u64 * bytes,
                bytemuck::cast_slice(&new),
            );
            self.quads_known += new.len();
        }
        if self.origin_buffer.fit(device, self.origins.len() as u64 * 16) {
            regroup = true;
            self.changed_slots.clear();
            queue.write_buffer(&self.origin_buffer.buffer, 0, bytemuck::cast_slice(&self.origins));
        }
        if self.changed_slots.len() > 64 {
            queue.write_buffer(&self.origin_buffer.buffer, 0, bytemuck::cast_slice(&self.origins));
            self.changed_slots.clear();
        }
        for slot in self.changed_slots.drain(..) {
            let origin = &self.origins[slot as usize];
            queue.write_buffer(
                &self.origin_buffer.buffer,
                u64::from(slot) * 16,
                bytemuck::cast_slice(origin),
            );
        }
        if regroup {
            self.regroup(gpu);
        }
    }
    fn regroup(&mut self, gpu: &Gpu) {
        self.scene_group = scene_group(
            &gpu.device,
            &self.layouts,
            &self.globals,
            &self.origin_buffer,
            &self.quads,
            &self.tiles,
            &self.decals,
            &self.samplers,
        );
    }

    /// Store drawn pictures for signs and banners. Gives the layers for `LooseVertex`, and
    /// where the lower right corner of the picture is in each. None when all layers are taken.
    pub fn add_decals(&mut self, gpu: &Gpu, pictures: &[&Picture]) -> Vec<Option<(i32, Vec2)>> {
        let (added, grown) = self.decals.add(&gpu.device, &gpu.queue, pictures);
        if grown {
            self.regroup(gpu);
        }
        added.into_iter().map(|a| a.map(|(layer, part)| (-1 - layer as i32, part))).collect()
    }
    pub fn remove_decal(&mut self, layer: i32) {
        self.decals.remove((-1 - layer) as u32);
    }
    /// Show geometry that stays between frames, such as one piece of furniture.
    pub fn set_fixture(
        &mut self,
        gpu: &Gpu,
        key: u64,
        anchor: Pos,
        opaque: &[LooseVertex],
        glass: &[LooseVertex],
    ) {
        self.remove_fixture(key);
        if opaque.is_empty() && glass.is_empty() {
            return;
        }
        let bytes = size_of_val(opaque) as u64;
        let buffer = Growing::new(
            &gpu.device,
            "fixture",
            bytes + size_of_val(glass) as u64,
            wgpu::BufferUsages::VERTEX,
        )
        .buffer;
        gpu.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(opaque));
        gpu.queue.write_buffer(&buffer, bytes, bytemuck::cast_slice(glass));
        let slot = self.slot(anchor);
        let all = || opaque.iter().chain(glass).map(|v| Vec3::from(v.position));
        let (lo, hi) = all().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let (middle, reach) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        let (opaque, glass) = (opaque.len() as u32, glass.len() as u32);
        let fixture = Fixture { anchor, middle, reach, slot, buffer, opaque, glass };
        self.fixtures.insert(key, fixture);
        self.changed();
    }
    pub fn remove_fixture(&mut self, key: u64) {
        if let Some(f) = self.fixtures.remove(&key) {
            self.free_slots.push(f.slot);
            self.changed();
        }
    }

    /// The picture will not get larger than this for now. Making it anew takes longer than a
    /// frame, so it is made this large and kept while the view changes its size.
    pub fn keep_room(&mut self, (w, h): (u32, u32)) {
        self.room = (w.next_multiple_of(256), h.next_multiple_of(256));
    }
    /// True when there was not enough of it.
    pub fn make_room(&mut self, gpu: &Gpu, size: (u32, u32)) -> bool {
        self.keep_room(size);
        self.resize(gpu, size)
    }
    fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) -> bool {
        let mut whole = (size.0.max(self.room.0), size.1.max(self.room.1));
        if let Some(t) = &mut self.targets {
            let has = (t.resolved.width(), t.resolved.height());
            if has == size || (self.room != (0, 0) && has.0 >= size.0 && has.1 >= size.1) {
                t.size = size;
                return false;
            }
            if self.room != (0, 0) {
                whole = (whole.0.max(has.0), whole.1.max(has.1));
            }
        }
        let device = &gpu.device;
        let most = device.limits().max_texture_dimension_2d;
        let whole = (whole.0.min(most), whole.1.min(most));
        let view = |t: wgpu::Texture| t.create_view(&Default::default());
        let resolved = target(device, "picture", whole, FORMAT, 1, true);
        let present = group(
            device,
            &self.layouts.present,
            &[wgpu::BindingResource::TextureView(&resolved.create_view(&Default::default()))],
        );
        self.targets = Some(Targets {
            size,
            color: view(target(device, "color", whole, FORMAT, SAMPLES, false)),
            depth: view(target(device, "depth", whole, DEPTH, SAMPLES, false)),
            resolved,
            present,
        });
        true
    }
    fn nearest_lamps(&self, target: DVec3, base: Pos) -> ([[f32; 4]; LAMPS], u32) {
        let mut all: Vec<(f64, Vec4)> = Vec::new();
        for (key, s) in &self.sections {
            for (p, level) in &s.lamps {
                let at = (*key * 16).as_dvec3() + p.as_dvec3();
                all.push((at.distance_squared(target), (at - base.as_dvec3()).as_vec3().extend(*level)));
            }
        }
        if all.len() > LAMPS {
            all.select_nth_unstable_by(LAMPS, |a, b| a.0.total_cmp(&b.0));
            all.truncate(LAMPS);
        }
        let mut lamps = [[0.0; 4]; LAMPS];
        lamps.iter_mut().zip(&all).for_each(|(to, from)| *to = from.1.to_array());
        (lamps, all.len() as u32)
    }

    /// Draw the build and the loose geometry of this frame into the picture of this scene.
    pub fn draw(&mut self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, view: &View, loose: &[Loose]) {
        self.resize(gpu, (view.size.0.max(1), view.size.1.max(1)));
        let loose: Vec<_> = loose.iter().filter(|l| !l.vertices.is_empty()).collect();
        self.prepare(gpu, view, &loose);
        let base = view.base();
        let planes = view.planes();
        let visible = |center: Vec3, half: Vec3| {
            planes.iter().all(|p| {
                let n = p.truncate();
                n.dot(center) + p.w + n.abs().dot(half) >= 0.0
            })
        };
        let shown = |key: Pos| view.ceiling.is_none_or(|y| key.y * 16 <= y);
        let eye = (view.eye - base.as_dvec3()).as_vec3();
        let mut sections: Vec<(f32, &Section)> = Vec::with_capacity(self.sections.len());
        for (key, s) in &self.sections {
            let center = (*key * 16 - base).as_vec3() + 8.0;
            if (s.opaque.is_some() || s.glass.is_some()) && shown(*key) && visible(center, Vec3::splat(9.0)) {
                let away = if view.ortho { view.forward.dot(center) } else { center.distance_squared(eye) };
                sections.push((away, s));
            }
        }
        sections.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.slot.cmp(&b.1.slot)));
        self.stats.drawn = sections.len();

        let sun = Sun::new(self.bounds);
        let lit = view.shadows && !view.night;
        if lit && self.shadow_drawn != Some(sun) {
            self.draw_shadow(encoder);
            self.shadow_drawn = Some(sun);
        }
        let targets = self.targets.as_ref().expect("resized above");
        let resolved = targets.resolved.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.color,
                depth_slice: None,
                resolve_target: Some(&resolved),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(depth_attachment(&targets.depth, 0.0)),
            ..Default::default()
        });
        let (w, h) = (targets.size.0 as f32, targets.size.1 as f32);
        pass.set_viewport(0.0, 0.0, w, h, 0.0, 1.0);
        pass.set_scissor_rect(0, 0, targets.size.0, targets.size.1);
        pass.set_bind_group(1, &self.shadow_group, &[]);
        pass.set_pipeline(&self.pipelines.background);
        pass.set_bind_group(0, &self.floor_group, &[]);
        pass.draw(0..3, 0..1);
        pass.set_bind_group(0, &self.scene_group, &[]);
        pass.set_bind_group(2, &self.look_group, &[0]);

        pass.set_index_buffer(self.corners.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_pipeline(&self.pipelines.block);
        self.stats.faces = self.draw_faces(&mut pass, sections.iter().filter_map(|(_, s)| s.opaque));
        let fixtures: Vec<_> = self
            .fixtures
            .values()
            .filter(|f| {
                let middle = (f.anchor - base).as_vec3() + f.middle;
                view.ceiling.is_none_or(|y| f.anchor.y <= y) && visible(middle, f.reach)
            })
            .collect();
        pass.set_pipeline(&self.pipelines.loose);
        for f in fixtures.iter().filter(|f| f.opaque > 0) {
            pass.set_vertex_buffer(0, f.buffer.slice(..));
            pass.draw(0..f.opaque, f.slot..f.slot + 1);
        }
        pass.set_pipeline(&self.pipelines.block_glass);
        self.stats.faces += self.draw_faces(&mut pass, sections.iter().rev().filter_map(|(_, s)| s.glass));
        pass.set_pipeline(&self.pipelines.loose_glass);
        for f in fixtures.iter().filter(|f| f.glass > 0) {
            pass.set_vertex_buffer(0, f.buffer.slice(..));
            pass.draw(f.opaque..f.opaque + f.glass, f.slot..f.slot + 1);
        }

        pass.set_vertex_buffer(0, self.loose.buffer.slice(..));
        let mut start = 0;
        for (i, l) in loose.iter().enumerate() {
            let end = start + l.vertices.len() as u32;
            pass.set_bind_group(2, &self.look_group, &[(i as u32 + 1) * 256]);
            // Nothing in the world is ever this close, so the hand is always in front.
            let nearest = if l.held.is_some() { 0.6 } else { 0.0 };
            pass.set_viewport(0.0, 0.0, w, h, nearest, 1.0);
            pass.set_pipeline(match l.mode {
                _ if l.through => &self.pipelines.preview_through,
                Mode::Plain => &self.pipelines.loose_glass,
                _ => &self.pipelines.preview,
            });
            pass.draw(start..end, i as u32..i as u32 + 1);
            start = end;
        }
    }
    fn prepare(&mut self, gpu: &Gpu, view: &View, loose: &[&Loose]) {
        let (device, queue) = (&gpu.device, &gpu.queue);
        assert!(loose.len() < LOOSE_SLOTS, "too many separate previews");
        let base = view.base();
        let sun = Sun::new(self.bounds);
        let (lamps, lamp_count) =
            if view.night { self.nearest_lamps(view.target, base) } else { ([[0.0; 4]; LAMPS], 0) };
        let globals = Globals {
            view: view.matrix().to_cols_array(),
            sun: sun.matrix(base).to_cols_array(),
            base: [base.x, base.y, base.z, 0],
            lit: (view.shadows && !view.night).into(),
            night: view.night.into(),
            lamp_count,
            unused: 0,
            lamps,
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        queue.write_buffer(&self.floor, 0, bytemuck::bytes_of(&view.floor(&sun)));
        let look = |view: Mat4, l: Option<&Loose>| Look {
            view: view.to_cols_array(),
            reticle: l.map_or(Vec2::ONE, |l| l.reticle).to_array(),
            mode: l.map_or(0, |l| l.mode as u32),
            opacity: l.map_or(1.0, |l| l.opacity),
            pad: [0; 44],
        };
        let mut looks = vec![look(view.matrix(), None)];
        looks.extend(loose.iter().map(|l| look(l.held.unwrap_or(view.matrix()), Some(l))));
        queue.write_buffer(&self.looks.buffer, 0, bytemuck::cast_slice(&looks));
        if loose.is_empty() {
            return;
        }
        let known = |a: &Loose, b: &Arc<Vec<LooseVertex>>| Arc::ptr_eq(&a.vertices, b);
        if loose.len() != self.loose_sent.len()
            || !loose.iter().zip(&self.loose_sent).all(|(a, b)| known(a, b))
        {
            let count: usize = loose.iter().map(|l| l.vertices.len()).sum();
            self.loose.fit(device, (count * size_of::<LooseVertex>()) as u64);
            let mut at = 0;
            for l in loose {
                queue.write_buffer(&self.loose.buffer, at, bytemuck::cast_slice(&l.vertices));
                at += size_of_val(&l.vertices[..]) as u64;
            }
            self.loose_sent = loose.iter().map(|l| l.vertices.clone()).collect();
        }
        let anchors: Vec<[i32; 4]> = (loose.iter())
            .map(|l| if l.held.is_some() { base } else { l.anchor })
            .map(|a| [a.x, a.y, a.z, 0])
            .collect();
        queue.write_buffer(&self.origin_buffer.buffer, 0, bytemuck::cast_slice(&anchors));
    }
    /// Draw ranges, joining those that lie next to each other. Gives the number of faces.
    fn draw_faces(&self, pass: &mut wgpu::RenderPass, ranges: impl Iterator<Item = Range>) -> u64 {
        let mut bound = None;
        let mut open: Option<Range> = None;
        let mut total = 0;
        let mut flush = |pass: &mut wgpu::RenderPass, r: Range| {
            if bound != Some(r.page) {
                pass.set_vertex_buffer(0, self.faces.buffer(r.page).slice(..));
                bound = Some(r.page);
            }
            pass.draw_indexed(0..6, 0, r.start..r.start + r.len);
        };
        for r in ranges {
            total += u64::from(r.len);
            match &mut open {
                Some(o) if o.page == r.page && o.start + o.len == r.start => o.len += r.len,
                _ => {
                    if let Some(o) = open.replace(r) {
                        flush(pass, o);
                    }
                }
            }
        }
        if let Some(o) = open {
            flush(pass, o);
        }
        total
    }
    fn draw_shadow(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            depth_stencil_attachment: Some(depth_attachment(&self.shadow_target, 1.0)),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.scene_group, &[]);
        pass.set_index_buffer(self.corners.slice(..), wgpu::IndexFormat::Uint16);
        pass.set_pipeline(&self.pipelines.block_shadow);
        let shown = |key: Pos| self.backdrop.ceiling.is_none_or(|y| key.y * 16 <= y);
        let mut ranges: Vec<_> =
            self.sections.iter().filter(|(k, _)| shown(**k)).filter_map(|(_, s)| s.opaque).collect();
        ranges.sort_unstable();
        self.draw_faces(&mut pass, ranges.into_iter());
        pass.set_pipeline(&self.pipelines.loose_shadow);
        for f in self.fixtures.values().filter(|f| f.opaque > 0) {
            pass.set_vertex_buffer(0, f.buffer.slice(..));
            pass.draw(0..f.opaque, f.slot..f.slot + 1);
        }
    }
    /// Copy the finished picture, pixel for pixel, to a place in a window.
    pub fn present(&self, pass: &mut wgpu::RenderPass, at: (u32, u32), window: (u32, u32)) {
        let Some(t) = &self.targets else { return };
        // On a tiny screen the window ends before the picture does.
        let seen = (t.size.0.min(window.0.saturating_sub(at.0)), t.size.1.min(window.1.saturating_sub(at.1)));
        if seen.0 > 0 && seen.1 > 0 {
            let (w, h) = (t.resolved.width() as f32, t.resolved.height() as f32);
            pass.set_viewport(at.0 as f32, at.1 as f32, w, h, 0.0, 1.0);
            pass.set_scissor_rect(at.0, at.1, seen.0, seen.1);
            pass.set_pipeline(&self.pipelines.present);
            pass.set_bind_group(0, &t.present, &[]);
            pass.draw(0..3, 0..1);
        }
    }
    /// The finished picture, to show it inside something else, and how much of the texture it
    /// fills across and down.
    pub fn picture_view(&self) -> Option<(wgpu::TextureView, [f32; 2])> {
        let t = self.targets.as_ref()?;
        let part =
            [t.size.0 as f32 / t.resolved.width() as f32, t.size.1 as f32 / t.resolved.height() as f32];
        Some((t.resolved.create_view(&Default::default()), part))
    }
    /// Draw one picture and wait for it.
    pub fn picture(&mut self, gpu: &Gpu, view: &View, loose: &[Loose]) -> Picture {
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.draw(gpu, &mut encoder, view, loose);
        let t = self.targets.as_ref().expect("a picture was drawn");
        gpu::read(gpu, encoder, &t.resolved, t.size)
    }
    /// Wait until every section is ready. For pictures and tests.
    pub fn finish(&mut self, gpu: &Gpu, w: &World, backdrop: &Backdrop) {
        let mut none = Set::default();
        while !self.waiting.is_empty() || self.in_flight > 0 {
            self.update(gpu, w, &mut none, backdrop, DVec3::ZERO);
            std::thread::yield_now();
        }
    }
}

fn depth_attachment(view: &wgpu::TextureView, clear: f32) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(clear),
            store: if clear == 0.0 { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
        }),
        stencil_ops: None,
    }
}
fn target(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    samples: u32,
    read: bool,
) -> wgpu::Texture {
    let mut usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
    if read {
        usage |= wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
    }
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}
fn group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource],
) -> wgpu::BindGroup {
    let entries: Vec<_> = resources
        .iter()
        .enumerate()
        .map(|(i, r)| wgpu::BindGroupEntry { binding: i as u32, resource: r.clone() })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
}
fn look_group(device: &wgpu::Device, layouts: &Layouts, looks: &Growing) -> wgpu::BindGroup {
    let one = wgpu::BufferBinding {
        buffer: &looks.buffer,
        offset: 0,
        size: wgpu::BufferSize::new(size_of::<Look>() as u64),
    };
    group(device, &layouts.look, &[wgpu::BindingResource::Buffer(one)])
}
fn scene_group(
    device: &wgpu::Device,
    layouts: &Layouts,
    globals: &wgpu::Buffer,
    origins: &Growing,
    quads: &Growing,
    tiles: &Tiles,
    decals: &Decals,
    samplers: &[wgpu::Sampler; 2],
) -> wgpu::BindGroup {
    let array = |t: &wgpu::Texture| {
        t.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    };
    group(
        device,
        &layouts.scene,
        &[
            globals.as_entire_binding(),
            origins.buffer.as_entire_binding(),
            quads.buffer.as_entire_binding(),
            wgpu::BindingResource::TextureView(&array(&tiles.texture)),
            wgpu::BindingResource::TextureView(&array(&decals.texture)),
            wgpu::BindingResource::Sampler(&samplers[0]),
            wgpu::BindingResource::Sampler(&samplers[1]),
        ],
    )
}

impl Layouts {
    fn new(device: &wgpu::Device) -> Self {
        let make = |types: &[(wgpu::ShaderStages, wgpu::BindingType)]| {
            let entries: Vec<_> = types
                .iter()
                .enumerate()
                .map(|(i, (visibility, ty))| wgpu::BindGroupLayoutEntry {
                    binding: i as u32,
                    visibility: *visibility,
                    ty: *ty,
                    count: None,
                })
                .collect();
            device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries })
        };
        let buffer = |ty, dynamic| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        };
        let texture = |sample_type, view_dimension| wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        let color = wgpu::TextureSampleType::Float { filterable: true };
        let (d2, layers) = (wgpu::TextureViewDimension::D2, wgpu::TextureViewDimension::D2Array);
        let (both, vertex, fragment) =
            (wgpu::ShaderStages::VERTEX_FRAGMENT, wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::FRAGMENT);
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let compare = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison);
        let uniform = wgpu::BufferBindingType::Uniform;
        Self {
            scene: make(&[
                (both, buffer(uniform, false)),
                (vertex, buffer(storage, false)),
                (vertex, buffer(storage, false)),
                (fragment, texture(color, layers)),
                (fragment, texture(color, layers)),
                (fragment, filtering),
                (fragment, filtering),
            ]),
            shadow: make(&[(fragment, texture(wgpu::TextureSampleType::Depth, d2)), (fragment, compare)]),
            look: make(&[(both, buffer(uniform, true))]),
            floor: make(&[(both, buffer(uniform, false))]),
            present: make(&[(both, texture(color, d2))]),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Input {
    Screen,
    Faces,
    Loose,
}
#[derive(Clone, Copy, PartialEq)]
enum Depth {
    None,
    /// Drawn whatever is in front.
    Through,
    /// Hidden behind closer things, without hiding anything itself.
    Test,
    Write,
    Shadow,
}
#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    (vertex, fragment): (&str, &str),
    input: Input,
    depth: Depth,
    blend: bool,
    outside: bool,
) -> wgpu::RenderPipeline {
    let faces = wgpu::vertex_attr_array![0 => Uint32x2];
    let loose = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Sint32];
    let buffers = match input {
        Input::Screen => vec![],
        Input::Faces => vec![Some(wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &faces,
        })],
        Input::Loose => vec![Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<LooseVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &loose,
        })],
    };
    let shadow = depth == Depth::Shadow;
    let color = [Some(wgpu::ColorTargetState {
        format: FORMAT,
        blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
        // The picture stays solid where a texture is not: it is exported and shown in dialogs.
        write_mask: wgpu::ColorWrites::COLOR,
    })];
    let bias = wgpu::DepthBiasState { constant: 16, slope_scale: 1.6, clamp: 0.0 };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(vertex),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: if shadow { &[] } else { &color },
        }),
        primitive: wgpu::PrimitiveState {
            front_face: wgpu::FrontFace::Cw,
            cull_mode: outside.then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: (depth != Depth::None).then(|| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(matches!(depth, Depth::Write | Depth::Shadow)),
            depth_compare: Some(match depth {
                Depth::Shadow => wgpu::CompareFunction::LessEqual,
                Depth::Through => wgpu::CompareFunction::Always,
                _ => wgpu::CompareFunction::GreaterEqual,
            }),
            stencil: Default::default(),
            bias: if shadow { bias } else { Default::default() },
        }),
        multisample: wgpu::MultisampleState {
            count: if shadow || depth == Depth::None { 1 } else { SAMPLES },
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}
impl Pipelines {
    fn new(device: &wgpu::Device, l: &Layouts) -> Self {
        let module = |label, source: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let scene = module("scene", include_str!("scene.wgsl"));
        let floor = module("floor", include_str!("floor.wgsl"));
        let copy = module("present", include_str!("present.wgsl"));
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            let groups: Vec<_> = groups.iter().copied().map(Some).collect();
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &groups,
                ..Default::default()
            })
        };
        let (drawn, shaded) = (layout(&[&l.scene, &l.shadow, &l.look]), layout(&[&l.scene]));
        let (behind, copied) = (layout(&[&l.floor, &l.shadow]), layout(&[&l.present]));
        let (block, loose) = (("block", "surface"), ("loose", "surface"));
        // The driver takes a while to compile each of them, but does several at once.
        let made = [
            (&behind, &floor, ("screen", "background"), Input::Screen, Depth::Through, false, false),
            (&drawn, &scene, block, Input::Faces, Depth::Write, false, false),
            (&drawn, &scene, block, Input::Faces, Depth::Write, true, false),
            (&shaded, &scene, ("block_shadow", "cutout"), Input::Faces, Depth::Shadow, false, false),
            (&drawn, &scene, loose, Input::Loose, Depth::Write, false, false),
            (&drawn, &scene, loose, Input::Loose, Depth::Write, true, false),
            (&shaded, &scene, ("loose_shadow", "cutout"), Input::Loose, Depth::Shadow, false, false),
            (&drawn, &scene, ("loose", "looked"), Input::Loose, Depth::Test, true, true),
            (&drawn, &scene, ("loose", "looked"), Input::Loose, Depth::Through, true, true),
            (&copied, &copy, ("screen", "copy"), Input::Screen, Depth::None, false, false),
        ]
        .into_par_iter()
        .map(|(layout, module, names, input, depth, blend, outside)| {
            pipeline(device, layout, module, names, input, depth, blend, outside)
        });
        let made: [_; 10] = made.collect::<Vec<_>>().try_into().expect("as many as asked for");
        let [
            background,
            block,
            block_glass,
            block_shadow,
            loose,
            loose_glass,
            loose_shadow,
            preview,
            preview_through,
            present,
        ] = made;
        Self {
            background,
            block,
            block_glass,
            block_shadow,
            loose,
            loose_glass,
            loose_shadow,
            preview,
            preview_through,
            present,
        }
    }
}
