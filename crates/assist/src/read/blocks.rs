//! Which blocks an agent can name, draw and search for.

use serde_json::{Value, json};
use std::cell::Cell;
use strata_core::block::{Props, base, properties, registry, state};
use strata_core::connect::supports_face;
use strata_core::support::name_problem;
use strata_core::{DIRS, Id, Result, block, fail};

/// Stand for the states of a map or a pattern. A period is an empty cell.
pub const SYMBOLS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

const MATERIALS: &str = "amethyst_block ancient_debris andesite bamboo_block bamboo_mosaic basalt blackstone \
    bone_block bricks calcite chiseled_cinnabar chiseled_deepslate chiseled_polished_blackstone \
    chiseled_quartz_block chiseled_red_sandstone chiseled_sandstone chiseled_sulfur chiseled_tuff cinnabar \
    clay coal_block cobbled_deepslate cobblestone copper_block crimson_stem crying_obsidian \
    cut_red_sandstone cut_sandstone dark_prismarine deepslate diamond_block diorite dirt emerald_block \
    end_stone gilded_blackstone glass glass_pane glowstone gold_block granite grass_block honeycomb_block \
    iron_block lapis_block moss_block mossy_cobblestone mud netherite_block netherrack obsidian packed_mud \
    pale_moss_block polished_andesite polished_basalt polished_blackstone polished_cinnabar \
    polished_deepslate polished_diorite polished_granite polished_sulfur polished_tuff prismarine \
    purpur_block quartz_block raw_copper_block raw_gold_block raw_iron_block red_sandstone resin_block \
    sandstone sea_lantern shroomlight smooth_basalt smooth_quartz smooth_red_sandstone smooth_sandstone \
    smooth_stone snow_block stone stripped_bamboo_block stripped_crimson_stem stripped_warped_stem sulfur \
    terracotta tinted_glass tuff warped_stem waxed_copper_block";
const MATERIAL_ENDINGS: [&str; 19] = [
    "_bars",
    "_bricks",
    "_concrete",
    "_copper",
    "_fence",
    "_grate",
    "_hyphae",
    "_log",
    "_pillar",
    "_planks",
    "_slab",
    "_stained_glass",
    "_stained_glass_pane",
    "_stairs",
    "_terracotta",
    "_tiles",
    "_wall",
    "_wood",
    "_wool",
];
const DECORATIONS: &str = "allium azalea azure_bluet blue_ice blue_orchid bookshelf brown_mushroom bush cactus \
    cactus_flower cake candle carved_pumpkin closed_eyeblossom coal_ore coarse_dirt cobweb copper_ore \
    copper_torch copper_wall_torch cornflower crafting_table crimson_fungus crimson_nylium crimson_roots \
    dandelion dead_bush deepslate_coal_ore deepslate_copper_ore deepslate_diamond_ore \
    deepslate_emerald_ore deepslate_gold_ore deepslate_iron_ore deepslate_lapis_ore diamond_ore dirt_path \
    dried_kelp_block dripstone_block emerald_ore end_rod fern firefly_bush flower_pot flowering_azalea \
    gold_ore golden_dandelion gravel hanging_roots hay_block ice iron_ore ladder lantern lapis_ore \
    lily_of_the_valley lily_pad mangrove_roots melon muddy_mangrove_roots mycelium nether_gold_ore \
    nether_quartz_ore nether_sprouts nether_wart_block open_eyeblossom oxeye_daisy packed_ice \
    pale_hanging_moss pink_petals podzol poppy pumpkin red_mushroom red_sand red_shrub rooted_dirt sand \
    short_dry_grass short_grass snow soul_sand soul_soil soul_torch soul_wall_torch spore_blossom torch \
    torchflower vine wall_torch warped_fungus warped_nylium warped_roots warped_wart_block wildflowers";
const DECORATION_ENDINGS: [&str; 14] = [
    "_bed",
    "_candle",
    "_carpet",
    "_chain",
    "_concrete_powder",
    "_coral_block",
    "_door",
    "_fence_gate",
    "_froglight",
    "_lantern",
    "_leaves",
    "_sapling",
    "_trapdoor",
    "_tulip",
];

