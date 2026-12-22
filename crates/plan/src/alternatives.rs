//! Compare a roof or floor with three other designs, by price and by effort.

use crate::materials::{Counts, Materials, stack_limit};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use strata_build::style::roof_option;
use strata_core::block::registry;
use strata_core::objects::entity_inside;
use strata_core::pattern::Stamp;
use strata_core::{Area, Error, Id, Pattern, Pos, Result, Tag, World, block, coords, dims, fail, legal};
use strata_core::{amount, number};

const PRICES: &str = "UnitPrices";
const FORMAT: &str = "strata-option-1";
pub const MAX_PRICE: f64 = 1_000_000.0;
/// "9,769.00"
fn price(n: f64) -> String {
    let cents = (n * 100.0).round() as i64;
    format!("{}.{:02}", number(cents / 100), cents % 100)
}
/// The largest proposal that is read, in bytes.
pub const MAX_PROPOSAL: usize = 4096;
/// Costs at or below this share of the current design meet the target.
const TARGET: f64 = 0.7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Roof,
    Floor,
}
impl Mode {
    pub const ALL: [Self; 2] = [Self::Roof, Self::Floor];

    pub fn label(self) -> &'static str {
        ["Roof", "Floor"][self as usize]
    }
    pub fn shapes(self) -> [&'static str; 3] {
        [["gable", "hip", "flat"], ["plain", "border", "checker"]][self as usize]
    }
    /// A selection one block high is a floor.
    pub fn suggested(area: Area) -> Self {
        if area.size().y == 1 { Self::Floor } else { Self::Roof }
    }
    /// The part of an area that an option replaces.
    pub fn scope(self, mut area: Area) -> Area {
        if self == Self::Floor {
            area.hi.y = area.lo.y;
        }
        area
    }
    pub fn note(self, selected: bool) -> &'static str {
        if !selected {
            return "Preview only. Select the area to replace before applying.";
        }
        match self {
            Self::Floor => "Floor options replace the bottom layer only.",
            Self::Roof => "Roof options replace the entire selection and may extend above it.",
        }
    }
}

/// Block names a proposal may use, in order. Only passive blocks and stairs: never data,
/// places, states or commands.
pub fn materials(stairs: bool) -> &'static [String] {
    static LISTS: LazyLock<[Vec<String>; 2]> = LazyLock::new(|| {
        const ENDS: [&str; 5] = ["_planks", "_bricks", "_concrete", "_terracotta", "_wool"];
        const NAMES: [&str; 12] = [
            "stone",
            "bricks",
            "granite",
            "andesite",
            "diorite",
            "cobblestone",
            "glass",
            "smooth_stone",
            "diamond_block",
            "gold_block",
            "quartz_block",
            "terracotta",
        ];
        let list = |fits: &dyn Fn(&str) -> bool| {
            registry().keys().filter(|k| fits(k)).map(|k| format!("minecraft:{k}")).collect()
        };
        let flat = |k: &str| ENDS.iter().any(|end| k.ends_with(end)) || NAMES.contains(&k);
        [list(&flat), list(&|k| k.ends_with("_stairs"))]
    });
    &LISTS[usize::from(stairs)]
}

