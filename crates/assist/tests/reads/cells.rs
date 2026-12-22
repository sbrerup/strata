//! Maps, points, searches, details, checks and routes.

use crate::*;
use strata_core::block::registry;
use strata_core::survey::{attach_survey, protect_area};

fn roof() -> Value {
    json!({ "part": "Roof profile" })
}
fn with(mut args: Value, more: Value) -> Value {
    for (key, v) in more.as_object().unwrap() {
        args[key] = v.clone();
    }
    args
}

#[test]
fn a_map_shows_layers_of_letters() {
    let w = cottage();
    let map = read(&w, roof());
    assert_eq!(map["layers"], json!([["A.....B"], [".A...B."], ["..A.B.."], ["...C..."]]));
    let states = ["spruce_stairs[facing=east]", "spruce_stairs[facing=west]", "oak_slab"];
    assert_eq!((&map["palette"], &map["key"]), (&json!(states), &json!("ABC")));
    assert_eq!(read(&w, with(roof(), json!({ "y": 6 })))["layers"], json!([[".A...B."]]));
    refuse(read::region(&w, None, &with(roof(), json!({ "y": 9 }))), "outside the region");
    // The scope may be written as whole numbers with a point, and in any order.
    let args = json!({ "area": [[6.0, 5, 0], [0, 8, 0.0]] });
    assert_eq!(read(&w, args)["layers"], map["layers"]);
}
#[test]
fn a_map_has_limits() {
    let w = cottage();
    for (lo, hi, fits) in
        [([0; 3], [127, 0, 127], true), ([0; 3], [128, 0, 0], false), ([0; 3], [127, 1, 127], false)]
    {
        let answer = read::region(&w, None, &json!({ "area": [lo, hi] }));
        assert_eq!(answer.is_ok(), fits, "{hi:?}");
        if !fits {
            refuse(answer, "at most 16,384 cells and 128 per axis");
        }
    }
    let states = registry().iter().flat_map(|(id, states)| {
        states.get("facing").into_iter().flatten().map(move |f| format!("{id}[facing={f}]"))
    });
    let states: Vec<String> = states.take(63).collect();
    let mut w = World::default();
    let put = |w: &mut World, n: usize| {
        w.edit("Test", |w| w.put(Pos::new(n as i32, 0, 0), block(&states[n]))).unwrap();
    };
    (0..62).for_each(|n| put(&mut w, n));
    let map = read(&w, json!({}));
    assert_eq!(map["key"].as_str().unwrap().len(), 62);
    put(&mut w, 62);
    refuse(read::region(&w, None, &json!({})), "fewer than 63 distinct states");
}
#[test]
fn a_block_search_gives_every_place_once() {
    let w = cottage();
    let mut args = json!({ "block": "spruce_stairs", "limit": 7 });
    let mut found = Vec::new();
    loop {
        let page = read(&w, args.clone());
        assert_eq!(page["total"], 54);
        found.extend(at(&page["cells"]));
        let Some(next) = page.get("next_offset") else { break };
        args["offset"] = next.clone();
    }
    let before = found.len();
    found.sort_by_key(|p| p.to_array());
    found.dedup();
    assert_eq!((before, found.len()), (54, 54));
    let count = |args| read(&w, args)["total"].clone();
    // Files leave out the default half.
    assert_eq!(count(json!({ "block": "minecraft:spruce_stairs[half=bottom,facing=east]" })), 27);
    assert_eq!(count(json!({ "block": "spruce_stairs[half=top]" })), 0);
    assert_eq!(count(with(roof(), json!({ "block": "spruce_stairs[facing=east]" }))), 3);
    for bad in ["oak_log[axis=q]", "oak_log[axis=x,axis=x]", "stone[]", "oak_log[axis=y", "stone]", "air"] {
        assert!(read::region(&w, None, &json!({ "block": bad })).is_err(), "{bad}");
    }
}
#[test]
fn a_search_finds_cells_on_both_sides_of_a_section() {
    let mut w = World::default();
    let line = |x| ([x, 15, -1], "glass");
    put(&mut w, &(-20..20).map(line).collect::<Vec<_>>());
    put(&mut w, &[([29_999_999, 0, 0], "glass")]);
    let far = json!({ "area": [[-22, 0, -17], [29_999_999, 20, 0]], "block": "glass", "limit": 128 });
    let found = at(&read(&w, far)["cells"]);
    assert_eq!(found.len(), 41);
    let cut = read(&w, json!({ "area": [[-1, 0, -1], [0, 20, -1]], "block": "glass" }));
    assert_eq!(cut["total"], 2);
}
#[test]
fn the_options_of_a_read_exclude_each_other() {
    let w = cottage();
    let points = json!([[0, 0, 0]]);
    let refused = [
        (json!({ "points": points, "area": [[0, 0, 0], [1, 1, 1]] }), "Use points without a region"),
        (json!({ "points": points, "limit": 1 }), "Use points without a region"),
        (json!({ "part": "Roof profile", "copies": true, "y": 3 }), "List copies by part"),
        (json!({ "copies": true }), "Give a source part name"),
        (json!({ "verify": true }), "Use verify with"),
        (json!({ "details": true, "block": "stone" }), "Use details with"),
        (json!({ "transition_limit": 3 }), "Use transition_limit with"),
        (json!({ "changes": true }), "Use changes=true with a proposal_id"),
        (json!({ "limit": 4 }), "Paging requires"),
        (json!({ "area": points }), "corners"),
        (json!({ "part": "Roof x" }), "Available parts include Roof profile."),
        (json!({ "points": [[0, 0, 0.5]] }), "integer"),
        (json!({ "points": [[0, 0, 30_000_001]] }), "30000000"),
    ];
    for (args, message) in refused {
        let answer = read::region(&w, None, &args);
        let error = answer.expect_err("accepted").0;
        assert!(error.contains(message), "{args}: {error}");
    }
    // The answers of a session are checked before they come here, those of a window are not.
    for odd in [json!(null), json!([]), json!({ "points": 3 }), json!({ "area": {} }), json!({ "y": "x" })] {
        let _ = read::region(&w, None, &odd);
        let _ = read::route(&w, &odd);
        let _ = read::lookup(&odd);
    }
}

