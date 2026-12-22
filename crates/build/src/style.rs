//! Style kits: a named palette with an optional wall panel, ten shapes built from
//! it, and buildings that can follow later changes of their kit. A revision builds
//! the old version again and compares it with the project, so every shape must
//! come out exactly as it did when the building was made.

use crate::generators::{hash, sorted};
use std::collections::HashSet;
use strata_core::amount;
use strata_core::block::{Transform, registry, state};
use strata_core::connect::{auto_connects, no_site, update_connections_at};
use strata_core::format::{load_bytes, project_bytes};
use strata_core::meta::{point, read_point};
use strata_core::objects::entity_inside;
use strata_core::parts::{fold_name, source_part, utf16_len, validate_parts};
use strata_core::pattern::Stamp;
use strata_core::world::same_cell;
use strata_core::{
    Area, DIRS, Id, Part, Pattern, Pos, Result, Tag, World, block, coords, dims, fail, legal, reading_order,
    try_block,
};

/// The key of the kits in a project's extensions.
pub const KEY: &str = "Style";
/// The six materials of a kit, by the names used in the file and on screen.
pub const ROLES: [&str; 6] = ["Wall", "Floor", "Trim", "Stairs", "Weather", "Leaves"];
pub const DEFAULTS: [&str; 6] = [
    "stone_bricks",
    "spruce_planks",
    "dark_oak_log",
    "spruce_stairs",
    "mossy_stone_bricks",
    "oak_leaves[persistent=true]",
];
const LONGEST: Pos = Pos::new(96, 64, 96);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    House,
    Facade,
    Gable,
    Hip,
    Arch,
    Vault,
    Dome,
    Straight,
    Spiral,
    Tree,
}
impl Shape {
    /// In the order of the numbers saved in projects.
    pub const ALL: [Self; 10] = [
        Self::House,
        Self::Facade,
        Self::Gable,
        Self::Hip,
        Self::Arch,
        Self::Vault,
        Self::Dome,
        Self::Straight,
        Self::Spiral,
        Self::Tree,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::House => "House",
            Self::Facade => "Façade",
            Self::Gable => "Gabled roof",
            Self::Hip => "Hip roof",
            Self::Arch => "Arch",
            Self::Vault => "Vault",
            Self::Dome => "Dome",
            Self::Straight => "Straight stairs",
            Self::Spiral => "Spiral stairs",
            Self::Tree => "Tree",
        }
    }
    fn has_walls(self) -> bool {
        matches!(self, Self::House | Self::Facade)
    }
}

/// The fields of a kit as the builder edits them.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub name: String,
    /// Block names in the order of `ROLES`.
    pub materials: [String; 6],
    /// Percent of the wall that weathers.
    pub amount: i32,
    pub min_y: i32,
    pub max_y: i32,
    /// Open faces a block needs before it weathers.
    pub min_faces: i32,
    /// Weather low and exposed walls more.
    pub weighted: bool,
    /// Weather only next to this block. Empty means anywhere.
    pub adjacent: String,
}
impl Settings {
    /// What the dialog offers for the next new kit.
    pub fn fresh(kits: usize) -> Self {
        Self {
            name: format!("Village {}", kits + 1),
            materials: DEFAULTS.map(String::from),
            amount: 12,
            min_y: 0,
            max_y: 127,
            min_faces: 0,
            weighted: true,
            adjacent: String::new(),
        }
    }
    /// The fields of a saved kit. Older kits lack the filters.
    pub fn read(kit: &Tag) -> Self {
        Self {
            name: kit.text("Name").to_owned(),
            materials: ROLES.map(|role| kit.text(role).to_owned()),
            amount: kit.int("Amount", 12),
            min_y: kit.int("MinY", 0),
            max_y: kit.int("MaxY", 127),
            min_faces: kit.int("MinFaces", 0),
            weighted: kit.int("Weighted", 1) != 0,
            adjacent: kit.text("Adjacent").to_owned(),
        }
    }
    fn write(&self, kit: &mut Tag) {
        kit.set("Name", self.name.trim());
        for (role, name) in ROLES.iter().zip(&self.materials) {
            kit.set(role, name.trim());
        }
        kit.set("Amount", self.amount)
            .set("MinY", self.min_y)
            .set("MaxY", self.max_y)
            .set("MinFaces", self.min_faces)
            .set("Weighted", i32::from(self.weighted))
            .set("Adjacent", self.adjacent.trim());
    }
}

/// How to build one or many variations.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub shape: Shape,
    pub size: Pos,
    pub seed: i32,
    /// The lower corner of the first building.
    pub origin: Pos,
    pub count: i32,
    pub columns: i32,
    pub gap: i32,
    /// Give every building its own footprint, roof and seed.
    pub vary: bool,
}
impl Batch {
    pub const MIN_SIZE: Pos = Pos::new(3, 3, 3);
    pub const MAX_SIZE: Pos = Pos::new(88, 60, 88);
    pub const MAX_COUNT: i32 = 100;
    pub const MAX_GAP: i32 = 512;
    pub const MAX_SEED: i32 = 1_000_000_000;

