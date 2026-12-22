//! The waterfront: a quay running east with rows of houses climbing south behind
//! it. Everything is made again from the settings, around later changes by hand.

use crate::managed::{self, Cell, EditCell, Owned, Scene, Writes, keep_first};
use crate::walk::{Walk, WalkOptions, trace_route};
use std::collections::BTreeMap;
use std::sync::Arc;
use strata_core::connect::supports_face;
use strata_core::format::Picture;
use strata_core::meta::{self, point, read_point};
use strata_core::{Area, Id, Map, Pos, Result, Set, Survey, Tag, World};
use strata_core::{amount, block, coords, fail, legal, number, survey};

const KEY: &str = "Waterfront";
/// From one house to the next, and from one row to the next.
const PITCH: i32 = 11;
const TERRACE: i32 = 24;
pub const MAX_LANDMARKS: usize = 128;
const MAX_PLOTS: usize = 60;

pub const ROUTES: [&str; 3] = ["Paved", "Tram line", "Canal with crossings"];
pub const PLANTINGS: [&str; 3] = ["Oak and grass", "Tropical", "Spruce"];
pub const ROOFS: [&str; 5] = ["Spruce", "Brick", "Dark prismarine", "Deepslate tile", "Cherry"];
/// The block names behind `ROOFS`, also used by Assist.
pub const ROOF_BLOCKS: [&str; 5] = ["spruce", "brick", "dark_prismarine", "deepslate_tile", "cherry"];
/// What a plot can be. A garden is a plot without a house.
pub const USES: [&str; 4] = ["House", "Shopfront", "Workshop", "Garden"];
const TRAM: i32 = 1;
const CANAL: i32 = 2;
const TROPICAL: i32 = 1;
const SHOP: i32 = 1;
const WORKSHOP: i32 = 2;

