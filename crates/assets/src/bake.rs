//! From a block state to the faces that are drawn.

use crate::geometry::{DOWN, RIGHT, corners, dir, turn};
use crate::{Face, Look, Model, figures, light, special};
use glam::{Mat3, Vec2, Vec3};
use serde_json::{Map, Value};
use std::sync::Arc;
use strata_core::block::Props;
use strata_core::collision::{CUBE, collision};
use strata_core::{DIRS, Id};

/// Names of the sides in the order of `DIRS`.
const SIDES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
/// Models with more elements are picked by their collision shape.
const MOST_PICKS: usize = 64;

/// A model file together with what it takes from its parents.
#[derive(Default)]
pub struct ModelFile {
    /// False when neither the pack nor the client has the file.
    pub exists: bool,
    pub textures: Map<String, Value>,
    /// The files that hold the elements and the display settings.
    elements: Option<Arc<Value>>,
    display: Option<Arc<Value>>,
}
impl ModelFile {
    /// Join a chain of files, the model itself first.
    pub fn new(chain: &[Arc<Value>]) -> Self {
        let mut out = Self { exists: chain[0].is_object(), ..Self::default() };
        for file in chain {
            for (key, value) in file["textures"].as_object().into_iter().flatten() {
                if !out.textures.contains_key(key) {
                    out.textures.insert(key.clone(), value.clone());
                }
            }
            for (slot, key) in [(&mut out.elements, "elements"), (&mut out.display, "display")] {
                if slot.is_none() && file.get(key).is_some() {
                    *slot = Some(file.clone());
                }
            }
        }
        out
    }
    pub fn elements(&self) -> &[Value] {
        self.elements.as_ref().and_then(|f| f["elements"].as_array()).map_or(&[], Vec::as_slice)
    }
    /// How an item with this model is held or shown: "fixed", "firstperson_righthand"…
    pub fn display(&self, context: &str) -> Option<&Value> {
        self.display.as_ref()?["display"].get(context)
    }
    /// Follow "#side" to the name of a texture, and whether it asks to be see-through.
    fn sprite(&self, reference: &Value) -> (String, bool) {
        let named = |v: &Value| self.textures.get(v.as_str()?);
        // The heavy core leaves out the "#".
        let mut at = named(reference).unwrap_or(reference);
        for _ in 0..10 {
            let Some(next) = at.as_str().and_then(|s| s.strip_prefix('#')) else { break };
            at = self.textures.get(next).unwrap_or(&Value::Null);
        }
        let name = at.as_str().or_else(|| at["sprite"].as_str()).unwrap_or("");
        (name.to_owned(), at["force_translucent"] == true)
    }
}

/// Minecraft writes property values as text, packs also as numbers and booleans.
fn is(value: &Value, wanted: &str) -> bool {
    match value {
        Value::String(s) => s.split('|').any(|v| v == wanted),
        Value::Bool(b) => wanted == if *b { "true" } else { "false" },
        Value::Number(n) => n.to_string() == wanted,
        _ => false,
    }
}
fn matches(when: &Value, props: &Props) -> bool {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    when.as_object().into_iter().flatten().all(|(key, value)| match key.as_str() {
        "OR" => list(value).iter().any(|w| matches(w, props)),
        "AND" => list(value).iter().all(|w| matches(w, props)),
        _ => is(value, props.get(key).map_or("", String::as_str)),
    })
}
/// The models that make up a state. Of random variants, always the first.
fn parts<'a>(spec: &'a Value, props: &Props) -> Vec<&'a Value> {
    let fits = |key: &str| {
        key.split(',').filter(|kv| !kv.is_empty()).all(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            props.get(k).map_or("", String::as_str) == v
        })
    };
    let variants = || spec["variants"].as_object().into_iter().flatten();
    let first = |all: &mut dyn Iterator<Item = (&'a String, &'a Value)>| all.min_by_key(|(key, _)| *key);
    let chosen = first(&mut variants().filter(|(key, _)| fits(key))).or_else(|| first(&mut variants()));
    let several = spec["multipart"].as_array().into_iter().flatten();
    let several = several.filter(|part| matches(&part["when"], props)).map(|part| &part["apply"]);
    let one = |v: &'a Value| v.as_array().map_or(Some(v), |all| all.first());
    chosen.map(|(_, v)| v).into_iter().chain(several).filter_map(one).collect()
}

