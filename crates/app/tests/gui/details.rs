//! Signs, banners, chests, displays and lighting.

use super::{assets, floor, part, picture, robot};
use egui::{PointerButton, Rect};
use glam::DVec3;
use std::sync::Arc;
use strata::gui::{Robot, details, dialogs::client};
use strata_core::format::load_bytes;
use strata_core::objects::{entity_cell, entity_support};
use strata_core::survey::attach_survey;
use strata_core::{Area, Pos, Tag, World, block};
use strata_edit::{MINT, Outline, Tool};

const SHOP: &[u8] = include_bytes!("../../../../trials/shop.strata");
const FURNISHED: &[u8] = include_bytes!("../../../../examples/Furnished Shop.strata");

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
/// Wait for work, and for the work that its result starts.
fn settle(r: &mut Robot) {
    r.wait();
    while r.ed.workers.busy() {
        r.wait();
    }
}
fn world(fill: impl FnOnce(&mut World)) -> Robot {
    let mut w = World::default();
    fill(&mut w);
    load(w)
}
fn load(w: World) -> Robot {
    let mut r = robot();
    r.ed.load(w, None).unwrap();
    settle(&mut r);
    r
}
fn select(r: &mut Robot, p: Pos) {
    r.ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(p))));
    r.step();
}
/// The panel, as the menu opens it for what is selected.
fn furnish(r: &mut Robot, p: Pos) {
    select(r, p);
    r.run_command("furnishings");
    settle(r);
    assert!(r.ed.dialogs.has("detailPanel"));
}
/// The panel, as a click of the Detail tool opens it.
fn inspect(r: &mut Robot, object: Option<usize>, p: Pos) {
    details::inspect(&mut r.ed, object, p);
    settle(r);
    assert!(r.ed.dialogs.has("detailPanel"));
}
fn choose(r: &mut Robot, list: &str, entry: &str) {
    r.click(list);
    r.steps(2);
    r.click(entry);
    r.steps(2);
}
fn apply(r: &mut Robot) {
    settle(r);
    r.click("Apply");
    settle(r);
    assert!(!r.ed.dialogs.any(), "{:?}", r.ed.details.said);
}
/// A step down a path of names and places.
fn dig<'a>(tag: &'a Tag, path: &[&str]) -> &'a Tag {
    path.iter().fold(tag, |t, key| match key.parse::<usize>() {
        Ok(i) => &t.items()[i],
        Err(_) => t.get(key).unwrap_or_else(|| panic!("{key} in {t:?}")),
    })
}
fn outlines(r: &Robot) -> Vec<Area> {
    let marks = r.ed.marks.get("detailPanel").into_iter().flatten();
    marks.filter_map(|m| if let Outline::Cells(a) = m.outline { Some(a) } else { None }).collect()
}