/// Differences of one plot. Zero follows the settings of the district.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plot {
    pub build: bool,
    pub floors: i32,
    /// House, shopfront or workshop.
    pub zone: i32,
    pub setback: i32,
    pub limit: i32,
}
impl Default for Plot {
    fn default() -> Self {
        Self { build: true, floors: 0, zone: 0, setback: 0, limit: 0 }
    }
}
impl Plot {
    /// Position in `USES`.
    pub fn usage(&self) -> usize {
        if self.build { self.zone.clamp(0, 2) as usize } else { 3 }
    }
    pub fn set_usage(&mut self, usage: usize) {
        self.build = usage < 3;
        if self.build {
            self.zone = usage as i32;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The west end of the main street. Fixed once the district exists.
    pub origin: Pos,
    pub columns: i32,
    pub rows: i32,
    /// Half of the street without its center line.
    pub half: i32,
    pub raise: i32,
    pub rise: i32,
    pub setback: i32,
    pub floors: i32,
    pub limit: i32,
    /// Positions in `ROOFS`, `ROUTES` and `PLANTINGS`.
    pub roof: i32,
    pub route: i32,
    pub planting: i32,
    pub depth: i32,
    /// The historic gatehouse. Fixed once the district exists.
    pub gate: bool,
    pub landmarks: Vec<Area>,
    /// By `row * 16 + column`.
    pub plots: BTreeMap<i32, Plot>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            origin: Pos::ZERO,
            columns: 10,
            rows: 4,
            half: 2,
            raise: 0,
            rise: 1,
            setback: 2,
            floors: 2,
            limit: 4,
            roof: 0,
            route: 0,
            planting: 0,
            depth: 8,
            gate: true,
            landmarks: Vec::new(),
            plots: BTreeMap::new(),
        }
    }
}
impl Settings {
    /// Tag, smallest and largest value, and the field.
    fn numbers(&mut self) -> [(&'static str, i32, i32, &mut i32); 12] {
        [
            ("Columns", 1, 12, &mut self.columns),
            ("Rows", 1, 5, &mut self.rows),
            ("Half", 1, 5, &mut self.half),
            ("Raise", -4, 8, &mut self.raise),
            ("Rise", 0, 4, &mut self.rise),
            ("Setback", 1, 4, &mut self.setback),
            ("Floors", 1, 4, &mut self.floors),
            ("Limit", 1, 4, &mut self.limit),
            ("Roof", 0, 4, &mut self.roof),
            ("Route", 0, 2, &mut self.route),
            ("Planting", 0, 2, &mut self.planting),
            ("Depth", 1, 16, &mut self.depth),
        ]
    }
    fn check(&self) -> Result {
        let mut s = self.clone();
        let outside = |(_, lo, hi, n): &(_, i32, i32, &mut i32)| **n < *lo || **n > *hi;
        if !legal(self.origin) || s.numbers().iter().any(outside) {
            fail!("Invalid waterfront settings.");
        }
        if self.landmarks.len() > MAX_LANDMARKS || self.plots.len() > MAX_PLOTS {
            fail!("Invalid waterfront record.");
        }
        let within = |n: i32, hi| (0..=hi).contains(&n);
        if !self
            .plots
            .values()
            .all(|p| within(p.floors, 4) && within(p.zone, 2) && within(p.setback, 4) && within(p.limit, 4))
        {
            fail!("Invalid plot level.");
        }
        Ok(())
    }
    pub fn load(t: &Tag) -> Result<Self> {
        if t.int("Version", 0) != 1 || !matches!(t.int("Gate", -1), 0 | 1) {
            fail!("Invalid waterfront settings.");
        }
        let mut s =
            Self { origin: read_point(t.get("Anchor"))?, gate: t.int("Gate", 0) == 1, ..Self::default() };
        for (key, _, _, n) in s.numbers() {
            *n = t.int(key, i32::MIN);
        }
        for b in t.list_of("Landmarks").iter().take(MAX_LANDMARKS + 1) {
            s.landmarks.push(meta::read_area(Some(b))?);
        }
        if t.list_of("Plots").len() > MAX_PLOTS {
            fail!("Invalid waterfront record.");
        }
        for p in t.list_of("Plots") {
            let plot = Plot {
                build: p.int("Build", 0) != 0,
                floors: p.int("Floors", 0),
                zone: p.int("Use", 0),
                setback: p.int("Setback", 0),
                limit: p.int("Limit", 0),
            };
            s.plots.insert(p.int("Index", 0), plot);
        }
        s.check()?;
        Ok(s)
    }
    pub fn save(&self) -> Tag {
        let mut t = Tag::map([
            ("Version", 1.into()),
            ("Anchor", point(self.origin)),
            ("Gate", i32::from(self.gate).into()),
        ]);
        for (key, _, _, n) in self.clone().numbers() {
            t.set(key, *n);
        }
        t.set("Landmarks", Tag::list(self.landmarks.iter().map(|b| meta::area(*b)).collect()));
        let plot = |(i, p): (&i32, &Plot)| {
            Tag::map([
                ("Index", (*i).into()),
                ("Build", i32::from(p.build).into()),
                ("Floors", p.floors.into()),
                ("Use", p.zone.into()),
                ("Setback", p.setback.into()),
                ("Limit", p.limit.into()),
            ])
        };
        t.set("Plots", Tag::list(self.plots.iter().map(plot).collect()));
        t
    }

    /// The key of a plot in `plots`.
    pub fn plot_key(row: i32, column: i32) -> i32 {
        row * 16 + column
    }
    pub fn plot(&self, row: i32, column: i32) -> Plot {
        self.plots.get(&Self::plot_key(row, column)).copied().unwrap_or_default()
    }
    /// Street width in blocks, always odd.
    pub fn street(&self) -> i32 {
        2 * self.half + 1
    }
    pub fn set_street(&mut self, width: i32) -> Result {
        if width % 2 == 0 {
            fail!("Choose an odd street width for the center line.");
        }
        self.half = width / 2;
        Ok(())
    }
    fn grade(&self, row: i32) -> i32 {
        self.raise + row * self.rise
    }
    fn road(&self, row: i32) -> i32 {
        if row == 0 { self.half } else { 2 }
    }
    fn front(&self, row: i32, column: i32) -> i32 {
        match self.plot(row, column).setback {
            0 => self.setback,
            n => n,
        }
    }
    fn levels(&self, row: i32, column: i32) -> i32 {
        match self.plot(row, column).floors {
            0 => self.floors,
            n => n,
        }
    }
    /// The lower half of a front door.
    pub fn entrance(&self, row: i32, column: i32) -> Pos {
        let z = row * TERRACE + self.road(row) + self.front(row, column) + 1;
        self.origin + Pos::new(column * PITCH + 5, self.grade(row) + 1, z)
    }
    /// The way from the street to the highest landing of a house.
    fn access(&self, row: i32, column: i32) -> Access {
        let door = self.entrance(row, column);
        let start = door - Pos::Z * (self.front(row, column) + 1);
        let finish = door + Pos::new(-1, 4 * (self.levels(row, column) - 1), 3);
        Access {
            name: plot_name(row, column),
            start,
            finish,
            area: Area { lo: start + Pos::new(-3, -1, 0), hi: finish + Pos::new(4, 1, 3) },
        }
    }
    pub fn gatehouse(&self) -> Area {
        Area { lo: self.origin + Pos::new(-15, -4, -4), hi: self.origin + Pos::new(-9, 10, 4) }
    }
    fn east(&self) -> i32 {
        self.columns * PITCH + 1
    }
    fn south(&self) -> i32 {
        (self.rows - 1) * TERRACE + 18
    }
    /// Two lanes meet each block of five plots, and one closes the last block.
    fn crossings(&self) -> Vec<i32> {
        (0..self.columns).step_by(5).chain([self.columns]).map(|c| c * PITCH).collect()
    }
}
/// A1 is the west end of the first row.
pub fn plot_name(row: i32, column: i32) -> String {
    format!("{}{}", char::from(b'A' + row.clamp(0, 25) as u8), column + 1)
}

/// The district of a project, as saved.
#[derive(Clone, Debug)]
pub struct District {
    pub settings: Settings,
    pub owned: Arc<Owned>,
}
pub fn saved(w: &World) -> Result<Option<District>> {
    let Some(record) = w.extensions.get(KEY) else { return Ok(None) };
    let settings = Settings::load(record)?;
    Ok(Some(District { settings, owned: Arc::new(managed::restore(record, 0)?.1) }))
}

/// One line of the table: a crossing, a house or a garden.
#[derive(Clone, Debug)]
pub struct Impact {
    pub name: String,
    pub at: Pos,
    /// The ground it stands on. None for a garden.
    pub base: Option<Area>,
    /// Row and column of a plot. None for a crossing.
    pub plot: Option<(i32, i32)>,
    pub base_edits: usize,
    pub obstructed: usize,
    pub access: Walk,
}
impl Impact {
    pub fn exterior(&self) -> String {
        match self.obstructed {
            _ if self.base.is_none() => "Garden".into(),
            0 => "Clear".into(),
            n => format!("{n} blocked"),
        }
    }
    pub fn interior(&self) -> &'static str {
        if self.plot.is_none() || self.base.is_none() {
            "—"
        } else if self.access.length.is_none() {
            "Blocked"
        } else if self.access.uncertain.is_empty() {
            "Reachable"
        } else {
            "Check"
        }
    }
    /// What the traced way looks like, for the line below the table.
    pub fn status(&self) -> String {
        let walk = &self.access;
        let mut text = format!("{} · ", self.name);
        match (self.base, walk.length, walk.path.last()) {
            (None, ..) => text += "Garden",
            (_, Some(length), Some(end)) => {
                text += &format!(
                    "{length} horizontal steps · {} ladder steps · destination {}",
                    walk.vertical,
                    coords(*end, ", ")
                );
                if let Some(p) = walk.obstacle {
                    text += &format!(" · Inspect {}", coords(p, ", "));
                }
                if let Some(p) = walk.uncertain.first() {
                    text += &format!(" · Check partial block at {}", coords(*p, ", "));
                }
            }
            _ => text += &walk.reason,
        }
        text
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub settings: Settings,
    pub owned: Arc<Owned>,
    /// Whether this revises a saved district.
    pub existing: bool,
    pub writes: Writes,
    /// Crossings, then plots row by row.
    pub impacts: Vec<Impact>,
    pub houses: usize,
    pub crossings: usize,
    /// Obstructed entrance and crossing cells.
    pub obstructed: usize,
    pub failed_routes: usize,
    pub preserved: usize,
    pub excavation: usize,
    /// New cells of the graded ground.
    pub grading: usize,
    /// Existing blocks that change, and the lowest one.
    pub conflicts: usize,
    pub first: Option<Pos>,
    pub extent: Area,
    /// One pixel for each column, north at the top.
    pub map: Picture,
}
impl Plan {
    pub fn blocks_access(&self) -> bool {
        self.obstructed + self.failed_routes > 0
    }
    /// The builder must agree before this plan is applied.
    pub fn needs_consent(&self) -> bool {
        self.conflicts > 0 || self.blocks_access()
    }
    pub fn consent_label(&self) -> &'static str {
        if self.blocks_access() {
            "Accept conflicts and blocked access"
        } else {
            "Allow replacements and excavation"
        }
    }
    /// The pixel of `map` that shows a cell.
    pub fn pixel(&self, p: Pos) -> (i32, i32) {
        let q = p - self.settings.origin;
        (q.x + 16, q.z + 10)
    }
    /// The entrance or crossing of a table line, with its earlier place if it moved.
    pub fn place(&self, impact: &Impact, before: Option<&District>) -> String {
        let at = coords(impact.at, ", ");
        let earlier = before.zip(impact.plot).and_then(|(d, (row, column))| {
            let (old, new) = (&d.settings, &self.settings);
            let both = row < old.rows
                && column < old.columns
                && old.plot(row, column).build
                && new.plot(row, column).build;
            both.then(|| old.entrance(row, column)).filter(|p| *p != impact.at)
        });
        earlier.map_or(at.clone(), |old| format!("{} → {at}", coords(old, ", ")))
    }
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{}  ·  {}  ·  {}  ·  {}  ·  {} excavated  ·  {} preserved",
            amount(self.houses as i64, "building"),
            amount(self.crossings as i64, "crossing"),
            amount(self.writes.len() as i64, "edit"),
            amount(self.grading as i64, "new grading cell"),
            number(self.excavation as i64),
            number(self.preserved as i64)
        );
        if let Some(p) = self.first {
            let at = coords(p, ", ");
            let count = amount(self.conflicts as i64, "existing block");
            text += &format!("\n{count} affected, first at {at}. ");
        }
        if self.obstructed > 0 {
            text += &format!("{} obstructed. ", amount(self.obstructed as i64, "entrance or crossing cell"));
        }
        if self.failed_routes > 0 {
            text += &format!(
                "\n{} blocked. Select a row to locate the obstruction.",
                amount(self.failed_routes as i64, "interior route")
            );
        }
        if !self.needs_consent() {
            text += "\nStreet and upper landings checked. Verify doors, water, ladders and rails in game.";
        }
        text
    }
}

