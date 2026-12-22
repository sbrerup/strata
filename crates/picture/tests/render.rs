//! Pictures without a client, so that they are the same on every computer.

mod common;
use common::*;
use glam::Vec3;
use serde_json::json;
use strata_core::{Area, DIRS, Pos, World, block};
use strata_picture::Furnisher;
use strata_picture::render::{BACKGROUND, Pick, SIDES, View, export_picture, pick, render};

const AT: Pos = Pos::new(-17, 91, 33);

fn cell(pick: Pick) -> Option<Pos> {
    match pick {
        Pick::Block { at, .. } => Some(at),
        _ => None,
    }
}

#[test]
fn halves_keep_their_place() {
    let f = bare();
    let area = Area::at(AT);
    let lower = world(&[(AT, "oak_slab[type=bottom]")]);
    let upper = world(&[(AT, "oak_slab[type=top]")]);
    let (low, high) = (see(&f, &lower, area, SOUTH, 160), see(&f, &upper, area, SOUTH, 160));
    assert_eq!(rgb(&low, 80, 40), BACKGROUND);
    assert_ne!(rgb(&low, 80, 120), BACKGROUND);
    assert_ne!(rgb(&high, 80, 40), BACKGROUND);
    assert_eq!(rgb(&high, 80, 120), BACKGROUND);
    assert_eq!(cell(hit(&f, &upper, area, SOUTH, [80, 40])), Some(AT));
    assert_eq!(hit(&f, &upper, area, SOUTH, [80, 120]), Pick::Nothing);
}
#[test]
fn every_side_shows_its_face() {
    let (f, w) = (bare(), world(&[(AT, "stone")]));
    for (i, name) in SIDES.iter().enumerate() {
        let view = View::side(name).unwrap();
        let found = hit(&f, &w, Area::at(AT), view, [80, 80]);
        assert_eq!(found, Pick::Block { at: AT, normal: DIRS[i].as_vec3() }, "{name}");
    }
}
#[test]
fn no_seams_and_no_bleeding() {
    let f = bare();
    let (east, south) = (Pos::new(1, 0, 0), Pos::new(0, 0, 1));
    let pair = Area::new(AT, AT + south);
    let mut w = world(&[(AT, "stone"), (AT + east, "stone")]);
    let wall = see(&f, &w, Area::new(AT, AT + east), SOUTH, 160);
    assert!((16..144).all(|x| rgb(&wall, x, 80) != BACKGROUND));
    put(&mut w, AT + south, block("stone"), None);
    let front = see(&f, &w, Area::at(AT), SOUTH, 160);
    assert_eq!(see(&f, &w, pair, SOUTH, 160), front, "hidden blocks do not shine through");
    assert_eq!(cell(hit(&f, &w, pair, SOUTH, [80, 80])), Some(pair.hi));
    assert_eq!(cell(hit(&f, &w, pair, View::Side(5), [80, 80])), Some(AT));
    // Glass shows what is behind it, and the edge of the area cuts everything beyond.
    put(&mut w, AT + south, block("glass"), None);
    let through = see(&f, &w, pair, SOUTH, 160);
    put(&mut w, AT, strata_core::Id::AIR, None);
    assert_ne!(see(&f, &w, pair, SOUTH, 160), through);
    let empty = see(&f, &w, Area::at(AT), SOUTH, 160);
    assert!((0..160).all(|x| rgb(&empty, x, 80) == BACKGROUND));
}
#[test]
fn clear_texels_let_the_pointer_through() {
    let south = AT + Pos::new(0, 0, 1);
    let w = world(&[(AT, "stone"), (south, "red_stained_glass")]);
    for (alpha, want) in [(0, AT), (120, south)] {
        let glass = plain_png(16, [160, 170, 180, alpha]);
        let f = pack(&[("assets/minecraft/textures/block/red_stained_glass.png", glass)]);
        assert_eq!(cell(hit(&f, &w, Area::new(AT, south), SOUTH, [80, 80])), Some(want));
    }
}
#[test]
fn materials_are_told_apart_without_a_client() {
    let f = bare();
    let color = |id: &str| {
        let r = render(&f, &world(&[(AT, id)]), Area::at(AT), View::Side(2), (64, 64)).unwrap();
        let note = "No client assets found. Using built-in shapes and placeholder textures.";
        assert_eq!(r.warnings, [note]);
        rgb(&r.picture, 32, 32).map(i32::from)
    };
    let (oak, spruce, stone) = (color("oak_planks"), color("spruce_planks"), color("stone"));
    let (copper, red) = (color("oxidized_cut_copper"), color("red_concrete"));
    let lightness = |c: [i32; 3]| c.iter().max().unwrap() + c.iter().min().unwrap();
    assert!(lightness(oak) > lightness(spruce) && oak[0] > oak[2]);
    assert!(stone.iter().max().unwrap() - stone.iter().min().unwrap() < 20);
    assert!(copper[1] > copper[0] && red[0] > red[2] * 2);
}
#[test]
fn picks_agree_with_the_picture() {
    let f = bare();
    let mut w = World::default();
    w.begin("Steps");
    for p in Area::new(Pos::ZERO, Pos::new(11, 7, 9)).cells().filter(|p| p.y <= (p.x * 7 + p.z * 5) % 8) {
        let id = ["stone", "oak_slab", "glass", "oak_fence"][((p.x + p.y * 3 + p.z) % 4) as usize];
        w.put(p, block(id)).unwrap();
    }
    w.commit();
    let area = w.bounds();
    for view in [View::Turn(0), View::Turn(1), View::Turn(2), View::Turn(3), View::Side(2), View::Side(1)] {
        let picture = see(&f, &w, area, view, 160);
        let all: Vec<[u32; 2]> =
            (0..160).step_by(7).flat_map(|y| (0..160).step_by(7).map(move |x| [x, y])).collect();
        let (found, _) = pick(&f, &w, area, view, (160, 160), &all).unwrap();
        let mut hits = 0;
        for ([x, y], found) in all.into_iter().zip(found) {
            let empty = rgb(&picture, x, y) == BACKGROUND;
            // The edge of a face may cover part of a pixel whose middle it misses.
            assert!(found == Pick::Nothing || !empty, "{view:?} {x} {y} {found:?}");
            if let Pick::Block { at, normal } = found {
                assert!(!w.get(at).is_air() && normal.is_normalized());
                hits += 1;
            }
        }
        assert!(hits > 100, "{view:?} {hits}");
    }
}
#[test]
fn the_same_on_any_number_of_threads() {
    let f = bare();
    let mut w = World::default();
    w.begin("Hills");
    for p in Area::new(Pos::new(-20, 0, -20), Pos::new(40, 9, 25)).cells() {
        if p.y <= (p.x * p.x + p.z * 3).rem_euclid(10) {
            let id = ["stone", "water", "glass", "oak_stairs", "white_stained_glass"];
            w.put(p, block(id[(p.x + p.y + p.z).rem_euclid(5) as usize])).unwrap();
        }
    }
    w.commit();
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| see(&f, &w, w.bounds(), View::Turn(1), 300))
    };
    let one = run(1);
    assert_eq!(one, run(5));
    assert_eq!(one, run(13));
}
#[test]
fn limits() {
    let f = bare();
    let error = |w: &World, area| render(&f, w, area, SOUTH, (64, 64)).unwrap_err().to_string();
    assert_eq!(error(&World::default(), Area::EMPTY), "Select a non-empty region to render.");
    let mut w = World::default();
    w.begin("Large");
    for p in Area::new(Pos::ZERO, Pos::new(99, 49, 100)).cells() {
        w.put(p, block("stone")).unwrap();
    }
    w.commit();
    assert_eq!(error(&w, w.bounds()), "Render a smaller region (up to 500,000 occupied cells).");
    let layer = Area::new(Pos::ZERO, Pos::new(99, 48, 100));
    assert!(render(&f, &w, layer, SOUTH, (64, 64)).is_ok());
    let (picture, notes) = export_picture(&f, &w, w.bounds());
    assert!(picture.is_none());
    assert_eq!(notes, ["No thumbnail for designs over 500,000 blocks."]);

    let mut w = World::default();
    w.begin("Many");
    let states = strata_core::block::registry().keys().filter(|n| *n != "air").map(|n| block(n));
    for (i, id) in states.take(1025).enumerate() {
        w.put(Pos::new(i as i32 % 40, 0, i as i32 / 40), id).unwrap();
    }
    w.commit();
    assert_eq!(error(&w, w.bounds()), "Render a region with fewer distinct block states.");
}
#[test]
fn export_pictures() {
    let f = bare();
    assert_eq!(export_picture(&f, &World::default(), Area::EMPTY), (None, vec![]));
    let w = world(&[(AT, "stone"), (AT + Pos::X, "torch")]);
    let (picture, notes) = export_picture(&f, &w, w.bounds());
    assert_eq!(notes.len(), 1);
    let whole = render(&f, &w, w.bounds(), View::Turn(2), (512, 512)).unwrap();
    assert_eq!(picture, Some(whole.picture));
    let (none, notes) = export_picture(&f, &w, Area::EMPTY);
    assert_eq!(
        (none, notes),
        (None, vec!["No export thumbnail. Select a non-empty region to render.".into()])
    );
}
#[test]
fn views_from_json() {
    assert_eq!(View::from_json(&json!(3)).unwrap(), View::Turn(3));
    assert_eq!(View::from_json(&json!("north")).unwrap(), View::Side(5));
    assert_eq!(View::Side(5).to_json(), json!("north"));
    assert_eq!((View::Turn(1).caption(), View::Side(2).caption()), ("90°".into(), "top".into()));
    let text = |v| View::from_json(&v).unwrap_err().to_string();
    assert_eq!(text(json!("up")), "Choose an elevation from east, west, top, bottom, south, north.");
    assert_eq!(text(json!(4)), "Choose a rotation from 0 to 3 quarter-turns.");
}
#[test]
fn details_are_neither_cells_nor_lost() {
    let f = bare();
    let mut w = world(&[(AT, "stone")]);
    let mut stand = object("armor_stand", [-15.5, 91.0, 33.5]);
    stand.set("NoGravity", true);
    w.begin("Stand");
    w.entities_mut().push(stand);
    w.commit();
    let area = Area::new(AT, AT + Pos::new(1, 1, 0));
    // The stand has a head of wood, and beside it nothing.
    let found = pick(&f, &w, area, SOUTH, (160, 160), &[[117, 35], [148, 35], [40, 120]]).unwrap().0;
    assert_eq!(found, [Pick::Detail, Pick::Nothing, Pick::Block { at: AT, normal: Vec3::Z }]);
}
#[test]
fn one_furnisher_for_many_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Furnisher>();
}