fn plain(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}
fn listed(id: &str, names: &'static str, endings: &[&str]) -> bool {
    registry().contains_key(id)
        && (names.split_whitespace().any(|n| n == id) || endings.iter().any(|e| id.ends_with(e)))
}
/// Whether whole structures can be made of a block. No containers, fluids or technical
/// blocks. The prefix is optional.
pub fn is_material(id: &str) -> bool {
    listed(plain(id), MATERIALS, &MATERIAL_ENDINGS)
}
/// Whether a drawing may use a block: every material, and the usual decorations.
pub fn is_drawable(id: &str) -> bool {
    let id = plain(id);
    id == "air"
        || is_material(id)
        || listed(id, DECORATIONS, &DECORATION_ENDINGS)
        || (id.starts_with("potted_") && registry().contains_key(id))
}
/// The full id of a building material, or why it is not one.
pub fn material(id: &str) -> Result<String> {
    let id = plain(id);
    if !is_material(id) {
        fail!("Unsupported building material: {}", super::cut(id, 80));
    }
    Ok(format!("minecraft:{id}"))
}
/// Materials of one shape can replace each other: `_stairs`, `_slab` and so on, or `solid`.
pub fn shape_class(id: &str) -> &'static str {
    const SHAPES: [&str; 12] = [
        "_slab", "_stairs", "_log", "_wood", "_fence", "_wall", "_pane", "_stem", "_hyphae", "_pillar",
        "_bars", "_grate",
    ];
    SHAPES.into_iter().find(|s| id.ends_with(s)).unwrap_or("solid")
}

/// The full name of a state that somebody wrote, with its properties in order. Refuses
/// anything Minecraft does not know, and registers nothing.
pub fn valid_state(name: &str) -> Result<String> {
    let word = |s: &str| !s.is_empty() && s.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'_'));
    let pair = |s: &str| s.split_once('=').is_some_and(|(k, v)| word(k) && word(v));
    let (id, inside) = match name.split_once('[') {
        Some((id, rest)) => (id, rest.strip_suffix(']')),
        None => (name, Some("")),
    };
    let props = properties(name);
    let fine = word(plain(id))
        && inside.is_some_and(|s| if name.contains('[') { s.split(',').all(pair) } else { true })
        && name.matches('=').count() == props.len();
    if !fine {
        fail!("Use a block ID with optional unique properties, e.g. oak_stairs[facing=west,half=top].");
    }
    let name = state(name, &props);
    if name != "minecraft:air"
        && let Some(problem) = name_problem(&name)
    {
        fail!("{problem} for {}. Use lookup_blocks for allowed values.", base(&name));
    }
    Ok(name)
}

/// Finds a block in any state, or only in those with the properties given. Defaults that
/// a file leaves out count too.
pub struct Filter {
    /// The full id without properties.
    pub id: String,
    pub required: Props,
    // Neighbors are mostly the same block.
    last: Cell<(Id, bool)>,
}
impl Filter {
    pub fn new(query: &str) -> Result<Self> {
        let query = if query.contains(['[', ']']) { valid_state(query)? } else { query.to_owned() };
        let id = base(&query);
        let id = if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") };
        Ok(Self { id, required: properties(&query), last: Cell::new((Id::AIR, false)) })
    }
    /// Never true for air.
    pub fn matches(&self, id: Id) -> bool {
        let (last, hit) = self.last.get();
        if id == last {
            return hit;
        }
        let hit = id.base() == self.id && self.required.iter().all(|(k, v)| id.prop(k) == v);
        self.last.set((id, hit));
        hit
    }
}

/// Answers `lookup_blocks`.
pub fn lookup(args: &Value) -> Result<Value> {
    let Some(queries) = args.get("queries") else {
        return find(args["query"].as_str().unwrap_or(""), args);
    };
    if args.get("query").is_some() {
        fail!("Use either query or queries.");
    }
    let each = queries.as_array().into_iter().flatten().map(|q| find(q.as_str().unwrap_or(""), args));
    Ok(json!({ "results": each.collect::<Result<Vec<_>>>()? }))
}
fn find(query: &str, args: &Value) -> Result<Value> {
    let query = query.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let words: Vec<_> = plain(&query).split_whitespace().collect();
    if words.is_empty() {
        fail!("Enter a block ID or search terms such as oak stairs.");
    }
    let name = words.join("_");
    let id = base(&name);
    if let Some(states) = registry().get(id) {
        let mut out = json!({
            "id": id, "draw": is_drawable(id), "material": is_material(id), "states": states,
        });
        if name.contains('[') {
            match valid_state(&name) {
                Ok(state) => out["state"] = plain(&state).into(),
                Err(e) => out["error"] = e.0.into(),
            }
            out["valid_state"] = out.get("state").is_some().into();
        }
        if is_material(id) {
            out["shape"] = shape_class(id).into();
            out["solid_top"] = supports_face(block(id), DIRS[2]).into();
        }
        return Ok(out);
    }
    let page = super::Page::of(args, 16);
    let all: Vec<_> = registry().keys().filter(|id| words.iter().all(|w| id.contains(w))).collect();
    let shown: Vec<_> = all.iter().skip(page.offset).take(page.limit).collect();
    let mut out = json!({ "matches": shown });
    page.close(&mut out, shown.len(), all.len());
    Ok(out)
}
