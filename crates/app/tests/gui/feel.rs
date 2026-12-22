//! How it feels in the hand: every key, count and click arrives where it belongs.

use super::{Robot, floor, part, robot};
use egui::{Event, Key, Modifiers, PointerButton};
use glam::DVec2;

const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };

#[test]
fn keys_of_other_keyboards() {
    let mut r = floor();
    let at = part(&r, 0.5, 0.5);
    r.move_to(at);
    // Z on a French keyboard sits where W is on an American one.
    let eye = r.ed.eye();
    r.key_at(Key::Z, Key::W, true);
    r.steps(75);
    r.key_at(Key::Z, Key::W, false);
    r.steps(2);
    let flown = r.ed.eye().distance(eye);
    assert!((2.0..=6.0).contains(&flown), "{flown}");
    let rests = r.ed.eye();
    r.steps(20);
    assert_eq!(r.ed.eye(), rests);

    // A slot while Shift is down, which makes other signs of the digits.
    r.hold(SHIFT);
    r.key_at(Key::Exclamationmark, Key::Num3, true);
    r.hold(Modifiers::NONE);
    r.key_at(Key::Num3, Key::Num3, false);
    assert_eq!(r.ed.tools.slot, 2);
    // Shift+7 is a slash on many keyboards, and it searches every time.
    for _ in 0..2 {
        assert!(!r.typing());
        r.hold(SHIFT);
        r.key_at(Key::Slash, Key::Num7, true);
        r.hold(Modifiers::NONE);
        r.key_at(Key::Num7, Key::Num7, false);
        r.steps(2);
        assert!(r.typing(), "the search has the keys");
        r.key("Escape");
        r.step();
    }
    assert_eq!(r.ed.tools.slot, 2);
    // While flying forward and down it is the seventh slot.
    r.key_state(Key::W, true);
    r.hold(SHIFT);
    r.key_at(Key::Slash, Key::Num7, true);
    r.key_at(Key::Slash, Key::Num7, false);
    r.hold(Modifiers::NONE);
    r.key_state(Key::W, false);
    assert!(!r.typing());
    assert_eq!(r.ed.tools.slot, 6);
}

#[test]
fn play_takes_a_slot_while_sneaking() {
    let mut r = floor();
    r.key("F6");
    r.steps(3);
    r.hold(SHIFT);
    for (sign, digit, slot) in
        [(Key::Quote, Key::Num2, 1), (Key::Slash, Key::Num7, 6), (Key::Quote, Key::Num2, 1)]
    {
        r.key_at(sign, digit, true);
        r.key_at(sign, digit, false);
        assert_eq!((r.ed.tools.slot, r.ed.dialogs.any()), (slot, false));
    }
    r.hold(Modifiers::NONE);
}

#[test]
fn the_window_never_zooms() {
    let mut r = robot();
    let before = r.ed.view_size();
    for key in ["Ctrl+Plus", "Ctrl+Plus", "Ctrl+Minus", "Ctrl+0"] {
        r.key(key);
        assert_eq!(r.ed.view_size(), before);
    }
}

/// The mouse moves on while the press waits for its frame.
#[test]
fn a_turn_begins_with_the_press() {
    let mut r = floor();
    let at = part(&r, 0.5, 0.5);
    r.move_to(at);
    let yaw = r.ed.tools.camera.yaw;
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Middle,
        pressed,
        modifiers: Modifiers::NONE,
    };
    r.push(button(true));
    r.turn(DVec2::new(40.0, 0.0));
    let first = r.ed.tools.camera.yaw - yaw;
    assert!(first != 0.0);
    r.turn(DVec2::new(40.0, 0.0));
    let second = r.ed.tools.camera.yaw - yaw;
    assert!((second - first * 2.0).abs() < 1e-9);
    r.push(button(false));
    r.step();
    r.turn(DVec2::new(40.0, 0.0));
    assert_eq!(r.ed.tools.camera.yaw - yaw, second);
}