    /// What the dialog opens with: the selection, then the kit's last batch.
    pub fn opening(kit: Option<&Tag>, selection: Option<Area>, target: Pos) -> Self {
        let fallback = Pos::new(9, 5, 9);
        let size = selection.map_or(fallback, |s| s.size());
        let size = Pos::select(size.cmplt(Self::MIN_SIZE), fallback, size.min(Self::MAX_SIZE));
        let mut batch = Self {
            shape: Shape::House,
            size,
            seed: 42,
            origin: selection.map_or(target, |s| s.lo),
            count: 1,
            columns: 5,
            gap: 3,
            vary: true,
        };
        let Some(last) = kit.and_then(|kit| kit.get("Last")) else { return batch };
        batch.shape = Shape::ALL[last.int("Shape", 0).clamp(0, 9) as usize];
        batch.seed = last.int("Seed", 0).clamp(0, Self::MAX_SEED);
        batch.count = last.int("Count", 0).clamp(1, Self::MAX_COUNT);
        batch.columns = last.int("Columns", 0).clamp(1, Self::MAX_COUNT);
        batch.gap = last.int("Gap", 0).clamp(0, Self::MAX_GAP);
        batch.vary = last.int("Vary", 0) != 0;
        if let (None, Some(size)) = (selection, read_point(last.get("Size")).ok()) {
            batch.size = size.clamp(Self::MIN_SIZE, Self::MAX_SIZE);
        }
        batch
    }
    fn recipes(&self) -> Result<Vec<Recipe>> {
        let counts = 1..=Self::MAX_COUNT;
        if !counts.contains(&self.count)
            || !counts.contains(&self.columns)
            || !(0..=Self::MAX_GAP).contains(&self.gap)
            || !legal(self.origin)
        {
            fail!(
                "Choose 1–100 buildings, 1–100 columns and a gap of 0–512 blocks inside the project limits."
            );
        }
        if self.size.cmplt(Self::MIN_SIZE).any() || self.size.cmpgt(Self::MAX_SIZE).any() {
            fail!("Choose dimensions of 3–88 × 3–60 × 3–88 blocks.");
        }
        let mut work = 0;
        let mut recipes = Vec::with_capacity(self.count as usize);
        for i in 0..self.count {
            let mut recipe = Recipe { shape: self.shape, size: self.size, seed: self.seed };
            if self.vary {
                recipe.seed = recipe.seed.wrapping_add(i);
                recipe.size += Pos::new(2 * (i % 5), i / 25, 2 * (i / 5 % 5));
            }
            let s = recipe.size.as_i64vec3();
            work += s.x * s.z.max(s.y) * (s.y + s.x / 2);
            if work > 3_000_000 {
                fail!("Use a smaller batch or reduce the footprint.");
            }
            recipes.push(recipe);
        }
        Ok(recipes)
    }
}

/// Everything needed to build the same thing again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Recipe {
    shape: Shape,
    size: Pos,
    seed: i32,
}
impl Recipe {
    fn save(&self, part: &str) -> Tag {
        Tag::map([
            ("Part", part.into()),
            ("Shape", (self.shape as i32).into()),
            ("Size", point(self.size)),
            ("Seed", self.seed.into()),
        ])
    }
    fn read(t: &Tag) -> Result<Self> {
        let size = read_point(t.get("Size"))?;
        let shape = usize::try_from(t.int("Shape", 0)).ok().and_then(|i| Shape::ALL.get(i));
        let fits = size.cmpge(Batch::MIN_SIZE).all() && size.cmple(LONGEST).all();
        match shape.filter(|_| fits) {
            Some(shape) => Ok(Self { shape: *shape, size, seed: t.int("Seed", 0) }),
            None => fail!("Invalid saved style rule."),
        }
    }
}

