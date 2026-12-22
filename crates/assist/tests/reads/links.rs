//! Linked copies, drafts and the difference between two projects.

use crate::*;
use strata_assist::read::compare;
use strata_core::Part;
use strata_core::parts::{Copy, oriented_local, oriented_state};

/// A source of 3 x 2 x 2 cells and one copy in every orientation.
fn turned() -> World {
    let mut w = world(&[
        ([0, 0, 0], "oak_stairs[facing=west,half=top]"),
        ([1, 0, 0], "stone"),
        ([2, 0, 0], "gold_block"),
        ([0, 1, 1], "oak_log[axis=x]"),
        ([2, 1, 0], "oak_fence_gate[facing=south]"),
        ([1, 0, 1], "glass"),
    ]);
    let source = area([0, 0, 0], [2, 1, 1]);
    let mut part = Part::new("Keystone", source);
    for orientation in 0..8u8 {
        let at = Pos::new(-10 * i32::from(orientation) - 20, 3, 7);
        part.copies.push(Copy { at, orientation, ..Copy::default() });
    }
    w.edit("Copies", |w| {
        for copy in &part.copies {
            for p in source.cells() {
                let id = oriented_state(w.get(p), copy.orientation);
                w.put(copy.at + oriented_local(p - source.lo, source.size(), copy.orientation), id)?;
            }
        }
        w.parts_mut().push(part);
        Ok(())
    })
    .unwrap();
    w
}
fn copies(w: &World) -> Value {
    read(w, json!({ "part": "keystone", "copies": true, "verify": true }))
}

#[test]
fn a_cell_of_a_copy_leads_to_its_source_in_every_orientation() {
    let w = turned();
    let part = &w.parts[0];
    let mut asked = 0;
    for p in part.source.cells() {
        for (i, copy) in part.copies.iter().enumerate() {
            let there = copy.at + oriented_local(p - part.source.lo, part.source.size(), copy.orientation);
            let answer = read(&w, json!({ "points": [read::point(there)] }));
            let link = &answer["cells"][0]["link"];
            assert_eq!(link["part"], "Keystone");
            assert_eq!((&link["copy_index"], &link["source_at"]), (&json!(i), &read::point(p)), "{there}");
            assert_eq!(link.get("mirror").is_some(), copy.orientation & 4 != 0);
            assert_eq!(link["turns"].as_u64().unwrap_or(0), u64::from(copy.orientation & 3));
            asked += 1;
        }
    }
    assert_eq!(asked, 12 * 8);
    let source = read(&w, json!({ "points": [[0, 0, 0], [9, 9, 9]] }));
    assert_eq!(source["cells"][0]["link"], json!({ "part": "Keystone", "source_at": [0, 0, 0] }));
    assert!(source["cells"][1].get("link").is_none());
    // Lists of many cells stay short.
    assert!(read(&w, json!({ "block": "stone" }))["cells"][0].get("link").is_none());
}
#[test]
fn copies_are_listed_with_what_they_miss() {
    let mut w = turned();
    let list = copies(&w);
    assert_eq!((&list["total"], &list["pending_updates"]), (&json!(8), &json!(0)));
    assert_eq!(list["copies"][5]["turns"], 1);
    assert_eq!(list["copies"][5]["mirror"], "x");
    assert!(list["copies"][0].get("turns").is_none());
    let hand = w.parts[0].copies[2].at;
    put(&mut w, &[(hand.to_array(), "diamond_block")]);
    let list = copies(&w);
    assert_eq!((&list["pending_updates"], &list["copies"][2]["pending_updates"]), (&json!(1), &json!(1)));
    assert_eq!(list["update_sample"], json!([read::point(hand)]));
    // An exception takes the cell out of the count.
    w.edit("Keep", |w| {
        w.parts_mut()[0].copies[2].overrides.push(area([0, 0, 0], [0, 0, 0]));
        Ok(())
    })
    .unwrap();
    let list = copies(&w);
    assert_eq!((&list["pending_updates"], &list["exception_count"]), (&json!(0), &json!(1)));
    assert_eq!(list["copies"][2]["exceptions"], json!([[read::point(hand), read::point(hand)]]));
    let cell = read(&w, json!({ "points": [read::point(hand)] }));
    assert_eq!(cell["cells"][0]["link"]["exception"], true);
    let page = read(&w, json!({ "part": "Keystone", "copies": true, "limit": 3, "offset": 6 }));
    assert_eq!((page["copies"].as_array().unwrap().len(), page.get("next_offset")), (2, None));
    let by_uid = read(&w, json!({ "part": w.parts[0].uid, "copies": true }));
    assert_eq!(by_uid["part"], "Keystone");
}
#[test]
fn changes_of_a_draft_are_paged_and_counted_by_kind() {
    let (before, after) = (cottage(), open("cottage-draft"));
    let ask = |args: Value| read::region(&after, Some(&before), &args).unwrap();
    let first = ask(json!({ "changes": true, "limit": 2 }));
    assert_eq!((&first["total"], &first["next_offset"]), (&json!(54), &json!(2)));
    for facing in ["east", "west"] {
        let state = format!("stairs[facing={facing}]");
        let row =
            json!({ "before": format!("spruce_{state}"), "after": format!("oak_{state}"), "count": 27 });
        assert!(first["transitions"].as_array().unwrap().contains(&row), "{facing}");
    }
    let rest = ask(json!({ "changes": true, "offset": 2, "limit": 128 }));
    let mut all: Vec<_> = at(&first["cells"]).into_iter().chain(at(&rest["cells"])).collect();
    all.sort_by_key(|p| p.to_array());
    all.dedup();
    assert_eq!(all.len(), 54);
    assert_eq!(ask(json!({ "changes": true, "part": "Roof profile" }))["total"], 6);
    assert_eq!(ask(json!({ "changes": true, "y": 8 }))["total"], 0);
    let one = ask(json!({ "changes": true, "transition_limit": 1 }));
    assert_eq!(
        (one["transitions"].as_array().unwrap().len(), &one["transitions_truncated"]),
        (1, &json!(true))
    );
    // Without a region a draft is read where it changes something. A search covers all.
    assert_eq!(ask(json!({}))["origin"], json!([0, 5, 0]));
    assert_eq!(
        ask(json!({ "block": "oak_slab" }))["total"],
        read(&before, json!({ "block": "oak_slab" }))["total"]
    );
    let extent = area([0, 5, 0], [6, 7, 8]);
    let known = read::region_in(&after, Some(&before), Some(extent), &json!({ "changes": true, "limit": 2 }));
    assert_eq!(known.unwrap(), first);
    refuse(
        read::region(&after, Some(&before), &json!({ "changes": true, "block": "stone" })),
        "Use changes with",
    );
}

