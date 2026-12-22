mod common;

use common::{cases, compare, compare_parts, names, pos};
use serde_json::Value;
use strata_build::style::{
    Action, Batch, DEFAULTS, Finding, Findings, KEY, Kit, ROLES, Review, Settings, Shape, generate, kits,
    preview, run, selection_is_panel,
};
use strata_core::format::{load_bytes, project_bytes};
use strata_core::{Area, Map, Pos, Result, Tag, World, block};
use strata_plan::checks::{Around, check_build};

/// For tests that place nothing with a support.
fn unchecked(_: &World, _: Area) -> Findings {
    Findings::default()
}
fn kit_data() -> Tag {
    let mut kit = Tag::map([("Amount", 12.into()), ("Name", "Test".into())]);
    for (role, name) in ROLES.iter().zip(DEFAULTS) {
        kit.set(role, name);
    }
    kit
}
/// The kits that the recorded shapes were made with, by their label.
fn recorded_kit(label: &str) -> Tag {
    let mut kit = kit_data();
    if label.starts_with("amount100") {
        kit.set("Amount", 100).set("Weighted", 0).set("MinY", 1).set("MaxY", 1).set("MinFaces", 2);
        kit.set("Adjacent", "dark_oak_log");
    } else if label.starts_with("amount60") {
        kit.set("Amount", 60);
    } else if label.starts_with("bay") {
        let mut w = World::default();
        let panel = Area::new(Pos::ZERO, Pos::new(2, 1, 0));
        for p in panel.cells().filter(|p| *p != Pos::new(1, 1, 0)) {
            w.put(p, block(if p.x == 1 { "blue_stained_glass" } else { "oak_log" })).unwrap();
        }
        w.selection = Some(panel);
        let settings = Settings { name: "Test".into(), ..Settings::fresh(0) };
        run(&mut w, &Action::Save { settings, capture: true }, false, &unchecked).unwrap();
        return kits(&w)[0].clone();
    } else {
        assert_eq!(label, "default");
    }
    kit
}

