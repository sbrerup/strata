//! Signs, banners and storage: what the forms read, what they write and what they refuse.

use std::sync::Arc;
use strata_core::{Area, Id, Pos, Tag, World, block};
use strata_details::blocks::{self, BannerForm, BlockForm, PATTERNS, SignForm, SignLine, StorageForm};
use strata_details::changes::changed_details;
use strata_details::inspect::{BLOCK_EDIT, BlockEdit, NO_BLOCKS, block_label, editable_blocks};

fn texts(lines: [&str; 4]) -> Tag {
    Tag::list(lines.map(Tag::from).to_vec())
}
fn sign() -> Tag {
    Tag::map([
        ("id", "minecraft:sign".into()),
        ("front_text", Tag::map([("messages", texts(["West gate", "", "", ""]))])),
        ("components", Tag::map([("mod:note", "keep".into())])),
    ])
}
fn refused<T: std::fmt::Debug>(result: strata_core::Result<T>) -> String {
    result.unwrap_err().to_string()
}
const STRUCTURED: &str =
    "This sign uses structured, filtered or legacy text. Its original data is protected.";
const FOREIGN: &str =
    "This container uses a loot table or another storage format. Its original data is protected.";

#[test]
fn plain_signs() {
    let old = sign();
    let mut form = SignForm::from_tag(&old).unwrap();
    assert_eq!(form.front.lines[0], SignLine::plain("West gate"));
    assert_eq!((form.front.dye.as_str(), form.front.glowing, form.waxed), ("black", false, false));
    form.front.lines[1].text = "Bakery".into();
    form.back.dye = "red".into();
    form.back.glowing = true;
    form.waxed = true;
    let new = form.write(&old).unwrap();
    let front = new.get("front_text").unwrap();
    assert_eq!(front.get("messages"), Some(&texts(["West gate", "Bakery", "", ""])));
    assert_eq!(front.get("has_glowing_text"), Some(&Tag::Byte(0)));
    let back = new.get("back_text").unwrap();
    assert_eq!(back.get("messages"), Some(&texts(["", "", "", ""])));
    assert_eq!((back.text("color"), back.get("has_glowing_text")), ("red", Some(&Tag::Byte(1))));
    assert_eq!(new.get("is_waxed"), Some(&Tag::Byte(1)));
    assert_eq!(new.get("components"), old.get("components"), "unknown data stays");
    assert_eq!(SignForm::from_tag(&new).unwrap(), form);
}
#[test]
fn styled_signs() {
    // One styled line turns the whole list into components.
    let mut form = SignForm::from_tag(&sign()).unwrap();
    form.front.lines[0].bold = true;
    form.front.lines[0].ink = Some("gold".into());
    let new = form.write(&sign()).unwrap();
    let lines = new.get("front_text").unwrap().list_of("messages");
    let line = |text: &str, bold: bool| {
        Tag::map([("text", text.into()), ("bold", bold.into()), ("italic", false.into())])
    };
    let mut gold = line("West gate", true);
    gold.set("color", "gold");
    assert_eq!(lines, [gold, line("", false), line("", false), line("", false)]);
    assert_eq!(new.get("back_text").unwrap().get("messages"), Some(&texts([""; 4])));

    // Unknown keys and colors of a component survive, and the list stays components.
    let mut old = new.clone();
    let mut fancy = line("Old", false);
    fancy.set("color", "#ff8800").set("underlined", true);
    old.get_mut("front_text").unwrap().get_mut("messages").unwrap().items_mut().unwrap()[2] = fancy;
    let mut form = SignForm::from_tag(&old).unwrap();
    assert_eq!(form.front.lines[2].ink.as_deref(), Some("#ff8800"));
    form.front.lines[0] = SignLine::default();
    form.front.lines[2].text = "New".into();
    let new = form.write(&old).unwrap();
    let lines = new.get("front_text").unwrap().list_of("messages");
    assert_eq!(lines[0], line("", false));
    assert_eq!(
        (lines[2].text("text"), lines[2].text("color"), lines[2].int("underlined", 0)),
        ("New", "#ff8800", 1)
    );
}
#[test]
fn protected_signs() {
    let with = |key: &str, value: Tag| {
        let mut tag = sign();
        tag.set(key, value);
        tag
    };
    let side = |key: &str, value: Tag| Tag::map([(key, value)]);
    for tag in [
        with("Text1", "old".into()),
        with("front_text", side("messages", texts([""; 4])))
            .set("back_text", side("filtered_messages", texts([""; 4])))
            .clone(),
        with("front_text", side("messages", Tag::list(vec!["".into(); 3]))),
        with("back_text", side("messages", "text".into())),
        with("back_text", "text".into()),
    ] {
        assert_eq!(refused(SignForm::from_tag(&tag)), STRUCTURED, "{tag:?}");
    }
    let mut line = Tag::map([("text", "x".into()), ("click_event", Tag::default())]);
    let link = |line: &Tag| with("front_text", side("messages", Tag::list(vec![line.clone(); 4])));
    let nested = "This sign uses interactive or nested components. Its original data is protected.";
    assert_eq!(refused(SignForm::from_tag(&link(&line))), nested);
    line.remove("click_event");
    assert!(SignForm::from_tag(&link(&line)).is_ok());
    line.remove("text");
    assert_eq!(refused(SignForm::from_tag(&link(&line))), nested);
}

