//! Whole furnished rooms: replaced, moved, turned, copied, exported and read back.

use glam::DVec3;
use std::path::PathBuf;
use std::sync::Arc;
use strata_core::format::{Format, export_bytes, load_bytes, project_bytes};
use strata_core::objects::{
    compatible_tile, delivery_bounds, detail_loss, entity_cell, entity_inside, entity_position,
    entity_support, remove_entities, shifted_entity, skip_detail_loss, transform_entities,
};
use strata_core::pattern::{Pattern, Stamp};
use strata_core::survey::{Survey, survey};
use strata_core::{Area, DIRS, Id, Pos, Tag, Transform, World, block};
use strata_details::blocks::{BlockForm, SignLine};
use strata_details::furniture::{self, Footprints, Kind, ObjectForm, Shown, create, drag_along_floor, moved};
use strata_details::handoff::{Differences, compare, object_payload};
use strata_details::inspect::{
    BLOCK_EDIT, BlockEdit, Choice, OBJECT_EDIT, OBJECT_MOVE, ObjectEdit, Opening, Page, editable_blocks,
    replace_object,
};

const UP: Pos = DIRS[2];

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
/// Every format, and files for tests/check-interop.sh when it asks for them.
fn pass_through(w: &World, name: &str) -> Vec<World> {
    let folder = std::env::var_os("STRATA_FIXTURES").map(PathBuf::from);
    let area = delivery_bounds(w);
    let read = |(format, ending): (Format, &str)| {
        let bytes = match format {
            Format::Strata => project_bytes(w).unwrap(),
            _ => export_bytes(w, format, area, None).unwrap(),
        };
        if let Some(folder) = &folder {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join(format!("{name}.{ending}")), &bytes).unwrap();
        }
        let back = load_bytes(&bytes).unwrap();
        assert_eq!(back.count, w.count, "{ending}");
        assert_eq!(compare(w, area, &back, Pos::ZERO).unwrap(), Differences::default(), "{ending}");
        w.visit(area, |p, id| assert_eq!(back.get(p), id, "{ending} {p}"));
        back
    };
    [(Format::Axiom, "bp"), (Format::Litematica, "litematic"), (Format::Strata, "strata")].map(read).into()
}
fn edit_block(w: &mut World, p: Pos, change: impl FnOnce(&mut BlockForm)) {
    let mut open = BlockEdit::open(w, None, p).unwrap();
    change(&mut open.form);
    assert!(w.edit(BLOCK_EDIT, |w| open.save(w, None)).unwrap());
}
fn add_object(w: &mut World, kind: Kind, p: Pos, change: impl FnOnce(&mut ObjectForm)) {
    let mut open = ObjectEdit::new(kind, p, UP, Id::AIR).unwrap();
    change(&mut open.form);
    assert!(w.edit(OBJECT_EDIT, |w| open.save(w, None, None)).unwrap());
}
fn turn(w: &mut World, area: Area) {
    let mut room = Pattern::copy(w, area, true).unwrap();
    room.transform(Transform::Rotate).unwrap();
    let mut cells = Vec::new();
    w.visit(area, |p, _| cells.push(p));
    cells.into_iter().for_each(|p| w.put(p, Id::AIR).unwrap());
    remove_entities(w, area);
    room.stamp(w, area.lo, Stamp { duplicate: false, ..Stamp::default() }).unwrap();
}

