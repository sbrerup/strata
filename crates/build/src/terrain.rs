//! Hills, water and planting inside a selected volume. Plain blocks, with nothing to reopen later.

use crate::managed::{self, Cell, Scene, Writes};
use strata_core::connect::supports_face;
use strata_core::format::Picture;
use strata_core::{Area, DIRS, Id, Pos, Result, Survey, World, amount, block, coords, dims, fail, number};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Operation {
    #[default]
    Hill,
    Valley,
    Smooth,
    Flatten,
    Terrace,
    River,
    Coast,
    Layers,
    Plant,
}
impl Operation {
    pub const ALL: [Self; 9] = [
        Self::Hill,
        Self::Valley,
        Self::Smooth,
        Self::Flatten,
        Self::Terrace,
        Self::River,
        Self::Coast,
        Self::Layers,
        Self::Plant,
    ];
    pub fn label(self) -> &'static str {
        [
            "Sculpt hill",
            "Carve valley",
            "Smooth heights",
            "Flatten",
            "Terrace",
            "River",
            "Coastline",
            "Geological layers",
            "Plant only",
        ][self as usize]
    }
    fn sculpts(self) -> bool {
        matches!(self, Self::Hill | Self::Valley)
    }
    fn floods(self) -> bool {
        matches!(self, Self::River | Self::Coast)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Biome {
    #[default]
    Grassland,
    Desert,
    Taiga,
}
impl Biome {
    pub const ALL: [Self; 3] = [Self::Grassland, Self::Desert, Self::Taiga];
    pub fn label(self) -> &'static str {
        ["Grassland", "Desert", "Taiga"][self as usize]
    }
    /// The surface, the soil under it and the rock below.
    fn ground(self) -> [Id; 3] {
        match self {
            Self::Grassland => ["grass_block", "dirt", "stone"],
            Self::Desert => ["sand", "sandstone", "terracotta"],
            Self::Taiga => ["podzol", "dirt", "andesite"],
        }
        .map(block)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub operation: Operation,
    pub biome: Biome,
    /// Height or depth, 1 to 128.
    pub amount: i32,
    /// Y of the flat ground, the terraces or the water.
    pub level: i32,
    /// 0 to 32.
    pub soil: i32,
    /// 1 to 99999.
    pub seed: i32,
    /// Percent of a six-block grid to plant.
    pub planting: i32,
    /// Percent of the selection, 5 to 200.
    pub width: i32,
    /// The middle of the hill, valley or bank.
    pub x: i32,
    pub z: i32,
    /// Water runs from west to east instead of from north to south.
    pub east: bool,
}
/// Which settings the chosen operation uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub level: bool,
    pub amount: bool,
    pub x: bool,
    pub z: bool,
    pub width: bool,
    pub east: bool,
    pub soil: bool,
    pub seed: bool,
}
impl Settings {
    pub fn new(area: Area, plane: i32) -> Self {
        Self {
            operation: Operation::Hill,
            biome: Biome::Grassland,
            amount: 4,
            level: plane.max(area.lo.y).min(area.hi.y),
            soil: 2,
            seed: 1,
            planting: 0,
            width: 80,
            x: (area.lo.x + area.hi.x) / 2,
            z: (area.lo.z + area.hi.z) / 2,
            east: false,
        }
    }
    /// Change the operation. Planting on its own starts with half of the grid.
    pub fn operate(&mut self, operation: Operation) {
        self.operation = operation;
        if operation == Operation::Plant && self.planting == 0 {
            self.planting = 50;
        }
    }
    pub fn shown(&self) -> Shown {
        let o = self.operation;
        let (sculpts, water) = (o.sculpts(), o.floods());
        let (levels, smooth) = (o == Operation::Terrace, o == Operation::Smooth);
        Shown {
            level: water || levels || o == Operation::Flatten,
            amount: sculpts || water || levels || smooth,
            x: sculpts || (water && !self.east),
            z: sculpts || (water && self.east),
            width: sculpts || water,
            east: water,
            soil: o != Operation::Plant,
            seed: water || self.planting > 0,
        }
    }
    pub fn description(&self) -> String {
        let biome = [
            "Grass, dirt and stone. Oak groves.",
            "Sand, sandstone and terracotta. Cacti on sand.",
            "Podzol, dirt and andesite. Spruce on soil.",
        ][self.biome as usize];
        let operation = match self.operation {
            Operation::Smooth => "Smoothing radius uses Height up to 5.",
            Operation::Terrace => "Terraces follow Level Y and the selected height.",
            o if o.floods() => "Click to set the bank or river center. Verify flow in game.",
            o if o.sculpts() => "Click the map to move the center.",
            _ => "Planting samples a six-block grid.",
        };
        format!("{biome} {operation}")
    }
    /// The settings with every number inside its range.
    fn within(&self, area: Area) -> Self {
        Self {
            amount: self.amount.clamp(1, 128),
            level: self.level.clamp(area.lo.y, area.hi.y),
            soil: self.soil.clamp(0, 32),
            width: self.width.clamp(5, 200),
            x: self.x.clamp(area.lo.x, area.hi.x),
            z: self.z.clamp(area.lo.z, area.hi.z),
            ..self.clone()
        }
    }
    /// Whether a click on the map moves the center.
    pub fn picks(&self) -> bool {
        self.operation.sculpts() || self.operation.floods()
    }
    /// Move the center to a pixel of the map.
    pub fn pick(&mut self, area: Area, x: u32, z: u32) {
        if self.picks() {
            let size = area.size();
            self.x = area.lo.x + (x as i32).clamp(0, size.x - 1);
            self.z = area.lo.z + (z as i32).clamp(0, size.z - 1);
        }
    }
}
/// The size and place of the volume, and what counts as terrain.
pub fn introduction(area: Area) -> String {
    format!(
        "{}  ·  {}  to  {}\nStone, earth and similar materials count as terrain, including built walls. \
         Columns with other materials, protected cells or block data stay intact.",
        dims(area.size()),
        coords(area.lo, ", "),
        coords(area.hi, ", ")
    )
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub area: Area,
    /// One pixel for each column, north at the top.
    pub map: Picture,
    pub writes: Writes,
    pub added: usize,
    pub excavated: usize,
    pub replaced: usize,
    /// Columns left alone.
    pub skipped: usize,
    pub plants: usize,
    /// Water columns that can run out.
    pub open_edges: usize,
    /// The lowest block that is cut or replaced.
    pub first: Option<Pos>,
}
impl Plan {
    /// The builder must agree before this plan is applied.
    pub fn needs_consent(&self) -> bool {
        self.excavated + self.replaced + self.open_edges > 0
    }
    pub fn consent_label(&self) -> &'static str {
        if self.open_edges > 0 {
            "Accept affected blocks and open water"
        } else {
            "Allow replacements and excavation"
        }
    }
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} added  ·  {} excavated  ·  {} replaced  ·  {}  ·  {} skipped",
            number(self.added as i64),
            number(self.excavated as i64),
            number(self.replaced as i64),
            amount(self.plants as i64, "plant"),
            amount(self.skipped as i64, "column")
        );
        if let Some(p) = self.first {
            text += &format!("\nFirst affected block at {}. ", coords(p, ", "));
        }
        if self.open_edges > 0 {
            text += &format!("{} may spill.", amount(self.open_edges as i64, "open water edge"));
        }
        if self.writes.is_empty() {
            text += " No changes in this selection.";
        }
        text
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Air,
    Earth,
    Water,
    Other,
}
fn kind(id: Id) -> Kind {
    match id.base().strip_prefix("minecraft:").unwrap_or("") {
        _ if id.is_air() => Kind::Air,
        "water" => Kind::Water,
        "dirt"
        | "coarse_dirt"
        | "rooted_dirt"
        | "podzol"
        | "grass_block"
        | "mycelium"
        | "mud"
        | "clay"
        | "gravel"
        | "stone"
        | "deepslate"
        | "sand"
        | "sandstone"
        | "red_sand"
        | "red_sandstone"
        | "granite"
        | "diorite"
        | "andesite"
        | "calcite"
        | "tuff"
        | "terracotta"
        | "snow_block"
        | "moss_block"
        | "muddy_mangrove_roots"
        | "packed_mud" => Kind::Earth,
        name if name.ends_with("_terracotta") => Kind::Earth,
        _ => Kind::Other,
    }
}

