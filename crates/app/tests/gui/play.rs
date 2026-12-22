//! Play and sounds.

use super::{picture, robot};
use egui::{Key, Modifiers, PointerButton, pos2};
use glam::{DVec2, DVec3};
use strata::gui::play::{Play, leave, pause, stand};
use strata::gui::{Editor, Robot};
use strata_core::format::Picture;
use strata_core::survey::{attach_survey, protect_area};
use strata_core::{Area, Id, Pos, World, block};
use strata_edit::brush::Brush;
use strata_edit::camera::Mode;
use strata_edit::mirror::Mirror;
use strata_edit::{Settings, Tool};

const LEFT: PointerButton = PointerButton::Primary;
const RIGHT: PointerButton = PointerButton::Secondary;

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn world(blocks: &[(Pos, &str)]) -> World {
    let mut w = World::default();
    for (p, name) in blocks {
        w.put(*p, block(name)).expect("a place");
    }
    w
}
/// A project in Play, with the pointer outside the view.
fn playing(w: World) -> Robot {
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.steps(2);
    r.key("F6");
    assert!(play(&r).locks_pointer());
    r
}
fn play(r: &Robot) -> &Play {
    r.ed.play.as_ref().expect("Play")
}
fn time(r: &mut Robot, seconds: f64) {
    r.steps((seconds * 150.0).round() as usize);
}
fn hold(r: &mut Robot, key: Key, seconds: f64) {
    r.key_state(key, true);
    time(r, seconds);
    r.key_state(key, false);
}
fn press(r: &mut Robot, button: PointerButton) {
    r.button(button, true);
    r.button(button, false);
}
fn face(r: &mut Robot, feet: (f64, f64, f64), pitch: f64) {
    stand(&mut r.ed, feet.into(), 0.0, pitch);
    r.step();
}
fn feet(r: &Robot) -> DVec3 {
    play(r).player().feet
}
fn eye(r: &Robot) -> DVec3 {
    play(r).view(DVec2::new(800.0, 600.0)).eye
}
fn aimed(r: &Robot) -> Option<(Pos, Id)> {
    play(r).target().aim.map(|a| (a.cell, a.id))
}
fn equip(r: &mut Robot, name: &str) {
    r.ed.equip(block(name));
    // Look again, as after a dialog.
    r.key("Escape");
    r.key("Escape");
}
fn prop(r: &Robot, p: Pos, key: &str) -> String {
    r.ed.world.get(p).prop(key).to_owned()
}

#[test]
fn the_editor_waits_unchanged_behind_play() {
    let mut r = robot();
    r.ed.load(World::default(), None).unwrap();
    r.ed.tools.planes.origin = at(0, -3, 0);
    r.ed.tools.planes.cut = true;
    r.ed.face(2);
    r.ed.choose_tool(Tool::Line);
    let all = Area::new(Pos::ZERO, Pos::splat(3));
    r.ed.world.selection = Some(all);
    r.ed.grid = false;
    r.ed.tools.settings = Settings {
        brush: Brush { radius: 3, round: false },
        connect: false,
        pair: false,
        mirror: Mirror { x: true, z: true, ..Default::default() },
        ..r.ed.tools.settings
    };
    // The first end of a line.
    let low = super::part(&r, 0.4, 0.8);
    r.click_at(low, LEFT);
    let anchor = r.ed.tools.anchor();
    assert!(anchor.is_some());
    let camera = r.ed.tools.camera;

    r.key("F6");
    let start = eye(&r);
    assert!(play(&r).player().flying && !r.ed.modified());
    assert!(r.names().iter().all(|n| n != "save"), "only the view: {:?}", r.names());
    assert_eq!(play(&r).target().aim.unwrap().id, Id::AIR);
    assert_eq!(aimed(&r).unwrap().0.y, -4, "the floor lies at the height of the plane");
    assert_eq!((strata::gui::play::ground(&r.ed), r.ed.grid), (-3, true));
    r.key("G");
    assert_eq!((aimed(&r), r.ed.grid, r.ed.world.count), (None, false, 0));
    assert_eq!(r.ed.note(), Some("Floor hidden"));
    r.key("G");
    assert_eq!(r.ed.note(), Some("Floor at Y -3"));
    assert_eq!(eye(&r), start);

    // A brush, mirrors and switched off joints do not count here.
    r.key("7");
    assert_eq!(r.ed.tools.slot, 6);
    equip(&mut r, "gold_block");
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, r.ed.world.selection), (1, Some(all)));
    r.key("F6");
    assert!(r.ed.play.is_none() && !r.ed.grid);
    let tools = &r.ed.tools;
    assert_eq!(tools.camera, camera);
    assert_eq!((tools.tool(), tools.anchor(), tools.planes.cut), (Tool::Line, anchor, true));
    let s = &tools.settings;
    assert_eq!((s.brush.radius, s.connect, s.pair, s.mirror.x, s.mirror.z), (3, false, false, true, true));
    assert_eq!((tools.slot, s.selected), (6, block("gold_block")));
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, 0);
}

