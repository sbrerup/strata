//! Sheets of several views.

mod common;
use common::*;
use strata_core::{Area, Pos, block};
use strata_picture::render::{Pick, View, render};
use strata_picture::sheet::{Sheet, cut, review_frame};

#[test]
fn views_side_by_side() {
    let f = bare();
    let mut w = world(&[(Pos::ZERO, "stone"), (Pos::X, "oak_planks")]);
    let before = w.snapshot();
    put(&mut w, Pos::Y, block("gold_block"), None);
    let area = Area::new(Pos::ZERO, Pos::new(1, 1, 0));
    let views = [View::Turn(0), View::Side(4), View::Side(2)];
    let one = Sheet { world: &w, before: None, area, views: &views[..1] };
    assert_eq!((one.columns(), one.size()), (1, (840, 640)));
    assert_eq!(one.render(&f).unwrap(), render(&f, &w, area, views[0], (840, 640)).unwrap());
    let three = Sheet { world: &w, before: None, area, views: &views };
    assert_eq!((three.columns(), three.size()), (2, (1050, 800)));
    let pair = Sheet { world: &w, before: Some(&before), area, views: &views[1..] };
    assert_eq!((pair.columns(), pair.size()), (2, (1050, 800)));

    let sheet = pair.render(&f).unwrap();
    assert_eq!(sheet.warnings.len(), 1, "the same note only once");
    let part = |w, view| render(&f, w, area, view, (525, 400)).unwrap().picture;
    let panels = [part(&before, views[1]), part(&w, views[1]), part(&before, views[2]), part(&w, views[2])];
    let mut captions = [0; 4];
    for y in 0..800 {
        for x in 0..1050 {
            let i = (y / 400 * 2 + x / 525) as usize;
            let (px, py) = (x % 525, y % 400);
            let (now, plain) = (rgb(&sheet.picture, x, y), rgb(&panels[i], px, py));
            if (x == 525) || y == 400 {
                assert_eq!(now, [0x36, 0x40, 0x4d], "{x} {y}");
            } else if now != plain {
                assert!((13..200).contains(&px) && (8..28).contains(&py), "{x} {y}");
                captions[i] += 1;
            }
        }
    }
    assert!(captions.iter().all(|n| *n > 100), "{captions:?}");
    // The draft has its own color.
    assert!(sheet.picture.rgba.chunks(4).any(|c| c[1] > 200 && c[0] < 140));

    // Gold stands on the stone in the draft only.
    let (found, _) = pair.pick(&f, &[[525 + 170, 110], [170, 110], [5, 405]]).unwrap();
    let gold = Pick::Block { at: Pos::Y, normal: glam::Vec3::Z };
    assert_eq!((found[0].pick, found[0].before, found[0].view), (gold, false, views[1]));
    assert_eq!((found[1].pick, found[1].before), (Pick::Nothing, true));
    assert_eq!((found[2].pick, found[2].view), (Pick::Nothing, views[2]));
    let outside = three.pick(&f, &[[0, 0], [600, 500]]).unwrap_err().to_string();
    assert_eq!(outside, "pixels[1] is outside the rendered views. Use coordinates from the whole PNG.");
    assert!(three.pick(&f, &[[1050, 10]]).is_err());
    assert_eq!(Sheet::usual_views(true), [View::Turn(0), View::Turn(2)]);
}
#[test]
fn frames_for_a_review() {
    // A mural over most of a wall shows the whole wall, a lamp only its surroundings.
    let mut w = world(&[]);
    w.begin("Wall");
    for p in Area::new(Pos::ZERO, Pos::new(39, 19, 9)).cells() {
        w.put(p, block("stone")).unwrap();
    }
    w.commit();
    let whole = w.bounds();
    let mural = Area::new(Pos::new(2, 2, 9), Pos::new(35, 15, 9));
    assert_eq!(review_frame(&w, mural).unwrap(), whole);
    let lamp = Area::at(Pos::new(20, 19, 5));
    let near = Area::new(Pos::new(18, 17, 3), Pos::new(22, 19, 7));
    assert_eq!(review_frame(&w, lamp).unwrap(), near);
    let outside = Area::new(Pos::new(-1, 0, 0), Pos::new(39, 19, 9));
    assert_eq!(review_frame(&w, outside).unwrap(), outside);
    assert_eq!(review_frame(&world(&[]), Area::EMPTY).unwrap(), Area::EMPTY);

    assert_eq!(cut(whole, 4).unwrap().hi, Pos::new(39, 4, 9));
    assert_eq!(cut(whole, 90).unwrap(), whole);
    let below = cut(whole, -1).unwrap_err().to_string();
    assert_eq!(below, "cut_y must include at least the lowest layer of the requested area.");
}
