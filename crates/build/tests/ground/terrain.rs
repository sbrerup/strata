use crate::*;
use serde_json::Value;
use strata_build::terrain::{self, Biome, Operation, Plan, Settings};
use strata_core::Survey;

fn hilly() -> World {
    let mut w = World::default();
    for (x, z) in (-7..=8).flat_map(|x| (-9..=7).map(move |z| (x, z))) {
        let h = 2 + ((x + 7) * (x + 7) + 3 * (z + 9)) % 5;
        for y in 0..=h {
            let id = if y == h {
                "grass_block"
            } else if y + 2 >= h {
                "dirt"
            } else {
                "stone"
            };
            w.put(at(x, y, z), block(id)).unwrap();
        }
    }
    w.put(at(0, 7, 1), block("gold_block")).unwrap();
    w.put(at(3, 7, 3), block("water")).unwrap();
    w
}
/// The settings of a recorded case.
pub fn recorded(c: &Value) -> Settings {
    Settings {
        operation: Operation::ALL[int(&c["mode"]) as usize],
        biome: Biome::ALL[int(&c["biome"]) as usize],
        amount: int(&c["amount"]),
        level: int(&c["level"]),
        soil: int(&c["soil"]),
        seed: int(&c["seed"]),
        planting: int(&c["density"]),
        width: int(&c["width"]),
        x: int(&c["x"]),
        z: int(&c["z"]),
        east: c["east"] == true,
    }
}
#[test]
fn matches_the_first_version() {
    let (base, empty) = (hilly(), World::default());
    let cases = cases(include_bytes!("../data/terrain.json.gz"));
    assert_eq!(cases.len(), 15);
    for c in cases {
        let s = recorded(&c);
        let label = format!("{:?} {:?} east {}", s.operation, s.biome, s.east);
        let w = if c["scene"] == "base" { &base } else { &empty };
        let plan = terrain::plan(w, None, area(&c["area"]), &s).unwrap();
        assert_writes(&label, &plan.writes, &c["writes"]);
        let counts = [plan.added, plan.excavated, plan.replaced, plan.skipped, plan.plants, plan.open_edges];
        let wanted = ["added", "excavated", "replaced", "skipped", "plants", "banks"];
        assert_eq!(counts.map(|n| n as i32), wanted.map(|k| int(&c[k])), "{label}");
        let row = |r: &[u8]| {
            let pixels = r.chunks(4).map(|p| format!("{:02x}{:02x}{:02x}", p[0], p[1], p[2]));
            pixels.collect::<Vec<_>>().join(" ")
        };
        let rows: Vec<_> = plan.map.rgba.chunks(plan.map.width as usize * 4).map(row).collect();
        assert_eq!(serde_json::json!(rows), c["map"], "{label}: map");
    }
}