/// A kit whose materials are known to be real.
#[derive(Clone, Debug)]
pub struct Kit {
    wall: Id,
    floor: Id,
    trim: Id,
    stairs: Id,
    weather: Id,
    leaves: Id,
    panel: Option<Pattern>,
    amount: i32,
    min_y: i32,
    max_y: i32,
    min_faces: i32,
    weighted: bool,
    adjacent: String,
}
impl Kit {
    pub fn read(data: &Tag) -> Result<Self> {
        let material = |i: usize| {
            let id = try_block(data.text(ROLES[i])).unwrap_or(Id::AIR);
            let allowed = |options: &strata_core::block::Options| {
                id.given().iter().all(|(k, v)| options.get(k).is_some_and(|all| all.contains(v)))
            };
            if id.is_air() || !id.options().is_some_and(allowed) {
                fail!("Choose a valid block for {}.", ROLES[i]);
            }
            Ok(id)
        };
        let mut kit = Self {
            wall: material(0)?,
            floor: material(1)?,
            trim: material(2)?,
            stairs: material(3)?,
            weather: material(4)?,
            leaves: material(5)?,
            panel: None,
            amount: data.int("Amount", 0).clamp(0, 100),
            // Kits from before these filters existed keep their even spread.
            min_y: data.int("MinY", 0),
            max_y: data.int("MaxY", 127),
            min_faces: data.int("MinFaces", 0),
            weighted: data.int("Weighted", 1) != 0,
            adjacent: String::new(),
        };
        if !kit.stairs.base().ends_with("_stairs") {
            fail!("Select a stair block for the roof and steps.");
        }
        if !kit.leaves.base().ends_with("_leaves") {
            fail!("Select leaves for tree foliage.");
        }
        kit.leaves = full(kit.leaves, &[("persistent", "true")]);
        if kit.min_y < 0 || kit.max_y > 127 || kit.min_y > kit.max_y || !(0..=6).contains(&kit.min_faces) {
            fail!("Choose a valid weathering height range and exposure.");
        }
        let adjacent = data.text("Adjacent");
        if !adjacent.is_empty() {
            let name = adjacent.strip_prefix("minecraft:").unwrap_or(adjacent);
            if !registry().contains_key(name) || name == "air" {
                fail!("Choose a nearby block from the list or clear the field.");
            }
            kit.adjacent = name.to_owned();
        }
        if let Some(saved) = data.get("Bay") {
            let size = read_point(data.get("BaySize"))?;
            if size.cmplt(Pos::ONE).any() || size.cmpgt(Pos::new(32, 32, 1)).any() {
                fail!("Invalid kit panel dimensions.");
            }
            let Tag::Bytes(bytes) = saved else { fail!("Invalid façade panel.") };
            let panel = Pattern::copy(&load_bytes(bytes)?, Area::sized(Pos::ZERO, size), false)?;
            if !panel.entities.is_empty() || !panel.intent.is_empty() || panel.blocks.is_empty() {
                fail!("Invalid façade panel.");
            }
            kit.panel = Some(panel);
        }
        Ok(kit)
    }
    fn panel_size(&self) -> Pos {
        self.panel.as_ref().map_or(Pos::ZERO, |p| p.size)
    }
    fn stair(&self, facing: &str) -> Id {
        full(self.stairs, &[("facing", facing), ("half", "bottom"), ("shape", "straight")])
    }
}
/// The state with every property written out and some of them changed.
fn full(id: Id, changes: &[(&str, &str)]) -> Id {
    let mut props = id.props().clone();
    props.extend(changes.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    block(&state(id.name(), &props))
}

/// Keep a one-block-deep selection in a kit as its repeating wall panel.
fn capture_panel(kit: &mut Tag, w: &World) -> Result {
    let area = w.selection.unwrap_or_default();
    let s = area.size();
    if !area.valid() || s.max_element() > 32 || s.x.min(s.z) != 1 {
        fail!("Select a one-block-deep wall or window up to 32 blocks wide and tall.");
    }
    let mut panel = Pattern::copy(w, area, false)?;
    if panel.blocks.is_empty() || !panel.entities.is_empty() {
        fail!("Select a panel with blocks and no free entities.");
    }
    panel.intent = Default::default();
    if s.z != 1 {
        panel.transform(Transform::Rotate)?;
    }
    let mut project = World::default();
    panel.stamp(&mut project, Pos::ZERO, Stamp::default())?;
    kit.set("Bay", Tag::Bytes(project_bytes(&project)?)).set("BaySize", point(panel.size));
    Ok(())
}

fn noise(p: Pos, seed: u32) -> u32 {
    let mut x = hash(p) ^ seed;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// One generated shape at zero, and how many of its wall blocks weathered.
#[derive(Clone, Debug, Default)]
pub struct Model {
    pub pattern: Pattern,
    pub weathered: usize,
}
fn put(p: &mut Pattern, x: i32, y: i32, z: i32, id: Id) {
    p.tiles.remove(&Pos::new(x, y, z));
    p.blocks.insert(Pos::new(x, y, z), id);
}

/// A wall facing north with windows or the kit's panel spread along it.
fn wall(kit: &Kit, length: i32, height: i32, entry: bool) -> Result<Pattern> {
    let mut wall = Pattern { size: Pos::new(length, height, 1), ..Pattern::default() };
    for x in 0..length {
        for y in 1..height {
            let post = x == 0 || x == length - 1 || y == height - 1;
            put(&mut wall, x, y, 0, if post { kit.trim } else { kit.wall });
        }
    }
    let size = kit.panel_size();
    if size.x > 0 && (size.y > height - 2 || size.x > length - 2) {
        fail!("The wall is too small for this kit's panel. Increase the height or footprint.");
    }
    let glass = block("glass");
    let step = size.x + 1;
    let mut repeat = |start: i32, end: i32| {
        let count = (end - start + 1) / step;
        let first = start + (end - start - count * step + 1) / 2;
        for i in 0..count {
            let left = first + i * step;
            let Some(panel) = &kit.panel else {
                // Glass can land on the last post. Saved buildings have it there too.
                if i % 3 == 1 {
                    put(&mut wall, left, (height / 2).max(1), 0, glass);
                }
                continue;
            };
            let origin = Pos::new(left, 1 + (height - 2 - size.y) / 2, 0);
            for p in Area::sized(Pos::ZERO, size).cells() {
                let at = origin + p;
                wall.blocks.remove(&at);
                wall.tiles.remove(&at);
                if let Some(id) = panel.blocks.get(&p) {
                    wall.blocks.insert(at, *id);
                }
                if let Some(tile) = panel.tiles.get(&p) {
                    wall.tiles.insert(at, tile.clone());
                }
            }
        }
    };
    if entry {
        let door = length / 2;
        repeat(1, door);
        repeat(door + 1, length - 1);
        put(&mut wall, door, 1, 0, block("oak_door[facing=north,half=lower]"));
        put(&mut wall, door, 2, 0, block("oak_door[facing=north,half=upper]"));
    } else {
        repeat(1, length - 1);
    }
    Ok(wall)
}
fn walls(kit: &Kit, shape: Shape, size: Pos, out: &mut Pattern) -> Result {
    let house = shape == Shape::House;
    if size.x < 5 || size.y < 4 || house && size.z < 5 {
        fail!("Use at least 5 blocks across and 4 blocks high.");
    }
    out.size.z = if house { size.z } else { 1 };
    for z in 0..out.size.z {
        (0..size.x).for_each(|x| put(out, x, 0, z, kit.floor));
    }
    for turn in 0..if house { 4 } else { 1 } {
        let length = if turn % 2 == 1 { size.z } else { size.x };
        let mut side = wall(kit, length, size.y, house && turn == 0)?;
        for _ in 0..turn {
            side.transform(Transform::Rotate)?;
        }
        let origin = match turn {
            1 => Pos::new(size.x - 1, 0, 0),
            2 => Pos::new(0, 0, size.z - 1),
            _ => Pos::ZERO,
        };
        for (p, id) in side.blocks {
            put(out, p.x + origin.x, p.y, p.z + origin.z, id);
        }
        out.tiles.extend(side.tiles.into_iter().map(|(p, tile)| (p + origin, tile)));
    }
    Ok(())
}
fn roof(kit: &Kit, shape: Shape, size: Pos, odd: bool, out: &mut Pattern) {
    let Pos { x: width, y: height, z: depth } = size;
    let house = shape == Shape::House;
    let base = if house { height } else { 0 };
    let hip = shape == Shape::Hip || house && odd;
    let steps = ["east", "west", "south", "north"].map(|facing| kit.stair(facing));
    let corners = ["outer_right", "outer_left"].map(|shape| steps.map(|id| id.with("shape", shape)));
    let mut peak = 0;
    for z in 0..depth {
        for x in 0..width {
            let distance = [x, width - 1 - x, z, depth - 1 - z];
            let side = (0..if hip { 4 } else { 2 }).min_by_key(|i| distance[*i]).unwrap_or(0);
            let rise = distance[side];
            peak = peak.max(rise);
            if house && (z == 0 || z == depth - 1) {
                for y in 0..rise {
                    put(out, x, base + y, z, if y == rise - 1 { kit.trim } else { kit.wall });
                }
            }
            let ridge = x * 2 == width - 1 && rise == x || hip && z * 2 == depth - 1 && rise == z;
            let id = if ridge {
                kit.trim
            } else if hip && distance[0].min(distance[1]) == distance[2].min(distance[3]) {
                // Two eaves meet in one outside corner.
                corners[usize::from((x == rise) != (z == rise))][side]
            } else {
                steps[side]
            };
            put(out, x, base + rise, z, id);
        }
    }
    out.size.y = base + peak + 1;
}
fn shell(kit: &Kit, shape: Shape, size: Pos, out: &mut Pattern) {
    let dome = shape == Shape::Dome;
    if shape == Shape::Arch {
        out.size.z = 1;
    }
    let s = size.as_dvec3();
    let inside = |x: i32, y: i32, z: i32| {
        let a = (2.0 * f64::from(x) + 1.0 - s.x) / s.x;
        let b = (f64::from(y) + 0.5) / s.y;
        let c = if dome { (2.0 * f64::from(z) + 1.0 - s.z) / s.z } else { 0.0 };
        a * a + b * b + c * c <= 1.0
    };
    for Pos { x, y, z } in Area::sized(Pos::ZERO, out.size).cells() {
        let surface = !inside(x - 1, y, z)
            || !inside(x + 1, y, z)
            || !inside(x, y + 1, z)
            || dome && (!inside(x, y, z - 1) || !inside(x, y, z + 1));
        if inside(x, y, z) && surface {
            let end = shape == Shape::Vault && (z == 0 || z == size.z - 1);
            put(out, x, y, z, if end { kit.trim } else { kit.wall });
        }
    }
}
fn stairs(kit: &Kit, size: Pos, out: &mut Pattern) {
    out.size.z = size.y;
    let step = kit.stair("south");
    for y in 0..size.y {
        (0..size.x).for_each(|x| put(out, x, y, y, step));
    }
}
fn spiral(kit: &Kit, height: i32, out: &mut Pattern) {
    const RING: [(i32, i32); 8] = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)];
    out.size = Pos::new(3, height, 3);
    let steps = ["east", "south", "west", "north"].map(|facing| kit.stair(facing));
    for y in 0..height {
        let i = y as usize;
        let (landing, riser) = (RING[2 * i % 8], RING[(2 * i + 1) % 8]);
        put(out, 1, y, 1, kit.trim);
        put(out, landing.0, y, landing.1, kit.floor);
        put(out, riser.0, y, riser.1, steps[i % 4]);
    }
}
fn tree(kit: &Kit, size: Pos, seed: u32, out: &mut Pattern) {
    let (x0, z0) = (size.x / 2, size.z / 2);
    let trunk = (size.y * 2 / 3).max(1);
    (0..trunk).for_each(|y| put(out, x0, y, z0, kit.trim));
    let s = size.as_dvec3();
    let crown = Area { lo: Pos::new(0, size.y / 3, 0), hi: size - 1 };
    for p in crown.cells().filter(|p| p.x != x0 || p.z != z0 || p.y >= trunk) {
        let a = (2.0 * f64::from(p.x) + 1.0 - s.x) / s.x;
        let b = f64::from(p.y - trunk) * 3.0 / s.y;
        let c = (2.0 * f64::from(p.z) + 1.0 - s.z) / s.z;
        if a * a + b * b + c * c <= 1.0 - f64::from(noise(p, seed) % 30) * 0.01 {
            put(out, p.x, p.y, p.z, kit.leaves);
        }
    }
}
/// Replace some wall blocks. Every rule looks at the finished clean model, so the
/// order of the blocks does not matter.
fn weather(kit: &Kit, height: i32, seed: u32, model: &mut Pattern) -> usize {
    if kit.amount == 0 || kit.weather == kit.wall {
        return 0;
    }
    let mut chosen = Vec::new();
    for (p, id) in &model.blocks {
        if *id != kit.wall || model.tiles.contains_key(p) || p.y < kit.min_y || p.y > kit.max_y {
            continue;
        }
        let around = DIRS.map(|d| model.blocks.get(&(*p + d)));
        let near = kit.adjacent.is_empty() || around.iter().flatten().any(|id| id.short() == kit.adjacent);
        let exposed = around.iter().filter(|id| id.is_none()).count() as i32;
        if !near || exposed < kit.min_faces {
            continue;
        }
        let chance = if kit.weighted {
            let low = height + (height - p.y).max(0);
            (kit.amount * low * exposed.min(4) / (height * 3)).min(100)
        } else {
            kit.amount
        };
        if ((noise(*p, seed) % 100) as i32) < chance {
            chosen.push(*p);
        }
    }
    for p in &chosen {
        model.blocks.insert(*p, kit.weather);
    }
    chosen.len()
}

