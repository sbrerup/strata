//! `detail` steps: signs and stock.

use crate::*;
use std::sync::Arc;
use strata_core::{Pos, Tag};
use strata_plan::crew::crew_inventory;
use strata_plan::phases::{Phases, audit_phases};

const LABEL: Pos = Pos::new(13, 62, 3);
const CHEST: Pos = Pos::new(13, 62, 5);

fn set(w: &mut World, p: Pos, data: Tag) {
    w.put_with(p, w.get(p), Some(Arc::new(data))).unwrap();
}
fn line<'a>(sign: &'a mut Tag, face: &str, i: usize) -> &'a mut Tag {
    &mut sign.get_mut(face).unwrap().get_mut("messages").unwrap().items_mut().unwrap()[i]
}
fn slot(chest: &mut Tag, i: usize) -> &mut Tag {
    &mut chest.get_mut("Items").unwrap().items_mut().unwrap()[i]
}
/// The shop with a styled sign and custom stock.
fn shop() -> (World, Tag, Tag) {
    let mut shop = open("Furnished Shop");
    let mut sign = Tag::clone(shop.tile(LABEL).unwrap());
    let styled =
        |text: &str| Tag::map([("text", text.into()), ("color", "gold".into()), ("bold", true.into())]);
    let lines = ["West gate", "Upstairs", "", ""].map(styled).to_vec();
    sign.get_mut("front_text").unwrap().set("messages", Tag::list(lines));
    sign.set("is_waxed", true);
    set(&mut shop, LABEL, sign.clone());
    let mut stock = Tag::clone(shop.tile(CHEST).unwrap());
    slot(&mut stock, 0).set("components", Tag::map([("minecraft:custom_name", "Prize".into())]));
    let mut other = slot(&mut stock, 0).clone();
    other.set("Slot", Tag::Byte(2)).set("id", "minecraft:emerald");
    stock.get_mut("Items").unwrap().items_mut().unwrap().push(other);
    set(&mut shop, CHEST, stock.clone());
    (shop, sign, stock)
}
fn steps() -> [Value; 3] {
    let (label, chest) = (json!([13, 62, 3]), json!([13, 62, 5]));
    [
        json!({"op": "detail", "at": label, "line": 1, "text": "East gate"}),
        json!({"op": "detail", "at": chest, "slot": 8, "item": "diamond", "quantity": 24}),
        json!({"op": "detail", "at": label, "side": "back", "line": 3, "text": "Welcome"}),
    ]
}

#[test]
fn only_the_requested_words_and_counts_change() {
    let (mut shop, mut sign, mut stock) = shop();
    let before = shop.snapshot();
    let made = run(&shop, &steps());
    let r = &made.report;
    assert_eq!((&r["replaced"], &r["data_only"]), (&json!(2), &json!(2)), "two records, not three steps");
    assert_eq!((&r["requiredItems"], &r["removedItems"]), (&json!({}), &json!({})));
    assert_eq!(
        r["stock_delta"],
        json!({"minecraft:diamond": 24 - milestone(&made, 1)["before"].as_i64().unwrap()})
    );
    assert_eq!(milestone(&made, 0)["before"], "West gate");
    assert_eq!(milestone(&made, 2)["area"], json!([[13, 62, 3], [13, 62, 3]]));
    line(&mut sign, "front_text", 0).set("text", "East gate");
    *line(&mut sign, "back_text", 2) = "Welcome".into();
    slot(&mut stock, 0).set("count", 24);
    let model = &made.model;
    assert!(**model.tile(LABEL).unwrap() == sign && **model.tile(CHEST).unwrap() == stock);
    assert_eq!(model.entities, shop.entities);
    assert!(compare(&before, &shop).unwrap().is_same(), "the project itself stays");

    let audit = audit_phases(model, &Phases::read(model).unwrap()).unwrap();
    let csv = crew_inventory(&audit).unwrap();
    assert!(["East gate", "Welcome", "minecraft:emerald"].iter().all(|word| csv.contains(word)));
    assert!(!csv.contains("Prize"));
    round_trip(model);
    apply(&mut shop, &made);
    assert!(compare(&shop, model).unwrap().is_same(), "a reviewed change of contents can be applied");
    shop.undo();
    assert!(compare(&shop, &before).unwrap().is_same());
}
#[test]
fn unusual_data_stays_protected() {
    let (shop, sign, stock) = shop();
    let refused = |p: Pos, base: &Tag, change: &dyn Fn(&mut Tag), part: &str| {
        let (mut w, mut data) = (shop.snapshot(), base.clone());
        change(&mut data);
        set(&mut w, p, data);
        let error = refusal(&w, &steps());
        assert!(error.contains(part), "{error}");
    };
    let click = Tag::map([("action", "open_url".into())]);
    let clicked = |t: &mut Tag| {
        line(t, "front_text", 0).set("click_event", click.clone());
    };
    refused(LABEL, &sign, &clicked, "interactive or nested components");
    let filtered = |t: &mut Tag| {
        t.get_mut("front_text").unwrap().set("filtered_messages", Tag::list(vec!["".into()]));
    };
    refused(LABEL, &sign, &filtered, "structured, filtered or legacy text");
    let loot = |t: &mut Tag| {
        t.set("LootTable", "loot");
    };
    refused(CHEST, &stock, &loot, "loot table");
    let twice = |t: &mut Tag| {
        slot(t, 1).set("Slot", Tag::Byte(8));
    };
    refused(CHEST, &stock, &twice, "Unsupported item format or slot");
    let limited = |t: &mut Tag| {
        slot(t, 0).get_mut("components").unwrap().set("minecraft:max_stack_size", 2);
    };
    refused(CHEST, &stock, &limited, "custom stack limits");
}
#[test]
fn refusals() {
    let (shop, ..) = shop();
    let [first, stock, _] = steps();
    let with = |base: &Value, key: &str, value: Value| {
        let mut step = base.clone();
        step[key] = value;
        step
    };
    let erase = json!({"op": "draw", "block": "air", "points": [[13, 62, 3]]});
    assert_eq!(
        refusal(&shop, &[first.clone(), erase]),
        "Step 2 (draw): This drawing would remove block data at 13, 62, 3."
    );
    for (step, error) in [
        (with(&first, "text", json!("two\nlines")), "Use a single line of plain text."),
        (with(&first, "text", json!("right\u{202e}left")), "Use a single line of plain text."),
        (with(&first, "text", json!("West gate")), "The detail already has that value."),
        (with(&first, "at", json!([13, 62, 5])), "Choose a sign for a line edit."),
        (with(&stock, "at", json!([13, 62, 3])), "Choose a storage block for a stock edit."),
        (with(&stock, "slot", json!(3)), "Choose an occupied slot. Slots start at zero."),
        (
            with(&stock, "item", json!("emerald")),
            "The requested item does not match that slot. Check the current stock.",
        ),
        (
            with(&stock, "item", json!("mod:gem")),
            "The requested item does not match that slot. Check the current stock.",
        ),
        (
            with(&first, "at", json!([0, 0, 0])),
            "Choose an existing, unmoved design detail. Use read_region with details=true.",
        ),
    ] {
        assert_eq!(refusal(&shop, &[step]), format!("Step 1 (detail): {error}"));
    }
    let same = run(&shop, &[first.clone(), with(&first, "text", json!("North gate"))]);
    assert_eq!(milestone(&same, 1)["before"], "East gate", "a second edit builds on the first");
}