fn settings(area: Area, operation: Operation, biome: Biome) -> Settings {
    let mut s = Settings::new(area, 0);
    s.biome = biome;
    s.operate(operation);
    s
}
fn change(w: &mut World, survey: Option<&Survey>, area: Area, s: &Settings) -> Plan {
    let plan = terrain::plan(w, survey, area, s).unwrap();
    w.edit("Edit terrain", |w| terrain::apply(w, &plan)).unwrap();
    plan
}
#[test]
fn a_row_of_edits() {
    use Operation::*;
    let area = Area::new(at(-7, 0, -7), at(7, 15, 7));
    let gold = block("gold_block");
    let mut w = World::default();
    w.put(at(0, 6, 1), gold).unwrap();
    w.put(at(8, 0, 0), gold).unwrap();
    let mut run = |operation, biome, amount, level, planting| {
        let s = Settings { amount, level, planting, ..settings(area, operation, biome) };
        change(&mut w, None, area, &s);
        w.snapshot()
    };
    let w = run(Flatten, Biome::Grassland, 2, 4, 0);
    assert_eq!(
        (name(&w, 0, 4, 0), name(&w, 0, 0, 0), name(&w, 0, 6, 1)),
        ("grass_block", "stone", "gold_block")
    );
    assert!(w.get(at(0, 4, 1)).is_air() && w.get(at(8, 0, 0)) == gold, "occupied columns stay");
    assert_eq!(name(&run(Hill, Biome::Grassland, 4, 4, 0), 0, 8, 0), "grass_block");
    let w = run(Smooth, Biome::Grassland, 3, 4, 0);
    assert!(w.get(at(0, 8, 0)).is_air() && !w.get(at(0, 5, 0)).is_air());
    let w = run(Terrace, Biome::Grassland, 3, 0, 0);
    assert_eq!((name(&w, 7, 4, 0), name(&w, 7, 3, 0)), ("air", "grass_block"));
    assert_eq!(name(&run(Valley, Biome::Grassland, 2, 0, 0), 0, 6, 0), "air");
    let w = run(Layers, Biome::Desert, 1, 0, 0);
    assert_eq!([3, 2, 0].map(|y| name(&w, 7, y, 0)), ["sand", "sandstone", "terracotta"]);

    let mut plants = w.snapshot();
    let s = Settings { planting: 100, ..settings(area, Plant, Biome::Desert) };
    assert!(change(&mut plants, None, area, &s).plants > 0);
    assert!(area.cells().any(|p| plants.get(p).short() == "cactus"));
    let mut river = w.snapshot();
    let s = Settings { amount: 2, level: 4, ..settings(area, River, Biome::Taiga) };
    change(&mut river, None, area, &s);
    assert_eq!(name(&river, 0, 4, 0), "water");
    let mut coast = w.snapshot();
    let s = Settings { amount: 3, level: 4, ..settings(area, Coast, Biome::Grassland) };
    change(&mut coast, None, area, &s);
    assert_eq!((name(&coast, -6, 4, 0), name(&coast, 6, 4, 0)), ("water", "grass_block"));
    let mut taiga = w.snapshot();
    let s = Settings { amount: 2, level: 3, planting: 100, ..settings(area, Flatten, Biome::Taiga) };
    change(&mut taiga, None, area, &s);
    assert!(area.cells().any(|p| taiga.get(p).short() == "spruce_log"));
    assert_sound(&taiga);
    let count = taiga.count;
    taiga.undo();
    assert_eq!(taiga.count, w.count);
    taiga.redo();
    assert_eq!(taiga.count, count);
}
#[test]
fn a_survey_is_cut_and_protected_ground_stays() {
    let mut site = World::default();
    fill(&mut site, at(0, 0, 0), at(6, 2, 6), stone());
    let column = Area::new(at(3, 0, 3), at(3, 2, 3));
    let survey = Survey { terrain: site, protected: vec![column], ..Survey::default() };
    let area = Area::new(at(0, 0, 0), at(6, 3, 6));
    let mut w = World::default();
    let s = Settings { level: 1, planting: 0, ..settings(area, Operation::Flatten, Biome::Grassland) };
    let plan = change(&mut w, Some(&survey), area, &s);
    assert_eq!(
        (plan.needs_consent(), plan.excavated, plan.skipped, plan.first),
        (true, 48, 1, Some(at(0, 0, 0)))
    );
    assert!(w.intent.clears(at(1, 2, 1)) && !w.intent.clears(at(3, 2, 3)) && w.get(at(3, 1, 3)).is_air());
    // Flattening what is already flat changes nothing.
    let plan = terrain::plan(&w, Some(&survey), area, &s).unwrap();
    assert!(plan.writes.is_empty() && !plan.needs_consent());
    w.undo();
    assert!(w.intent.is_empty() && w.count == 0);
}
#[test]
fn odd_selections_and_numbers() {
    let w = World::default();
    let plan = |area, s: &Settings| terrain::plan(&w, None, area, s);
    let s = settings(Area::at(Pos::ZERO), Operation::Hill, Biome::Grassland);
    for size in [at(1025, 1, 1), at(1, 1, 1025), at(200, 200, 101)] {
        let error = plan(Area::sized(Pos::ZERO, size), &s).unwrap_err().0;
        assert_eq!(error, "Choose a region up to 1,024 blocks per side and four million cells.");
    }
    assert!(plan(Area::EMPTY, &s).is_err());
    let area = Area::new(at(-5, 0, -5), at(5, 9, 5));
    for operation in Operation::ALL {
        for n in [i32::MIN, -1, 0, i32::MAX] {
            let wild = Settings {
                operation,
                amount: n,
                level: n,
                soil: n,
                seed: n,
                planting: n,
                width: n,
                x: n,
                z: n,
                ..s.clone()
            };
            plan(area, &wild).unwrap();
        }
        plan(Area::at(Pos::ZERO), &settings(Area::at(Pos::ZERO), operation, Biome::Taiga)).unwrap();
    }
    // A column right at the edge of the world.
    let edge = Area::at(at(30_000_000, 30_000_000, 30_000_000));
    plan(edge, &settings(edge, Operation::Plant, Biome::Grassland)).unwrap();
}
