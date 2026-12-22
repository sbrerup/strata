//! What a build takes in survival: items to gather, blocks placed and extra steps.

use crate::manifest::furnishing_tasks;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::LazyLock;
use strata_core::block::title;
use strata_core::support::state_problem;
use strata_core::{Area, Id, Result, World};

/// Amounts by full item or block name, or by instruction.
pub type Counts = BTreeMap<String, i64>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Materials {
    /// Items to gather. Doors, beds and tall plants count once, on the cell that places them.
    pub inventory: Counts,
    /// Occupied cells, all states of a block together.
    pub blocks: Counts,
    /// Extra steps and the cells each one affects.
    pub actions: Counts,
    /// A block to equip for each item. Some items, such as seeds, have no block of their own.
    pub sources: BTreeMap<String, Id>,
}

struct Items {
    aliases: BTreeMap<String, String>,
    stacks: BTreeMap<String, i64>,
}
static ITEMS: LazyLock<Items> = LazyLock::new(|| {
    let json: serde_json::Value =
        serde_json::from_str(include_str!("../../core/data/items.json")).expect("bundled item data");
    let fields = |key: &str| json[key].as_object().cloned().unwrap_or_default();
    let text = |v: serde_json::Value| v.as_str().unwrap_or("air").to_owned();
    Items {
        aliases: fields("aliases").into_iter().map(|(k, v)| (k, text(v))).collect(),
        stacks: fields("stacks").into_iter().map(|(k, v)| (k, v.as_i64().unwrap_or(64))).collect(),
    }
});

/// How many of an item fit in one slot, by its full name.
pub fn stack_limit(item: &str) -> i64 {
    let name = item.strip_prefix("minecraft:").unwrap_or(item);
    ITEMS.stacks.get(name).copied().unwrap_or(64)
}
/// "minecraft:oak_door" → "Oak Door". Names from mods stay as they are.
pub fn pretty_name(name: &str) -> String {
    name.strip_prefix("minecraft:").map_or_else(|| name.to_owned(), title)
}
pub use strata_core::{amount, number};
/// Cells of each state in an area.
pub fn count_states(w: &World, area: Area) -> BTreeMap<Id, i64> {
    let mut counts: FxHashMap<Id, i64> = FxHashMap::default();
    let mut last = (Id::AIR, 0);
    w.visit(area, |_, id| {
        // Neighbors are mostly the same block, so count runs.
        if id == last.0 {
            last.1 += 1;
        } else {
            *counts.entry(last.0).or_default() += last.1;
            last = (id, 1);
        }
    });
    *counts.entry(last.0).or_default() += last.1;
    counts.remove(&Id::AIR);
    counts.into_iter().collect()
}