#[derive(Clone, Copy)]
enum Layer {
    Earth,
    Street,
    Wall,
    Roof,
    Water,
    Landmark,
    Clash,
}
/// The map of the district from above.
struct Inks {
    origin: Pos,
    width: i32,
    height: i32,
    rgba: Vec<u8>,
}
impl Inks {
    fn new(s: &Settings) -> Self {
        let (width, height) = (s.east() + 18, s.south() + 12);
        let rgba = [0x20, 0x29, 0x32, 255].repeat((width * height) as usize);
        Self { origin: s.origin, width, height, rgba }
    }
    fn paint(&mut self, p: Pos, layer: Layer) {
        const COLORS: [[u8; 3]; 7] = [
            [0x71, 0x91, 0x72],
            [0xa4, 0xad, 0xb1],
            [0xd0, 0xb3, 0x8b],
            [0xbc, 0x81, 0x5c],
            [0x49, 0x87, 0xac],
            [0xb4, 0x9a, 0xdc],
            [0xe5, 0x69, 0x5e],
        ];
        let (x, y) = (p.x - self.origin.x + 16, p.z - self.origin.z + 10);
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            let at = (y * self.width + x) as usize * 4;
            self.rgba[at..at + 3].copy_from_slice(&COLORS[layer as usize]);
        }
    }
}

