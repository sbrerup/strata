//! Surveys, and the gate that keeps what stands on a site.

use std::sync::Arc;
use strata_core::format::{Format, export_bytes, load_bytes, load_file, load_project, project_bytes};
use strata_core::intent::clear_count;
use strata_core::meta::new_uid;
use strata_core::objects::{delivery_bounds, entity_cell, entity_footprint, entity_support};
use strata_core::pattern::Stamp;
use strata_core::site::*;
use strata_core::support::supports_entity;
use strata_core::survey::*;
use strata_core::*;

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn area(a: Pos, b: Pos) -> Area {
    Area::new(a, b)
}
fn fill(w: &mut World, area: Area, id: Id) {
    area.cells().for_each(|p| w.put(p, id).unwrap());
}
fn on(terrain: &World, protected: &[Area]) -> World {
    let mut w = World::default();
    attach_survey(&mut w, terrain, delivery_bounds(terrain).lo, 0).unwrap();
    protected.iter().for_each(|a| protect_area(&mut w, *a, true).unwrap());
    w
}
/// Run one edit through the gate, and roll it back when it is refused.
fn gate(w: &mut World, change: impl FnOnce(&mut World)) -> Verdict<Option<SiteReview>> {
    w.begin("Edit");
    change(w);
    let result = validate_site_edit(w);
    // The complete check has to agree with the one for a single edit.
    let full = validate_site_edit(&w.snapshot());
    assert_eq!(result.as_ref().err(), full.as_ref().err());
    if result.is_ok() {
        w.commit();
    } else {
        w.cancel();
    }
    result
}
fn stand(p: [f64; 3]) -> Tag {
    let uuid = new_uid().replace('-', "");
    let word = |i: usize| u32::from_str_radix(&uuid[i * 8..i * 8 + 8], 16).unwrap() as i32;
    Tag::map([
        ("id", "minecraft:armor_stand".into()),
        ("Pos", Tag::list(p.map(Tag::Double).into())),
        ("UUID", Tag::Ints((0..4).map(word).collect())),
    ])
}