fn numbers<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let list = v.as_array().filter(|a| a.len() == N)?;
    let mut out = [0.0; N];
    for (n, v) in out.iter_mut().zip(list) {
        *n = v.as_f64()? as f32;
    }
    out.iter().all(|n| n.is_finite()).then_some(out)
}
/// Sixteenths of a block.
fn point(v: &Value) -> Vec3 {
    Vec3::from(numbers(v).unwrap_or([0.0; 3])) / 16.0
}
fn degrees(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.0) as f32
}
fn tilt(rotation: &Value) -> Mat3 {
    if let Some(axis) = rotation["axis"].as_str().and_then(|a| ["x", "y", "z"].iter().position(|n| *n == a)) {
        return turn(axis, degrees(&rotation["angle"]));
    }
    // Newer models may turn around several axes, X first.
    turn(2, degrees(&rotation["z"])) * turn(1, degrees(&rotation["y"])) * turn(0, degrees(&rotation["x"]))
}
/// The corners of one side of a box and the part of the texture that lies there.
fn side(lo: Vec3, hi: Vec3, i: usize) -> ([Vec3; 4], [Vec2; 4]) {
    let (size, u, v) = (hi - lo, RIGHT[i], DOWN[i]);
    let first = (lo + hi + size * (dir(i) - u - v)) * 0.5;
    let p = corners(Vec2::ZERO, Vec2::ONE).map(|at| first + size * (u * at.x + v * at.y));
    let start = Vec2::new((first - 0.5).dot(u), (first - 0.5).dot(v)) + 0.5;
    (p, corners(start, Vec2::new((size * u).length(), (size * v).length())))
}

const WATER: [u8; 3] = [0x42, 0x9b, 0xf4];
/// The color of faces that ask for one. Some models ask although the client has none for them.
fn tint(id: Id, path: &str) -> Option<[u8; 3]> {
    let number = |key: &str| id.prop(key).parse::<u8>().unwrap_or(0);
    let colors = [
        ("spruce", [0x6c, 0xa4, 0x87]),
        ("birch", [0xac, 0xc8, 0x5c]),
        ("leaves", [0x78, 0xba, 0x47]),
        ("", [0x94, 0xd5, 0x55]),
    ];
    Some(match path {
        "cherry_leaves"
        | "pale_oak_leaves"
        | "bamboo"
        | "bamboo_sapling"
        | "stonecutter"
        | "lava_cauldron"
        | "powder_snow_cauldron" => return None,
        "water" | "water_cauldron" => WATER,
        "leaf_litter" => [0x5c, 0x3c, 0x32],
        "lily_pad" => [0x20, 0x80, 0x30],
        "attached_melon_stem" | "attached_pumpkin_stem" => [0xe0, 0xc7, 0x1c],
        "melon_stem" | "pumpkin_stem" => {
            let age = number("age").min(7);
            [age * 32, 255 - age * 8, age * 4]
        }
        "redstone_wire" => {
            let power = f32::from(number("power").min(15)) / 15.0;
            let red = if power > 0.0 { 0.4 + power * 0.6 } else { 0.3 };
            [red, power * power * 0.7 - 0.5, power * power * 0.6 - 0.7].map(|c| (c * 255.0) as u8)
        }
        _ => colors.iter().find(|(part, _)| path.contains(part))?.1,
    })
}