/// A room from start to end, with every kind of thing in it.
#[test]
fn furnishing_a_room() {
    let mut r = world(|w| {
        for p in Area::new(Pos::ZERO, at(5, 0, 4)).cells() {
            w.put(p, block("oak_planks")).unwrap();
        }
        w.put(at(1, 1, 1), block("oak_sign")).unwrap();
        w.put(at(2, 1, 1), block("white_banner")).unwrap();
        w.put(at(3, 1, 1), block("chest")).unwrap();
    });
    let revision = |r: &Robot| r.ed.world.revision;
    let before = revision(&r);

    furnish(&mut r, at(1, 1, 1));
    r.text("West gate"); // The first line has the keys already.
    r.fill("back_text0", "Shop");
    apply(&mut r);
    let sign = r.ed.world.tile(at(1, 1, 1)).unwrap();
    assert_eq!(dig(sign, &["back_text", "messages", "0"]), &Tag::from("Shop"));
    assert_eq!(dig(sign, &["front_text", "messages", "0"]), &Tag::from("West gate"));
    assert_ne!(revision(&r), before);

    furnish(&mut r, at(2, 1, 1));
    choose(&mut r, "pattern0", "Cross");
    choose(&mut r, "dye0", "Blue");
    apply(&mut r);
    let banner = r.ed.world.tile(at(2, 1, 1)).unwrap();
    assert_eq!(dig(banner, &["patterns", "0"]).text("color"), "blue");
    assert_eq!(dig(banner, &["patterns", "0"]).text("pattern"), "minecraft:cross");

    furnish(&mut r, at(3, 1, 1));
    r.click("storage8");
    r.fill("item8", "diamond");
    r.fill("count8", "12");
    r.key("Enter"); // The number counts, and the panel is done.
    settle(&mut r);
    assert!(!r.ed.dialogs.any());
    let chest = r.ed.world.tile(at(3, 1, 1)).unwrap();
    assert_eq!(dig(chest, &["Items", "0", "count"]).as_f64(), Some(12.0));
    assert_eq!(dig(chest, &["Items", "0", "Slot"]).as_f64(), Some(8.0));

    furnish(&mut r, at(2, 1, 2));
    r.fill("headItem", "iron_helmet");
    r.fill("objectYaw", "45");
    apply(&mut r);
    furnish(&mut r, at(3, 1, 2));
    choose(&mut r, "detailObject", "Add block display");
    r.fill("displayBlock", "oak_stairs[facing=west]");
    r.fill("displayScale", "0.5");
    apply(&mut r);
    furnish(&mut r, at(4, 1, 2));
    choose(&mut r, "detailObject", "Add item display");
    r.fill("displayItem", "apple");
    apply(&mut r);
    furnish(&mut r, at(5, 1, 2));
    choose(&mut r, "detailObject", "Add text display");
    r.fill("displayText", "Market");
    apply(&mut r);

    let objects = &r.ed.world.entities;
    assert_eq!(objects.len(), 4);
    assert_eq!(dig(&objects[0], &["equipment", "head"]).text("id"), "minecraft:iron_helmet");
    assert_eq!(dig(&objects[0], &["Rotation", "0"]), &Tag::Float(45.0));
    assert_eq!(objects[3].text("text"), "Market");
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.entities.len(), 3, "each is one step");
    r.key("Ctrl+Y");
    assert_eq!(r.ed.world.entities.len(), 4);
}

/// Nothing changes the project unless something was changed in the panel.
#[test]
fn looking_changes_nothing() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let revision = r.ed.world.revision;
    let steps = r.enabled("undo");
    inspect(&mut r, None, at(4, 62, 5));
    apply(&mut r);
    inspect(&mut r, Some(0), at(3, 62, 4));
    r.click("Block details");
    settle(&mut r);
    r.click("Lighting");
    settle(&mut r);
    r.key("Escape");
    assert!(!r.ed.dialogs.any());
    assert_eq!((r.ed.world.revision, r.enabled("undo")), (revision, steps));
    assert!(!r.ed.marks.contains_key("detailPanel"));
}

/// The surveyed shop: a stand on a floor that is not part of the design, the light, a drag.
#[test]
fn inside_a_surveyed_shop() {
    let mut r = load(load_bytes(SHOP).unwrap());
    furnish(&mut r, at(2, 60, 2));
    assert_eq!(outlines(&r), [Area::at(at(2, 60, 2)), Area::new(at(2, 61, 2), at(2, 62, 2))]);
    assert_eq!(r.ed.marks["detailPanel"][1].color, MINT);
    assert!(r.ed.details.said.message.starts_with("Green marks the footprint"));
    r.fill("LeftArm0", "-45");
    settle(&mut r);
    if let Some(p) = picture(&mut r, "details-stand") {
        assert!(p.width > 0);
    }
    apply(&mut r);
    let stand = &r.ed.world.entities[0];
    assert_eq!(dig(stand, &["Pose", "LeftArm", "0"]), &Tag::Float(-45.0));
    assert_eq!(entity_cell(stand), Some(at(2, 61, 2)));

    r.ed.with(|tools, cx| tools.select(cx.world, None));
    r.run_command("furnishings");
    settle(&mut r);
    r.click("Lighting");
    settle(&mut r);
    r.click("analyzeLight");
    settle(&mut r);
    assert!(r.ed.details.said.message.starts_with("181 of 181"), "{:?}", r.ed.details.said);
    r.key("Escape");
    assert!(!r.ed.dialogs.any());

    // From above, with the roof cut away.
    r.key("J");
    assert_eq!(r.ed.tools.tool(), Tool::Detail);
    let camera = &mut r.ed.tools.camera;
    camera.settle();
    camera.mode = strata_edit::camera::Mode::Orthographic;
    (camera.target, camera.distance) = (DVec3::new(2.5, 61.5, 2.5), 10.0);
    (camera.yaw, camera.pitch) = (0.0, std::f64::consts::FRAC_PI_2);
    r.ed.tools.planes.cut = true;
    r.ed.tools.planes.origin.y = 62;
    r.steps(3);
    let from = part(&r, 0.5, 0.5);
    let to = from + egui::vec2(r.view().height() / (10.0 * 0.68866), 0.0);
    r.move_to(from);
    r.steps(3);
    r.drag(from, to, PointerButton::Primary);
    settle(&mut r);
    assert_eq!(entity_cell(&r.ed.world.entities[0]), Some(at(3, 61, 2)));
    r.key("Ctrl+Z");
    assert_eq!(entity_cell(&r.ed.world.entities[0]), Some(at(2, 61, 2)));
    // A click opens what is under the pointer.
    r.click_at(from, PointerButton::Primary);
    settle(&mut r);
    assert!(r.find("LeftArm0").is_some());
}

