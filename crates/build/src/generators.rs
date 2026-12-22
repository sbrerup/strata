//! Whole structures from a few words: a house, a castle, a market. Claude and the
//! command line use these. The result is ordinary blocks and named parts, so
//! everything can be edited afterwards.

use crate::style::roof_option;
use std::ops::Range;
use strata_core::block::registry;
use strata_core::connect::supports_face;
use strata_core::objects::entity_footprint;
use strata_core::parts::{Copy, oriented_local, oriented_state, take_utf16, utf16_len};
use strata_core::pattern::Stamp;
use strata_core::survey::{Survey, survey};
use strata_core::{
    Area, DIRS, Id, Map, Part, Pattern, Pos, Result, World, block, coords, dims, fail, legal, reading_order,
};

/// The longest side of one generated design.
pub const LONGEST: i32 = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Castle,
    Entrance,
    Floor,
    Garden,
    House,
    Interior,
    Market,
    Roof,
    Tower,
}
impl Kind {
    pub const ALL: [Self; 9] = [
        Self::Castle,
        Self::Entrance,
        Self::Floor,
        Self::Garden,
        Self::House,
        Self::Interior,
        Self::Market,
        Self::Roof,
        Self::Tower,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Castle => "castle",
            Self::Entrance => "entrance",
            Self::Floor => "floor",
            Self::Garden => "garden",
            Self::House => "house",
            Self::Interior => "interior",
            Self::Market => "market",
            Self::Roof => "roof",
            Self::Tower => "tower",
        }
    }
    pub fn parse(name: &str) -> Result<Self> {
        match Self::ALL.into_iter().find(|k| k.name() == name) {
            Some(kind) => Ok(kind),
            None => fail!("Choose a supported design type."),
        }
    }
    /// The smallest area that works.
    pub fn minimum(self) -> Pos {
        match self {
            Self::Castle => Pos::new(13, 8, 13),
            Self::Entrance => Pos::new(5, 5, 1),
            Self::Floor => Pos::new(1, 1, 1),
            Self::Garden | Self::Interior => Pos::new(5, 3, 5),
            Self::House => Pos::new(7, 6, 7),
            Self::Market => Pos::new(5, 5, 5),
            Self::Roof => Pos::new(3, 1, 3),
            Self::Tower => Pos::new(5, 7, 5),
        }
    }
    /// The size to use when nobody asks for one.
    pub fn standard(self) -> Pos {
        match self {
            Self::Castle => Pos::new(31, 19, 27),
            Self::Entrance => Pos::new(11, 9, 3),
            Self::Floor => Pos::new(11, 1, 9),
            Self::Garden => Pos::new(15, 8, 15),
            Self::House => Pos::new(13, 12, 11),
            Self::Interior => Pos::new(9, 5, 7),
            Self::Market => Pos::new(13, 7, 7),
            Self::Roof => Pos::new(11, 6, 9),
            Self::Tower => Pos::new(9, 16, 9),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Design {
    pub kind: Kind,
    /// 0 to 2. What it changes depends on the kind.
    pub variant: u8,
    pub seed: u32,
    /// Free text such as "Japanese" or "dark castle". Unknown words mean timber and stone.
    pub style: String,
    /// The name of the first part. Empty uses the kind.
    pub name: String,
    /// The main block, or the block that suits the kind and style.
    pub material: Option<String>,
    pub trim: Option<String>,
}
impl Design {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            variant: 0,
            seed: 0,
            style: String::new(),
            name: String::new(),
            material: None,
            trim: None,
        }
    }
}

struct Palette {
    wall: &'static str,
    frame: &'static str,
    floor: &'static str,
    masonry: &'static str,
    tile: &'static str,
    color: &'static str,
    leaves: &'static str,
}
/// Words to look for in the style, then the blocks in the order of `Palette`.
const STYLES: [(&str, &str); 8] = [
    ("modern", "white_concrete gray_concrete birch_planks smooth_stone quartz_stairs cyan oak_leaves"),
    (
        "japan sakura cherry",
        "white_terracotta stripped_mangrove_log cherry_planks polished_andesite deepslate_tile_stairs pink \
         cherry_leaves",
    ),
    (
        "desert sandstone",
        "smooth_sandstone orange_terracotta cut_sandstone sandstone red_sandstone_stairs cyan oak_leaves",
    ),
    (
        "gothic dark blackstone nether",
        "deepslate_bricks polished_blackstone dark_oak_planks polished_blackstone_bricks \
         nether_brick_stairs red oak_leaves",
    ),
    (
        "fantasy",
        "calcite stripped_dark_oak_log birch_planks stone_bricks warped_stairs purple flowering_azalea_leaves",
    ),
    (
        "nordic ice spruce",
        "spruce_planks dark_oak_log stripped_spruce_wood cobblestone deepslate_tile_stairs blue oak_leaves",
    ),
    (
        "jungle",
        "jungle_planks jungle_log bamboo_planks mossy_stone_bricks dark_oak_stairs lime jungle_leaves",
    ),
    ("", "white_terracotta dark_oak_log spruce_planks stone_bricks spruce_stairs red oak_leaves"),
];
/// The first row with a word that occurs in the text, or the last row.
fn palette(style: &str) -> Palette {
    let style = style.to_lowercase();
    let suits = |words: &str| words.is_empty() || words.split(' ').any(|word| style.contains(word));
    let blocks = STYLES.iter().find(|(words, _)| suits(words)).map_or("", |(_, blocks)| blocks);
    let mut next = blocks.split(' ');
    let mut take = || next.next().unwrap_or_default();
    Palette {
        wall: take(),
        frame: take(),
        floor: take(),
        masonry: take(),
        tile: take(),
        color: take(),
        leaves: take(),
    }
}
fn material(given: Option<&str>, key: &str, fallback: &str, stairs: bool) -> Result<Id> {
    let name = given.unwrap_or(fallback);
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let known = registry().contains_key(name);
    if !known || !(stairs && name.ends_with("_stairs") || supports_face(block(name), DIRS[2])) {
        fail!("Choose a solid building block for {key}.");
    }
    Ok(block(name))
}