/// Every cell of the selection in plain arrays, because a plan can touch millions of them.
struct Field<'a> {
    scene: Scene<'a>,
    area: Area,
    size: Pos,
    before: Vec<Id>,
    after: Vec<Id>,
    /// By column: left alone, first ground from above, and ground after shaping.
    blocked: Vec<bool>,
    height: Vec<i32>,
    finish: Vec<i32>,
    map: Vec<u32>,
}
impl Field<'_> {
    fn column(&self, x: i32, z: i32) -> usize {
        ((z - self.area.lo.z) * self.size.x + x - self.area.lo.x) as usize
    }
    fn index(&self, p: Pos) -> Option<usize> {
        self.area.has(p).then(|| self.area.index(p))
    }
    /// The block after the plan, also outside the selection.
    fn result(&self, p: Pos) -> Id {
        self.index(p).map_or_else(|| self.scene.read(p), |i| self.after[i])
    }
}

/// Work out new terrain without changing the project.
pub fn plan(w: &World, survey: Option<&Survey>, area: Area, s: &Settings) -> Result<Plan> {
    let size = area.size();
    if !area.valid() || size.x > 1024 || size.z > 1024 || area.volume() > 4_000_000.0 {
        fail!("Choose a region up to 1,024 blocks per side and four million cells.");
    }
    let s = &s.within(area);
    let mut field = read(w, survey, area);
    let water = shape(&mut field, s);
    let plants = plant(&mut field, s);
    let open_edges = open_edges(&mut field, s, &water);

    let mut plan = Plan {
        area,
        map: Picture::default(),
        writes: Writes::default(),
        added: 0,
        excavated: 0,
        replaced: 0,
        skipped: field.blocked.iter().filter(|b| **b).count(),
        plants,
        open_edges,
        first: None,
    };
    for (i, p) in area.cells().enumerate() {
        let (old, id) = (field.before[i], field.after[i]);
        if old == id {
            continue;
        }
        let clear = field.scene.clears(p) || (id.is_air() && !field.scene.site(p).is_air());
        plan.writes.insert(p, Cell { block: id, clear });
        if old.is_air() {
            plan.added += 1;
            continue;
        }
        *if id.is_air() { &mut plan.excavated } else { &mut plan.replaced } += 1;
        plan.first.get_or_insert(p);
    }
    plan.map = Picture {
        width: size.x as u32,
        height: size.z as u32,
        rgba: field.map.iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255]).collect(),
    };
    Ok(plan)
}
pub fn apply(w: &mut World, plan: &Plan) -> Result {
    managed::write(w, &plan.writes)
}