struct Builder<'a> {
    s: &'a Settings,
    scene: Scene<'a>,
    existing: bool,
    /// Cells that stay as they are.
    locked: Set,
    writes: Writes,
    owned: Owned,
    /// What every cell of the district should hold.
    goals: Map<Id>,
    grading: Set,
    impacts: Vec<Impact>,
    extent: Area,
    inks: Inks,
}

/// Preview the district, or the revision of a saved one.
pub fn plan(
    w: &World,
    survey: Option<&Survey>,
    settings: &Settings,
    before: Option<&District>,
    walk: WalkOptions,
) -> Result<Plan> {
    settings.check()?;
    let mut b = Builder {
        s: settings,
        scene: Scene::new(w, survey),
        existing: before.is_some(),
        locked: Set::default(),
        writes: Writes::default(),
        owned: Owned::default(),
        goals: Map::default(),
        grading: Set::default(),
        impacts: Vec::new(),
        extent: Area::EMPTY,
        inks: Inks::new(settings),
    };
    let none = Owned::default();
    let previous = before.map_or(&none, |d| &*d.owned);
    b.take_back(previous);
    b.streets()?;
    b.quay()?;
    let mut houses = 0;
    for (row, column) in (0..settings.rows).flat_map(|r| (0..settings.columns).map(move |c| (r, c))) {
        if settings.plot(row, column).build {
            b.house(row, column)?;
            houses += 1;
        } else {
            b.garden(row, column)?;
        }
    }
    b.gate()?;
    b.commit();
    if b.owned.len() > 500_000 {
        fail!("Reduce district size or fill depth to stay below 500,000 managed cells.");
    }

    let mut plan = Plan {
        settings: settings.clone(),
        owned: Arc::default(),
        existing: b.existing,
        writes: Writes::default(),
        impacts: Vec::new(),
        houses,
        crossings: settings.crossings().len() * settings.rows as usize,
        obstructed: 0,
        failed_routes: 0,
        preserved: b.locked.len(),
        excavation: 0,
        grading: 0,
        conflicts: 0,
        first: None,
        extent: b.extent,
        map: Picture::default(),
    };
    for (p, cell) in &b.writes {
        let (old, new) = (b.scene.read(*p), b.scene.effective(*p, *cell));
        plan.excavation += usize::from(!old.is_air() && new.is_air());
        plan.grading += usize::from(old.is_air() && !new.is_air() && b.grading.contains(p));
        if !old.is_air() && old != new && !previous.contains_key(p) {
            plan.conflicts += 1;
            keep_first(&mut plan.first, *p);
            b.inks.paint(*p, Layer::Clash);
        }
    }
    b.locked.iter().for_each(|p| b.inks.paint(*p, Layer::Landmark));
    plan.impacts = b.check_access(walk)?;
    plan.obstructed = plan.impacts.iter().map(|i| i.obstructed).sum();
    plan.failed_routes = plan
        .impacts
        .iter()
        .filter(|i| i.plot.is_some() && i.base.is_some() && i.access.length.is_none())
        .count();
    plan.map = Picture { width: b.inks.width as u32, height: b.inks.height as u32, rgba: b.inks.rgba };
    (plan.writes, plan.owned) = (b.writes, Arc::new(b.owned));
    Ok(plan)
}
/// Place the blocks, save the record and select the district.
pub fn apply(w: &mut World, plan: &Plan) -> Result {
    let mut record = plan.settings.save();
    managed::store(&mut record, &plan.owned, &[])?;
    managed::write(w, &plan.writes)?;
    w.extensions_mut().insert(KEY.into(), record);
    w.selection = Some(plan.extent);
    Ok(())
}
/// Keep the blocks and forget the settings.
pub fn detach(w: &mut World) {
    w.extensions_mut().remove(KEY);
}