#[test]
fn banners() {
    let layer = |pattern: &str, color: &str| Tag::map([("pattern", pattern.into()), ("color", color.into())]);
    let mut first = layer("minecraft:cross", "blue");
    first.set("mod:shine", 1);
    let old = Tag::map([
        ("id", "minecraft:banner".into()),
        ("patterns", Tag::list(vec![first, layer("border", "red"), layer("minecraft:skull", "lime")])),
    ]);
    let mut form = BannerForm::from_tag(&old).unwrap();
    assert_eq!(form.layers[0].pattern.as_deref(), Some("cross"));
    assert_eq!((form.layers[1].pattern.as_deref(), form.layers[1].dye.as_str()), (Some("border"), "red"));
    assert_eq!((form.layers[5].pattern.as_deref(), form.layers[5].dye.as_str()), (None, "white"));
    // Later layers close up when one goes, and unknown keys stay with their row.
    form.layers[1].pattern = None;
    form.layers[0].dye = "black".into();
    let new = form.write(&old).unwrap();
    let layers = new.list_of("patterns");
    assert_eq!(layers.len(), 2);
    assert_eq!((layers[0].text("color"), layers[0].int("mod:shine", 0)), ("black", 1));
    assert_eq!(layers[1], layer("minecraft:skull", "lime"));
    form.layers.iter_mut().for_each(|l| l.pattern = None);
    assert_eq!(form.write(&old).unwrap().get("patterns"), Some(&Tag::list(vec![])));

    let banner = |layers: Vec<Tag>| Tag::map([("patterns", Tag::list(layers))]);
    let legacy = "This banner uses legacy or extended layers. Its original data is protected.";
    let custom = "This banner uses custom patterns. Its original data is protected.";
    assert_eq!(refused(BannerForm::from_tag(&banner(vec![layer("cross", "red"); 7]))), legacy);
    assert!(BannerForm::from_tag(&banner(vec![layer("cross", "red"); 6])).is_ok());
    assert_eq!(refused(BannerForm::from_tag(&Tag::map([("Patterns", Tag::list(vec![]))]))), legacy);
    assert_eq!(refused(BannerForm::from_tag(&banner(vec![layer("mod:star", "red")]))), custom);
    assert_eq!(refused(BannerForm::from_tag(&banner(vec![layer("cross", "teal")]))), custom);
    assert_eq!(refused(BannerForm::from_tag(&banner(vec![Tag::default()]))), custom);
    let mut form = BannerForm::from_tag(&banner(vec![])).unwrap();
    form.layers[2].pattern = Some("star".into());
    assert_eq!(refused(form.write(&old)), "Choose a pattern and a dye from the list for layer 3.");
    assert!(PATTERNS.is_sorted());
}