/// Build one shape. Its size can differ from the size asked for: a roof adds
/// height, an arch is one block deep.
pub fn generate(kit: &Kit, shape: Shape, size: Pos, seed: u32) -> Result<Model> {
    if size.cmplt(Pos::ONE).any() || size.max_element() > 512 {
        fail!("Invalid saved style rule.");
    }
    let mut pattern = Pattern { size, ..Pattern::default() };
    let out = &mut pattern;
    if shape.has_walls() {
        walls(kit, shape, size, out)?;
    }
    match shape {
        Shape::Facade => {}
        Shape::House | Shape::Gable | Shape::Hip => roof(kit, shape, size, seed & 1 == 1, out),
        Shape::Arch | Shape::Vault | Shape::Dome => shell(kit, shape, size, out),
        Shape::Straight => stairs(kit, size, out),
        Shape::Spiral => spiral(kit, size.y, out),
        Shape::Tree => tree(kit, size, seed, out),
    }
    let weathered = weather(kit, size.y, seed, out);
    Ok(Model { pattern, weathered })
}
/// A gabled or hip roof over a footprint, starting at the eaves.
pub fn roof_option(size: Pos, stairs: Id, trim: Id, hip: bool) -> Result<Pattern> {
    let mut data = Tag::default();
    for (role, name) in ROLES.iter().zip(DEFAULTS) {
        data.set(role, name);
    }
    data.set("Stairs", stairs.name()).set("Trim", trim.name());
    let shape = if hip { Shape::Hip } else { Shape::Gable };
    Ok(generate(&Kit::read(&data)?, shape, size, 0)?.pattern)
}