/// Works in local cells, so the same design at another place has the same details.
struct Builder {
    model: Pattern,
    kit: Palette,
    title: String,
    variant: u8,
    seed: u32,
    main: Id,
    trim: Id,
    floor: Id,
    stairs: Id,
    accent: Id,
    leaves: Id,
    glass: Id,
    lamp: Id,
    /// Cherry leaves bring tiered eaves and light upper walls.
    pagoda: bool,
}

impl Builder {
    fn new(d: &Design, size: Pos) -> Result<Self> {
        if d.variant > 2 {
            fail!("Choose variant 0, 1 or 2.");
        }
        let kit = palette(&d.style);
        let stone = matches!(d.kind, Kind::Tower | Kind::Castle | Kind::Entrance);
        let pitched = d.kind == Kind::Roof && d.variant != 2;
        let fill = match d.kind {
            _ if stone || d.kind == Kind::Garden => kit.masonry,
            Kind::House => kit.wall,
            _ if pitched => kit.tile,
            _ => kit.floor,
        };
        let pagoda = kit.leaves == "cherry_leaves";
        let mut title = d.name.trim().to_owned();
        if title.is_empty() {
            let (first, rest) = d.kind.name().split_at(1);
            title = first.to_uppercase() + rest;
        }
        Ok(Self {
            model: Pattern { size, ..Pattern::default() },
            title,
            variant: d.variant,
            seed: d.seed,
            main: material(d.material.as_deref(), "material", fill, pitched)?,
            trim: material(
                d.trim.as_deref(),
                "trim",
                if stone && !pagoda { "polished_deepslate" } else { kit.frame },
                false,
            )?,
            floor: block(kit.floor),
            stairs: block(kit.tile),
            accent: block(&format!("{}_wool", kit.color)),
            leaves: block(&format!("{}[persistent=true]", kit.leaves)),
            glass: block("light_blue_stained_glass"),
            lamp: block("lantern"),
            pagoda,
            kit,
        })
    }
    /// The last cell on each axis.
    fn last(&self) -> (i32, i32, i32) {
        (self.model.size - 1).into()
    }
    fn noise(&self, x: i32, z: i32, y: i32) -> u32 {
        let n = hash(Pos::new(x, y, z)) ^ self.seed;
        let n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
        n ^ (n >> 15)
    }
    fn put(&mut self, x: i32, y: i32, z: i32, id: Id) {
        let p = Pos::new(x, y, z);
        if id.is_air() {
            self.model.blocks.remove(&p);
        } else {
            self.model.blocks.insert(p, id);
        }
    }
    fn part(&mut self, label: &str, lo: [i32; 3], hi: [i32; 3], copies: Vec<Copy>) {
        let title = take_utf16(&self.title, 80 - utf16_len(label));
        let mut part = Part::new(&format!("{title}{label}"), Area { lo: lo.into(), hi: hi.into() });
        part.copies = copies;
        self.model.parts.push(part);
    }

