//! Frames, paintings, armor stands and displays: forms, placement, moving and picking.

use glam::DVec3;
use strata_core::objects::{
    entity_cell, entity_footprint, entity_normal, entity_position, entity_support, painting_size,
};
use strata_core::{Area, DIRS, Id, Pos, Tag, World, block};
use strata_details::furniture::{
    self, DisplayForm, Faces, Footprints, FrameForm, Kind, LIMBS, ObjectForm, PAINTINGS, PaintingForm, Shown,
    StandForm, create, drag_along_floor, moved, snap, spot, turned,
};
use strata_details::inspect::{
    Choice, OBJECT_EDIT, ObjectEdit, Opening, Page, Target, object_label, remove_object, replace_object,
};

fn floats(values: &[f32]) -> Tag {
    Tag::list(values.iter().map(|v| Tag::Float(*v)).collect())
}
fn doubles(values: [f64; 3]) -> Tag {
    Tag::list(values.map(Tag::Double).to_vec())
}
fn refused<T: std::fmt::Debug>(result: strata_core::Result<T>) -> String {
    result.unwrap_err().to_string()
}
fn room() -> World {
    let mut w = World::default();
    for x in 0..5 {
        for z in 0..5 {
            w.put(Pos::new(x, 0, z), block("stone")).unwrap();
        }
        w.put(Pos::new(x, 1, 0), block("stone")).unwrap();
        w.put(Pos::new(x, 2, 0), block("stone")).unwrap();
    }
    w
}
const CELL: Pos = Pos::new(2, 1, 2);
const UP: Pos = DIRS[2];