/// The view glides to what is edited, and a roof over it stays behind the eye.
#[test]
fn seen_below_a_roof() {
    let mut r = world(|w| {
        for (x, z) in (-12..13).flat_map(|x| (-12..13).map(move |z| (x, z))) {
            w.put(at(x, 0, z), block("stone")).unwrap();
            w.put(at(x, 5, z), block("spruce_planks")).unwrap();
        }
        w.put(at(0, 1, 0), block("oak_sign")).unwrap();
    });
    r.run_command("furnishings");
    r.steps(90);
    picture(&mut r, "details-roof");
    let view = r.ed.tools.camera.settled(&r.ed.tools.planes);
    let sign = Area::at(at(0, 1, 0)).center();
    assert!((1.0..5.0).contains(&view.eye.y) && view.eye.distance(sign) > 1.5, "{}", view.eye);
    let shown = view.project(sign).unwrap().as_vec2() / r.ed.view_size().1 as f32;
    let shown = r.view().min + egui::vec2(shown.x, shown.y);
    assert!(!r.place("detailPanel").contains(shown), "beside the panel");
    r.key("Escape");
}
/// Two signs in a row without leaving the panel.
#[test]
fn from_sign_to_sign() {
    let mut r = world(|w| {
        for x in 0..3 {
            w.put(at(x, 0, 0), block("stone")).unwrap();
            w.put(at(x, 1, 0), block("stone")).unwrap();
        }
        for x in 0..2 {
            w.put(at(x, 2, 0), block("oak_sign")).unwrap();
        }
    });
    inspect(&mut r, None, at(0, 2, 0));
    r.fill("front_text0", "Market");
    r.click("front_textbold0");
    choose(&mut r, "front_textink0", "Gold");
    settle(&mut r);
    picture(&mut r, "details-sign");
    let said = r.ed.details.said.changes.clone();
    assert!(["Front text", "Market", "gold"].iter().all(|t| said.contains(t)), "{said}");
    assert!(!said.contains("Back text"), "only what changed: {said}");
    r.click("Apply and next");
    settle(&mut r);
    assert_eq!(outlines(&r), [Area::at(at(1, 2, 0))], "the next sign, and the panel is still there");
    r.fill("front_text0", "Bakery");
    r.key("Ctrl+Enter");
    settle(&mut r);
    assert_eq!(outlines(&r), [Area::at(at(0, 2, 0))], "and around to the first");
    r.key("Escape");
    assert!(!r.ed.dialogs.any());
    let line =
        |r: &Robot, x| dig(r.ed.world.tile(at(x, 2, 0)).unwrap(), &["front_text", "messages", "0"]).clone();
    let first = line(&r, 0);
    assert_eq!((first.text("text"), first.text("color")), ("Market", "gold"));
    assert_eq!(dig(&first, &["bold"]).as_f64(), Some(1.0));
    assert_eq!(line(&r, 1), Tag::from("Bakery"));
    r.key("Ctrl+Z");
    assert!(r.ed.world.tile(at(1, 2, 0)).is_none_or(|t| !format!("{t:?}").contains("Bakery")));
}