#[test]
fn play_begins_at_the_block_under_the_pointer() {
    let mut r = super::floor();
    for (x, y) in [(0.5, 0.5), (0.45, 0.42), (0.56, 0.4)] {
        let there = super::part(&r, x, y);
        r.move_to(there);
        let hit = r.ed.tools.aim().hit.filter(|h| h.on_block()).expect("the floor");
        r.key("F6");
        let aim = play(&r).target().aim.expect("the same block");
        assert_eq!((aim.cell, aim.normal), (hit.cell, hit.normal));
        assert!((aim.distance - 4.3).abs() < 1e-6);
        r.key("F6");
    }
}

/// The slots grow from 47 to 55 points here, and no frame of Play may wait for pictures.
#[test]
fn the_larger_hotbar_is_ready_before_it_is_seen() {
    // Not the pictures that all tests share.
    let mut r = Robot::new(strata_assets::Assets::open(), 1200.0, 660.0, 1.0);
    r.steps(2);
    let made = |r: &Robot| {
        let look = r.ed.assets.look();
        r.ed.tools.hotbar.iter().filter(|id| look.made_icon(**id, 38).is_some()).count()
    };
    assert_eq!(made(&r), 0);
    r.key_state(Key::F6, true);
    assert!(r.ed.play.is_none(), "the window changes with the next frame");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while made(&r) < 9 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(made(&r), 9);
    r.key_state(Key::F6, false);
    assert!(play(&r).locks_pointer());
}

#[test]
fn walk_into_the_mill() {
    let mut r = Robot::new(super::assets(), 1366.0, 768.0, 1.0);
    let camera = r.ed.tools.camera;
    assert_eq!(camera.mode, Mode::Free);
    r.key("F6");
    assert!(!play(&r).player().flying, "a wide view starts on the ground");
    let mut most: f64 = 0.0;
    let mut walk = |r: &mut Robot, seconds: f64| {
        r.key_state(Key::W, true);
        let mut last = eye(r).y;
        for i in 0..((seconds + 0.25) * 150.0) as usize {
            if i == (seconds * 150.0) as usize {
                r.key_state(Key::W, false);
            }
            r.step();
            let y = eye(r).y;
            most = most.max((y - last).abs());
            last = y;
        }
    };
    walk(&mut r, 0.45);
    r.key_state(Key::Space, true);
    time(&mut r, 0.09);
    r.key_state(Key::Space, false);
    walk(&mut r, 1.58);
    let (door, id) = aimed(&r).expect("the door");
    assert_eq!(id.base(), "minecraft:spruce_door", "at {}", feet(&r));
    assert_eq!(play(&r).hint(), "Right   Open      Shift + Right   Place");
    press(&mut r, RIGHT);
    assert_eq!(prop(&r, door, "open"), "true");
    walk(&mut r, 1.35);
    assert!(feet(&r).z < 2.0 && (feet(&r).y - 6.0).abs() < 1e-6, "{}", feet(&r));
    // Not even on the steps is there a jolt.
    assert!(most < 0.12, "{most}");
    r.key("F6");
    assert_eq!(r.ed.tools.camera, camera);
    assert_eq!(prop(&r, at(-5, 6, 2), "open"), "true");
}