/// One thing that would not hold in the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub at: Pos,
    pub id: Id,
    /// A sentence without the block and its place.
    pub reason: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    /// How many there are. The list can be shorter.
    pub total: usize,
    pub list: Vec<Finding>,
}
/// Checks an area on its own, with air around it. The caller supplies the build
/// check, which lives in a crate that depends on this one.
pub type Check<'a> = &'a dyn Fn(&World, Area) -> Findings;

/// Check the whole building, not the panel alone. A torch or door in it can depend
/// on the floor or on the next wall.
fn check_walls(now: &Findings, before: &Findings) -> Result {
    if let Some(new) = now.list.iter().find(|f| !before.list.contains(f)) {
        fail!("{} at {}. {}", new.id.title(), coords(new.at, "  "), new.reason);
    }
    if now.total > now.list.len() {
        fail!("Resolve the existing build issues before revising this panel.");
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// `capture` takes the wall panel from the selection.
    Save {
        settings: Settings,
        capture: bool,
    },
    Build {
        kit: usize,
        batch: Batch,
    },
    Revise {
        kit: usize,
        settings: Settings,
        capture: bool,
    },
    /// The selected part stops following the kit.
    Detach {
        kit: usize,
    },
}
pub const SAVE: &str = "Save new kit";
pub const BUILD: &str = "Build variations";
pub const REVISE: &str = "Revise shared kit";
pub const DETACH: &str = "Detach selected part";
pub const BUILD_HELP: &str = "Origin is the minimum corner. Houses add a roof above wall height. Arches and \
    façades use one layer. Spiral stairs use a 3 × 3 footprint. Straight stairs run south one block per rise.";
pub const KIT_HELP: &str = "Capture a one-block-deep panel facing north. Weathering affects wall blocks. Y \
    starts at 0 at the base. Open faces touch air. Next to matches a shared face inside the generated model.";
impl Action {
    /// The button text and the name of the undo step.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Save { .. } => SAVE,
            Self::Build { .. } => BUILD,
            Self::Revise { .. } => REVISE,
            Self::Detach { .. } => DETACH,
        }
    }
}