#[test]
fn a_room_that_moves_keeps_its_details() {
    let text = Tag::list(["West gate", "", "", ""].map(Tag::from).to_vec());
    let sign = Tag::map([
        ("id", "minecraft:sign".into()),
        ("front_text", Tag::map([("messages", text.clone()), ("has_glowing_text", true.into())])),
        ("back_text", Tag::map([("messages", text)])),
    ]);
    let (oak, spruce) = (block("oak_sign[rotation=4]"), block("spruce_sign[rotation=4]"));
    assert_eq!(compatible_tile(oak, spruce, Some(&sign)), Some(sign.clone()));
    assert_eq!(compatible_tile(oak, block("mod:oak_sign"), Some(&sign)), None);
    let item = Tag::map([("id", "minecraft:diamond".into()), ("count", 4.into()), ("Slot", Tag::Byte(7))]);
    let chest = Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![item]))]);
    let barrel = compatible_tile(block("chest"), block("barrel"), Some(&chest)).unwrap();
    assert_eq!((barrel.text("id"), barrel.get("Items")), ("minecraft:barrel", chest.get("Items")));
    assert_eq!(compatible_tile(block("chest"), block("hopper"), Some(&chest)), None);

    let (label, floor, by) = (at(2, 1, 1), at(2, 0, 2), at(10, 0, 0));
    let room = Area::new(Pos::ZERO, at(4, 2, 3));
    let stand = create(Kind::ArmorStand, at(2, 1, 2), UP, Id::AIR);
    let mut w = World::default();
    w.put_with(label, spruce, compatible_tile(oak, spruce, Some(&sign)).map(Arc::new)).unwrap();
    w.put(floor, block("stone")).unwrap();
    w.put(Pos::ZERO, block("stone")).unwrap();
    w.entities_mut().push(stand.clone());
    let (room, by) = {
        let pattern = Pattern::copy(&w, room, true).unwrap();
        w.begin("Move");
        w.visit(room, |_, _| {});
        for p in [label, floor, Pos::ZERO] {
            w.put(p, Id::AIR).unwrap();
        }
        remove_entities(&mut w, room);
        pattern.stamp(&mut w, by, Stamp { duplicate: false, ..Stamp::default() }).unwrap();
        assert!(w.commit());
        (room.moved(by), by)
    };
    assert!(w.tile(label).is_none() && w.tile(label + by).is_some());
    assert_eq!(*w.entities, [shifted_entity(&stand, by).unwrap()]);
    w.undo();
    assert!(*w.entities == [stand.clone()] && w.tile(label).is_some());
    w.redo();
    for back in pass_through(&w, "room") {
        assert_eq!(back.tile(label + by).unwrap().get("front_text"), sign.get("front_text"));
        assert_eq!(*back.entities, [shifted_entity(&stand, by).unwrap()], "exactly the same object");
    }

    w.begin("Erase");
    for p in [label + by, floor + by, by] {
        w.put(p, Id::AIR).unwrap();
    }
    let loss = detail_loss(&w, None);
    assert_eq!(loss.count(), 2);
    assert!(loss.cells.contains(&(label + by)) && loss.cells.contains(&(floor + by)));
    skip_detail_loss(&mut w, &loss).unwrap();
    assert_eq!(detail_loss(&w, None).count(), 0);
    assert!(w.get(by).is_air() && w.tile(label + by).is_some() && !w.get(floor + by).is_air());
    w.cancel();

    w.begin("Remove entity");
    remove_entities(&mut w, room);
    let loss = detail_loss(&w, None);
    assert_eq!((loss.removed.len(), detail_loss(&w, Some(room)).count()), (1, 0));
    skip_detail_loss(&mut w, &loss).unwrap();
    assert_eq!(w.entities.len(), 1);
    w.entities_mut()[0].set("CustomName", "Changed");
    let loss = detail_loss(&w, None);
    skip_detail_loss(&mut w, &loss).unwrap();
    assert_eq!(*w.entities, [shifted_entity(&stand, by).unwrap()], "no second object with the same identity");
    w.cancel();
}
#[test]
fn turned_copies() {
    let mut w = World::default();
    let area = Area::sized(Pos::ZERO, at(5, 3, 4));
    w.entities_mut().push(create(Kind::ArmorStand, at(2, 1, 2), UP, Id::AIR));
    let mut frame = create(Kind::ItemFrame, at(0, 1, 0), DIRS[5], Id::AIR);
    assert_eq!((frame.int("Facing", 0), entity_position(&frame).unwrap().z), (2, 0.96875));
    w.entities_mut().push(frame.clone());
    let mut copy = Pattern::copy(&w, area, true).unwrap();
    copy.transform(Transform::Rotate).unwrap();
    let yaw = |e: &Tag| e.list_of("Rotation")[0].as_f64();
    assert_eq!((entity_position(&copy.entities[0]).unwrap().x, yaw(&copy.entities[0])), (1.5, Some(90.0)));
    let mut placed = World::default();
    copy.stamp(&mut placed, at(-20, 4, 50), Stamp::default()).unwrap();
    assert_ne!(placed.entities[0].get("UUID"), w.entities[0].get("UUID"));
    assert_eq!(placed.entities[1].int("Facing", 0), 5);
    assert!(entity_inside(&placed.entities[1], Area::at(at(-17, 5, 50))));

    frame.set("Leash", Tag::map([("X", 5.into())]));
    let tied = vec![frame];
    assert!(transform_entities(&tied, at(5, 3, 4), Transform::MirrorZ).is_err());
    let mut edge = create(Kind::ArmorStand, at(0, 1, 0), UP, Id::AIR);
    edge.set("Pos", Tag::list([0.0, 1.0, 0.5].map(Tag::Double).to_vec()));
    assert!(transform_entities(&[edge], Pos::splat(3), Transform::MirrorX).is_err());
}