/// One design to compare: a shape and two materials.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub mode: Mode,
    /// Index in `Mode::shapes`.
    pub shape: usize,
    pub material: String,
    pub trim: String,
}
/// The file: five plain text fields, in the order of the alphabet.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposalFile<'a> {
    format: &'a str,
    material: &'a str,
    shape: &'a str,
    trim: &'a str,
    r#type: &'a str,
}
fn pretty(value: &impl Serialize) -> String {
    let mut out = Vec::new();
    let style = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let written = value.serialize(&mut serde_json::Serializer::with_formatter(&mut out, style));
    debug_assert!(written.is_ok());
    String::from_utf8_lossy(&out).into_owned() + "\n"
}
impl Proposal {
    /// The three designs that a comparison starts with.
    pub fn defaults(mode: Mode) -> [Self; 3] {
        let names = match mode {
            Mode::Roof => [
                ("spruce_stairs", "dark_oak_planks"),
                ("oak_stairs", "spruce_planks"),
                ("stone_bricks", "bricks"),
            ],
            Mode::Floor => [
                ("oak_planks", "oak_planks"),
                ("spruce_planks", "dark_oak_planks"),
                ("stone", "smooth_stone"),
            ],
        };
        [0, 1, 2].map(|shape| {
            let (material, trim) = names[shape];
            Self { mode, shape, material: format!("minecraft:{material}"), trim: format!("minecraft:{trim}") }
        })
    }
    /// "Gable"
    pub fn label(&self) -> String {
        capital(self.shape_name())
    }
    fn shape_name(&self) -> &'static str {
        self.mode.shapes().get(self.shape).copied().unwrap_or_default()
    }
    /// Gable and hip roofs are built from stairs.
    pub fn uses_stairs(&self) -> bool {
        self.mode == Mode::Roof && self.shape != 2
    }
    /// A plain floor has no trim.
    pub fn has_trim(&self) -> bool {
        self.mode == Mode::Roof || self.shape != 0
    }
    fn check(&self) -> Result {
        let known = |stairs, name: &String| materials(stairs).binary_search(name).is_ok();
        if self.shape > 2 || !known(self.uses_stairs(), &self.material) || !known(false, &self.trim) {
            fail!("Use the exact schema and the allowed shape and material IDs from the brief.");
        }
        Ok(())
    }
    /// Read a proposal from a design tool. It is never applied without a review.
    pub fn parse(text: &str) -> Result<Self> {
        // Twenty quotation marks are five names and five texts, so no field comes twice.
        if text.len() > MAX_PROPOSAL || text.contains('\\') || text.matches('"').count() != 20 {
            fail!("Use five plain string fields in a JSON object up to 4 KiB.");
        }
        let file: ProposalFile = serde_json::from_str(text).map_err(|_| {
            Error::new("Use the exact schema and the allowed shape and material IDs from the brief.")
        })?;
        let mode = Mode::ALL.into_iter().find(|m| m.label().to_lowercase() == file.r#type);
        let shape = mode.and_then(|m| m.shapes().iter().position(|s| *s == file.shape));
        let (Some(mode), Some(shape), FORMAT) = (mode, shape, file.format) else {
            fail!("Use the exact schema and the allowed shape and material IDs from the brief.")
        };
        let result = Self { mode, shape, material: file.material.into(), trim: file.trim.into() };
        result.check()?;
        Ok(result)
    }
    fn file(&self) -> ProposalFile<'_> {
        ProposalFile {
            format: FORMAT,
            material: &self.material,
            shape: self.shape_name(),
            trim: &self.trim,
            r#type: if self.mode == Mode::Floor { "floor" } else { "roof" },
        }
    }
    pub fn json(&self) -> String {
        pretty(&self.file())
    }
    /// The blocks over a footprint of this size.
    pub fn build(&self, size: Pos) -> Result<Pattern> {
        self.check()?;
        let (main, trim) = (block(&self.material), block(&self.trim));
        if self.uses_stairs() {
            return roof_option(size, main, trim, self.shape == 1);
        }
        let mut out = Pattern { size: Pos::new(size.x, 1, size.z), ..Pattern::default() };
        for p in Area::sized(Pos::ZERO, out.size).cells() {
            let edge = p.x == 0 || p.z == 0 || p.x == size.x - 1 || p.z == size.z - 1;
            let accent = match (self.mode, self.shape) {
                (Mode::Floor, 0) => false,
                (Mode::Floor, 2) => (p.x + p.z) % 2 == 1,
                _ => edge,
            };
            out.blocks.insert(p, if accent { trim } else { main });
        }
        Ok(out)
    }
}
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