/// What an action did, for the preview and the status line.
#[derive(Clone, Debug, Default)]
pub struct Review {
    /// The first building, or a sample wall. Empty when there is nothing to show.
    pub sample: Pattern,
    pub summary: String,
    /// Weathered blocks in the sample.
    pub weathered: usize,
}

/// The saved kits of a project.
pub fn kits(w: &World) -> &[Tag] {
    w.extensions.get(KEY).map_or(&[], |root| root.list_of("Kits"))
}
/// Whether the dialog should offer to capture the selection as a panel.
pub fn selection_is_panel(w: &World) -> bool {
    w.selection.is_some_and(|s| s.size().x.min(s.size().z) == 1)
}
/// The project as it would be after an action.
pub fn preview(w: &World, action: &Action, join: bool, check: Check) -> Result<(World, Review)> {
    let mut copy = w.snapshot();
    copy.selection = w.selection;
    let review = run(&mut copy, action, join, check)?;
    Ok((copy, review))
}
/// Do it. Run inside an edit, because an error can come after some blocks changed.
/// `join`: the builder wants fences, panes and walls connected.
pub fn run(w: &mut World, action: &Action, join: bool, check: Check) -> Result<Review> {
    let mut root = w.extensions.get(KEY).cloned().unwrap_or_default();
    let mut kits = root.list_of("Kits").to_vec();
    let review = match action {
        Action::Save { settings, capture } => {
            let mut data = edited(w, Tag::default(), settings, *capture)?;
            check_name(&kits, None, &data)?;
            let kit = Kit::read(&data)?;
            if kits.len() >= 128 {
                fail!("This project already has 128 style kits.");
            }
            data.set("Designs", Tag::list(Vec::new()));
            kits.push(data);
            let summary = if kit.panel.is_none() {
                "Saves the palette with a generated window layout.".to_owned()
            } else {
                let size = dims(kit.panel_size());
                format!("Capture a {size} panel. Empty cells make openings. The original stays independent.")
            };
            let model = sample(&kit)?;
            Review { sample: model.pattern, summary, weathered: model.weathered }
        }
        Action::Build { kit, batch } => build(w, saved(&mut kits, *kit)?, batch, check)?,
        Action::Revise { kit, settings, capture } => {
            let old = saved(&mut kits, *kit)?.clone();
            let data = edited(w, old.clone(), settings, *capture)?;
            check_name(&kits, Some(*kit), &data)?;
            let review = revise(w, &old, &data, join, check)?;
            kits[*kit] = data;
            review
        }
        Action::Detach { kit } => detach(w, saved(&mut kits, *kit)?)?,
    };
    root.set("Kits", Tag::list(kits));
    w.extensions_mut().insert(KEY.to_owned(), root);
    Ok(review)
}
fn saved(kits: &mut [Tag], index: usize) -> Result<&mut Tag> {
    match kits.get_mut(index) {
        Some(kit) => Ok(kit),
        None => fail!("Save a kit first."),
    }
}
/// The kit with new fields. Everything else in it stays.
fn edited(w: &World, mut kit: Tag, settings: &Settings, capture: bool) -> Result<Tag> {
    settings.write(&mut kit);
    if capture {
        capture_panel(&mut kit, w)?;
    }
    Ok(kit)
}
fn check_name(kits: &[Tag], own: Option<usize>, data: &Tag) -> Result {
    let name = data.text("Name");
    if name.is_empty() || utf16_len(name) > 45 {
        fail!("Name the kit using up to 45 characters.");
    }
    let same = |kit: &Tag| fold_name(kit.text("Name")) == fold_name(name);
    if kits.iter().enumerate().any(|(i, kit)| Some(i) != own && same(kit)) {
        fail!("A kit with this name already exists.");
    }
    Ok(())
}
fn sample(kit: &Kit) -> Result<Model> {
    let panel = kit.panel_size();
    generate(kit, Shape::Facade, Pos::new((panel.x + 4).max(11), (panel.y + 3).max(6), 1), 42)
}
fn designs(kit: &mut Tag) -> &mut Vec<Tag> {
    if !matches!(kit.get("Designs"), Some(Tag::List(_))) {
        kit.set("Designs", Tag::list(Vec::new()));
    }
    kit.get_mut("Designs").and_then(Tag::items_mut).expect("a list that was just made")
}