#[test]
fn frames_and_paintings_on_a_wall() {
    let mut r = world(|w| {
        for x in 0..3 {
            w.put(at(x, 0, 0), block("stone")).unwrap();
            w.put(at(x, 1, 0), block("stone")).unwrap();
        }
    });
    for (i, kind) in ["Add item frame", "Add glow item frame", "Add painting"].into_iter().enumerate() {
        let p = at(i as i32, 1, 1);
        furnish(&mut r, p);
        choose(&mut r, "detailObject", kind);
        choose(&mut r, "wallFacing", "South (+Z)");
        if i == 2 {
            choose(&mut r, "artVariant", "Kebab");
        } else {
            r.fill("frameItem", "app");
            r.key("Down");
            r.key("Up");
            r.key("Enter"); // Takes the first name. The panel stays.
            assert!(r.ed.dialogs.has("detailPanel"));
        }
        apply(&mut r);
        assert_eq!(r.ed.world.entities.len(), i + 1);
        let object = r.ed.world.entities.last().unwrap();
        assert_eq!(entity_support(object), Some(p - Pos::Z));
        if i < 2 {
            assert_eq!(dig(object, &["Item"]).text("id"), "minecraft:apple");
        } else {
            assert_eq!(object.text("variant"), "minecraft:kebab");
        }
    }
    // Without a wall it cannot be applied, and the reason is there.
    furnish(&mut r, at(0, 1, 1));
    choose(&mut r, "detailObject", "Add item frame");
    r.fill("objectZ", "5");
    r.key("Tab");
    settle(&mut r);
    assert_eq!(
        (r.enabled("Apply"), r.ed.details.said.message.as_str()),
        (false, "Missing support at 0, 1, 4")
    );
    assert_ne!(r.ed.marks["detailPanel"][1].color, MINT);
    r.key("Enter");
    assert!(r.ed.dialogs.has("detailPanel"), "Enter does nothing that the button cannot do");
}

#[test]
fn dark_corners() {
    let mut r = world(|w| {
        for p in Area::new(Pos::ZERO, at(5, 0, 4)).cells() {
            w.put(p, block("oak_planks")).unwrap();
        }
    });
    let look = |r: &mut Robot| {
        furnish(r, at(0, 0, 3));
        r.click("Lighting");
        settle(r);
        r.click("analyzeLight");
        settle(r);
        let dark = r.ed.marks["detailPanel"].len();
        r.key("Escape");
        dark
    };
    assert_eq!(look(&mut r), 1);
    r.ed.apply("Torch", |w| w.put(at(-1, 1, 3), block("torch")));
    assert_eq!(look(&mut r), 0, "a light outside the selection counts too");
    r.key("Ctrl+Z");
    // A result leads to its place.
    furnish(&mut r, at(0, 0, 3));
    r.click("Lighting");
    settle(&mut r);
    r.key("Enter");
    assert!(r.ed.dialogs.any(), "there is nothing to go to yet");
    r.click("analyzeLight");
    settle(&mut r);
    r.key("Down");
    r.key("Enter");
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.selection, Some(Area::at(at(0, 1, 3))));
    assert_eq!(r.ed.tools.camera.target, DVec3::new(0.5, 1.5, 3.5));
}

/// Four diamonds in a chest that the survey found.
#[test]
fn stock_of_a_surveyed_chest() {
    let mut site = World::default();
    let item = Tag::map([("id", "minecraft:diamond".into()), ("count", 4.into()), ("Slot", 0.into())]);
    let data = Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![item]))]);
    site.put_with(Pos::ZERO, block("chest"), Some(Arc::new(data))).unwrap();
    for x in 1..20 {
        site.put(at(x, 0, 0), block("dirt")).unwrap();
    }
    let mut w = World::default();
    attach_survey(&mut w, &site, Pos::ZERO, 0).unwrap();
    let mut r = load(w);
    inspect(&mut r, None, Pos::ZERO);
    r.fill("count0", "8");
    r.key("Tab");
    settle(&mut r);
    let said = r.ed.details.said.changes.clone();
    assert!(said.contains("Slot 0") && said.contains("4  →  8"), "{said}");
    r.click("Apply");
    settle(&mut r);
    // Changing what is on the site comes with its own question.
    assert!(!r.ed.dialogs.has("detailPanel") || r.ed.dialogs.top() != Some("detailPanel"));
}

