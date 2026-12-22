//! Signs, banners, frames, paintings, displays and armor stands as textured quads.
//!
//! Each object becomes one `Piece` relative to its cell, kept by content. Moving an
//! object by whole blocks, or drawing a hundred equal ones, makes nothing new.

use crate::draw::Ink;
use crate::geometry::{Skin, WHOLE, cuboid, placed, rectangle, scale, shift, turn_x, turn_y, turn_z};
use crate::text::{Board, Glyphs, banner, board};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use serde_json::Value;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use strata_assets::{Assets, Face, Look, TILE, shade};
use strata_core::block::{Props, registry, state};
use strata_core::format::Picture;
use strata_core::objects::{entity_cell, entity_footprint, entity_normal, entity_position, kind};
use strata_core::survey::site_block;
use strata_core::{Area, Id, Pos, Result, Survey, Tag, World, local, nbt, try_block};

/// An image made for one text or pattern. Equal images share one `Decal`.
#[derive(Debug, PartialEq, Eq)]
pub struct Decal {
    /// Never used for another image while the program runs.
    pub id: u32,
    pub picture: Picture,
}
#[derive(Clone, Debug)]
pub struct Surface {
    pub face: Face,
    /// Drawn instead of the face's texture tile.
    pub decal: Option<Arc<Decal>>,
    pub bright: bool,
    /// Partly transparent. Draw after everything solid.
    pub blend: bool,
}
impl Surface {
    /// Brightness from the direction of the face.
    pub fn light(&self) -> f32 {
        shade::detail_light(self.face.normal, self.bright)
    }
    /// How strongly shadow and night darken the surface.
    pub fn shadow(&self) -> f32 {
        if self.bright { 0.0 } else { shade::DETAIL_SHADOW }
    }
}
/// One furnishing, with 0, 0, 0 at the lower corner of its cell.
#[derive(Clone, Debug, Default)]
pub struct Piece {
    pub surfaces: Vec<Surface>,
    pub warnings: Vec<&'static str>,
}
impl Piece {
    /// The box around everything drawn, or None when nothing is.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let points = self.surfaces.iter().flat_map(|s| s.face.p);
        points.map(|p| (p, p)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The data of the block in this cell.
    Tile,
    /// Index in the list of objects.
    Object(usize),
    SurveyTile,
    SurveyObject(usize),
}
#[derive(Clone, Debug)]
pub struct Placed {
    pub at: Pos,
    pub source: Source,
    pub piece: Arc<Piece>,
}
/// Everything to draw besides blocks, the survey first.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub pieces: Vec<Placed>,
    pub warnings: Vec<&'static str>,
}