#[test]
fn a_long_list_starts_at_the_choice() {
    let mut r = robot();
    let stone = strata_core::block("stone");
    (0..300).for_each(|y| r.ed.world.put(strata_core::Pos::new(0, y, 0), stone).unwrap());
    r.ed.world.commit();
    r.key("Ctrl+L");
    r.wait();
    let shown = |r: &strata::gui::Robot| -> Vec<i32> {
        r.names().iter().filter_map(|n| n.strip_prefix("Y = ")?.parse().ok()).collect()
    };
    r.click("layerChoice");
    r.steps(3);
    r.click(&format!("Y = {}", shown(&r)[3]));
    r.wait(); // The list names the level that the map shows.
    r.click("layerChoice");
    r.steps(3);
    assert!((8..=16).contains(&shown(&r).len()), "only the rows in sight are drawn: {:?}", shown(&r));
    // It stays where it was scrolled to, also when a button is let go.
    r.move_to(r.place(&format!("Y = {}", shown(&r)[5])).center());
    (0..20).for_each(|_| r.wheel(-1.0));
    r.steps(30);
    let there = shown(&r);
    r.button(PointerButton::Middle, true);
    r.button(PointerButton::Middle, false);
    r.steps(5);
    assert_eq!(shown(&r), there);
    let far = there[4];
    r.click(&format!("Y = {far}"));
    r.wait();
    r.click("layerChoice");
    r.steps(3);
    assert!(shown(&r)[2..].contains(&far), "{far} {:?}", shown(&r));
}

#[test]
fn tab_stops_only_where_keys_do_something() {
    let mut r = floor();
    let around = |r: &mut strata::gui::Robot| {
        let mut stops: Vec<egui::Rect> = Vec::new();
        loop {
            r.key("Tab");
            let (name, place) = r.focused().expect("something has the keys");
            assert!(place.area() < 100_000.0, "{name} is only a background: {place}");
            if stops.contains(&place) {
                assert_eq!(stops[0], place, "Tab goes round");
                return stops.len();
            }
            stops.push(place);
        }
    };
    assert!(around(&mut r) > 40);
    r.key("Esc");
    r.key("Tab");
    r.key("E");
    assert_eq!(r.ed.tools.tool().name(), "Erase", "the keys of the tools work all the same");
    r.key("Esc");
    r.key("Ctrl+A");
    for (id, count) in [("modeling", 14), ("resizeArchitecture", 6), ("setClip", 3)] {
        r.run_command(id);
        r.wait();
        let found = around(&mut r);
        assert!(found >= count, "{id} has {found} stops");
        r.key("Esc");
        assert_eq!(r.ed.dialogs.top(), None);
    }
}

#[test]
fn an_explanation_leaves_the_arrows_of_a_number_alone() {
    let mut r = floor();
    r.ed.choose_tool(strata_edit::Tool::Build);
    r.steps(2);
    r.move_to(r.place("brushSize").left_center() + egui::vec2(14.0, 0.0));
    r.steps(180);
    let size = r.ed.tools.settings.brush.radius;
    r.click("brushSize+");
    assert_eq!(r.ed.tools.settings.brush.radius, size + 1);
    r.move_to(r.place("brushSize").left_center() + egui::vec2(14.0, 0.0));
    r.steps(180);
    r.click("brushSize-");
    assert_eq!(r.ed.tools.settings.brush.radius, size);
}

/// A laptop of 1920 × 1080 at 175 % has less room than the window wants.
#[test]
fn a_small_screen_shows_the_build() {
    let mut r = floor();
    let (width, height, scale) = (1097.0, 570.0, 1.75);
    r.resize(width, height, scale);
    let tools = &r.ed.tools;
    let center = tools.camera.view(&tools.planes).project([2.5, 1.0, 3.5].into()).expect("in view");
    let at = center / r.ed.view_size().1;
    let at = r.view().min + egui::vec2(at.x as f32, at.y as f32);
    assert!(at.x < width && at.y < height, "{at}");
    r.move_to(at);
    assert_eq!(r.ed.tools.aim().focus, strata_core::Pos::new(2, 1, 3));
    r.move_to(egui::pos2(4.0, 4.0));
    let Some(picture) = super::picture(&mut r, "small") else { return };
    let i = ((at.y * scale) as usize * picture.width as usize + (at.x * scale) as usize) * 4;
    let [red, green, blue] = [0, 1, 2].map(|c| picture.rgba[i + c]);
    assert!(red > 90 && red.abs_diff(blue) < 25 && green > 90, "stone, not {red} {green} {blue}");
}

