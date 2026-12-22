use crate::*;
use serde_json::Value;
use strata_build::managed::Cell;
use strata_build::paths::{self, MapView, Path, Paths, Plan, Preset, Route};
use strata_build::walk::{WalkOptions, trace_route};
use strata_core::survey::site_block;
use strata_core::{Survey, Tag};

/// The path of a recorded case.
pub fn recorded(c: &Value) -> Path {
    let list = |k: &str| c[k].as_array().unwrap().clone();
    let points = list("points").iter().map(pos).collect();
    let state = |v: &Value| match v.as_str().unwrap() {
        "" => Id::AIR,
        name => block(name),
    };
    let flag = |k: &str| c[k] == true;
    Path {
        width: int(&c["width"]),
        height: int(&c["height"]),
        profile: list("profile").iter().map(state).collect(),
        raise: int(&c["raise"]),
        depth: int(&c["depth"]),
        cut: int(&c["cut"]),
        smooth: flag("smooth"),
        grade: flag("grade"),
        turn: flag("follow"),
        stairs: flag("steps"),
        route: Route::ALL[int(&c["route"]) as usize],
        headroom: int(&c["clearance"]),
        bays: int(&c["bays"]),
        fill: state(&c["fill"]),
        ..Path::new("P", points, stone())
    }
}
#[test]
fn matches_the_first_version() {
    let mut bumps = World::default();
    let hills = Area::new(at(-3, 0, 0), at(3, 9, 14)).cells().filter(|p| p.y < 3 + p.z % 4);
    hills.for_each(|p| bumps.put(p, stone()).unwrap());
    let mut uid = String::new();
    let cases = cases(include_bytes!("../data/paths.json.gz"));
    assert_eq!(cases.len(), 65);
    for (i, c) in cases.iter().enumerate() {
        let label = format!("{i} {}", c["case"]);
        let mut path = recorded(c);
        let scene =
            if c["case"].as_str().unwrap().starts_with("Grade") { &mut bumps } else { &mut World::default() };
        let saved = paths::saved(scene).unwrap();
        if let Some(before) = saved.get(&uid) {
            (path.uid, path.owned) = (uid.clone(), before.owned.clone());
        }
        let plan = paths::plan(scene, None, &saved, &path).unwrap();
        assert_writes(&label, &plan.writes, &c["writes"]);
        let counts = [
            plan.conflicts,
            plan.skipped,
            plan.cleared,
            plan.blocked,
            plan.spills,
            plan.issues,
            plan.path.owned.len(),
            plan.linked.len(),
        ];
        let wanted =
            ["conflicts", "skipped", "cleared", "obstructions", "spill", "gradeIssues", "owned", "linked"];
        assert_eq!(counts.map(|n| n as i32), wanted.map(|k| int(&c[k])), "{label}");
        assert_eq!(plan.extent, area(&c["extent"]), "{label}");
        uid = path.uid;
        scene.edit("Path", |w| paths::apply(w, &plan)).unwrap();
        assert_eq!(paths::saved(&reopened(scene)).unwrap(), Paths::from([(uid.clone(), plan.path)]));
    }
}

fn brick() -> Id {
    block("stone_bricks")
}
fn gold() -> Id {
    block("gold_block")
}
fn draft(points: &str) -> Path {
    Path::new("Path 1", paths::parse_points(points).unwrap(), brick())
}
fn routed(preset: Preset, points: &str) -> Path {
    let mut path = draft(points);
    path.use_preset(preset, brick(), &World::default()).unwrap();
    path
}
fn preview(w: &World, path: &Path) -> strata_core::Result<Plan> {
    paths::plan(w, None, &paths::saved(w)?, path)
}
/// Preview and apply as one step.
fn build(w: &mut World, path: &Path) -> Plan {
    let plan = preview(w, path).unwrap();
    w.edit("Path", |w| paths::apply(w, &plan)).unwrap();
    plan
}
fn find(w: &World, name: &str) -> Path {
    paths::saved(w).unwrap().into_values().find(|p| p.name == name).unwrap()
}
fn link(path: &mut Path, end: usize, target: &str, w: &World) {
    let choices = path.end_choices(end, &paths::saved(w).unwrap());
    let choice = choices.iter().find(|c| c.label.contains(&format!("Link {target}"))).unwrap();
    path.choose_end(end, choice);
}