/// Each sentence once, in the order it came up.
#[derive(Default)]
pub struct Warnings(pub Vec<&'static str>);
impl Warnings {
    pub fn add(&mut self, text: &'static str) {
        if !self.0.contains(&text) {
            self.0.push(text);
        }
    }
}
const UNDRAWABLE: &str = "Some objects could not be rendered. Verify their model and block state.";
const CUSTOM: &str = "Check custom items, tints and equipment components in the client.";
/// More pictures than there is room for.
pub const TOO_MANY: &str = "Some text or banner patterns exceed the preview texture limit.";
const MAX_DECALS: usize = 4096;
const KEPT: usize = 20_000;

#[derive(Default)]
struct Cache {
    pieces: FxHashMap<(Id, Vec<u8>), Arc<Piece>>,
    decals: FxHashMap<u64, Vec<Weak<Decal>>>,
    /// Entries after the last cleaning.
    cleaned: usize,
}
impl Cache {
    /// Forget what nobody shows any more, each time the cache has doubled.
    fn clean(&mut self) {
        if self.pieces.len() + self.decals.len() > KEPT + 2 * self.cleaned {
            self.pieces.retain(|_, p| Arc::strong_count(p) > 1);
            self.decals.retain(|_, all| all.iter().any(|d| d.strong_count() > 0));
            self.cleaned = self.pieces.len() + self.decals.len();
        }
    }
}
/// Builds pieces and keeps them. Share one between the view and the pictures. It stays
/// with one client and resource pack. Make a new one when `Assets::generation` rises.
pub struct Furnisher {
    assets: Arc<Assets>,
    look: Arc<Look>,
    glyphs: OnceLock<Glyphs>,
    cache: Mutex<Cache>,
}
impl Furnisher {
    pub fn new(assets: &Arc<Assets>) -> Self {
        let look = assets.look();
        Self { assets: assets.clone(), look, glyphs: OnceLock::new(), cache: Mutex::default() }
    }
    /// The textures and models that all pieces refer to.
    pub fn look(&self) -> &Arc<Look> {
        &self.look
    }
    /// Whether a client was found. Waits for the search.
    pub fn has_client(&self) -> bool {
        self.assets.has_client()
    }
    fn cache(&self) -> MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn glyphs(&self) -> &Glyphs {
        self.glyphs.get_or_init(|| Glyphs::load(&self.look))
    }
    fn decal(&self, picture: Picture) -> Arc<Decal> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let mut hash = FxHasher::default();
        (picture.width, &picture.rgba).hash(&mut hash);
        let mut cache = self.cache();
        cache.clean();
        let all = cache.decals.entry(hash.finish()).or_default();
        if let Some(known) = all.iter().filter_map(Weak::upgrade).find(|d| d.picture == picture) {
            return known;
        }
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let decal = Arc::new(Decal { id, picture });
        all.retain(|d| d.strong_count() > 0);
        all.push(Arc::downgrade(&decal));
        decal
    }
    /// Data too deep to encode is drawn without being kept.
    fn kept(&self, key: Result<(Id, Vec<u8>)>, make: impl FnOnce(&mut Builder) -> Result) -> Arc<Piece> {
        if let Some(piece) = key.as_ref().ok().and_then(|k| self.cache().pieces.get(k).cloned()) {
            return piece;
        }
        let mut builder = Builder { by: self, surfaces: Vec::new(), warnings: Warnings::default() };
        if make(&mut builder).is_err() {
            builder.surfaces.clear();
            builder.warnings.add(UNDRAWABLE);
        }
        let piece = Arc::new(Piece { surfaces: builder.surfaces, warnings: builder.warnings.0 });
        if let Ok(key) = key {
            let mut cache = self.cache();
            cache.clean();
            return cache.pieces.entry(key).or_insert(piece).clone();
        }
        piece
    }

    /// Text on a sign or patterns on a banner, laid over the block's own model.
    /// Any other block gives an empty piece.
    pub fn tile(&self, id: Id, data: &Tag) -> Arc<Piece> {
        let sign = id.base().ends_with("_sign");
        let fields: &[&str] = if sign {
            &["front_text", "back_text"]
        } else if id.base().ends_with("_banner") && !data.list_of("patterns").is_empty() {
            &["patterns"]
        } else {
            return Arc::default();
        };
        let mut content = Tag::default();
        for field in fields {
            if let Some(value) = data.get(field) {
                content.set(field, value.clone());
            }
        }
        self.kept(nbt::encode(&content).map(|key| (id, key)), |b| {
            b.tile(id, data, sign);
            Ok(())
        })
    }
    /// The cell of an object and its geometry around that cell. None without a usable position.
    pub fn object(&self, e: &Tag) -> Option<(Pos, Arc<Piece>)> {
        let cell = entity_cell(e)?;
        let offset = entity_position(e).unwrap_or(cell.as_dvec3()) - cell.as_dvec3();
        let mut content = e.clone();
        let elsewhere = ["Pos", "pos", "block_pos", "TileX", "TileY", "TileZ", "Motion", "UUID", "UUIDMost"];
        for field in elsewhere.into_iter().chain(["UUIDLeast", "uuid", "CustomName", "Passengers"]) {
            content.remove(field);
        }
        let place = offset.as_vec3();
        let bytes = place.to_array().map(f32::to_le_bytes).concat();
        let key = nbt::encode(&content).map(|key| (Id::AIR, [key, bytes].concat()));
        Some((cell, self.kept(key, |b| b.object(e, cell, place))))
    }
    /// The cloth of a banner with its patterns, 40 by 80 pixels.
    pub fn banner(&self, id: Id, data: &Tag) -> Arc<Decal> {
        self.decal(banner(&self.look, id, data))
    }
    /// Everything besides blocks in an area. Survey details show only where the design
    /// leaves the survey's block, and survey objects only when the design lacks them.
    pub fn scene(&self, design: &World, survey: Option<&Survey>, area: Area) -> Scene {
        enum Job<'a> {
            Tile(Pos, Id, &'a Tag),
            Object(&'a Tag),
        }
        let mut jobs: Vec<(Source, Job)> = Vec::new();
        for world in survey.map(|s| &s.terrain).into_iter().chain([design]) {
            let below = !std::ptr::eq(world, design);
            for key in world.sorted_sections() {
                let Some(chunk) = world.chunks.get(&key) else { continue };
                if chunk.tiles.is_empty() || !area.intersects(Area::of_section(key)) {
                    continue;
                }
                for (i, data) in &chunk.tiles {
                    let (p, id) = (key * 16 + local((*i).into()), chunk.at((*i).into()));
                    let covered =
                        below && (!design.get(p).is_air() || site_block(design, survey, p).is_air());
                    if area.has(p) && !covered {
                        let source = if below { Source::SurveyTile } else { Source::Tile };
                        jobs.push((source, Job::Tile(p, id, data)));
                    }
                }
            }
            let mut planned: FxHashMap<Vec<u8>, usize> = FxHashMap::default();
            if below && !world.entities.is_empty() {
                design.entities.iter().for_each(|e| *planned.entry(likeness(e)).or_default() += 1);
            }
            for (i, e) in world.entities.iter().enumerate() {
                let same = if planned.is_empty() { None } else { planned.get_mut(&likeness(e)) };
                if let Some(left) = same.filter(|left| **left > 0) {
                    *left -= 1;
                    continue;
                }
                if entity_cell(e).is_some_and(|p| area.has(p)) {
                    let source = if below { Source::SurveyObject(i) } else { Source::Object(i) };
                    jobs.push((source, Job::Object(e)));
                }
            }
        }
        let build = |(source, job): &(Source, Job)| {
            let (at, piece) = match job {
                Job::Tile(p, id, data) => (*p, self.tile(*id, data)),
                Job::Object(e) => self.object(e)?,
            };
            Some(Placed { at, source: *source, piece })
        };
        let (mut out, mut warnings) = (Scene::default(), Warnings::default());
        let mut images = FxHashSet::default();
        for batch in jobs.chunks(MAX_DECALS) {
            let pieces: Vec<_> = batch.par_iter().filter_map(build).collect();
            for mut p in pieces {
                p.piece.warnings.iter().for_each(|w| warnings.add(w));
                let mut full = false;
                for d in p.piece.surfaces.iter().filter_map(|s| s.decal.as_ref()) {
                    full |= !images.contains(&d.id) && images.len() >= MAX_DECALS;
                    if !full {
                        images.insert(d.id);
                    }
                }
                if full {
                    warnings.add(TOO_MANY);
                    Arc::make_mut(&mut p.piece).surfaces.retain(|s| s.decal.is_none());
                }
                if !p.piece.surfaces.is_empty() {
                    out.pieces.push(p);
                }
            }
        }
        out.warnings = warnings.0;
        out
    }
}
/// The same for two objects that differ only in identity and spelling.
fn likeness(e: &Tag) -> Vec<u8> {
    fn plain(e: &Tag) -> Tag {
        let mut e = e.clone();
        for key in ["UUID", "UUIDMost", "UUIDLeast", "uuid"] {
            e.remove(key);
        }
        if let Some(pos) = e.remove("pos") {
            e.set("Pos", pos);
        }
        if let Some(children) = e.get_mut("Passengers").and_then(Tag::items_mut) {
            children.iter_mut().for_each(|c| *c = plain(c));
        }
        e
    }
    nbt::encode(&plain(e)).unwrap_or_default()
}

/// Which way the front of a sign, banner or chest looks, around the middle of its cell.
fn facing(id: Id) -> Mat4 {
    let angle = match id.prop("facing") {
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        "south" => 0.0,
        _ => id.prop("rotation").parse::<f32>().unwrap_or(0.0) * 22.5,
    };
    shift(0.5, 0.0, 0.5) * turn_y(-angle)
}
fn number(list: &[Tag], i: usize, fallback: f32) -> f32 {
    let n = list.get(i).and_then(Tag::as_f64).map_or(fallback, |n| n as f32);
    if n.is_finite() { n } else { fallback }
}
fn vector(list: &[Tag], fallback: Vec3) -> Vec3 {
    Vec3::new(number(list, 0, fallback.x), number(list, 1, fallback.y), number(list, 2, fallback.z))
}
fn rotation(list: &[Tag]) -> Mat4 {
    let q = Vec4::from((vector(list, Vec3::ZERO), number(list, 3, 1.0)));
    if q.length() > 1e-6 { Mat4::from_quat(Quat::from_vec4(q.normalize())) } else { Mat4::IDENTITY }
}
fn display_transform(t: &Tag) -> Mat4 {
    let numbers = t.items();
    if numbers.len() == 16 {
        // Written row by row. Missing or broken numbers become zero.
        return Mat4::from_cols_array(&std::array::from_fn(|i| number(numbers, i, 0.0))).transpose();
    }
    Mat4::from_translation(vector(t.list_of("translation"), Vec3::ZERO))
        * rotation(t.list_of("left_rotation"))
        * Mat4::from_scale(vector(t.list_of("scale"), Vec3::ONE))
        * rotation(t.list_of("right_rotation"))
}
fn rgb(argb: i64) -> Ink {
    [(argb >> 16) as u8, (argb >> 8) as u8, argb as u8]
}
/// The color someone gave to leather and the like.
fn dyed(stack: &Tag) -> Option<i64> {
    let color = stack.get("components")?.get("minecraft:dyed_color")?;
    color.as_i64().or(color.get("rgb").and_then(Tag::as_i64))
}
/// Grass and ferns without a biome, as in the block library.
const GRASS: Ink = [0x94, 0xd5, 0x55];
fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

/// What an item looks like, from the client's item and model files.
struct ItemLook {
    /// The name of its model file.
    key: String,
    /// Drawn as the placed block.
    solid: bool,
    /// Drawn by the game with code, or made of boxes.
    unusual: bool,
    /// Texture and tint of each flat layer.
    layers: Vec<(String, Option<Ink>)>,
}
/// Which case of a "select" item fits the way it is shown.
fn held_case(spec: &Value, context: &str) -> Option<usize> {
    if !spec["property"].as_str()?.ends_with("display_context") {
        return None;
    }
    let fits =
        |when: &Value| when == context || when.as_array().is_some_and(|a| a.iter().any(|w| w == context));
    spec["cases"].as_array()?.iter().position(|case| fits(&case["when"]))
}
struct Limbs {
    lo: Vec3,
    hi: Vec3,
    skin: Vec2,
    padding: f32,
    mirrored: bool,
}

struct Builder<'a> {
    by: &'a Furnisher,
    surfaces: Vec<Surface>,
    warnings: Warnings,
}
impl Builder<'_> {
    fn texture(&self, name: &str) -> u16 {
        self.by.look.texture(name, None)
    }
    fn put(&mut self, face: Face, bright: bool) {
        if face.normal != Vec3::ZERO {
            self.surfaces.push(Surface { face, decal: None, bright, blend: false });
        }
    }
    fn block(&mut self, id: Id, faces: &[Face], m: &Mat4) {
        let model = self.by.look.model(id);
        for f in faces {
            let face = placed(f, m);
            if face.normal != Vec3::ZERO {
                self.surfaces.push(Surface { face, decal: None, bright: model.bright, blend: model.glass });
            }
        }
    }
    fn boxes(&mut self, faces: Vec<Face>, bright: bool) {
        faces.into_iter().for_each(|f| self.put(f, bright));
    }

    fn tile(&mut self, id: Id, data: &Tag, sign: bool) {
        let model = self.by.look.model(id);
        let front = facing(id).z_axis.truncate();
        let hanging = id.base().ends_with("_hanging_sign");
        for (side, name) in [(1.0, "front_text"), (-1.0, "back_text")] {
            // Follow the largest outward side of the block's own model, so letters stay
            // on the board through another wood, an angled variant or a resource pack.
            let size = |f: &Face| (f.p[1] - f.p[0]).cross(f.p[3] - f.p[0]).length();
            let mut panel: Option<&Face> = None;
            for f in model.faces.iter().filter(|f| f.normal.dot(front) * side >= 0.95) {
                if panel.is_none_or(|p| size(f) > size(p)) {
                    panel = Some(f);
                }
            }
            let Some(panel) = panel else {
                self.warnings.add("A pack model has no matching text or banner surface.");
                continue;
            };
            let nothing = Tag::default();
            let style = data.get(name).unwrap_or(&nothing);
            let picture = if sign {
                let kind = if hanging { Board::HangingSign } else { Board::Sign };
                board(self.by.glyphs(), style, kind, &mut self.warnings)
            } else {
                Some(banner(&self.by.look, id, data))
            };
            let Some(picture) = picture else { continue };
            let face = Face {
                p: panel.p.map(|p| p + panel.normal * 0.003),
                uv: [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y],
                texture: 0,
                cull: None,
                normal: panel.normal,
            };
            let bright = sign && style.int("has_glowing_text", 0) != 0;
            self.surfaces.push(Surface { face, decal: Some(self.by.decal(picture)), bright, blend: sign });
        }
    }

    fn item_look(&self, stack: &Tag, context: &str) -> ItemLook {
        let (space, name) = split(stack.text("id"));
        let mut spec = self.by.look.json(&format!("{space}/items/{name}.json"))["model"].take();
        // Take the everyday look of an item that changes with use, time or components.
        let mut special = false;
        for _ in 0..10 {
            if let Some(case) = held_case(&spec, context) {
                spec = spec["cases"][case]["model"].take();
            } else if let Some(next) = ["fallback", "on_false"].iter().find(|k| spec.get(**k).is_some()) {
                spec = spec[next].take();
            } else if spec["entries"][0]["model"].is_object() {
                spec = spec["entries"][0]["model"].take();
            } else if spec["models"][0].is_object() {
                spec = spec["models"][0].take();
            } else {
                special = spec["model"].is_object();
                break;
            }
        }
        let key = spec["model"].as_str().or(spec["base"].as_str());
        let key = key.map_or_else(|| format!("{space}:item/{name}"), str::to_owned);
        let model = self.by.look.model_file(&key);
        let known = !model.textures.is_empty() || !model.elements().is_empty();
        let placed = space == "minecraft" && registry().contains_key(name);
        let solid = placed && (special || !known || split(&key).1.starts_with("block/"));
        let mut layers = Vec::new();
        for i in 0..5 {
            let Some(layer) = model.textures.get(&format!("layer{i}")) else { break };
            let Some(texture) = layer.as_str().or(layer["sprite"].as_str()) else { break };
            let tint = &spec["tints"][i];
            let tint = match tint["type"].as_str().map(|t| split(t).1) {
                Some("grass") => Some(GRASS),
                Some("dye") => dyed(stack).or(tint["default"].as_i64()).map(rgb),
                _ => tint["value"].as_i64().or(tint["default"].as_i64()).map(rgb),
            };
            layers.push((texture.to_owned(), tint));
        }
        if layers.is_empty() {
            layers.push((format!("{space}:item/{name}"), None));
        }
        ItemLook { key, solid, unusual: special || !model.elements().is_empty(), layers }
    }
    /// How an item is held or shown. Each context comes from the nearest model that has it.
    fn pose(&self, key: &str, context: &str) -> Value {
        let mut key = key.to_owned();
        for _ in 0..10 {
            let (space, path) = split(&key);
            let mut file = self.by.look.json(&format!("{space}/models/{path}.json"));
            if file["display"][context].is_object() {
                return file["display"][context].take();
            }
            let Some(parent) = file["parent"].as_str() else { break };
            key = parent.to_owned();
        }
        Value::Null
    }
    /// A shield, which the game draws with code. It hangs around the corner of its cell, as
    /// its item file expects.
    fn shield(&mut self, m: &Mat4, bright: bool) -> bool {
        let name = "entity/shield/shield_base_nopattern";
        if self.by.look.image(&format!("minecraft/textures/{name}.png")).is_none() {
            return false;
        }
        let texture = self.texture(&format!("minecraft:{name}"));
        let (m, mut faces) = (*m * scale(1.0 / 16.0), Vec::new());
        for (lo, hi, origin) in [
            (Vec3::new(-6.0, -11.0, 1.0), Vec3::new(6.0, 11.0, 2.0), Vec2::ZERO),
            (Vec3::new(-1.0, -3.0, -5.0), Vec3::new(1.0, 3.0, 1.0), Vec2::new(26.0, 0.0)),
        ] {
            let skin = Skin { origin, size: hi - lo, sheet: Vec2::splat(64.0), upright: false };
            cuboid(&mut faces, &m, lo, hi, texture, Some(skin), false);
        }
        self.boxes(faces, bright);
        true
    }
    /// An item in blocks around the origin, its front toward +Z. Without `posed` it keeps
    /// its own size and place, and the context only chooses the model.
    fn item(&mut self, stack: Option<&Tag>, mut m: Mat4, bright: bool, context: &str, posed: bool) {
        let Some(stack) = stack else { return };
        let id = stack.text("id");
        if id.is_empty() || split(id).1 == "air" {
            return;
        }
        let look = self.item_look(stack, context);
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        if posed {
            let pose = self.pose(&look.key, context);
            let read = |name: &str, fallback: f32| {
                let axis = |i: usize| pose[name][i].as_f64().map_or(fallback, |n| n as f32);
                Vec3::new(axis(0), axis(1), axis(2))
            };
            let turn = read("rotation", 0.0);
            let size = read("scale", if look.solid && context == "fixed" { 0.5 } else { 1.0 });
            m = m
                * turn_y(180.0)
                * Mat4::from_translation(read("translation", 0.0) / 16.0)
                * turn_x(turn.x)
                * turn_y(turn.y)
                * turn_z(turn.z)
                * Mat4::from_scale(size);
        }
        if !posed && name == "shield" {
            m *= shift(0.5, 0.5, 0.5);
        }
        let shield = name == "shield" && self.shield(&(m * shift(-0.5, -0.5, -0.5)), bright);
        let head = name.ends_with("_head") || name.ends_with("_skull");
        if (shield || head) && stack.has("components") {
            self.warnings.add(CUSTOM);
        }
        if shield {
            return;
        }
        if look.solid {
            if posed && name.ends_with("golem_statue") {
                m *= shift(0.0, 0.5, 0.0) * turn_z(180.0); // Its item file has it upside down.
            }
            let id = try_block(id).unwrap_or_default();
            let faces = self.by.look.item_faces(id);
            return self.block(id, &faces, &(m * shift(-0.5, -0.5, -0.5)));
        }
        if stack.has("components") || look.unusual {
            self.warnings.add(CUSTOM);
        }
        for (texture, tint) in &look.layers {
            let texture = self.by.look.texture(texture, *tint);
            self.flat(&m, texture, bright);
        }
    }
    /// A sprite one sixteenth of a block thick. The rim follows its opaque pixels so an
    /// item seen from the side still has an edge.
    fn flat(&mut self, m: &Mat4, texture: u16, bright: bool) {
        const HALF: f32 = 1.0 / 32.0;
        let back = [Vec2::X, Vec2::Y];
        self.put(rectangle(m, Vec3::Z * HALF, Vec3::X, Vec3::NEG_Y, texture, WHOLE), bright);
        self.put(rectangle(m, Vec3::Z * -HALF, Vec3::NEG_X, Vec3::NEG_Y, texture, back), bright);
        let pixels = self.by.look.tile(texture);
        let opaque = |x: i32, y: i32| {
            let middle = |n: i32| n as usize * (TILE / 16) + TILE / 32;
            let inside = (0..16).contains(&x) && (0..16).contains(&y);
            inside && pixels[(middle(y) * TILE + middle(x)) * 4 + 3] >= 128
        };
        for (y, x) in (0..16).flat_map(|y| (0..16).map(move |x| (y, x))).filter(|(y, x)| opaque(*x, *y)) {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if opaque(x + dx, y + dy) {
                    continue;
                }
                let (fx, fy) = (dx as f32, dy as f32);
                let center = Vec3::new(x as f32 - 7.5 + fx * 0.5, 7.5 - y as f32 - fy * 0.5, 0.0) / 16.0;
                let right = Vec3::new(-fy, -fx, 0.0) / 16.0;
                let texel = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / 16.0;
                self.put(rectangle(m, center, right, Vec3::Z / 16.0, texture, [texel; 2]), bright);
            }
        }
    }

    fn object(&mut self, e: &Tag, cell: Pos, place: Vec3) -> Result {
        let angles = e.list_of("Rotation");
        let m =
            Mat4::from_translation(place) * turn_y(-number(angles, 0, 0.0)) * turn_x(number(angles, 1, 0.0));
        match split(e.text("id")).1 {
            "armor_stand" => self.stand(e, m),
            "painting" | "item_frame" | "glow_item_frame" => self.hanging(e, cell),
            "item_display" | "block_display" | "text_display" => return self.display(e, m),
            _ => self
                .warnings
                .add("Some object types have no 3D preview. Enable object labels to locate them."),
        }
        Ok(())
    }
    fn display(&mut self, e: &Tag, m: Mat4) -> Result {
        let nothing = Tag::default();
        let m = m * display_transform(e.get("transformation").unwrap_or(&nothing));
        if !matches!(e.text("billboard"), "" | "fixed") {
            self.warnings.add("Billboards use their fixed orientation in this preview.");
        }
        match kind(e) {
            "item_display" => {
                // Java turns the item around even when no context is set.
                let context = e.text("item_display");
                self.item(e.get("item"), m, false, if context.is_empty() { "none" } else { context }, true);
            }
            "block_display" => {
                let look = e.get("block_state").unwrap_or(&nothing);
                let name = look.text("Name");
                if name.is_empty() {
                    self.warnings.add("A display is missing its block state.");
                    return Ok(());
                }
                let fields = look.get("Properties").and_then(Tag::fields).into_iter().flatten();
                let props: Props =
                    fields.map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned())).collect();
                let id = try_block(&state(name, &props))?;
                if !id.is_air() {
                    self.block(id, &self.by.look.model(id).faces, &m);
                }
            }
            _ => {
                let picture = board(self.by.glyphs(), e, Board::Display, &mut self.warnings);
                let Some(picture) = picture else { return Ok(()) };
                // One pixel of the font is a fortieth of a block.
                let (w, h) = (picture.width as f32 * 0.025, picture.height as f32 * 0.025);
                let face = rectangle(&m, Vec3::Y * h * 0.5, Vec3::X * w, Vec3::NEG_Y * h, 0, WHOLE);
                if face.normal == Vec3::ZERO {
                    return Ok(());
                }
                let decal = Some(self.by.decal(picture));
                self.surfaces.push(Surface { face, decal, bright: false, blend: true });
            }
        }
        Ok(())
    }
    /// Frames and paintings hang from the footprint and direction, as in the game.
    fn hanging(&mut self, e: &Tag, cell: Pos) {
        let (n, area) = (entity_normal(e), entity_footprint(e));
        if n == Pos::ZERO || !area.valid() {
            return self.warnings.add("An attached object has an unknown facing or anchor.");
        }
        let center = (area.lo - cell + area.hi - cell + 1).as_vec3() * 0.5 - n.as_vec3() * 0.46875;
        let turn = if n.x != 0 {
            90.0 * n.x as f32
        } else if n.z < 0 {
            180.0
        } else {
            0.0
        };
        let m = Mat4::from_translation(center) * turn_y(turn) * turn_x(-90.0 * n.y as f32);
        let wood = self.texture("minecraft:block/oak_planks");
        let mut faces = Vec::new();
        if kind(e) == "painting" {
            let size = area.size().as_vec3();
            let half = Vec3::new(size.x.max(size.z), size.y, 0.0625) * 0.5;
            cuboid(&mut faces, &m, -half, half, wood, None, false);
            self.boxes(faces, false);
            let (space, variant) = split(e.text("variant"));
            let art = self.texture(&format!("{space}:painting/{variant}"));
            let (right, down) = (Vec3::X * half.x * 2.0, Vec3::NEG_Y * half.y * 2.0);
            return self.put(rectangle(&m, Vec3::Z * 0.033, right, down, art, WHOLE), false);
        }
        let glow = kind(e) == "glow_item_frame";
        if e.int("Invisible", 0) == 0 {
            let name = if glow { "minecraft:block/glow_item_frame" } else { "minecraft:block/item_frame" };
            let mut part = |m: &Mat4, lo: [f32; 3], hi: [f32; 3], texture| {
                cuboid(&mut faces, m, lo.into(), hi.into(), texture, None, false);
            };
            part(&m, [-0.375, -0.375, -0.03125], [0.375, 0.375, 0.010], self.texture(name));
            for side in [m, m * turn_z(180.0)] {
                part(&side, [-0.375, 0.3125, -0.03125], [0.375, 0.375, 0.03125], wood);
                part(&side, [0.3125, -0.3125, -0.03125], [0.375, 0.3125, 0.03125], wood);
            }
            self.boxes(faces, false);
        }
        let turned = turn_z(-45.0 * e.int("ItemRotation", 0) as f32);
        let item = e.get("Item").or(e.get("item"));
        self.item(item, m * shift(0.0, 0.0, 0.032) * turned * scale(0.5), glow, "fixed", true);
    }

    fn stand(&mut self, e: &Tag, m: Mat4) {
        let small = e.int("Small", 0) != 0;
        let m = m * scale(if small { 1.0 / 32.0 } else { 1.0 / 16.0 });
        let nothing = Tag::default();
        let (pose, worn) = (e.get("Pose").unwrap_or(&nothing), e.get("equipment").unwrap_or(&nothing));
        let joint = |name: &str, x: f32, y: f32, rest: [f32; 3]| {
            // Poses count down as Y and north as Z.
            let a = vector(pose.list_of(name), rest.into());
            m * shift(x, y, 0.0) * turn_z(-a.z) * turn_y(-a.y) * turn_x(a.x)
        };
        let head = joint("Head", 0.0, 23.0, [0.0; 3]);
        let body = joint("Body", 0.0, 24.0, [0.0; 3]);
        let arms = [
            joint("RightArm", -5.0, 22.0, [-15.0, 0.0, 10.0]),
            joint("LeftArm", 5.0, 22.0, [-10.0, 0.0, -10.0]),
        ];
        let legs =
            [joint("RightLeg", -1.9, 12.0, [1.0, 0.0, 1.0]), joint("LeftLeg", 1.9, 12.0, [-1.0, 0.0, -1.0])];
        if e.int("Invisible", 0) == 0 {
            let wood = self.texture("minecraft:entity/armorstand/armorstand");
            let mut faces = Vec::new();
            let mut part = |m: &Mat4, lo: [f32; 3], hi: [f32; 3], at: [f32; 2]| {
                let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
                let sheet = Vec2::splat(64.0);
                let skin = Skin { origin: at.into(), size: hi - lo, sheet, upright: false };
                cuboid(&mut faces, m, lo, hi, wood, Some(skin), false);
            };
            if e.int("NoBasePlate", 0) == 0 {
                part(&m, [-6.0, 0.0, -6.0], [6.0, 1.0, 6.0], [0.0, 32.0]);
            }
            part(&head, [-1.0, 0.0, -1.0], [1.0, 7.0, 1.0], [0.0, 0.0]);
            part(&body, [-6.0, -3.0, -1.5], [6.0, 0.0, 1.5], [0.0, 26.0]);
            part(&body, [-4.0, -13.0, -1.0], [4.0, -11.0, 1.0], [0.0, 48.0]);
            let sides = [([32.0, 16.0], [8.0, 0.0], [24.0, 0.0]), ([40.0, 16.0], [24.0, 0.0], [8.0, 0.0])];
            for (i, (rib, leg, arm)) in sides.into_iter().enumerate() {
                let x = if i == 0 { -2.0 } else { 2.0 };
                part(&body, [x - 1.0, -11.0, -1.0], [x + 1.0, -3.0, 1.0], rib);
                part(&legs[i], [-1.0, -11.0, -1.0], [1.0, 0.0, 1.0], leg);
                if e.int("ShowArms", 0) != 0 {
                    part(&arms[i], [-1.0, -10.0, -1.0], [1.0, 2.0, 1.0], arm);
                }
            }
            self.boxes(faces, false);
        }
        let limb = |lo: [f32; 3], hi: [f32; 3], skin: [f32; 2], padding| Limbs {
            lo: lo.into(),
            hi: hi.into(),
            skin: skin.into(),
            padding,
            mirrored: false,
        };
        let helmet = worn.get("head");
        if helmet.is_some_and(|h| h.text("id").ends_with("_helmet")) {
            let skull = limb([-4.0, 0.0, -4.0], [4.0, 8.0, 4.0], [0.0, 0.0], 1.0);
            self.armor(helmet, "_helmet", &[(head, skull)]);
        } else if let Some(h) = helmet {
            // A pumpkin looks north as a block and forward when worn. A head is worn a
            // little larger than the one below it.
            let place = match kind(h) {
                name if name.ends_with("_head") || name.ends_with("_skull") => {
                    scale(19.0) * shift(0.0, 0.5, 0.0)
                }
                // Chests already look forward as items.
                name if registry().contains_key(name) && !name.ends_with("chest") => {
                    shift(0.0, 4.0, 0.0) * scale(10.0) * turn_y(180.0)
                }
                _ => shift(0.0, 4.0, 0.0) * scale(10.0),
            };
            self.item(helmet, head * place, false, "head", false);
        }
        for (slot, piece, trunk, arm, leg) in [
            ("chest", "_chestplate", Some(1.0), Some(1.0), None),
            ("legs", "_leggings", Some(0.5), None, Some(0.5)),
            ("feet", "_boots", None, None, Some(1.0)),
        ] {
            let mut parts = Vec::new();
            if let Some(p) = trunk {
                parts.push((body, limb([-4.0, -12.0, -2.0], [4.0, 0.0, 2.0], [16.0, 16.0], p)));
            }
            for (i, mirrored) in [false, true].into_iter().enumerate() {
                if let Some(p) = arm {
                    let l = limb([-2.0, -10.0, -2.0], [2.0, 2.0, 2.0], [40.0, 16.0], p);
                    parts.push((arms[i], Limbs { mirrored, ..l }));
                }
                if let Some(p) = leg {
                    let l = limb([-2.0, -12.0, -2.0], [2.0, 0.0, 2.0], [0.0, 16.0], p);
                    parts.push((legs[i], Limbs { mirrored, ..l }));
                }
            }
            self.armor(worn.get(slot), piece, &parts);
        }
        let hands = [
            ("mainhand", arms[0], -55.0, "thirdperson_righthand"),
            ("offhand", arms[1], 55.0, "thirdperson_lefthand"),
        ];
        for (hand, arm, turn, context) in hands {
            let place = arm * shift(0.0, -9.0, 2.0) * turn_y(turn) * scale(9.0);
            self.item(worn.get(hand), place, false, context, false);
        }
    }
    fn armor(&mut self, item: Option<&Tag>, piece: &str, parts: &[(Mat4, Limbs)]) {
        let Some(item) = item.filter(|i| !i.text("id").is_empty()) else { return };
        let (space, name) = split(item.text("id"));
        let Some(material) = name.strip_suffix(piece) else { return self.warnings.add(CUSTOM) };
        if item.has("components") {
            self.warnings.add(CUSTOM);
        }
        let material = match material {
            "golden" => "gold",
            "turtle" => "turtle_scute",
            _ => material,
        };
        let group = if piece == "_leggings" { "humanoid_leggings" } else { "humanoid" };
        let spec = self.by.look.json(&format!("{space}/equipment/{material}.json"));
        let mut layers = Vec::new();
        for layer in spec["layers"][group].as_array().into_iter().flatten() {
            let Some(texture) = layer["texture"].as_str() else { continue };
            let own = layer["dyeable"]["color_when_undyed"].as_i64();
            let tint = layer.get("dyeable").and(dyed(item).or(own)).map(rgb);
            layers.push((texture.to_owned(), tint));
        }
        if layers.is_empty() {
            layers.push((format!("{space}:{material}"), None));
        }
        let mut faces = Vec::new();
        for (texture, tint) in layers {
            let (space, path) = split(&texture);
            let texture = self.by.look.texture(&format!("{space}:entity/equipment/{group}/{path}"), tint);
            for (frame, l) in parts {
                let sheet = Vec2::new(64.0, 32.0);
                let skin = Skin { origin: l.skin, size: l.hi - l.lo, sheet, upright: false };
                let (lo, hi) = (l.lo - l.padding, l.hi + l.padding);
                cuboid(&mut faces, frame, lo, hi, texture, Some(skin), l.mirrored);
            }
        }
        self.boxes(faces, false);
    }
}
