//! The items of Java 26.3 and how many fit in one slot.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, RwLock};
use strata_core::{Result, Tag, fail};

/// Names without "minecraft:" and their stack size, from the game's own item list.
static ITEMS: LazyLock<BTreeMap<String, i32>> = LazyLock::new(|| {
    let sizes: BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../data/items.json")).expect("bundled item list");
    let of_size = |(size, names): (String, Vec<String>)| {
        let size = size.parse().expect("a stack size");
        names.into_iter().map(move |name| (name, size))
    };
    sizes.into_iter().flat_map(of_size).collect()
});
static LEARNED: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Accept more items, such as those of a newer client on this computer.
pub fn learn<S: AsRef<str>>(names: impl IntoIterator<Item = S>) {
    let new = names.into_iter().filter(|n| !ITEMS.contains_key(n.as_ref()) && n.as_ref() != "air");
    LEARNED.write().expect("item names").extend(new.map(|n| n.as_ref().to_owned()));
}
/// Whether this is a vanilla item, by its full name.
pub fn known(id: &str) -> bool {
    id.strip_prefix("minecraft:")
        .is_some_and(|name| ITEMS.contains_key(name) || LEARNED.read().expect("item names").contains(name))
}
/// Items whose name contains the text, those that start with it first. Everything for an empty text.
pub fn search(text: &str) -> Vec<String> {
    let text = text.trim().to_lowercase().replace(' ', "_");
    let text = text.strip_prefix("minecraft:").unwrap_or(&text);
    let learned = LEARNED.read().expect("item names");
    let mut found: Vec<&String> = ITEMS.keys().chain(&*learned).filter(|n| n.contains(text)).collect();
    found.sort_by_key(|n| (!n.starts_with(text), *n));
    found.into_iter().cloned().collect()
}
/// How many fit in a slot. Items that are not known here count as 64.
pub fn stack_limit(id: &str) -> i32 {
    id.strip_prefix("minecraft:").and_then(|name| ITEMS.get(name)).copied().unwrap_or(64)
}

/// The full name of what was typed. Empty stays empty.
pub fn item_id(typed: &str) -> String {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(':') { typed.to_owned() } else { format!("minecraft:{typed}") }
}
/// How an id is shown in a field.
pub fn shown(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}
/// The entry for a slot after an edit, or None for an empty one. The same item keeps
/// its custom data, and an untouched entry stays exactly as it was.
pub fn stack(old: Option<&Tag>, item: &str, count: i32) -> Result<Option<Tag>> {
    let id = item_id(item);
    if id.is_empty() {
        return Ok(None);
    }
    let old = old.filter(|t| item_id(t.text("id")) == id);
    if let Some(same) = old.filter(|t| t.int("count", 1) == count) {
        return Ok(Some(same.clone()));
    }
    if old.is_none() && !known(&id) {
        fail!("Choose an item from the list. Unknown item {id}.");
    }
    let own_limit = old.and_then(|t| t.get("components")).map(|c| c.int("minecraft:max_stack_size", 0));
    let limit = own_limit.filter(|n| (1..=99).contains(n)).unwrap_or_else(|| stack_limit(&id));
    if count > limit {
        fail!("{id} stacks to {limit}. Reduce the count.");
    }
    let mut next = old.cloned().unwrap_or_else(|| Tag::map([("id", id.into())]));
    next.set("count", count.max(1));
    Ok(Some(next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stack_sizes_cover_every_item() {
        for (item, size) in [
            ("oak_sign", 16),
            ("red_bed", 1),
            ("oak_slab", 64),
            ("iron_helmet", 1),
            ("diamond_sword", 1),
            ("potion", 1),
            ("ender_pearl", 16),
            ("snowball", 16),
            ("diamond", 64),
            ("not_an_item", 64),
        ] {
            assert_eq!(stack_limit(&item_id(item)), size, "{item}");
        }
        assert_eq!(stack_limit("mod:diamond_sword"), 64);
        assert_eq!(ITEMS.len(), 1657);
        // The list that came with the blocks agrees.
        let blocks: serde_json::Value =
            serde_json::from_str(include_str!("../../core/data/items.json")).unwrap();
        for (item, size) in blocks["stacks"].as_object().unwrap() {
            assert_eq!(size.as_i64(), Some(stack_limit(&item_id(item)).into()), "{item}");
        }
    }
    #[test]
    fn names() {
        assert!(
            known("minecraft:apple") && !known("minecraft:air") && !known("apple") && !known("mod:apple")
        );
        assert_eq!(search("Iron hel"), ["iron_helmet"]);
        assert_eq!(search("apple")[0], "apple");
        assert!(search("minecraft:apple").contains(&"golden_apple".to_owned()));
        assert_eq!(
            (item_id(" bread "), item_id("mod:jam"), item_id(" ")),
            ("minecraft:bread".into(), "mod:jam".into(), String::new())
        );
        learn(["test_only_item", "apple", "air"]);
        assert!(known("minecraft:test_only_item") && !known("minecraft:air"));
        assert_eq!(search("test_only"), ["test_only_item"]);
    }
    #[test]
    fn stacks() {
        let named = Tag::map([("minecraft:custom_name", "Prize".into())]);
        let old = Tag::map([
            ("id", "minecraft:diamond".into()),
            ("count", 4.into()),
            ("components", named),
            ("Slot", Tag::Byte(2)),
        ]);
        let edit = |old: Option<&Tag>, item: &str, count| stack(old, item, count);
        assert_eq!(edit(Some(&old), "diamond", 4).unwrap(), Some(old.clone()));
        let more = edit(Some(&old), "diamond", 12).unwrap().unwrap();
        assert_eq!((more.int("count", 0), more.get("components")), (12, old.get("components")));
        let other = edit(Some(&old), "minecraft:apple", 4).unwrap().unwrap();
        assert_eq!(other, Tag::map([("id", "minecraft:apple".into()), ("count", 4.into())]));
        assert_eq!(edit(Some(&old), " ", 4).unwrap(), None);
        let refused = |old, item, count| edit(old, item, count).unwrap_err().0;
        assert_eq!(refused(None, "aple", 1), "Choose an item from the list. Unknown item minecraft:aple.");
        assert_eq!(refused(None, "mod:jam", 1), "Choose an item from the list. Unknown item mod:jam.");
        assert_eq!(refused(None, "air", 1), "Choose an item from the list. Unknown item minecraft:air.");
        assert_eq!(refused(None, "iron_helmet", 2), "minecraft:iron_helmet stacks to 1. Reduce the count.");
        // Whatever a mod or a data pack put there stays, even above the usual limit.
        let jam = Tag::map([("id", "mod:jam".into()), ("count", 99.into())]);
        assert_eq!(edit(Some(&jam), "mod:jam", 99).unwrap(), Some(jam.clone()));
        assert_eq!(edit(Some(&jam), "mod:jam", 5).unwrap().unwrap().int("count", 0), 5);
        let bare = Tag::map([("id", "diamond".into()), ("components", Tag::default())]);
        assert_eq!(edit(Some(&bare), "diamond", 1).unwrap(), Some(bare));
        let pair = Tag::map([
            ("id", "minecraft:diamond".into()),
            ("components", Tag::map([("minecraft:max_stack_size", 2.into())])),
        ]);
        assert_eq!(refused(Some(&pair), "diamond", 3), "minecraft:diamond stacks to 2. Reduce the count.");
    }
}