/// The steps of the tutorial.
#[test]
fn the_order_changes() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let (display, chest) = (at(3, 62, 7), at(4, 62, 5));
    let index = r.ed.world.entities.iter().position(|e| entity_cell(e) == Some(display)).unwrap();
    inspect(&mut r, Some(index), display);
    r.fill("displayText", "Bakery");
    settle(&mut r);
    assert!(r.ed.details.said.changes.contains("Market  →  Bakery"));
    picture(&mut r, "details-text");
    apply(&mut r);
    inspect(&mut r, None, chest);
    assert!(r.find("count8").is_some(), "the slot with something in it is open");
    r.fill("count8", "8");
    r.key("Tab");
    settle(&mut r);
    picture(&mut r, "details-chest");
    apply(&mut r);
    let stock = r.ed.world.tile(chest).unwrap();
    assert_eq!(dig(stock, &["Items", "0", "count"]).as_f64(), Some(8.0));
    assert_eq!(r.ed.world.entities[index].text("text"), "Bakery");
}

/// Changes are applied, thrown away on purpose, or still there.
#[test]
fn nothing_is_lost_without_a_question() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let (sign, revision) = (at(4, 62, 3), r.ed.world.revision);
    inspect(&mut r, None, sign);
    r.fill("front_text1", "Open");
    for way in ["Escape", "Cancel", "Close"] {
        if way == "Escape" {
            r.key("Escape");
        } else {
            r.click(way);
        }
        r.steps(3);
        assert_eq!(r.ed.dialogs.top(), Some("detailChangesDialog"), "{way}");
        r.key("Escape");
        r.steps(3);
        assert_eq!(r.ed.dialogs.top(), Some("detailPanel"), "{way}");
    }
    // Another tab keeps them.
    r.click("Lighting");
    settle(&mut r);
    r.click("Block details");
    settle(&mut r);
    assert!(r.ed.details.said.changes.contains("Open"));
    // Another block asks as well.
    r.click("detailBlock");
    r.key("Down");
    r.key("Enter");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("detailChangesDialog"));
    picture(&mut r, "details-question");
    r.click("Discard");
    settle(&mut r);
    assert_eq!(outlines(&r), [Area::at(at(13, 62, 3))]);
    assert_eq!(r.ed.world.revision, revision);
    // What is not right cannot be applied, and it is not thrown away either.
    r.click("detailBlock");
    r.steps(2);
    r.key("End");
    for _ in 0..8 {
        r.key("Down");
    }
    r.key("Enter");
    settle(&mut r);
    r.fill("item8", "no_such_thing");
    settle(&mut r);
    assert!(!r.enabled("Apply"));
    assert!(r.ed.details.said.message.contains("Unknown item"), "{:?}", r.ed.details.said);
    r.key("Escape");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("detailChangesDialog"));
    r.key("Enter");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("detailPanel"), "Enter does not throw it away");
    r.click("Cancel");
    r.steps(3);
    r.click("Discard");
    r.steps(3);
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.revision, revision);
    // Changes on two pages are both asked about.
    inspect(&mut r, None, sign);
    r.fill("front_text1", "Open");
    r.click("Furniture");
    settle(&mut r);
    r.fill("objectYaw", "10");
    r.key("Tab");
    settle(&mut r);
    r.click("Apply");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("detailChangesDialog"));
    r.key("Enter");
    settle(&mut r);
    assert!(!r.ed.dialogs.any());
    let new = r.ed.world.entities.last().unwrap();
    assert_eq!((r.ed.world.entities.len(), dig(new, &["Rotation", "0"])), (9, &Tag::Float(10.0)));
    let text = dig(r.ed.world.tile(sign).unwrap(), &["front_text", "messages", "1"]);
    assert_eq!(text, &Tag::from("Open"));
}

#[test]
fn keys_in_a_number_belong_to_it() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    inspect(&mut r, Some(0), at(3, 62, 4));
    r.fill("objectYaw", "77");
    r.key("Escape");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("detailPanel"), "Esc gives up the number, not the panel");
    r.steps(2);
    r.fill("objectYaw", "9999999");
    r.key("Tab");
    r.steps(3);
    assert!(r.ed.dialogs.has("detailPanel"), "a number out of range stays in it");
    r.fill("objectX", "nonsense");
    r.key("Tab");
    r.steps(3);
    assert!(r.ed.dialogs.has("detailPanel"));
}

