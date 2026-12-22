//! Light given off by blocks, as in Java 26.3.

use strata_core::Id;

/// 0 to 15. Lit furnaces and the like count with the state they are in.
pub fn emission(id: Id) -> u8 {
    let Some(name) = id.base().strip_prefix("minecraft:") else { return 0 };
    let prop = |key: &str| id.prop(key);
    let number = |key: &str, default: u32| prop(key).parse().unwrap_or(default).min(15);
    if prop("lit") == "false" {
        return 0;
    }
    let level = match name {
        "light" => number("level", 0),
        "respawn_anchor" => number("charges", 0) * 15 / 4,
        "sea_pickle" if prop("waterlogged") == "true" => 3 * (1 + number("pickles", 0)),
        "cave_vines" | "cave_vines_plant" if prop("berries") == "true" => 14,
        "glow_lichen" => {
            let grown = ["up", "down", "north", "south", "east", "west"].iter().any(|s| prop(s) == "true");
            if grown { 7 } else { 0 }
        }
        "vault" if prop("vault_state") == "inactive" => 6,
        "vault" => 12,
        "trial_spawner" => match prop("trial_spawner_state") {
            "inactive" | "cooldown" => 0,
            "waiting_for_players" => 4,
            _ => 8,
        },
        _ if name.ends_with("candle") || name.ends_with("candle_cake") => 3 * number("candles", 1),
        _ if name.ends_with("copper_bulb") => {
            let ages = [("exposed", 12), ("weathered", 8), ("oxidized", 4)];
            ages.iter().find(|(age, _)| name.contains(age)).map_or(15, |(_, level)| *level)
        }
        _ if name.ends_with("copper_lantern") || name.ends_with("froglight") => 15,
        "lantern" | "sea_lantern" | "shroomlight" | "lava" | "fire" | "glowstone" | "jack_o_lantern"
        | "lava_cauldron" | "end_portal" | "beacon" | "end_gateway" | "conduit" | "campfire"
        | "redstone_lamp" => 15,
        "torch" | "wall_torch" | "copper_torch" | "copper_wall_torch" | "end_rod" => 14,
        "furnace" | "blast_furnace" | "smoker" => 13,
        "nether_portal" => 11,
        "soul_torch" | "soul_wall_torch" | "soul_lantern" | "soul_campfire" | "soul_fire"
        | "crying_obsidian" => 10,
        "redstone_ore" | "deepslate_redstone_ore" => 9,
        "redstone_torch" | "redstone_wall_torch" | "enchanting_table" | "ender_chest" => 7,
        "sculk_catalyst" => 6,
        "amethyst_cluster" => 5,
        "large_amethyst_bud" => 4,
        "magma_block" => 3,
        "medium_amethyst_bud" | "firefly_bush" => 2,
        "brown_mushroom"
        | "brewing_stand"
        | "end_portal_frame"
        | "dragon_egg"
        | "small_amethyst_bud"
        | "sculk_sensor"
        | "calibrated_sculk_sensor" => 1,
        _ => 0,
    };
    level.min(15) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    #[test]
    fn levels() {
        for (name, level) in [
            ("lantern", 15),
            ("torch", 14),
            ("furnace", 0),
            ("furnace[lit=true]", 13),
            ("redstone_lamp", 0),
            ("soul_lantern", 10),
            ("stone", 0),
            ("light[level=7]", 7),
            ("light[level=900]", 15),
            ("white_candle[candles=3,lit=true]", 9),
            ("white_candle[candles=3]", 0),
            ("candle_cake[lit=true]", 3),
            ("respawn_anchor[charges=3]", 11),
            ("sea_pickle[pickles=2,waterlogged=true]", 9),
            ("sea_pickle[pickles=2,waterlogged=false]", 0),
            ("cave_vines[berries=true]", 14),
            ("waxed_weathered_copper_bulb[lit=true]", 8),
            ("copper_bulb", 0),
            ("exposed_copper_lantern", 15),
            ("glow_lichen[waterlogged=true]", 0),
            ("glow_lichen[down=true]", 7),
            ("vault", 6),
            ("trial_spawner[trial_spawner_state=active]", 8),
            ("trial_spawner", 0),
            ("trial_spawner[trial_spawner_state=waiting_for_players]", 4),
            ("trial_spawner[trial_spawner_state=ejecting_reward]", 8),
            ("some_mod:torch", 0),
        ] {
            assert_eq!(emission(block(name)), level, "{name}");
        }
    }
}