/// A furnished room: 66 blocks and 8 objects in two bays.
fn furnished() -> World {
    let mut w = World::default();
    for p in Area::new(Pos::ZERO, at(5, 0, 4)).cells() {
        w.put(p, block("oak_planks")).unwrap();
    }
    w.put(at(1, 1, 1), block("oak_sign")).unwrap();
    w.put(at(2, 1, 1), block("white_banner")).unwrap();
    w.put(at(3, 1, 1), block("chest")).unwrap();
    edit_block(&mut w, at(1, 1, 1), |form| {
        let BlockForm::Sign(form) = form else { panic!("a sign") };
        form.front.lines[0].text = "West gate".into();
        form.back.lines[0].text = "Shop".into();
    });
    edit_block(&mut w, at(2, 1, 1), |form| {
        let BlockForm::Banner(form) = form else { panic!("a banner") };
        form.layers[0].pattern = Some("cross".into());
        form.layers[0].dye = "blue".into();
    });
    edit_block(&mut w, at(3, 1, 1), |form| {
        let BlockForm::Storage(form) = form else { panic!("a chest") };
        form.slots[8].item = "diamond".into();
        form.slots[8].count = 12;
    });
    add_object(&mut w, Kind::ArmorStand, at(2, 1, 2), |form| {
        let ObjectForm::Stand(form) = form else { panic!("a stand") };
        form.head = "iron_helmet".into();
        form.placement.yaw = 45.0;
    });
    let display = |shown: Shown, scale: f32| {
        move |form: &mut ObjectForm| {
            let ObjectForm::Display(form) = form else { panic!("a display") };
            form.shown = shown;
            form.scale = Some(scale);
        }
    };
    let stairs = Shown::Block("oak_stairs[facing=west]".into());
    add_object(&mut w, Kind::BlockDisplay, at(3, 1, 2), display(stairs, 0.5));
    add_object(&mut w, Kind::ItemDisplay, at(4, 1, 2), display(Shown::Item("apple".into()), 1.0));
    add_object(&mut w, Kind::TextDisplay, at(5, 1, 2), display(Shown::Text("Market".into()), 1.0));
    assert_eq!(w.entities.len(), 4);
    w.undo();
    assert_eq!(w.entities.len(), 3);
    w.redo();
    let steps: Vec<_> = std::iter::from_fn(|| w.undo()).collect();
    assert_eq!(steps, [vec!["Furniture"; 4], vec!["Block details"; 3]].concat());
    while w.redo().is_some() {}

    let room = Area::new(Pos::ZERO, at(5, 3, 4));
    turn(&mut w, room);
    assert_eq!(w.entities[0].list_of("Rotation")[0], Tag::Float(135.0));
    let bay = Pattern::copy(&w, Area::sized(Pos::ZERO, at(5, 4, 6)), true).unwrap();
    bay.stamp(&mut w, at(10, 0, 0), Stamp::default()).unwrap();
    w
}
#[test]
fn a_furnished_shop_survives_every_format() {
    let mut w = furnished();
    assert_eq!((w.count, w.entities.len()), (66, 8));
    let identities: std::collections::BTreeSet<_> =
        w.entities.iter().map(|e| format!("{:?}", e.get("UUID"))).collect();
    assert_eq!(identities.len(), 8);
    let paired: Vec<_> =
        (0..4).map(|i| (object_payload(&w.entities[i]), object_payload(&w.entities[i + 4]))).collect();
    for (first, second) in paired {
        assert_eq!(shifted_entity(&first, at(10, 0, 0)).unwrap(), second);
    }
    for back in pass_through(&w, "shop") {
        let tile = |z| back.tile(at(13, 1, z)).unwrap();
        assert_eq!(tile(1).get("back_text").unwrap().list_of("messages")[0], "Shop".into());
        assert_eq!(tile(2).list_of("patterns")[0].text("color"), "blue");
        assert_eq!(tile(3).list_of("Items")[0].int("count", 0), 12);
        assert_eq!(*back.entities, *w.entities, "same objects in the same order");
    }

    // Only the second bay changes.
    let old = w.snapshot();
    edit_block(&mut w, at(13, 1, 1), |form| {
        let BlockForm::Sign(form) = form else { panic!("a sign") };
        form.front.lines[0].text = "East gate".into();
    });
    edit_block(&mut w, at(13, 1, 3), |form| {
        let BlockForm::Storage(form) = form else { panic!("a chest") };
        form.slots[8].count = 24;
    });
    pass_through(&w, "shop-revised");
    assert_eq!(w.tile(at(3, 1, 1)), old.tile(at(3, 1, 1)));
    let bounds = delivery_bounds(&w);
    let found = compare(&w, bounds, &old, Pos::ZERO).unwrap();
    assert_eq!(found.blocks, [at(13, 1, 1), at(13, 1, 3)]);
    assert!(found.missing.is_empty() && found.extra.is_empty() && !found.is_empty());

    let mut open = ObjectEdit::open(&w, 7).unwrap();
    let ObjectForm::Display(form) = &mut open.form else { panic!("a display") };
    form.shown = Shown::Text("Bakery".into());
    assert_eq!(open.changes().unwrap(), "Text    Market  →  Bakery");
    w.edit(OBJECT_EDIT, |w| open.save(w, None, None)).unwrap();
    let found = compare(&w, bounds, &old, Pos::ZERO).unwrap();
    assert_eq!((found.missing.as_slice(), found.extra.as_slice()), (&[7][..], &[7][..]));
}
/// The example was furnished with the panel of the first Strata.
#[test]
fn the_same_as_the_first_strata_made() {
    let old = load_bytes(include_bytes!("../../core/tests/data/Furnished Shop.strata")).unwrap();
    let ours = furnished();
    let bay = Area::sized(Pos::ZERO, at(5, 4, 6));
    for corner in [at(1, 61, 2), at(10, 61, 2)] {
        let mut theirs = World::default();
        let copied = Pattern::copy(&old, bay.moved(corner), false).unwrap();
        copied.stamp(&mut theirs, Pos::ZERO, Stamp { include_parts: false, ..Stamp::default() }).unwrap();
        assert_eq!(theirs.entities.len(), 4);
        // It wrote slot numbers wider than Minecraft does.
        let chest = at(3, 1, 3);
        let mut tile = Tag::clone(theirs.tile(chest).unwrap());
        tile.get_mut("Items").unwrap().items_mut().unwrap()[0].set("Slot", 8i8);
        theirs.put_with(chest, theirs.get(chest), Some(Arc::new(tile))).unwrap();
        assert_eq!(compare(&ours, bay, &theirs, Pos::ZERO).unwrap(), Differences::default());
    }
    // Opening and writing any of it without a change gives back exactly what was stored.
    for tile in old.chunks.values().flat_map(|c| c.tiles.values()) {
        assert_eq!(BlockForm::from_tag(tile).unwrap().write(tile).unwrap(), **tile);
    }
    for object in old.entities.iter() {
        assert_eq!(ObjectForm::from_tag(object).unwrap().write(object).unwrap(), *object);
    }
}
#[test]
fn a_file_at_another_place() {
    let w = furnished();
    let bay = Area::new(at(10, 0, 0), at(14, 3, 5));
    let mut site = World::default();
    let by = at(100, -40, 7);
    Pattern::copy(&w, bay, true).unwrap().stamp(&mut site, bay.lo + by, Stamp::default()).unwrap();
    assert!(compare(&w, bay, &site, -by).unwrap().is_empty(), "new identities do not matter");
    let wrong = compare(&w, bay, &site, -by + Pos::X).unwrap();
    assert_eq!((wrong.blocks.len(), wrong.missing.len(), wrong.extra.len()), (6, 4, 4));
}
#[test]
fn objects_that_only_a_project_can_hold() {
    let mut w = furnished();
    let mut frame = create(Kind::ItemFrame, at(3, 1, 3), DIRS[4], Id::AIR);
    frame.remove("Pos");
    w.entities_mut().push(frame);
    let area = delivery_bounds(&w);
    let refused = |w: &World| {
        let errors = [Format::Axiom, Format::Litematica].map(|f| export_bytes(w, f, area, None).unwrap_err());
        assert_eq!(errors[0], errors[1]);
        errors[0].to_string()
    };
    let kept = |w: &World| load_bytes(&project_bytes(w).unwrap()).unwrap().entities == w.entities;
    assert_eq!(refused(&w), "An entity lacks a precise position. Save as .strata to retain its data.");
    assert!(kept(&w));
    w.entities_mut()[8] = Tag::map([("id", "minecraft:pig".into())]);
    assert_eq!(
        refused(&w),
        "An entity has no usable position. Save as .strata to keep the original object data."
    );
    assert!(kept(&w));
    // The old lower-case key gets its present name in both files.
    let mut old = create(Kind::ArmorStand, at(1, 1, 3), UP, Id::AIR);
    let position = old.remove("Pos").unwrap();
    old.set("pos", position.clone());
    w.entities_mut()[8] = old;
    let area = delivery_bounds(&w);
    for format in [Format::Axiom, Format::Litematica] {
        let back = load_bytes(&export_bytes(&w, format, area, None).unwrap()).unwrap();
        assert_eq!(back.entities[8].get("Pos"), Some(&position));
        assert!(compare(&w, area, &back, Pos::ZERO).unwrap().is_empty());
    }
}