#[test]
fn delete_and_bring_back() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let stand = r.ed.world.entities[0].clone();
    inspect(&mut r, Some(0), at(3, 62, 4));
    r.click("Delete object");
    settle(&mut r);
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.entities.len(), 7);
    assert!(r.ed.toast_text().is_some_and(|t| t.contains("armor stand")));
    r.key("Ctrl+Z");
    assert_eq!((r.ed.world.entities.len(), &r.ed.world.entities[0]), (8, &stand));
    // Not while it is above the layers that show.
    r.ed.tools.planes.cut = true;
    r.ed.tools.planes.origin.y = 61;
    inspect(&mut r, Some(0), at(3, 62, 4));
    assert!(r.find("Delete object").is_some() && !r.enabled("Delete object"));
}

/// Data that Strata cannot write back without loss is shown and never touched.
#[test]
fn protected_data() {
    let score = Tag::map([("score", Tag::map([("name", "@p".into()), ("objective", "coins".into())]))]);
    let score_text = score.clone();
    let lines = Tag::list(vec![score, "".into(), "".into(), "".into()]);
    let data = Tag::map([
        ("id", "minecraft:sign".into()),
        ("front_text", Tag::map([("messages", lines)])),
        ("back_text", Tag::map([("messages", Tag::list(["", "", "", ""].map(Tag::from).to_vec()))])),
    ]);
    let stored = data.clone();
    let mut broken = strata_details::furniture::create(
        strata_details::Kind::TextDisplay,
        at(1, 1, 1),
        Pos::Y,
        strata_core::Id::AIR,
    );
    broken.set("text", score_text);
    let mut r = world(move |w| {
        w.put(Pos::ZERO, block("stone")).unwrap();
        w.put_with(at(0, 1, 0), block("oak_sign"), Some(Arc::new(data))).unwrap();
        w.entities_mut().push(broken);
    });
    inspect(&mut r, None, at(0, 1, 0));
    assert!(r.find("detailRefusal").is_some() && !r.enabled("Apply"), "{:?}", r.names());
    picture(&mut r, "details-protected");
    r.key("Enter");
    r.key("Escape");
    r.steps(3);
    assert!(!r.ed.dialogs.any());
    assert_eq!(**r.ed.world.tile(at(0, 1, 0)).unwrap(), stored);
    // An object that is broken can still be removed.
    inspect(&mut r, Some(0), at(1, 1, 1));
    assert!(r.find("detailRefusal").is_some() && !r.enabled("Apply"), "{:?}", r.names());
    picture(&mut r, "details-protected-object");
    r.click("Delete object");
    settle(&mut r);
    assert!(r.ed.world.entities.is_empty());
}

/// Nothing here falls over when the project is empty or goes away.
#[test]
fn empty_and_gone() {
    let mut r = world(|_| ());
    r.run_command("furnishings");
    settle(&mut r);
    assert!(r.find("Add armor stand").is_none() && r.find("detailObject").is_some());
    for page in ["Block details", "Lighting", "Furniture"] {
        r.click(page);
        settle(&mut r);
    }
    r.click("Lighting");
    settle(&mut r);
    if r.enabled("analyzeLight") {
        r.click("analyzeLight");
        settle(&mut r);
    }
    details::inspect(&mut r.ed, Some(99), at(5, 5, 5));
    r.steps(3);
    r.ed.load(World::default(), None).unwrap();
    r.steps(3);
    assert!(!r.ed.dialogs.any(), "the panel belongs to the project it was opened on");
    details::inspect(&mut r.ed, Some(99), at(5, 5, 5));
    settle(&mut r);
    r.key("Escape");
    assert!(!r.ed.dialogs.any());
    // The project changes below the panel, as when Claude works on it.
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let last = entity_cell(&r.ed.world.entities[7]).unwrap();
    inspect(&mut r, Some(7), last);
    let cleared = r.ed.world.edit("Clear", |w| {
        w.entities_mut().clear();
        w.put(at(4, 62, 5), strata_core::Id::AIR)
    });
    cleared.unwrap();
    settle(&mut r);
    for page in ["Block details", "Lighting", "Furniture"] {
        r.click(page);
        settle(&mut r);
    }
    r.key("Escape");
    assert!(!r.ed.dialogs.any());
}