#[test]
fn every_recorded_shape() {
    let all = cases(include_bytes!("data/style.json.gz"));
    assert_eq!(all.len(), 113);
    let mut wrong = Vec::new();
    for case in all.iter().filter(|c| c["batch"].is_null() && c["noise"].is_null()) {
        let kit = Kit::read(&recorded_kit(case["kit"].as_str().unwrap())).unwrap();
        let shape = Shape::ALL[case["shape"].as_u64().unwrap() as usize];
        let seed = case["seed"].as_u64().unwrap() as u32;
        match (generate(&kit, shape, pos(&case["size"]), seed), case["error"].as_str()) {
            (Err(e), Some(expected)) => assert_eq!(e.0, expected),
            (Ok(model), None) => {
                assert_eq!(model.pattern.size, pos(&case["outSize"]));
                assert_eq!(model.weathered as u64, case["weathered"].as_u64().unwrap());
                let blocks: Map<_> = model.pattern.blocks.iter().map(|(p, id)| (*p, id.name())).collect();
                if let Err(e) = compare(&blocks, &case["result"]) {
                    wrong.push(format!("{shape:?} {} {}: {e}", case["size"], case["kit"]));
                }
            }
            (result, expected) => panic!("{case}: {result:?} instead of {expected:?}"),
        }
    }
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn every_recorded_batch() {
    let all = cases(include_bytes!("data/style.json.gz"));
    for case in all.iter().filter(|c| c["batch"] == true) {
        let n = |key: &str| case[key].as_i64().unwrap() as i32;
        let mut w = World::default();
        let settings = Settings { name: "Test".into(), ..Settings::fresh(0) };
        run(&mut w, &Action::Save { settings, capture: false }, true, &unchecked).unwrap();
        let batch = Batch {
            shape: Shape::ALL[n("shape") as usize],
            size: pos(&case["size"]),
            seed: n("seed"),
            origin: pos(&case["origin"]),
            count: n("count"),
            columns: n("columns"),
            gap: n("gap"),
            vary: case["vary"] == Value::Bool(true),
        };
        let review = run(&mut w, &Action::Build { kit: 0, batch }, true, &unchecked).unwrap();
        compare(&names(&w), &case["result"]).unwrap();
        compare_parts(&w.parts, &case["parts"]);
        assert_eq!(review.summary.replace(',', ""), case["summary"].as_str().unwrap().replace(',', ""));
        assert_eq!(w.selection, Some(common::area(&case["selection"])));
    }
}

/// The build check as the editor supplies it.
fn standalone(w: &World, area: Area) -> Findings {
    let report = check_build(w, area, Around::Nothing, 0);
    let list = report.issues.into_iter().map(|i| Finding { at: i.at, id: i.id, reason: i.reason });
    Findings { total: report.count, list: list.collect() }
}
/// One dialog action as the editor applies it.
fn act(w: &mut World, action: Action) -> Result<Review> {
    let shown = preview(w, &action, true, &standalone);
    let review = w.edit(action.label(), |w| run(w, &action, true, &standalone));
    assert_eq!(shown.map(|(_, r)| r.summary), review.clone().map(|r| r.summary));
    review
}
fn select(w: &mut World, lo: [i32; 3], hi: [i32; 3]) {
    w.selection = Some(Area::new(lo.into(), hi.into()));
}
fn opening(w: &World) -> Batch {
    Batch::opening(kits(w).first(), w.selection, Pos::ZERO)
}
fn revision(w: &World, change: impl FnOnce(&mut Settings)) -> Action {
    let mut settings = Settings::read(&kits(w)[0]);
    change(&mut settings);
    Action::Revise { kit: 0, settings, capture: false }
}
fn material(role: &str, name: &'static str) -> impl FnOnce(&mut Settings) {
    let i = ROLES.iter().position(|r| *r == role).unwrap();
    move |s| s.materials[i] = name.into()
}

#[test]
fn twenty_buildings_follow_their_kit() {
    let mut w = World::default();
    let glass = block("blue_stained_glass");
    let panel = Area::new(Pos::new(-10, 0, 0), Pos::new(-8, 1, 0));
    for p in panel.cells() {
        w.put(p, if p.x == -9 { glass } else { block("oak_log") }).unwrap();
    }
    w.selection = Some(panel);
    assert!(selection_is_panel(&w));
    let settings = Settings { name: " Harbour ".into(), ..Settings::fresh(0) };
    act(&mut w, Action::Save { settings, capture: true }).unwrap();
    select(&mut w, [0, 0, 0], [8, 4, 8]);
    let batch = Batch { count: 20, seed: 31, ..opening(&w) };
    act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    assert_eq!((w.parts.len(), w.get(Pos::new(2, 1, 0))), (20, glass), "the captured window appears");
    assert_eq!(w.parts[0].name, "Harbour House 1");
    let mut footprints = std::collections::HashSet::new();
    let trim = |w: &World, y| -> Vec<_> {
        w.parts.iter().map(|p| w.get(p.source.lo + Pos::new(0, y, 0)).short()).collect()
    };
    w.parts.iter().for_each(|p| {
        footprints.insert((p.source.size().x, p.source.size().z));
    });
    assert_eq!((footprints.len(), trim(&w, 1)), (20, vec!["dark_oak_log"; 20]));

    let first = w.parts[0].source;
    w.selection = Some(first);
    let (count, before) = (w.count, opening(&w));
    let blocked = act(&mut w, Action::Build { kit: 0, batch: before }).unwrap_err();
    assert_eq!(blocked.0, "Existing block at 0  0  0. Move the batch to an empty area.");
    assert_eq!((w.count, w.parts.len()), (count, 20));

    // Hand edits survive a revision, also in a kit saved before the filters existed.
    let (custom, removed, corner) = (Pos::new(0, 1, 0), Pos::new(0, 2, 0), Pos::new(0, 3, 0));
    let gold = block("gold_block");
    w.put(custom, gold).unwrap();
    w.put(removed, block("air")).unwrap();
    let root = w.extensions_mut().get_mut(KEY).unwrap();
    let kit = &mut root.get_mut("Kits").unwrap().items_mut().unwrap()[0];
    for key in ["MinY", "MaxY", "MinFaces", "Weighted", "Adjacent"] {
        assert!(kit.remove(key).is_some());
    }
    let mut w = load_bytes(&project_bytes(&w).unwrap()).unwrap();
    let action = revision(&w, material("Trim", "birch_log"));
    let review = act(&mut w, action).unwrap();
    assert!(review.summary.contains(" in 20 designs. 2 manual edits protected. 0 missing,"), "{review:?}");
    assert!(w.get(custom) == gold && w.get(removed).is_air());
    assert_eq!(trim(&w, 3), vec!["birch_log"; 20]);
    w.undo();
    assert_eq!(w.get(corner), block("dark_oak_log"));
    w.redo();

    // The last batch can be repeated somewhere else.
    w.selection = None;
    let batch = Batch { origin: Pos::new(200, 0, 0), ..opening(&w) };
    assert_eq!((batch.count, batch.seed, batch.size), (20, 31, Pos::new(9, 5, 9)));
    act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    assert_eq!(w.parts.len(), 40);
    for i in 1..20 {
        let (a, b) = (w.parts[i].source, w.parts[i + 20].source);
        assert_eq!(a.size(), b.size());
        assert!(a.cells().all(|p| w.get(p) == w.get(p - a.lo + b.lo)), "building {i}");
    }
    w.selection = Some(first);
    let review = act(&mut w, Action::Detach { kit: 0 }).unwrap();
    assert_eq!(review.summary, "Keep all blocks in Harbour House 1 and stop applying shared updates.");
    let again = act(&mut w, Action::Detach { kit: 0 }).unwrap_err();
    assert_eq!(again.0, "This part is independent of the chosen kit.");
    let action = revision(&w, material("Trim", "spruce_log"));
    act(&mut w, action).unwrap();
    assert_eq!([corner, Pos::new(200, 3, 0)].map(|p| w.get(p).short()), ["birch_log", "spruce_log"]);
    for (i, shape) in (0..).zip(Shape::ALL).skip(1) {
        select(&mut w, [0, i * 20, 0], [8, i * 20 + 5, 8]);
        let batch = Batch { shape, count: 1, ..opening(&w) };
        act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    }
    assert_eq!(w.parts.len(), 49);
}

#[test]
fn weathering_rules_stay_with_the_kit() {
    let mut w = World::default();
    let settings = Settings {
        amount: 100,
        weighted: false,
        min_y: 1,
        max_y: 1,
        min_faces: 2,
        adjacent: "dark_oak_log".into(),
        ..Settings::fresh(0)
    };
    assert_eq!(settings.name, "Village 1");
    act(&mut w, Action::Save { settings: settings.clone(), capture: false }).unwrap();
    let at = Pos::new(10, 65, 20);
    w.selection = Some(Area::new(at, at + Pos::new(8, 4, 0)));
    let batch = Batch { shape: Shape::Facade, ..opening(&w) };
    act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    let get = |w: &World, x, y| w.get(at + Pos::new(x, y, 0)).short();
    assert_eq!(
        [(1, 1), (7, 1), (2, 1), (1, 2)].map(|(x, y)| get(&w, x, y)),
        ["mossy_stone_bricks", "mossy_stone_bricks", "stone_bricks", "stone_bricks"]
    );
    w.put(at + Pos::new(7, 1, 0), block("gold_block")).unwrap();
    let action = revision(&w, |s| {
        assert_eq!(*s, settings);
        s.min_faces = 3;
    });
    act(&mut w, action).unwrap();
    assert_eq!((get(&w, 1, 1), get(&w, 7, 1)), ("stone_bricks", "gold_block"));
    w.undo();
    assert_eq!(get(&w, 1, 1), "mossy_stone_bricks");
}

#[test]
fn a_revision_must_not_break_supports() {
    let mut w = World::default();
    let low = Pos::new(-5, 0, 0);
    w.put(low, block("oak_stairs[facing=north,half=top]")).unwrap();
    w.put(low + Pos::Y, block("torch")).unwrap();
    let bay = Area::new(low, low + Pos::Y);
    w.selection = Some(bay);
    act(&mut w, Action::Save { settings: Settings::fresh(0), capture: true }).unwrap();
    select(&mut w, [0, 0, 0], [8, 3, 8]);
    let batch = opening(&w);
    assert_eq!(batch.size, Pos::new(9, 4, 9));
    act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    let stairs = Pos::new(8, 1, 1);
    assert_eq!((w.get(stairs).prop("facing"), w.get(stairs + Pos::Y).short()), ("east", "torch"));
    w.put(low, block("oak_stairs[facing=north,half=bottom]")).unwrap();
    w.selection = Some(bay);
    let Action::Revise { kit, settings, .. } = revision(&w, |_| {}) else { unreachable!() };
    let refused = act(&mut w, Action::Revise { kit, settings, capture: true }).unwrap_err();
    assert!(refused.0.starts_with("Torch at ") && refused.0.ends_with(". Missing support below block"));
    assert_eq!(w.get(stairs).prop("half"), "top");
}

#[test]
fn refusals() {
    let mut w = World::default();
    let batch = opening(&w);
    let save = |settings| Action::Save { settings, capture: false };
    let error = |w: &mut World, action| act(w, action).unwrap_err().0;
    assert_eq!(error(&mut w, Action::Build { kit: 0, batch: batch.clone() }), "Save a kit first.");
    let fresh = Settings::fresh(0);
    act(&mut w, save(fresh.clone())).unwrap();
    let with = |change: &dyn Fn(&mut Settings)| {
        let mut s = Settings::fresh(1);
        change(&mut s);
        save(s)
    };
    for (action, text) in [
        (save(Settings { name: "VILLAGE 1".into(), ..fresh }), "A kit with this name already exists."),
        (with(&|s| s.name = " ".into()), "Name the kit using up to 45 characters."),
        (with(&|s| s.materials[0] = "ston".into()), "Choose a valid block for Wall."),
        (with(&|s| s.materials[2] = "oak_log[axis=w]".into()), "Choose a valid block for Trim."),
        (with(&|s| s.materials[3] = "stone".into()), "Select a stair block for the roof and steps."),
        (with(&|s| s.materials[5] = "stone".into()), "Select leaves for tree foliage."),
        (with(&|s| s.min_y = 128), "Choose a valid weathering height range and exposure."),
        (with(&|s| s.adjacent = "air".into()), "Choose a nearby block from the list or clear the field."),
        (Action::Detach { kit: 0 }, "Select a generated part using the Parts panel."),
        (
            Action::Save { settings: Settings::fresh(1), capture: true },
            "Select a one-block-deep wall or window up to 32 blocks wide and tall.",
        ),
    ] {
        assert_eq!(error(&mut w, action), text);
    }
    let large = Batch { count: 100, size: Batch::MAX_SIZE, ..batch.clone() };
    assert_eq!(
        error(&mut w, Action::Build { kit: 0, batch: large }),
        "Use a smaller batch or reduce the footprint."
    );
    let low = Batch { shape: Shape::House, size: Pos::new(4, 5, 9), ..batch };
    assert_eq!(
        error(&mut w, Action::Build { kit: 0, batch: low }),
        "Use at least 5 blocks across and 4 blocks high."
    );
    assert_eq!((kits(&w).len(), w.history.len(), w.count), (1, 1, 0));
}

#[test]
fn a_turned_building_is_still_recognized() {
    use strata_core::Transform;
    use strata_core::parts::transform_parts;
    use strata_core::pattern::{Pattern, Stamp};
    let mut w = World::default();
    act(&mut w, Action::Save { settings: Settings::fresh(0), capture: false }).unwrap();
    let batch = Batch { size: Pos::new(9, 5, 11), ..opening(&w) };
    act(&mut w, Action::Build { kit: 0, batch }).unwrap();
    for t in [Transform::Rotate, Transform::MirrorX] {
        w.edit("Turn", |w| {
            let area = w.parts[0].source;
            let mut pattern = Pattern::copy(w, area, false)?;
            pattern.transform(t)?;
            area.cells().try_for_each(|p| w.put(p, block("air")))?;
            transform_parts(w, area, t, Pos::ZERO)?;
            pattern.stamp(w, area.lo, Stamp::default())
        })
        .unwrap();
        for trim in ["birch_log", "dark_oak_log"] {
            let action = revision(&w, material("Trim", trim));
            let review = act(&mut w, action).unwrap();
            assert!(review.summary.contains(" in 1 design. 0 manual edits protected. 0 "), "{review:?}");
            assert_eq!(w.get(w.parts[0].source.lo + Pos::Y).short(), trim);
        }
    }
}