/// A formatted sign, two frames and a painting on a wall.
#[test]
fn signs_and_hangings_on_a_wall() {
    let mut w = World::default();
    for x in 0..3 {
        w.put(at(x, 0, 0), block("stone")).unwrap();
        w.put(at(x, 1, 0), block("stone")).unwrap();
    }
    w.put(at(0, 2, 0), block("oak_sign")).unwrap();
    w.put(at(1, 2, 0), block("oak_sign")).unwrap();
    let first = at(0, 2, 0);
    let mut open = BlockEdit::open(&w, None, first).unwrap();
    let BlockForm::Sign(form) = &mut open.form else { panic!("a sign") };
    form.front.lines[0] =
        SignLine { text: "Market".into(), bold: true, ink: Some("gold".into()), ..SignLine::default() };
    let changes = open.changes().unwrap();
    assert!(changes.contains("Front text") && changes.contains("Market") && changes.contains("gold"));
    assert_eq!(changes.lines().count(), 1, "blank lines are not listed: {changes}");
    w.edit(BLOCK_EDIT, |w| open.save(w, None)).unwrap();
    edit_block(&mut w, at(1, 2, 0), |form| {
        let BlockForm::Sign(form) = form else { panic!("a sign") };
        form.front.lines[0].text = "Bakery".into();
    });
    for (x, kind) in [(0, Kind::ItemFrame), (1, Kind::GlowItemFrame), (2, Kind::Painting)] {
        add_object(&mut w, kind, at(x, 1, 1), |form| match form {
            ObjectForm::Frame(form) => form.item = "apple".into(),
            ObjectForm::Painting(form) => form.variant = "kebab".into(),
            _ => panic!("something that hangs"),
        });
        assert_eq!(entity_support(w.entities.last().unwrap()), Some(at(x, 1, 0)));
    }
    let line = &w.tile(first).unwrap().get("front_text").unwrap().list_of("messages")[0];
    assert_eq!((line.int("bold", 0), line.text("text"), line.text("color")), (1, "Market", "gold"));
    for back in pass_through(&w, "decor") {
        assert_eq!(back.entities.len(), 3);
        assert_eq!(&back.tile(first).unwrap().get("front_text").unwrap().list_of("messages")[0], line);
    }
}