/// What one item costs. Items without a price cost one unit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prices(BTreeMap<String, f64>);
impl Prices {
    /// Prices saved in the project. Values that make no sense are left out.
    pub fn read(w: &World) -> Self {
        let saved = w.extensions.get(PRICES).and_then(Tag::fields).into_iter().flatten();
        let valid = saved.filter_map(|(item, price)| match price {
            Tag::Double(n) if (0.0..=MAX_PRICE).contains(n) => Some((item.clone(), *n)),
            _ => None,
        });
        Self(valid.collect())
    }
    pub fn get(&self, item: &str) -> f64 {
        self.0.get(item).copied().unwrap_or(1.0)
    }
    pub fn set(&mut self, item: &str, price: f64) {
        if price.is_finite() {
            self.0.insert(item.to_owned(), price.clamp(0.0, MAX_PRICE));
        }
    }
    /// Keep them in the project. Run inside an edit.
    pub fn save(&self, w: &mut World) {
        if self.0.is_empty() {
            return;
        }
        let saved = w.extensions_mut().entry(PRICES.into()).or_default();
        for (item, price) in &self.0 {
            saved.set(item, Tag::Double(*price));
        }
    }
}

/// The effort of one design, built from nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estimate {
    pub items: Counts,
    pub blocks: usize,
    /// Slots, each item on its own.
    pub stacks: i64,
    /// Blocks to turn the right way, or four or more levels above the bottom.
    pub complex: usize,
    /// Layers with blocks.
    pub layers: usize,
    pub peak: i32,
    /// Outline height of every column, seen from the front and from the side.
    pub front: Vec<i32>,
    pub side: Vec<i32>,
}
impl Estimate {
    pub fn of(pattern: &Pattern) -> Self {
        let mut out = Self {
            blocks: pattern.blocks.len(),
            front: vec![0; pattern.size.x.max(0) as usize],
            side: vec![0; pattern.size.z.max(0) as usize],
            ..Self::default()
        };
        let mut states: BTreeMap<Id, (i64, i64)> = BTreeMap::new();
        let mut layers = BTreeSet::new();
        for (p, id) in &pattern.blocks {
            let (count, high) = states.entry(*id).or_default();
            *count += 1;
            *high += i64::from(p.y >= 4);
            layers.insert(p.y);
            for height in [out.front.get_mut(p.x as usize), out.side.get_mut(p.z as usize)] {
                height.into_iter().for_each(|h| *h = p.y.max(*h - 1) + 1);
            }
            out.peak = out.peak.max(p.y + 1);
        }
        for (id, (count, high)) in &states {
            let turned = id
                .options()
                .is_some_and(|o| ["facing", "rotation", "axis"].iter().any(|k| o.contains_key(*k)));
            out.complex += if turned { *count } else { *high } as usize;
        }
        out.layers = layers.len();
        out.items = Materials::of_states(states.into_iter().map(|(id, (count, _))| (id, count))).inventory;
        out.stacks = out.items.iter().map(|(item, n)| (n + stack_limit(item) - 1) / stack_limit(item)).sum();
        out
    }
    pub fn cost(&self, prices: &Prices) -> f64 {
        // A sum of nothing would be minus zero, and be shown as "-0.00".
        self.items.iter().map(|(item, n)| *n as f64 * prices.get(item)).fold(0.0, |a, b| a + b)
    }
}

/// One line of the "Alternatives" table.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Design, items, stacks, complex blocks, cost and change.
    pub cells: [String; 6],
    pub tooltip: String,
    /// The cost meets the target. Shown green.
    pub saves: bool,
}
/// Blocks that an option changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub added: usize,
    pub replaced: usize,
    pub removed: usize,
}
impl Change {
    pub fn any(&self) -> bool {
        self.added + self.replaced + self.removed > 0
    }
}