fn build(w: &mut World, record: &mut Tag, batch: &Batch, check: Check) -> Result<Review> {
    let kit = Kit::read(record)?;
    let recipes = batch.recipes()?;
    let mut last = Recipe { shape: batch.shape, size: batch.size, seed: batch.seed }.save("");
    last.set("Vary", i32::from(batch.vary))
        .set("Count", batch.count)
        .set("Columns", batch.columns)
        .set("Gap", batch.gap);
    record.set("Last", last);
    let mut stride = recipes.iter().fold(Pos::ZERO, |s, r| s.max(r.size));
    // Straight stairs run as far south as they rise.
    stride.z = stride.z.max(stride.y);
    stride += batch.gap;
    let columns = batch.columns.min(batch.count);
    let mut names: HashSet<_> = w.parts.iter().map(|p| fold_name(&p.name)).collect();
    let mut serial = designs(record).len() + 1;
    let before = w.count;
    let mut group = Area::EMPTY;
    let mut review = Review::default();
    for (i, recipe) in (0..).zip(&recipes) {
        let to = batch.origin + Pos::new(i % columns * stride.x, 0, i / columns * stride.z);
        let model = generate(&kit, recipe.shape, recipe.size, recipe.seed as u32)?;
        let area = Area::sized(to, model.pattern.size);
        let mut taken: Option<Pos> = None;
        w.visit(area, |p, _| {
            if taken.is_none_or(|first| reading_order(p) < reading_order(first)) {
                taken = Some(p);
            }
        });
        if let Some(p) = taken {
            fail!("Existing block at {}. Move the batch to an empty area.", coords(p, "  "));
        }
        if w.entities.iter().any(|e| entity_inside(e, area)) {
            fail!("The footprint contains an existing entity.");
        }
        let linked = |p: &Part| !p.copies.is_empty() && p.occurrences().any(|b| area.intersects(b));
        if w.parts.iter().any(linked) {
            fail!("A generated footprint would enter a linked part.");
        }
        model.pattern.stamp(w, to, Stamp::default())?;
        if recipe.shape.has_walls() {
            check_walls(&check(w, area), &Findings::default())?;
        }
        let name = loop {
            let name = format!("{} {} {serial}", record.text("Name"), recipe.shape.label());
            serial += 1;
            if names.insert(fold_name(&name)) {
                break name;
            }
        };
        let part = Part::new(&name, area);
        designs(record).push(recipe.save(&part.uid));
        w.parts_mut().push(part);
        group.include(area);
        if i == 0 {
            review.sample = model.pattern;
            review.weathered = model.weathered;
        }
    }
    validate_parts(&w.parts)?;
    w.selection = Some(group);
    review.summary = format!(
        "{}   ·   {}\n{} overall. First variation shown.",
        amount(batch.count as i64, "named part"),
        amount(w.count - before, "block"),
        dims(group.size())
    );
    Ok(review)
}

