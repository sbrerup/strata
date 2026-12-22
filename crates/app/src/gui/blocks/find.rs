//! What the library lists: categories and the search.

use rustc_hash::FxHashSet;
use strata_core::{Id, World};

pub struct Category {
    pub name: &'static str,
    /// A block belongs here when its name contains one of these.
    words: &'static str,
}
const fn category(name: &'static str, words: &'static str) -> Category {
    Category { name, words }
}
/// The states in the open project instead of the catalog.
pub const USED: usize = 1;
pub static CATEGORIES: [Category; 11] = [
    category("All blocks", ""),
    category("In this build", ""),
    category("Wood", "oak birch spruce bamboo mangrove acacia warped crimson jungle cherry planks wood"),
    category(
        "Stone",
        "stone deepslate granite diorite andesite brick tuff basalt slate quartz calcite prismarine",
    ),
    category(
        "Nature",
        "leaves grass sapling flower dirt moss sand azalea bush fern lily poppy fungus daisy tulip vine \
         coral snow water ice gravel mud root kelp mushroom orchid cactus bloom",
    ),
    category("Colors", "wool concrete terracotta carpet glazed powder"),
    category("Glass", "glass pane"),
    category("Lighting", "lamp lantern torch light glow candle campfire magma end_rod"),
    category(
        "Redstone",
        "redstone piston lever button repeater comparator target observer dispenser hopper rail plate \
         daylight dropper tripwire sculk tnt note_block",
    ),
    category("Metal", "iron copper gold netherite chain anvil"),
    category(
        "Decoration",
        "pot banner bed skull head shelf frame sign bookshelf carpet fence gate trapdoor door lantern coral",
    ),
];
fn path(id: Id) -> &'static str {
    id.base().split_once(':').map_or(id.base(), |(_, path)| path)
}
impl Category {
    pub fn has(&self, id: Id) -> bool {
        self.words.is_empty() || self.words.split_whitespace().any(|word| path(id).contains(word))
    }
}
/// Every state in the project, by name.
pub fn used(w: &World) -> Vec<Id> {
    let states: FxHashSet<Id> = w.chunks.values().flat_map(|c| c.states()).collect();
    let mut states: Vec<_> = states.into_iter().filter(|id| !id.is_air()).collect();
    states.sort_unstable_by_key(|id| id.name());
    states
}

/// The best matches first, otherwise in the order they came.
pub fn matching(typed: &str, items: Vec<Id>) -> Vec<Id> {
    let query = typed.split_whitespace().collect::<Vec<_>>().join("_").to_lowercase();
    let query = query.strip_prefix("minecraft:").unwrap_or(&query);
    if query.is_empty() {
        return items;
    }
    let terms: Vec<&str> = query.split('_').filter(|t| !t.is_empty()).collect();
    let rank = |id: Id| {
        let (path, full) = (path(id), id.name().strip_prefix("minecraft:").unwrap_or(id.name()));
        Some(if path == query || full == query {
            0
        } else if path.starts_with(query) {
            1
        } else if full.contains(query) {
            2
        } else if terms.len() < 2 || !terms.iter().all(|t| full.contains(t)) {
            return None;
        } else if path.split('_').count() == terms.len() {
            3
        } else {
            4
        })
    };
    let mut found: [Vec<Id>; 5] = Default::default();
    for id in items {
        if let Some(rank) = rank(id) {
            found[rank].push(id);
        }
    }
    found.concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_assets::catalog;

    fn first(query: &str) -> &'static str {
        matching(query, catalog().to_vec()).first().map_or("", |id| id.short())
    }
    #[test]
    fn the_best_match_is_first() {
        assert_eq!(first("stone"), "stone");
        assert_eq!(first("  Spruce   Stairs "), "spruce_stairs");
        assert_eq!(first("stairs oak"), "oak_stairs");
        assert_eq!(first("minecraft:oak_stairs"), "oak_stairs");
        assert_eq!(first("no such block"), "");
        assert_eq!(matching("  ", catalog().to_vec()).len(), catalog().len());
        let stairs = matching("stairs oak", catalog().to_vec());
        assert!(stairs.len() > 1 && stairs.iter().all(|id| id.short().contains("oak")));
    }
    #[test]
    fn categories() {
        let of = |name: &str| CATEGORIES.iter().find(|c| c.name == name).expect("a category");
        let count = |name: &str| catalog().iter().filter(|id| of(name).has(**id)).count();
        assert_eq!(count("All blocks"), catalog().len());
        for c in &CATEGORIES[2..] {
            assert!((10..catalog().len()).contains(&count(c.name)), "{}", c.name);
        }
        assert!(of("Glass").has(strata_core::block("blue_stained_glass_pane")));
        assert!(!of("Metal").has(strata_core::block("oak_log")));
    }
}