    fn paving(&mut self) {
        let (ex, _, ez) = self.last();
        for x in 0..=ex {
            for z in 0..=ez {
                let edge = x == 0 || x == ex || z == 0 || z == ez;
                let trim = self.variant == 1 && edge || self.variant == 2 && (x + z) % 2 != 0;
                self.put(x, 0, z, if trim { self.trim } else { self.main });
            }
        }
    }
    fn roof(&mut self, base: i32, house: bool) -> Result {
        let (ex, ey, ez) = self.last();
        let mut surface = if house { self.stairs } else { self.main };
        if self.variant == 2 {
            for x in 0..=ex {
                for z in 0..=ez {
                    let rim = x == 0 || z == 0 || x == ex || z == ez;
                    let skylight = house && (x - ex / 2).abs() <= 1 && (z - ez / 2).abs() <= 1;
                    let id = match (rim, skylight, house) {
                        (true, ..) => self.trim,
                        (_, true, _) => self.glass,
                        (_, _, true) => self.floor,
                        _ => self.main,
                    };
                    self.put(x, base, z, id);
                    if house && rim && base < ey {
                        self.put(x, base + 1, z, block("stone_brick_slab"));
                    }
                }
            }
            return Ok(());
        }
        let name = surface.short();
        if !name.ends_with("_stairs") {
            let stem = match name.strip_suffix("_planks") {
                Some(stem) => stem,
                None if name.ends_with("bricks") || name.ends_with("tiles") => &name[..name.len() - 1],
                None => name,
            };
            let stairs = format!("{stem}_stairs");
            if registry().contains_key(&stairs) {
                surface = block(&stairs);
            }
        }
        let stair = surface.base().ends_with("_stairs");
        let cap = roof_option(
            self.model.size,
            if stair { surface } else { self.stairs },
            self.trim,
            self.variant == 1,
        )?;
        if !house {
            self.model.size.y = self.model.size.y.max(cap.size.y);
        }
        // On low houses the ridge becomes a terrace, so it stays in the requested box.
        let top = self.model.size.y - 1;
        for (q, tile) in cap.blocks {
            let y = (base + q.y).min(top);
            let inside = q.x >= 1 && q.x < ex && q.z >= 1 && q.z < ez;
            if house && inside && (q.x == 1 || q.x == ex - 1 || q.z == 1 || q.z == ez - 1) {
                for j in base..y {
                    let frame = j == base || q.x == ex / 2 || j == y - 1;
                    self.put(q.x, j, q.z, if frame { self.trim } else { self.main });
                }
            }
            let id = match y < base + q.y || tile == self.trim {
                true => self.trim,
                false if stair => tile,
                false => surface,
            };
            self.put(q.x, y, q.z, id);
        }
        Ok(())
    }

    fn furnish(&mut self, left: i32, right: i32, front: i32, back: i32) {
        let center = (left + right) / 2;
        let middle = (front + back) / 2;
        let (shelf, lamp, trim) = (block("bookshelf"), self.lamp, self.trim);
        for z in front..=back {
            self.put(center, 0, z, if z == front || z == back { trim } else { self.accent });
        }
        self.put(right, 1, back, block("barrel[facing=north]"));
        self.put(right, 2, back, lamp);
        self.put(right, 1, front, block("crafting_table"));
        if self.variant == 0 {
            let bed = |part: &str| block(&format!("{}_bed[facing=south,part={part}]", self.kit.color));
            let (head, foot) = (bed("head"), bed("foot"));
            self.put(left, 1, back, head);
            self.put(left, 1, back - 1, foot);
            self.put(left, 1, front, shelf);
        } else {
            let study = self.variant == 1;
            for z in front..=back {
                self.put(left, 1, z, if study { shelf } else { block("furnace[facing=east]") });
                if study {
                    self.put(left, 2, z, shelf);
                }
            }
            let desk = if study { "lectern[facing=west]" } else { "smithing_table" };
            self.put(right, 1, middle, block(desk));
        }
        if right - left < 4 || back - front < 3 {
            return;
        }
        self.put(left + 1, 1, back, trim);
        self.put(left + 1, 2, back, block("potted_fern"));
        self.put(right - 1, 1, back, block("spruce_stairs[facing=south]"));
        self.put(right - 1, 1, front, block("spruce_stairs[facing=north]"));
        match self.variant {
            0 => {
                self.put(left, 2, front, block("potted_blue_orchid"));
                self.put(right, 1, middle, shelf);
            }
            1 => {
                for (x, y) in [(left, 1), (left, 2), (left + 1, 1), (left + 1, 2)] {
                    self.put(x, y, front, shelf);
                }
            }
            _ => {
                self.put(left + 1, 1, front, block("barrel[facing=south]"));
                self.put(left + 1, 2, front, lamp);
            }
        }
    }