fn item(slot: i32, id: &str, count: i32) -> Tag {
    Tag::map([("Slot", Tag::Byte(slot as i8)), ("id", id.into()), ("count", count.into())])
}
fn chest(items: Vec<Tag>) -> Tag {
    Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(items)), ("Lock", "key".into())])
}
#[test]
fn storage() {
    let mut named = item(8, "minecraft:diamond", 12);
    named.set("components", Tag::map([("minecraft:custom_name", "Prize".into())]));
    named.set("Slot", 8); // An Int, as some tools write it.
    let old = chest(vec![named.clone(), item(2, "mod:jam", 80)]);
    let mut form = StorageForm::from_tag(&old).unwrap();
    assert_eq!((form.slots.len(), form.grid()), (27, (9, 3)));
    assert_eq!((form.slots[8].item.as_str(), form.slots[8].count), ("diamond", 12));
    assert_eq!((form.slots[2].item.as_str(), form.slots[2].count), ("mod:jam", 80));
    assert_eq!((form.slots[0].item.as_str(), form.slots[0].count), ("", 1));
    form.slots[8].count = 8;
    form.slots[0].item = "apple".into();
    let new = form.write(&old).unwrap();
    named.set("count", 8);
    let mut apple = item(0, "minecraft:apple", 1);
    apple.set("Slot", Tag::Byte(0));
    assert_eq!(new.list_of("Items"), [apple, item(2, "mod:jam", 80), named]);
    assert_eq!(new.text("Lock"), "key");
    assert_eq!(
        changed_details(&old, &new),
        "Slot 0    Empty  →  Slot=0  count=1  id=minecraft:apple\nSlot 8 · count    12  →  8"
    );
    form.slots[3].item = "ender_pearl".into();
    form.slots[3].count = 17;
    assert_eq!(refused(form.write(&old)), "minecraft:ender_pearl stacks to 16. Reduce the count.");

    let hopper = StorageForm::from_tag(&Tag::map([("id", "minecraft:hopper".into())])).unwrap();
    let dropper = StorageForm::from_tag(&Tag::map([("id", "minecraft:dropper".into())])).unwrap();
    assert_eq!((hopper.grid(), dropper.grid()), ((5, 1), (3, 3)));
}
#[test]
fn protected_storage() {
    let bad = "Unsupported item format or slot. Original contents are protected.";
    let mut old_count = item(0, "minecraft:diamond", 1);
    old_count.set("Count", Tag::Byte(1));
    for items in [
        vec![item(27, "minecraft:diamond", 1)],
        vec![item(-1, "minecraft:diamond", 1)],
        vec![item(0, "minecraft:diamond", 0)],
        vec![item(0, "minecraft:diamond", 100)],
        vec![item(0, "", 1)],
        vec![item(4, "minecraft:diamond", 1), item(4, "minecraft:apple", 1)],
        vec![old_count],
    ] {
        assert_eq!(refused(StorageForm::from_tag(&chest(items))), bad);
    }
    for key in ["LootTable", "loot_table", "items"] {
        let mut tag = chest(vec![]);
        tag.set(key, "x");
        assert_eq!(refused(StorageForm::from_tag(&tag)), FOREIGN);
    }
    let mut odd = chest(vec![]);
    odd.set("Items", Tag::default());
    assert_eq!(refused(StorageForm::from_tag(&odd)), FOREIGN);
    let furnace = Tag::map([("id", "minecraft:furnace".into())]);
    assert_eq!(
        refused(BlockForm::from_tag(&furnace)),
        "This block has an unsupported data type. Its data is protected."
    );
}

