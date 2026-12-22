use crate::*;
use serde_json::Value;
use std::collections::BTreeMap;
use strata_build::district::{self, District, Plan, Plot, Revision, Settings};
use strata_build::walk::{WalkOptions, trace_route};
use strata_core::survey::{attach_survey, protect_area};
use strata_core::{Survey, Tag};

pub fn recorded(c: &Value) -> Settings {
    let n = |k: &str| int(&c[k]);
    let mut s = Settings {
        origin: pos(&c["origin"]),
        columns: n("columns"),
        rows: n("rows"),
        half: n("half"),
        raise: n("raise"),
        rise: n("rise"),
        setback: n("setback"),
        floors: n("floors"),
        limit: n("limit"),
        roof: n("roof"),
        route: n("route"),
        planting: n("planting"),
        depth: n("depth"),
        gate: c["gate"] == true,
        ..Settings::default()
    };
    for (key, p) in c["plots"].as_object().unwrap() {
        let plot = Plot {
            build: p["build"] == true,
            floors: int(&p["floors"]),
            zone: int(&p["use"]),
            setback: int(&p["setback"]),
            limit: int(&p["limit"]),
        };
        s.plots.insert(key.parse().unwrap(), plot);
    }
    s
}
fn preview(w: &World, s: &Settings, before: Option<&District>) -> strata_core::Result<Plan> {
    district::plan(w, None, s, before, WalkOptions::default())
}
#[test]
fn matches_the_first_version() {
    let mut w = World::default();
    let cases = cases(include_bytes!("../data/district.json.gz"));
    assert_eq!(cases.len(), 6);
    for c in cases {
        let label = c["case"].as_str().unwrap();
        let settings = recorded(&c);
        let before = district::saved(&w).unwrap();
        let scene = if label.contains("default") { &mut w } else { &mut World::default() };
        let before = before.filter(|_| label.starts_with("revise"));
        let plan = preview(scene, &settings, before.as_ref());
        if let Some(error) = c["error"].as_str() {
            assert_eq!(plan.unwrap_err().0, error);
            continue;
        }
        let plan = plan.unwrap();
        assert_writes(label, &plan.writes, &c["writes"]);
        let counts = [
            plan.owned.len(),
            plan.houses,
            plan.crossings,
            plan.obstructed,
            plan.preserved,
            plan.excavation,
            plan.grading,
            plan.conflicts,
            plan.failed_routes,
            plan.map.width as usize,
            plan.map.height as usize,
        ];
        let size = &c["mapSize"];
        let wanted = [
            &c["owned"],
            &c["buildings"],
            &c["crossings"],
            &c["warning"],
            &c["locked"],
            &c["excavation"],
            &c["fill"],
            &c["conflicts"],
            &c["failedRoutes"],
            &size[0],
            &size[1],
        ];
        assert_eq!(counts.map(|n| n as i32), wanted.map(int), "{label}");
        assert_eq!(plan.extent, area(&c["extent"]), "{label}");
        let impacts = c["impacts"].as_array().unwrap();
        assert_eq!(plan.impacts.len(), impacts.len());
        for (i, wanted) in plan.impacts.iter().zip(impacts) {
            assert_eq!(i.name, wanted["name"].as_str().unwrap());
            assert_eq!(i.at, pos(&wanted["at"]), "{label} {}", i.name);
            let length = i.access.length.map_or(-1, |n| n as i32);
            assert_eq!(
                [i.base_edits as i32, i.obstructed as i32, length, i.access.vertical as i32],
                ["baseEdits", "blocked", "length", "vertical"].map(|k| int(&wanted[k])),
                "{label} {}",
                i.name
            );
        }
        let pixels = plan.map.rgba.chunks(4).map(|p| format!("{:02x}{:02x}{:02x}", p[0], p[1], p[2]));
        assert_eq!(hex(pixels.collect::<String>()), c["mapSha256"].as_str().unwrap(), "{label}: map");
        scene.edit("Waterfront district", |w| district::apply(w, &plan)).unwrap();
        let saved = district::saved(&reopened(scene)).unwrap().unwrap();
        assert_eq!((&saved.settings, &saved.owned), (&settings, &plan.owned), "{label}");
    }
}

fn change(w: &mut World, survey: Option<&Survey>, s: &Settings) -> Plan {
    let before = district::saved(w).unwrap();
    let plan = district::plan(w, survey, s, before.as_ref(), WalkOptions::default()).unwrap();
    w.edit("Update waterfront", |w| district::apply(w, &plan)).unwrap();
    plan
}
fn door() -> Id {
    block("spruce_door[facing=north,half=lower]")
}
/// The published revision of the forty houses.
fn revised() -> Settings {
    Settings { raise: 3, half: 4, floors: 3, roof: 1, ..Settings::default() }
}