fn changed(mut w: World, change: impl FnOnce(&mut World)) -> World {
    w.begin("Test");
    change(&mut w);
    w.commit();
    w
}
#[test]
fn a_comparison_tells_design_data_and_names_apart() {
    let empty = World::default();
    assert_eq!(compare(&empty, &empty).unwrap()["same_design"], true);
    // Clear cells alone, beyond the number of samples.
    let marked =
        changed(World::default(), |w| w.intent.mark(area([-30, 2, 1], [800, 2, 1]), true, "Clear").unwrap());
    let masks = compare(&empty, &marked).unwrap();
    assert_eq!((&masks["same_design"], &masks["changedIntent"]), (&json!(false), &json!(831)));
    assert_eq!((&masks["extent"], &masks["transitions"]), (&json!([[-30, 2, 1], [800, 2, 1]]), &json!([])));
    assert_eq!(masks["samples"].as_array().unwrap().len(), 8);
    let bat = Tag::map([("id", text("minecraft:bat")), ("Pos", Tag::list(vec![Tag::Double(0.5); 3]))]);
    let objects = compare(&empty, &changed(World::default(), |w| w.entities_mut().push(bat))).unwrap();
    assert_eq!((&objects["same_design"], &objects["objectsChanged"]), (&json!(false), &json!(true)));
    let holding = |tile: Arc<Tag>| {
        changed(World::default(), |w| w.put_with(Pos::ZERO, block("chest"), Some(tile)).unwrap())
    };
    let one = holding(chest(&[(0, "stone", 3)]));
    // A position written into the data is not a difference.
    let mut same = (*chest(&[(0, "stone", 3)])).clone();
    same.set("x", 0).set("y", 0).set("z", 0);
    assert_eq!(compare(&one, &holding(Arc::new(same))).unwrap()["same_design"], true);
    let mut named = (*chest(&[(0, "stone", 3)])).clone();
    named.set("CustomName", "Private contents");
    let tiles = compare(&one, &holding(Arc::new(named))).unwrap();
    assert_eq!(
        (&tiles["replaced"], &tiles["data_only"], &tiles["same_design"]),
        (&json!(1), &json!(1), &json!(false))
    );
    assert!(!tiles.to_string().contains("Private"));
}
#[test]
fn new_ids_and_titles_do_not_change_a_design() {
    let w = cottage();
    let renamed = changed(cottage(), |w| {
        w.title = "Renamed".into();
        w.parts_mut()[0].uid = "another".into();
        w.parts_mut()[0].copies[3].uid = Some("different".into());
    });
    let ids = compare(&w, &renamed).unwrap();
    assert_eq!((&ids["same_design"], &ids["metadataChanged"]), (&json!(true), &json!(true)));
    assert_eq!((&ids["partIdsChanged"], &ids["partsChanged"]), (&json!(true), &json!(false)));
    let kept = changed(renamed, |w| w.parts_mut()[0].copies[3].overrides.push(area([0, 0, 0], [0, 0, 0])));
    let links = compare(&w, &kept).unwrap();
    assert_eq!((&links["same_design"], &links["partsChanged"]), (&json!(false), &json!(true)));
}