#[test]
fn blocks_appear_and_break_at_once() {
    let mut r = playing(World::default());
    let target = play(&r).target().clone();
    let aim = target.aim.expect("the floor");
    let cell = aim.cell + aim.normal;
    assert_eq!(target.place, Some((cell, r.ed.tools.settings.selected)));
    assert_eq!((target.cells.len(), play(&r).previews()), (1, true));
    assert!(play(&r).hint().starts_with("Right   Place on grid"));
    // On the press and in the same frame.
    r.button(RIGHT, true);
    assert_eq!((r.ed.world.count, play(&r).placed()[0].0), (1, cell));
    assert!(play(&r).swings() && play(&r).strength() < 0.25, "the new block can be seen");
    r.button(RIGHT, false);
    time(&mut r, 0.2);
    assert!(play(&r).placed().is_empty() && play(&r).previews());
    assert!(play(&r).strength() < 0.5);
    r.turn(DVec2::new(25.0, 0.0));
    assert_eq!(play(&r).strength(), 1.0, "turning away brings the preview back");
    r.turn(DVec2::new(-25.0, 0.0));

    r.button(LEFT, true);
    assert_eq!((r.ed.world.count, play(&r).chips() > 4), (0, true));
    r.button(LEFT, false);
    time(&mut r, 0.35);
    assert_eq!(play(&r).chips(), 0);
    assert!(!play(&r).moving(), "no frames at rest");
    r.key("Ctrl+Z");
    assert!(r.ed.note().unwrap().starts_with("Undid   ·   Break "));
    assert!(!r.ed.world.get(cell).is_air());

    // Reduced motion keeps the edit and leaves out the rest.
    r.ed.tools.settings.reduce_motion = true;
    press(&mut r, LEFT);
    assert_eq!((r.ed.world.count, play(&r).swings(), play(&r).chips()), (0, false, 0));
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, play(&r).placed().len()), (1, 0));
    r.key("Ctrl+Z");
    r.key("Ctrl+Y");
    assert!(r.ed.note().unwrap().starts_with("Redid   ·   Place "));
    r.key("F6");
    assert!(r.ed.tools.settings.reduce_motion && r.ed.world.count == 1);
}

#[test]
fn the_mouse_turns_exactly_and_nothing_sticks() {
    let mut r = playing(World::default());
    r.ed.tools.camera.sensitivity = 50;
    face(&mut r, (0.5, 0.0, 3.5), 0.48);
    let level = |r: &Robot| play(r).view(DVec2::new(800.0, 600.0)).forward;
    let start = eye(&r);
    for _ in 0..200 {
        r.turn(DVec2::new(1.0, 0.0));
    }
    let f = level(&r);
    assert!((f.x.atan2(-f.z) - 0.28).abs() < 1e-9, "{f}");
    r.turn(DVec2::new(-200.0, 100.0));
    let f = level(&r);
    assert!(f.x.abs() < 1e-9 && (f.y + (0.48_f64 + 0.14).sin()).abs() < 1e-9);
    assert_eq!(eye(&r), start);

    r.key("F7");
    assert!(play(&r).paused() && !play(&r).locks_pointer());
    r.fill("mouseSensitivity", "25");
    r.key("Enter");
    r.steps(2);
    assert_eq!((r.ed.tools.camera.sensitivity, play(&r).paused()), (25, false));
    assert_eq!(eye(&r), start);
    r.turn(DVec2::new(100.0, 0.0));
    assert!((level(&r).x.atan2(-level(&r).z) - 0.07).abs() < 1e-9);
    r.turn(DVec2::new(-100.0, 0.0));

    // Another window takes the keys while W is down.
    r.key_state(Key::W, true);
    time(&mut r, 0.12);
    let there = eye(&r);
    assert!(there.z < start.z - 0.1 && there.y == start.y, "W moves level");
    let count = r.ed.world.count;
    pause(&mut r.ed);
    time(&mut r, 0.2);
    r.click_at(pos2(500.0, 300.0), LEFT);
    assert!(!play(&r).paused(), "a click goes on");
    assert_eq!((eye(&r), r.ed.world.count), (there, count), "and does nothing else");
    time(&mut r, 0.2);
    assert_eq!(eye(&r), there, "no key is stuck");
    r.key_state(Key::W, false);

    for (go_on, key) in [("Escape", Key::D), ("Enter", Key::A)] {
        r.key_state(key, true);
        r.key("Escape");
        let there = eye(&r);
        time(&mut r, 0.1);
        assert!(play(&r).paused() && play(&r).player().flying && eye(&r) == there);
        assert!(r.find("playPaused").is_some());
        // Nothing else works meanwhile.
        r.key("3");
        r.wheel(1.0);
        r.key("E");
        assert!(r.ed.tools.slot == 0 && !r.ed.dialogs.any());
        r.key(go_on);
        time(&mut r, 0.1);
        assert!(!play(&r).paused() && eye(&r) == there);
        r.key_state(key, false);
    }
    r.key("Escape");
    r.key("F6");
    assert!(r.ed.play.is_none());
    assert_eq!(r.ed.tools.camera.sensitivity, 25, "a choice made in Play stays");
}