    fn house(&mut self) -> Result {
        let (ex, ey, ez) = self.last();
        let mut base = (ey - if self.variant == 2 { 1 } else { ex / 2 }).clamp(4, 8);
        // Two storeys need the full height. Anything between looks like a tall room.
        if base == 6 || base == 7 {
            base = 5;
        }
        for x in 0..=ex {
            for z in 0..=ez {
                let porch = x == 0 || x == ex || z == 0 || z == ez;
                self.put(x, 0, z, if porch { block(self.kit.masonry) } else { self.floor });
                if porch {
                    continue;
                }
                let (side, end) = (x == 1 || x == ex - 1, z == 1 || z == ez - 1);
                if base == 8 {
                    self.put(x, 4, z, self.floor);
                }
                if !side && !end {
                    continue;
                }
                let along = if side { z - 1 } else { x - 1 };
                for y in 1..base {
                    let frame = side && end || along % 4 == 0 || y % 4 == 0 || y == base - 1;
                    let window = y % 4 >= 2 && along % 4 != 3;
                    let id = match (frame, window) {
                        (true, _) => self.trim,
                        (_, true) => self.glass,
                        _ => self.main,
                    };
                    self.put(x, y, z, id);
                }
            }
        }
        self.roof(base, true)?;
        let middle = ex / 2;
        self.put(middle, 1, 1, block("spruce_door[facing=north,half=lower]"));
        self.put(middle, 2, 1, block("spruce_door[facing=north,half=upper]"));
        self.put(middle, 3, 1, self.trim);
        for x in middle - 1..=middle + 1 {
            self.put(x, 3, 0, self.stairs.with("facing", "south"));
        }
        if self.variant == 0 && ey >= base + 4 {
            self.put(middle, base + 2, 1, self.glass);
            // The chimney replaces one column of the roof and leaves no hole below it.
            for y in 1..=base + 3 {
                self.put(ex - 1, y, ez - 2, block("bricks"));
            }
            self.put(ex - 1, base + 4, ez - 2, block("brick_wall"));
        }
        for x in [1, ex - 1] {
            self.put(x, 1, 0, self.trim);
            self.put(x, 2, 0, self.lamp);
            for z in 2..ez - 1 {
                let plant =
                    if self.noise(x, z, 0).is_multiple_of(4) { block("potted_poppy") } else { self.leaves };
                self.put(if x == 1 { 0 } else { ex }, 1, z, plant);
            }
        }
        self.furnish(2, ex - 2, 2, ez - 2);
        if base == 8 {
            for y in 1..=4 {
                self.put(1, y, 2, self.trim);
                self.put(2, y, 2, block("ladder[facing=east]"));
            }
            self.put(ex - 2, 5, 2, self.lamp);
        }
        let rise = match self.variant {
            2 => 1,
            1 => ex.min(ez) / 2,
            _ => (ex / 2).max(4),
        };
        self.part(" · Roof", [0, base, 0], [ex, ey.min(base + rise), ez], Vec::new());
        Ok(())
    }

    /// `cap`: 0 battlements, 1 hip roof, 2 hip roof with a spire. A corner tower
    /// opens to the east, the others to the north.
    fn turret(&mut self, at: (i32, i32), size: (i32, i32), top: i32, cap: u8, corner: bool) -> Result {
        let ((left, front), (width, depth)) = (at, size);
        let radius = (width.min(depth) - 1) / 2;
        let roofed = cap != 0;
        let eave = top - if roofed { (top - 4).min(radius + if cap == 2 { 2 } else { 0 }) } else { 1 };
        let middle = width / 2;
        for x in 0..width {
            for z in 0..depth {
                let (dx, dz) = (x.min(width - 1 - x), z.min(depth - 1 - z));
                let (wall, post) = (dx.min(dz) == 0, dx == 0 && dz == 0);
                self.put(left + x, 0, front + z, self.trim);
                for y in 1..=eave {
                    let id = if wall {
                        // Large towers have rounded corners.
                        if post && radius >= 3 && y > 1 && y < eave - 1 {
                            continue;
                        }
                        let center = if dx != 0 { (x - middle) % 4 == 0 } else { (z - depth / 2) % 4 == 0 };
                        if post || y == eave || y % 4 == 0 {
                            self.trim
                        } else if center && y % 4 >= 2 {
                            let lit = self.noise(x, z, y / 4).is_multiple_of(4);
                            if lit { block("yellow_stained_glass") } else { self.glass }
                        } else if self.pagoda && y > 3 {
                            block(self.kit.wall)
                        } else {
                            self.main
                        }
                    } else if dx == 1 && dz == 1 && radius >= 3 {
                        self.trim
                    } else if y == eave || y % 4 == 0 && eave - y >= 3 {
                        self.floor
                    } else {
                        continue;
                    };
                    self.put(left + x, y, front + z, id);
                }
                if !roofed && wall && (post || (x + z) % 2 == 0) {
                    self.put(left + x, top, front + z, if post { self.trim } else { self.main });
                }
            }
        }
        if roofed {
            let roof = roof_option(Pos::new(width, 1, depth), self.stairs, self.trim, true)?;
            for (q, id) in roof.blocks {
                let id = if q.y + eave > top { self.trim } else { id };
                self.put(left + q.x, top.min(eave + q.y), front + q.z, id);
            }
        }
        for y in 1..=2 {
            if corner {
                self.put(left + width - 1, y, front + (depth / 2).max(2), Id::AIR);
                if width == 3 {
                    self.put(left + 2, y, front + 1, Id::AIR);
                }
            } else {
                self.put(left + middle, y, front, Id::AIR);
            }
        }
        let ladder_top = if roofed { (eave - 3) / 4 * 4 } else { eave };
        let rung = if radius >= 3 { 2 } else { 1 };
        for y in 1..=ladder_top {
            self.put(left + rung, y, front + depth - 1, self.main);
            self.put(left + rung, y, front + depth - 2, block("ladder[facing=north]"));
        }
        if width >= 5 && depth >= 5 {
            self.put(left + width - 1 - rung, 1, front + depth - 2, self.lamp);
            if !corner && eave >= 6 {
                for x in [middle - 1, middle + 1] {
                    self.put(left + x, 1, front, self.trim);
                    self.put(left + x, 2, front, self.trim);
                    self.put(left + x, 3, front, self.accent);
                }
                self.put(left + middle, 3, front, block("sea_lantern"));
            }
        }
        if cap == 2 {
            for y in eave + radius + 1..=top {
                let id = if y == top { block("gold_block") } else { self.trim };
                self.put(left + middle, y, front + depth / 2, id);
            }
            if top - eave > radius {
                for i in 1..=radius.min(3) {
                    self.put(left + middle + i, top, front + depth / 2, self.accent);
                }
            }
        }
        Ok(())
    }

