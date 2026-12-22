use super::*;
use serde_json::json;
use strata_core::Pos;

fn first(context: &Value, request: &str) -> Value {
    plans_with(context, request, None).unwrap()[0].steps[0].clone()
}
fn refused(context: &Value, request: &str) -> String {
    plans_with(context, request, None).unwrap_err().0
}
#[track_caller]
fn has(step: &Value, fields: Value) {
    for (key, value) in fields.as_object().unwrap() {
        assert_eq!(&step[key], value, "{key} in {step}");
    }
}
fn roof() -> Value {
    let area = json!([[0, 5, 0], [6, 8, 0]]);
    json!({
        "dimensions": [7, 10, 1],
        "selection": area,
        "materials": {"minecraft:spruce_stairs": 6, "minecraft:oak_slab": 1},
        "parts": [{"name": "Roof profile", "area": area, "copies": 8}],
    })
}
fn size(step: &Value) -> Pos {
    site::read_area(&step["area"]).unwrap().size()
}

#[test]
fn materials_of_a_linked_roof() {
    let site = roof();
    let lighter = plans_with(&site, "Make the whole roof lighter. Keep the ridge and pitch.", None).unwrap();
    assert_eq!(lighter.len(), 2);
    has(&lighter[0].steps[0], json!({"from": "spruce_stairs", "to": "oak_stairs", "linked": true}));
    assert_eq!(lighter[1].steps[0]["to"], "birch_stairs");
    let step = first(&site, "Replace spruce stairs with dark oak stairs across all copies");
    has(&step, json!({"from": "spruce_stairs", "to": "dark_oak_stairs", "linked": true}));
    let step = first(&site, "Switch these to oak across all linked copies");
    has(&step, json!({"from": "spruce_stairs", "to": "oak_stairs"}));
    assert_eq!(first(&site, "Inspect the roof profile")["part"], "Roof profile");
    let revise = |text| plans_with(&site, text, Some(&lighter[0])).unwrap().remove(0).steps.remove(0);
    has(&revise("Use birch instead, source only"), json!({"to": "birch_stairs", "linked": false}));
    has(&revise("Try another variation"), json!({"to": "birch_stairs", "linked": true}));
}
#[test]
fn sizes() {
    has(&first(&roof(), "Make this tower 30% taller"), json!({"axis": "y", "length": 13}));
    assert_eq!(first(&roof(), "Widen by two along X")["length"], 9);
    let road = json!({"parts": [{"name": "Road and parapets", "area": [[0, 16, -5], [155, 20, 5]]}]});
    for request in [
        "Widen Road and parapets by 2 along Z, repeat center",
        "Widen Road and parapets by two along Z, repeat the centre",
    ] {
        has(
            &first(&road, request),
            json!({
                "part": "Road and parapets", "axis": "z", "length": 13, "mode": "repeat",
                "bay": 1, "fixedStart": 5, "fixedEnd": 5,
            }),
        );
    }
}
#[test]
fn a_number_in_a_name_is_no_size() {
    let site = json!({"parts": [
        {"name": "Pier 2", "area": [[20, 0, 0], [24, 5, 4]]},
        {"name": "Tower Three", "area": [[40, 0, 0], [46, 4, 6]]},
    ]});
    for (request, axis, length) in [
        ("Widen pier two by 3 along X", "x", 8),
        ("Resize pier 2 to 9 along Z", "z", 9),
        ("Make tower 3 taller by 2", "y", 7),
        ("Make tower 3 2 blocks taller", "y", 7),
    ] {
        has(&first(&site, request), json!({"axis": axis, "length": length}));
    }
}
#[test]
fn cost_and_items() {
    has(&first(&roof(), "Reduce material costs by 20%"), json!({"percent": 20, "metric": "cost"}));
    let step = first(&roof(), "Reduce survival material requirements by 25% while keeping the silhouette");
    has(&step, json!({"op": "optimize", "metric": "items", "percent": 25}));
    assert!(["linked", "from", "to"].iter().all(|key| step.get(*key).is_none()));
    has(&first(&roof(), "Hollow the interior by 20%"), json!({"metric": "items", "percent": 20}));
}
#[test]
fn routes_and_the_waterfront() {
    assert_eq!(first(&json!({}), "Inspect the build")["op"], "check");
    let step = first(&json!({}), "Trace a route from -5,1,2 to 4,5,8 without ladders");
    has(&step, json!({"start": [-5, 1, 2], "finish": [4, 5, 8], "ladders": false, "doors": true}));
    for request in ["Route from 1,2,3.5 to 4,5,6", "Route from 1,2,3", "Trace a route", "Route 1.5,2,3 4,5,6"]
    {
        assert!(refused(&json!({}), request).starts_with("Give foot coordinates"), "{request}");
    }
    assert_eq!(
        refused(&json!({}), "Route 1,2,3 4,5,6 7,8,9"),
        "Enter one start and one destination per route."
    );
    assert_eq!(refused(&json!({}), "Route 1,2,3 4,5,30000001"), "Route coordinates exceed project limits.");
    let mut site = roof();
    site["routes"] = json!([{"name": "A1", "start": [5, 1, 2], "finish": [4, 5, 8]}]);
    has(&first(&site, "Why can't I reach upstairs in A1?"), json!({"start": [5, 1, 2], "finish": [4, 5, 8]}));
    site["district"] = json!({"raise": 0, "street": 5, "floors": 2, "roof": "spruce"});
    has(&first(&site, "Why can't I reach upstairs in A1?"), json!({"name": "A1", "start": null}));
    let step = first(
        &site,
        "Raise the quay by three, widen the street from five to nine, increase two floors to three and change spruce roofing to brick",
    );
    has(&step, json!({"raise": 3, "street": 9, "floors": 3, "roof": "brick"}));
}
#[test]
fn new_structures() {
    let castles = plans_with(&json!({}), "Show three Japanese castle designs", None).unwrap();
    assert_eq!(castles.len(), 3);
    assert_eq!(castles[2].steps[0]["kind"], "castle");
    assert_eq!(castles[0].steps[0]["style"], "japanese");
    let house = first(&json!({}), "Build a 17 x 12 x 11 Nordic house with seed 42");
    assert_eq!((size(&house), &house["seed"]), (Pos::new(17, 12, 11), &json!(42)));
    assert_eq!(size(&first(&json!({}), "Build a 7×6x7 house")), Pos::new(7, 6, 7));
    let market = first(&json!({}), "Build an oak market for twelve merchants");
    assert_eq!(size(&market), Pos::new(23, 7, 19));
    let mut site = json!({"memory": {"style": "Nordic timber", "palette": "spruce_planks, stone_bricks"}});
    let house = first(&site, "Build a house");
    has(&house, json!({"style": "nordic", "material": "spruce_planks", "trim": "stone_bricks"}));
    site["referencePalette"] = json!(["red_terracotta", "bricks"]);
    let steps = plans_with(&site, "Build a house with a garden", None).unwrap().remove(0).steps;
    assert_eq!((steps.len(), &steps[2]["op"]), (3, &json!("check")));
    has(&steps[0], json!({"material": "red_terracotta"}));
    has(&steps[1], json!({"kind": "garden"}));
    let ground = |i: usize| site::read_area(&steps[i]["area"]).unwrap();
    assert!(!ground(0).intersects(ground(1)));
}
#[test]
fn never_guesses() {
    for request in [
        "",
        "Not sure",
        "Do not replace spruce stairs with oak stairs",
        "Make a sphere",
        "Trace a route",
        "Replace the west side with oak stairs",
        "Replace spruce stairs with oak stairs across 3 copies",
        "Replace keep spruce stairs facing west with oak stairs",
        ";",
    ] {
        assert!(!refused(&roof(), request).is_empty(), "{request}");
    }
    assert_eq!(refused(&roof(), ";"), "Choose between one and twelve steps per request.");
    assert_eq!(refused(&roof(), &"check;".repeat(13)), "Choose up to twelve steps per request.");
    assert_eq!(refused(&roof(), &"é".repeat(2049)), "Enter a request up to 4 KiB.");
    // A number that is too long is refused by the step schema, not read as another one.
    let step = first(&json!({}), "Build a house with seed 99999999999999999999");
    assert!(step["seed"].as_i64().unwrap() > 1_000_000);
}
#[test]
fn part_names() {
    let part = |name: &str, x: i32| json!({"name": name, "area": [[x, 0, 0], [x, 0, 0]], "copies": 0});
    let site = json!({"parts": [part("Tower", 0), part("Tower roof", 1), part("Pier two", 2)]});
    let named = |text| first(&site, text)["part"].clone();
    assert_eq!(named("Check the tower roof"), "Tower roof");
    assert_eq!(named("Check the tower, keep the tower roof"), "Tower");
    assert_eq!(named("Check pier two"), "Pier two");
    assert_eq!(named("Check the pier"), "Pier two");
    assert_eq!(named("Check the build"), Value::Null);
    let twins = json!({"parts": [part("East gate", 0), part("West gate", 1), part("east_gate", 2)]});
    assert!(refused(&twins, "Check the gate").contains("full part name"));
    assert!(refused(&twins, "Check the east gate").contains("refer to it as the selection"));
}
