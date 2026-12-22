mod common;

use common::{area, cases, compare, compare_parts, names, pos, sorted};
use serde_json::Value;
use std::sync::Arc;
use strata_build::generators::{Design, Kind, generate, plan};
use strata_core::format::{load_bytes, project_bytes};
use strata_core::parts::compare_copies;
use strata_core::site::{site_changes, validate_site_edit};
use strata_core::survey::{attach_survey, protect_area};
use strata_core::{Area, Pos, Result, Tag, World, block, coords};
use strata_plan::checks::{Around, check_build};
use strata_plan::routes::{WalkOptions, trace_route};

fn design(step: &Value) -> Result<Design> {
    let text = |key: &str| step[key].as_str().map(str::to_owned);
    Ok(Design {
        kind: Kind::parse(step["kind"].as_str().unwrap())?,
        variant: step["variant"].as_u64().unwrap_or(0) as u8,
        seed: step["seed"].as_u64().unwrap_or(0) as u32,
        style: text("style").unwrap_or_default(),
        name: text("name").unwrap_or_default(),
        material: text("material"),
        trim: text("trim"),
    })
}
fn built(area: Area, design: Design) -> World {
    let mut w = World::default();
    w.edit("Build", |w| generate(w, area, &design)).unwrap();
    w
}

#[test]
fn every_recorded_design() {
    let all = cases(include_bytes!("data/generate.json.gz"));
    assert_eq!(all.len(), 252);
    let mut wrong = Vec::new();
    for case in &all {
        let mut w = World::default();
        let area = Area::sized(Pos::ZERO, pos(&case["size"]));
        let result = w.edit("Build", |w| generate(w, area, &design(&case["step"])?));
        match (result, case["error"].as_str()) {
            (Err(e), Some(expected)) => assert_eq!(e.0, expected),
            (Ok(done), None) => {
                compare_parts(&w.parts, &case["parts"]);
                assert_eq!((done.parts, done.area), (0..w.parts.len(), w.bounds()));
                if let Err(e) = compare(&names(&w), &case["result"]) {
                    wrong.push(format!("{} {}: {e}", case["size"], case["step"]));
                }
            }
            (result, expected) => panic!("{case}: {result:?} instead of {expected:?}"),
        }
    }
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
}

/// Recorded through the old command line, at a place away from zero.
#[test]
fn every_recorded_agent_step() {
    let all = cases(include_bytes!("data/assist.json.gz"));
    assert_eq!(all.len(), 92);
    for case in &all {
        let step = &case["step"];
        let w = built(area(&step["area"]), design(step).unwrap());
        assert_eq!(w.count, case["blocks"].as_i64().unwrap(), "{step}");
        assert_eq!(w.bounds(), area(&case["extent"]), "{step}");
        let line = |(p, name): (Pos, &str)| {
            format!("{} {} {} {}", p.x, p.y, p.z, name.strip_prefix("minecraft:").unwrap_or(name))
        };
        let text: Vec<_> = sorted(&names(&w)).into_iter().map(line).collect();
        assert_eq!(common::hex(text.join("\n").as_bytes()), case["sha256"].as_str().unwrap(), "{step}");
        for (part, expected) in w.parts.iter().zip(case["parts"].as_array().unwrap()) {
            assert_eq!(part.name, expected["name"].as_str().unwrap());
            assert_eq!(part.source, area(&expected["area"]));
        }
    }
}

const ANCHOR: Pos = Pos::new(-17, 55, -29);