fn read<'a>(w: &'a World, survey: Option<&'a Survey>, area: Area) -> Field<'a> {
    let size = area.size();
    let columns = (size.x * size.z) as usize;
    let mut f = Field {
        scene: Scene::new(w, survey),
        area,
        size,
        before: vec![Id::AIR; area.volume() as usize],
        after: Vec::new(),
        blocked: vec![false; columns],
        height: vec![area.lo.y - 1; columns],
        finish: Vec::new(),
        map: vec![0; columns],
    };
    if let Some(s) = survey {
        s.terrain.visit(area, |p, id| {
            if !f.scene.clears(p) {
                f.before[area.index(p)] = id;
            }
        });
        for zone in s.protected.iter().map(|b| b.intersection(area)).filter(Area::valid) {
            for p in Area::new(zone.lo, Pos::new(zone.hi.x, zone.lo.y, zone.hi.z)).cells() {
                let i = f.column(p.x, p.z);
                f.blocked[i] = true;
            }
        }
    }
    w.visit(area, |p, id| f.before[area.index(p)] = id);
    for world in [Some(w), survey.map(|s| &s.terrain)].into_iter().flatten() {
        for (key, chunk) in &world.chunks {
            for i in chunk.tiles.keys() {
                let p = *key * 16 + strata_core::local(usize::from(*i));
                if area.has(p) {
                    let i = f.column(p.x, p.z);
                    f.blocked[i] = true;
                }
            }
        }
    }
    // A structure keeps its whole column. Heights come from the untouched
    // selection, so smoothing does not favor the side it starts on.
    let mut kinds = vec![None; 1 << 16];
    for (i, p) in area.cells().enumerate() {
        let id = f.before[i];
        let column = f.column(p.x, p.z);
        match *kinds[id.0 as usize].get_or_insert_with(|| kind(id)) {
            Kind::Earth => f.height[column] = p.y,
            Kind::Other => f.blocked[column] = true,
            Kind::Air | Kind::Water => {}
        }
    }
    f.after = f.before.clone();
    f.finish = vec![area.lo.y - 1; columns];
    f
}