/// With a text of more than 65,535 bytes in it, nobody could save the project.
#[test]
fn a_text_that_no_file_can_hold() {
    let mut w = room();
    let mut edit = ObjectEdit::new(Kind::TextDisplay, CELL, UP, block("stone")).unwrap();
    let ObjectForm::Display(form) = &mut edit.form else { panic!("a display") };
    form.shown = Shown::Text("東".repeat(22_000));
    let text = refused(w.edit(OBJECT_EDIT, |w| edit.save(w, None, None)));
    assert_eq!((text.as_str(), w.entities.len()), ("A text is too long to be saved. Shorten it.", 0));
}
#[test]
fn new_objects() {
    let mut ids = std::collections::BTreeSet::new();
    for what in Kind::ALL {
        let tag = create(what, CELL, UP, block("oak_planks"));
        assert_eq!(tag.text("id"), format!("minecraft:{}", what.name()));
        let Some(Tag::Ints(uuid)) = tag.get("UUID") else { panic!("four numbers") };
        assert_eq!((uuid.len(), uuid[1] >> 12 & 15, uuid[2] as u32 >> 30), (4, 4, 2));
        assert!(ids.insert(uuid.clone()));
        assert_eq!(entity_cell(&tag), Some(CELL));
        assert_eq!(Kind::of(&tag), Some(what));
        assert_eq!(ObjectForm::from_tag(&tag).unwrap().write(&tag).unwrap_or(tag.clone()), tag);
        assert_eq!(object_label(&tag), format!("{}    ·    2  1  2", strata_core::spoken(&what.label())));
        assert_eq!(what.hangs(), entity_support(&tag).is_some_and(|s| s == CELL - DIRS[4]));
    }
    let stand = create(Kind::ArmorStand, CELL, UP, Id::AIR);
    assert_eq!(entity_position(&stand), Some(DVec3::new(2.5, 1.0, 2.5)));
    assert_eq!(stand.get("ShowArms"), Some(&Tag::Byte(1)));
}
#[test]
fn stands() {
    let mut old = create(Kind::ArmorStand, CELL, UP, Id::AIR);
    old.set("Pos", doubles([2.123456789, 1.0, 2.5]))
        .set("CustomName", "Guard")
        .set("Rotation", floats(&[405.5, 12.0]));
    let mut form = StandForm::from_tag(&old).unwrap();
    assert_eq!(form.placement.yaw, 45.5);
    assert_eq!(form.pose, LIMBS.map(|(_, rest)| rest), "limbs rest where the game has them");
    form.placement.position.x = 2.1235; // What a field with four decimals gives back.
    form.head = "iron_helmet".into();
    form.pose[2][0] = -45.0;
    form.small = true;
    let new = form.write(&old).unwrap();
    assert_eq!(new.get("Pos"), old.get("Pos"), "stored precision survives");
    assert_eq!(new.get("Rotation"), old.get("Rotation"));
    assert_eq!(new.get("Pose"), Some(&Tag::map([("LeftArm", floats(&[-45.0, 0.0, -10.0]))])));
    let helmet = Tag::map([("id", "minecraft:iron_helmet".into()), ("count", 1.into())]);
    assert_eq!(new.get("equipment"), Some(&Tag::map([("head", helmet)])));
    assert_eq!((new.int("Small", 0), new.int("NoBasePlate", 1), new.text("CustomName")), (1, 0, "Guard"));

    // Custom data of the same item and the other slots stay.
    let mut worn = new.clone();
    let mut equipment = new.get("equipment").unwrap().clone();
    equipment.set("chest", Tag::map([("id", "mod:cape".into())]));
    let mut cap = equipment.get("head").unwrap().clone();
    cap.set("components", Tag::map([("minecraft:custom_name", "Cap".into())]));
    equipment.set("head", cap);
    worn.set("equipment", equipment.clone());
    let mut form = StandForm::from_tag(&worn).unwrap();
    form.placement.yaw = 90.0;
    let new = form.write(&worn).unwrap();
    assert_eq!(new.get("equipment"), Some(&equipment));
    assert_eq!(new.get("Rotation"), Some(&floats(&[90.0, 12.0])), "pitch stays");
    form.head = String::new();
    let new = form.write(&worn).unwrap();
    assert!(!new.get("equipment").unwrap().has("head") && new.get("equipment").unwrap().has("chest"));
    form.hand = "aple".into();
    assert_eq!(refused(form.write(&worn)), "Choose an item from the list. Unknown item minecraft:aple.");
    form.hand = String::new();
    form.placement.position.x = f64::NAN;
    assert_eq!(refused(form.write(&worn)), "The object is outside the project.");

    let linked = "This entity is linked to other objects. Edit the whole group with selection tools.";
    let place = "This object has an unsupported position or rotation format.";
    let slots = "This stand uses legacy equipment slots. Its contents are protected.";
    let pose = "This imported pose has an unknown format.";
    for (key, value, reason) in [
        ("Passengers", Tag::list(vec![]), linked),
        ("Leash", Tag::default(), linked),
        ("leash", Tag::default(), linked),
        ("Rotation", floats(&[1.0]), place),
        ("Rotation", Tag::list(vec![Tag::Double(1.0); 2]), place),
        ("Pos", floats(&[1.0, 2.0, 3.0]), place),
        ("pos", doubles([0.0; 3]), place),
        ("ArmorItems", Tag::list(vec![]), slots),
        ("HandItems", Tag::list(vec![]), slots),
        ("Pose", Tag::map([("Head", floats(&[1.0]))]), pose),
        ("Pose", Tag::map([("Head", floats(&[1.0, f32::NAN, 0.0]))]), pose),
        ("Pose", Tag::Int(1), pose),
    ] {
        let mut odd = old.clone();
        odd.set(key, value);
        assert_eq!(refused(ObjectForm::from_tag(&odd)), reason, "{key}");
    }
    let mut bare = old.clone();
    bare.remove("Rotation");
    let form = ObjectForm::from_tag(&bare).unwrap();
    assert_eq!(form.write(&bare).unwrap().get("Rotation"), Some(&floats(&[0.0, 0.0])));
}
#[test]
fn hangings() {
    for (i, faces) in Faces::ALL.into_iter().enumerate() {
        let frame = create(Kind::ItemFrame, CELL, faces.normal(), Id::AIR);
        let mut form = FrameForm::from_tag(&frame).unwrap();
        assert_eq!((form.cell, form.faces, form.item.as_str(), form.turn), (CELL, faces, "", 0));
        assert_eq!(entity_normal(&frame), faces.normal());
        assert_eq!(entity_support(&frame), Some(CELL - faces.normal()));
        assert_eq!(frame.get("Facing"), Some(&Tag::Byte([3, 4, 2, 5][i])));
        assert_eq!(frame.get("Rotation"), Some(&floats(&[90.0 * i as f32, 0.0])));
        let offset = entity_position(&frame).unwrap() - CELL.as_dvec3() - 0.5;
        assert_eq!(offset, -0.46875 * faces.normal().as_dvec3());

        form.item = "apple".into();
        form.turn = 3;
        form.faces = Faces::East;
        form.cell = CELL + Pos::X;
        let new = form.write(&frame).unwrap();
        assert_eq!(new.get("Item"), Some(&Tag::map([("id", "minecraft:apple".into()), ("count", 1.into())])));
        assert_eq!((new.get("ItemRotation"), new.int("Facing", 0)), (Some(&Tag::Byte(3)), 5));
        assert_eq!(FrameForm::from_tag(&new).unwrap(), form);
        form.item = String::new();
        assert!(!form.write(&new).unwrap().has("Item"));

        let art = create(Kind::Painting, CELL, faces.normal(), Id::AIR);
        let mut form = PaintingForm::from_tag(&art).unwrap();
        assert_eq!(
            (form.variant.as_str(), form.faces, art.get("facing")),
            ("alban", faces, Some(&Tag::Byte(i as i8)))
        );
        form.variant = "kebab".into();
        assert_eq!(form.write(&art).unwrap().text("variant"), "minecraft:kebab");
        form.variant = "match".into();
        assert_eq!(refused(form.write(&art)), "Choose a painting from the list.");
    }
    assert!(PAINTINGS.iter().all(|v| painting_size(v) == (1, 1)));
    // An old frame with separate numbers is stored the new way once it is edited.
    let mut old = create(Kind::GlowItemFrame, CELL, DIRS[4], Id::AIR);
    old.remove("block_pos");
    old.set("TileX", 2).set("TileY", 1).set("TileZ", 2);
    let new = FrameForm::from_tag(&old).unwrap().write(&old).unwrap();
    assert!(!new.has("TileX") && new.get("block_pos") == Some(&Tag::Ints(vec![2, 1, 2])));

    let imported = "Use a selection to move this imported hanging. Its variant and data are protected.";
    let mut large = create(Kind::Painting, CELL, DIRS[4], Id::AIR);
    large.set("variant", "minecraft:match");
    assert_eq!(refused(ObjectForm::from_tag(&large)), imported);
    large.set("variant", "mod:portrait");
    assert_eq!(refused(ObjectForm::from_tag(&large)), imported);
    let mut floor = create(Kind::ItemFrame, CELL, DIRS[4], Id::AIR);
    floor.set("Facing", 1i8);
    assert_eq!(
        refused(ObjectForm::from_tag(&floor)),
        "Use selection tools to move a floor or ceiling frame."
    );
}
/// What other programs store. The cell is a list and the facing north.
#[test]
fn imported_hangings() {
    let cell = Pos::splat(15);
    for name in ["item_frame", "glow_item_frame", "painting"] {
        let facing = if name == "painting" { "facing" } else { "Facing" };
        let object = Tag::map([
            ("id", format!("minecraft:{name}").into()),
            (facing, Tag::Byte(2)),
            ("block_pos", Tag::list(vec![15.into(); 3])),
            ("variant", "minecraft:match".into()),
        ]);
        assert_eq!((entity_cell(&object), entity_support(&object)), (Some(cell), Some(cell + Pos::Z)));
        let cells = entity_footprint(&object);
        if name == "painting" {
            assert_eq!(cells, Area::new(cell - Pos::X, cell + Pos::Y));
        } else {
            assert_eq!(cells, Area::at(cell));
        }
        // Without an exact position there is nothing a form could write back.
        let reason = "This object has an unsupported position or rotation format.";
        assert_eq!(refused(ObjectForm::from_tag(&object)), reason);
    }
}
#[test]
fn displays() {
    // Not yet valid: the text has to come first.
    let text = create(Kind::TextDisplay, CELL, UP, Id::AIR);
    let mut form = DisplayForm::from_tag(&text).unwrap();
    assert_eq!(form.shown, Shown::Text(String::new()));
    assert_eq!(refused(form.write(&text)), "Enter display text.");
    form.shown = Shown::Text("Market\nopen".into());
    let mut placed = form.write(&text).unwrap();
    assert_eq!((placed.text("text"), furniture::caption(&placed)), ("Market\nopen", "Market\nopen".into()));
    placed.set("text", Tag::map([("text", "Rich".into())]));
    assert_eq!(refused(ObjectForm::from_tag(&placed)), "Formatted display text is protected.");

    let item = create(Kind::ItemDisplay, CELL, UP, Id::AIR);
    assert_eq!(item.text("item_display"), "fixed");
    let mut form = DisplayForm::from_tag(&item).unwrap();
    assert_eq!(refused(form.write(&item)), "Choose an item.");
    form.shown = Shown::Item("golden_apple".into());
    form.scale = Some(2.0);
    let new = form.write(&item).unwrap();
    assert_eq!(furniture::caption(&new), "golden apple");
    let part = |t: &Tag, key: &str| t.get("transformation").unwrap().get(key).unwrap().clone();
    assert_eq!(part(&new, "scale"), floats(&[2.0; 3]));
    assert_eq!(part(&new, "translation"), floats(&[0.0, 1.0, 0.0]));
    assert_eq!(part(&new, "left_rotation"), floats(&[0.0, 0.0, 0.0, 1.0]));

    let shelf = create(Kind::BlockDisplay, CELL, UP, block("oak_stairs[facing=east]"));
    let mut form = DisplayForm::from_tag(&shelf).unwrap();
    let Shown::Block(name) = &form.shown else { panic!("a block") };
    assert_eq!(name, "oak_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]");
    assert_eq!(form.write(&shelf).unwrap(), shelf);
    let mut choose = |name: &str| {
        form.shown = Shown::Block(name.into());
        form.write(&shelf)
    };
    let stairs = choose("oak_stairs[facing=west]").unwrap();
    let state = stairs.get("block_state").unwrap();
    assert_eq!(
        (state.text("Name"), state.get("Properties").unwrap().fields().unwrap().len()),
        ("minecraft:oak_stairs", 4)
    );
    assert_eq!(state.get("Properties").unwrap().text("facing"), "west");
    assert!(!choose("stone").unwrap().get("block_state").unwrap().has("Properties"));
    assert_eq!(refused(choose("")), "Choose a vanilla block.");
    assert_eq!(refused(choose("mod:shelf")), "Choose a vanilla block.");
    assert_eq!(refused(choose("air")), "Choose a visible block.");
    assert_eq!(refused(choose("stone[lit=true]")), "Unknown property lit");
    assert_eq!(refused(choose("oak_stairs[facing=up]")), "Invalid value for facing = up");
    assert!(choose("oak_stairs[facing").is_err());

    // Java 26.3 changed how it stores the block. A display from there keeps its layout.
    let mut newer = shelf.clone();
    newer.set("block_state", "minecraft:bookshelf");
    assert_eq!(furniture::caption(&newer), "bookshelf");
    let mut form = DisplayForm::from_tag(&newer).unwrap();
    assert_eq!(
        (&form.shown, form.write(&newer).unwrap()),
        (&Shown::Block("bookshelf".into()), newer.clone())
    );
    form.shown = Shown::Block("oak_slab[type=top]".into());
    let new = form.write(&newer).unwrap();
    let state = new.get("block_state").unwrap();
    assert_eq!(
        (state.text("id"), state.get("properties").unwrap().text("type")),
        ("minecraft:oak_slab", "top")
    );
    let read = DisplayForm::from_tag(&new).unwrap().shown;
    assert_eq!(read, Shown::Block("oak_slab[type=top,waterlogged=false]".into()));

    // A chosen offset stays when the scale changes. A matrix is not touched at all.
    let mut custom = shelf.clone();
    let mut t = shelf.get("transformation").unwrap().clone();
    t.set("translation", floats(&[0.0, 1.0, 0.0]));
    custom.set("transformation", t.clone());
    let mut form = DisplayForm::from_tag(&custom).unwrap();
    form.scale = Some(0.5);
    let new = form.write(&custom).unwrap();
    assert_eq!(
        (part(&new, "translation"), part(&new, "scale")),
        (floats(&[0.0, 1.0, 0.0]), floats(&[0.5; 3]))
    );
    let form = DisplayForm { scale: Some(0.5), ..DisplayForm::from_tag(&shelf).unwrap() };
    assert_eq!(part(&form.write(&shelf).unwrap(), "translation"), floats(&[-0.25, 0.0, -0.25]));
    for other in [floats(&[1.0, 2.0, 1.0]), Tag::Int(1)] {
        t.set("scale", other);
        custom.set("transformation", t.clone());
        let mut form = DisplayForm::from_tag(&custom).unwrap();
        assert_eq!(form.scale, None);
        form.scale = Some(3.0);
        assert_eq!(form.write(&custom).unwrap(), custom);
    }
    custom.set("transformation", floats(&[0.0; 16]));
    assert_eq!(DisplayForm::from_tag(&custom).unwrap().scale, None);
}