#[test]
fn hand_edits_survive_a_revision() {
    let mut w = World::default();
    let mut path = draft("0 1 0\n0 2 4\n5 3 8");
    path.name = " Curved approach ".into();
    path.smooth = true;
    let plan = build(&mut w, &path);
    assert!(
        plan.summary().starts_with(&format!(
            "{} edits  ·  0 cleared  ·  0 replaced or cut",
            strata_core::number(w.count)
        ))
    );
    assert_eq!((w.get(at(0, 1, 0)), w.get(at(5, 3, 8))), (brick(), brick()));
    assert!(w.count > 40 && w.selection == Some(plan.extent) && !plan.needs_consent());
    let count = w.count;
    w.undo();
    assert!(w.count == 0 && w.extensions.is_empty(), "undo removes the record too");
    w.redo();
    assert_eq!(w.count, count);

    w.put(at(0, 1, 0), gold()).unwrap();
    w.put(at(1, 1, 0), Id::AIR).unwrap();
    let mut w = reopened(&w);
    let mut path = find(&w, "Curved approach");
    assert!(path.smooth);
    path.raise = 2;
    let plan = build(&mut w, &path);
    assert_eq!(plan.skipped, 2);
    assert!(plan.summary().ends_with(" Protected cells, block entities and hand edits stay in place."));
    assert_eq!((w.get(at(0, 1, 0)), w.get(at(1, 1, 0))), (gold(), Id::AIR));
    assert_eq!((w.get(at(5, 3, 8)), w.get(at(5, 5, 8))), (Id::AIR, brick()));
    w.undo();
    assert_eq!((w.get(at(5, 3, 8)), w.get(at(5, 5, 8))), (brick(), Id::AIR));
    w.redo();
    w.edit("Detach path", |w| {
        paths::detach(w, &path.uid);
        Ok(())
    })
    .unwrap();
    assert!(!w.extensions.contains_key("Modeling") && w.get(at(5, 5, 8)) == brick());
}
#[test]
fn profiles() {
    let mut w = World::default();
    w.put(at(0, 0, 2), gold()).unwrap();
    let mut path = routed(Preset::Arch, "0, 0, 0\n0, 0, 4");
    build(&mut w, &path);
    assert_eq!((w.get(at(0, 0, 2)), w.get(at(0, 6, 2)), w.get(at(4, 0, 0))), (gold(), brick(), brick()));
    path = find(&w, "Path 1");
    path.profile[3 * 9 + 4] = brick();
    build(&mut w, &path);
    assert_eq!(w.get(at(0, 3, 2)), brick());

    let mut w = World::default();
    let mut path = Path::new("Beam", paths::parse_points("0 0 0\n5 0 0").unwrap(), block("oak_log[axis=x]"));
    path.resize(1, 1);
    build(&mut w, &path);
    assert_eq!((w.count, name(&w, 3, 0, 0)), (6, "oak_log[axis=z]"));

    w.selection = Some(Area::new(at(1, 0, 0), at(3, 1, 0)));
    path.use_preset(Preset::Slice, brick(), &w).unwrap();
    let log = w.get(at(1, 0, 0));
    assert_eq!((path.width, path.height), (3, 2));
    assert_eq!(path.profile, [log, log, log, Id::AIR, Id::AIR, Id::AIR]);
    w.selection = Some(Area::new(at(0, 0, 0), at(63, 1, 0)));
    let refused = |w: &World| Path::clone(&path).use_preset(Preset::Slice, brick(), w).unwrap_err().0;
    assert_eq!(refused(&w), "Use a selection no wider or taller than 63 cells.");
    w.selection = None;
    assert_eq!(refused(&w), "Select a cross-section before opening this dialog.");

    let state = |n: i32| block(["stone", "dirt", "sand", "gravel", "clay"][n as usize]);
    let mut strip = draft("0 0 0\n0 0 5");
    strip.profile = (0..5).map(state).collect();
    strip.resize(8, 1);
    let names = |p: &Path| p.profile.iter().map(|id| id.short()).collect::<Vec<_>>().join(" ");
    assert_eq!(names(&strip), "stone stone dirt sand gravel clay clay clay");
    strip.resize(3, 2);
    assert_eq!(names(&strip), "dirt sand gravel air air air");
    let mut canal = routed(Preset::Canal, "0 0 0\n0 0 5");
    canal.resize(7, 2);
    assert_eq!(&canal.profile[7..], [vec![brick()], vec![block("water"); 5], vec![brick()]].concat());
    let mut rails = routed(Preset::Railway, "0 0 0\n0 0 5");
    rails.resize(6, 3);
    let rail = [Id::AIR, Id::AIR, block("rail"), Id::AIR, Id::AIR, Id::AIR];
    assert_eq!((&rails.profile[..6], &rails.profile[6..12]), (&[brick(); 6][..], &rail[..]));
}
#[test]
fn new_paths_follow_the_selection() {
    let mut w = World::default();
    let path = Path::draft(&w, at(1, 2, 3), brick());
    assert_eq!((path.name.as_str(), &path.points[..]), ("Path 1", &[at(1, 2, 3), at(1, 2, 15)][..]));
    w.selection = Some(Area::new(at(0, 0, 0), at(4, 5, 0)));
    assert_eq!(Path::draft(&w, Pos::ZERO, brick()).points, [at(0, 0, 0), at(4, 5, 0)]);
    w.selection = Some(Area::new(at(0, 0, 0), at(0, 5, 0)));
    assert_eq!(Path::draft(&w, Pos::ZERO, brick()).points, [at(0, 0, 0), at(0, 0, 12)]);
    build(&mut w, &path);
    assert_eq!(Path::draft(&w, Pos::ZERO, brick()).name, "Path 2");

    assert_eq!(paths::parse_points(" 1,2,3 \r\n\n-4  5\t6").unwrap(), [at(1, 2, 3), at(-4, 5, 6)]);
    assert_eq!(paths::points_text(&[at(1, 2, 3), at(-4, 5, 6)]), "1, 2, 3\n-4, 5, 6");
    let refused = |text: &str| paths::parse_points(text).unwrap_err().0;
    assert_eq!(refused("1 2"), "Enter X, Y, Z as whole numbers on each line.");
    assert_eq!(refused("1 2 3.5"), "Path coordinates must be whole numbers.");
    assert_eq!(refused("0 0 30000001"), "Use up to 128 points within ±30 million.");
    assert_eq!(refused(&"0 0 0\n".repeat(129)), "Use up to 128 points within ±30 million.");
}
#[test]
fn crossings_belong_to_both_paths() {
    let mut w = World::default();
    build(&mut w, &routed(Preset::Road, "0 1 0\n0 1 5\n0 1 10"));
    let mut arm = routed(Preset::Road, "9 4 5\n10 1 5");
    arm.name = "Path 2".into();
    let choices = arm.end_choices(0, &paths::saved(&w).unwrap());
    let labels: Vec<_> = choices.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels[0], "Start  ·  Free");
    assert_eq!(labels[2], "Start  ·  Snap once to Path 1  ·  2  ·  0, 1, 5");
    assert_eq!(labels[6], "Start  ·  Link Path 1  ·  3  ·  0, 1, 10");
    assert_eq!((labels.len(), choices[6].joint.as_ref().unwrap().point), (7, None), "the far end");
    arm.choose_end(0, &choices[2]);
    assert_eq!((arm.points[0], &arm.joints[0]), (at(0, 1, 5), &None));
    arm.resize(7, 1);
    build(&mut w, &arm);
    for p in [at(10, 1, 8), at(0, 1, 5), at(1, 1, 10)] {
        assert_eq!(w.get(p), brick());
    }
    let mut w = reopened(&w);
    let mut road = find(&w, "Path 1");
    road.raise = 3;
    build(&mut w, &road);
    assert_eq!([w.get(at(0, 1, 5)), w.get(at(0, 4, 5)), w.get(at(0, 1, 10))], [brick(), brick(), Id::AIR]);
    // The shared cells still know the empty ground from before both roads.
    let mut arm = find(&w, "Path 2");
    arm.points = vec![at(20, 1, 5), at(30, 1, 5)];
    build(&mut w, &arm);
    assert_eq!(w.get(at(0, 1, 5)), Id::AIR);
}
#[test]
fn linked_paths_follow() {
    let mut w = World::default();
    build(&mut w, &routed(Preset::Road, "0 1 0\n0 1 5\n0 1 10"));
    let mut arm = routed(Preset::Road, "9 4 5\n10 1 5");
    arm.name = "Path 2".into();
    link(&mut arm, 0, "Path 1  ·  2", &w);
    build(&mut w, &arm);
    w.put(at(9, 1, 6), gold()).unwrap();
    let mut w = reopened(&w);
    let mut road = find(&w, "Path 1");
    assert_eq!(paths::detach_label(&paths::saved(&w).unwrap(), &road.uid), "Detach and free 1 joints");
    road.raise = 2;
    let plan = build(&mut w, &road);
    assert!(plan.summary().contains("\nAlso revises Path 2."));
    let blocks = [at(0, 3, 5), at(0, 1, 5), at(5, 2, 5), at(10, 1, 5), at(9, 1, 6)].map(|p| w.get(p));
    assert_eq!(blocks, [brick(), Id::AIR, brick(), brick(), gold()]);
    w.undo();
    assert_eq!((w.get(at(0, 1, 5)), w.get(at(5, 1, 5))), (brick(), brick()), "one step");
    w.redo();

    let mut w = reopened(&w);
    let mut road = find(&w, "Path 1");
    // An added point keeps the link on the same crossing.
    road.points.insert(1, at(0, 1, 3));
    let plan = preview(&w, &road).unwrap();
    let arm = plan.linked.values().next().unwrap();
    assert_eq!((arm.joints[0].as_ref().unwrap().point, arm.points[0]), (Some(2), at(0, 3, 5)));
    road.points = vec![at(0, 1, 0), at(0, 1, 10)];
    assert_eq!(
        preview(&w, &road).unwrap_err().0,
        "Disconnected joint on Path 2 at 0, 3, 5. Relink or free the endpoint before editing."
    );
    let mut road = find(&w, "Path 1");
    link(&mut road, 1, "Path 2  ·  2", &w);
    assert_eq!(
        preview(&w, &road).unwrap_err().0,
        "These endpoints form a cycle. Free one joint before linking the paths."
    );
    let mut arm = find(&w, "Path 2");
    w.edit("Detach path", |w| {
        paths::detach(w, &road.uid);
        Ok(())
    })
    .unwrap();
    assert_eq!(find(&w, "Path 2").joints, [None, None]);
    let lost = arm.end_choices(0, &paths::saved(&w).unwrap());
    assert_eq!(lost.last().map(|c| (c.label.as_str(), c.selected)), Some(("Start  ·  Missing joint", true)));
    arm.choose_end(0, &lost[1]);
    assert!(preview(&w, &arm).unwrap_err().0.starts_with("Disconnected joint on Path 2 at 0, 3, 5."));
}
#[test]
fn rails_turn_or_climb() {
    let mut w = World::default();
    build(&mut w, &routed(Preset::Railway, "0 0 0\n0 0 5\n5 0 5"));
    assert_eq!((name(&w, 0, 1, 5), name(&w, 3, 1, 5)), ("rail[shape=north_east]", "rail[shape=east_west]"));
    let mut w = World::default();
    build(&mut w, &routed(Preset::Railway, "0 0 0\n8 2 0"));
    assert_eq!(name(&w, 1, 1, 0), "rail[shape=ascending_east]");
}
#[test]
fn bridges_tunnels_and_channels() {
    let mut w = World::default();
    w.put(at(0, 6, 3), gold()).unwrap();
    let plan = build(&mut w, &routed(Preset::Bridge, "0 4 0\n0 4 10"));
    assert!(
        plan.summary()
            .ends_with("\n1 blocked  ·  0 grade or rail issues  ·  0 spill risks  ·  First at 0, 6, 3")
    );
    assert_eq!((plan.needs_consent(), plan.consent_label()), (true, "Accept conflicts and route warnings"));
    let blocks = [at(0, 3, 8), at(3, 5, 4), at(0, 6, 3)].map(|p| w.get(p));
    assert_eq!(blocks, [block("dirt"), brick(), gold()]);

    let mut w = World::default();
    let mut deck = routed(Preset::Bridge, "0 4 0\n78 4 0\n156 4 0");
    deck.bays = 12;
    deck.fix_abutments(true);
    let summary = build(&mut w, &deck).summary();
    assert!(summary.contains("  ·  12 bays\nFixed abutments at 0, 4, 0 and 156, 4, 0."), "{summary}");
    for x in 0..=156 {
        assert_eq!(w.get(at(x, 3, 0)).is_air(), x % 13 != 0, "twelve equal bays");
    }
    let mut w = reopened(&w);
    let mut deck = find(&w, "Path 1");
    assert_eq!((deck.bays, deck.abutments), (12, Some([at(0, 4, 0), at(156, 4, 0)])));
    deck.resize(9, 2);
    deck.raise = 2;
    let plan = build(&mut w, &deck);
    assert_eq!(plan.path.points, [at(0, 2, 0), at(78, 4, 0), at(156, 2, 0)]);
    for p in [at(0, 4, 0), at(156, 4, 0), at(78, 6, 0), at(78, 7, 4)] {
        assert_eq!(w.get(p), brick(), "{p}");
    }
    deck.bays = 4096;
    assert_eq!(preview(&w, &deck).unwrap_err().0, "Choose at most one bay per centerline step.");
    deck.bays = 0;
    deck.route = Route::Road;
    assert_eq!(preview(&w, &deck).unwrap().path.abutments, None, "a road has no abutments");

    let mut w = World::default();
    fill(&mut w, at(-3, 0, 0), at(3, 5, 5), stone());
    build(&mut w, &routed(Preset::Tunnel, "0 0 0\n0 0 5"));
    assert_eq!([w.get(at(0, 2, 2)), w.get(at(0, 4, 2)), w.get(at(0, 5, 2))], [Id::AIR, brick(), stone()]);

    for preset in [Preset::Canal, Preset::Aqueduct] {
        let mut w = World::default();
        let mut path = routed(preset, "0 5 0\n0 5 9");
        path.resize(7, 2);
        let plan = build(&mut w, &path);
        assert!(plan.spills > 0 && plan.caution == Some(at(-2, 6, 0)), "open ends");
        assert_eq!((name(&w, 2, 6, 3), w.get(at(3, 6, 3))), ("water", brick()));
        assert_eq!(w.get(at(0, 4, 8)).is_air(), preset == Preset::Canal, "only the aqueduct has piers");
    }
}
#[test]
fn grading_a_survey() {
    let (slope, locked, dirt) = (at(0, 3, 2), at(1, 2, 2), block("dirt"));
    let mut terrain = World::default();
    fill(&mut terrain, at(-2, 0, 0), at(2, 0, 4), dirt);
    terrain.put(slope, dirt).unwrap();
    terrain.put(locked, gold()).unwrap();
    let survey = Survey { terrain, protected: vec![Area::at(locked)], ..Survey::default() };
    let mut w = World::default();
    let mut path = draft("0 2 0\n0 2 4");
    path.grade = true;
    let plan = paths::plan(&w, Some(&survey), &Paths::new(), &path).unwrap();
    assert_eq!((plan.needs_consent(), plan.consent_label()), (true, "Allow replacements and excavation"));
    assert_eq!((plan.first, plan.cleared), (Some(slope), 1));
    w.edit("Create path", |w| paths::apply(w, &plan)).unwrap();
    assert_eq!((w.get(at(0, 2, 2)), w.get(at(0, 1, 2)), w.get(locked)), (brick(), dirt, Id::AIR));
    assert!(w.intent.clears(slope));

    let mut w = reopened(&w);
    let saved = paths::saved(&w).unwrap();
    let mut path = find(&w, "Path 1");
    path.raise = 2;
    let plan = paths::plan(&w, Some(&survey), &saved, &path).unwrap();
    w.edit("Update path", |w| paths::apply(w, &plan)).unwrap();
    assert_eq!(w.get(at(0, 4, 2)), brick());
    assert!(!w.intent.clears(slope) && w.get(slope).is_air(), "the old cut is site again");
    assert_eq!(site_block(&w, Some(&survey), locked), gold());

    // Built, then surveyed again: moving the road has to remove the old one.
    let built = Survey { terrain: w.snapshot(), ..Survey::default() };
    path = plan.path;
    (path.raise, path.grade) = (5, false);
    let plan = paths::plan(&w, Some(&built), &paths::saved(&w).unwrap(), &path).unwrap();
    assert_eq!(plan.writes[&at(0, 4, 2)], Cell { block: Id::AIR, clear: true });
}
#[test]
fn an_approach_stays_walkable() {
    let mut w = World::default();
    let mut road = |name: &str, points: &str| {
        let mut path = routed(Preset::Road, points);
        path.name = name.into();
        path.grade = true;
        path.resize(3, 1);
        if name == "Approach" {
            (path.smooth, path.stairs) = (true, true);
            link(&mut path, 0, "Lower landing", &w);
            link(&mut path, 1, "Upper landing", &w);
        }
        build(&mut w, &path);
    };
    road("Lower landing", "12 61 1\n18 61 1");
    road("Upper landing", "12 64 45\n18 64 45");
    road("Approach", "12 61 1\n8 61 9\n7 62 12\n7 63 28\n7 64 37\n12 64 45");
    let walk = |w: &World, raise: i32| {
        let area = Area::new(at(4, 60, 0), at(18, 68, 46));
        let (start, finish) = (at(18, 62, 1), at(18, 65, 45));
        let way = trace_route(|p| w.get(p), area, start, finish, WalkOptions::default()).unwrap();
        assert!(way.length.is_some_and(|n| n > 44) && way.obstacle.is_none(), "{}", way.reason);
        assert!(way.stairs >= 3 + 2 * raise as usize);
        assert!(!w.get(at(7, 63 + raise, 28)).is_air());
    };
    walk(&w, 0);
    let mut w = reopened(&w);
    let mut path = find(&w, "Approach");
    path.raise = 2;
    build(&mut w, &path);
    walk(&w, 2);
}
#[test]
fn refusals_and_damaged_records() {
    let mut w = World::default();
    let refused = |change: &dyn Fn(&mut Path)| {
        let mut path = routed(Preset::Road, "0 0 0\n0 0 9");
        change(&mut path);
        preview(&World::default(), &path).unwrap_err().0
    };
    assert_eq!(refused(&|p| p.name = "  ".into()), "Name this path.");
    assert_eq!(refused(&|p| p.points.truncate(1)), "Enter at least two path points.");
    assert_eq!(refused(&|p| p.points[1] = at(0, 5, 0)), "Adjacent points need distinct X or Z coordinates.");
    assert_eq!(refused(&|p| p.profile = vec![Id::AIR; 5]), "Draw a profile or choose a preset.");
    assert_eq!(refused(&|p| p.resize(2, 1)), "Use a route at least three blocks wide.");
    assert_eq!(refused(&|p| p.points[1].x = 60_000), "Reduce the path or profile to 250,000 cells.");
    assert_eq!(refused(&|p| p.points[1].x = 300_000), "Shorten the route.");
    let edge = |p: &mut Path| p.points = vec![at(0, 0, 29_999_990), at(0, 0, 30_000_000)];
    assert!(
        preview(&w, &{
            let mut p = draft("0 0 0\n0 0 1");
            edge(&mut p);
            p
        })
        .is_ok()
    );
    assert_eq!(
        refused(&|p| p.points = vec![at(29_999_999, 0, 0), at(29_999_999, 0, 9)]),
        "This path exceeds the project limits."
    );
    assert_eq!(
        refused(&|p| {
            (p.points, p.raise) = (vec![at(0, 30_000_000, 0), at(0, 30_000_000, 9)], 1);
        }),
        "A path endpoint exceeds the project limits."
    );
    // Broken settings are refused, never a crash.
    assert!(!refused(&|p| p.width = 9).is_empty() && !refused(&|p| p.headroom = 0).is_empty());

    build(&mut w, &routed(Preset::Bridge, "0 4 0\n0 4 9"));
    let good = w.extensions["Modeling"].fields().unwrap().values().next().unwrap().clone();
    assert!(Path::load("a", &good).is_ok());
    let point = Tag::map([("X", 0.into()), ("Y", 0.into()), ("Z", 0.into())]);
    for (key, value) in [
        ("Version", Tag::Int(2)),
        ("Bays", Tag::Int(4097)),
        ("Route", Tag::Int(7)),
        ("Route", Tag::Int(-1)),
        ("Clearance", Tag::Int(1)),
        ("Width", Tag::Int(64)),
        ("Height", Tag::Int(-1)),
        ("Depth", Tag::Int(65)),
        ("Cut", Tag::Int(-1)),
        ("Raise", Tag::Int(513)),
        ("StartJoint", Tag::map([("Path", "".into()), ("Point", 0.into())])),
        ("EndJoint", Tag::map([("Path", "x".into()), ("Point", 128.into())])),
        ("EndJoint", Tag::map([("Path", "x".into()), ("Point", Tag::Int(-2))])),
        ("Path", Tag::list(vec![point; 129])),
    ] {
        let mut bad = good.clone();
        bad.set(key, value);
        let error = Path::load("a", &bad).unwrap_err().0;
        assert_eq!(error, "Invalid or newer path record. Its blocks are still editable.", "{key}");
    }
    let mut old = good;
    old.remove("Clearance");
    assert_eq!(Path::load("a", &old).unwrap().headroom, 3);
}
#[test]
fn the_map_fits_its_panel() {
    let points = [at(0, 0, 0), at(20, 5, 10)];
    let view = MapView::fit(&points, None, [315.0, 220.0]);
    assert_eq!(view.zoom, (315.0 - 50.0) / 21.0);
    let [x, y] = view.place(points[1]);
    assert_eq!(view.cell([x + 0.4 * view.zoom, y], 5), points[1]);
    assert_eq!(view.cell([f64::INFINITY, y], 5).x, strata_core::LIMIT);
    let small = MapView::fit(&[], None, [58.0, 58.0]);
    assert_eq!((small.zoom, small.place(Pos::ZERO)), (1.0, [29.0, 29.0]));
}
#[test]
fn random_paths_keep_their_promises() {
    let ids =
        ["stone", "water", "rail", "oak_log[axis=x]", "oak_stairs[facing=north]", "dirt", "chest"].map(block);
    let mut seed = 2024;
    let mut roll = |n: i32| dice(&mut seed, n);
    let mut made = 0;
    for _ in 0..250 {
        let mut w = World::default();
        for _ in 0..roll(300) {
            let p = at(roll(24) - 12, roll(14) - 4, roll(24) - 12);
            w.put(p, ids[roll(7) as usize]).unwrap();
        }
        if roll(3) == 0 {
            w.intent.mark(Area::new(at(-5, -2, -5), at(6, 3, 4)), true, "Cut").unwrap();
        }
        for n in 0..4 {
            let saved = paths::saved(&w).unwrap();
            let points = (0..2 + roll(4)).map(|_| at(roll(24) - 12, roll(6), roll(24) - 12)).collect();
            let known = saved.values().next().filter(|_| roll(3) == 0).cloned();
            let mut path = known.unwrap_or_else(|| Path::new(format!("Path {n}"), points, stone()));
            let preset = Preset::ALL[roll(Preset::ALL.len() as i32) as usize];
            let _ = path.use_preset(preset, ids[roll(7) as usize], &w);
            if roll(2) == 0 {
                path.resize(1 + roll(9), 1 + roll(5));
            }
            path.route = Route::ALL[roll(Route::ALL.len() as i32) as usize];
            [path.smooth, path.grade, path.turn, path.stairs] = [(); 4].map(|_| roll(2) == 0);
            (path.raise, path.depth, path.cut) = (roll(7) - 3, roll(9), roll(9));
            (path.bays, path.headroom) = (roll(6), 2 + roll(7));
            for end in 0..2 {
                let choices = path.end_choices(end, &saved);
                path.choose_end(end, &choices[roll(choices.len() as i32) as usize]);
            }
            let Ok(plan) = paths::plan(&w, None, &saved, &path) else { continue };
            let count = w.count;
            w.edit("Path", |w| paths::apply(w, &plan)).unwrap();
            for (p, c) in &plan.writes {
                assert_eq!((w.get(*p), w.intent.clears(*p)), (c.block, c.clear), "{p}");
            }
            let saved = paths::saved(&w).unwrap();
            assert_eq!(saved[&plan.path.uid], plan.path);
            if saved.len() == 1 {
                assert!(paths::plan(&w, None, &saved, &plan.path).unwrap().writes.is_empty(), "stable");
            }
            made += 1;
            if roll(8) == 0 {
                w.undo();
                assert_eq!(w.count, count);
            }
        }
    }
    assert!(made > 200, "{made} paths");
    let mut far = draft("0 0 0\n0 0 5");
    for n in [i32::MIN, i32::MAX] {
        far.points[1] = at(n, n, n);
        assert!(preview(&World::default(), &far).is_err());
        far.points[1] = at(0, 0, 5);
        let fields: [fn(&mut Path) -> &mut i32; 7] = [
            |p| &mut p.raise,
            |p| &mut p.depth,
            |p| &mut p.cut,
            |p| &mut p.width,
            |p| &mut p.height,
            |p| &mut p.bays,
            |p| &mut p.headroom,
        ];
        for field in fields {
            let mut path = Path { route: Route::Bridge, ..far.clone() };
            *field(&mut path) = n;
            assert!(preview(&World::default(), &path).is_err());
        }
    }
}
