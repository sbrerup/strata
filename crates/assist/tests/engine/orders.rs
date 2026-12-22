//! Whole orders, from a request to the accepted edit.

use crate::*;
use strata_assist::notes;
use strata_assist::read::blocks;
use strata_core::block::base;
use strata_core::format::{load_project, project_bytes};
use strata_core::survey::protect_area;
use strata_core::{Area, DIRS, Id, Pos, Tag, block};

fn count(made: &Preview, key: &str) -> i64 {
    made.report[key].as_i64().unwrap()
}
fn price(w: &mut World, item: &str, price: f64) {
    w.extensions_mut().entry("UnitPrices".into()).or_default().set(item, price);
}
#[test]
fn hollowing_keeps_the_silhouette() {
    let mut solid = World::default();
    let all = Area::sized(Pos::ZERO, Pos::splat(10));
    all.cells().for_each(|p| solid.put(p, block("stone")).unwrap());
    solid.selection = Some(all);
    let shell = order(&solid, "Reduce survival material requirements by 25% while keeping the silhouette");
    assert_eq!((shell.model.count, count(&shell, "removed")), (750, 250));
    for p in all.cells().filter(|p| shell.model.get(*p).is_air()) {
        assert!(DIRS.iter().all(|d| all.has(p + *d)), "{p} was outside");
    }
}
#[test]
fn cost_counts_items() {
    let mut w = World::default();
    w.put(Pos::ZERO, block("spruce_slab[type=double]")).unwrap();
    w.put(Pos::X, block("stone")).unwrap();
    w.selection = Some(w.bounds());
    for (item, n) in
        [("minecraft:spruce_slab", 5.0), ("minecraft:stone", 7.0), ("minecraft:water_bucket", 4.0)]
    {
        price(&mut w, item, n);
    }
    let saved = order(&w, "Reduce cost by 40%");
    assert_eq!(count(&saved, "costChange"), -8);
    assert_eq!(saved.model.get(Pos::X), block("stone"));
}
#[test]
fn a_check_after_a_roof_covers_the_roof() {
    let selection = Some(Area::new(Pos::ZERO, Pos::new(8, 0, 8)));
    let footprint = World { selection, ..World::default() };
    let pitched = order(&footprint, "Build a roof then check the build");
    assert_eq!(pitched.model.selection.unwrap().hi.y, 4);
    assert_eq!(milestone(&pitched, 1)["checked"], pitched.model.count);
    let replay = draft(&World::default(), &pitched.plan);
    assert_eq!(replay.report, pitched.report);
    assert!(compare(&pitched.model, &replay.model).unwrap().is_same_build());
}
#[test]
fn cottage_roof() {
    let mut w = open("Gabled Cottage");
    let source = w.parts[0].source;
    w.selection = Some(source);
    let old = project_bytes(&w).unwrap();
    let made = order(&w, "Make the whole roof lighter. Keep the ridge and pitch.");
    assert!(made.editable && w.history.is_empty() && project_bytes(&w).unwrap() == old);
    assert_eq!((count(&made, "replaced"), count(&made, "issues"), made.changed.len()), (54, 0, 54));
    let trial =
        "Replace spruce stairs with oak stairs across all linked copies. Keep pitch, ridge and facing.";
    let trial = order(&w, trial);
    assert!(count(&trial, "replaced") == 54 && compare(&trial.model, &made.model).unwrap().is_same_build());

    let stale_preview = "The project or selection changed. Preview the proposal again.";
    assert_eq!(accept(&mut w, &made).unwrap_err().0, "Only a reviewed change can be applied inside an edit.");
    w.selection = Some(w.bounds());
    assert_eq!(w.edit("stale", |w| accept(w, &made)).unwrap_err().0, stale_preview);
    w.selection = Some(source);
    let moved = w.edit("stale", |w| {
        w.put(Pos::ZERO, block("stone"))?;
        accept(w, &made)
    });
    assert_eq!(moved.unwrap_err().0, stale_preview);
    apply(&mut w, &made);
    assert_eq!((stale(&w, &w.parts[0]), w.history.len()), (0, 1), "one edit with all copies");
    for p in &made.changed {
        let (new, old) = (w.get(*p), made.baseline.get(*p));
        assert_eq!(new.name(), old.name().replace("spruce", "oak"));
    }
    round_trip(&w);
    w.undo();
    assert!(compare(&made.baseline, &w).unwrap().is_same() && w.revision == 0);
    w.redo();
    assert!(compare(&made.model, &w).unwrap().is_same());
    assert!(w.edit("again", |w| accept(w, &made)).is_err(), "a preview applies once");
    w.undo();

    // An exception and a cell that was changed by hand.
    w.parts_mut()[0].copies[0].overrides.push(Area::at(Pos::ZERO));
    w.put(Pos::new(0, 5, 2), block("granite")).unwrap();
    let kept = order(&w, "Switch spruce stairs to oak stairs across all copies");
    assert_eq!(count(&kept, "replaced"), 52);
    assert_eq!(kept.model.get(Pos::new(0, 5, 2)), block("granite"));
    assert_eq!(kept.model.get(Pos::new(0, 5, 1)), w.get(Pos::new(0, 5, 1)));

    let memo = [
        ("palette", "oak_planks, bricks"),
        ("brief", "Keep sightlines"),
        ("style", "Japanese"),
        ("decisions", "Preserve oak trim"),
    ];
    let memo = memo.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
    w.edit("Notes", |w| {
        notes::set_notes(w, &memo)?;
        price(w, "minecraft:spruce_stairs", 10.0);
        Ok(())
    })
    .unwrap();
    let cheaper = order(&w, "Reduce cost by 30%");
    let savings = milestone(&cheaper, 0);
    assert!(savings["targetMet"] == true && savings["savingsPercent"].as_f64().unwrap() > 80.0);
    assert_eq!(notes::notes(&load_project(&project_bytes(&w).unwrap()).unwrap()), memo);
    w.undo();
    assert!(!w.extensions.contains_key("Assist"));
}
#[test]
fn invalid_plans() {
    let w = open("Gabled Cottage");
    for step in [
        json!({"op": "write"}),
        json!({"op": "generate", "kind": "unknown"}),
        json!({"op": "replace", "from": "spruce_stairs", "to": "command_block"}),
        json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs[facing=west]"}),
        json!({"op": "check", "file": "untrusted"}),
        json!({"op": "check", "area": [[1, 1.5, 3], [3, 4, 5]]}),
        json!({"op": "resize", "axis": "y", "length": 1.5}),
        json!({"op": "generate", "kind": "house", "variant": 3}),
        json!(null),
        json!([]),
    ] {
        assert!(refusal(&w, &[step]).starts_with("Step 1 ("));
    }
}
#[test]
fn wider_bridge() {
    let mut bridge = open("viaduct");
    bridge.selection = Some(bridge.parts[0].source);
    let made = order(&bridge, "Widen Road and parapets by 2 along Z, repeat center.");
    let model = &made.model;
    assert_eq!((model.count, count(&made, "issues")), (13_916, 0));
    assert!(model.parts[0] == bridge.parts[0] && stale(model, &model.parts[0]) == 0);
    for p in bridge.parts[1].source.cells() {
        assert_eq!(bridge.get(p), model.get(p), "the gate stands apart");
    }
    round_trip(model);
}
#[test]
fn waterfront() {
    if find("waterfront").is_none() {
        println!("Skipped: trials/waterfront.strata was not found.");
        return;
    }
    let mut city = open("waterfront");
    let route = order(&city, "Check access to A1");
    assert!(!route.editable && route.routes[0].length.is_some());
    let request = "Raise the quay by three, widen the street from five to nine, increase two floors to three and \
                   change spruce roofing to brick.";
    let district = order(&city, request);
    let checked = milestone(&district, 0);
    assert_eq!(
        json!([district.model.count, checked["entrances"], checked["crossings"]]),
        json!([120_143, 40, 12])
    );
    let now = &strata_assist::read::context(&district.model, None).unwrap()["district"];
    assert_eq!(json!([now["raise"], now["street"], now["floors"], now["roof"]]), json!([3, 9, 3, "brick"]));
    for p in Area::new(Pos::new(-15, -4, -4), Pos::new(-9, 10, 4)).cells() {
        assert_eq!(city.get(p), district.model.get(p), "the gatehouse is protected");
    }
    let barrel = Pos::new(5, 1, 6);
    let wall = Area::new(barrel, barrel + DIRS[2]);
    wall.cells().for_each(|p| city.put(p, block("barrel")).unwrap());
    protect_area(&mut city, wall, true).unwrap();
    let blocked = order(&city, "Why can’t I reach upstairs in A1?");
    assert_eq!(blocked.routes[0].obstacle, Some(barrel));
    assert_eq!(milestone(&blocked, 0)["protected"], true);
}
#[test]
fn house_with_a_garden() {
    let mut w = World::default();
    let made = order(&w, "Build a Nordic house with a garden");
    assert_eq!((made.report["milestones"].as_array().unwrap().len(), count(&made, "issues")), (3, 0));
    apply(&mut w, &made);
    round_trip(&w);
    w.undo();
    assert!(w.count == 0 && w.parts.is_empty());
}
#[test]
fn agent_examples() {
    let court = include_str!("../data/engine/Four Lanterns Court.plan.json");
    let walk = include_str!("../data/engine/Lantern Walk.plan.json");
    for (text, blocks) in [(court, 873), (walk, 723)] {
        let mut w = World::default();
        let made = draft(&w, &Plan::read(&serde_json::from_str(text).unwrap()).unwrap());
        apply(&mut w, &made);
        assert_eq!((w.count, count(&made, "issues")), (blocks, 0));
        assert!(w.parts.iter().all(|p| stale(&w, p) == 0));
        round_trip(&w);
    }
}
#[test]
fn a_site_guards_its_ground() {
    let w = open("site");
    let draw =
        |block: &str, p: [i32; 3]| json!({"op": "draw", "block": block, "points": [p], "overwrite": true});
    assert_eq!(refusal(&w, &[draw("stone", [-18, 66, 3])]), "Step 1 (draw): Protected cell at -18, 66, 3.");
    let air = refusal(&w, &[draw("air", [20, 60, 20])]);
    assert_eq!(
        air,
        "Step 1 (draw): Air cannot erase the survey at 20, 60, 20. Edit site instructions in Strata."
    );
    let made = run(&w, &[draw("stone", [20, 60, 20]), draw("stone", [20, 90, 20])]);
    let totals = &made.report["siteTotals"];
    assert!(totals["additions"].as_i64() > Some(0) && totals.get("objects").is_some(), "{totals}");
    // A question about the build has no totals.
    assert!(run(&w, &[json!({"op": "check"})]).report.get("siteTotals").is_none());
}
#[test]
fn notes_and_data_survive_a_plan() {
    let mut w = open("solid");
    let chest = Pos::new(0, 64, 0);
    let shell = [[-5, 60, -5], [6, 68, 5]];
    let made = run(&w, &[json!({"op": "optimize", "metric": "items", "percent": 10, "area": shell})]);
    apply(&mut w, &made);
    assert!(w.tile(chest).is_some_and(|t: &std::sync::Arc<Tag>| t.has("Items")));
    assert!(w.get(chest) != Id::AIR && base(w.get(chest).name()) == "minecraft:chest");
}
#[test]
fn recorded_requests() {
    let goldens: Value = serde_json::from_str(include_str!("../data/prompts.json")).unwrap();
    let mut tried = 0;
    for (name, cases) in goldens.as_object().unwrap().iter().filter(|(k, _)| *k != "note") {
        let name = match name.as_str() {
            "(blank project)" => "",
            "examples/Suncrest Viaduct.strata" => "viaduct",
            path => path.rsplit('/').next().unwrap().trim_end_matches(".strata"),
        };
        if !name.is_empty() && find(name).is_none() {
            println!("Skipped: {name}.strata was not found.");
            continue;
        }
        let w = if name.is_empty() { World::default() } else { open(name) };
        for case in cases.as_array().unwrap().iter().filter(|c| c["plan"]["steps"].is_array()) {
            tried += 1;
            let made = draft(&w, &Plan::read(&case["plan"]).unwrap());
            for key in ["added", "removed", "replaced", "blocks", "issues"] {
                assert!(case.get(key).is_none_or(|n| *n == made.report[key]), "{key} of {case}");
            }
        }
    }
    assert!(tried > 40, "{tried}");
}
#[test]
fn every_block_that_can_be_drawn() {
    let step = |id: &str| json!({"op": "draw", "block": id, "points": [[1, 2, 3]]});
    let (mut drawn, mut materials) = (0, 0);
    let mut full = World::default();
    full.put(Pos::new(1, 2, 3), block("stone")).unwrap();
    for name in strata_core::block::registry().keys() {
        let w = if name == "air" { full.clone() } else { World::default() };
        materials += i32::from(blocks::is_material(name));
        if !blocks::is_drawable(name) {
            assert!(!blocks::is_material(name), "{name}");
            assert!(refusal(&w, &[step(name)]).contains("Unsupported drawing block"), "{name}");
            continue;
        }
        drawn += 1;
        let made = run(&w, &[step(name)]);
        let id = made.model.get(Pos::new(1, 2, 3));
        assert!(id.is_air() && name == "air" || base(id.name()) == format!("minecraft:{name}"), "{name}");
    }
    assert_eq!((drawn, materials), (873, 555), "review changes to the blocks that agents can use");
}