#[test]
fn walk_jump_fly_and_look() {
    let mut r = playing(World::default());
    face(&mut r, (0.5, 0.0, 3.5), 0.4);
    r.key("F");
    time(&mut r, 0.1);
    assert!(!play(&r).player().flying && play(&r).player().grounded);
    // A tap shorter than a frame still jumps.
    r.key_state(Key::Space, true);
    r.key_state(Key::Space, false);
    time(&mut r, 0.18);
    assert!(feet(&r).y > 0.8, "{}", feet(&r).y);
    time(&mut r, 0.6);
    assert_eq!(feet(&r).y, 0.0);
    r.key("Space");
    time(&mut r, 0.1);
    r.key("Space");
    assert!(play(&r).player().flying, "twice Space flies");
    hold(&mut r, Key::Space, 0.4);
    assert!(feet(&r).y > 1.5);
    r.hold(Modifiers::SHIFT);
    time(&mut r, 1.0);
    r.hold(Modifiers::NONE);
    assert_eq!(feet(&r).y, 0.0);

    // Ctrl runs, and its letters are no commands.
    let x = feet(&r).x;
    r.hold(Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
    hold(&mut r, Key::D, 0.15);
    r.hold(Modifiers::NONE);
    assert!(feet(&r).x - x > 0.5 && r.ed.play.is_some());
    let before = play(&r).view(DVec2::ONE).forward;
    hold(&mut r, Key::ArrowLeft, 0.5);
    let now = play(&r).view(DVec2::ONE).forward;
    assert!((before.with_y(0.0).angle_between(now.with_y(0.0)) - 0.9).abs() < 0.02);

    // Home, also after a fall.
    r.key("G");
    r.key("F");
    let mut fell = false;
    for _ in 0..1200 {
        r.step();
        fell |= r.ed.note() == Some("Flight enabled   ·   Home to return");
    }
    assert!(fell && play(&r).player().flying && feet(&r).y < -20.0);
    r.key("Home");
    assert!(play(&r).player().floor.is_some() && feet(&r).y > -1.0);
}

#[test]
fn slots_and_the_block_in_view() {
    let mut r = playing(world(&[(at(0, 0, 0), "gold_block")]));
    face(&mut r, (0.5, 0.0, 3.5), 0.4);
    let bar = r.ed.tools.hotbar;
    r.key("9");
    assert_eq!((r.ed.tools.slot, r.ed.tools.settings.selected), (8, bar[8]));
    r.wheel(-1.0);
    assert_eq!(r.ed.tools.slot, 0, "after the last comes the first");
    r.wheel(0.5);
    assert_eq!(r.ed.tools.slot, 0);
    r.wheel(0.5);
    assert_eq!(r.ed.tools.slot, 8);
    r.key("2");
    assert_eq!(play(&r).target().place.unwrap().1.base(), bar[1].base());
    press(&mut r, PointerButton::Middle);
    let gold = block("gold_block");
    assert_eq!((r.ed.tools.settings.selected, r.ed.tools.hotbar[r.ed.tools.slot]), (gold, gold));
    let slot = r.ed.tools.slot;
    r.key("5");
    press(&mut r, PointerButton::Middle);
    assert_eq!(r.ed.tools.slot, slot, "a block that is in a slot is found there");
    assert_eq!(r.ed.world.count, 1);
}

#[test]
fn hold_a_button() {
    let mut r = robot();
    r.ed.load(world(&[(at(0, 1, 0), "stone"), (at(0, 1, -3), "gold_block")]), None).unwrap();
    r.step();
    let c = &mut r.ed.tools.camera;
    c.mode = Mode::Free;
    (c.yaw, c.pitch) = (0.0, 0.0);
    c.target = DVec3::new(0.5, 1.62, 5.5 - c.distance);
    r.step();
    let near = r.ed.tools.camera.view(&r.ed.tools.planes).eye;
    r.key("F6");
    assert!(eye(&r).distance(near) < 1e-3, "free cam near a block goes on where it is");
    equip(&mut r, "stone");
    let aim = play(&r).target().aim.unwrap();
    assert_eq!((aim.cell, aim.normal), (at(0, 1, 0), at(0, 0, 1)));

    r.button(RIGHT, true);
    time(&mut r, 0.24);
    assert_eq!(r.ed.world.count, 3, "again after a quarter of a second");
    time(&mut r, 0.02);
    assert_eq!(r.ed.world.count, 4);
    time(&mut r, 0.8);
    r.button(RIGHT, false);
    let w = &r.ed.world;
    assert_eq!((w.count, w.get(at(0, 1, 4)), w.get(at(0, 1, 5))), (6, block("stone"), Id::AIR));
    r.button(LEFT, true);
    assert_eq!(play(&r).hint(), "Breaking   Stone     ·     Release to stop");
    assert!(!play(&r).previews());
    time(&mut r, 1.5);
    r.button(LEFT, false);
    r.step();
    assert_eq!((r.ed.world.count, aimed(&r)), (1, None), "the gold is out of reach");
    assert_eq!(play(&r).hint(), "Aim at a surface within reach");
    press(&mut r, RIGHT);
    assert_eq!(r.ed.note(), Some("Move closer or aim at a surface"));
}

#[test]
fn slabs_doors_and_the_body() {
    let mut r = playing(World::default());
    let down = std::f64::consts::FRAC_PI_2;
    face(&mut r, (0.5, 2.0, 0.5), down);
    equip(&mut r, "oak_slab");
    press(&mut r, RIGHT);
    assert_eq!(play(&r).target().aim.unwrap().point.y, 0.5, "the real height of a slab");
    let next = play(&r).target().place.unwrap();
    assert_eq!((next.0, next.1.prop("type")), (Pos::ZERO, "double"));
    assert_eq!(play(&r).hint(), "Left   Break      Right   Merge      Middle   Pick");
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, prop(&r, Pos::ZERO, "type")), (1, "double".into()));

    equip(&mut r, "oak_door");
    face(&mut r, (0.5, 2.0, 0.7), down);
    let target = play(&r).target();
    assert_eq!((target.issue, target.cells.len()), (Some("Step out of the way first"), 0));
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, r.ed.note()), (1, Some("Step out of the way first")));
    face(&mut r, (0.5, 3.0, 0.5), down);
    assert_eq!(play(&r).target().cells.len(), 2, "both halves show");
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, prop(&r, at(0, 2, 0), "half")), (3, "upper".into()));

    face(&mut r, (0.5, 1.0, 3.5), 0.0);
    assert!(play(&r).target().uses && !play(&r).previews());
    r.hold(Modifiers::SHIFT);
    assert!(!play(&r).target().uses, "Shift builds against it");
    r.hold(Modifiers::NONE);
    assert!(play(&r).target().uses);
    face(&mut r, (0.5, 1.0, 3.5), 0.0);
    r.button(RIGHT, true);
    time(&mut r, 1.0);
    r.button(RIGHT, false);
    let open = |r: &Robot| [1, 2].map(|y| prop(r, at(0, y, 0), "open"));
    assert_eq!(open(&r), ["true", "true"], "holding the button does not swing it back");
    assert_eq!(aimed(&r), None);
    r.key("Ctrl+Z");
    assert_eq!(open(&r), ["false", "false"]);
    press(&mut r, LEFT);
    assert_eq!((r.ed.world.count, play(&r).chips() > 4), (1, true), "one half takes the other along");
    r.key("Ctrl+Z");
    assert_eq!((r.ed.world.count, play(&r).chips()), (3, 0));

    // An agent breaks the lower half meanwhile.
    let w = &mut r.ed.world;
    w.begin("Agent");
    w.put(at(0, 1, 0), Id::AIR).unwrap();
    assert!(w.commit());
    r.step();
    assert_eq!(play(&r).target().issue, Some("Repair the other half of this door first"));
    press(&mut r, RIGHT);
    assert_eq!((r.ed.world.count, prop(&r, at(0, 2, 0), "open")), (2, "false".into()));
    assert!(r.ed.world.active.is_none());

    r.ed.load(World::default(), None).unwrap();
    assert!(r.ed.play.is_none(), "another project ends Play");
}

