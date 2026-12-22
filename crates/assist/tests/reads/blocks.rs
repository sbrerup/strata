//! The block catalogue: what an agent may draw, build with and look up.

use crate::*;
use strata_assist::read::blocks::{Filter, is_drawable, is_material, material, shape_class, valid_state};
use strata_assist::read::lookup;
use strata_core::block::registry;

fn find(query: &str) -> Value {
    lookup(&json!({ "query": query })).unwrap()
}
#[test]
fn every_block_is_found_by_its_id() {
    let (mut drawable, mut materials) = (0, 0);
    for name in registry().keys() {
        let info = find(name);
        assert_eq!(info["id"], name.as_str());
        assert_eq!(
            (&info["draw"], &info["material"]),
            (&is_drawable(name).into(), &is_material(name).into())
        );
        assert!(!is_material(name) || is_drawable(name), "{name} is a material that cannot be drawn");
        drawable += i32::from(is_drawable(name));
        materials += i32::from(is_material(name));
    }
    assert_eq!((registry().len(), drawable, materials), (1286, 873, 555), "review changes to the catalogue");
}
#[test]
fn technical_blocks_are_known_but_refused() {
    let blocks = "chest command_block repeating_command_block structure_block barrier jigsaw spawner crafter \
                  water lava fire redstone_wire";
    for name in blocks.split_whitespace() {
        let info = find(name);
        assert_eq!((&info["draw"], &info["material"]), (&json!(false), &json!(false)), "{name}");
        refuse(material(name), "Unsupported building material");
    }
    for name in ["waxed_copper_block", "potted_azalea_bush", "red_candle[candles=4]", "iron_chain[axis=y]"] {
        let info = find(name);
        assert!(info["draw"] == true && info.get("valid_state") != Some(&json!(false)), "{name}");
    }
    assert_eq!(material("oak_planks").unwrap(), "minecraft:oak_planks");
}
#[test]
fn lookups_answer_ids_states_and_words() {
    let stairs = find("  Oak   stairs ");
    assert_eq!((&stairs["id"], &stairs["shape"]), (&json!("oak_stairs"), &json!("_stairs")));
    assert!(stairs["states"]["facing"].as_array().unwrap().contains(&json!("west")));
    let many =
        lookup(&json!({ "queries": ["Oak stairs", "oak_stairs[facing=down]", "lantern[hanging=true]"] }));
    let many = many.unwrap()["results"].take();
    assert_eq!(many[0], stairs);
    assert_eq!(many[1]["valid_state"], false);
    assert!(many[1]["error"].as_str().unwrap().contains("facing"));
    assert_eq!((&many[2]["valid_state"], &many[2]["state"]), (&json!(true), &json!("lantern[hanging=true]")));
    let page = |offset| lookup(&json!({ "query": "stairs", "limit": 2, "offset": offset })).unwrap();
    let (first, second) = (page(0), page(2));
    assert_eq!((&first["next_offset"], first["matches"].as_array().unwrap().len()), (&json!(2), 2));
    assert_ne!(first["matches"], second["matches"]);
    assert_eq!(first["total"], second["total"]);
    refuse(lookup(&json!({ "query": "stone", "queries": ["air"] })), "either query or queries");
    refuse(lookup(&json!({ "query": " " })), "Enter a block ID");
}
#[test]
fn states_are_checked_and_put_in_order() {
    let sorted = "minecraft:oak_stairs[facing=west,half=top]";
    assert_eq!(valid_state("oak_stairs[half=top,facing=west]").unwrap(), sorted);
    assert_eq!(valid_state("minecraft:stone").unwrap(), "minecraft:stone");
    let bad = [
        "",
        "Stone",
        "stone[]",
        "stone]",
        "stone[",
        "oak_log[axis=x,axis=x]",
        "oak_log[axis=w]",
        "mod:glass",
        "stone{tag:1}",
        "oak_log[axis=y",
        "oak_log[axis]",
        "oak_log[axis=x]y",
        "oak log",
        "air[foo=true]",
        "é",
        "nothing_like_this",
        "minecraft:",
        "stone[a=b=c]",
    ];
    for name in bad {
        assert!(valid_state(name).is_err(), "{name}");
    }
}
#[test]
fn a_filter_knows_the_defaults_that_a_file_leaves_out() {
    let short = block("minecraft:spruce_stairs[facing=east]");
    let hit = |query: &str| Filter::new(query).unwrap().matches(short);
    assert!(hit("spruce_stairs") && hit("minecraft:spruce_stairs[half=bottom,facing=east]"));
    assert!(!hit("spruce_stairs[half=top]") && !hit("oak_stairs") && !hit("air"));
    assert_eq!(shape_class("minecraft:spruce_stairs"), "_stairs");
    assert_eq!(shape_class("minecraft:stone"), "solid");
}