/// Bring the buildings of a kit up to date and leave hand edits alone.
fn revise(w: &mut World, old: &Tag, data: &Tag, join: bool, check: Check) -> Result<Review> {
    let (kit, old) = (Kit::read(data)?, Kit::read(old)?);
    let mut review = Review::default();
    let (mut edited, mut kept, mut builds, mut skipped) = (0, 0, 0, 0);
    let mut work = 0.0;
    for entry in data.list_of("Designs") {
        let recipe = Recipe::read(entry)?;
        let part = w.parts.iter().find(|p| p.uid == entry.text("Part"));
        let Some((area, basis)) = part.filter(|p| p.copies.is_empty()).map(|p| (p.source, p.basis)) else {
            skipped += 1;
            continue;
        };
        work += area.volume();
        if work > 8_000_000.0 {
            fail!("This kit has too many buildings to revise at once.");
        }
        let make = |kit: &Kit| -> Result<Model> {
            let mut model = generate(kit, recipe.shape, recipe.size, recipe.seed as u32)?;
            if basis & 4 != 0 {
                model.pattern.transform(Transform::MirrorX)?;
            }
            for _ in 0..basis & 3 {
                model.pattern.transform(Transform::Rotate)?;
            }
            Ok(model)
        };
        let was = make(&old)?;
        if was.pattern.size != area.size() {
            skipped += 1;
            continue;
        }
        let next = make(&kit)?;
        if next.pattern.size != was.pattern.size {
            fail!("This update would change a building's footprint.");
        }
        builds += 1;
        let baseline = placed(&was.pattern, area.lo, join)?;
        let proposal = placed(&next.pattern, area.lo, join)?;
        let walls = recipe.shape.has_walls();
        let before = if walls { check(w, area) } else { Findings::default() };
        for p in area.cells() {
            // Empty cells count too, so openings and added blocks stay.
            if same_cell(&baseline, &proposal, p) {
                continue;
            }
            if !same_cell(w, &baseline, p) {
                kept += 1;
                continue;
            }
            let tile = proposal.tile(p).cloned();
            if tile.is_none() && w.tile(p).is_some() {
                w.put(p, Id::AIR)?;
            }
            w.put_with(p, proposal.get(p), tile)?;
            edited += 1;
        }
        if walls {
            check_walls(&check(w, area), &before)?;
        }
        if review.sample.is_empty() {
            review.sample = next.pattern;
            review.weathered = next.weathered;
        }
    }
    if review.sample.is_empty() {
        let model = sample(&kit)?;
        review.sample = model.pattern;
        review.weathered = model.weathered;
    }
    review.summary = format!(
        "{} in {}. {} protected. {} skipped.",
        amount(edited as i64, "block change"),
        amount(builds as i64, "design"),
        amount(kept as i64, "manual edit"),
        amount(skipped as i64, "missing, resized or linked design")
    );
    Ok(review)
}
/// A building in an empty project, joined the way the editor joins pasted blocks.
/// Without that every pane and fence would look like a manual edit.
fn placed(model: &Pattern, at: Pos, join: bool) -> Result<World> {
    let mut w = World::default();
    model.stamp(&mut w, at, Stamp::default())?;
    if join {
        // From the top, so a wall sees the final shape of the wall above it.
        for (p, _) in sorted(&model.blocks).into_iter().rev().filter(|(_, id)| auto_connects(*id)) {
            update_connections_at(&mut w, at + p, &no_site)?;
        }
    }
    Ok(w)
}

fn detach(w: &World, record: &mut Tag) -> Result<Review> {
    Kit::read(record)?;
    let Some(part) = w.selection.and_then(|area| source_part(w, area)).map(|i| &w.parts[i]) else {
        fail!("Select a generated part using the Parts panel.");
    };
    let designs = designs(record);
    let count = designs.len();
    designs.retain(|d| d.text("Part") != part.uid);
    if designs.len() == count {
        fail!("This part is independent of the chosen kit.");
    }
    let summary = format!("Keep all blocks in {} and stop applying shared updates.", part.name);
    Ok(Review { summary, ..Review::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_noise() {
        let data = flate2::read::GzDecoder::new(&include_bytes!("../tests/data/style.json.gz")[..]);
        let cases: Vec<serde_json::Value> = serde_json::from_reader(data).unwrap();
        let vectors = cases.last().unwrap()["noise"].as_array().unwrap();
        assert_eq!(vectors.len(), 12);
        for v in vectors {
            let n = |v: &serde_json::Value| v.as_i64().unwrap();
            let p = Pos::from_array([0, 1, 2].map(|i| n(&v["p"][i]) as i32));
            assert_eq!(i64::from(hash(p)), n(&v["hash"]), "{p}");
            assert_eq!(i64::from(noise(p, n(&v["seed"]) as u32)), n(&v["noise"]), "{p}");
        }
    }
}