#[test]
fn client_preview() {
    let mut r = load(load_bytes(FURNISHED).unwrap());
    let said = |r: &Robot| client::notes(&r.ed).join("\n");
    r.run_command("clientPreview");
    r.click("Night");
    r.click("Show object labels in the editor");
    r.steps(3);
    assert!(r.ed.night && r.ed.details.labels, "it shows at once");
    assert!(said(&r).contains("Night") && said(&r).contains("approximate"));
    assert!(!r.enabled("Use default"));
    r.key("Escape");
    settle(&mut r);
    assert!(!r.ed.night && !r.ed.details.labels, "Esc brings back what was there");
    r.run_command("clientPreview");
    r.click("Night");
    r.click("Apply");
    settle(&mut r);
    assert!(r.ed.night && !r.ed.dialogs.any());
    r.run_command("clientPreview");
    r.key("Escape");
    settle(&mut r);
    assert!(r.ed.night, "what was kept stays");
}

/// A ZIP file with one empty file in it.
fn archive(name: &str) -> Vec<u8> {
    let length = (name.len() as u16).to_le_bytes();
    let entry = [&[0; 18], length.as_slice(), &[0; 2]].concat(); // Not packed, no date, no content.
    let local = [b"PK\x03\x04\x0a\x00\x00\x00", entry.as_slice(), name.as_bytes()].concat();
    let list = [b"PK\x01\x02\x0a\x00\x0a\x00\x00\x00", entry.as_slice(), &[0; 14], name.as_bytes()].concat();
    let mut end = b"PK\x05\x06\0\0\0\0\x01\0\x01\0".to_vec();
    end.extend((list.len() as u32).to_le_bytes());
    end.extend((local.len() as u32).to_le_bytes());
    end.extend([0; 2]);
    [local, list, end].concat()
}
/// This one has pictures of its own, so no other test sees the pack.
#[test]
fn resource_packs() {
    let folder = std::env::temp_dir().join(format!("strata-packs-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (good, bad) =
        (folder.join("A pack with quite a long name for its colors 26.3.zip"), folder.join("Bad.zip"));
    std::fs::write(&good, archive("pack.mcmeta")).unwrap();
    std::fs::write(&bad, "This is not a pack.").unwrap();
    let mut r = Robot::new(strata_assets::Assets::open(), 1366.0, 768.0, 1.0);
    r.run_command("clientPreview");
    r.answer_file(Some(bad));
    r.click("Choose ZIP…");
    settle(&mut r);
    assert_ne!(r.ed.dialogs.top(), Some("clientPreview"), "it says what is wrong");
    r.key("Escape");
    settle(&mut r);
    assert_eq!((r.ed.dialogs.top(), r.ed.assets.pack_path()), (Some("clientPreview"), None));
    r.answer_file(Some(good.clone()));
    r.click("Choose ZIP…");
    settle(&mut r);
    assert_eq!(r.ed.assets.pack_path(), Some(good.clone()), "{:?}", r.ed.dialogs.top());
    assert!(client::notes(&r.ed)[0].ends_with("26.3.zip"));
    picture(&mut r, "client-pack");
    r.click("Cancel");
    settle(&mut r);
    assert_eq!(r.ed.assets.pack_path(), None);
    r.run_command("clientPreview");
    r.answer_file(Some(good.clone()));
    r.click("Choose ZIP…");
    settle(&mut r);
    r.click("Apply");
    r.run_command("clientPreview");
    r.click("Use default");
    settle(&mut r);
    assert_eq!(r.ed.assets.pack_path(), None);
    r.key("Escape");
    settle(&mut r);
    assert_eq!(r.ed.assets.pack_path(), Some(good));
    std::fs::remove_dir_all(folder).unwrap();
}

/// Many things in the view, with and without their captions.
#[test]
fn captions() {
    let mut r = floor();
    r.ed.apply("Signs", |w| {
        for p in Area::new(at(-8, 1, -8), at(8, 1, 8)).cells() {
            w.put(p, block("oak_sign"))?;
        }
        for i in 0..50 {
            let stand = strata_details::furniture::create(
                strata_details::Kind::ArmorStand,
                at(i % 10, 2, i / 10),
                Pos::Y,
                strata_core::Id::AIR,
            );
            w.entities_mut().push(stand);
        }
        Ok(())
    });
    settle(&mut r);
    let plain = picture(&mut r, "details-dots");
    r.ed.details.labels = true;
    settle(&mut r);
    let labeled = picture(&mut r, "details-labels");
    if let (Some(plain), Some(labeled)) = (plain, labeled) {
        assert_ne!(plain.rgba, labeled.rgba);
    }
    let _: Rect = r.view();
    assert!(assets().version().len() < 40);
}

/// Things of mods and older versions can be looked at, and stay as they are.
#[test]
fn strange_things() {
    use strata_details::{Kind, furniture::create};
    let air = strata_core::Id::AIR;
    let mut objects = [
        create(Kind::ItemFrame, at(1, 1, 2), Pos::Z, air),
        create(Kind::Painting, at(3, 1, 2), Pos::Z, air),
        create(Kind::ArmorStand, at(5, 1, 2), Pos::Y, air),
    ];
    objects[0].set("Facing", 1i8);
    objects[1].set("variant", "minecraft:pointer");
    objects[2].set("ArmorItems", Tag::list(Vec::new()));
    let stack = |slot: i8, id: &str, count: i32| {
        Tag::map([("Slot", slot.into()), ("id", id.into()), ("count", count.into())])
    };
    let kept = [stack(0, "minecraft:gone_item", 7), stack(8, "create:brass_ingot", 99)];
    let items = Tag::map([("Items", Tag::list(kept.to_vec()))]);
    let mut r = world(|w| {
        for p in Area::new(Pos::ZERO, at(6, 0, 4)).cells() {
            w.put(p, block("stone")).unwrap();
        }
        w.put_with(at(0, 1, 4), block("dropper"), Some(Arc::new(items))).unwrap();
        w.entities_mut().extend(objects.clone());
    });
    let said = [
        "Use selection tools to move a floor or ceiling frame.",
        "Use a selection to move this imported hanging. Its variant and data are protected.",
        "This stand uses legacy equipment slots. Its contents are protected.",
    ];
    for (i, text) in said.iter().enumerate() {
        inspect(&mut r, Some(i), entity_cell(&objects[i]).unwrap());
        assert_eq!(r.ed.details.said.message, *text);
        assert!(!r.enabled("Apply"));
        r.key("Escape");
        r.steps(3);
        assert!(!r.ed.dialogs.any());
    }
    inspect(&mut r, None, at(0, 1, 4));
    r.click("storage4");
    r.fill("item4", "apple");
    apply(&mut r);
    let stored = dig(r.ed.world.tile(at(0, 1, 4)).unwrap(), &["Items"]).items();
    assert_eq!((stored.len(), &stored[0], &stored[2]), (3, &kept[0], &kept[1]));
    assert_eq!(r.ed.world.entities.as_slice(), &objects);
}

/// A pattern covers the whole cloth in the view, not a corner of it, and it stays when the
/// rest of the section is out of sight.
#[test]
fn a_banner_in_the_view() {
    let pattern = Tag::map([("pattern", "minecraft:stripe_bottom".into()), ("color", "red".into())]);
    let data = Tag::map([("id", "minecraft:banner".into()), ("patterns", Tag::list(vec![pattern]))]);
    let banner = block("white_wall_banner[facing=south]");
    let mut r = world(|w| w.put_with(at(14, 14, 14), banner, Some(Arc::new(data))).unwrap());
    if !r.ed.assets.has_client() {
        return; // The patterns are pictures of the game.
    }
    r.key("F3");
    r.ed.tools.camera.settle();
    r.ed.grid = false;
    let corner = part(&r, 0.02, 0.98);
    r.move_to(corner);
    let Some(shot) = picture(&mut r, "banner") else { return };
    let view = r.view();
    let (mut red, mut white) = (egui::Rect::NOTHING, egui::Rect::NOTHING);
    for y in (view.min.y + 60.0) as usize..(view.max.y - 90.0) as usize {
        for x in view.min.x as usize..(view.max.x - 120.0) as usize {
            let i = ((y as f32 * 1.25) as usize * shot.width as usize + (x as f32 * 1.25) as usize) * 4;
            let [r, g, b] = [shot.rgba[i], shot.rgba[i + 1], shot.rgba[i + 2]].map(i32::from);
            let spot = egui::pos2(x as f32, y as f32);
            if r > 2 * g && r > 2 * b {
                red.extend_with(spot);
            } else if r > 170 && g > 170 && b > 170 {
                white.extend_with(spot);
            }
        }
    }
    assert!(white.width() > 40.0 && red.width() > 0.9 * white.width(), "{red} on {white}");
    assert!(red.min.y > white.min.y + 1.2 * white.width() && red.max.y > white.max.y, "{red} below {white}");
}