    fn castle(&mut self) -> Result {
        let (ex, ey, ez) = self.last();
        let mut side = (ex.min(ez) / 4).clamp(3, 9);
        if side % 2 == 0 {
            side -= 1;
        }
        let (right, back, middle) = (ex + 1 - side, ez + 1 - side, ex / 2);
        let height = (ey / 3).clamp(4, 10);
        let gate = if ex >= 22 { 2 } else { 1 };
        let span = (ex - 2 * side - 2).min(ex / 2) / 2;
        let depth = (ez - 2 * side - 2).min(ez / 3);
        let start = back - depth - 1;
        for x in 0..=ex {
            for z in 0..=ez {
                if (x < side || x >= right) && (z < side || z >= back) {
                    continue;
                }
                let dx = (x - middle).abs();
                let distance = x.min(ex - x).min(z).min(ez - z);
                let path = dx <= gate
                    || (z - ez / 2).abs() <= 1
                    || z <= side
                    || z >= back - 1
                    || x == side - 1
                    || x == right
                    || z >= start && dx <= span;
                self.put(x, 0, z, block(if path || distance < 2 { "stone_bricks" } else { "grass_block" }));
                if distance >= 2 {
                    let n = self.noise(x, z, 0);
                    if !path && (x == 2 || x == ex - 2 || n.is_multiple_of(17)) {
                        self.put(x, 1, z, if n.is_multiple_of(4) { block("poppy") } else { self.leaves });
                    }
                    continue;
                }
                let entry = z < 2 && dx <= gate;
                let frame = z < 2 && dx == gate + 1;
                let along = if z < 2 || z > ez - 2 { dx } else { (z - ez / 2).abs() };
                let buttress = along % 4 == 0;
                for y in 1..=height {
                    if entry && y < height - i32::from(dx == gate) {
                        continue;
                    }
                    let slit = !entry && !frame && along % 4 == 2 && (y == 3 || height >= 6 && y == 4);
                    let id = if slit {
                        self.glass
                    } else if frame || buttress || y == height || y == 1 {
                        self.trim
                    } else {
                        self.main
                    };
                    self.put(x, y, z, id);
                }
                if distance == 0 && along % 2 == 0 {
                    self.put(x, height + 1, z, if buttress { self.trim } else { self.main });
                }
                if frame {
                    self.put(x, height + 1, z, self.trim);
                    self.put(x, height + 2, z, self.lamp);
                } else if entry && dx < gate {
                    self.put(x, height + 1, z, self.trim);
                    self.put(x, height + 2, z, if dx != 0 { self.accent } else { block("gold_block") });
                }
            }
        }
        self.corner_towers(side, (height + 2).max(ey - (ey / 5).max(2)), right, back)?;
        self.turret(
            (middle - span, start),
            (span * 2 + 1, depth + 1),
            ey,
            if self.variant == 1 { 0 } else { 2 },
            false,
        )?;
        let eaves = i32::from(self.pagoda);
        if self.pagoda {
            self.tiers(middle - span, middle + span, start, start + depth)?;
        }
        self.part(
            " · Keep",
            [middle - span - eaves, 0, start - eaves],
            [middle + span + eaves, ey, start + depth + eaves],
            Vec::new(),
        );
        self.part(" · Gate", [middle - gate - 1, 0, 0], [middle + gate + 1, height + 2, 1], Vec::new());
        Ok(())
    }
    /// One tower and three linked copies, turned so every door faces the court.
    fn corner_towers(&mut self, side: i32, top: i32, right: i32, back: i32) -> Result {
        self.turret((0, 0), (side, side), top, self.variant, true)?;
        let source = Area::new(Pos::ZERO, Pos::new(side - 1, top, side - 1));
        let corners = [(right, 0), (right, back), (0, back)];
        let copies: Vec<_> = corners
            .iter()
            .zip(1..)
            .map(|(&(x, z), orientation)| Copy { at: Pos::new(x, 0, z), orientation, ..Copy::default() })
            .collect();
        for q in source.cells() {
            let Some(&id) = self.model.blocks.get(&q) else { continue };
            for copy in &copies {
                let at = copy.at + oriented_local(q, source.size(), copy.orientation);
                self.model.blocks.insert(at, oriented_state(id, copy.orientation));
            }
        }
        self.part(" · Corner tower", source.lo.into(), source.hi.into(), copies);
        Ok(())
    }
    /// A ring of eaves around the keep on every floor, with raised tips.
    fn tiers(&mut self, left: i32, right: i32, front: i32, back: i32) -> Result {
        let size = Pos::new(right - left + 3, 1, back - front + 3);
        let canopy = roof_option(size, self.stairs, self.trim, true)?;
        for y in (4..self.last().1 - 1).step_by(4) {
            for (q, id) in canopy.blocks.iter().filter(|(q, _)| q.y == 0) {
                let (x, z) = (left - 1 + q.x, front - 1 + q.z);
                let wall = Pos::new(x.clamp(left, right), y, z.clamp(front, back));
                if self.model.blocks.contains_key(&wall) {
                    let tip = (q.x == 0 || q.x == size.x - 1) && (q.z == 0 || q.z == size.z - 1);
                    self.put(x, y + i32::from(tip), z, *id);
                }
            }
        }
        Ok(())
    }