#[test]
fn where_objects_fit() {
    let mut w = room();
    let problem = |w: &World, object: &Tag, clip| spot(w, None, object, None, clip).problem;
    let stand = |at| create(Kind::ArmorStand, at, UP, Id::AIR);
    let good = spot(&w, None, &stand(CELL), None, None);
    assert_eq!(good.problem, None);
    assert_eq!((good.footprint.size(), good.support), (Pos::new(1, 2, 1), Some(CELL - Pos::Y)));
    let says =
        |w: &World, object: &Tag, text: &str| assert_eq!(problem(w, object, None).as_deref(), Some(text));
    says(&w, &stand(CELL + Pos::Y), "Missing support at 2, 1, 2");
    says(&w, &stand(Pos::new(2, 0, 2)), "Occupied cell at 2, 0, 2");
    assert_eq!(problem(&w, &stand(CELL), Some(1)).as_deref(), Some("Raise Clip Y to show the full object."));
    assert_eq!(problem(&w, &stand(CELL), Some(2)), None);
    w.put(CELL + Pos::Y, block("glass")).unwrap();
    says(&w, &stand(CELL), "Occupied cell at 2, 2, 2");
    // Only solid ground matters to stands and hangings, not to displays.
    let display = |at| create(Kind::TextDisplay, at, UP, Id::AIR);
    assert_eq!(problem(&w, &display(Pos::new(2, 0, 2)), None), None);
    says(&w, &Tag::map([("id", "minecraft:armor_stand".into())]), "Move the object inside the project.");
    let far = Pos::new(0, 40_000_000, 0);
    says(&w, &display(far), "Move the object inside the project.");

    // A painting over a hole in the wall names the first cell without a wall behind it.
    let mut art = create(Kind::Painting, Pos::new(1, 1, 1), DIRS[4], Id::AIR);
    art.set("variant", "minecraft:match");
    assert_eq!(problem(&w, &art, None), None);
    assert_eq!(entity_footprint(&art).volume(), 4.0);
    w.put(Pos::new(1, 1, 0), Id::AIR).unwrap();
    w.put(Pos::new(1, 2, 0), Id::AIR).unwrap();
    says(&w, &art, "Missing support at 1, 1, 0");
}
#[test]
fn one_hanging_object_for_each_piece_of_wall() {
    let mut w = room();
    let mut art = create(Kind::Painting, Pos::new(1, 1, 1), DIRS[4], Id::AIR);
    art.set("variant", "minecraft:match");
    w.entities_mut().push(art.clone());
    let problem = |w: &World, object: &Tag, own| spot(w, None, object, own, None).problem;
    assert_eq!(problem(&w, &art, Some(0)), None, "an object is not in its own way");
    let taken = "Already taken by the painting at 2, 2, 1";
    let frame = |at, normal| create(Kind::ItemFrame, at, normal, Id::AIR);
    assert_eq!(problem(&w, &frame(Pos::new(2, 2, 1), DIRS[4]), None).as_deref(), Some(taken));
    assert_eq!(problem(&w, &frame(Pos::new(3, 2, 1), DIRS[4]), None), None);
    // The other wall of a corner is free, and so is the floor in front.
    w.put(Pos::new(3, 1, 1), block("stone")).unwrap();
    assert_eq!(problem(&w, &frame(Pos::new(2, 1, 1), DIRS[1]), None), None);
    assert_eq!(problem(&w, &create(Kind::ArmorStand, Pos::new(2, 1, 1), UP, Id::AIR), None), None);
    let new = ObjectEdit::new(Kind::GlowItemFrame, Pos::new(1, 1, 1), DIRS[4], Id::AIR).unwrap();
    let refusal = refused(w.edit(OBJECT_EDIT, |w| new.save(w, None, None)));
    assert_eq!((refusal.as_str(), w.entities.len()), ("Already taken by the painting at 1, 1, 1", 1));
}
#[test]
fn moving_and_turning() {
    let mut stand = create(Kind::ArmorStand, CELL, UP, Id::AIR);
    stand.set("Pos", doubles([2.25, 1.0, 2.75])).set("Rotation", floats(&[45.0, 0.0]));
    let next = moved(&stand, Pos::new(3, 0, -1)).unwrap();
    assert_eq!(entity_position(&next), Some(DVec3::new(5.25, 1.0, 1.75)));
    assert_eq!(refused(moved(&stand, Pos::new(0, 30_000_000, 0))), "Move the object inside the project.");
    let around = (0..4).fold(stand.clone(), |object, i| {
        let next = turned(&object).unwrap();
        assert_eq!(next.get("Pos"), stand.get("Pos"), "turns on the spot");
        let yaw = StandForm::from_tag(&next).unwrap().placement.yaw;
        assert_eq!(yaw, [135.0, -135.0, -45.0, 45.0][i]);
        next
    });
    assert_eq!(StandForm::from_tag(&around).unwrap(), StandForm::from_tag(&stand).unwrap());
    let frame = create(Kind::ItemFrame, CELL, DIRS[4], Id::AIR);
    let next = turned(&frame).unwrap();
    let form = FrameForm::from_tag(&next).unwrap();
    assert_eq!((form.cell, form.faces, next.int("Facing", 0)), (CELL, Faces::West, 4));
    assert_eq!(entity_position(&next).unwrap(), DVec3::new(2.96875, 1.5, 2.5));
    let mut tied = stand.clone();
    tied.set("Leash", Tag::default());
    assert!(refused(turned(&tied)).contains("external reference Leash"));

    assert_eq!(
        (snap(1.13, 0.25), snap(-0.2, 0.25), snap(100.0, 45.0), snap(1.13, 0.0)),
        (1.25, -0.25, 90.0, 1.13)
    );

    // Looking down from ten blocks, one block to the east on the floor.
    let eye = DVec3::new(2.5, 11.5, 2.5);
    let pivot = DVec3::new(2.5, 1.5, 2.5);
    let ray = |to: DVec3| (eye, (to - eye).normalize());
    let by = |now, across| drag_along_floor(pivot, ray(pivot), now, across);
    assert_eq!(by(ray(pivot + DVec3::new(1.1, 0.0, -1.9)), DVec3::ZERO), Pos::new(1, 0, -2));
    // A view along the floor uses the movement on screen, and so does one that passes the horizon.
    let level = (eye, DVec3::new(1.0, 0.01, 0.0).normalize());
    assert_eq!(by(level, DVec3::new(0.0, 0.7, 3.2)), Pos::new(0, 0, 3));
    assert_eq!(by((eye, DVec3::Y), DVec3::X), Pos::X);
}
#[test]
fn picking() {
    let mut w = room();
    w.entities_mut().push(create(Kind::ArmorStand, CELL, UP, Id::AIR));
    w.entities_mut().push(create(Kind::TextDisplay, CELL, UP, Id::AIR));
    w.entities_mut().push(create(Kind::TextDisplay, CELL + Pos::new(0, 3, 0), UP, Id::AIR));
    w.entities_mut().push(Tag::map([("id", "minecraft:pig".into())]));
    let mut cells = Footprints::default();
    cells.refresh(&w);
    assert_eq!(cells.areas().len(), 4);
    let eye = DVec3::new(2.5, 11.5, 2.5);
    let pick = |c: &Footprints, dir, clip, block| c.pick(eye, dir, clip, block);
    assert_eq!(pick(&cells, DVec3::NEG_Y, None, None), Some(2));
    assert_eq!(pick(&cells, DVec3::NEG_Y, Some(3), None), Some(0), "the lowest index of two equal ones");
    assert_eq!(pick(&cells, DVec3::Y, None, None), None);
    // Flush with a block still counts, behind one does not.
    let front = DVec3::new(2.5, 1.5, 9.5);
    assert_eq!(cells.pick(front, DVec3::NEG_Z, None, Some(CELL)), Some(0));
    assert_eq!(cells.pick(front, DVec3::NEG_Z, None, Some(CELL + Pos::Z)), None);
    w.edit(OBJECT_EDIT, |w| {
        remove_object(w, 2);
        Ok(())
    })
    .unwrap();
    cells.refresh(&w);
    assert_eq!(pick(&cells, DVec3::NEG_Y, None, None), Some(0));
}
#[test]
fn editing_objects() {
    let mut w = room();
    let mut open = ObjectEdit::new(Kind::ArmorStand, CELL, UP, Id::AIR).unwrap();
    assert_eq!(open.spot(&w, None, None).unwrap().problem, None);
    assert!(w.edit(OBJECT_EDIT, |w| open.save(w, None, None)).unwrap());
    assert_eq!(w.entities.len(), 1);
    // Unchanged: no write, so no undo step.
    open = ObjectEdit::open(&w, 0).unwrap();
    assert!(!w.edit(OBJECT_EDIT, |w| open.save(w, None, None)).unwrap());
    let ObjectForm::Stand(form) = &mut open.form else { panic!("a stand") };
    form.pose[2][0] = -45.0;
    form.hand = "torch".into();
    assert_eq!(
        open.changes().unwrap(),
        "Pose    Empty  →  LeftArm=[-45, 0, -10]\nEquipment    Empty  →  mainhand=count=1  id=minecraft:torch"
    );
    let ObjectForm::Stand(form) = &mut open.form else { panic!("a stand") };
    form.placement.position.y = 3.0;
    let blocked = open.clone();
    assert_eq!(refused(w.edit(OBJECT_EDIT, |w| blocked.save(w, None, None))), "Missing support at 2, 2, 2");
    let ObjectForm::Stand(form) = &mut open.form else { panic!("a stand") };
    form.placement.position.y = 1.0;
    let clipped = open.spot(&w, None, Some(0)).unwrap().problem;
    assert_eq!(clipped.as_deref(), Some("Raise Clip Y to show the full object."));
    assert!(w.edit(OBJECT_EDIT, |w| open.save(w, None, None)).unwrap());
    assert_eq!(w.entities.len(), 1);
    assert!(refused(open.save(&mut w, None, None)).starts_with("This object changed in the meantime."));
    let east = moved(&w.entities[0], Pos::X).unwrap();
    w.edit("Move furnishing", |w| replace_object(w, 0, east)).unwrap();
    assert_eq!(entity_cell(&w.entities[0]), Some(CELL + Pos::X));
    let open = ObjectEdit::open(&w, 0).unwrap();
    w.edit(OBJECT_EDIT, |w| open.delete(w)).unwrap();
    assert!(w.entities.is_empty());
    assert_eq!(refused(ObjectEdit::open(&w, 0)), "This object is no longer there.");
    let steps: Vec<_> = std::iter::from_fn(|| w.undo()).collect();
    assert_eq!(steps, ["Furniture", "Move furnishing", "Furniture", "Furniture"]);
    assert!(w.entities.is_empty());
}
#[test]
fn what_opens_first() {
    let mut w = room();
    let sign = Pos::new(3, 1, 3);
    w.put(sign, block("oak_sign")).unwrap();
    w.entities_mut().push(create(Kind::ItemFrame, Pos::new(1, 1, 1), DIRS[4], Id::AIR));
    w.entities_mut().push(Tag::map([("id", "minecraft:pig".into()), ("Pos", doubles([0.5, 1.0, 1.5]))]));
    let all = w.bounds();
    let open = |w: &World, target| Opening::new(w, None, all, target, Pos::ZERO);
    let nothing = open(&w, None);
    assert_eq!((nothing.page, nothing.object), (Page::Blocks, Choice::Existing(0)));
    assert_eq!((nothing.objects.as_slice(), nothing.at), (&[0][..], Pos::Y));
    let names: Vec<_> = nothing.floors.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Below furniture · Y 0 to 0", "Full visible site"]);
    // A click on the floor offers a stand on top of it, a click on a wall a cell in front.
    let hit = |cell, normal, object| Some(Target { cell, normal: Some(normal), object });
    let floor = open(&w, hit(Pos::new(2, 0, 2), UP, None));
    assert_eq!((floor.page, floor.object, floor.at), (Page::Furniture, Choice::Add(Kind::ArmorStand), CELL));
    let wall = open(&w, hit(Pos::new(3, 1, 0), DIRS[4], None));
    assert_eq!((wall.at, wall.normal), (Pos::new(3, 1, 1), DIRS[4]));
    let frame = open(&w, hit(Pos::new(1, 1, 1), DIRS[4], Some(0)));
    assert_eq!((frame.page, frame.object), (Page::Furniture, Choice::Existing(0)));
    let clicked = open(&w, hit(sign, UP, None));
    assert_eq!((clicked.page, clicked.block), (Page::Blocks, 0));
    // A selection limits both lists and the light check.
    let some = Area::at(Pos::new(2, 0, 2));
    w.selection = Some(some);
    let inside = open(&w, None);
    assert_eq!((inside.page, inside.at, inside.objects.len()), (Page::Furniture, CELL, 0));
    assert!(inside.blocks.is_err());
    assert_eq!(inside.floors, [("Selection".to_owned(), some)]);
    // What was clicked opens even when it is outside the selection.
    let clicked = open(&w, hit(Pos::new(1, 1, 1), DIRS[4], Some(0)));
    assert_eq!((clicked.object, clicked.objects.len()), (Choice::Existing(0), 1));
    assert_eq!(open(&w, hit(sign, UP, None)).page, Page::Blocks);
    // The same goes for a block among more than the list can hold.
    for p in Area::new(Pos::new(0, 5, 0), Pos::new(100, 5, 99)).cells() {
        w.put(p, block("barrel")).unwrap();
    }
    let all = w.bounds();
    let one = Opening::new(&w, None, all, hit(sign, UP, None), Pos::ZERO);
    assert_eq!((one.page, one.blocks), (Page::Blocks, Ok(vec![sign])));
    let none = Opening::new(&w, None, all, hit(Pos::new(2, 0, 2), UP, None), Pos::ZERO);
    assert_eq!(refused(none.blocks), "Select a smaller area to edit individual details.");
}
