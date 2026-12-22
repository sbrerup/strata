//! Supports, pairs, decay and paging, as Java 26.3 treats them.

use std::path::Path;
use strata_core::format::load_file;
use strata_core::{Area, Id, Pos, World, block};
use strata_plan::checks::*;
use strata_plan::materials::Materials;

fn example(name: &str) -> World {
    load_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap().world
}
fn put(w: &mut World, x: i32, y: i32, name: &str) {
    w.put(Pos::new(x, y, 0), block(name)).unwrap();
}
fn row(cells: &[(i32, i32, &str)]) -> World {
    let mut w = World::default();
    cells.iter().for_each(|(x, y, name)| put(&mut w, *x, *y, name));
    w
}
fn span(x: i32, to: i32) -> Area {
    Area::new(Pos::new(x, 0, 0), Pos::new(to, 0, 0))
}
/// Findings with the rest of the project around, and as a file of its own.
fn within(w: &World, area: Area) -> usize {
    check_build(w, area, Around::Project, 0).count
}
fn alone(w: &World, area: Area) -> Report {
    check_build(w, area, Around::Nothing, 0)
}

#[test]
fn pairs_and_supports() {
    let mut w = row(&[
        (0, -1, "stone"),
        (0, 0, "oak_door"),
        (0, 1, "oak_door[half=upper]"),
        (2, 0, "red_bed[facing=east]"),
        (3, 0, "red_bed[facing=east,part=head]"),
        (4, 0, "oak_sign"),
        (4, -1, "stone"),
        (5, 0, "oak_wall_sign[facing=north]"),
        (6, 0, "torch"),
        (6, -1, "stone"),
        (7, 0, "wall_torch[facing=north]"),
        (8, 0, "snow[layers=5]"),
        (12, 0, "potted_poppy"),
    ]);
    w.put(Pos::new(5, 0, 1), block("stone")).unwrap();
    w.put(Pos::new(7, 0, 1), block("stone")).unwrap();
    let upper = Area::at(Pos::Y);
    assert_eq!((within(&w, upper), within(&w, w.bounds())), (0, 0));
    assert_eq!(alone(&w, upper).count, 1, "the lower half stays behind");
    assert_eq!((alone(&w, span(2, 2)).count, alone(&w, span(2, 3)).count), (1, 0));
    assert_eq!(alone(&w, span(7, 7)).count, 1, "a wall torch needs its wall");

    put(&mut w, 0, 1, "oak_door[half=upper,hinge=right]");
    put(&mut w, 3, 0, "air");
    let all = check_build(&w, w.bounds(), Around::Project, 0);
    let reasons: Vec<_> = all.issues.iter().map(|i| i.reason.as_str()).collect();
    let expected = [
        "Expected hinge=left on matching block",
        "Missing matching head block",
        "Expected hinge=right on matching block",
    ];
    assert_eq!(reasons, expected);
    assert_eq!(within(&w, upper), 1);

    let mut w = row(&[(15, 0, "lantern"), (16, 0, "lantern[hanging=true]"), (16, 1, "stone")]);
    let lights = span(15, 16);
    let report = check_build(&w, lights, Around::Project, 0);
    assert_eq!((report.checked, report.count, report.issues[0].at), (2, 1, Pos::new(15, 0, 0)));
    assert_eq!(report.issues[0].reason, "Missing support below standing lantern");
    put(&mut w, 15, -1, "oak_slab[type=bottom]");
    assert_eq!(within(&w, lights), 1, "a low slab leaves a gap");
    put(&mut w, 15, -1, "oak_slab[type=top]");
    assert_eq!(within(&w, lights), 0);

    let mut w = row(&[
        (0, 0, "redstone_wire"),
        (0, -1, "hopper"),
        (1, 0, "white_carpet"),
        (1, -1, "water"),
        (2, 0, "rail[shape=ascending_east]"),
        (2, -1, "stone"),
        (3, 0, "stone"),
    ]);
    assert_eq!(alone(&w, w.bounds()).count, 0);
    put(&mut w, 3, 0, "oak_slab[type=bottom]");
    let raised = alone(&w, w.bounds());
    assert_eq!(raised.issues[0].reason, "Ascending rail needs rigid support at the raised end");
}
#[test]
fn unknown_states() {
    let w = row(&[
        (17, 0, "spruce_brick"),
        (18, 0, "oak_log[axis=banana]"),
        (19, 0, "stone[invalid=yes]"),
        (20, 0, "mod:oak_door"),
        (21, 0, "lantern"),
    ]);
    let expected = [
        "Unknown block in Java 26.3",
        "Invalid value for axis = banana",
        "Unknown property invalid",
        "Custom block. Verify the target mod is installed",
    ];
    let states = check_states(&w, w.bounds(), 0);
    assert_eq!(states.issues.iter().map(|i| i.reason.as_str()).collect::<Vec<_>>(), expected);
    assert_eq!((states.checked, states.count, within(&w, w.bounds())), (5, 4, 5));
    assert!(Materials::of(&w, span(17, 20)).inventory.is_empty(), "no invented items");
}
#[test]
fn a_door_in_the_cottage() {
    let mut w = example("Gabled Cottage.strata");
    let (top, lower, floor) = (Pos::new(0, 2, 4), Pos::new(0, 1, 4), Pos::new(0, 0, 4));
    assert_eq!((alone(&w, w.bounds()).count, within(&w, Area::at(top))), (0, 0));
    let partial = alone(&w, Area::at(top));
    assert_eq!((partial.count, partial.issues[0].excluded), (1, Some(lower)));
    assert_eq!(partial.issues[0].reason, "Missing matching lower block · Outside area at 0, 1, 4");
    let both = alone(&w, Area::new(top, lower));
    assert_eq!(both.issues[0].reason, "Door needs a sturdy top face below · Outside area at 0, 0, 4");

    w.put(floor, Id::AIR).unwrap();
    let missing = alone(&w, w.bounds());
    assert_eq!((missing.count, missing.issues[0].at, missing.issues[0].excluded), (1, lower, None));
    assert_eq!(missing.issues[0].reason, "Door needs a sturdy top face below");
    let mut site = World::default();
    site.put(floor, block("stone")).unwrap();
    assert_eq!(check_build(&w, w.bounds(), Around::Site(&site), 0).count, 0, "the site holds the door");
    assert_eq!(review_export(&w, w.bounds()).unwrap().count, 1, "but not in a file of its own");
    for (name, count) in [("oak_fence", 1), ("oak_slab", 1), ("oak_slab[type=top]", 0)] {
        w.put(floor, block(name)).unwrap();
        assert_eq!(alone(&w, w.bounds()).count, count, "{name}");
    }
    assert_eq!(review_export(&w, w.bounds()), None);
}
#[test]
fn double_chests() {
    let mut w = row(&[(0, 0, "chest[type=left]"), (1, 0, "chest[type=right]")]);
    assert_eq!((alone(&w, w.bounds()).count, alone(&w, span(1, 1)).count), (0, 1));
    put(&mut w, 1, 0, "chest[type=right,facing=south]");
    assert_eq!(alone(&w, w.bounds()).count, 2);
}
#[test]
fn leaves_and_logs() {
    let mut w = World::default();
    (1..=5).for_each(|x| put(&mut w, x, 0, "oak_leaves"));
    assert_eq!(alone(&w, w.bounds()).count, 5);
    put(&mut w, 0, 0, "stripped_warped_stem");
    put(&mut w, 2, 0, "azalea_leaves[persistent=true]");
    put(&mut w, 6, 0, "red_poplar_leaves");
    put(&mut w, 7, 0, "oak_leaves[distance=1]");
    let hedge = alone(&w, w.bounds());
    assert_eq!((hedge.count, hedge.issues[0].at, hedge.issues[0].decay), (1, Pos::new(7, 0, 0), true));
    assert_eq!((within(&w, span(6, 6)), alone(&w, span(6, 6)).count), (0, 1), "no log in the file");
    for between in ["air", "mushroom_stem"] {
        put(&mut w, 4, 0, between);
        assert_eq!(alone(&w, w.bounds()).count, 3, "{between} is no way to a log");
    }
}
#[test]
fn repairing_a_hedge() {
    let mut w = World::default();
    (0..5).for_each(|x| put(&mut w, x, 0, "oak_leaves[waterlogged=true]"));
    let report = review_export(&w, w.bounds()).unwrap();
    assert_eq!(report.leaves_label().unwrap(), "Make 5 leaves persistent");
    w.edit("Make leaves persistent", |w| report.keep_leaves(w)).unwrap();
    assert_eq!(w.get(Pos::ZERO), block("oak_leaves[persistent=true,waterlogged=true]"));
    assert_eq!(review_export(&w, w.bounds()), None);
    w.undo();
    assert_eq!(within(&w, w.bounds()), 5);
}
#[test]
fn pages_in_reading_order() {
    let mut w = World::default();
    // Written in a scattered order, over many sections.
    (0..501).for_each(|i| put(&mut w, (i * 100) % 501 - 200, 0, "lantern"));
    let first = alone(&w, w.bounds());
    assert_eq!(
        (first.count, first.issues.len(), first.next(), first.previous()),
        (501, PAGE, Some(500), None)
    );
    assert!(first.issues.iter().enumerate().all(|(i, issue)| issue.at.x == i as i32 - 200));
    assert_eq!(first.summary(), "501 checked  ·  501 flagged  ·  Showing 1–500");
    let last = check_build(&w, w.bounds(), Around::Nothing, 500);
    assert_eq!(
        (last.issues.len(), last.issues[0].at.x, last.next(), last.previous()),
        (1, 300, None, Some(0))
    );
    let note = last.note(last.issues.first(), true, true);
    assert_eq!(
        note,
        "Missing support below standing lantern\nOnly blocks in the area count toward supports and pairs. \
         Checks Java 26.3 states, pairs, common supports and leaf decay after neighbor updates. Other game \
         behavior can differ. Flagged blocks may break, change or prevent import."
    );
    assert_eq!(alone(&w, Area::EMPTY).empty_text(), "No blocks in this area");
}