fn undo_steps(w: &mut World) -> usize {
    let mut n = 0;
    while w.undo().is_some() {
        n += 1;
    }
    (0..n).for_each(|_| drop(w.redo()));
    n
}
#[test]
fn editing_blocks() {
    let mut w = World::default();
    let (a, b) = (Pos::new(1, 1, 1), Pos::new(2, 1, 1));
    w.put(a, block("oak_sign")).unwrap();
    w.put(b, block("green_shulker_box")).unwrap();
    w.put(Pos::ZERO, block("stone")).unwrap();
    let all = w.bounds();
    assert_eq!(editable_blocks(&w, None, all).unwrap(), [a, b]);
    assert_eq!(block_label(w.get(a), a), "Oak Sign    ·    1  1  1");
    assert_eq!(refused(BlockEdit::open(&w, None, Pos::ZERO)), NO_BLOCKS);

    // Nothing to store until something changed, and no undo step either.
    let mut open = BlockEdit::open(&w, None, a).unwrap();
    assert_eq!((open.result().unwrap(), open.changes().unwrap()), (None, String::new()));
    assert!(!w.edit(BLOCK_EDIT, |w| open.save(w, None)).unwrap());
    assert_eq!(undo_steps(&mut w), 0);

    let BlockForm::Sign(form) = &mut open.form else { panic!("a sign") };
    form.front.lines[0] =
        SignLine { text: "Market".into(), bold: true, italic: false, ink: Some("gold".into()) };
    let changes = open.changes().unwrap();
    assert_eq!(changes, "Front text · line 1    Empty  →  bold=1  color=gold  text=Market");
    assert!(w.edit(BLOCK_EDIT, |w| open.save(w, None)).unwrap());
    let stored = w.tile(a).unwrap();
    assert_eq!(stored.text("id"), "minecraft:sign");
    assert_eq!(blocks::caption(stored).as_deref(), Some("Market"));
    assert_eq!(undo_steps(&mut w), 1);
    assert_eq!(
        refused(w.edit(BLOCK_EDIT, |w| open.save(w, None))),
        "This block changed in the meantime. Open it again to edit it."
    );
    assert_eq!(w.undo().as_deref(), Some("Block details"));
    assert!(w.tile(a).is_none());

    let mut open = BlockEdit::open(&w, None, b).unwrap();
    let BlockForm::Storage(form) = &mut open.form else { panic!("a box") };
    form.slots[26].item = "bread".into();
    assert!(w.edit(BLOCK_EDIT, |w| open.save(w, None)).unwrap());
    let stored = w.tile(b).unwrap();
    assert_eq!(stored.text("id"), "minecraft:shulker_box");
    assert_eq!(blocks::caption(stored).as_deref(), Some("1 stack"));
    assert_eq!(stored.list_of("Items")[0].get("Slot"), Some(&Tag::Byte(26)));
}
#[test]
fn data_of_another_kind_is_protected() {
    let mut w = World::default();
    let put = |w: &mut World, name: &str, tile: Tag| {
        w.put_with(Pos::ZERO, block(name), Some(Arc::new(tile))).unwrap();
        BlockEdit::open(w, None, Pos::ZERO)
    };
    let other = Tag::map([("id", "mod:chest".into())]);
    let protected = "This block has an unsupported data type. Its data is protected.";
    assert_eq!(refused(put(&mut w, "chest", other)), protected);
    assert!(put(&mut w, "chest", Tag::map([("id", "chest".into())])).is_ok());
    assert!(put(&mut w, "waxed_copper_chest", Tag::map([("id", "minecraft:chest".into())])).is_ok());
    // Before Java 1.21.5 a line was JSON inside a string. As plain text it would show its quotes.
    let json =
        Tag::map([("front_text", Tag::map([("messages", texts(["\"Inn\"", "\"\"", "\"\"", "\"\""]))]))]);
    assert!(put(&mut w, "oak_sign", json.clone()).is_ok());
    w.data_version = 3955;
    assert_eq!(refused(put(&mut w, "oak_sign", json)), STRUCTURED);
}
#[test]
fn many_blocks_are_not_listed() {
    let mut w = World::default();
    let area = Area::new(Pos::ZERO, Pos::new(100, 0, 99));
    let id: Id = block("barrel");
    area.cells().for_each(|p| w.put(p, id).unwrap());
    assert_eq!(refused(editable_blocks(&w, None, area)), "Select a smaller area to edit individual details.");
    let fewer = Area::new(Pos::ZERO, Pos::new(99, 0, 99));
    let listed = editable_blocks(&w, None, fewer).unwrap();
    assert_eq!((listed.len(), listed[1]), (10_000, Pos::X));
}