impl Materials {
    /// The design in an area. For a design on a survey, see `delivery::materials`.
    pub fn of(w: &World, area: Area) -> Self {
        Self::of_states(count_states(w, area))
    }
    pub fn of_states(counts: impl IntoIterator<Item = (Id, i64)>) -> Self {
        let mut all = Self::default();
        for (id, count) in counts {
            if !id.is_air() && count > 0 {
                all.add(id, count);
            }
        }
        all
    }
    fn action(&mut self, text: String, count: i64) {
        *self.actions.entry(text).or_default() += count;
    }
    fn item(&mut self, name: &str, id: Id, count: i64) {
        let key = format!("minecraft:{name}");
        // Prefer the item's own block, then the first name, whatever the order of the cells.
        let rank = |id: Id| (id.base() != key, id.name());
        let source = self.sources.entry(key.clone()).or_insert(id);
        if rank(id) < rank(*source) {
            *source = id;
        }
        *self.inventory.entry(key).or_default() += count;
    }
    fn add(&mut self, id: Id, count: i64) {
        *self.blocks.entry(id.base().to_owned()).or_default() += count;
        if state_problem(id).is_some() {
            return self.action(format!("Verify item for {}", id.base()), count);
        }
        let (name, props) = (id.short(), id.props());
        // The whole item belongs to the placing cell, so layers add up to the project.
        if id.prop("half") == "upper" || id.prop("part") == "head" {
            return;
        }
        if id.prop("waterlogged") == "true" {
            self.action("Waterlog after placement".into(), count);
        }
        match name {
            "water" | "lava" if id.prop("level") == "0" => {
                return self.action(format!("Fill {name} source cells"), count);
            }
            "water" | "lava" => return self.action(format!("Allow {name} to flow"), count),
            "farmland" | "dirt_path" => {
                self.item("dirt", id, count);
                let step =
                    if name == "farmland" { "Till dirt with a hoe" } else { "Make paths with a shovel" };
                return self.action(step.into(), count);
            }
            "attached_melon_stem" => return self.item("melon_seeds", id, count),
            "attached_pumpkin_stem" => return self.item("pumpkin_seeds", id, count),
            "bamboo_sapling" => return self.item("bamboo", id, count),
            _ => {}
        }
        if let Some(plant) = name.strip_prefix("potted_") {
            self.item("flower_pot", id, count);
            let plant = if plant.ends_with("azalea_bush") { &plant[..plant.len() - 5] } else { plant };
            return self.item(plant, id, count);
        }
        if let Some(candle) = name.strip_suffix("_cake").filter(|c| c.ends_with("candle")) {
            self.item("cake", id, count);
            return self.item(candle, id, count);
        }
        if let Some(contents) = name.strip_suffix("_cauldron") {
            self.action(format!("Fill cauldrons with {}", contents.replace('_', " ")), count);
        }
        let item = ITEMS.aliases.get(name).map_or(name, String::as_str);
        if item == "air" {
            return self.action(format!("Check placement method for {}", pretty_name(id.base())), count);
        }
        let double = id.prop("type") == "double" && name.ends_with("_slab");
        let several = ["candles", "pickles", "eggs", "layers", "flower_amount", "segment_amount"];
        let each = several.iter().rev().find_map(|k| props.get(*k)?.parse().ok());
        self.item(item, id, count * each.unwrap_or(if double { 2 } else { 1 }));
    }
}

/// The three lists of the "Material list" dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaterialView {
    Inventory,
    Placed,
    Actions,
}
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialRow {
    /// Full item or block name, or the instruction.
    pub key: String,
    pub count: i64,
    /// Text of each column. The first is the readable name.
    pub cells: Vec<String>,
    /// The block to equip, with an icon to show.
    pub source: Option<Id>,
}
impl MaterialView {
    pub const ALL: [Self; 3] = [Self::Inventory, Self::Placed, Self::Actions];

    pub fn label(self) -> &'static str {
        match self {
            Self::Inventory => "Inventory estimate",
            Self::Placed => "Placed blocks",
            Self::Actions => "Actions",
        }
    }
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Inventory => &["Item", "Quantity", "Stack size", "Full stacks + extra", "Slots"],
            Self::Placed => &["Block", "Count", "Stacks of 64 + extra"],
            Self::Actions => &["Action", "Affected cells"],
        }
    }
    /// Shown instead of an empty table.
    pub fn empty_text(self) -> &'static str {
        match self {
            Self::Inventory => "No estimated items here. Check Actions for special blocks.",
            Self::Placed => "No blocks in this area",
            Self::Actions => "No special actions listed for this area",
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Self::Inventory => {
                "Estimated placement items for Java 26.3. Pairs count on the lower or foot block. Check \
                 Actions for fluids, soil and unresolved items. Double-click to use a source block."
            }
            Self::Placed => {
                "Counts occupied cells, combining all states of each block. Double-click to use a block."
            }
            Self::Actions => "Counts refer to affected cells. Buckets and tools can be reused.",
        }
    }
    /// Suggested name of the exported file.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Inventory => "inventory.csv",
            Self::Placed => "materials.csv",
            Self::Actions => "actions.csv",
        }
    }
}

