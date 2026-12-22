//! `draw`, `pattern`, `copy`, `transform` and linked edits.

use crate::*;
use strata_assist::read::region;
use strata_core::parts::oriented_local;
use strata_core::{Area, Pos, Result, block, section};

fn state(w: &World, x: i32, y: i32, z: i32) -> &'static str {
    w.get(Pos::new(x, y, z)).name()
}
#[test]
fn only_the_source_joins_its_neighbor() {
    let mut yard = World::default();
    let steps = [
        json!({"op": "draw", "name": "Fence", "block": "oak_fence", "points": [[0, 0, 0]]}),
        json!({"op": "copy", "part": "Fence", "offset": [4, 0, 0], "linked": true, "count": 2}),
        json!({"op": "draw", "block": "stone", "points": [[1, 0, 0]]}),
    ];
    let made = run(&yard, &steps);
    apply(&mut yard, &made);
    let part = yard.parts[0].clone();
    assert!(state(&yard, 0, 0, 0).contains("east=true"));
    assert!(!state(&yard, 4, 0, 0).contains("east=true"));
    assert_eq!(stale(&yard, &part), 0);
    assert_eq!(compare_copies(&yard, &part, false).unwrap().total(), 2);
    let wet = block("oak_fence[waterlogged=true]");
    yard.put(Pos::new(8, 0, 0), wet).unwrap();
    for step in [
        json!({"op": "draw", "block": "spruce_fence", "overwrite": true, "points": [[0, 0, 0]], "part": "Fence", "linked": true}),
        json!({"op": "replace", "from": "oak_fence", "to": "spruce_fence", "part": "Fence", "linked": true}),
    ] {
        let made = run(&yard, &[step]);
        let m = milestone(&made, 0);
        assert_eq!((&m["linked"], &m["skipped"]), (&json!(1), &json!(1)));
        let after = &made.model;
        assert!(state(after, 4, 0, 0).starts_with("minecraft:spruce_fence"));
        assert!(!state(after, 4, 0, 0).contains("east=true") && state(after, 0, 0, 0).contains("east=true"));
        assert_eq!((after.get(Pos::new(8, 0, 0)), stale(after, &part)), (wet, 1), "work by hand stays");
    }
}