struct Baker<'a> {
    look: &'a Look,
    path: &'a str,
    tint: Option<[u8; 3]>,
    /// Some element fills the whole cell.
    full: bool,
    out: Model,
}
impl Baker<'_> {
    fn element(&mut self, element: &Value, file: &ModelFile, spin: Mat3) {
        let (lo, hi) = (point(&element["from"]), point(&element["to"]));
        self.full |= lo == Vec3::ZERO && hi == Vec3::ONE;
        let Some(faces) = element["faces"].as_object().filter(|f| !f.is_empty()) else { return };
        let (pivot, tilt) = (point(&element["rotation"]["origin"]), tilt(&element["rotation"]));
        let place = |p: Vec3| spin * (tilt * (p - pivot) + pivot - 0.5) + 0.5;
        if self.out.pick.len() <= MOST_PICKS {
            let (center, axes) = (place((lo + hi) * 0.5), spin * tilt);
            let reach = |k: usize| (axes.col(k) * (hi - lo)[k]).abs() * 0.5;
            // Flat decals keep some depth to aim at.
            let reach = (reach(0) + reach(1) + reach(2)).max(Vec3::splat(1.0 / 32.0));
            self.pick(center - reach, center + reach);
        }
        for (i, name) in SIDES.iter().enumerate() {
            let Some(info) = faces.get(*name) else { continue };
            let (sprite, translucent) = file.sprite(&info["texture"]);
            self.out.glass |= translucent;
            let normal = spin * tilt * dir(i);
            let (p, mut uv) = side(lo, hi, i);
            if let Some([u0, v0, u1, v1]) = numbers(&info["uv"]) {
                uv = corners(Vec2::new(u0, v0) / 16.0, Vec2::new(u1 - u0, v1 - v0) / 16.0);
            }
            let quarters = info["rotation"].as_i64().unwrap_or(0) / 90;
            uv.rotate_right(quarters.rem_euclid(4) as usize);
            let culled = info.get("cullface").is_some();
            let cull = (0..6).find(|j| culled && normal.dot(dir(*j as usize)) > 0.99);
            let texture = self.look.texture(
                &sprite,
                self.tint.filter(|_| self.path == "water" || info.get("tintindex").is_some()),
            );
            self.out.faces.push(Face { p: p.map(place), uv, normal, texture, cull });
        }
    }
    /// Add a box to aim at, without the part outside the cell. Rounding keeps the edges
    /// of neighbors together.
    fn pick(&mut self, lo: Vec3, hi: Vec3) {
        let snap = |p: Vec3| ((p * 65536.0).round() / 65536.0).clamp(Vec3::ZERO, Vec3::ONE);
        let (lo, hi) = (snap(lo), snap(hi));
        if hi.cmpgt(lo).all() {
            self.out.pick.push((lo, hi));
        }
    }
    /// Blocks that the client draws by other means, and every block without a client.
    fn stand_in(&mut self, id: Id, space: &str, particle: Option<String>) {
        let name = match self.path {
            "bubble_column" => "block/water_still".to_owned(),
            "water" | "lava" => format!("block/{}_still", self.path),
            path if path.ends_with("_sign") => "block/oak_planks".to_owned(),
            path => format!("block/{path}"),
        };
        let name = particle.unwrap_or(format!("{space}:{name}"));
        let water = matches!(self.path, "water" | "bubble_column");
        let texture = self.look.texture(&name, water.then_some(WATER));
        let shapes = collision(id);
        for shape in if shapes.is_empty() { &[CUBE] } else { shapes } {
            let (lo, hi) = (shape.lo, shape.hi.min(Vec3::ONE));
            self.full |= lo == Vec3::ZERO && hi == Vec3::ONE;
            for i in 0..DIRS.len() {
                let (p, uv) = side(lo, hi, i);
                let edge = if i % 2 == 0 { hi[i / 2] == 1.0 } else { lo[i / 2] == 0.0 };
                let cull = edge.then_some(i as u8);
                self.out.faces.push(Face { p, uv, normal: dir(i), texture, cull });
            }
        }
    }
}

pub fn bake(look: &Look, id: Id) -> Model {
    let (space, path) = id.base().split_once(':').unwrap_or(("minecraft", id.base()));
    if space == "minecraft" && matches!(path, "air" | "cave_air" | "void_air") {
        return Model::default();
    }
    let emission = light::emission(id);
    let glass = path.contains("glass")
        || matches!(path, "water" | "bubble_column" | "ice" | "slime_block" | "honey_block" | "barrier");
    let out = Model { emission, bright: emission >= 10, glass, ..Model::default() };
    let mut b = Baker { look, path, tint: tint(id, path), full: false, out };
    let mut particle = None;
    let spec = look.file(format!("{space}/blockstates/{path}.json"));
    for part in parts(&spec, id.props()) {
        let file = look.model_file(part["model"].as_str().unwrap_or(""));
        let spin = turn(1, -degrees(&part["y"])) * turn(0, -degrees(&part["x"]));
        for element in file.elements() {
            b.element(element, &file, spin);
        }
        let named = file.sprite(&"#particle".into()).0;
        particle = particle.or(Some(named).filter(|n| !n.is_empty()));
    }
    let known = b.out.faces.len();
    if known > 0 {
        figures::extra(look, id, &mut b.out.faces);
    } else {
        b.out.pick.clear();
        special::faces(look, id, &mut b.out.faces);
        figures::faces(look, id, &mut b.out.faces);
        b.full |= path.ends_with("shulker_box") || path == "end_gateway";
    }
    for sides in b.out.faces[known..].to_vec().chunks(6) {
        let points = || sides.iter().flat_map(|f| f.p);
        b.pick(points().fold(Vec3::ONE, Vec3::min), points().fold(Vec3::ZERO, Vec3::max));
    }
    if b.out.faces.is_empty() {
        b.stand_in(id, space, particle);
    }
    b.out.solid = b.full && !b.out.glass && !path.contains("leaves");
    if b.out.solid || b.out.pick.len() > MOST_PICKS {
        b.out.pick.clear();
    }
    b.out
}
