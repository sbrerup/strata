//! Light levels and the search for dark floors.

mod common;
use common::*;
use strata_core::{Area, Pos, World, block};
use strata_picture::light::{LightField, lamps, light_check, nearest_lamps};

fn floor(size: i32) -> World {
    let mut w = World::default();
    w.begin("Floor");
    for p in Area::new(Pos::ZERO, Pos::new(size - 1, 0, size - 1)).cells() {
        w.put(p, block("stone")).unwrap();
    }
    w.commit();
    w
}

#[test]
fn a_lamp_outside_the_selection_counts() {
    let f = bare();
    let mut w = floor(1);
    let report = light_check(f.look(), &w, w.bounds(), 1).unwrap();
    assert_eq!((report.checked, report.below, report.minimum), (1, 1, 0));
    assert_eq!(report.spots, [(0, Pos::new(0, 1, 0))]);
    let area = w.bounds();
    put(&mut w, Pos::new(3, 1, 0), block("torch"), None);
    let report = light_check(f.look(), &w, area, 1).unwrap();
    assert_eq!((report.checked, report.below, report.minimum), (1, 0, 11));
    assert!(report.spots.is_empty());
}
#[test]
fn walls_stop_light_and_glass_does_not() {
    let f = bare();
    // A tunnel along X, closed all around, with a lamp at one end.
    let wall = |middle: &str| {
        let mut w = World::default();
        w.begin("Tunnel");
        for p in Area::new(Pos::splat(-1), Pos::new(9, 1, 1)).cells() {
            let inside = p.y == 0 && p.z == 0 && (0..9).contains(&p.x);
            if !inside {
                w.put(p, block("stone")).unwrap();
            }
        }
        w.put(Pos::ZERO, block("glowstone")).unwrap();
        w.put(Pos::new(4, 0, 0), block(middle)).unwrap();
        w.commit();
        let field = LightField::new(f.look(), &w, None, Area::new(Pos::ZERO, Pos::new(8, 0, 0))).unwrap();
        (0..9).map(|x| field.level(Pos::new(x, 0, 0))).collect::<Vec<_>>()
    };
    assert_eq!(wall("glass"), [15, 14, 13, 12, 11, 10, 9, 8, 7]);
    assert_eq!(wall("stone"), [15, 14, 13, 12, 0, 0, 0, 0, 0]);
    assert_eq!(wall("tinted_glass"), [15, 14, 13, 12, 0, 0, 0, 0, 0]);
}
#[test]
fn against_a_plain_search() {
    // The same rule written as slowly and plainly as possible.
    let f = bare();
    let mut w = floor(12);
    w.begin("Rooms");
    for (i, p) in Area::new(Pos::Y, Pos::new(11, 4, 11)).cells().enumerate() {
        let id = match i * 7919 % 101 {
            0..18 => "stone",
            40 => "torch",
            60 => "soul_lantern",
            80 => "glowstone",
            _ => continue,
        };
        w.put(p, block(id)).unwrap();
    }
    w.commit();
    let area = w.bounds();
    let field = LightField::new(f.look(), &w, None, area).unwrap();
    let whole = area.grown(15);
    let opaque = |p: Pos| ["minecraft:stone", "minecraft:glowstone"].contains(&w.get(p).base());
    let own = |p: Pos| strata_picture::light::emission(w.get(p));
    let mut level = vec![0u8; whole.volume() as usize];
    whole.cells().for_each(|p| level[whole.index(p)] = own(p));
    for _ in 0..15 {
        for p in whole.cells().filter(|p| !opaque(*p)) {
            let near = strata_core::DIRS.iter().map(|d| p + *d).filter(|q| whole.has(*q));
            let best = near.map(|q| level[whole.index(q)]).max().unwrap().saturating_sub(1);
            let here = &mut level[whole.index(p)];
            *here = best.max(*here);
        }
    }
    assert!(whole.cells().all(|p| field.level(p) == level[whole.index(p)]));
}
#[test]
fn darkest_spots_first() {
    let f = bare();
    let mut w = floor(40);
    let area = w.bounds();
    put(&mut w, Pos::new(0, 1, 0), block("torch"), None);
    let r = light_check(f.look(), &w, area, 8).unwrap();
    // The torch stands on one of the cells.
    assert_eq!((r.checked, r.spots.len(), r.minimum), (1599, 200, 0));
    assert!(r.below > 200 && r.spots.iter().all(|(light, _)| *light == 0));
    let order: Vec<_> = r.spots.iter().map(|(_, p)| (p.y, p.z, p.x)).collect();
    assert!(order.is_sorted());
    assert_eq!(r.spots[0].1, Pos::new(14, 1, 0));
}
#[test]
fn limits() {
    let f = bare();
    let error = |area| light_check(f.look(), &World::default(), area, 8).unwrap_err().to_string();
    assert_eq!(error(Area::EMPTY), "Place some floor blocks or select a region first.");
    let large = Area::new(Pos::ZERO, Pos::new(400, 10, 400));
    assert_eq!(error(large), "Select a smaller floor or room to analyze the lighting.");
    let r = light_check(f.look(), &World::default(), Area::at(Pos::ZERO), 8).unwrap();
    assert_eq!((r.checked, r.below, r.minimum), (0, 0, 15));
}
#[test]
fn lamps_for_the_night() {
    let w = world(&[
        (Pos::new(0, 5, 0), "torch"),
        (Pos::new(3, 1, 0), "lantern"),
        (Pos::new(2, 1, 0), "stone"),
        (Pos::new(1, 1, 9), "furnace"),
    ]);
    let all = lamps(&w, None, w.bounds());
    assert_eq!(
        all.iter().map(|l| (l.at.to_array(), l.level)).collect::<Vec<_>>(),
        [([3.5, 1.5, 0.5], 15), ([0.5, 5.5, 0.5], 14)]
    );
    assert_eq!(nearest_lamps(all, glam::Vec3::new(0.0, 6.0, 0.0))[0].level, 14);
}