/// Every horizontal orientation of a part that is not square and crosses section borders.
/// The comparison of copies in the parts panel is the independent judge.
#[test]
fn copies_match_in_every_orientation() {
    for (mirror, turns) in [None, Some("x"), Some("z")].into_iter().flat_map(|m| (0..4).map(move |t| (m, t)))
    {
        oriented(mirror, turns).unwrap_or_else(|e| panic!("{mirror:?} {turns}: {e}"));
    }
}
fn oriented(mirror: Option<&str>, turns: i32) -> Result {
    let mut pattern = json!({
        "op": "pattern",
        "name": "Roof",
        "origin": [-17, 15, -1],
        "palette": ["oak_stairs[facing=west]", "spruce_log[axis=x]", "oak_slab"],
        "layers": [["A.B", "BBC"], [".C.", ".CA"]],
    });
    let mut copy = json!({"op": "copy", "part": "Roof", "offset": [5, 0, -5], "count": 3, "linked": true, "turns": turns});
    if let Some(mirror) = mirror {
        copy["mirror"] = mirror.into();
    }
    let swap = |from: &str, to: &str, linked: bool| json!({"op": "replace", "from": from, "to": to, "part": "Roof", "linked": linked});
    let mut base = World::default();
    let far = Pos::new(320, 0, 320);
    base.put(far, block("stone"))?;
    let steps = [pattern.clone(), copy.clone(), swap("oak_stairs", "birch_stairs", true)];
    let made = run(&base, &steps);
    assert_eq!((&made.report["added"], stale(&made.model, &made.model.parts[0])), (&json!(32), 0));
    let staged = [
        pattern.clone(),
        swap("oak_stairs", "birch_stairs", false),
        copy.clone(),
        swap("birch_stairs", "oak_stairs", true),
    ];
    assert_eq!(run(&base, &staged).linked_copies, [0, 0, 0, 3], "copies exist only after the copy");
    let filter = swap("oak_stairs[facing=west,half=bottom]", "birch_stairs", true);
    let filtered = run(&base, &[pattern.clone(), copy, filter]);
    assert!(compare(&made.model, &filtered.model)?.is_same_build(), "the filter reads the source frame");
    assert_eq!(milestone(&filtered, 2)["linked"], 6);
    apply(&mut base, &made);
    assert!(
        !base.history.back().unwrap().changes.contains_key(&section(far)),
        "undo keeps only what changed"
    );
    let map = region(&base, None, &json!({"part": "Roof"}))?;

    // Single cells, a motif that adds and removes, and seeded weathering turn together.
    let linked = base.parts[0].clone();
    let point = json!({"op": "draw", "part": "Roof", "linked": true, "points": [[-17, 15, -1]], "overwrite": true,
        "block": "dark_oak_stairs[facing=west,half=top]"});
    let motif = json!({"op": "pattern", "part": "Roof", "linked": true, "origin": [-17, 15, -1],
        "palette": ["gold_block", "air"], "layers": [[".AB"]]});
    let weather = json!({"op": "mix", "part": "Roof", "linked": true, "from": "oak_slab",
        "palette": ["cherry_slab", "smooth_stone_slab"]});
    let revised = run(&base, &[point, motif.clone(), weather]);
    let r = &revised.report;
    assert_eq!(json!([r["added"], r["removed"], r["replaced"]]), json!([4, 4, 16]));
    assert_eq!(stale(&revised.model, &linked), 0);

    // A protected cell skips the whole motif for that copy.
    let mut exception = base.clone();
    let first = oriented_local(Pos::X, linked.source.size(), linked.copies[0].orientation);
    exception.parts_mut()[0].copies[0].overrides.push(Area::at(first));
    let excluded = run(&exception, &[motif]);
    let m = milestone(&excluded, 0);
    assert_eq!(json!([m["linked"], m["skipped"], m["skipped_copies"]]), json!([4, 2, 1]));
    assert_eq!(m["conflicts"][0]["reason"], "exception");
    for p in linked.occurrences().nth(1).unwrap().cells() {
        assert_eq!(excluded.model.get(p), base.get(p));
    }

    // A map of the region is a pattern that draws it again.
    for key in ["origin", "palette", "layers"] {
        pattern[key] = map[key].clone();
    }
    let replay = run(&World::default(), &[pattern]);
    for p in linked.source.cells() {
        assert_eq!(base.get(p), replay.model.get(p), "{map}");
    }
    if mirror == Some("x") && turns == 3 {
        round_trip(&base);
    }

    // Turning a linked source about its pivot leaves the copies alone.
    let mut pivoted = base.clone();
    pivoted.parts_mut()[0].pivot_twice = Some(Pos::ZERO);
    let turn = json!({"op": "transform", "part": linked.uid, "turns": 1, "offset": [-4, 0, 0]});
    let moved = run(&pivoted, &[turn]);
    let part = &moved.model.parts[0];
    assert_eq!(part.uid, linked.uid);
    assert_eq!(part.source, Area::new(Pos::new(-22, 15, -1), Pos::new(-21, 16, 1)));
    assert_eq!((part.pivot_twice, stale(&moved.model, part)), (Some(Pos::new(2, 0, 0)), 0));

    base.undo();
    assert!(base.count == 1 && base.parts.is_empty());
    base.redo();
    assert!(base.chunks == made.model.chunks && base.parts == made.model.parts);
    Ok(())
}
#[test]
fn erased_and_redrawn_cells_count_once() {
    let mut seed = 983_451_u32;
    let mut random = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 16) % n) as i32
    };
    for n in 0..48 {
        let mut w = World::default();
        let mut points = vec![];
        for i in 0..80 {
            let p = Pos::new(random(39) - 19, random(7) - 3, random(39) - 19);
            if i % 3 > 0 {
                w.put(p, block("stone")).unwrap();
            }
            if i % 4 > 0 {
                points.push(json!([p.x, p.y, p.z]));
            }
        }
        // Take a whole section away, and erase a cell that comes back.
        w.put(Pos::new(64, 0, 0), block("glass")).unwrap();
        let other = if n % 2 == 1 { "granite" } else { "stone" };
        let steps = [
            json!({"op": "draw", "block": "air", "points": [[64, 0, 0], points[0]]}),
            json!({"op": "draw", "block": other, "points": points, "overwrite": true}),
            json!({"op": "draw", "block": "glass", "area": [[-4, -1, -1], [3, 1, 1]], "overwrite": true}),
        ];
        let made = run(&w, &steps);
        let cells: usize = made.sections.iter().map(|(_, mask)| mask.count()).sum();
        let r = &made.report;
        let total = ["added", "removed", "replaced"].iter().map(|k| r[*k].as_u64().unwrap()).sum::<u64>();
        assert_eq!((cells as u64, made.changed.len() as u64), (total, total));
        apply(&mut w, &made);
        w.undo();
        assert!(w.chunks == made.baseline.chunks && w.count == made.baseline.count);
    }
}
#[test]
fn doors_and_beds_stay_whole() {
    let door = |points: Value| json!({"op": "draw", "block": "oak_door[facing=east]", "points": points});
    let mut w = World::default();
    let made = run(&w, &[door(json!([[0, 0, 0], [0, 0, 4]]))]);
    assert_eq!((&made.report["added"], &milestone(&made, 0)["placed"]), (&json!(4), &json!(4)));
    assert_eq!(milestone(&made, 0)["area"], json!([[0, 0, 0], [0, 1, 4]]));
    apply(&mut w, &made);
    let erase = json!({"op": "draw", "block": "air", "points": [[0, 1, 0]]});
    let erased = run(&w, &[erase]);
    let m = milestone(&erased, 0);
    assert_eq!(json!([m["erased"], m["paired_erased"], erased.model.count]), json!([2, 1, 2]));
    let twice = refusal(&w, &[door(json!([[5, 0, 0], [5, 1, 0]]))]);
    assert_eq!(twice, "Step 1 (draw): Doors and beds need two distinct cells each.");
    let half = json!({"op": "copy", "area": [[0, 0, 0], [0, 0, 0]], "offset": [3, 0, 0]});
    assert_eq!(refusal(&w, &[half]), "Step 1 (copy): Include both halves of the door or bed at 0, 0, 0.");
}
#[test]
fn a_draft_leaves_the_project_alone() {
    let mut w = open("yard");
    w.selection = Some(w.parts[0].source);
    let (before, serial) = (w.snapshot(), w.serial);
    let made = run(&w, &[json!({"op": "copy", "offset": [0, 9, 0]})]);
    assert!(w.active.is_none() && w.serial == serial && compare(&w, &before).unwrap().is_same());
    assert!(made.model.active.is_none() && made.model.history.is_empty());
    assert_eq!(made.plan.steps[0]["area"], json!([[12, 0, 0], [14, 2, 1]]), "the selection is written out");
    let named = run(&w, &[json!({"op": "copy", "part": "Bay", "offset": [0, 9, 0]})]);
    assert!(named.plan.steps[0].get("area").is_none());
    w.begin("open");
    assert_eq!(preview(&w, &made.plan).err().unwrap().0, "Finish the current edit before asking Assist.");
}