fn slots(count: i64, size: i64) -> i64 {
    (count + size - 1) / size
}
impl Materials {
    fn counts(&self, view: MaterialView) -> &Counts {
        match view {
            MaterialView::Inventory => &self.inventory,
            MaterialView::Placed => &self.blocks,
            MaterialView::Actions => &self.actions,
        }
    }
    /// Most frequent first, then by name.
    pub fn sorted(&self, view: MaterialView) -> Vec<(&str, i64)> {
        let mut rows: Vec<_> = self.counts(view).iter().map(|(k, n)| (k.as_str(), *n)).collect();
        rows.sort_by_key(|(_, n)| -n);
        rows
    }
    pub fn rows(&self, view: MaterialView) -> Vec<MaterialRow> {
        let row = |(key, n): (&str, i64)| {
            let size = if view == MaterialView::Inventory { stack_limit(key) } else { 64 };
            let stacks = format!("{} + {}", number(n / size), number(n % size));
            let (name, count) = (pretty_name(key), number(n));
            let (cells, source) = match view {
                MaterialView::Inventory => {
                    let used = number(slots(n, size));
                    (vec![name, count, number(size), stacks, used], self.sources.get(key).copied())
                }
                MaterialView::Placed => (vec![name, count, stacks], strata_core::try_block(key).ok()),
                MaterialView::Actions => (vec![key.to_owned(), count], None),
            };
            MaterialRow { key: key.to_owned(), count: n, cells, source }
        };
        self.sorted(view).into_iter().map(row).collect()
    }
    /// "12 slots", "210 blocks" or "3 actions"
    pub fn summary(&self, view: MaterialView) -> String {
        let counts = self.counts(view);
        match view {
            MaterialView::Inventory => {
                amount(counts.iter().map(|(k, n)| slots(*n, stack_limit(k))).sum(), "slot")
            }
            MaterialView::Placed => amount(counts.values().sum(), "block"),
            MaterialView::Actions => amount(counts.len() as i64, "action"),
        }
    }
    /// Shulker boxes that hold all items, one kind to a slot.
    pub fn shulkers(&self) -> i64 {
        let used = self.inventory.iter().map(|(k, n)| slots(*n, stack_limit(k))).sum();
        slots(used, 27)
    }
    pub fn csv(&self, view: MaterialView) -> String {
        let mut out = String::from(match view {
            MaterialView::Inventory => "item,count,stack_size,full_stacks,remainder,slots\n",
            MaterialView::Placed => "block,count,stacks_of_64\n",
            MaterialView::Actions => "action,affected_cells\n",
        });
        for (key, n) in self.sorted(view) {
            out += &match view {
                MaterialView::Inventory => {
                    let size = stack_limit(key);
                    format!("{key},{n},{size},{},{},{}\n", n / size, n % size, slots(n, size))
                }
                MaterialView::Placed => format!("{key},{n},{}\n", slots(n, 64)),
                MaterialView::Actions => format!("\"{}\",{n}\n", key.replace('"', "\"\"")),
            };
        }
        out
    }
    /// The list as plain text, for the clipboard: "130  Oak Planks    2 + 2".
    pub fn text(&self, view: MaterialView) -> String {
        let rows = self.rows(view);
        let width = rows.iter().map(|r| r.cells[1].len()).max().unwrap_or(0);
        let mut out = String::new();
        for r in &rows {
            let stacks = match view {
                MaterialView::Inventory => format!("    {} of {}", r.cells[3], r.cells[2]),
                MaterialView::Placed => format!("    {}", r.cells[2]),
                MaterialView::Actions => String::new(),
            };
            out += &format!("{:>width$}  {}{stacks}\n", r.cells[1], r.cells[0]);
        }
        out
    }
}