impl Builder<'_> {
    fn protected(&self, p: Pos) -> bool {
        (self.existing && self.s.gate && self.s.gatehouse().has(p))
            || self.scene.blocked(p)
            || self.s.landmarks.iter().any(|b| b.has(p))
    }
    /// A cell once the previous version is gone.
    fn original(&self, p: Pos) -> Cell {
        self.writes.get(&p).copied().unwrap_or_else(|| self.scene.current(p))
    }
    fn vacant(&self, p: Pos) -> bool {
        self.scene.effective(p, self.original(p)).is_air()
    }
    fn at(&self, x: i32, y: i32, z: i32) -> Pos {
        self.s.origin + Pos::new(x, y, z)
    }
    fn take_back(&mut self, previous: &Owned) {
        for (p, record) in previous {
            if self.protected(*p) || self.scene.current(*p) != record.after {
                self.owned.insert(*p, *record);
                self.locked.insert(*p);
            } else {
                self.writes.insert(*p, record.baseline(self.scene.site(*p)));
            }
        }
    }

    /// Ask for a block. The last request for a cell wins.
    fn put(&mut self, p: Pos, id: Id, layer: Layer) -> Result {
        if !legal(p) {
            fail!("Move this waterfront inside the project limits.");
        }
        self.goals.insert(p, id);
        if !id.is_air() {
            self.inks.paint(p, layer);
            self.extent.add(p);
        }
        Ok(())
    }
    /// A surface block, filled below to the site and with headroom above.
    fn ground(&mut self, p: Pos, id: Id, layer: Layer, pier: bool) -> Result {
        self.put(p, id, layer)?;
        self.grading.insert(p);
        for i in 1..=self.s.depth {
            let below = p - Pos::Y * i;
            if !self.vacant(below) {
                break;
            }
            let fill = match i {
                _ if pier => "stone_bricks",
                3.. => "stone",
                _ if self.s.planting == TROPICAL => "sandstone",
                _ => "dirt",
            };
            self.put(below, block(fill), layer)?;
            self.grading.insert(below);
        }
        for above in (1..=3).map(|i| p + Pos::Y * i) {
            if !self.vacant(above) {
                self.put(above, Id::AIR, Layer::Earth)?;
            }
        }
        Ok(())
    }
    /// Every street, lane and yard, and the list of crossings.
    fn streets(&mut self) -> Result {
        let s = self.s;
        let lanes = s.crossings();
        for (row, x) in (0..s.rows).flat_map(|r| lanes.iter().map(move |x| (r, *x))) {
            let at = self.at(x, s.grade(row), row * TERRACE);
            let reach = Pos::new(1, 0, s.road(row));
            self.impacts.push(Impact {
                name: format!("Crossing {}", self.impacts.len() + 1),
                at,
                base: Some(Area { lo: at - reach, hi: at + reach }),
                plot: None,
                base_edits: 0,
                obstructed: 0,
                access: Walk::default(),
            });
        }
        let [masonry, andesite, water] = ["stone_bricks", "andesite", "water"].map(block);
        let yard = block(if s.planting == TROPICAL { "sandstone" } else { "grass_block" });
        let rail = block("rail[shape=east_west]");
        for z in -s.half - 3..=s.south() {
            let row = ((z + 2) / TERRACE).clamp(0, s.rows - 1);
            let dz = z - row * TERRACE;
            let mut y = s.grade(row);
            if dz > 17 && row + 1 < s.rows {
                y += s.rise.min(dz - 17);
            }
            let (lane, quay, center) = (dz.abs() <= s.road(row), z < -s.half, row == 0 && dz == 0);
            for x in -1..=s.east() {
                let cross = lanes.iter().any(|c| (x - c).abs() <= 1);
                let p = self.at(x, y, z);
                if center && s.route == CANAL && !cross {
                    self.ground(p - Pos::Y, masonry, Layer::Water, true)?;
                    self.put(p, water, Layer::Water)?;
                    continue;
                }
                let (id, layer) = match (quay, lane || cross) {
                    (true, _) => (masonry, Layer::Street),
                    (_, true) => (andesite, Layer::Street),
                    _ => (yard, Layer::Earth),
                };
                self.ground(p, id, layer, quay)?;
                if center && s.route == TRAM {
                    self.put(p + Pos::Y, rail, Layer::Street)?;
                }
            }
        }
        Ok(())
    }
    /// A stone apron and a shallow, lined edge of water.
    fn quay(&mut self) -> Result {
        let s = self.s;
        let (masonry, water) = (block("stone_bricks"), block("water"));
        for (x, z) in (-1..=s.east()).flat_map(|x| [(x, -s.half - 5), (x, -s.half - 4)]) {
            let p = self.at(x, s.raise - 2, z);
            self.ground(p, masonry, Layer::Water, true)?;
            let wet = z == -s.half - 4 && (0..s.east()).contains(&x);
            let (id, layer) = if wet { (water, Layer::Water) } else { (masonry, Layer::Street) };
            self.put(p + Pos::Y, id, layer)?;
        }
        Ok(())
    }
    fn garden(&mut self, row: i32, column: i32) -> Result {
        let tree = self.s.entrance(row, column) + Pos::new(0, -1, 3);
        let wood = ["oak", "jungle", "spruce"][self.s.planting as usize];
        let trunk = block(&format!("{wood}_log"));
        let leaves = block(&format!("{wood}_leaves[persistent=true]"));
        for y in 1..=4 {
            self.put(tree + Pos::Y * y, trunk, Layer::Earth)?;
        }
        for p in Area::new(Pos::new(-2, 3, -2), Pos::new(2, 5, 2)).cells() {
            let spread = p.x.abs() + p.z.abs();
            if spread + p.y <= 7 && (spread > 0 || p.y == 5) {
                self.put(tree + p, leaves, Layer::Earth)?;
            }
        }
        self.impacts.push(Impact {
            name: format!("{} · Court", plot_name(row, column)),
            at: tree,
            base: None,
            plot: Some((row, column)),
            base_edits: 0,
            obstructed: 0,
            access: Walk::default(),
        });
        Ok(())
    }
    fn house(&mut self, row: i32, column: i32) -> Result {
        let s = self.s;
        let plot = s.plot(row, column);
        let mut name = plot_name(row, column);
        let levels = s.levels(row, column);
        let limit = if plot.limit > 0 { plot.limit.min(s.limit) } else { s.limit };
        if levels > limit {
            fail!("Plot {name} exceeds the {limit}-floor limit.");
        }
        match plot.zone {
            SHOP => name += " · Shop",
            WORKSHOP => name += " · Works",
            _ => {}
        }
        let door = s.entrance(row, column);
        let base = door - Pos::Y;
        self.impacts.push(Impact {
            name,
            at: door,
            base: Some(Area { lo: base + Pos::new(-3, -s.depth, 0), hi: base + Pos::new(3, 0, 6) }),
            plot: Some((row, column)),
            base_edits: 0,
            obstructed: 0,
            access: Walk::default(),
        });

        let top = levels * 4;
        let shop = plot.zone == SHOP;
        let facade = block(if plot.zone == WORKSHOP {
            "bricks"
        } else {
            ["smooth_sandstone", "calcite", "packed_mud", "white_terracotta"][((row + column) % 4) as usize]
        });
        let [masonry, planks, log, glass, ladder, lower, upper] = [
            "stone_bricks",
            "spruce_planks",
            "spruce_log",
            "glass",
            "ladder[facing=east]",
            "spruce_door[facing=north,half=lower]",
            "spruce_door[facing=north,half=upper]",
        ]
        .map(block);
        let roof = ROOF_BLOCKS[s.roof as usize];
        let [west, ridge, east] =
            ["_stairs[facing=east]", "_slab", "_stairs[facing=west]"].map(|r| block(&format!("{roof}{r}")));
        for step in 1..=s.front(row, column) {
            self.put(base - Pos::Z * step, block("smooth_stone"), Layer::Street)?;
        }
        if shop {
            for x in -2..=2 {
                let wool = block(if x % 2 == 0 { "red_wool" } else { "white_wool" });
                self.put(base + Pos::new(x, 3, -1), wool, Layer::Wall)?;
            }
        }
        for (x, z) in (-3..=3).flat_map(|x| (0..=6).map(move |z| (x, z))) {
            let floor = base + Pos::new(x, 0, z);
            self.put(floor, masonry, Layer::Wall)?;
            for below in (1..=s.depth).map(|i| floor - Pos::Y * i) {
                if !self.grading.contains(&below) {
                    break;
                }
                self.put(below, masonry, Layer::Wall)?;
            }
            let peak = top + 3 - x.abs();
            let (end, side) = (z == 0 || z == 6, x.abs() == 3);
            for h in 1..=peak {
                let window = h <= top && h % 4 >= 2 && if end { x.abs() == 2 } else { z == 2 || z == 4 };
                let id = match (x, z) {
                    // The ladder stands in an opening through every floor.
                    (-2, 3) if h <= top => ladder,
                    (0, 0) if h <= 2 => [lower, upper][h as usize - 1],
                    (-2..=2, 0) if shop && h <= 2 => glass,
                    _ if h % 4 == 0 && h <= top => planks,
                    _ if end && side => log,
                    _ if window && (end || side) => glass,
                    _ if end || side => facade,
                    _ => Id::AIR,
                };
                self.put(floor + Pos::Y * h, id, Layer::Wall)?;
            }
            let id = [west, ridge, east][(x.signum() + 1) as usize];
            self.put(floor + Pos::Y * (peak + 1), id, Layer::Roof)?;
        }
        Ok(())
    }
    /// The gatehouse keeps its threshold. A short ramp takes up the change of the quay.
    fn gate(&mut self) -> Result {
        let s = self.s;
        if !s.gate {
            return Ok(());
        }
        let [masonry, glass, deepslate] = ["stone_bricks", "glass", "polished_deepslate"].map(block);
        for (x, z) in (-8..0).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            let y = (f64::from((x + 9) * s.raise) / 9.0).round() as i32;
            self.ground(self.at(x, y, z), masonry, Layer::Street, true)?;
        }
        self.extent.include(s.gatehouse());
        if self.existing {
            return Ok(());
        }
        for (x, z) in (-15..=-9).flat_map(|x| (-4..=4).map(move |z: i32| (x, z))) {
            self.put(self.at(x, 0, z), masonry, Layer::Landmark)?;
            for h in 1..=8 {
                let tower = z.abs() >= 2;
                let id = match h {
                    8 if x % 2 == 0 && z % 2 == 0 => Id::AIR,
                    8 => deepslate,
                    3 if z.abs() == 3 => glass,
                    _ if h >= 5 || tower => masonry,
                    _ => Id::AIR,
                };
                self.put(self.at(x, h, z), id, Layer::Landmark)?;
            }
        }
        Ok(())
    }

    /// Compare with the site before the last version, so a revision puts old
    /// surfaces back without touching later changes by hand.
    fn commit(&mut self) {
        for (p, id) in std::mem::take(&mut self.goals) {
            if self.locked.contains(&p) || self.protected(p) {
                self.locked.insert(p);
                continue;
            }
            let before = self.original(p);
            if self.scene.effective(p, before) == id {
                continue;
            }
            let after = self.scene.placed(p, before, id);
            self.owned.insert(p, EditCell { before, after });
            if self.scene.current(p) == after {
                self.writes.remove(&p);
            } else {
                self.writes.insert(p, after);
            }
        }
    }
    /// Try every crossing, entrance and way up to the highest floor.
    fn check_access(&mut self, options: WalkOptions) -> Result<Vec<Impact>> {
        let rail = block("rail[shape=east_west]");
        let mut impacts = std::mem::take(&mut self.impacts);
        let mut blocked = Vec::new();
        let result = |p: Pos| {
            self.writes.get(&p).map_or_else(|| self.scene.read(p), |cell| self.scene.effective(p, *cell))
        };
        let obstacle = |floor: Pos| {
            if !supports_face(result(floor), Pos::Y) {
                return Some(floor);
            }
            (1..=2).map(|i| floor + Pos::Y * i).find(|p| {
                let id = result(*p);
                !id.is_air() && !(p.y == floor.y + 1 && id == rail)
            })
        };
        for impact in &mut impacts {
            let Some(base) = impact.base else { continue };
            impact.base_edits = base.cells().filter(|p| self.writes.contains_key(p)).count();
            // The way outside is separate from the way through the door.
            let outside: Vec<Pos> = match impact.plot {
                None => base.cells().collect(),
                Some((row, column)) => {
                    (1..=self.s.front(row, column) + 1).rev().map(|i| impact.at - Pos::new(0, 1, i)).collect()
                }
            };
            let mut first = None;
            for floor in outside {
                if let Some(p) = obstacle(floor) {
                    first.get_or_insert(p);
                    impact.obstructed += 1;
                    blocked.push(floor);
                }
            }
            if let Some((row, column)) = impact.plot {
                let way = self.s.access(row, column);
                impact.access = trace_route(result, way.area, way.start, way.finish, options)?;
                if impact.access.length.is_none() {
                    blocked.extend(impact.access.obstacle);
                }
            } else {
                let (start, finish) = (base.lo + Pos::new(1, 1, 0), base.hi + Pos::new(-1, 1, 0));
                impact.access = trace_route(result, base, start, finish, options)?;
                impact.access.obstacle = impact.access.obstacle.or(first);
            }
        }
        blocked.into_iter().for_each(|p| self.inks.paint(p, Layer::Clash));
        Ok(impacts)
    }
}