/// Strata draws only while something moves, also when the preview was just about to appear.
#[test]
fn a_resting_preview_costs_nothing() {
    let rests = |r: &mut Robot, what: &str| {
        let frames = (0..90).find(|_| {
            r.step();
            r.idle
        });
        assert!(frames.is_some(), "{what} goes on");
    };
    let mut r = floor();
    let (ground, top) = (part(&r, 0.15, 0.85), part(&r, 0.5, 0.45));
    r.move_to(ground);
    rests(&mut r, "a hover");
    r.move_to(top);
    assert!(r.ed.tools.strength() < 1.0 && !r.idle, "another height waits");
    rests(&mut r, "the fade");
    assert_eq!(r.ed.tools.strength(), 1.0);
    r.click_at(top, PointerButton::Secondary);
    assert!(!r.idle, "the new block flashes");
    rests(&mut r, "a click");
    for keys in ["F1", "F6"] {
        let mut r = floor();
        r.move_to(ground);
        r.steps(3);
        r.move_to(top);
        r.key(keys);
        rests(&mut r, keys);
    }
}

#[test]
fn a_field_with_the_keys_follows_what_others_set() {
    let mut r = floor();
    r.click("workplaneCoordinate");
    r.text("12");
    assert_eq!(r.ed.tools.planes.depth(), 12);
    r.steps(3);
    r.ed.tools.planes.set_depth(-3);
    r.steps(2);
    r.key("ArrowUp");
    assert_eq!(r.ed.tools.planes.depth(), -2);
    r.ed.tools.planes.set_depth(7);
    r.steps(2);
    r.key("Enter");
    assert_eq!(r.ed.tools.planes.depth(), 7, "leaving the field brings nothing old back");
    // The number is selected again, so typing replaces it.
    r.click("workplaneCoordinate");
    r.ed.tools.planes.set_depth(5);
    r.steps(2);
    r.text("40");
    r.key("Enter");
    assert_eq!(r.ed.tools.planes.depth(), 40);
}

#[test]
fn f_on_a_slot_keeps_a_favorite() {
    let mut r = floor();
    while r.focused().is_none_or(|(name, _)| name != "slot3") {
        r.key("Tab");
    }
    r.ed.tools.camera.target.x += 5.0;
    let (block, camera) = (r.ed.tools.hotbar[2], r.ed.tools.camera);
    let favorite = |r: &Robot| strata::gui::blocks::is_favorite(&r.ed, block);
    assert!(!favorite(&r));
    r.key("F");
    assert!(favorite(&r));
    r.key("F");
    assert!(!favorite(&r));
    r.steps(30);
    assert_eq!(r.ed.tools.camera.target, camera.target, "the view stays");
    r.key("Esc");
    r.key("F");
    r.steps(30);
    assert!(!favorite(&r) && r.ed.tools.camera.target != camera.target, "elsewhere F fits the build");
}

#[test]
fn a_button_let_go_in_another_window_is_let_go() {
    let mut r = floor();
    r.key("B");
    let slider = r.place("brushRadius");
    let along = |part: f32| slider.min + slider.size() * egui::vec2(part, 0.5);
    r.move_to(along(0.05));
    r.button(PointerButton::Primary, true);
    r.move_to(along(0.5));
    let radius = |r: &Robot| r.ed.tools.settings.brush.radius;
    let half = radius(&r);
    assert!((10..15).contains(&half), "{half}");
    r.focus(false);
    r.focus(true);
    assert_eq!(radius(&r), half, "it stays where it was dragged");
    r.move_to(along(0.9));
    assert_eq!(radius(&r), half, "nothing is held any more");
    // Leaving while a button is down does not press it.
    let undo = r.ed.world.revision;
    r.ed.apply("Block", |w| w.put(strata_core::Pos::new(0, 1, 0), strata_core::block("stone")));
    let now = r.ed.world.revision;
    assert_ne!(undo, now);
    r.steps(2);
    r.move_to(r.place("undo").center());
    r.button(PointerButton::Primary, true);
    r.focus(false);
    assert_eq!(r.ed.world.revision, now);
    r.focus(true);
    r.click("undo");
    assert_eq!(r.ed.world.revision, undo);
}

