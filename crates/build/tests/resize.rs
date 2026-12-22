mod common;

use common::{area, cases, compare, compare_parts, names};
use std::sync::Arc;
use strata_build::resize::{
    KEY, LABEL, Mode, Resize, Resized, dragged_length, is_linked_section, no_check, opening, resize,
};
use strata_core::format::{load_bytes, project_bytes};
use strata_core::objects::entity_cell;
use strata_core::parts::{Copy, compare_copies, oriented_local, oriented_state};
use strata_core::site::validate_site_edit;
use strata_core::survey::{attach_survey, protect_area, survey};
use strata_core::{Area, Error, Id, Part, Pos, Tag, World, block};
use strata_plan::checks::{Around, check_build};

/// The projects that the recorded cases start from.
fn scene(name: &str) -> World {
    let mut w = World::default();
    match name {
        "strip" => {
            let names = "stone dirt gravel sand bricks andesite granite diorite tuff calcite clay";
            for (x, name) in (0..).zip(names.split(' ')) {
                w.put(Pos::new(x, 0, 0), block(name)).unwrap();
            }
        }
        "roof" => {
            for (y, name) in (0..).zip(["stone", "dirt", "gravel", "sand", "bricks"]) {
                (y..9 - y).for_each(|z| w.put(Pos::new(0, y, z), block(name)).unwrap());
            }
        }
        "Gabled Cottage" => w = load_bytes(include_bytes!("data/cottage.strata")).unwrap(),
        "Suncrest Viaduct" => w = load_bytes(include_bytes!("data/viaduct.strata")).unwrap(),
        _ => panic!("no scene {name}"),
    }
    w
}

