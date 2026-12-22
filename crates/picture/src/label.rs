//! Short captions for objects and block data in the 3D view.

use crate::text::legacy;
use strata_core::block::registry;
use strata_core::objects::kind;
use strata_core::{Id, Tag, try_block};

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn spoken(id: &str) -> String {
    tidy(&id.rsplit(':').next().unwrap_or("").replace('_', " "))
}
/// What to write next to an object, and the block whose icon goes with it.
pub fn object_label(e: &Tag) -> (String, Option<Id>) {
    let part = |key: &str, name: &str| e.get(key).map_or("", |t| t.text(name));
    match kind(e) {
        "text_display" => {
            let text = e.get("text");
            let words = text.and_then(Tag::as_str).or(text.map(|t| t.text("text")));
            (tidy(words.unwrap_or("")), None)
        }
        "item_display" => (spoken(part("item", "id")), None),
        "block_display" => {
            let name = part("block_state", "Name");
            let known = registry().contains_key(name.strip_prefix("minecraft:").unwrap_or(name));
            (spoken(name), try_block(name).ok().filter(|_| known))
        }
        other => (spoken(other), None),
    }
}
/// What to write next to a block with data: its first line of text, or how much it holds.
/// Empty when there is nothing to say.
pub fn tile_label(data: &Tag) -> String {
    let count = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if data.has("patterns") {
        return count(data.list_of("patterns").len(), "layer");
    }
    if data.has("Items") {
        return count(data.list_of("Items").len(), "stack");
    }
    let lines = data.get("front_text").map_or(&[][..], |t| t.list_of("messages"));
    let old = legacy(lines);
    let words = |line: &Tag| tidy(line.as_str().unwrap_or(line.text("text")));
    old.as_deref().unwrap_or(lines).iter().map(words).find(|w| !w.is_empty()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions() {
        let object = |id: &str| Tag::map([("id", id.into())]);
        assert_eq!(object_label(&object("minecraft:armor_stand")).0, "armor stand");
        let mut e = object("minecraft:block_display");
        e.set("block_state", Tag::map([("Name", "minecraft:sea_lantern".into())]));
        let (text, icon) = object_label(&e);
        assert_eq!((text.as_str(), icon.map(Id::short)), ("sea lantern", Some("sea_lantern")));
        e.set("block_state", Tag::map([("Name", "minecraft:no_such_thing".into())]));
        assert_eq!(object_label(&e), ("no such thing".into(), None));
        let mut e = object("minecraft:text_display");
        e.set("text", "Market \n  open");
        assert_eq!(object_label(&e).0, "Market open");
        e.set("text", Tag::map([("text", "Bakery".into())]));
        assert_eq!(object_label(&e).0, "Bakery");

        let sign = |lines: &[&str]| {
            let lines = Tag::list(lines.iter().map(|l| Tag::from(*l)).collect());
            Tag::map([("front_text", Tag::map([("messages", lines)]))])
        };
        assert_eq!(tile_label(&sign(&["", "Fresh  bread", "", ""])), "Fresh bread");
        assert_eq!(tile_label(&sign(&["\"\"", "{\"text\":\"Old\"}", "\"\"", "\"\""])), "Old");
        assert_eq!(tile_label(&sign(&["", "", "", ""])), "");
        let list = |n: usize| Tag::list(vec![Tag::default(); n]);
        assert_eq!(tile_label(&Tag::map([("Items", list(3))])), "3 stacks");
        assert_eq!(tile_label(&Tag::map([("patterns", list(1))])), "1 layer");
    }
}