    fn market(&mut self) {
        let (ex, ey, ez) = self.last();
        // Walkways stay open between the stalls and along the front.
        let (columns, rows) = ((ex + 2) / 6, (ez + 3) / 7);
        let (x0, z0) = ((ex + 2 - columns * 6) / 2, (ez + 3 - rows * 7) / 2);
        let base = (ey - 1).min(4);
        for x in 0..=ex {
            for z in 0..=ez {
                self.put(x, 0, z, if (x + z) % 5 != 0 { self.main } else { self.trim });
            }
        }
        let mut copies = Vec::new();
        for i in 0..columns {
            for j in 0..rows {
                let (left, front) = (x0 + 6 * i, z0 + 7 * j);
                if i != 0 || j != 0 {
                    copies.push(Copy { at: Pos::new(left, base, front), ..Copy::default() });
                }
                self.stall(left, front, base);
            }
        }
        self.part(" · Awning", [x0, base, z0], [x0 + 4, base + 1, z0 + 4], copies);
    }
    fn stall(&mut self, left: i32, front: i32, base: i32) {
        const STOCK: [&str; 5] = ["melon", "hay_block", "pumpkin", "bookshelf", "potted_cornflower"];
        for x in 0..5 {
            for z in 0..5 {
                let post = (x == 0 || x == 4) && (z == 1 || z == 4);
                if post {
                    (1..base).for_each(|y| self.put(left + x, y, front + z, self.trim));
                }
                let (raised, stripe) = match self.variant {
                    0 => (z > 0 && z < 4, x),
                    1 => (x > 0 && x < 4, z),
                    _ => (z >= 2, x),
                };
                let cloth = if stripe % 2 != 0 { block("white_wool") } else { self.accent };
                self.put(left + x, base + i32::from(raised), front + z, cloth);
                if raised && post {
                    self.put(left + x, base, front + z, self.trim);
                }
            }
        }
        for x in 1..=3 {
            self.put(left + x, 1, front + 1, block("barrel[facing=north]"));
            if x != 2 {
                let goods = STOCK[(self.noise(left + x, front, 0) % 5) as usize];
                self.put(left + x, 2, front + 1, block(goods));
            }
        }
        self.put(left + 1, 1, front + 4, block("crafting_table"));
        self.put(left + 3, 1, front + 4, block("barrel[facing=up]"));
        self.put(left + 3, 2, front + 4, self.lamp);
    }