/// Items that furnishing a build takes besides its blocks: frames, stands and paintings,
/// what they hold or wear, and the contents of containers.
pub fn furnishing_items(w: &World, area: Area) -> Result<Counts> {
    let mut items = Counts::new();
    for task in furnishing_tasks(w, Some(area), usize::MAX)? {
        // Displays only come from commands.
        let item = match task.category {
            "Object" => !task.item.ends_with("_display"),
            category => ["Stock", "Equipment", "Display item"].contains(&category),
        };
        if item {
            *items.entry(task.item).or_default() += i64::from(task.quantity);
        }
    }
    Ok(items)
}

/// An area that a list or check covers, with its name in the scope box.
#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    pub label: String,
    pub area: Area,
}
/// The choices for materials and checks. The first is the default. `axis` and `depth`
/// describe the current workplane.
pub fn scopes(w: &World, axis: usize, depth: i32) -> Vec<Scope> {
    let bounds = w.bounds();
    let mut layer = bounds;
    layer.lo[axis] = depth;
    layer.hi[axis] = depth;
    let selection = w.selection.map(|area| Scope { label: "Selection".into(), area });
    let letter = ["X", "Y", "Z"][axis];
    selection
        .into_iter()
        .chain([
            Scope { label: "Whole project".into(), area: bounds },
            Scope { label: format!("Current layer  ·  {letter} = {depth}"), area: layer },
        ])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Pos, block};

    fn world(cells: &[(i32, i32, &str)]) -> World {
        let mut w = World::default();
        for (x, y, name) in cells {
            w.put(Pos::new(*x, *y, 0), block(name)).unwrap();
        }
        w
    }

    #[test]
    fn items_for_special_blocks() {
        let w = world(&[
            (0, 0, "oak_door"),
            (0, 1, "oak_door[half=upper]"),
            (1, 0, "oak_slab[type=double]"),
            (2, 0, "red_bed[facing=east]"),
            (3, 0, "red_bed[facing=east,part=head]"),
            (4, 0, "oak_sign"),
            (5, 0, "oak_wall_sign[facing=north]"),
            (6, 0, "torch"),
            (7, 0, "wall_torch[facing=north]"),
            (8, 0, "snow[layers=5]"),
            (9, 0, "candle[candles=3]"),
            (10, -1, "farmland"),
            (10, 0, "wheat[age=7]"),
            (11, 0, "water"),
            (12, 0, "potted_poppy"),
            (13, 0, "spruce_slab[waterlogged=true]"),
        ]);
        let all = Materials::of(&w, w.bounds());
        let expected = [
            ("candle", 3),
            ("dirt", 1),
            ("flower_pot", 1),
            ("oak_door", 1),
            ("oak_sign", 2),
            ("oak_slab", 2),
            ("poppy", 1),
            ("red_bed", 1),
            ("snow", 5),
            ("spruce_slab", 1),
            ("torch", 2),
            ("wheat_seeds", 1),
        ];
        let inventory: Vec<_> = all.inventory.iter().map(|(k, n)| (&k[10..], *n)).collect();
        assert_eq!(inventory, expected);
        assert_eq!((all.blocks["minecraft:oak_door"], all.blocks["minecraft:oak_slab"]), (2, 1));
        let actions: Vec<_> = all.actions.keys().map(String::as_str).collect();
        assert_eq!(actions, ["Fill water source cells", "Till dirt with a hoe", "Waterlog after placement"]);
        assert_eq!(
            ["oak_sign", "red_bed", "oak_slab"].map(|n| stack_limit(&format!("minecraft:{n}"))),
            [16, 1, 64]
        );
        assert!(Materials::of(&w, Area::at(Pos::Y)).inventory.is_empty(), "the lower half pays for a door");
        assert_eq!(all.sources["minecraft:torch"], block("torch"), "the item's own block comes first");
        assert_eq!(all.sources["minecraft:wheat_seeds"], block("wheat[age=7]"));
    }
    #[test]
    fn rarer_blocks() {
        let one = |name: &str| {
            let all = Materials::of_states([(block(name), 3)]);
            let short = |c: &Counts| {
                c.iter().map(|(k, n)| format!("{n} {k}").replace("minecraft:", "")).collect::<Vec<_>>()
            };
            (short(&all.inventory).join(", "), short(&all.actions).join(", "))
        };
        let check = |name: &str, items: &str, actions: &str| {
            assert_eq!(one(name), (items.into(), actions.into()), "{name}")
        };
        check("red_candle_cake", "3 cake, 3 red_candle", "");
        check("candle_cake", "3 cake, 3 candle", "");
        check("potted_flowering_azalea_bush", "3 flower_pot, 3 flowering_azalea", "");
        check("potted_red_mushroom", "3 flower_pot, 3 red_mushroom", "");
        check("powder_snow_cauldron", "3 cauldron", "3 Fill cauldrons with powder snow");
        check("attached_melon_stem", "3 melon_seeds", "");
        check("bamboo_sapling", "3 bamboo", "");
        check("lava[level=3]", "", "3 Allow lava to flow");
        check("dirt_path", "3 dirt", "3 Make paths with a shovel");
        check("sea_pickle[pickles=4,waterlogged=true]", "12 sea_pickle", "3 Waterlog after placement");
        check("mod:oak_door", "", "3 Verify item for mod:oak_door");
        check("oak_log[axis=banana]", "", "3 Verify item for oak_log");
        check("nether_portal", "", "3 Check placement method for Nether Portal");
    }
    #[test]
    fn lists_and_files() {
        let mut counts = vec![(block("oak_planks"), 130), (block("bricks"), 13_344), (block("oak_sign"), 17)];
        counts.push((block("water"), 2));
        let all = Materials::of_states(counts);
        let rows = all.rows(MaterialView::Inventory);
        assert_eq!(rows[0].cells, ["Bricks", "13,344", "64", "208 + 32", "209"]);
        assert_eq!(rows[2].cells, ["Oak Sign", "17", "16", "1 + 1", "2"]);
        assert_eq!(all.summary(MaterialView::Inventory), "214 slots");
        assert_eq!(all.summary(MaterialView::Placed), "13,493 blocks");
        assert_eq!(all.summary(MaterialView::Actions), "1 action");
        assert_eq!(
            all.csv(MaterialView::Inventory),
            "item,count,stack_size,full_stacks,remainder,slots\nminecraft:bricks,13344,64,208,32,209\n\
             minecraft:oak_planks,130,64,2,2,3\nminecraft:oak_sign,17,16,1,1,2\n"
        );
        assert_eq!(
            all.csv(MaterialView::Placed),
            "block,count,stacks_of_64\nminecraft:bricks,13344,209\nminecraft:oak_planks,130,3\n\
             minecraft:oak_sign,17,1\nminecraft:water,2,1\n"
        );
        assert_eq!(all.csv(MaterialView::Actions), "action,affected_cells\n\"Fill water source cells\",2\n");
        assert!(
            all.text(MaterialView::Placed)
                .starts_with("13,344  Bricks    208 + 32\n   130  Oak Planks    2 + 2\n")
        );
        assert_eq!([number(-1_234_567), number(999), number(1000)], ["-1,234,567", "999", "1,000"]);
        let mut w = world(&[(0, 0, "stone"), (4, 3, "stone")]);
        let labels = |w: &World| scopes(w, 1, 2).into_iter().map(|s| s.label).collect::<Vec<_>>();
        assert_eq!(labels(&w), ["Whole project", "Current layer  ·  Y = 2"]);
        w.selection = Some(Area::at(Pos::ZERO));
        assert_eq!(labels(&w)[0], "Selection");
        assert_eq!(scopes(&w, 1, 2)[2].area, Area::new(Pos::new(0, 2, 0), Pos::new(4, 2, 0)));
    }
}