pub struct Choice {
    pub proposal: Proposal,
    pub pattern: Pattern,
    pub estimate: Estimate,
}
/// The current design of an area and three others. Row 0 is the current design, rows 1
/// to 3 the options. It holds copies, so another thread can prepare it from a snapshot.
pub struct Comparison {
    pub mode: Mode,
    /// What an option replaces.
    pub area: Area,
    pub original: Pattern,
    pub current: Estimate,
    pub options: [Choice; 3],
}
impl Comparison {
    pub const COLUMNS: [&'static str; 6] = ["Design", "Items", "Stacks", "Complex¹", "Cost", "Change"];

    pub fn new(w: &World, area: Area, mode: Mode, proposals: [Proposal; 3]) -> Result<Self> {
        let area = mode.scope(area);
        let size = area.size();
        if !(3..=160).contains(&size.x) || !(3..=160).contains(&size.z) || area.volume() > 2_000_000.0 {
            fail!("Select a footprint from 3 × 3 to 160 × 160 for comparison.");
        }
        let original = Pattern::copy(w, area, false)?;
        let current = Estimate::of(&original);
        let choice = |proposal: Proposal| -> Result<Choice> {
            let pattern = proposal.build(size)?;
            Ok(Choice { estimate: Estimate::of(&pattern), pattern, proposal })
        };
        let [a, b, c] = proposals;
        Ok(Self { mode, area, original, current, options: [choice(a)?, choice(b)?, choice(c)?] })
    }
    /// Change the shape's materials, without reading the project again.
    pub fn set(&mut self, proposal: Proposal) -> Result {
        if proposal.mode != self.mode {
            fail!("Choose a {} design.", self.mode.label().to_lowercase());
        }
        let pattern = proposal.build(self.area.size())?;
        let shape = proposal.shape;
        self.options[shape] = Choice { estimate: Estimate::of(&pattern), pattern, proposal };
        Ok(())
    }
    pub fn pattern(&self, row: usize) -> &Pattern {
        row.checked_sub(1).and_then(|i| self.options.get(i)).map_or(&self.original, |o| &o.pattern)
    }
    pub fn estimate(&self, row: usize) -> &Estimate {
        row.checked_sub(1).and_then(|i| self.options.get(i)).map_or(&self.current, |o| &o.estimate)
    }
    /// "30% saving target   ·   245.00 units or less"
    pub fn heading(&self, prices: &Prices) -> String {
        format!("30% saving target   ·   {} units or less", price(self.current.cost(prices) * TARGET))
    }
    pub fn rows(&self, prices: &Prices) -> [Row; 4] {
        let base = self.current.cost(prices);
        [0, 1, 2, 3].map(|i| {
            let r = self.estimate(i);
            let cost = r.cost(prices);
            let compared = i > 0 && base > 0.0;
            let change = 100.0 * (cost - base) / base;
            Row {
                cells: [
                    if i > 0 { self.options[i - 1].proposal.label() } else { "Current".into() },
                    number(r.items.values().sum()),
                    number(r.stacks),
                    number(r.complex as i64),
                    price(cost),
                    if compared { format!("{change:.1}%") } else { "—".into() },
                ],
                tooltip: format!(
                    "{} across {}",
                    amount(r.blocks as i64, "block"),
                    amount(r.layers as i64, "occupied layer")
                ),
                saves: compared && cost <= base * TARGET,
            }
        })
    }
    /// Items in any of the four designs, with how many each needs. The price table.
    pub fn items(&self) -> Vec<(String, [i64; 4])> {
        let mut rows: BTreeMap<&String, [i64; 4]> = BTreeMap::new();
        for i in 0..4 {
            for (item, n) in &self.estimate(i).items {
                rows.entry(item).or_default()[i] = *n;
            }
        }
        rows.into_iter().map(|(item, counts)| (item.clone(), counts)).collect()
    }
    pub fn change(&self, row: usize) -> Change {
        let (old, new) = (&self.original.blocks, &self.pattern(row).blocks);
        let mut out =
            Change { removed: old.keys().filter(|p| !new.contains_key(p)).count(), ..Change::default() };
        for (p, id) in new {
            match old.get(p) {
                None => out.added += 1,
                Some(before) if before != id => out.replaced += 1,
                Some(_) => {}
            }
        }
        out
    }
    /// The two lines under the materials. An error when the option cannot be placed.
    pub fn describe(&self, w: &World, row: usize) -> Result<String> {
        if row == 0 {
            return Ok("Choose one of the three options to edit its materials.".into());
        }
        self.check(w, row)?;
        let c = self.change(row);
        Ok(format!(
            "Replace {} at {}. New top at Y {}.\n{} added   ·   {} replaced   ·   {} removed",
            dims(self.area.size()),
            coords(self.area.lo, "  "),
            self.area.lo.y + self.pattern(row).size.y - 1,
            number(c.added as i64),
            number(c.replaced as i64),
            number(c.removed as i64)
        ))
    }
    fn target(&self, row: usize) -> Area {
        Area::sized(self.area.lo, self.pattern(row).size)
    }
    /// Whether an option can take the place of the current design.
    pub fn check(&self, w: &World, row: usize) -> Result {
        let (area, target) = (self.area, self.target(row));
        if !legal(target.hi) {
            fail!("The new roof exceeds the project limits.");
        }
        let lowest = |area: Area, bad: &dyn Fn(Pos) -> bool| {
            let mut found: Option<Pos> = None;
            w.visit(area, |p, _| {
                if found.is_none_or(|q| (p.y, p.z, p.x) < (q.y, q.z, q.x)) && bad(p) {
                    found = Some(p);
                }
            });
            found
        };
        if let Some(p) = lowest(area, &|p| w.tile(p).is_some()) {
            fail!("The replacement would remove block data at {}. Exclude it first.", coords(p, "  "));
        }
        if let Some(p) = lowest(target, &|p| !area.has(p)) {
            fail!("An existing block above the selection obstructs this roof at {}.", coords(p, "  "));
        }
        if w.entities.iter().any(|e| entity_inside(e, area) || entity_inside(e, target)) {
            fail!("This area contains an entity. Move or exclude it before replacing the selection.");
        }
        Ok(())
    }
    /// Put an option in place, select it and keep the prices. Run inside an edit named
    /// "Apply design option".
    pub fn apply(&self, w: &mut World, row: usize, prices: &Prices) -> Result {
        if row == 0 || row > self.options.len() {
            fail!("Choose one of the three options.");
        }
        self.check(w, row)?;
        let pattern = self.pattern(row);
        for p in self.original.blocks.keys().filter(|p| !pattern.blocks.contains_key(p)) {
            w.put(self.area.lo + *p, Id::AIR)?;
        }
        pattern.stamp(w, self.area.lo, Stamp::default())?;
        w.selection = Some(self.target(row));
        prices.save(w);
        Ok(())
    }
    /// `brief.json` for a design tool on this computer. Nothing is sent.
    pub fn brief(&self, prices: &Prices, example: &Proposal) -> String {
        #[derive(Serialize)]
        struct Item {
            count: i64,
            unit_price: serde_json::Number,
        }
        #[derive(Serialize)]
        struct Brief<'a> {
            budget: serde_json::Number,
            dimensions_xyz: [i32; 3],
            example: ProposalFile<'a>,
            flat_materials: &'a [String],
            instruction: &'a str,
            items: BTreeMap<String, Item>,
            stair_materials: &'a [String],
        }
        let item = |(name, counts): (String, [i64; 4])| {
            let unit_price = json(prices.get(&name));
            (name, Item { count: counts[0], unit_price })
        };
        pretty(&Brief {
            budget: json(self.current.cost(prices) * TARGET),
            dimensions_xyz: self.area.size().to_array(),
            example: example.file(),
            flat_materials: materials(false),
            instruction: "Return only a JSON object following example. Choose roof gable or hip using \
                          stair_materials, roof flat or floor plain, border or checker using \
                          flat_materials. Trim must use flat_materials. Aim for 30% savings.",
            items: self.items().into_iter().map(item).collect(),
            stair_materials: materials(true),
        })
    }
}
/// Whole numbers without ".0".
fn json(n: f64) -> serde_json::Number {
    let whole = n.fract() == 0.0 && n.abs() < 9e15;
    let exact = if whole { None } else { serde_json::Number::from_f64(n) };
    exact.unwrap_or_else(|| (n as i64).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BORDER: &str = r#"{"format":"strata-option-1","type":"floor","shape":"border","material":"minecraft:stone","trim":"minecraft:bricks"}"#;

    fn floor() -> (World, Area) {
        let area = Area::new(Pos::ZERO, Pos::new(6, 0, 4));
        let mut w = World::default();
        area.cells().for_each(|p| w.put(p, block("diamond_block")).unwrap());
        w.selection = Some(area);
        (w, area)
    }

    #[test]
    fn costs_and_target() {
        let (w, area) = floor();
        assert_eq!(Mode::suggested(area), Mode::Floor);
        let c = Comparison::new(&w, area, Mode::Floor, Proposal::defaults(Mode::Floor)).unwrap();
        let mut prices = Prices::default();
        prices.set("minecraft:diamond_block", 10.0);
        assert_eq!(c.heading(&prices), "30% saving target   ·   245.00 units or less");
        let rows = c.rows(&prices);
        assert_eq!(rows[0].cells, ["Current", "35", "1", "0", "350.00", "—"]);
        assert_eq!(rows[1].cells, ["Plain", "35", "1", "0", "35.00", "-90.0%"]);
        assert_eq!(rows[1].tooltip, "35 blocks across 1 occupied layer");
        assert!(rows[1].saves && !rows[0].saves);
        assert_eq!(rows[3].cells[..3], ["Checker", "35", "2"]);
        assert_eq!(c.items()[1], ("minecraft:diamond_block".into(), [35, 0, 0, 0]));
        let text = "Replace 7 × 1 × 5 at 0  0  0. New top at Y 0.\n0 added   ·   35 replaced   ·   0 removed";
        assert_eq!(c.describe(&w, 1).unwrap(), text);
        assert!(
            Comparison::new(
                &w,
                Area::new(Pos::ZERO, Pos::new(1, 0, 4)),
                Mode::Floor,
                Proposal::defaults(Mode::Floor)
            )
            .is_err()
        );
    }
    #[test]
    fn an_empty_area_costs_nothing() {
        let area = Area::new(Pos::ZERO, Pos::new(4, 0, 4));
        let c =
            Comparison::new(&World::default(), area, Mode::Floor, Proposal::defaults(Mode::Floor)).unwrap();
        let prices = Prices::default();
        assert_eq!(c.heading(&prices), "30% saving target   ·   0.00 units or less");
        let rows = c.rows(&prices);
        assert_eq!((rows[0].cells[4].as_str(), rows[1].cells[5].as_str()), ("0.00", "—"));
    }
    #[test]
    fn strict_proposals() {
        let p = Proposal::parse(BORDER).unwrap();
        assert_eq!(
            (p.mode, p.shape, &*p.material, &*p.trim),
            (Mode::Floor, 1, "minecraft:stone", "minecraft:bricks")
        );
        assert_eq!(Proposal::parse(&p.json()).unwrap(), p);
        assert_eq!(
            p.json(),
            "{\n    \"format\": \"strata-option-1\",\n    \"material\": \"minecraft:stone\",\n    \"shape\": \"border\",\n    \"trim\": \"minecraft:bricks\",\n    \"type\": \"floor\"\n}\n"
        );
        let schema = "Use the exact schema and the allowed shape and material IDs from the brief.";
        let fields = "Use five plain string fields in a JSON object up to 4 KiB.";
        for (text, error) in [
            (BORDER.replace("minecraft:stone", "minecraft:command_block"), schema),
            (BORDER.replace("minecraft:stone", "minecraft:oak_stairs"), schema),
            (BORDER.replace("border", "hip"), schema),
            (BORDER.replace("option-1", "option-2"), schema),
            (BORDER.replace("trim", "type"), schema),
            (BORDER.replace('}', ""), schema),
            (BORDER.replace('}', ",\"x\":123}"), fields),
            (BORDER.replace("stone", "st\\u006fne"), fields),
            (BORDER.to_owned() + &" ".repeat(4096), fields),
            (String::new(), fields),
        ] {
            assert_eq!(Proposal::parse(&text).unwrap_err().0, error, "{text}");
        }
        for mode in Mode::ALL {
            Proposal::defaults(mode).iter().for_each(|p| p.check().unwrap());
        }
        assert!(materials(true).is_sorted() && materials(false).is_sorted());
    }
    #[test]
    fn apply_and_undo() {
        let (mut w, area) = floor();
        let mut c = Comparison::new(&w, area, Mode::Floor, Proposal::defaults(Mode::Floor)).unwrap();
        let mut p = Proposal::parse(BORDER).unwrap();
        p.trim = "minecraft:granite".into();
        c.set(p).unwrap();
        let mut prices = Prices::read(&w);
        prices.set("minecraft:diamond_block", 10.0);
        w.edit("Apply design option", |w| c.apply(w, 2, &prices)).unwrap();
        assert_eq!((w.get(Pos::ZERO), w.get(Pos::new(1, 0, 1))), (block("granite"), block("stone")));
        assert_eq!(Prices::read(&w).get("minecraft:diamond_block"), 10.0);
        assert_eq!(Prices::read(&w).get("minecraft:stone"), 1.0);
        w.undo();
        assert_eq!(w.get(Pos::ZERO), block("diamond_block"));
        assert!(w.extensions.is_empty());

        let c = Comparison::new(&w, area, Mode::Roof, Proposal::defaults(Mode::Roof)).unwrap();
        assert!(c.rows(&prices)[1].cells[3].parse::<i32>().unwrap() > 0);
        assert_eq!(c.options[0].estimate.front.len(), 7);
        w.edit("Apply design option", |w| c.apply(w, 1, &prices)).unwrap();
        assert_eq!(w.bounds().size(), Pos::new(7, 4, 5));
        assert_eq!(w.get(Pos::ZERO).prop("facing"), "east");
        assert_eq!(w.selection, Some(w.bounds()));
    }
    #[test]
    fn refusals_name_the_lowest_cell() {
        let (mut w, area) = floor();
        let c = Comparison::new(&w, area, Mode::Roof, Proposal::defaults(Mode::Roof)).unwrap();
        for p in [Pos::new(4, 2, 1), Pos::new(3, 1, 4), Pos::new(5, 1, 0)] {
            w.put(p, block("stone")).unwrap();
        }
        let error = "An existing block above the selection obstructs this roof at 5  1  0.";
        assert_eq!(c.describe(&w, 1).unwrap_err().0, error);
        assert!(c.check(&w, 3).is_ok(), "a flat roof stays inside");
        w.put_with(Pos::new(2, 0, 2), block("chest"), Some(Tag::default().into())).unwrap();
        let error = "The replacement would remove block data at 2  0  2. Exclude it first.";
        assert_eq!(c.check(&w, 3).unwrap_err().0, error);
        w.put(Pos::new(2, 0, 2), Id::AIR).unwrap();
        let mut stand = Tag::map([("id", "minecraft:armor_stand".into())]);
        stand.set("Pos", Tag::list([1.5, 0.0, 1.5].map(Tag::Double).to_vec()));
        w.entities_mut().push(stand);
        assert!(c.check(&w, 3).unwrap_err().0.starts_with("This area contains an entity."));
    }
    #[test]
    fn a_brief_for_a_design_tool() {
        let (w, area) = floor();
        let c = Comparison::new(&w, area, Mode::Floor, Proposal::defaults(Mode::Floor)).unwrap();
        let mut prices = Prices::default();
        prices.set("minecraft:diamond_block", 2.5);
        let text = c.brief(&prices, &c.options[0].proposal);
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["dimensions_xyz"], serde_json::json!([7, 1, 5]));
        assert_eq!(
            json["items"]["minecraft:diamond_block"],
            serde_json::json!({"count": 35, "unit_price": 2.5})
        );
        assert_eq!(json["items"]["minecraft:stone"], serde_json::json!({"count": 0, "unit_price": 1}));
        assert!(text.contains("\"unit_price\": 1\n"), "{text}");
        assert!(text.starts_with("{\n    \"budget\": 61.2"), "{text}");
        assert_eq!(Proposal::parse(&json["example"].to_string()).unwrap(), c.options[0].proposal);
    }
}
