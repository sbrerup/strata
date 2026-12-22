//! Material mix: replace the blocks of an area by a weighted random choice that
//! depends only on position and seed.

use crate::block::replace_state;
use crate::{Area, Id, Pos, Result, World, fail};
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;

/// One entry for each slot of the hotbar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mix {
    pub items: [Id; 9],
    pub weights: [i32; 9],
    /// Replace only blocks of this kind, in any state. Air stands for all blocks.
    pub source: Id,
    pub seed: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Blocks that each slot gets, also where nothing changes.
    pub counts: [i64; 9],
    pub changed: i64,
    /// Blocks with data and halves of a pair, which a mix leaves alone.
    pub protected: i64,
}

/// Beds, doors, tall plants and double chests, whose halves must stay together.
pub fn paired(id: Id) -> bool {
    let has = |key, value: &str| {
        id.options().and_then(|o| o.get(key)).is_some_and(|all| all.iter().any(|v| v == value))
    };
    // Stairs have halves too, but call them bottom and top.
    id.options().is_some_and(|o| o.contains_key("part"))
        || has("half", "lower")
        || (has("type", "left") && id.prop("type") != "single")
}
/// The same number for a cell however large the area is and in whatever order it is
/// visited. One round of SplitMix64 for each coordinate.
fn sample(p: Pos, seed: u32) -> u64 {
    p.to_array().into_iter().fold(u64::from(seed) << 32, |h, n| {
        let h = h.wrapping_add(0x9e37_79b9_7f4a_7c15).wrapping_add(u64::from(n as u32));
        let h = (h ^ h >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let h = (h ^ h >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^ h >> 31
    })
}
fn run(w: &World, area: Area, mix: &Mix, mut change: impl FnMut(Pos, Id)) -> Result<Outcome> {
    let mut ends = [0; 9];
    let mut total = 0;
    for ((end, item), weight) in ends.iter_mut().zip(mix.items).zip(mix.weights) {
        if weight < 0 || (weight > 0 && item.is_air()) {
            fail!("Choose occupied materials with nonnegative weights.");
        }
        if weight > 0 && paired(item) {
            fail!("{} needs a matching half. Choose a single-block material.", item.title());
        }
        total += weight as u64;
        *end = total;
    }
    if total == 0 {
        fail!("Give at least one hotbar material a weight.");
    }
    enum Kind {
        Ignored,
        Protected,
        /// What each slot makes of this state.
        Mixed([Id; 9]),
    }
    let mut kinds: FxHashMap<Id, Kind> = FxHashMap::default();
    let kind = |old: Id| {
        if !mix.source.is_air() && old.base() != mix.source.base() {
            return Kind::Ignored;
        }
        if paired(old) {
            return Kind::Protected;
        }
        let becomes = |i: usize| match (mix.weights[i] > 0, mix.items[i]) {
            (true, item) if item.base() != old.base() => replace_state(old, item),
            _ => old,
        };
        Kind::Mixed(std::array::from_fn(becomes))
    };
    let mut out = Outcome::default();
    w.visit(area, |p, old| match kinds.entry(old).or_insert_with(|| kind(old)) {
        Kind::Ignored => {}
        Kind::Mixed(states) if w.tile(p).is_none() => {
            let roll = sample(p, mix.seed) % total;
            let slot = ends.partition_point(|end| *end <= roll);
            out.counts[slot] += 1;
            if states[slot] != old {
                out.changed += 1;
                change(p, states[slot]);
            }
        }
        _ => out.protected += 1,
    });
    Ok(out)
}
/// What a mix would do. Safe to run on another thread with a snapshot.
pub fn preview_mix(w: &World, area: Area, mix: &Mix) -> Result<Outcome> {
    run(w, area, mix, |_, _| {})
}
/// Run inside an edit named "Material mix". Gives the same numbers as the preview.
pub fn apply_mix(w: &mut World, area: Area, mix: &Mix) -> Result<Outcome> {
    let mut changes = Vec::new();
    let out = run(w, area, mix, |p, id| changes.push((p, id)))?;
    changes.into_iter().try_for_each(|(p, id)| w.put(p, id))?;
    Ok(out)
}
/// The kinds of blocks in an area by name, to choose a source from.
pub fn mix_sources(w: &World, area: Area) -> Vec<&'static str> {
    let mut found = BTreeSet::new();
    let mut last = Id::AIR;
    w.visit(area, |_, id| {
        if id != last {
            found.insert(id.base());
            last = id;
        }
    });
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tag, block};
    use serde_json::Value;
    use std::sync::Arc;

    #[test]
    fn same_as_before() {
        let cases: Value = serde_json::from_str(include_str!("../tests/data/mix.json")).unwrap();
        let pos = |v: &Value| Pos::from_array(std::array::from_fn(|i| v[i].as_i64().unwrap() as i32));
        let cases = cases.as_array().unwrap().iter().filter(|c| c["seed"].is_u64());
        assert_eq!(cases.clone().count(), 4);
        for case in cases {
            let result = &case["result"];
            let area = Area::new(pos(&result["lo"]), pos(&result["hi"]));
            let mut w = World::default();
            area.cells().for_each(|p| w.put(p, block("dirt")).unwrap());
            let mut mix = Mix { seed: case["seed"].as_u64().unwrap() as u32, ..Mix::default() };
            for (slot, name, weight) in [(0, "stone_bricks", 3), (2, "cobblestone", 1), (8, "andesite", 2)] {
                (mix.items[slot], mix.weights[slot]) = (block(name), weight);
            }
            let out = apply_mix(&mut w, area, &mix).unwrap();
            assert_eq!(serde_json::to_value(out.counts).unwrap(), case["counts"]);
            for p in area.cells() {
                let at = p - area.lo;
                let row = result["layers"][at.y as usize][at.z as usize].as_str().unwrap();
                let name = result["palette"][&row[at.x as usize..=at.x as usize]].as_str().unwrap();
                assert_eq!(w.get(p), block(name), "{p}");
            }
        }
    }
    #[test]
    fn keeps_states_data_and_seams() {
        let north = block("oak_stairs[facing=north,half=top,shape=outer_left]");
        let west = block("oak_stairs[facing=west,half=bottom,shape=straight]");
        let roof = Area::new(Pos::new(-32, 7, -16), Pos::new(31, 7, 15));
        let (chest, trim, outside) = (Pos::new(1, 7, 3), Pos::new(2, 7, 3), Pos::new(-33, 7, 0));
        let mut w = World::default();
        for p in roof.cells() {
            w.put(p, if p.x < 0 { north } else { west }).unwrap();
        }
        w.put(outside, north).unwrap();
        w.put(Pos::new(-3, 7, 5), Id::AIR).unwrap();
        w.put_with(chest, block("chest"), Some(Arc::new(Tag::default()))).unwrap();
        w.put(trim, block("spruce_log")).unwrap();
        let mut mix = Mix { source: block("oak_stairs"), ..Mix::default() };
        (mix.items[0], mix.weights[0]) = (block("oak_stairs"), 3);
        (mix.items[8], mix.weights[8]) = (block("spruce_stairs"), 1);
        assert_eq!(
            mix_sources(&w, roof),
            ["minecraft:chest", "minecraft:oak_stairs", "minecraft:spruce_log"]
        );
        let preview = preview_mix(&w, roof, &mix).unwrap();
        assert_eq!((preview.counts[0] + preview.counts[8], preview.counts[8]), (2045, preview.changed));
        assert!((400..620).contains(&preview.changed));
        assert_eq!(w.edit("Mix", |w| apply_mix(w, roof, &mix)).unwrap(), preview);
        assert_eq!((w.get(outside), w.get(trim)), (north, block("spruce_log")));
        let mixed = w.snapshot();
        mixed.visit(roof, |p, id| {
            let before = if p.x < 0 { north } else { west };
            assert!(p == chest || p == trim || id.props() == before.props(), "{p}");
        });
        w.undo();
        let (mut left, mut right) = (roof, roof);
        left.hi.x = -1;
        right.lo.x = 0;
        apply_mix(&mut w, right, &mix).unwrap();
        apply_mix(&mut w, left, &mix).unwrap();
        roof.cells().for_each(|p| assert_eq!(w.get(p), mixed.get(p)));
        mix.seed += 1;
        let other = preview_mix(&mixed, roof, &mix).unwrap();
        assert_ne!(other.counts, preview.counts);

        (mix.source, mix.weights[0]) = (Id::AIR, 0);
        let all = apply_mix(&mut w, roof, &mix).unwrap();
        assert_eq!((all.protected, all.counts[8]), (1, 2046));
        assert!(w.get(chest) == block("chest") && w.tile(chest).is_some());
        mix.weights[8] = 0;
        let error = |mix: &Mix| preview_mix(&w, roof, mix).unwrap_err().0;
        assert_eq!(error(&mix), "Give at least one hotbar material a weight.");
        mix.weights[4] = 1;
        assert_eq!(error(&mix), "Choose occupied materials with nonnegative weights.");
    }
    #[test]
    fn pairs_stay_together() {
        let stairs = block("oak_stairs[facing=north,half=top,shape=outer_left]");
        let names = [
            "oak_door",
            "oak_door[half=upper]",
            "red_bed",
            "red_bed[part=head]",
            "sunflower",
            "sunflower[half=upper]",
            "chest[type=left]",
            "chest[type=right]",
        ];
        let mut w = World::default();
        for (x, name) in names.iter().enumerate() {
            w.put(Pos::new(x as i32, 0, 0), block(name)).unwrap();
        }
        w.put(Pos::new(8, 0, 0), stairs).unwrap();
        // An unused slot may hold a door.
        let mut mix = Mix::default();
        (mix.items[0], mix.weights[0], mix.items[1]) = (block("spruce_stairs"), 1, block("birch_door"));
        let area = w.bounds();
        let out = apply_mix(&mut w, area, &mix).unwrap();
        assert_eq!((out.protected, out.changed, out.counts[0]), (8, 1, 1));
        assert_eq!(w.get(Pos::new(8, 0, 0)).props(), stairs.props());
        names.iter().enumerate().for_each(|(x, n)| assert_eq!(w.get(Pos::new(x as i32, 0, 0)), block(n)));
        mix.source = block("oak_door");
        let half = apply_mix(&mut w, Area::new(Pos::X, Pos::new(5, 0, 0)), &mix).unwrap();
        assert_eq!((half.protected, half.changed), (1, 0));
        mix.weights[1] = 1;
        for (target, title) in [
            ("birch_door", "Birch Door"),
            ("red_bed[part=head]", "Red Bed"),
            ("sunflower", "Sunflower"),
            ("chest[type=right]", "Chest"),
        ] {
            mix.items[1] = block(target);
            assert_eq!(
                apply_mix(&mut w, area, &mix).unwrap_err().0,
                format!("{title} needs a matching half. Choose a single-block material.")
            );
        }
    }
}