#[test]
fn the_survey_is_asked_about_and_kept() {
    let ground = world(&[(Pos::ZERO, "stone")]);
    let mut site = World::default();
    attach_survey(&mut site, &ground, Pos::ZERO, 0).unwrap();
    let mut shut = site.clone();
    let mut r = playing(site);
    face(&mut r, (0.5, 0.0, 3.5), 0.33);
    r.button(LEFT, true);
    r.steps(2);
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"));
    assert!(play(&r).paused());
    r.click("Cancel");
    r.steps(2);
    let w = &r.ed.world;
    assert!(w.intent.is_empty() && w.revision == 0 && w.active.is_none());
    assert!(play(&r).paused(), "a question does not throw one back into the view");
    r.key("Escape");
    r.button(LEFT, true);
    r.steps(2);
    r.click("Apply to proposal");
    r.steps(2);
    assert!(!r.ed.world.intent.is_empty() && r.ed.dialogs.top().is_none());

    protect_area(&mut shut, Area::at(at(0, 0, 1)), true).unwrap();
    let revision = shut.revision;
    let mut r = playing(shut);
    equip(&mut r, "gold_block");
    face(&mut r, (0.5, 0.0, 3.5), 0.33);
    let target = play(&r).target();
    assert!(target.cells.is_empty() && target.issue.unwrap().contains("protected"));
    press(&mut r, RIGHT);
    assert!(r.ed.note().unwrap().contains("protected"));
    assert_eq!((r.ed.world.count, r.ed.world.revision), (0, revision));
}

