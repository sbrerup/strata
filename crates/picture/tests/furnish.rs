//! Signs, banners and objects.

mod common;
use common::*;
use glam::Vec3;
use std::sync::Arc;
use strata_core::format::Picture;
use strata_core::survey::Survey;
use strata_core::{Area, Pos, Tag, World, block};
use strata_picture::render::{View, render};
use strata_picture::{Furnisher, Piece, Source};

fn item(id: &str) -> Tag {
    Tag::map([("id", format!("minecraft:{id}").into()), ("count", 1.into())])
}
fn words(lines: &[&str]) -> Tag {
    Tag::list(lines.iter().map(|l| Tag::from(*l)).collect())
}
fn sign(lines: &[&str]) -> Tag {
    Tag::map([("front_text", Tag::map([("messages", words(lines))]))])
}
fn banner(patterns: &[(&str, &str)]) -> Tag {
    let layer = |(p, c): &(&str, &str)| {
        Tag::map([("pattern", format!("minecraft:{p}").into()), ("color", (*c).into())])
    };
    Tag::map([("patterns", Tag::list(patterns.iter().map(layer).collect()))])
}
fn frame(at: Pos, facing: i8, id: &str) -> Tag {
    let mut e = object("item_frame", at.as_dvec3().to_array());
    e.set("block_pos", Tag::Ints(at.to_array().to_vec())).set("Facing", Tag::Byte(facing));
    e.set("Item", item(id));
    e
}
fn display(id: &str, at: [f64; 3]) -> Tag {
    let still = || floats(&[0.0, 0.0, 0.0, 1.0]);
    let mut e = object(id, at);
    let shape = Tag::map([
        ("translation", floats(&[0.0, 0.0, 0.0])),
        ("scale", floats(&[1.0, 1.0, 1.0])),
        ("left_rotation", still()),
        ("right_rotation", still()),
    ]);
    e.set("transformation", shape);
    e
}
fn piece(f: &Furnisher, e: &Tag) -> Arc<Piece> {
    f.object(e).unwrap().1
}
/// Every side of a closed box or outline looks away from the inside.
fn center(piece: &Piece) -> Vec3 {
    let (lo, hi) = piece.bounds().unwrap();
    (lo + hi) * 0.5
}

/// The shop of the old program's test, with a second copy of nothing.
fn shop() -> World {
    let mut w = World::default();
    w.begin("Shop");
    for p in Area::new(Pos::ZERO, Pos::new(8, 0, 6)).cells() {
        w.put(p, block("birch_planks")).unwrap();
    }
    let sign = sign(&["Bakery", "", "open", ""]);
    w.put_with(Pos::new(1, 1, 1), block("oak_sign[rotation=0]"), Some(Arc::new(sign))).unwrap();
    let cloth = Arc::new(banner(&[("cross", "blue"), ("stripe_top", "red")]));
    w.put_with(Pos::new(3, 1, 1), block("white_banner[rotation=0]"), Some(cloth)).unwrap();
    let mut stand = object("armor_stand", [5.5, 1.0, 1.5]);
    stand.set("ShowArms", true).set("equipment", Tag::map([("head", item("iron_helmet"))]));
    let mut bread = display("item_display", [7.5, 1.5, 1.5]);
    bread.set("item", item("bread")).set("item_display", "fixed");
    let mut stairs = display("block_display", [1.0, 1.0, 4.0]);
    stairs.set("block_state", Tag::map([("Name", "minecraft:oak_stairs".into())]));
    let mut text = display("text_display", [4.5, 1.5, 4.5]);
    text.set("text", "Market");
    w.entities_mut().extend([stand, bread, stairs, text]);
    w.commit();
    w
}