/// Grass on stone with a protected corner, a hut over part of it and one cleared cell.
fn site() -> World {
    let mut land = World::default();
    let level = |y, id| (0..25).map(move |i| ([i % 5, y, i / 5], id));
    put(&mut land, &level(0, "stone").chain(level(1, "grass_block")).collect::<Vec<_>>());
    let mut w = world(&[([1, 1, 1], "oak_planks"), ([1, 2, 1], "oak_planks")]);
    w.edit("Site", |w| {
        attach_survey(w, &land, Pos::ZERO, 0)?;
        protect_area(w, area([4, 0, 4], [4, 5, 4]), true)?;
        w.intent.mark(area([2, 1, 2], [2, 1, 2]), true, "Clear")
    })
    .unwrap();
    w
}
#[test]
fn a_survey_shows_where_the_design_is_empty() {
    let w = site();
    let cells = read(&w, json!({ "points": [[0, 1, 0], [1, 1, 1], [2, 1, 2], [4, 1, 4], [0, 3, 0]] }));
    let expected = json!([
        { "at": [0, 1, 0], "state": "grass_block", "source": "survey" },
        { "at": [1, 1, 1], "state": "oak_planks", "source": "design", "underlying_survey": "grass_block" },
        { "at": [2, 1, 2], "state": "air", "source": "clear", "underlying_survey": "grass_block" },
        { "at": [4, 1, 4], "state": "grass_block", "source": "survey", "protected": true },
        { "at": [0, 3, 0], "state": "air", "source": "empty" },
    ]);
    assert_eq!(cells["cells"], expected);
    let map = read(&w, json!({}));
    assert_eq!((&map["occupied"], &map["dimensions"]), (&json!(50), &json!([5, 3, 5])));
    assert_eq!(map["survey_keys"], json!(["A", "B"]));
    assert_eq!(map["palette"], json!(["stone", "grass_block", "oak_planks"]));
    assert_eq!(map["protected"], json!([[[4, 0, 4], [4, 5, 4]]]));
    let mask = map["clear_mask_yzx"].as_str().unwrap();
    assert_eq!((mask.len(), mask.find('1'), mask.matches('1').count()), (75, Some(25 + 12), 1));
    let design = read(&w, json!({ "design_only": true }));
    assert_eq!(design["occupied"], 2);
    // The search leaves out what the design covers or clears.
    assert_eq!(read(&w, json!({ "block": "grass_block" }))["total"], 23);
    assert_eq!(read(&w, json!({ "block": "grass_block", "design_only": true }))["total"], 0);
    let all = read::inspect(&w, read::visible_bounds(&w).unwrap(), 3).unwrap();
    assert_eq!(
        all["materials"],
        json!({ "minecraft:grass_block": 23, "minecraft:oak_planks": 2, "minecraft:stone": 25 })
    );
    assert_eq!(all["samples"][0], json!({ "at": [1, 1, 1], "state": "minecraft:oak_planks" }));
    assert_eq!(all["samples"][2], json!({ "at": [0, 0, 0], "state": "minecraft:stone" }));
    let summary = read::summary(&w).unwrap();
    assert_eq!((&summary["survey"], &summary["blocks"]), (&json!(true), &json!(2)));
}
#[test]
fn the_shop_shows_its_details_and_no_raw_data() {
    let w = open("Furnished Shop");
    assert_eq!(read(&w, json!({}))["occupied"], 472);
    assert_eq!(read(&w, json!({ "design_only": true }))["occupied"], 68);
    let chests = read(&w, json!({ "block": "minecraft:chest" }));
    assert_eq!(chests["total"], 2);
    assert!(chests["cells"].as_array().unwrap().iter().all(|c| c["block_data"] == true));
    let stock = read(&w, json!({ "details": true, "area": [[13, 62, 5], [13, 62, 5]] }));
    let slot = stock["details"].as_array().unwrap().iter().find(|d| d["slot"] == 8).unwrap();
    assert_eq!((&slot["kind"], &slot["item"]), (&json!("Stock"), &json!("minecraft:diamond")));
    let mut w = world(&[]);
    let sign = Tag::map([
        ("id", text("minecraft:sign")),
        ("is_waxed", Tag::Byte(1)),
        ("Secret", text("hidden")),
        (
            "front_text",
            Tag::map([
                ("color", text("red")),
                ("messages", Tag::list(vec![text("Shop"), text(&"é".repeat(130))])),
            ]),
        ),
    ]);
    w.edit("Test", |w| w.put_with(Pos::ZERO, block("oak_sign"), Some(Arc::new(sign)))).unwrap();
    let answer = read(&w, json!({ "details": true }));
    let row = &answer["details"][0];
    assert_eq!(row["lines"][1].as_str().unwrap().chars().count(), 128);
    assert_eq!(
        (&row["side"], &row["waxed"], &row["truncated"]),
        (&json!("front"), &json!(true), &json!(true))
    );
    assert!(!answer.to_string().contains("hidden"));
}
#[test]
fn a_check_counts_and_explains() {
    let w = cottage();
    let all = read::visible_bounds(&w).unwrap();
    let report = read::check(&w, all, false, false).unwrap();
    assert_eq!((&report["checked"], &report["issues"]), (&json!(273), &json!(0)));
    assert_eq!(report["materials"]["minecraft:spruce_stairs"], 54);
    let short = read::check(&w, all, false, true).unwrap();
    assert_eq!(short, json!({ "checked": 273, "issues": 0, "findings": [] }));
    let mut loose = world(&[([0, 0, 0], "stone")]);
    put(&mut loose, &(0..40).map(|x| ([x, 5, 0], "lantern")).collect::<Vec<_>>());
    let report = read::check(&loose, area([0, 5, 0], [39, 5, 0]), false, true).unwrap();
    assert_eq!((&report["issues"], report["findings"].as_array().unwrap().len()), (&json!(40), 32));
    assert_eq!(report["findings"][0]["block"], "minecraft:lantern");
}
#[test]
fn a_route_names_what_blocks_it() {
    let mut cells: Vec<_> = (0..45).map(|i| ([i % 9, 0, i / 9], "stone")).collect();
    let wall = [0, 1, 3, 4].into_iter().flat_map(|z| [1, 2, 3].map(|y| ([4, y, z], "stone")));
    cells.extend(wall.chain([([4, 3, 2], "stone")]));
    let door = |half| format!("oak_door[facing=east,half={half}]");
    let (lower, upper) = (door("lower"), door("upper"));
    cells.extend([([4, 1, 2], lower.as_str()), ([4, 2, 2], upper.as_str())]);
    let w = world(&cells);
    let ask = |doors: bool| json!({ "start": [0, 1, 2], "finish": [8, 1, 2], "doors": doors });
    let (open, walk) = read::route(&w, &ask(true)).unwrap();
    assert_eq!(
        (&open["reachable"], &open["horizontal"], &open["vertical"]),
        (&json!(true), &json!(8), &json!(0))
    );
    assert_eq!(walk.path.len(), 9);
    assert!(open.get("obstacle").is_none());
    let (shut, walk) = read::route(&w, &ask(false)).unwrap();
    assert_eq!((&shut["reachable"], &shut["horizontal"]), (&json!(false), &json!(-1)));
    assert!(walk.path.is_empty() || !walk.found());
    assert_eq!((&shut["obstacle"], &shut["protected"]), (&json!([4, 1, 2]), &json!(false)));
    assert!(shut["obstacle_block"].as_str().unwrap().starts_with("minecraft:oak_door"));
    // A region that is already known answers the same.
    let (again, _) = read::route_in(&w, w.bounds(), &ask(true)).unwrap();
    assert_eq!(again, open);
    refuse(read::route(&w, &json!({ "name": "A1" })).map(|r| r.0), "Unknown route A1");
}