    fn garden(&mut self) {
        const FLOWERS: [&str; 5] = ["poppy", "blue_orchid", "oxeye_daisy", "allium", "pink_tulip"];
        let (ex, ey, ez) = self.last();
        let (cx, cz) = (ex / 2, ez / 2);
        let radius = (cx - 1).min(cz - 1).min(if self.variant == 1 { 3 } else { 2 });
        let plaza = self.variant == 2;
        for x in 0..=ex {
            for z in 0..=ez {
                let (dx, dz) = ((x - cx).abs(), (z - cz).abs());
                let near = dx <= radius + 1 && dz <= radius + 1 && dx + dz <= 2 * radius + 1;
                let path = dx == 0 || dz == 0 || near;
                self.put(x, 0, z, if path { self.main } else { block("grass_block") });
                if dx <= radius && dz <= radius && !plaza {
                    let rim = dx.max(dz) == radius;
                    self.put(x, 1, z, if rim { self.trim } else { block("water") });
                    if dx == 0 && dz == 0 && self.variant == 0 {
                        self.put(x, 0, z, block("sea_lantern"));
                        if radius > 1 {
                            // A cauldron keeps the water in place after a game tick.
                            self.put(x, 1, z, self.trim);
                            self.put(x, 2, z, block("water_cauldron[level=3]"));
                        }
                    }
                } else if !path {
                    let edge = x.min(z).min(ex - x).min(ez - z) == 0;
                    let n = self.noise(x, z, 0);
                    if edge || plaza && (dx == radius + 1 || dz == radius + 1) {
                        self.put(x, 1, z, self.leaves);
                    } else if !n.is_multiple_of(4) {
                        self.put(x, 1, z, block(FLOWERS[(n % 5) as usize]));
                    }
                }
            }
        }
        if plaza {
            for x in [cx - radius, cx + radius] {
                for z in [cz - radius, cz + radius] {
                    self.put(x, 1, z, self.trim);
                    self.put(x, 2, z, self.lamp);
                }
            }
            for x in cx - radius + 1..cx + radius {
                self.put(x, 1, cz + radius, block("spruce_stairs[facing=south]"));
            }
        }
        if ey >= 4 && ex >= 10 && ez >= 10 {
            for x in [2, ex - 2] {
                for z in [2, ez - 2] {
                    self.tree(x, z, (ey - 1).min(3 + (self.noise(x, z, 0) % 3) as i32));
                }
            }
        }
        let label = [" · Fountain", " · Pond", " · Plaza"][self.variant as usize];
        self.part(label, [cx - radius, 0, cz - radius], [cx + radius, 2, cz + radius], Vec::new());
    }
    fn tree(&mut self, x: i32, z: i32, crown: i32) {
        let log = block(if self.pagoda { "cherry_log" } else { "oak_log" });
        (1..=crown).for_each(|y| self.put(x, y, z, log));
        for q in Area::new(Pos::new(-2, -1, -2), Pos::new(2, 1, 2)).cells() {
            if q.x * q.x + q.z * q.z + 3 * q.y * q.y <= 5 && (q.x != 0 || q.z != 0 || q.y > 0) {
                self.put(x + q.x, crown + q.y, z + q.z, self.leaves);
            }
        }
    }

    fn entrance(&mut self) {
        let (ex, ey, ez) = self.last();
        let pier = ((ex + 1) / 5).max(1);
        for x in 0..=ex {
            let edge = x.min(ex - x);
            let open = edge >= pier;
            let d = (2.0 * f64::from(x) - f64::from(ex)).abs() / (f64::from(ex) - 2.0 * f64::from(pier));
            let spring = match self.variant {
                0 => (d * d * f64::from(ey - 3) / 2.0).round() as i32,
                1 => (d * f64::from(ey - 4)).round() as i32,
                _ => 0,
            };
            let lintel = (ey - 1 - spring).max(3);
            for z in 0..=ez {
                self.put(x, 0, z, self.trim);
                for y in 1..ey {
                    if open && (y < lintel || self.variant == 1 && y > lintel + 1) {
                        continue;
                    }
                    let frame = edge == pier - 1 || y == lintel || edge == 0;
                    self.put(x, y, z, if frame { self.trim } else { self.main });
                }
                let crown = match self.variant {
                    0 => true,
                    1 => lintel == ey - 1,
                    _ => x % 2 != 0,
                };
                if edge == 0 {
                    self.put(x, ey, z, self.lamp);
                } else if !open {
                    self.put(x, ey, z, self.trim);
                } else if crown {
                    self.put(x, ey, z, if x == ex / 2 { self.accent } else { self.main });
                }
            }
        }
    }
}

/// The position hash behind every seeded detail.
pub(crate) fn hash(p: Pos) -> u32 {
    (p.x as u32).wrapping_mul(73_856_093)
        ^ (p.y as u32).wrapping_mul(19_349_663)
        ^ (p.z as u32).wrapping_mul(83_492_791)
}
fn check_area(kind: Kind, area: Area) -> Result {
    if !area.valid() || !area.legal() || area.size().cmplt(kind.minimum()).any() {
        let (name, minimum) = (kind.name(), dims(kind.minimum()));
        fail!("For a {name}, select at least {minimum} blocks (X, Y, Z).");
    }
    if area.size().max_element() > LONGEST {
        fail!("Generate one section at a time, up to 128 blocks along each axis.");
    }
    Ok(())
}