/// Not quite a full turn. The same seed must give the same river as before.
#[allow(clippy::approx_constant)]
const TURN: f64 = 6.283185;
/// Give every free column its new height. Returns the columns that hold water.
fn shape(f: &mut Field, s: &Settings) -> Vec<bool> {
    use Operation::*;
    let (area, size, mode) = (f.area, f.size, s.operation);
    let [top, soil, rock] = s.biome.ground();
    let [water, gravel, sand] = ["water", "gravel", "sand"].map(block);
    let reach = |blocks: i32| (f64::from(blocks * s.width) * 0.005).max(1.0);
    let (wide, deep) = (reach(size.x), reach(size.z));
    let amount = s.amount;
    let layer = (size.x * size.z) as usize;
    let mut flooded = vec![false; layer];
    for i in 0..layer {
        let (x, z) = (area.lo.x + i as i32 % size.x, area.lo.z + i as i32 / size.x);
        if f.blocked[i] {
            f.map[i] = 0x945553;
            continue;
        }
        let old = f.height[i];
        let (dx, dz) = (f64::from(x - s.x) / wide, f64::from(z - s.z) / deep);
        let falloff = (1.0 - (dx * dx + dz * dz)).max(0.0);
        let bump = || (f64::from(amount) * falloff * falloff).round() as i32;
        let mut wet = false;
        let h = match mode {
            Hill => old + bump(),
            Valley => old - bump(),
            Smooth => smoothed(f, x, z, amount.min(5)),
            Flatten => s.level,
            Terrace if old >= area.lo.y => {
                s.level + (f64::from(old - s.level) / f64::from(amount)).floor() as i32 * amount
            }
            River | Coast => {
                let (across, along) = if s.east {
                    (dz, f64::from(x - area.lo.x) / f64::from(size.x))
                } else {
                    (dx, f64::from(z - area.lo.z) / f64::from(size.z))
                };
                let meander = 0.28 * (TURN * along + 0.07 * f64::from(s.seed)).sin();
                let across =
                    if mode == River { (across - meander).abs() * 3.0 - 1.0 } else { across + meander };
                wet = across < 0.0;
                if wet {
                    s.level - ((f64::from(amount) * (-across).min(1.0)).round() as i32).max(1)
                } else {
                    s.level.max(old)
                }
            }
            Terrace | Layers | Plant => old,
        }
        .clamp(area.lo.y - 1, area.hi.y);
        f.finish[i] = h;
        if mode != Plant && (h != old || matches!(mode, Layers | Flatten | River | Coast)) {
            for y in area.lo.y..=area.hi.y {
                let at = i + (y - area.lo.y) as usize * layer;
                let now = f.before[at];
                if y > h {
                    if wet && y <= s.level {
                        f.after[at] = water;
                        flooded[i] = true;
                    } else if y <= old || kind(now) == Kind::Water {
                        f.after[at] = Id::AIR;
                    }
                } else if y > old || h - y <= s.soil || matches!(mode, Layers | Flatten) || now.is_air() {
                    let mut id = match h - y {
                        0 if wet => gravel,
                        0 => top,
                        n if n <= s.soil => soil,
                        _ => rock,
                    };
                    // Sand and gravel must not fall out of the bottom of the selection.
                    if y == area.lo.y && (id == sand || id == gravel) {
                        let below = kind(f.scene.read(Pos::new(x, y - 1, z)));
                        if matches!(below, Kind::Air | Kind::Water) {
                            id = soil;
                        }
                    }
                    f.after[at] = id;
                }
            }
        }
        let tint = 30 + (70.0 * f64::from(h - area.lo.y + 1) / f64::from(size.y)) as u32;
        let rgb = |r, g, b| (tint + r) << 16 | (tint + g) << 8 | (tint + b);
        f.map[i] = match s.biome {
            _ if wet => 0x427fa5,
            _ if h < area.lo.y => 0x212c39,
            Biome::Desert => rgb(120, 90, 30),
            _ => rgb(14, 80, 42),
        };
    }
    flooded
}
/// The mean height of the free columns around one.
fn smoothed(f: &Field, x: i32, z: i32, r: i32) -> i32 {
    let (lo, hi) = (f.area.lo, f.area.hi);
    let (mut sum, mut n) = (0, 0);
    for b in lo.z.max(z - r)..=hi.z.min(z + r) {
        for a in lo.x.max(x - r)..=hi.x.min(x + r) {
            let i = f.column(a, b);
            if !f.blocked[i] {
                sum += f.height[i] - lo.y;
                n += 1;
            }
        }
    }
    lo.y + (f64::from(sum) / f64::from(n)).round() as i32
}