#[test]
fn a_revision_over_a_survey() {
    let mut w = World::default();
    let plan = change(&mut w, None, &Settings::default());
    assert_eq!(plan.impacts.len(), 52);
    assert!(plan.summary().starts_with("40 buildings  ·  12 crossings  ·  "), "{}", plan.summary());
    assert!(plan.summary().ends_with(" Verify doors, water, ladders and rails in game."));
    let (entry, raised, detail) = (at(5, 1, 5), at(5, 4, 7), at(20, 0, -1));
    assert!(w.get(entry) == door() && w.count > 40_000);
    assert_sound(&w);
    assert!(!w.get(at(-12, 5, 0)).is_air() && w.get(at(-12, 2, 0)).is_air(), "the passage is open");

    // The built district becomes the survey, as in the published trial.
    let built = w.snapshot();
    let gate = Settings::default().gatehouse();
    let survey = Survey { terrain: w.snapshot(), protected: vec![gate], ..Survey::default() };
    for landmarks in [vec![], vec![Area::at(detail)]] {
        let mut w = reopened(&built);
        let before = district::saved(&w).unwrap().unwrap();
        let extra = landmarks.len();
        let s = Settings { landmarks, ..revised() };
        let plan = change(&mut w, Some(&survey), &s);
        for i in &plan.impacts {
            assert!(i.exterior() == "Clear" && i.base_edits > 0, "{}", i.name);
            assert_eq!(i.interior(), if i.plot.is_some() { "Reachable" } else { "—" });
            assert_eq!(plan.place(i, Some(&before)).contains(" → "), i.plot.is_some());
        }
        assert_eq!(plan.place(&plan.impacts[12], Some(&before)), "5, 1, 5 → 5, 4, 7");
        let (mut removed, mut altered) = (0, 0);
        built.visit(built.bounds(), |p, id| {
            removed += usize::from(w.get(p).is_air());
            altered += usize::from(w.get(p) != id);
        });
        assert_eq!(plan.writes.len(), altered + removed + (w.count - built.count) as usize);
        assert_eq!(plan.excavation, removed);
        assert_eq!(w.count, [120_143, 120_138][extra]);
        if extra == 0 {
            assert!(plan.summary().contains("  ·  32,509 new grading cells  ·  "), "{}", plan.summary());
        }
        assert_eq!((w.get(raised), name(&w, 2, 16, 7)), (door(), "brick_stairs[facing=east]"));
        assert_ne!(w.get(entry), door());
        gate.cells().for_each(|p| assert_eq!(w.get(p), built.get(p), "gatehouse at {p}"));
        assert!(extra == 0 || w.get(detail) == built.get(detail));
        let count = w.count;
        w.undo();
        assert!(w.count == built.count && w.get(entry) == door());
        w.redo();
        assert!(w.count == count && w.get(raised) == door());
    }
}
#[test]
fn plots_and_limits() {
    let mut w = World::default();
    change(&mut w, None, &Settings::default());
    change(&mut w, None, &revised());
    let before = district::saved(&w).unwrap();
    let mut s = before.as_ref().unwrap().settings.clone();
    s.limit = 1;
    assert_eq!(preview(&w, &s, before.as_ref()).unwrap_err().0, "Plot A1 exceeds the 1-floor limit.");
    s.limit = 4;
    let mut court = s.plot(0, 0);
    court.set_usage(3);
    let mut shop = Plot { setback: 4, limit: 2, ..Plot::default() };
    shop.set_usage(1);
    s.plots = BTreeMap::from([(Settings::plot_key(0, 0), court), (Settings::plot_key(0, 1), shop)]);
    assert_eq!(preview(&w, &s, before.as_ref()).unwrap_err().0, "Plot A2 exceeds the 2-floor limit.");
    s.plots.get_mut(&1).unwrap().limit = 3;
    let plan = change(&mut w, None, &s);
    assert!(plan.summary().starts_with("39 buildings"));
    let [court, shop] = [&plan.impacts[12], &plan.impacts[13]];
    assert_eq!(
        (court.name.as_str(), court.exterior().as_str(), court.interior()),
        ("A1 · Court", "Garden", "—")
    );
    assert_eq!((shop.name.as_str(), shop.at), ("A2 · Shop", at(16, 4, 9)));
    assert_eq!((name(&w, 5, 4, 7), name(&w, 5, 4, 10)), ("air", "oak_log"));
    assert_eq!((w.get(at(16, 4, 9)), name(&w, 16, 6, 8)), (door(), "red_wool"));

    // Changes by hand stay through a revision.
    w.put(at(30, 4, 0), block("gold_block")).unwrap();
    let mut w = reopened(&w);
    s.raise = 5;
    let plan = change(&mut w, None, &s);
    assert!(plan.preserved > 0 && name(&w, 30, 4, 0) == "gold_block");
    w.edit("Detach", |w| {
        district::detach(w);
        Ok(())
    })
    .unwrap();
    assert!(district::saved(&w).unwrap().is_none() && w.count > 40_000);
}
#[test]
fn existing_blocks_need_consent() {
    let mut w = World::default();
    w.put(at(5, 1, 5), block("gold_block")).unwrap();
    let plan = preview(&w, &Settings::default(), None).unwrap();
    assert_eq!((plan.needs_consent(), plan.conflicts, plan.first), (true, 1, Some(at(5, 1, 5))));
    assert_eq!(plan.consent_label(), "Allow replacements and excavation");
    assert!(plan.summary().contains("\n1 existing block affected, first at 5, 1, 5. "), "{}", plan.summary());
    assert!(w.count == 1 && w.extensions.is_empty());
}
#[test]
fn a_blocked_stairwell_is_not_a_blocked_street() {
    let mut w = World::default();
    change(&mut w, None, &Settings::default());
    let (threshold, barrel) = (at(5, 1, 5), at(5, 1, 6));
    let way = &district::accesses(&Settings::default())[0];
    assert_eq!((way.name.as_str(), way.start, way.finish), ("A1", at(5, 1, 2), at(4, 5, 8)));
    assert_eq!(way.area, Area::new(at(2, 0, 2), at(8, 6, 11)));
    let walk = |w: &World, open_doors, ladders| {
        let options = WalkOptions { open_doors, ladders };
        trace_route(|p| w.get(p), way.area, way.start, way.finish, options).unwrap()
    };
    let open = walk(&w, true, true);
    assert!(open.length.is_some() && open.vertical == 4);
    assert_eq!((open.path.first(), open.path.last()), (Some(&way.start), Some(&way.finish)));
    assert!(open.path.contains(&threshold) && open.path.contains(&at(3, 3, 8)));
    let closed = walk(&w, false, true);
    assert!(closed.length.is_none() && closed.obstacle == Some(threshold));
    assert!(walk(&w, true, false).length.is_none());

    let barrels = Area { lo: barrel, hi: barrel + Pos::Y };
    fill(&mut w, barrels.lo, barrels.hi, block("barrel"));
    let survey = Survey { protected: vec![barrels], ..Survey::default() };
    let stopped = walk(&w, true, true);
    assert_eq!(
        (stopped.length, stopped.obstacle, stopped.path.last()),
        (None, Some(barrel), Some(&threshold))
    );
    assert!(stopped.reason.contains("barrel"));
    let before = district::saved(&w).unwrap();
    let options = WalkOptions::default();
    let plan = district::plan(&w, Some(&survey), &Settings::default(), before.as_ref(), options).unwrap();
    let [house, next] = [&plan.impacts[12], &plan.impacts[13]];
    assert_eq!(
        (house.exterior().as_str(), house.interior(), next.interior()),
        ("Clear", "Blocked", "Reachable")
    );
    assert!(house.status().starts_with("A1 · ") && house.status().contains("5, 1, 6"), "{}", house.status());
    assert_eq!(next.status(), "A2 · 9 horizontal steps · 4 ladder steps · destination 15, 5, 8");
    assert!(plan.needs_consent() && plan.failed_routes == 1);
    assert_eq!(plan.consent_label(), "Accept conflicts and blocked access");

    let fewer = WalkOptions { ladders: false, ..options };
    let plan = district::plan(&w, None, &Settings::default(), before.as_ref(), fewer).unwrap();
    assert_eq!((plan.failed_routes, plan.impacts[13].interior()), (40, "Blocked"));
}
#[test]
fn revisions_in_words() {
    let mut w = World::default();
    let ask = Revision { raise: Some(3), street: Some(9), floors: Some(3), roof: Some("brick".into()) };
    assert_eq!(
        district::revise(&mut w, &ask).unwrap_err().0,
        "Open an existing Waterfront district to revise it."
    );
    change(&mut w, None, &Settings::default());
    w.edit("Revise", |w| district::revise(w, &ask).map(|_| ())).unwrap();
    assert_eq!(district::saved(&w).unwrap().unwrap().settings, revised());
    assert_eq!(w.count, 120_143);
    assert_sound(&w);
    for bad in [
        Revision { raise: Some(9), ..Revision::default() },
        Revision { street: Some(13), ..Revision::default() },
        Revision { roof: Some("gold".into()), ..Revision::default() },
    ] {
        assert_eq!(district::revise(&mut w, &bad).unwrap_err().0, "Invalid waterfront settings.");
    }
    let even = Revision { street: Some(8), ..Revision::default() };
    assert_eq!(district::revise(&mut w, &even).unwrap_err().0, "Choose an odd street width.");
    // Something in the doorway that may not go.
    let mut w = World::default();
    change(&mut w, None, &Settings::default());
    w.put(at(5, 1, 5), stone()).unwrap();
    let floors = Revision { floors: Some(3), ..Revision::default() };
    let error = district::revise(&mut w, &floors).unwrap_err().0;
    assert!(error.starts_with("This proposal blocks access."), "{error}");
}
#[test]
fn settings_and_damaged_records() {
    let mut s = Settings { origin: at(-7, 60, 1000), route: 2, gate: false, ..revised() };
    s.landmarks = vec![Area::new(at(-3, 0, 2), at(4, 5, 6)), Area::at(at(1, 1, 1))];
    s.plots.insert(17, Plot { build: true, floors: 2, zone: 2, setback: 1, limit: 3 });
    s.plots.insert(3, Plot { build: false, ..Plot::default() });
    let good = s.save();
    assert_eq!(Settings::load(&good).unwrap(), s);
    assert_eq!((s.street(), s.set_street(8).is_err(), s.half), (9, true, 4));
    s.set_street(11).unwrap();
    assert_eq!(s.half, 5);
    let limits = [
        ("Columns", 1, 12),
        ("Rows", 1, 5),
        ("Half", 1, 5),
        ("Raise", -4, 8),
        ("Rise", 0, 4),
        ("Setback", 1, 4),
        ("Floors", 1, 4),
        ("Limit", 1, 4),
        ("Roof", 0, 4),
        ("Route", 0, 2),
        ("Planting", 0, 2),
        ("Depth", 1, 16),
        ("Gate", 0, 1),
        ("Version", 1, 1),
    ];
    let with = |key: &str, value: Tag| {
        let mut t = good.clone();
        t.set(key, value);
        Settings::load(&t)
    };
    for (key, lo, hi) in limits {
        assert!(with(key, Tag::Int(lo)).is_ok() && with(key, Tag::Int(hi)).is_ok(), "{key}");
        for n in [lo - 1, hi + 1, i32::MAX] {
            assert_eq!(with(key, Tag::Int(n)).unwrap_err().0, "Invalid waterfront settings.", "{key} {n}");
        }
    }
    let area = good.list_of("Landmarks")[0].clone();
    let plot = |use_: i32| Tag::map([("Index", 0.into()), ("Build", 1.into()), ("Use", use_.into())]);
    assert!(with("Landmarks", Tag::list(vec![area.clone(); 128])).is_ok());
    assert!(with("Landmarks", Tag::list(vec![area; 129])).is_err());
    assert!(with("Plots", Tag::list(vec![plot(0); 61])).is_err());
    assert_eq!(with("Plots", Tag::list(vec![plot(3)])).unwrap_err().0, "Invalid plot level.");
    assert_eq!(with("Anchor", Tag::Int(4)).unwrap_err().0, "Invalid project coordinate");

    let edge = Settings { origin: at(30_000_000, 0, 0), ..Settings::default() };
    let error = preview(&World::default(), &edge, None).unwrap_err().0;
    assert_eq!(error, "Move this waterfront inside the project limits.");
    let far = Settings { origin: at(i32::MAX, 0, 0), ..Settings::default() };
    assert!(preview(&World::default(), &far, None).is_err());
    let wild = Settings { columns: i32::MAX, ..Settings::default() };
    assert!(preview(&World::default(), &wild, None).is_err());
    let deep = Settings { columns: 12, rows: 5, depth: 16, floors: 4, rise: 4, ..Settings::default() };
    let error = preview(&World::default(), &deep, None).map(|p| p.owned.len());
    assert!(error.is_ok_and(|n| n < 500_000));
}
#[test]
fn a_revision_uses_the_survey_of_the_project() {
    let mut w = World::default();
    change(&mut w, None, &Settings::default());
    let built = w.snapshot();
    let gate = Settings::default().gatehouse();
    attach_survey(&mut w, &built, built.bounds().lo, 0).unwrap();
    protect_area(&mut w, gate, true).unwrap();
    let mut w = reopened(&w);
    let ask = Revision { raise: Some(3), street: Some(9), floors: Some(3), roof: Some("brick".into()) };
    let mut summary = String::new();
    w.edit("Revise", |w| {
        summary = district::revise(w, &ask)?.summary();
        Ok(())
    })
    .unwrap();
    let wanted = "40 buildings  ·  12 crossings  ·  116,911 edits  ·  32,509 new grading cells  ·  \
                  37,031 excavated  ·  468 preserved";
    assert!(summary.starts_with(wanted), "{summary}");
    assert_eq!(w.count, 120_143);
    // Old ground that is gone now has to be dug out on the site.
    let cut = built.bounds().cells().filter(|p| w.intent.clears(*p)).count();
    assert_eq!(cut, 37_031);
}
