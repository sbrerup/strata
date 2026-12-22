//! The blocks a builder can choose from.

use std::sync::LazyLock;
use strata_core::block::registry;
use strata_core::{Id, block};

const FIRST: &str = "grass_block dirt stone cobblestone stone_bricks oak_planks spruce_planks birch_planks \
    dark_oak_planks cherry_planks oak_log spruce_log birch_log dark_oak_log cherry_log \
    oak_leaves spruce_leaves birch_leaves cherry_leaves moss_block sand sandstone bricks \
    terracotta red_sandstone smooth_stone andesite diorite granite deepslate glass \
    white_concrete quartz_block calcite snow_block copper_block exposed_copper weathered_copper \
    oxidized_copper prismarine emerald_block diamond_block gold_block iron_block coal_block \
    sea_lantern glowstone bookshelf crafting_table barrel obsidian netherrack nether_bricks \
    blackstone end_stone water lava lantern torch poppy";

/// The block library: common materials first, then every other block by name.
pub fn catalog() -> &'static [Id] {
    static ALL: LazyLock<Vec<Id>> = LazyLock::new(|| {
        let first: Vec<&str> = FIRST.split_whitespace().filter(|n| registry().contains_key(*n)).collect();
        let hidden = |n: &str| matches!(n, "air" | "cave_air" | "void_air" | "moving_piston");
        let rest = registry().keys().map(String::as_str).filter(|n| !hidden(n) && !first.contains(n));
        first.iter().copied().chain(rest).map(block).collect()
    });
    &ALL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library() {
        let all = catalog();
        assert_eq!(all.len(), 1282);
        assert_eq!(all[..3], [block("grass_block"), block("dirt"), block("stone")]);
        assert_eq!(all[59].short(), "poppy");
        assert!(all[60..].windows(2).all(|w| w[0].name() < w[1].name()));
    }
}