/// Percent, the same for a place and seed in every version of the program.
fn chance(x: i32, z: i32, seed: i32) -> i32 {
    let mut n = (x as u32).wrapping_mul(73856093)
        ^ (seed as u32).wrapping_mul(19349663)
        ^ (z as u32).wrapping_mul(83492791);
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb352d);
    n ^= n >> 15;
    (n % 100) as i32
}
/// Trees or cacti on a fixed grid, so a new seed only moves plants.
fn plant(f: &mut Field, s: &Settings) -> usize {
    let (area, desert) = (f.area, s.biome == Biome::Desert);
    let [sand, dirt, grass, podzol] = ["sand", "dirt", "grass_block", "podzol"].map(block);
    let (trunk, leaves) = match s.biome {
        Biome::Grassland => ("oak_log", "oak_leaves[persistent=true]"),
        Biome::Desert => ("cactus", "air"),
        Biome::Taiga => ("spruce_log", "spruce_leaves[persistent=true]"),
    };
    let (trunk, leaves) = (block(trunk), block(leaves));
    let mut shape: Vec<(Pos, Id)> = (1..=if desert { 3 } else { 4 }).map(|y| (Pos::Y * y, trunk)).collect();
    if !desert {
        let crown = Area::new(Pos::new(-2, 2, -2), Pos::new(2, 5, 2)).cells().filter(|p| {
            let spread = p.x.abs() + p.z.abs();
            spread <= (5 - p.y + i32::from(s.biome == Biome::Grassland)).min(3) && (spread > 0 || p.y == 5)
        });
        shape.extend(crown.map(|p| (p, leaves)));
    }
    let mut plants = 0;
    let spots = |lo: i32, hi: i32| (lo + 2..=hi - 2).step_by(6);
    for (x, z) in spots(area.lo.z, area.hi.z).flat_map(|z| spots(area.lo.x, area.hi.x).map(move |x| (x, z))) {
        if chance(x, z, s.seed) >= s.planting {
            continue;
        }
        let i = f.column(x, z);
        let h = f.finish[i];
        if f.blocked[i] || h < area.lo.y || h + if desert { 3 } else { 5 } > area.hi.y {
            continue;
        }
        let ground = Pos::new(x, h, z);
        let base = f.result(ground);
        let fertile = if desert { base == sand } else { [dirt, grass, podzol].contains(&base) };
        if !fertile {
            continue;
        }
        let free = |p: Pos| {
            let open = f.result(p).is_air() && !f.blocked[f.column(p.x, p.z)];
            open && (!desert || [0, 1, 4, 5].iter().all(|i| f.result(p + DIRS[*i]).is_air()))
        };
        if !shape.iter().all(|(p, _)| free(ground + *p)) {
            continue;
        }
        for (p, id) in &shape {
            let p = ground + *p;
            let column = f.column(p.x, p.z);
            f.after[area.index(p)] = *id;
            f.map[column] = 0x264f39;
        }
        plants += 1;
    }
    plants
}

/// Count the water columns that nothing holds in.
fn open_edges(f: &mut Field, s: &Settings, flooded: &[bool]) -> usize {
    let mut open = 0;
    for i in (0..flooded.len()).filter(|i| flooded[*i]) {
        let (x, z) = (f.area.lo.x + i as i32 % f.size.x, f.area.lo.z + i as i32 / f.size.x);
        let spills = |p: Pos| {
            [0, 1, 4, 5, 3].into_iter().any(|side| {
                let id = f.result(p + DIRS[side]);
                kind(id) != Kind::Water && !supports_face(id, -DIRS[side])
            })
        };
        if (f.finish[i] + 1..=s.level).any(|y| spills(Pos::new(x, y, z))) {
            f.map[i] = 0xefb466;
            open += 1;
        }
    }
    open
}