#[test]
fn every_recorded_span() {
    let all = cases(include_bytes!("data/resize.json.gz"));
    assert_eq!(all.len(), 52);
    for case in &all {
        let n = |key: &str| case[key].as_i64().unwrap() as i32;
        let spec = Resize {
            area: area(&case["area"]),
            axis: n("axis") as usize,
            start: n("start"),
            end: n("end"),
            bay: n("bay"),
            length: n("length"),
            mode: Mode::ALL[n("mode") as usize],
            detach: case["detach"] == true,
            center_linked: case["center"] == true,
        };
        let w = scene(case["case"].as_str().unwrap());
        match (resize(&w, &spec, &no_check), case["error"].as_str()) {
            (Err(e), Some(expected)) => assert_eq!(e.0, expected),
            (Ok(done), None) => {
                compare(&names(&done.world), &case["result"]).unwrap_or_else(|e| panic!("{spec:?}: {e}"));
                compare_parts(&done.world.parts, &case["parts"]);
                assert_eq!(done.area, area(&case["resultArea"]));
                assert_eq!((done.bays, done.leftover), (n("bays"), n("leftover")));
                assert_eq!(
                    (done.linked.len(), done.preserved as i32),
                    (n("linkedRegions") as usize, n("preserved"))
                );
                let links: Vec<_> =
                    case["links"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
                assert_eq!(done.links, links);
            }
            (result, expected) => panic!("{spec:?}: {result:?} instead of {expected:?}"),
        }
    }
}

fn span(area: Area, axis: usize, ends: (i32, i32), bay: i32, length: i32) -> Resize {
    Resize { area, axis, start: ends.0, end: ends.1, bay, length, ..Resize::default() }
}
#[track_caller]
fn run(w: &World, spec: &Resize) -> Resized {
    resize(w, spec, &no_check).unwrap()
}
#[track_caller]
fn error(w: &World, spec: &Resize) -> String {
    match resize(w, spec, &no_check) {
        Ok(_) => panic!("accepted"),
        Err(e) => e.0,
    }
}
fn same(a: &World, b: &World) -> bool {
    names(a) == names(b) && a.parts == b.parts && a.intent == b.intent && a.extensions == b.extensions
}
fn boxed(lo: [i32; 3], hi: [i32; 3]) -> Area {
    Area::new(lo.into(), hi.into())
}

#[test]
fn a_cottage_with_furniture() {
    let (timber, tiles) = (block("spruce_planks"), block("deepslate_tiles"));
    let step = block("oak_stairs[facing=north]");
    let whole = boxed([0, 0, 0], [10, 5, 6]);
    let mut w = World::default();
    for p in whole.cells() {
        let id = if p.y == 0 {
            timber
        } else if p.z == 0 && p.y < 4 {
            if p.x % 3 == 0 && p.y == 2 { block("glass") } else { timber }
        } else if p.y == 4 + i32::from(p.z > 1 && p.z < 5) {
            tiles
        } else {
            continue;
        };
        w.put(p, id).unwrap();
    }
    let chest = Arc::new(Tag::map([("id", "minecraft:chest".into()), ("CustomName", "Key chest".into())]));
    w.put(Pos::new(1, 1, 0), block("oak_door[half=lower]")).unwrap();
    w.put(Pos::new(1, 2, 0), block("oak_door[half=upper]")).unwrap();
    w.put(Pos::new(9, 1, 2), step).unwrap();
    w.put_with(Pos::new(9, 1, 4), block("chest"), Some(chest.clone())).unwrap();
    let stand = |x: f64| {
        let at = Tag::list([x, 1.0, 5.5].map(Tag::Double).to_vec());
        Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", at)])
    };
    w.entities_mut().push(stand(9.5));
    w.parts_mut().push(Part::new("Roof", boxed([0, 4, 0], [10, 5, 6])));
    let before = w.clone();
    let spec = Resize { start: 3, end: 4, bay: 4, length: 19, ..opening(&w, whole) };
    assert_eq!((spec.axis, spec.mode), (0, Mode::Repeat));
    let done = run(&w, &spec);
    assert_eq!(
        done.summary(&w, &spec, 0),
        format!(
            "19 × 6 × 7    ·    {} blocks more\n3 full bays   ·   0 spare columns",
            done.world.count - w.count
        )
    );
    assert_eq!((done.checked(), done.counted(&spec)), (vec![done.area], vec![done.area]));
    w.edit(LABEL, |w| done.adopt(w, whole)).unwrap();
    assert_eq!((w.bounds().size(), w.selection), (Pos::new(19, 6, 7), Some(w.bounds())));
    assert_eq!((w.get(Pos::new(17, 1, 2)), w.tile(Pos::new(17, 1, 4))), (step, Some(&chest)));
    assert_eq!(*w.entities, [stand(17.5)]);
    assert_eq!(w.get(Pos::new(1, 1, 0)), block("oak_door[half=lower]"));
    assert_eq!((w.parts.len(), w.parts[0].source.size().x, w.parts[1].name.as_str()), (2, 19, "Span 1"));
    let record = w.extensions[KEY].get(&w.parts[1].uid).unwrap();
    let children: Vec<_> = record.list_of("Children").iter().filter_map(Tag::as_str).collect();
    assert_eq!((record.int("Bay", 0), children), (4, vec![w.parts[0].uid.as_str()]));
    let after = w.clone();
    w.undo();
    assert!(same(&w, &before) && w.entities == before.entities && w.count == before.count);
    w.redo();
    assert!(same(&w, &after));

    // The dialog remembers the fields of this part.
    let again = opening(&w, w.bounds());
    assert_eq!((again.axis, again.start, again.end, again.bay, again.length), (0, 3, 4, 4, 19));
    let mut other = Resize { mode: Mode::Stretch, detach: true, ..again.clone() };
    other.choose_axis(&w, 2);
    let expected = Resize { mode: Mode::Stretch, detach: true, ..span(w.bounds(), 2, (1, 1), 3, 7) };
    assert_eq!((&other, other.changes(), again.changes()), (&expected, true, false));
    other.choose_mode(&w, Mode::Roof);
    assert_eq!((other.axis, other.length, other.mode), (1, 6, Mode::Roof));
    other.choose_axis(&w, 0);
    assert_eq!((other.start, other.end, other.bay, other.mode), (3, 4, 4, Mode::Repeat));

    let roof = w.parts[0].source;
    let small = run(&w, &span(w.bounds(), 0, (3, 4), 4, 15));
    assert_eq!((small.checked(), small.counted(&again)), (vec![small.area], vec![w.bounds()]));
    let raised = run(&w, &Resize { mode: Mode::Roof, ..span(roof, 1, (0, 0), 1, 3) });
    assert_eq!(raised.world.bounds().size(), Pos::new(19, 7, 7));
    assert_eq!([Pos::new(0, 4, 0), Pos::new(0, 6, 3)].map(|p| raised.world.get(p)), [tiles; 2]);

    // Furniture must not be repeated or dropped.
    let text = "The changed columns contain a furnished block at 9, 1, 4. Keep this column fixed.";
    assert_eq!(error(&before, &span(whole, 0, (6, 1), 4, 19)), text);
    assert_eq!(error(&before, &span(whole, 0, (3, 1), 3, 7)), text);
    let mut stands = before.clone();
    stands.put(Pos::new(9, 1, 4), Id::AIR).unwrap();
    assert_eq!(
        error(&stands, &span(whole, 0, (3, 1), 3, 7)),
        "A furnishing falls inside a repeated or removed column. Mark its location fixed."
    );
    stands.put(Pos::new(12, 0, 3), timber).unwrap();
    assert_eq!(
        error(&stands, &span(whole, 0, (3, 4), 4, 19)),
        "A neighboring design occupies 12, 0, 3. Move it before extending."
    );
    // The lowest blocked cell is named, not the first that the copying reaches.
    stands.put(Pos::new(17, 0, 3), timber).unwrap();
    assert!(error(&stands, &span(whole, 0, (0, 0), 2, 21)).contains("occupies 12, 0, 3."));
}

#[test]
fn station_bays() {
    let (timber, wall, glass) = (block("spruce_planks"), block("deepslate_tiles"), block("glass"));
    let area = boxed([0, 0, 0], [10, 4, 3]);
    let mut w = World::default();
    for p in area.cells() {
        if p.y == 0 || p.y == 4 {
            w.put(p, timber).unwrap();
        } else if p.z == 0 && (1..=9).contains(&p.x) && (p.x - 1) % 3 == 0 {
            w.put(p, glass).unwrap();
        } else if p.x == 0 || p.x == 10 {
            w.put(p, wall).unwrap();
        }
    }
    let wide = run(&w, &span(area, 0, (1, 1), 3, 38));
    assert_eq!((wide.bays, wide.world.bounds().size().x, wide.world.get(Pos::new(37, 3, 0))), (12, 38, wall));
    let panes = names(&wide.world).values().filter(|n| **n == "minecraft:glass").count();
    assert_eq!(panes, 36);
}

#[test]
fn cleared_cells_and_pivots_follow() {
    let mut w = World::default();
    let area = boxed([0, 0, 0], [4, 0, 0]);
    area.cells().filter(|p| p.x != 2).for_each(|p| w.put(p, block("stone")).unwrap());
    w.intent.mark(boxed([2, 0, 0], [2, 0, 0]), true, "Door").unwrap();
    let mut part = Part::new("Wall", area);
    part.pivot_twice = Some(Pos::new(7, 0, 0));
    w.parts_mut().push(part);
    let done = run(&w, &span(area, 0, (2, 2), 1, 7)).world;
    let clear: Vec<_> = (0..7).filter(|x| done.intent.clears(Pos::new(*x, 0, 0))).collect();
    assert_eq!((clear, done.count), (vec![2, 3, 4], 4));
    assert_eq!((done.parts[0].pivot_twice, done.parts[0].source.size().x), (Some(Pos::new(11, 0, 0)), 7));
    assert_eq!(
        error(&w, &Resize { mode: Mode::Stretch, ..span(area, 0, (1, 1), 1, 3) }),
        "The pivot is in a removed column."
    );
    assert_eq!(
        error(&w, &Resize { mode: Mode::Roof, ..span(area, 0, (0, 0), 1, 9) }),
        "Choose a valid resize axis."
    );
    let refuse = |_: &World| Err(Error::new("Protected"));
    assert_eq!(resize(&w, &span(area, 0, (2, 2), 1, 7), &refuse).unwrap_err().0, "Protected");
}

#[test]
fn linked_road_sections() {
    let bridge = scene("Suncrest Viaduct");
    let road = bridge.parts[3].source;
    assert!(is_linked_section(&bridge, road));
    let start = opening(&bridge, road);
    assert_eq!((start.axis, start.start, start.end, start.bay, start.length), (2, 5, 5, 1, 11));
    let spec = Resize { length: 13, ..start };
    let deck = run(&bridge, &spec);
    assert_eq!((deck.linked.len(), deck.area), (11, boxed([0, 16, -6], [155, 20, 6])));
    let w = &deck.world;
    assert_eq!((&w.parts[0], w.parts[3].source), (&bridge.parts[0], deck.area));
    assert_eq!(compare_copies(w, &w.parts[0], false).unwrap().total(), 0);
    assert_eq!(check_build(w, w.bounds(), Around::Project, 0).issues, []);
    let gate = bridge.parts[1].source;
    for p in bridge.bounds().cells() {
        if !(16..=20).contains(&p.y) || gate.has(p) {
            assert_eq!(bridge.get(p), w.get(p), "{p}");
        } else if p.y == 17 && p.z.abs() <= 2 {
            assert_eq!(w.get(p).short(), "polished_andesite", "{p}");
        }
    }
    assert!(deck.summary(&bridge, &spec, 0).contains("\n11 linked regions · 0 local exceptions kept"));
}

#[test]
fn cottage_profiles() {
    let mut house = scene("Gabled Cottage");
    let spec = span(house.bounds(), 2, (2, 2), 1, 17);
    let long = run(&house, &spec).world;
    let profile = &long.parts[0];
    assert_eq!((long.bounds().size(), profile.copies.len()), (Pos::new(7, 9, 17), 16));
    assert_eq!(
        (&profile.uid, compare_copies(&long, profile, false).unwrap().total()),
        (&house.parts[0].uid, 0)
    );
    let read = load_bytes(&project_bytes(&long).unwrap()).unwrap();
    assert!(same(&read, &long));
    // A profile with its own ridge stays the only one.
    let gold = block("gold_block");
    let copy = &mut house.parts_mut()[0].copies[1];
    copy.overrides = vec![Area::at(Pos::ZERO)];
    copy.uid = Some(strata_core::parts::new_uid());
    let copy = copy.clone();
    house.put(copy.at, gold).unwrap();
    let long = run(&house, &spec).world;
    let stable = &long.parts[0];
    assert_eq!((&stable.copies[1].uid, &stable.copies[1].overrides), (&copy.uid, &copy.overrides));
    assert_eq!(stable.copies.iter().filter(|c| c.uid.is_some() || !c.overrides.is_empty()).count(), 1);
    assert_eq!(long.get(stable.copies[1].at), gold);
    assert_eq!(names(&long).values().filter(|n| **n == "minecraft:gold_block").count(), 1);
    assert_eq!(compare_copies(&long, stable, false).unwrap().total(), 0);
}

/// Four wings around a court, each a quarter turn from the one before.
fn court() -> (World, Pos) {
    let mut w = World::default();
    let wing = boxed([28, 64, 22], [35, 67, 24]);
    let pane = Pos::new(30, 66, 23);
    let mut part = Part::new("Wing", wing);
    for (orientation, at) in [(1, [60, 64, 28]), (2, [28, 64, 60]), (7, [20, 64, 28])] {
        part.copies.push(Copy { at: at.into(), orientation, ..Copy::default() });
    }
    for p in wing.cells() {
        let id = if p == pane { block("glass") } else { block("oak_stairs[facing=east]") };
        w.put(p, id).unwrap();
        for c in &part.copies {
            let at = c.at + oriented_local(p - wing.lo, wing.size(), c.orientation);
            w.put(at, oriented_state(id, c.orientation)).unwrap();
        }
    }
    w.parts_mut().push(part);
    (w, pane)
}
#[test]
fn matching_windows_in_every_direction() {
    let (mut w, pane) = court();
    let custom = w.parts[0].copies[0].at;
    w.parts_mut()[0].copies[0].overrides.push(Area::at(Pos::ZERO));
    w.put(custom, block("gold_block")).unwrap();
    let part = w.parts[0].clone();
    assert_eq!(compare_copies(&w, &part, false).unwrap().total(), 0);
    let at = |i: usize, p: Pos| {
        let (lo, orientation) = match i {
            0 => (part.source.lo, 0),
            _ => (part.copies[i - 1].at, part.copies[i - 1].orientation),
        };
        lo + oriented_local(p - part.source.lo, part.source.size(), orientation)
    };
    // Pick the window in each wing in turn. Every wing changes the same way.
    let glass = block("glass");
    for picked in 0..4 {
        let selected = at(picked, pane);
        let axis = if picked % 2 == 1 { 2 } else { 0 };
        let done = run(&w, &span(Area::at(selected), axis, (0, 0), 1, 2));
        assert_eq!((done.linked.len(), done.world.get(custom)), (4, block("gold_block")));
        assert_eq!((&done.world.parts, done.preserved), (&w.parts, 0));
        assert_eq!(compare_copies(&done.world, &part, false).unwrap().total(), 0, "wing {picked}");
        let panes = names(&done.world).values().filter(|n| **n == "minecraft:glass").count();
        assert_eq!((panes, done.world.count), (8, w.count));
        assert!((0..4).all(|i| done.world.get(at(i, pane)) == glass));
    }
    let two = Area::new(at(0, pane), at(1, pane));
    assert_eq!(
        error(&w, &span(two, 0, (0, 0), 1, two.size().x + 1)),
        "Select the span within a single bay along the resize axis."
    );
    let end = boxed([34, 64, 22], [35, 67, 24]);
    let grow = Resize { center_linked: false, ..span(end, 0, (1, 0), 1, 4) };
    let done = run(&w, &grow).world;
    assert_eq!((done.parts[0].source.size().x, done.parts[0].copies.len()), (10, 3));
    assert_eq!(compare_copies(&done, &done.parts[0], false).unwrap().total(), 0);
    let mut crowded = w.clone();
    crowded.put(Pos::new(36, 65, 22), glass).unwrap();
    assert_eq!(error(&crowded, &grow), "Extending Wing would cover a neighbor at 36, 65, 22.");
    let detached = run(&w, &Resize { detach: true, ..grow });
    assert!(detached.world.parts[0].copies.is_empty());
    assert_eq!(detached.links, ["Detach Wing · 3 links, 1 custom copy"]);
}
#[test]
fn furniture_in_linked_sections() {
    let (mut w, _) = court();
    let part = w.parts[0].clone();
    let shelf = Pos::new(33, 65, 23);
    let data = Arc::new(Tag::map([("id", "minecraft:barrel".into())]));
    let barrel = block("barrel[facing=east]");
    w.put_with(shelf, barrel, Some(data.clone())).unwrap();
    for c in &part.copies {
        let at = c.at + oriented_local(shelf - part.source.lo, part.source.size(), c.orientation);
        w.put_with(at, oriented_state(barrel, c.orientation), Some(data.clone())).unwrap();
    }
    let middle = boxed([31, 64, 22], [34, 67, 24]);
    let grow = |ends| Resize { center_linked: false, ..span(middle, 0, ends, 1, 5) };
    let done = run(&w, &grow((0, 2))).world;
    assert_eq!((done.tile(shelf), done.tile(shelf + Pos::X)), (None, Some(&data)));
    assert_eq!(compare_copies(&done, &done.parts[0], false).unwrap().total(), 0);
    assert_eq!(error(&w, &grow((2, 0))), "Keep the furnished block at 33, 65, 23 fixed.");
    let at = Tag::list([33.5, 66.0, 22.5].map(Tag::Double).to_vec());
    w.entities_mut().push(Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", at)]));
    let done = run(&w, &grow((0, 2))).world;
    assert_eq!(entity_cell(&done.entities[0]), Some(Pos::new(34, 66, 22)));
}

#[test]
fn dialog_help() {
    let mut spec = span(boxed([0, 0, 0], [10, 0, 0]), 0, (1, 1), 3, 11);
    spec.mark_middle(6, 4);
    assert_eq!((spec.start, spec.end, spec.bay), (4, 4, 3));
    let drag = |x, block| dragged_length(11, glam::DVec2::new(x, 0.0), glam::DVec2::new(block, 0.0));
    assert_eq!((drag(25.0, 10.0), drag(-500.0, 10.0), drag(9.0, 0.5)), (Some(14), Some(1), None));
}
#[test]
fn a_protected_monument() {
    let (mut w, _) = court();
    let (monument, stone) = (Area::sized(Pos::new(36, 64, 22), Pos::new(1, 4, 3)), block("stone"));
    let mut terrain = World::default();
    monument.cells().for_each(|p| terrain.put(p, stone).unwrap());
    attach_survey(&mut w, &terrain, monument.lo, 0).unwrap();
    let check = |w: &World| validate_site_edit(w).map(|_| ()).map_err(Error::from);
    let wing = w.parts[0].source;
    let grow = |length| Resize { center_linked: false, ..span(wing, 0, (1, 1), 1, length) };
    let change = |w: &mut World, length| {
        w.edit(LABEL, |w| {
            let done = resize(w, &grow(length), &check)?;
            done.adopt(w, wing)
        })
    };
    let before = w.clone();
    change(&mut w, 9).unwrap();
    assert_eq!((w.parts[0].source.hi.x, w.count > before.count), (36, true));
    w.undo();
    assert!(same(&w, &before));

    protect_area(&mut w, monument, true).unwrap();
    let before = w.clone();
    let refusal = change(&mut w, 9).unwrap_err().0;
    assert!(refusal.starts_with("This edit affects a protected site cell at 36, 6"), "{refusal}");
    assert!(same(&w, &before), "a refusal changes nothing");
    change(&mut w, 7).unwrap();
    assert_eq!(w.parts[0].source.hi.x, 34);
    assert_eq!(survey(&w).unwrap().unwrap().terrain.get(monument.lo), stone);
}
#[test]
fn a_solid_block_across_sections() {
    let area = Area::sized(Pos::new(-21, -3, -18), Pos::new(40, 20, 37));
    let names = ["stone", "dirt", "bricks", "oak_planks", "gravel"].map(block);
    let at = |p: Pos| names[(p.x * 7 + p.y * 3 + p.z).rem_euclid(5) as usize];
    let mut w = World::default();
    area.cells().for_each(|p| w.put(p, at(p)).unwrap());
    let outside = area.hi + Pos::X * 9;
    w.put(outside, names[0]).unwrap();
    let before = w.clone();
    let spec = span(area, 0, (5, 5), 6, 29);
    w.edit(LABEL, |w| run(w, &spec).adopt(w, area)).unwrap();
    // Eleven columns before the far end are gone.
    let gone = |x: i32| x + if x > area.lo.x + 23 { 11 } else { 0 };
    let next = Area { hi: area.hi - Pos::X * 11, ..area };
    assert!(next.cells().all(|p| w.get(p) == at(Pos::new(gone(p.x), p.y, p.z))));
    assert_eq!((w.count, w.get(outside)), (next.volume() as i64 + 1, names[0]));
    w.undo();
    assert!(same(&w, &before));
    // The lowest chest is named, although its section comes after the other one.
    let data = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
    for (y, z) in [(1, -10), (0, 10)] {
        w.put_with(Pos::new(4, y, z), block("chest"), Some(data.clone())).unwrap();
    }
    assert_eq!(
        error(&w, &span(area, 0, (5, 5), 6, 29)),
        "The changed columns contain a furnished block at 4, 0, 10. Keep this column fixed."
    );
}