#[test]
fn designs_stay_in_place_and_undo() {
    for kind in Kind::ALL {
        for size in [kind.minimum(), kind.standard()] {
            for variant in 0..3 {
                let style = if variant == 2 { "Japanese" } else { "Medieval" }.to_owned();
                let area = Area::sized(ANCHOR, size);
                let mut w = built(area, Design { variant, style, seed: 187, ..Design::new(kind) });
                let label = format!("{} {variant} {size}", kind.name());
                assert!(w.count > 0 && (kind == Kind::Roof || area.contains(w.bounds())), "{label}");
                for part in w.parts.iter().filter(|p| !p.copies.is_empty()) {
                    assert_eq!(compare_copies(&w, part, false).unwrap().total(), 0, "{label}");
                }
                let report = check_build(&w, w.bounds(), Around::Nothing, 0);
                assert_eq!(report.issues, [], "{label}");
                if matches!(kind, Kind::House | Kind::Castle) {
                    can_be_entered(&w, area, kind, &label);
                }
                let (count, parts) = (w.count, w.parts.clone());
                w.undo();
                assert!(w.count == 0 && w.parts.is_empty(), "{label}");
                w.redo();
                assert!(w.count == count && w.parts == parts, "{label}");
            }
        }
    }
}
/// Walk through the door, and in a castle into every tower and the keep.
fn can_be_entered(w: &World, area: Area, kind: Kind, label: &str) {
    let inside = |room: Area| room.lo + Pos::new(room.size().x / 2, 1, room.size().z / 2);
    let size = area.size();
    let start = area.lo + Pos::new(size.x / 2, 1, 0);
    let mut targets = vec![start + Pos::Z * (size.z / 2)];
    if kind == Kind::Castle {
        assert_eq!(w.parts[1].copies.len(), 3, "{label}");
        targets.extend(w.parts[1].occurrences().map(inside));
        targets.push(inside(w.parts[2].source));
    }
    for target in targets {
        let route = trace_route(|p| w.get(p), area, start, target, WalkOptions::default()).unwrap();
        assert!(route.found(), "{label} to {}: {}", coords(target, ", "), route.reason);
    }
}
fn refused(w: &mut World, kind: Kind, area: Area) -> String {
    let (count, parts) = (w.count, w.parts.clone());
    let error = generate(w, area, &Design::new(kind)).unwrap_err();
    assert!(w.count == count && w.parts == parts, "a refusal changes nothing");
    error.0
}
#[test]
fn existing_blocks() {
    let area = Area::sized(ANCHOR, Pos::new(9, 5, 9));
    let slab = Area::sized(ANCHOR, Pos::new(9, 1, 9));
    let mut w = World::default();
    let diamond = block("diamond_block");
    slab.cells().for_each(|p| w.put(p, diamond).unwrap());
    generate(&mut w, area, &Design { style: "Japanese".into(), ..Design::new(Kind::Interior) }).unwrap();
    assert!(slab.cells().all(|p| w.get(p) == diamond), "an interior keeps the floor that is there");
    let taken = "Existing block at -17, 55, -29. Choose an empty location or adjust the selection.";
    assert_eq!(refused(&mut w, Kind::Market, area), taken, "the lowest block is named");
    assert!(refused(&mut w, Kind::Castle, area).starts_with("For a castle, select at least 13 × 8 × 13"));
    assert_eq!(
        refused(&mut w, Kind::Roof, slab),
        "Existing block at -16, 56, -28. Choose an empty location or adjust the selection.",
        "a roof only replaces blocks in its own box"
    );
    // A furnished block stays, also under a floor or roof.
    let mut w = World::default();
    let data = Arc::new(Tag::map([("id", "minecraft:barrel".into())]));
    w.put_with(ANCHOR, block("barrel"), Some(data.clone())).unwrap();
    assert_eq!(refused(&mut w, Kind::Floor, area), taken);
    assert_eq!(refused(&mut w, Kind::Roof, area), taken);
    assert_eq!(w.tile(ANCHOR), Some(&data));
    let far = Area::sized(Pos::splat(29_999_990), Pos::new(13, 12, 11));
    assert!(refused(&mut w, Kind::House, far).starts_with("For a house"));
    let high = Area::sized(Pos::new(0, 30_000_000, 0), Pos::new(9, 1, 9));
    assert_eq!(refused(&mut w, Kind::Roof, high), "The roof would extend beyond the project limits.");
    let long = Area::sized(Pos::ZERO, Pos::new(129, 1, 1));
    assert!(refused(&mut w, Kind::Floor, long).starts_with("Generate one section at a time"));
}
#[test]
fn a_surveyed_floor() {
    let area = Area::sized(ANCHOR, Pos::new(9, 5, 9));
    let slab = Area::sized(ANCHOR, Pos::new(9, 1, 9));
    let mut terrain = World::default();
    slab.cells().for_each(|p| terrain.put(p, block("cobblestone")).unwrap());
    let mut w = World::default();
    attach_survey(&mut w, &terrain, ANCHOR, 0).unwrap();
    let taken = "Existing block at -17, 55, -29. Choose an empty location or adjust the selection.";
    assert_eq!(refused(&mut w, Kind::Market, area), taken);
    let site = w.clone();
    w.edit("Interior", |w| generate(w, area, &Design::new(Kind::Interior))).unwrap();
    let changes = site_changes(&w, area).unwrap();
    assert!(changes.additions > 0 && changes.replacements == 0, "{}", changes.summary());
    assert!(slab.cells().all(|p| w.get(p).is_air()), "the surveyed floor stays");
    w.undo();
    assert!(w.count == 0 && w.parts.is_empty() && w.extensions == site.extensions);
    // On a protected site the same interior is refused with the edit, and nothing stays.
    protect_area(&mut w, area, true).unwrap();
    let refusal = w.edit("Interior", |w| {
        generate(w, area, &Design::new(Kind::Interior))?;
        validate_site_edit(w)?;
        Ok(())
    });
    assert!(refusal.unwrap_err().0.starts_with("This edit affects a protected site cell at "));
    assert!(w.count == 0 && w.parts.is_empty());
}
#[test]
fn floors_and_roofs_replace_their_box() {
    let area = Area::sized(ANCHOR, Pos::new(9, 5, 9));
    let mut w = World::default();
    let (stone, gold) = (block("stone"), block("gold_block"));
    w.put(ANCHOR, stone).unwrap();
    w.put(ANCHOR + Pos::Y, gold).unwrap();
    let floor = Design {
        variant: 2,
        material: Some("oak_planks".into()),
        trim: Some("minecraft:stone_bricks".into()),
        ..Design::new(Kind::Floor)
    };
    generate(&mut w, area, &floor).unwrap();
    assert_eq!(
        [Pos::ZERO, Pos::X, Pos::Y].map(|p| w.get(ANCHOR + p)),
        [block("oak_planks"), block("stone_bricks"), gold]
    );
    // The roof covers nothing in the middle of its first layer, so old blocks there go.
    let mut w = World::default();
    let inner = ANCHOR + Pos::new(4, 0, 4);
    w.put(inner, stone).unwrap();
    w.put(ANCHOR + Pos::new(8, 0, 8), stone).unwrap();
    let roof = Design { material: Some("oak_planks".into()), ..Design::new(Kind::Roof) };
    generate(&mut w, Area::sized(ANCHOR, Pos::new(9, 1, 9)), &roof).unwrap();
    assert_eq!((w.bounds().hi.y, w.get(ANCHOR).short()), (ANCHOR.y + 4, "oak_stairs"));
    assert!(w.get(inner).is_air() && w.intent.is_empty());
}
#[test]
fn names_and_repeated_details() {
    let area = Area::sized(ANCHOR, Pos::new(9, 5, 9));
    let shift = Pos::new(18, 0, 0);
    let garden =
        Design { name: " Orchard ".into(), style: "cherry".into(), seed: 754, ..Design::new(Kind::Garden) };
    let mut w = World::default();
    let first = generate(&mut w, area, &garden).unwrap();
    let second = generate(&mut w, area.moved(shift), &garden).unwrap();
    assert!(area.cells().all(|p| w.get(p) == w.get(p + shift)));
    assert_eq!((first.parts, second.parts), (0..2, 2..4));
    let names: Vec<_> = w.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Orchard", "Orchard · Fountain", "Orchard 2", "Orchard · Fountain 2"]);
    // A long name is cut so the label still fits.
    let long = Design { name: "é".repeat(80), ..garden };
    let parts = plan(&long, Pos::new(9, 5, 9)).unwrap().parts;
    assert_eq!(parts[1].name, format!("{} · Fountain", "é".repeat(69)));
    let odd = Design { material: Some(String::new()), ..Design::new(Kind::Floor) };
    assert_eq!(plan(&odd, Pos::ONE).unwrap_err().0, "Choose a solid building block for material.");
    assert_eq!(Kind::parse("barn").unwrap_err().0, "Choose a supported design type.");
}
#[test]
fn parts_survive_saving() {
    let w = built(Area::sized(ANCHOR, Kind::Castle.standard()), Design::new(Kind::Castle));
    let read = load_bytes(&project_bytes(&w).unwrap()).unwrap();
    assert_eq!((names(&read), &read.parts), (names(&w), &w.parts));
}