/// The surveyed shell of a shop, with nothing built in it yet.
#[test]
fn a_stand_in_the_empty_shop() {
    let mut w = load_bytes(include_bytes!("data/shop.strata")).unwrap();
    let site = survey(&w).unwrap().unwrap();
    assert_eq!((w.count, site.terrain.count), (0, 404));
    let all = site.terrain.bounds();
    w.selection = Some(Area::at(at(2, 60, 2)));
    let opening = Opening::new(&w, Some(&site), all, None, Pos::ZERO);
    assert_eq!((opening.page, opening.object), (Page::Furniture, Choice::Add(Kind::ArmorStand)));
    assert_eq!(opening.at, at(2, 61, 2), "on top of the surveyed floor");
    let mut open = ObjectEdit::new(Kind::ArmorStand, opening.at, opening.normal, Id::AIR).unwrap();
    let ObjectForm::Stand(form) = &mut open.form else { panic!("a stand") };
    form.pose[2][0] = -45.0;
    let spot = open.spot(&w, Some(&site), None).unwrap();
    assert_eq!((spot.support, spot.footprint.size(), spot.problem), (Some(at(2, 60, 2)), at(1, 2, 1), None));
    w.edit(OBJECT_EDIT, |w| open.save(w, Some(&site), None)).unwrap();
    assert_eq!(w.entities.len(), 1);
    assert_eq!(w.entities[0].get("Pose").unwrap().list_of("LeftArm")[0], Tag::Float(-45.0));

    // From above with the roof clipped away, a drag of one block to the east.
    let mut cells = Footprints::default();
    cells.refresh(&w);
    let (eye, middle) = (DVec3::new(2.5, 71.5, 2.5), DVec3::new(2.5, 61.5, 2.5));
    let ray = |to: DVec3| (eye, (to - eye).normalize());
    assert_eq!(cells.pick(eye, DVec3::NEG_Y, Some(62), Some(at(2, 60, 2))), Some(0));
    let by = drag_along_floor(middle, ray(middle), ray(middle + DVec3::X), DVec3::ZERO);
    let east = moved(&w.entities[0], by).unwrap();
    let there = furniture::spot(&w, Some(&site), &east, Some(0), Some(62));
    assert_eq!((there.footprint.lo, there.problem), (at(3, 61, 2), None));
    w.edit(OBJECT_MOVE, |w| replace_object(w, 0, east)).unwrap();
    assert_eq!(entity_cell(&w.entities[0]), Some(at(3, 61, 2)));
    assert_eq!(w.undo().as_deref(), Some("Move furnishing"));
    assert_eq!(entity_cell(&w.entities[0]), Some(at(2, 61, 2)));
}
/// A design over a surveyed floor with a chest of its own.
#[test]
fn working_in_a_survey() {
    let mut site = Survey::default();
    for p in Area::new(at(0, 60, 0), at(4, 60, 4)).cells() {
        site.terrain.put(p, block("spruce_planks")).unwrap();
    }
    let chest = at(4, 61, 4);
    let four = Tag::map([("id", "minecraft:diamond".into()), ("count", 4.into()), ("Slot", 0.into())]);
    let tile = Tag::map([
        ("id", "minecraft:chest".into()),
        ("Items", Tag::list(vec![four])),
        ("mod:owner", "guild".into()),
    ]);
    site.terrain.put_with(chest, block("chest[facing=west]"), Some(Arc::new(tile.clone()))).unwrap();
    let mut w = World::default();
    let all = site.terrain.bounds();
    // Editing a surveyed block brings it into the design with everything it had.
    assert_eq!(editable_blocks(&w, Some(&site), all).unwrap(), [chest]);
    let mut open = BlockEdit::open(&w, Some(&site), chest).unwrap();
    let BlockForm::Storage(form) = &mut open.form else { panic!("a chest") };
    form.slots[0].count = 8;
    assert_eq!(open.changes().unwrap(), "Slot 0 · count    4  →  8");
    assert!(w.edit(BLOCK_EDIT, |w| open.save(w, Some(&site))).unwrap());
    assert_eq!(w.get(chest), block("chest[facing=west]"));
    let mut expected = tile;
    expected.get_mut("Items").unwrap().items_mut().unwrap()[0].set("count", 8);
    assert_eq!(**w.tile(chest).unwrap(), expected);

    site.protected.push(Area::at(at(1, 61, 1)));
    let blocked = ObjectEdit::new(Kind::TextDisplay, at(1, 61, 1), UP, Id::AIR).unwrap();
    let problem =
        furniture::spot(&w, Some(&site), &create(Kind::TextDisplay, at(1, 61, 1), UP, Id::AIR), None, None);
    assert_eq!(problem.problem.as_deref(), Some("Protected cell at 1, 61, 1"));
    assert!(blocked.spot(&w, Some(&site), None).is_err(), "a display without text is not complete yet");
    // A cleared cell of the survey counts as empty.
    w.intent.mark(Area::at(at(2, 60, 0)), true, "").unwrap();
    let stand = create(Kind::ArmorStand, at(2, 61, 0), UP, Id::AIR);
    let problem = furniture::spot(&w, Some(&site), &stand, None, None).problem;
    assert_eq!(problem.as_deref(), Some("Missing support at 2, 60, 0"));
}