#[test]
fn save_and_dialogs_come_back_to_play() {
    let folder = std::env::temp_dir().join(format!("strata-play-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Play.strata");
    let mut r = playing(World::default());
    press(&mut r, RIGHT);
    r.answer_file(None);
    r.key("Ctrl+S");
    r.wait();
    assert!(!play(&r).paused() && r.ed.modified(), "cancelled");
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+S");
    r.wait();
    assert!(!r.ed.modified() && !play(&r).paused());
    press(&mut r, LEFT);
    r.key("Ctrl+S");
    r.wait();
    assert!(!r.ed.modified() && !play(&r).paused());
    let kept = strata_core::format::load_project(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept.count, 0);
    std::fs::remove_dir_all(folder).unwrap();

    r.key("M");
    assert_eq!(r.ed.note(), Some("Placement sounds muted"));
    assert!(!r.ed.settings.flag("sound", true));
    r.key("M");
    assert_eq!(r.ed.note(), Some("Placement sounds on"));
    r.key("F11");
    assert_eq!(r.ed.actions, [strata::gui::editor::WindowAction::Fullscreen]);
    // Commands of the editor do not run.
    let (tool, tab) = (r.ed.tools.tool(), r.ed.tab);
    for key in ["B", "Ctrl+N", "Ctrl+A", "F5", "Y", "Tab", "?", "Delete"] {
        if strata::gui::commands::parse(key).is_some() {
            r.key(key);
        }
    }
    assert!(!r.ed.dialogs.any() && !play(&r).paused());
    assert_eq!((r.ed.tools.tool(), r.ed.tab, r.ed.world.selection), (tool, tab, None));
}

fn searched(ed: &Editor) -> bool {
    ed.dialogs.top() == Some("buildInventory")
}
#[test]
fn the_inventory() {
    let mut r = playing(World::default());
    let stairs = "minecraft:oak_stairs[facing=west,half=top]";
    strata::gui::blocks::toggle_favorite(&mut r.ed, block(stairs));
    let revision = r.ed.world.revision;
    let slot = |r: &Robot| (r.ed.tools.slot, r.ed.tools.hotbar[r.ed.tools.slot]);

    // Typed without waiting for anything.
    r.key("E");
    assert!(searched(&r.ed) && play(&r).paused());
    r.text("gold block");
    r.key("Enter");
    r.steps(2);
    assert_eq!(slot(&r), (0, block("gold_block")));
    assert!(!r.ed.dialogs.any() && !play(&r).paused());
    r.key("E");
    r.text("9");
    r.text("oak leaves");
    r.key("Enter");
    assert_eq!(slot(&r), (8, block("oak_leaves[persistent=true]")));

    // Nothing found.
    r.key("E");
    r.text("no such block");
    r.key("Enter");
    r.key("Down");
    assert!(searched(&r.ed));
    r.click("Clear search");

    // Favorites keep their exact state, and a click stays here.
    r.click("inventoryFavorites");
    r.click(stairs);
    assert_eq!(slot(&r), (8, block(stairs)));
    assert!(searched(&r.ed));
    r.click("inventorySlot3");
    assert_eq!(r.ed.tools.slot, 2);
    r.right_click(stairs);
    assert!(r.find(stairs).is_none());
    r.click("inventoryFavorites");
    r.key("Escape");
    r.steps(2);
    assert!(!r.ed.dialogs.any() && !play(&r).paused());

    // Only with the keys.
    r.key("/");
    r.text("minecraft:stone");
    r.key("Down");
    let before = slot(&r);
    r.key("Right");
    r.key("F");
    assert_eq!(slot(&r), before, "looking is not taking");
    assert_eq!(r.ed.settings.list("favorites").unwrap().len(), 1);
    r.key("F");
    r.key("Up");
    r.text(" bricks");
    r.key("Down");
    r.key("Enter");
    assert_eq!(slot(&r), (2, block("stone_bricks")));
    assert!(!searched(&r.ed));
    assert_eq!((r.ed.world.revision, r.ed.world.count), (revision, 0));

    r.key("E");
    r.key("Down");
    for key in ["End", "PageUp", "Home", "PageDown"] {
        r.key(key);
    }
    r.click("Done");
    assert!(!searched(&r.ed));
}

#[test]
fn pictures() {
    let mut r = Robot::new(super::assets(), 1366.0, 768.0, 1.0);
    if picture(&mut r, "play-before").is_none() {
        return;
    }
    r.key("F6");
    let view = |r: &mut Robot, name: &str| picture(r, name).expect("a picture");
    let pixel = |p: &Picture, x: u32, y: u32| {
        let i = ((y * p.width + x) * 4) as usize;
        [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]]
    };
    let still = view(&mut r, "play");
    // Two pixels of the crosshair on either side of the middle, and dark ones around them.
    let across: Vec<_> = (380..388).map(|y| pixel(&still, 683, y)[0]).collect();
    assert!(across[3] > 200 && across[4] > 200 && across[1] < 90 && across[6] < 90, "{across:?}");
    r.key("Escape");
    let paused = view(&mut r, "play-paused");
    let sum = |p: &Picture| pixel(p, 200, 600).iter().map(|c| u32::from(*c)).sum::<u32>();
    assert!(sum(&paused) < sum(&still), "darker while it waits");
    r.key("E");
    r.key("Escape");
    r.key("E");
    view(&mut r, "play-inventory");
    leave(&mut r.ed);
}