#[test]
fn a_bridge_over_a_path() {
    let dirt = block("dirt");
    let mut terrain = World { title: "Survey at Y60".into(), ..World::default() };
    fill(&mut terrain, area(at(0, 60, 0), at(155, 60, 12)), dirt);
    fill(&mut terrain, area(at(25, 61, 6), at(35, 61, 6)), dirt);
    let mut w = on(&terrain, &[]);
    let site = survey(&w).unwrap().unwrap();
    assert_eq!((w.count, site.terrain.count), (0, 2039));
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/Suncrest Viaduct.strata");
    let bridge = load_file(file.as_ref()).unwrap().world;
    let clipboard = Pattern::copy(&bridge, bridge.bounds(), true).unwrap();
    assert_eq!(clipboard.parts.len(), 4);
    let review = gate(&mut w, |w| clipboard.stamp(w, at(0, 61, 0), Stamp::default()).unwrap());
    let review = review.unwrap().unwrap();
    assert_eq!(review.text, "This edit affects 2 existing site blocks.");
    assert_eq!((review.changes.replacements, review.changes.total()), (2, 13_344));
    assert!(review.details.contains("2 replacements   ·   0 excavations\n0 objects"));
    let changes = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert_eq!((changes.replacements, changes.total(), changes.blocked().count()), (2, 13_344, 0));

    let mut design = load_project(&project_bytes(&w).unwrap()).unwrap();
    assert_eq!((design.parts.len(), design.parts[0].copies.len()), (4, 10));
    assert_eq!(survey(&design).unwrap().unwrap().terrain.count, 2039);
    let locked = at(30, 61, 6);
    let asked = gate(&mut design, |w| protect_area(w, Area::at(locked), true).unwrap());
    assert_eq!(asked, Ok(None));
    let refused = gate(&mut design, |w| w.put(locked, block("glass")).unwrap()).unwrap_err();
    assert_eq!(
        (refused.message.as_str(), refused.edit),
        (
            "This edit affects a protected site cell at 30, 61, 6. Move it or revise the protected area.",
            Some(locked)
        )
    );
    assert_eq!(design.get(locked), Id::AIR);
    assert_eq!(gate(&mut design, |w| w.put(locked, dirt).unwrap()), Ok(None), "the same block is fine");
    let review = gate(&mut design, |w| {
        w.put(at(0, 79, 6), block("gold_block")).unwrap();
        w.intent.mark(area(at(0, 60, 0), at(0, 60, 1)), true, "").unwrap();
    });
    let review = review.unwrap().unwrap();
    assert_eq!((review.changes.excavation, review.changes.total()), (2, 3));
    assert!(review.details.ends_with("First change    0, 60, 0\nminecraft:dirt → Clear"));
    design.undo();
    assert!(!design.intent.clears(at(0, 60, 0)));
    design.redo();
    let changes = site_changes(&design, delivery_bounds(&design)).unwrap();
    assert_eq!((changes.excavation, changes.replacements, changes.same), (2, 2, 1));
}
/// Months of digging by hand leave a region for each block.
#[test]
fn a_dig_after_thousands_of_others() {
    let mut ground = World::default();
    let floor = area(at(0, 0, 0), at(199, 0, 199));
    fill(&mut ground, floor, block("dirt"));
    let mut w = on(&ground, &[]);
    let region = |p| intent::Region { name: String::new(), area: Area::at(p), mask: None };
    let (last, middle) = (at(199, 0, 199), at(7, 0, 100));
    w.intent = floor.cells().filter(|p| *p != last).map(region).collect::<Vec<_>>().into();
    let start = std::time::Instant::now();
    let mut edit = |p: Pos, clear| {
        w.begin("Dig");
        w.intent.mark(Area::at(p), clear, "").unwrap();
        let review = validate_site_edit(&w).unwrap();
        w.commit();
        review.map(|r| (r.changes.excavation, r.changes.total()))
    };
    assert_eq!([edit(last, true), edit(last, false), edit(last, true)], [Some((1, 1)), None, Some((1, 1))]);
    assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
    assert_eq!([edit(middle, false), edit(middle, true)], [None, Some((1, 1))]);
}
#[test]
fn a_changed_survey_is_checked_completely() {
    let mut ground = World::default();
    ground.put(Pos::ZERO, block("dirt")).unwrap();
    ground.put(at(2, 0, 0), block("dirt")).unwrap();
    let mut w = on(&ground, &[]);
    w.entities_mut().push(stand([0.5, 1.0, 0.5]));
    let bounds = delivery_bounds(&w);
    let changes = site_changes(&w, bounds).unwrap();
    assert_eq!((changes.total(), changes.entities), (1, 1));
    // The same stand on the site, with the identity it got there.
    ground.entities_mut().push(stand([0.5, 1.0, 0.5]));
    attach_survey(&mut w, &ground, Pos::ZERO, 0).unwrap();
    w.put(at(2, 1, 0), block("dirt")).unwrap();
    let changes = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert_eq!((changes.total(), changes.same), (1, 1));
    protect_area(&mut w, bounds, true).unwrap();
    assert_eq!(validate_site_edit(&w), Ok(None));
    protect_area(&mut w, bounds, false).unwrap();
    w.entities_mut()[0].set("Small", true);
    let changes = site_changes(&w, bounds).unwrap();
    assert!(changes.total() == 0 && changes.blocked().eq([at(0, 1, 0)]));
    assert_eq!(
        validate_site_edit(&w).unwrap_err().message,
        "An existing object or protected area blocks placement at 0, 1, 0."
    );
    w.entities_mut().clear();
    w.put(at(0, 2, 0), block("dirt")).unwrap();
    assert!(site_changes(&w, delivery_bounds(&w)).unwrap().blocked().any(|p| p == at(0, 2, 0)));
    assert_eq!(
        validate_site_edit(&w).unwrap_err().message,
        "This edit affects an existing site object at 0, 2, 0. Move the edit or revise the site first."
    );
    w.put(at(0, 2, 0), Id::AIR).unwrap();
    let refused = gate(&mut w, |w| w.intent.mark(Area::at(Pos::ZERO), true, "").unwrap()).unwrap_err();
    assert_eq!(
        refused.message,
        "Retained site object at 0, 1, 0. minecraft:armor_stand needs support. Edit at 0, 0, 0. Keep the \
         support or revise the detail first."
    );
    w.intent.mark(Area::at(Pos::ZERO), true, "").unwrap();
    let changes = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert!(changes.excavation == 0 && changes.blocked().any(|p| p == Pos::ZERO));
    // A new survey under the design goes through the complete check.
    ground.entities_mut().clear();
    ground.put(Pos::Y, block("lantern")).unwrap();
    w.begin("Attach site");
    attach_survey(&mut w, &ground, Pos::ZERO, 0).unwrap();
    let refused = validate_site_edit(&w).unwrap_err();
    assert_eq!((refused.detail, refused.edit), (Some(Pos::Y), Some(Pos::ZERO)));
    w.cancel();
}
#[test]
fn wall_objects_keep_their_backing() {
    for name in ["item_frame", "glow_item_frame", "painting"] {
        let painting = name == "painting";
        let mut object = Tag::map([
            ("id", format!("minecraft:{name}").as_str().into()),
            (if painting { "facing" } else { "Facing" }, 2i8.into()),
            ("block_pos", Tag::list(vec![15.into(), 15.into(), 15.into()])),
        ]);
        if painting {
            object.set("variant", "minecraft:match");
        }
        let (p, mut q) = (entity_cell(&object).unwrap(), entity_support(&object).unwrap());
        assert_eq!(q, at(15, 15, 16), "Java attaches a frame that faces north to the south");
        let mut wall = World::default();
        entity_footprint(&object).cells().for_each(|c| wall.put(c + DIRS[4], block("dirt")).unwrap());
        wall.entities_mut().push(object.clone());
        let mut room = on(&wall, &[Area::at(p)]);
        if painting {
            q += at(-1, 1, 0);
        }
        let refused = gate(&mut room, |w| w.intent.mark(Area::at(q), true, "").unwrap()).unwrap_err();
        assert_eq!((refused.detail, refused.edit), (Some(p), Some(q)));
        assert!(refused.message.starts_with("Protected site object at 15, 15, 15. minecraft:"));
        room.intent.mark(Area::at(q), true, "").unwrap();
        assert!(site_changes(&room, Area::at(q)).unwrap().blocked().eq([q]));
        let unsafe_package = World { intent: room.intent.clone(), ..World::default() };
        let refused = check_supports(&wall, &unsafe_package, &[]).unwrap_err();
        assert!(refused.message.starts_with("Retained site object"));
        assert!(supports_entity(&object, block("dirt")));
    }
}
#[test]
fn contents_are_reviewed_once() {
    let chest = |n: i32| {
        let stack = Tag::map([("id", "minecraft:diamond".into()), ("count", n.into()), ("Slot", 0i8.into())]);
        let tile = Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![stack]))]);
        Some(Arc::new(tile))
    };
    let mut floor = World::default();
    floor.put_with(Pos::ZERO, block("chest"), chest(4)).unwrap();
    fill(&mut floor, area(at(1, 0, 0), at(400, 0, 0)), block("dirt"));
    let mut w = on(&floor, &[]);
    let review = gate(&mut w, |w| w.put_with(Pos::ZERO, block("chest"), chest(8)).unwrap());
    let review = review.unwrap().unwrap();
    assert!(
        review.details.ends_with("minecraft:chest  ·  4 × diamond → minecraft:chest  ·  8 × diamond"),
        "{}",
        review.details
    );
    assert_eq!(review.text, "This edit affects 1 existing site block.");
    assert_eq!(gate(&mut w, |w| w.put(at(1, 1, 0), block("dirt")).unwrap()), Ok(None));
    let review = gate(&mut w, |w| {
        fill(w, area(at(1, 0, 0), at(200, 0, 0)), block("stone"));
        w.intent.mark(area(at(201, 0, 0), at(400, 0, 0)), true, "").unwrap();
    });
    let review = review.unwrap().unwrap();
    assert_eq!(review.text, "This edit affects 400 existing site blocks.");
    let list: Vec<_> = review.changes.list.iter().map(|c| c.operation).collect();
    assert_eq!(
        (list[0], list[199], list[200]),
        (Operation::Replace, Operation::Replace, Operation::Excavate)
    );
    let all = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert_eq!(all.conflicts().count(), 401);
    // Erasing a replacement that also cleared the cell digs it out for the first time.
    let review = gate(&mut w, |w| {
        w.intent.mark(area(at(1, 0, 0), at(2, 0, 0)), true, "").unwrap();
        w.put(at(1, 0, 0), Id::AIR).unwrap();
    });
    assert_eq!(review.unwrap().unwrap().changes.excavation, 1);
    assert_eq!(gate(&mut w, |w| w.selection = Some(Area::at(Pos::ZERO))), Ok(None));
}
#[test]
fn details_of_the_site_keep_their_support() {
    let (support, detail) = (at(15, 15, 15), at(15, 16, 15));
    for name in ["oak_sign", "rail", "redstone_wire", "white_carpet", "lantern", "flower_pot"] {
        let mut ground = World::default();
        ground.put(support, block("stone")).unwrap();
        ground.put(detail, block(name)).unwrap();
        // The protected detail is far from the cell that is dug away.
        let mut w = on(&ground, &[Area::at(detail)]);
        let dug = gate(&mut w, |w| w.intent.mark(Area::at(support), true, "").unwrap());
        if name == "flower_pot" {
            assert!(dug.is_ok());
            continue;
        }
        let refused = dug.unwrap_err();
        assert_eq!((refused.detail, refused.edit), (Some(detail), Some(support)), "{name}");
        assert!(refused.message.starts_with("Protected site block at 15, 16, 15. "));
        let paved = gate(&mut w, |w| w.put(support, block("bricks")).unwrap());
        assert_eq!(paved.unwrap().unwrap().changes.replacements, 1);
        let mut open = on(&ground, &[]);
        let both = gate(&mut open, |w| w.intent.mark(area(support, detail), true, "").unwrap());
        assert_eq!(both.unwrap().unwrap().changes.excavation, 2, "removed together with its detail");
    }
}
#[test]
fn a_tree_across_three_sections() {
    let (log, link, leaf) = (Pos::splat(15), at(16, 16, 15), Pos::splat(16));
    let mut grove = World::default();
    grove.put(log, block("oak_log")).unwrap();
    grove.put(at(16, 15, 15), block("oak_leaves[persistent=true]")).unwrap();
    grove.put(link, block("oak_leaves[persistent=true]")).unwrap();
    grove.put(leaf, block("oak_leaves")).unwrap();
    let mut w = on(&grove, &[]);
    assert_eq!(
        gate(&mut w, |w| w.intent.mark(Area::at(log), true, "").unwrap()).unwrap_err().message,
        "Retained site block at 16, 16, 16. The last log supporting these leaves would be lost. Edit at \
         15, 15, 15. Keep the support or revise the detail first."
    );
    let refused = gate(&mut w, |w| w.put(link, block("glass")).unwrap()).unwrap_err();
    assert_eq!((refused.detail, refused.edit), (Some(leaf), Some(link)));
    assert!(gate(&mut w, |w| w.put(log, block("spruce_log")).unwrap()).is_ok());
}
#[test]
fn what_was_broken_does_not_block_work() {
    let mut ground = World::default();
    ground.put(at(1, 1, 1), block("stone")).unwrap();
    ground.put(at(1, 2, 1), block("lantern")).unwrap();
    ground.put(at(10, 2, 1), block("lantern")).unwrap();
    let mut w = on(&ground, &[]);
    let beside = gate(&mut w, |w| {
        w.put(at(10, 1, 1), block("water")).unwrap();
        w.put(at(1, 1, 1), block("bricks")).unwrap();
    });
    assert!(beside.is_ok());
}
#[test]
fn details_designed_earlier_keep_their_support() {
    let mut ground = World::default();
    ground.put(Pos::ZERO, block("dirt")).unwrap();
    ground.put(at(5, 0, 0), block("dirt")).unwrap();
    ground.put(at(5, 1, 0), block("lantern")).unwrap();
    let mut w = on(&ground, &[]);
    assert_eq!(gate(&mut w, |w| w.put(Pos::Y, block("lantern")).unwrap()), Ok(None));
    w.begin("Dig");
    w.intent.mark(Area::at(Pos::ZERO), true, "").unwrap();
    let refused = validate_site_edit(&w).unwrap_err();
    assert_eq!((refused.detail, refused.edit), (Some(Pos::Y), Some(Pos::ZERO)));
    w.cancel();
    assert_eq!(gate(&mut w, |w| w.put(Pos::X, block("stone")).unwrap()), Ok(None));

    // A detail covered by the design may lose its floor, but must not show again after that.
    let cover = gate(&mut w, |w| w.put(at(5, 1, 0), block("glass")).unwrap());
    assert_eq!(cover.unwrap().unwrap().changes.replacements, 1);
    assert!(gate(&mut w, |w| w.intent.mark(Area::at(at(5, 0, 0)), true, "").unwrap()).is_ok());
    let refused = gate(&mut w, |w| w.put(at(5, 1, 0), Id::AIR).unwrap()).unwrap_err();
    assert_eq!((refused.detail, refused.edit), (Some(at(5, 1, 0)), Some(at(5, 0, 0))));
    // New furniture needs something to stand on.
    let refused = gate(&mut w, |w| w.entities_mut().push(stand([0.5, 6.0, 0.5]))).unwrap_err();
    assert!(refused.message.contains("minecraft:armor_stand needs support. Edit at 0, 5, 0."));
}
#[test]
fn large_edits_use_the_same_rules() {
    let mut ground = World::default();
    fill(&mut ground, area(at(0, 0, 0), at(39, 0, 39)), block("grass_block"));
    ground.put(at(20, 1, 20), block("white_carpet")).unwrap();
    let mut w = on(&ground, &[]);
    let over = area(at(0, 0, 0), at(39, 15, 39));
    let refused = gate(&mut w, |w| {
        for p in over.cells().filter(|p| *p != at(20, 1, 20)) {
            w.put(p, block("glass")).unwrap();
        }
        w.put(at(20, 0, 20), Id::AIR).unwrap();
        w.intent.mark(Area::at(at(20, 0, 20)), true, "").unwrap();
    });
    assert_eq!(refused.unwrap_err().detail, Some(at(20, 1, 20)));
    let review = gate(&mut w, |w| fill(w, over, block("glass"))).unwrap().unwrap();
    assert_eq!(review.changes.replacements, 1601);
}
/// `gate` compares the check of one edit with the complete one, here for random edits.
#[test]
fn quick_and_full_checks_agree() {
    let names: Vec<&str> =
        "stone stone dirt oak_fence hopper oak_slab oak_log oak_log oak_leaves oak_leaves \
        birch_leaves torch wall_torch[facing=east] lantern sand lantern[hanging=true] rail \
        rail[shape=ascending_south] redstone_wire oak_sign white_carpet ladder[facing=west] \
        red_bed red_bed[part=head] oak_door oak_door[half=upper] chest[type=left] \
        chest[type=right] water"
            .split(' ')
            .collect();
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    let mut refused = 0;
    for round in 0..400 {
        // Around a corner where eight sections meet.
        let room = area(Pos::splat(13), at(19, 18, 19));
        let mut site = World::default();
        for p in room.cells() {
            if next(5) != 0 {
                site.put(p, block(names[next(names.len())])).unwrap();
            }
        }
        for _ in 0..next(4) {
            let p = room.lo + at(next(7) as i32, next(6) as i32, next(7) as i32);
            let object = Tag::map([
                ("id", ["minecraft:item_frame", "minecraft:armor_stand"][next(2)].into()),
                ("Facing", Tag::Byte(next(6) as i8)),
                ("Pos", Tag::list(p.to_array().map(|v| Tag::Double(f64::from(v) + 0.5)).to_vec())),
                ("block_pos", Tag::Ints(p.to_array().to_vec())),
            ]);
            site.entities_mut().push(object);
        }
        if site.count == 0 {
            continue;
        }
        let edits = 1 + next(if round % 2 == 0 { 2 } else { 12 });
        let answer = gate(&mut on(&site, &[]), |w| {
            for _ in 0..edits {
                let p = room.lo + at(next(7) as i32, next(6) as i32, next(7) as i32);
                if next(2) == 0 {
                    w.intent.mark(Area::at(p), true, "").unwrap();
                } else {
                    w.put(p, block(names[next(names.len())])).unwrap();
                }
            }
        });
        refused += usize::from(answer.is_err());
    }
    assert!((100..390).contains(&refused), "{refused} of 400 refused");
    // Many changes at once are looked at by section.
    let mut site = World::default();
    fill(&mut site, area(Pos::ZERO, at(39, 2, 39)), block("stone"));
    fill(&mut site, area(at(0, 3, 0), at(39, 3, 39)), block("torch"));
    let cube = area(at(4, 4, 4), at(31, 31, 31));
    for hole in [None, Some(at(20, 2, 35))] {
        let answer = gate(&mut on(&site, &[]), |w| {
            fill(w, cube, block("bricks"));
            hole.iter().for_each(|p| w.intent.mark(Area::at(*p), true, "").unwrap());
        });
        assert_eq!(answer.err().map(|r| r.edit), hole.map(Some));
    }
}
#[test]
fn exported_stand_leaves_the_site_alone() {
    let mut w = World::default();
    w.entities_mut().push(stand([0.5, 1.0, 0.5]));
    for format in [Format::Axiom, Format::Litematica] {
        let back = load_bytes(&export_bytes(&w, format, delivery_bounds(&w), None).unwrap()).unwrap();
        assert!(back.count == 0 && back.entities == w.entities);
        assert_eq!(clear_count(&back, delivery_bounds(&back)).unwrap(), 0);
    }
}