#[test]
fn commands_go_by_what_is_written_on_a_key() {
    let mut r = floor();
    let before = r.ed.world.revision;
    r.ed.apply("Block", |w| w.put(strata_core::Pos::new(0, 1, 0), strata_core::block("stone")));
    let after = r.ed.world.revision;
    let ctrl = |r: &mut Robot, key, place| {
        r.hold(Modifiers::COMMAND | Modifiers::CTRL);
        r.key_at(key, place, true);
        r.key_at(key, place, false);
        r.hold(Modifiers::NONE);
        r.steps(2);
    };
    // German: Z and Y trade places. French: A and Q, Z and W.
    ctrl(&mut r, Key::Z, Key::Y);
    assert_eq!(r.ed.world.revision, before, "German undo");
    ctrl(&mut r, Key::Y, Key::Z);
    assert_eq!(r.ed.world.revision, after, "German redo");
    ctrl(&mut r, Key::Z, Key::W);
    assert_eq!(r.ed.world.revision, before, "French undo");
    assert!(r.ed.world.selection.is_none());
    ctrl(&mut r, Key::A, Key::Q);
    assert!(r.ed.world.selection.is_some(), "French select all");
}
#[test]
fn a_dialog_ends_a_flight() {
    let mut r = floor();
    let eye = |r: &Robot| r.ed.tools.camera.target;
    r.key_state(Key::W, true);
    r.steps(10);
    let a = eye(&r);
    r.steps(5);
    assert_ne!(a, eye(&r), "flies");
    r.run_command("cameraSettings");
    r.steps(3);
    let b = eye(&r);
    r.steps(30);
    assert_eq!(b, eye(&r), "a dialog stops it");
    r.key("Escape");
    assert_eq!(r.ed.dialogs.top(), None);
    r.key_state(Key::W, false);
    r.key_state(Key::W, true);
    r.steps(5);
    r.focus(false);
    let c = eye(&r);
    assert_ne!(b, c, "flies again");
    r.focus(true);
    r.steps(20);
    assert_eq!(c, eye(&r), "nothing sticks");
}

#[test]
fn a_dialog_ends_a_stroke_and_a_turn() {
    for button in [PointerButton::Secondary, PointerButton::Middle] {
        let mut r = floor();
        let at = part(&r, 0.4, 0.6);
        r.move_to(at);
        r.button(button, true);
        r.move_to(part(&r, 0.45, 0.6));
        r.turn(glam::DVec2::new(30.0, 0.0));
        r.run_command("cameraSettings");
        r.steps(3);
        let state = |r: &Robot| (r.ed.world.count, r.ed.tools.camera.yaw);
        let now = state(&r);
        r.move_to(part(&r, 0.6, 0.6));
        r.turn(glam::DVec2::new(30.0, 0.0));
        assert_eq!(state(&r), now, "{button:?} behind the dialog");
        r.button(button, false);
        r.key("Escape");
        assert_eq!(r.ed.dialogs.top(), None);
        r.move_to(part(&r, 0.3, 0.6));
        r.turn(glam::DVec2::new(30.0, 0.0));
        assert_eq!(state(&r), now, "{button:?} after the dialog");
        // The next press works at once.
        r.button(button, true);
        r.turn(glam::DVec2::new(30.0, 0.0));
        r.button(button, false);
        assert_ne!(state(&r), now, "{button:?} again");
    }
}

#[test]
fn quick_clicks_all_count() {
    let mut r = floor();
    let pos = part(&r, 0.5, 0.5);
    r.move_to(pos);
    let before = r.ed.world.count;
    let click = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    // A double click between two pictures, then one that is spread over them.
    [true, false, true, false].iter().for_each(|p| r.push(click(*p)));
    r.step();
    assert_eq!(r.ed.world.count, before + 2);
    for pressed in [true, false, true, false] {
        r.push(click(pressed));
        r.step();
    }
    assert_eq!(r.ed.world.count, before + 4);
}