/// The design on its own, with its lower corner at zero and its parts, the whole
/// design first. A roof can be taller than the size asked for.
pub fn plan(design: &Design, size: Pos) -> Result<Pattern> {
    let kind = design.kind;
    check_area(kind, Area::sized(Pos::ZERO, size))?;
    let size = if kind == Kind::Floor { Pos::new(size.x, 1, size.z) } else { size };
    let mut b = Builder::new(design, size)?;
    let (ex, ey, ez) = b.last();
    match kind {
        Kind::House => b.house()?,
        Kind::Castle => b.castle()?,
        Kind::Tower => b.turret((0, 0), (ex + 1, ez + 1), ey, design.variant, false)?,
        Kind::Market => b.market(),
        Kind::Garden => b.garden(),
        Kind::Entrance => b.entrance(),
        Kind::Interior => {
            b.paving();
            b.furnish(1, ex - 1, 1, ez - 1);
        }
        Kind::Floor => b.paving(),
        Kind::Roof => b.roof(0, false)?,
    }
    let mut built = Area::EMPTY;
    b.model.blocks.keys().for_each(|p| built.add(*p));
    if !Area::sized(Pos::ZERO, b.model.size).contains(built) {
        fail!("Generated design exceeds its area.");
    }
    b.model.parts.insert(0, Part::new(&b.title, built));
    Ok(b.model)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Generated {
    /// Everything that was built.
    pub area: Area,
    /// Which of the project's parts are new. The first is the whole design.
    pub parts: Range<usize>,
}

/// Build a design with its floor on the lowest layer of the area and its front to
/// the north. Run inside an edit. Nothing changes when it is refused.
pub fn generate(w: &mut World, area: Area, design: &Design) -> Result<Generated> {
    let site = survey(w)?;
    place(w, site.as_deref(), area, design)
}
fn place(w: &mut World, site: Option<&Survey>, area: Area, design: &Design) -> Result<Generated> {
    let kind = design.kind;
    check_area(kind, area)?;
    let mut model = plan(design, area.size())?;
    let mut scope = area;
    if kind == Kind::Floor {
        scope.hi.y = scope.lo.y;
    }
    let target = Area::sized(area.lo, model.size);
    if !legal(target.hi) {
        fail!("The roof would extend beyond the project limits.");
    }
    let mut remove = Vec::new();
    let mut check = |layer: &World, surveyed: bool| -> Result {
        if layer.entities.iter().any(|e| entity_footprint(e).intersects(target)) {
            fail!("Move or exclude the existing object before generating a design here.");
        }
        let mut taken = Vec::new();
        layer.visit(target, |p, _| taken.push(p));
        taken.sort_unstable_by_key(|p| reading_order(*p));
        for p in taken {
            if surveyed && (!w.get(p).is_air() || w.intent.clears(p)) {
                continue;
            }
            let local = p - area.lo;
            if kind == Kind::Interior && local.y == 0 {
                model.blocks.remove(&local); // Keep the floor that is there.
                continue;
            }
            let covered = model.blocks.contains_key(&local);
            if kind == Kind::Interior && !covered {
                continue;
            }
            let replaces = matches!(kind, Kind::Roof | Kind::Floor);
            if surveyed || !replaces || !scope.has(p) || w.tile(p).is_some() {
                fail!(
                    "Existing block at {}. Choose an empty location or adjust the selection.",
                    coords(p, ", ")
                );
            }
            if !covered {
                remove.push(p);
            }
        }
        Ok(())
    };
    check(w, false)?;
    if let Some(site) = site {
        check(&site.terrain, true)?;
    }
    let first = w.parts.len();
    let area = model.parts[0].source.moved(area.lo);
    model.stamp(w, target.lo, Stamp::default())?;
    // Removing old roof cells never marks empty margins for excavation.
    remove.into_iter().try_for_each(|p| w.put(p, Id::AIR))?;
    Ok(Generated { area, parts: first..w.parts.len() })
}

/// Blocks by position in reading order.
pub(crate) fn sorted<T: Clone>(cells: &Map<T>) -> Vec<(Pos, T)> {
    let mut all: Vec<_> = cells.iter().map(|(p, v)| (*p, v.clone())).collect();
    all.sort_unstable_by_key(|(p, _)| reading_order(*p));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surveyed_ground() {
        let area = Area::new(Pos::new(3, 60, -4), Pos::new(11, 64, 2));
        let mut site = Survey::default();
        let floor = Area { hi: Pos::new(area.hi.x, area.lo.y, area.hi.z), ..area };
        floor.cells().for_each(|p| site.terrain.put(p, block("cobblestone")).unwrap());
        let mut w = World::default();
        place(&mut w, Some(&site), area, &Design::new(Kind::Interior)).unwrap();
        assert!(w.count > 0 && floor.cells().all(|p| w.get(p).is_air()), "the surveyed floor stays");

        // Surveyed blocks are in the way, also of floors, until the design clears them.
        let mut w = World::default();
        let floors = Design::new(Kind::Floor);
        let error = place(&mut w, Some(&site), area, &floors).unwrap_err();
        assert!(error.0.starts_with("Existing block at 3, 60, -4."), "{error:?}");
        w.intent.mark(floor, true, "").unwrap();
        place(&mut w, Some(&site), area, &floors).unwrap();
        assert_eq!(w.count, 63);
    }
}