/// The way through one house, for Assist and the route tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    pub name: String,
    pub start: Pos,
    pub finish: Pos,
    pub area: Area,
}
/// The ways through every house of the settings.
pub fn accesses(s: &Settings) -> Vec<Access> {
    let plots = (0..s.rows).flat_map(|r| (0..s.columns).map(move |c| (r, c)));
    plots.filter(|(r, c)| s.plot(*r, *c).build).map(|(r, c)| s.access(r, c)).collect()
}
/// A change asked for in words. None keeps the current value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Revision {
    pub raise: Option<i32>,
    pub street: Option<i32>,
    pub floors: Option<i32>,
    /// One of `ROOF_BLOCKS`.
    pub roof: Option<String>,
}
/// Revise the saved district inside an edit that is already open. Refuses when
/// an entrance or a way up would be blocked.
pub fn revise(w: &mut World, change: &Revision) -> Result<Plan> {
    let Some(before) = saved(w)? else { fail!("Open an existing Waterfront district to revise it.") };
    let mut s = before.settings.clone();
    s.raise = change.raise.unwrap_or(s.raise);
    s.floors = change.floors.unwrap_or(s.floors);
    if let Some(width) = change.street {
        if width % 2 == 0 {
            fail!("Choose an odd street width.");
        }
        s.half = width / 2;
    }
    if let Some(name) = &change.roof {
        s.roof = ROOF_BLOCKS.iter().position(|r| r == name).map_or(-1, |i| i as i32);
    }
    let survey = survey::survey(w)?;
    let plan = plan(w, survey.as_deref(), &s, Some(&before), WalkOptions::default())?;
    if plan.blocks_access() {
        fail!("This proposal blocks access. Review the affected entrances in Build → Waterfront district.");
    }
    apply(w, &plan)?;
    Ok(plan)
}