#[test]
fn everything_in_a_shop_can_be_seen() {
    for f in [Some(bare()), client()].into_iter().flatten() {
        let w = shop();
        let area = Area::new(Pos::ZERO, Pos::new(8, 3, 6));
        let shown = see(&f, &w, area, View::Turn(0), 400);
        let differs = |change: &dyn Fn(&mut World)| {
            let mut other = shop();
            other.begin("Change");
            change(&mut other);
            other.commit();
            changed(&shown, &see(&f, &other, area, View::Turn(0), 400))
        };
        assert_eq!(differs(&|_| ()), 0);
        for i in 0..4 {
            let pixels = differs(&|w| drop(w.entities_mut().remove(i)));
            assert!(pixels > 8, "object {i}: {pixels}");
        }
        let taller = |w: &mut World| {
            let shape = w.entities_mut()[1].get_mut("transformation").unwrap();
            shape.set("scale", floats(&[1.0, 1.5, 1.0]));
        };
        assert!(differs(&taller) > 8);
        let set = |i: usize, key: &str, value: Tag| {
            differs(&move |w| {
                w.entities_mut()[i].set(key, value.clone());
            })
        };
        assert!(set(0, "equipment", Tag::default()) > 8);
        assert!(set(1, "Rotation", floats(&[22.0, 0.0])) > 8);
        let pose = Tag::map([("LeftArm", floats(&[-89.0, 20.0, 0.0]))]);
        assert!(set(0, "Pose", pose) > 8);
        for p in [Pos::new(1, 1, 1), Pos::new(3, 1, 1)] {
            let id = w.get(p);
            let plain = Some(Arc::new(Tag::default()));
            let pixels = differs(&|w| w.put_with(p, id, plain.clone()).unwrap());
            assert!(pixels > 4, "{p}: {pixels}");
        }
    }
}
#[test]
fn frames_and_paintings() {
    let f = bare();
    let see_one = |e: Option<Tag>| {
        let mut w = world(&[(Pos::ZERO, "stone")]);
        w.begin("Hang");
        w.entities_mut().extend(e);
        w.commit();
        see(&f, &w, Area::new(Pos::ZERO, Pos::Z), View::Turn(0), 200)
    };
    let hung = frame(Pos::Z, 3, "apple");
    let (wall, framed) = (see_one(None), see_one(Some(hung.clone())));
    assert!(changed(&wall, &framed) > 200);
    let mut turned = hung.clone();
    turned.set("ItemRotation", Tag::Byte(1));
    assert!(changed(&framed, &see_one(Some(turned))) > 8);
    let mut art = object("painting", [0.5, 0.5, 1.03]);
    art.set("block_pos", Tag::Ints(vec![0, 0, 1]))
        .set("facing", Tag::Byte(0))
        .set("variant", "minecraft:kebab");
    assert!(changed(&framed, &see_one(Some(art.clone()))) > 200);

    // Against the wall behind, whichever way it faces.
    for (facing, normal) in [Pos::NEG_Y, Pos::Y, Pos::NEG_Z, Pos::Z, Pos::NEG_X, Pos::X].iter().enumerate() {
        let piece = piece(&f, &frame(Pos::new(7, 8, 9), facing as i8, "stone"));
        let away = (center(&piece) - 0.5) * normal.as_vec3().abs();
        assert!((away + normal.as_vec3() * 0.4).length() < 0.15, "{facing} {away}");
    }
    // Four by three blocks, beginning one cell to the left and one below.
    art.set("variant", "minecraft:skeleton");
    let (lo, hi) = piece(&f, &art).bounds().unwrap();
    assert!((lo - Vec3::new(-1.0, -1.0, 0.0)).length() < 1e-5, "{lo}");
    assert!((hi - Vec3::new(3.0, 2.0, 0.0645)).length() < 1e-3, "{hi}");
    art.set("facing", Tag::Byte(9));
    let odd = piece(&f, &art);
    assert!(odd.surfaces.is_empty());
    assert_eq!(odd.warnings, ["An attached object has an unknown facing or anchor."]);
}
#[test]
fn flat_items_show_from_all_around() {
    let f = bare();
    let mut e = display("item_display", [0.5, 0.5, 0.5]);
    e.set("item", item("apple")).set("item_display", "fixed");
    let apple = piece(&f, &e);
    // The stand-in picture fills the square: two sides and an edge of sixteen by four.
    assert_eq!(apple.surfaces.len(), 2 + 64);
    for s in &apple.surfaces {
        let middle = (s.face.p[0] + s.face.p[2]) * 0.5 - 0.5;
        assert!(middle.dot(s.face.normal) > 0.0, "{:?}", s.face);
    }
    // Turned over, mirrored and stretched, it is still the right way out.
    let shape = e.get_mut("transformation").unwrap();
    shape.set("scale", floats(&[-1.0, 2.0, 1.0]));
    for s in &piece(&f, &e).surfaces {
        let middle = (s.face.p[0] + s.face.p[2]) * 0.5 - 0.5;
        assert!(middle.dot(s.face.normal) > 0.0, "{:?}", s.face);
    }
}
#[test]
fn equal_things_are_made_once() {
    let f = bare();
    let (a, b) = (display("text_display", [3.25, 4.0, 5.5]), display("text_display", [-6.75, 90.0, 1.5]));
    let write = |mut e: Tag, text: &str, id: i32| {
        e.set("text", text).set("UUID", Tag::Ints(vec![id; 4]));
        f.object(&e).unwrap()
    };
    let (first, second) = (write(a.clone(), "Open", 1), write(b, "Open", 2));
    assert!(Arc::ptr_eq(&first.1, &second.1), "moving by whole blocks makes nothing new");
    assert_eq!((first.0, second.0), (Pos::new(3, 4, 5), Pos::new(-7, 90, 1)));
    let decal = |p: &Piece| p.surfaces.iter().find_map(|s| s.decal.clone()).unwrap();
    let third = write(a.clone(), "Shut", 1);
    assert_ne!(decal(&first.1).id, decal(&third.1).id);
    // Another place in its cell is another piece with the same picture.
    let mut near = a;
    near.set("Pos", doubles(&[3.75, 4.0, 5.5]));
    let near = write(near, "Open", 1);
    assert!(!Arc::ptr_eq(&first.1, &near.1));
    assert!(Arc::ptr_eq(&decal(&first.1), &decal(&near.1)));

    let oak = block("oak_sign");
    let (one, two) = (f.tile(oak, &sign(&["a", "", "", ""])), f.tile(oak, &sign(&["a", "", "", ""])));
    assert!(Arc::ptr_eq(&one, &two));
    assert!(f.tile(block("chest"), &sign(&["a"])).surfaces.is_empty());
}
#[test]
fn text_on_signs() {
    // Every letter is a filled square, five pixels wide.
    let mut font = Picture { width: 128, height: 128, rgba: vec![0; 128 * 128 * 4] };
    for (i, px) in font.rgba.chunks_mut(4).enumerate() {
        px[3] = if i % 8 < 5 { 255 } else { 0 };
    }
    let font = strata_picture::png(&font).unwrap();
    let f = pack(&[("assets/minecraft/textures/font/ascii.png", font)]);
    let id = block("oak_sign[rotation=4]");
    let mut data = sign(&["Hello", "", "", ""]);
    let plain = f.tile(id, &data);
    assert_eq!(plain.surfaces.len(), 1, "the back is blank");
    let s = &plain.surfaces[0];
    assert!(s.blend && !s.bright);
    let decal = s.decal.as_ref().unwrap();
    assert_eq!((decal.picture.width, decal.picture.height), (96, 48));
    // Black dye on wood is darkened, and glowing text is outlined in white.
    let inks = |piece: &Piece| {
        let p = &piece.surfaces[0].decal.as_ref().unwrap().picture;
        p.rgba.chunks(4).filter(|c| c[3] == 255).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()
    };
    assert!(inks(&plain).iter().all(|c| *c == [11, 11, 13]));
    data.get_mut("front_text").unwrap().set("has_glowing_text", true);
    let glowing = f.tile(id, &data);
    assert!(glowing.surfaces[0].bright);
    assert_eq!(glowing.surfaces[0].light(), 1.0);
    assert!(inks(&glowing).contains(&[255; 3]) && glowing.warnings.is_empty());

    let warned = |line: Tag| {
        let list = Tag::list(vec![line]);
        f.tile(id, &Tag::map([("front_text", Tag::map([("messages", list)]))])).warnings.clone()
    };
    let wide = "Signs show only the part of a line that fits.";
    assert_eq!(warned("A very long line of text for a sign".into()), [wide]);
    // Six pixels a letter and four a space, so the third word starts past pixel 90.
    let shown = |line: &str| f.tile(id, &sign(&[line])).surfaces[0].decal.clone().unwrap();
    assert!(Arc::ptr_eq(&shown("abcdef abcdef abcdef"), &shown("abcdef abcdef")));
    // A display breaks its lines instead, also inside a long word.
    let display = |text: &str, wide: i32| {
        let mut e = display("text_display", [0.5; 3]);
        e.set("text", text).set("line_width", wide);
        let (_, piece) = f.object(&e).unwrap();
        assert!(piece.warnings.is_empty());
        piece.surfaces[0].decal.clone().unwrap()
    };
    assert!(Arc::ptr_eq(&display("abc def ghijkl", 36), &display("abc\ndef\nghijkl", 200)));
    assert!(Arc::ptr_eq(&display("abc def ghijkl", 40), &display("abc def\nghijkl", 200)));
    assert!(Arc::ptr_eq(&display("abcdefgh", 24), &display("abcd\nefgh", 200)));
    assert_eq!(display("abc", 1).picture.height, 3 * 9 + 2);
    assert_eq!(warned("a\nb\nc\nd\ne".into()), ["Long text is shortened in this preview."]);
    let complex = Tag::map([("text", "a".into()), ("extra", Tag::list(vec!["b".into()]))]);
    assert_eq!(warned(complex), ["Complex text components may be incomplete."]);
    // Lines from before 1.21.5 are JSON inside text.
    let old = f.tile(id, &sign(&["\"Hello\"", "\"\"", "{\"text\":\"\"}", "\"\""]));
    assert!(Arc::ptr_eq(old.surfaces[0].decal.as_ref().unwrap(), decal));
}
#[test]
fn banners() {
    let f = bare();
    let id = block("white_banner");
    assert!(f.tile(id, &banner(&[])).surfaces.is_empty(), "plain cloth needs no picture");
    let crossed = f.tile(id, &banner(&[("cross", "blue")]));
    assert_eq!(crossed.surfaces.len(), 2);
    let (front, back) = (&crossed.surfaces[0], &crossed.surfaces[1]);
    assert_eq!(front.face.normal, -back.face.normal);
    let picture = &front.decal.as_ref().unwrap().picture;
    assert_eq!((picture.width, picture.height), (40, 80));
    assert_eq!((rgb(picture, 1, 1), rgb(picture, 20, 40)), ([0x3c, 0x44, 0xaa], [0x3c, 0x44, 0xaa]));
    assert_eq!(rgb(picture, 20, 4), [0xf9, 0xff, 0xfe]);
    assert_eq!(f.banner(id, &banner(&[("cross", "blue")])).picture, *picture);
}
#[test]
fn stands() {
    let f = bare();
    let mut e = object("armor_stand", [0.5, 0.0, 0.5]);
    let whole = piece(&f, &e).bounds().unwrap();
    assert!((whole.1.y - 30.0 / 16.0).abs() < 1e-5 && whole.0.y == 0.0);
    e.set("Small", true);
    assert!((piece(&f, &e).bounds().unwrap().1.y - 15.0 / 16.0).abs() < 1e-5);
    e.set("Small", false).set("Invisible", true);
    assert!(piece(&f, &e).surfaces.is_empty());
    // Armor stays when the stand is invisible, one box for each limb.
    let boxes = |slot: &str, id: &str| {
        let mut e = e.clone();
        e.set("equipment", Tag::map([(slot, item(id))]));
        piece(&f, &e).surfaces.len() / 6
    };
    assert_eq!(boxes("head", "iron_helmet"), 1);
    assert_eq!(boxes("chest", "iron_chestplate"), 3);
    assert_eq!(boxes("legs", "golden_leggings"), 3);
    assert_eq!(boxes("feet", "leather_boots"), 2);
    assert_eq!(boxes("chest", "elytra"), 0);
}
#[test]
fn items_show_their_front() {
    // As the client's own files show these two.
    let shown = r#"{"display":{"fixed":{"rotation":[0,180,0],"scale":[0.5,0.5,0.5]}}}"#;
    let f = pack(&[
        ("assets/minecraft/models/item/chest.json", shown.into()),
        ("assets/minecraft/models/item/piglin_head.json", shown.into()),
    ]);
    // Behind the item are the six sides each of the frame and its four bars.
    let hung = |id: &str| piece(&f, &frame(Pos::Z, 3, id)).surfaces[30..].to_vec();
    let names = |id: &str| -> Vec<String> {
        hung(id).iter().map(|s| f.look().tile_name(s.face.texture).unwrap().0.to_owned()).collect()
    };
    for (id, skin) in [
        ("piglin_head", "piglin/piglin"),
        ("player_head", "player/wide/steve"),
        ("dragon_head", "enderdragon/dragon#0,0"),
        ("copper_golem_statue", "copper_golem/copper_golem"),
    ] {
        assert!(names(id).iter().any(|n| n.ends_with(skin)), "{id}: {:?}", names(id));
    }
    // The lock of a chest and the snout of a piglin stick out toward the room.
    for id in ["chest", "piglin_head"] {
        let depths = || hung(id).into_iter().flat_map(|s| s.face.p).map(|p| p.z - 0.06325);
        let (out, back) = (depths().fold(f32::MIN, f32::max), -depths().fold(f32::MAX, f32::min));
        assert!(out > back + 0.01, "{id}: {out} {back}");
    }
}
#[test]
fn a_font_with_endless_letters_is_left_out() {
    let font = r#"{"providers":[{"type":"bitmap","file":"font/wide.png","height":32,"chars":["a"]}]}"#;
    let wide = strata_picture::png(&Picture { width: 40_000, height: 1, rgba: vec![255; 160_000] }).unwrap();
    let f = pack(&[
        ("assets/minecraft/font/default.json", font.into()),
        ("assets/minecraft/textures/font/wide.png", wide),
    ]);
    let id = block("oak_sign[rotation=0]");
    let words = |f: &Furnisher| f.tile(id, &sign(&["a"])).surfaces[0].decal.clone().unwrap().picture.clone();
    assert_eq!(words(&f), words(&bare()));
}
#[test]
fn odd_data_only_warns() {
    let f = bare();
    let warned = |e: &Tag| f.object(e).unwrap().1.warnings.clone();
    let mut e = display("block_display", [0.0; 3]);
    assert_eq!(warned(&e), ["A display is missing its block state."]);
    // A block from a mod is a plain cube.
    e.set("block_state", Tag::map([("Name", "some_mod:lamp".into())]));
    assert_eq!((piece(&f, &e).surfaces.len(), warned(&e).len()), (6, 0));
    let mut e = display("text_display", [0.0; 3]);
    e.set("text", "a").set("billboard", "center");
    assert_eq!(warned(&e), ["Billboards use their fixed orientation in this preview."]);
    let cow = object("cow", [0.0; 3]);
    let other = "Some object types have no 3D preview. Enable object labels to locate them.";
    assert_eq!(warned(&cow), [other]);
    assert!(f.object(&Tag::map([("id", "minecraft:cow".into())])).is_none());
    // Numbers no picture can hold leave nothing to draw, and nothing breaks.
    for bad in [f64::NAN, f64::INFINITY, 1e38, 0.0] {
        let mut e = display("item_display", [0.5; 3]);
        e.set("item", item("apple")).set("Rotation", floats(&[bad, bad]));
        e.get_mut("transformation").unwrap().set("scale", floats(&[bad, 1.0, bad]));
        let mut w = world(&[(Pos::ZERO, "stone")]);
        w.begin("Odd");
        w.entities_mut().push(e);
        w.commit();
        assert!(render(&f, &w, Area::at(Pos::ZERO), View::Turn(0), (64, 64)).is_ok());
    }
}
#[test]
fn the_survey_shows_where_the_design_leaves_it() {
    let f = bare();
    let (a, b, c) = (Pos::ZERO, Pos::new(2, 0, 0), Pos::new(4, 0, 0));
    let mut terrain = World::default();
    terrain.begin("Site");
    for p in [a, b, c] {
        terrain.put_with(p, block("oak_sign"), Some(Arc::new(sign(&["Here"])))).unwrap();
    }
    let stand = |x: f64, id: i32| {
        let mut e = object("armor_stand", [x, 0.0, 3.5]);
        e.set("UUID", Tag::Ints(vec![id; 4]));
        e
    };
    terrain.entities_mut().extend([stand(0.5, 1), stand(0.5, 2), stand(1.5, 3)]);
    terrain.commit();
    let survey = Survey { terrain, ..Survey::default() };
    let mut w = world(&[(a, "stone")]);
    w.begin("Clear");
    w.intent.mark(Area::at(b), true, "Clear").unwrap();
    // The design keeps one of the two equal stands.
    w.entities_mut().push(stand(0.5, 9));
    w.commit();
    let scene = f.scene(&w, Some(&survey), Area::new(Pos::ZERO, Pos::new(9, 9, 9)));
    let found: Vec<_> = scene.pieces.iter().map(|p| (p.source, p.at)).collect();
    assert_eq!(
        found,
        [
            (Source::SurveyTile, c),
            (Source::SurveyObject(1), Pos::new(0, 0, 3)),
            (Source::SurveyObject(2), Pos::new(1, 0, 3)),
            (Source::Object(0), Pos::new(0, 0, 3)),
        ]
    );
}
#[test]
fn packs_change_items() {
    let red = pack(&[("assets/minecraft/textures/item/apple.png", plain_png(16, [255, 0, 0, 255]))]);
    let picture = |f: &Furnisher| {
        let mut w = world(&[(Pos::ZERO, "stone")]);
        w.begin("Hang");
        w.entities_mut().push(frame(Pos::Z, 3, "apple"));
        w.commit();
        see(f, &w, Area::new(Pos::ZERO, Pos::Z), SOUTH, 100)
    };
    let shown = picture(&red);
    let [r, g, b] = rgb(&shown, 50, 50);
    assert!(r > 200 && g < 20 && b < 20);
    assert_ne!(shown, picture(&bare()));
}
#[test]
fn a_client_gives_items_their_own_look() {
    let Some(f) = client() else { return };
    // A handheld item takes "fixed" from its grandparent, so its picture is not mirrored.
    let show = |id: &str| {
        let mut e = frame(Pos::ZERO, 3, id);
        e.set("Invisible", true);
        piece(&f, &e)
    };
    let sword = show("diamond_sword");
    let front = sword.surfaces.iter().find(|s| s.face.normal.z > 0.9).unwrap();
    assert!(front.face.uv[0].x < front.face.uv[1].x);
    // Grass is green, a chest is a box with a lid and a lock, and a shield is no sprite.
    let name = |p: &Piece| f.look().tile_name(p.surfaces[0].face.texture).unwrap().1;
    assert_eq!(name(&show("short_grass")), Some([0x94, 0xd5, 0x55]));
    assert_eq!(name(&show("leather_boots")), Some([0xa0, 0x65, 0x40]));
    assert_eq!(show("chest").surfaces.len(), 18);
    assert_eq!(show("shield").surfaces.len(), 12);
    // The game picks another model for a trident in the hand than for one in a frame.
    assert!(show("trident").warnings.is_empty());
    let mut stand = object("armor_stand", [0.5, 0.0, 0.5]);
    stand.set("equipment", Tag::map([("mainhand", item("trident"))]));
    assert!(!piece(&f, &stand).warnings.is_empty());
}
