//! What the tutorial and the README tell a builder to do, done exactly as they say.

use super::{floor, part, picture, robot};
use egui::{Modifiers, PointerButton};
use std::sync::Arc;
use strata::gui::Robot;
use strata::gui::editor::{Tab, WindowAction};
use strata_core::format::load_file;
use strata_core::parts::compare_copies;
use strata_core::{Area, Pos, Tag, World, block};
use strata_edit::Tool;
use strata_plan::checks::{Around, check_build};

const LEFT: PointerButton = PointerButton::Primary;
const RIGHT: PointerButton = PointerButton::Secondary;

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn area(a: [i32; 3], b: [i32; 3]) -> Area {
    Area::new(a.into(), b.into())
}
/// Until nothing is under way, also what the end of other work started.
fn rest(r: &mut Robot) {
    (0..4).for_each(|_| r.wait());
}
/// What a text says that is known by its name.
fn said(r: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    r.names().iter().find_map(|n| n.strip_prefix(&start)).unwrap_or_default().to_owned()
}
fn rows(r: &Robot, name: &str) -> Vec<String> {
    (0..).map_while(|i| r.find(&format!("{name}:{i}")).map(|_| said(r, &format!("{name}:{i}")))).collect()
}
fn from_menu(r: &mut Robot, path: &[&str]) {
    path.iter().for_each(|name| r.click(name));
    rest(r);
}
/// "Press /, type … and press Enter."
fn material(r: &mut Robot, name: &str) {
    r.key("/");
    r.text(name);
    r.key("Enter");
}
/// "Press N, enter both corners, click Select."
fn select(r: &mut Robot, a: [i32; 3], b: [i32; 3]) {
    r.key("N");
    for (corner, names) in [(a, ["firstX", "firstY", "firstZ"]), (b, ["oppositeX", "oppositeY", "oppositeZ"])]
    {
        for (n, name) in corner.into_iter().zip(names) {
            r.fill(name, &n.to_string());
        }
    }
    r.click("Select");
    r.steps(2);
    assert_eq!(r.ed.world.selection, Some(area(a, b)));
}
fn count_of(w: &World, what: &str) -> usize {
    let mut n = 0;
    w.visit(w.bounds(), |_, id| n += usize::from(id.base() == what));
    n
}

#[test]
fn a_room() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    r.key("Ctrl+N");
    rest(&mut r);
    assert_eq!((r.ed.world.count, r.ed.title()), (0, "Untitled"));
    r.key("B");
    // "Point at the grid": the middle of the view, without moving the camera.
    let middle = part(&r, 0.5, 0.5);
    r.click_at(middle, RIGHT);
    assert_eq!(r.ed.world.count, 1);
    r.click_at(middle, LEFT);
    assert_eq!(r.ed.world.count, 0);

    material(&mut r, "stone bricks");
    assert_eq!(r.ed.tools.settings.selected, block("stone_bricks"));
    select(&mut r, [0, 0, 0], [8, 4, 6]);
    // The tool has the same name as the menu.
    r.key("Alt+B");
    from_menu(&mut r, &["shellSelection"]);
    assert_eq!(r.ed.world.count, 210);
    r.key("F");
    r.key("H");
    let yaw = r.ed.tools.camera.yaw;
    r.drag(part(&r, 0.4, 0.4), part(&r, 0.6, 0.4), LEFT);
    r.turn(glam::DVec2::new(40.0, 0.0));
    assert_eq!(r.ed.world.count, 210);
    r.button(LEFT, true);
    r.turn(glam::DVec2::new(40.0, 0.0));
    r.button(LEFT, false);
    assert_ne!(r.ed.tools.camera.yaw, yaw);

    r.key("F2");
    assert!(r.ed.tools.camera.flat());
    r.fill("workplaneCoordinate", "3");
    r.key("Esc");
    assert_eq!(r.ed.tools.planes.origin.y, 3, "Esc returns to the view and keeps the number");
    r.key("Y");
    assert!(r.ed.tools.planes.cut);
    picture(&mut r, "room-cutaway");
    r.key("Y");
    r.key("Home");
    assert!(!r.ed.tools.planes.cut);

    select(&mut r, [4, 1, 6], [4, 2, 6]);
    r.key("Delete");
    assert_eq!(r.ed.world.count, 208);
    r.key("Ctrl+Z");
    r.key("Ctrl+Shift+Z");
    assert_eq!(r.ed.world.count, 208);
    material(&mut r, "glass");
    assert_eq!(r.ed.tools.settings.selected, block("glass"));
    for x in [1, 6] {
        select(&mut r, [x, 2, 6], [x + 1, 3, 6]);
        r.key("G");
    }
    r.key("Esc");
    assert_eq!((r.ed.world.count, r.ed.world.selection), (208, None));
    r.key("F");
    picture(&mut r, "room");

    r.key("Ctrl+M");
    rest(&mut r);
    r.click("materialsMode");
    r.click("Placed blocks");
    rest(&mut r);
    let list = rows(&r, "materialsTable");
    assert!(list[0].starts_with("Stone Bricks | 200") && list[1].starts_with("Glass | 8"), "{list:?}");
    r.key("Esc");
    let file = folder.path().join("Stone room.strata");
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    assert!(!r.ed.modified());
    assert_eq!(load_file(&file).expect("the room").world.count, 208);
    r.key("Ctrl+L");
    rest(&mut r);
    r.click("layerChoice");
    r.click("Y = 2");
    rest(&mut r);
    // Two rows of nine, two of five, less the door. The windows count.
    assert_eq!(said(&r, "layerHeading"), "3 of 5    ·    27 blocks");
    r.key("Esc");
    r.key("Ctrl+Shift+M");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("checksDialog"));
}

#[test]
fn a_linked_roof() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    from_menu(&mut r, &["File", "Open example", "exampleCottage"]);
    let source = r.ed.world.selection;
    assert!(source.is_some() && r.ed.tab == Tab::Parts);
    material(&mut r, "oak stairs");
    assert_eq!(r.ed.tools.settings.selected.base(), "minecraft:oak_stairs");
    assert_eq!(r.ed.world.selection, source, "searching keeps the selection");

    r.key("Ctrl+R");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("replaceDialog"));
    r.fill("replaceFrom", "spruce_stairs");
    r.key("Enter");
    r.click("Match all states of this block");
    let summary = said(&r, "replaceSummary");
    assert_eq!(summary, "6 blocks will change  ·  2 resulting states");
    picture(&mut r, "roof-replace");
    r.click("Replace");
    rest(&mut r);
    assert_eq!(count_of(&r.ed.world, "minecraft:oak_stairs"), 6);
    from_menu(&mut r, &["Parts", "partsTree:0", "Review updates…"]);
    picture(&mut r, "roof-review");
    r.click("Update copies");
    rest(&mut r);
    assert_eq!(count_of(&r.ed.world, "minecraft:oak_stairs"), 54);
    r.key("Ctrl+Z");
    assert_eq!(count_of(&r.ed.world, "minecraft:oak_stairs"), 6);
    r.key("Ctrl+Z");
    assert_eq!(count_of(&r.ed.world, "minecraft:oak_stairs"), 0);
    r.key("Ctrl+Y");
    r.key("Ctrl+Y");

    r.key("Esc");
    r.key("F");
    assert_eq!(r.ed.world.selection, None);
    r.answer_file(Some(folder.path().join("Oak cottage.strata")));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    let file = folder.path().join("Oak cottage.litematic");
    from_menu(&mut r, &["Export", "exportLitematic"]);
    if r.ed.dialogs.any() {
        r.answer_file(Some(file.clone()));
        r.click("exportAnyway");
    } else {
        r.answer_file(Some(file.clone()));
        from_menu(&mut r, &["Export", "exportLitematic"]);
    }
    rest(&mut r);
    assert!(!r.ed.dialogs.any(), "{:?}", r.ed.dialogs.top());
    r.answer_file(Some(file));
    r.key("Ctrl+O");
    rest(&mut r);
    let w = &r.ed.world;
    let found = ["oak_stairs", "oak_slab"].map(|b| count_of(w, &format!("minecraft:{b}")));
    assert_eq!((w.count, found, w.parts.len()), (273, [54, 9], 0));
}

/// The examples open as the README describes them, as copies that are not saved yet.
#[test]
fn examples() {
    let mut r = robot();
    let all = [
        ("exampleCottage", 273, true, Tab::Parts),
        ("exampleAssist", 3903, true, Tab::Parts),
        ("exampleCourt", 873, true, Tab::Parts),
        ("exampleViaduct", 13344, true, Tab::Parts),
        ("exampleShop", 68, false, Tab::Blocks),
        ("exampleMill", 9869, false, Tab::Blocks),
        ("exampleWaterfront", 113_149, false, Tab::Blocks),
    ];
    for (id, count, selected, tab) in all {
        from_menu(&mut r, &["File", "Open example", id]);
        let ed = &r.ed;
        assert!(!ed.modified() && ed.document.path.is_none(), "{id} is a fresh copy");
        assert_eq!((ed.world.count, ed.world.selection.is_some(), ed.tab), (count, selected, tab), "{id}");
        assert!(!ed.dialogs.any());
        picture(&mut r, id);
        if id == "exampleShop" {
            assert_eq!((r.ed.tools.planes.cut, r.ed.tools.planes.origin.y), (true, 63));
        }
    }
}

/// Every key of the old program, where it works and where it must not.
#[test]
fn keys_and_typing() {
    let mut r = floor();
    r.key("Ctrl+A");
    r.key("Ctrl+C");
    let letters = "VHBEPIKLUCOTJ";
    for (tool, letter) in Tool::ALL.into_iter().zip(letters.chars()) {
        r.key(&letter.to_string());
        assert_eq!(r.ed.tools.tool(), tool, "{letter}");
    }
    r.key("B");
    // Letters and Delete belong to the search while it has the keys. Views and dialogs do not.
    r.key("Ctrl+A");
    let count = r.ed.world.count;
    r.key("/");
    for key in ["G", "Delete", "R", "N", "Y", "Home", "M", "Ctrl+A", "Ctrl+X", "Ctrl+Z", "1"] {
        r.key(key);
    }
    assert_eq!((r.ed.world.count, r.ed.tools.slot), (count, 0));
    assert!(!r.ed.dialogs.any() && !r.ed.tools.planes.cut);
    for (key, axis) in [("F2", 1), ("F3", 2), ("F4", 0)] {
        r.key(key);
        assert_eq!((r.ed.tools.planes.axis, r.ed.tools.camera.flat()), (axis, true), "{key} while typing");
        r.key("/");
    }
    r.key("F5");
    assert!(r.ed.tools.camera.free());
    for (key, dialog) in [
        ("Ctrl+M", "materialsDialog"),
        ("Ctrl+Shift+M", "checksDialog"),
        ("Ctrl+Shift+P", "palettesDialog"),
        ("Ctrl+L", "layerDialog"),
        ("Ctrl+G", "partNameDialog"),
        ("Ctrl+D", "moveDialog"),
        ("Ctrl+R", "replaceDialog"),
        ("F1", "shortcutGuide"),
        ("F7", "cameraDialog"),
    ] {
        r.key("/");
        r.key(key);
        rest(&mut r);
        assert_eq!(r.ed.dialogs.top(), Some(dialog), "{key} while typing");
        r.key("Esc");
        r.steps(2);
        assert!(!r.ed.dialogs.any(), "{key}");
    }
    r.key("/");
    r.key("Ctrl+K");
    assert_eq!(r.ed.tab, Tab::Assist);
}

/// The name of the block under the pointer, not of the cell that a new one would go into.
#[test]
fn the_status_names_what_is_pointed_at() {
    let mut r = floor();
    for (tool, hint) in [("B", "Build"), ("E", "Erase"), ("I", "Pick"), ("V", "Select")] {
        r.key(tool);
        let there = part(&r, 0.5, 0.4);
        r.move_to(there);
        r.step();
        assert!(r.find("blockName").is_some(), "nothing is named with {hint}");
    }
    let sky = part(&r, 0.5, 0.02);
    r.move_to(sky);
    r.step();
    assert!(r.find("blockName").is_none());
}

/// Alt+F4 closes what is in front, first the dialog and then the window.
#[test]
fn closing_with_a_dialog_open() {
    let mut r = robot();
    r.key("Ctrl+M");
    rest(&mut r);
    r.ed.quit();
    r.steps(2);
    assert!(!r.ed.dialogs.any() && r.ed.actions.is_empty());
    r.ed.quit();
    r.steps(2);
    assert_eq!(r.ed.actions, [WindowAction::Close]);
}

/// "Draw and revise" and "Placement feedback".
#[test]
fn draw_and_revise() {
    let mut r = robot();
    r.ed.load(World::default(), None).expect("a project");
    r.steps(3);
    // A slot, then a block in the library.
    r.key("3");
    r.click("minecraft:stone");
    assert_eq!((r.ed.tools.slot, r.ed.tools.hotbar[2]), (2, block("stone")));
    r.run_command("topView");
    r.key("U");
    r.fill("shapeHeight", "3");
    r.key("Enter");
    let (a, b) = (part(&r, 0.3, 0.35), part(&r, 0.7, 0.65));
    r.click_at(a, LEFT);
    r.move_to(b);
    r.click_at(b, LEFT);
    let size = r.ed.world.bounds().size();
    assert!(size.y == 3 && size.x > 1 && r.ed.world.count == i64::from(size.x * size.y * size.z), "{size:?}");
    // One stroke with the other button breaks, and one step back brings it again.
    let count = r.ed.world.count;
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, 0);
    r.key("Ctrl+Y");
    assert_eq!(r.ed.world.count, count);
    r.key("B");
    r.move_to(a);
    r.button(LEFT, true);
    r.move_to(b);
    assert!(r.ed.world.count < count || r.ed.tools.busy());
    r.key("Esc");
    r.button(LEFT, false);
    assert_eq!((r.ed.world.count, r.ed.world.future.len()), (count, 0));
    assert_eq!(r.ed.toast_text(), Some("Stroke canceled"));
    // Alt and a click take the block and its state.
    r.ed.apply("Log", |w| w.put(at(0, 9, 0), block("oak_log[axis=x]")).map(drop));
    r.ed.tools.fit(&r.ed.world, false);
    r.ed.world.selection = Some(Area::at(at(0, 9, 0)));
    r.key("F");
    r.steps(60);
    r.hold(Modifiers::ALT);
    r.click_at(part(&r, 0.5, 0.5), LEFT);
    r.hold(Modifiers::NONE);
    assert_eq!(r.ed.tools.settings.selected, block("oak_log[axis=x]"));
    // The depth of a plane is kept for each plane.
    r.key("Esc");
    r.key("F2");
    for _ in 0..4 {
        r.key("CloseBracket");
    }
    r.key("F3");
    r.key("OpenBracket");
    let depths = r.ed.tools.planes.origin;
    r.key("F2");
    assert_eq!(r.ed.tools.planes.origin, depths);
    assert_eq!(r.ed.tools.planes.depth(), depths.y);
}

/// Every key of the view that acts on the selection, the plane, the hotbar and the camera.
#[test]
fn keys_of_the_view() {
    let mut r = robot();
    let mut w = World::default();
    w.put(Pos::ZERO, block("oak_stairs[facing=east]")).expect("a block");
    w.put(Pos::X, block("stone")).expect("a block");
    r.ed.load(w, None).expect("a project");
    r.steps(2);
    for n in (1..=9).rev() {
        r.key(&n.to_string());
        assert_eq!(r.ed.tools.slot, n - 1);
    }
    // The arrows fly in Free cam. With Alt they move the selection there, too.
    let from = Pos::ZERO;
    for alt in ["Alt+", ""] {
        assert_eq!(r.ed.tools.camera.free(), !alt.is_empty());
        for (key, by) in [
            ("Left", [-1, 0, 0]),
            ("Up", [0, 0, -1]),
            ("Down", [0, 0, 1]),
            ("PageUp", [0, 1, 0]),
            ("PageDown", [0, -1, 0]),
        ] {
            r.ed.world.selection = Some(Area::at(from));
            r.key(&format!("{alt}{key}"));
            assert_eq!(r.ed.world.selection, Some(Area::at(from + Pos::from(by))), "{alt}{key}");
            r.key("Ctrl+Z");
            assert_eq!(r.ed.world.get(from), block("oak_stairs[facing=east]"));
        }
        if !alt.is_empty() {
            r.key("F5");
        }
    }
    let facing = |r: &Robot, p: Pos| r.ed.world.get(p).prop("facing").to_owned();
    for (key, turned) in [("X", "west"), ("Z", "east"), ("R", "south")] {
        r.ed.world.selection = Some(Area::at(from));
        r.key(key);
        assert_eq!(facing(&r, from), turned, "{key}");
        r.key("Ctrl+Z");
        assert_eq!(facing(&r, from), "east");
    }
    r.key("F2");
    let depth = r.ed.tools.planes.depth();
    for (key, step) in [("]", 1), ("]", 2), ("[", 1)] {
        r.key(key);
        assert_eq!(r.ed.tools.planes.depth(), depth + step, "{key}");
    }
    r.key("Y");
    assert!(r.ed.tools.planes.cut);
    r.key("Y");
    r.key("Home");
    r.steps(60);
    let distance = r.ed.tools.camera.distance;
    let middle = part(&r, 0.5, 0.5);
    r.move_to(middle);
    r.wheel(-3.0);
    assert!(r.ed.tools.camera.distance > distance);
    r.key("Home");
    r.steps(60);
    assert!((r.ed.tools.camera.distance - distance).abs() < 1e-6);
    let sound = r.ed.settings.flag("sound", true);
    r.key("M");
    assert_ne!(r.ed.settings.flag("sound", true), sound);
    r.key("M");
    for (keys, entry) in [
        ("Alt+F", "newProject"),
        ("Alt+E", "selectAll"),
        ("Alt+B", "detailTool"),
        ("Alt+P", "layerGuide"),
        ("Alt+V", "resetView"),
        ("Alt+H", "controlsGuide"),
    ] {
        r.key(keys);
        assert!(r.find(entry).is_some(), "{keys} opens {:?}", r.names());
        r.key("Esc");
        r.steps(2);
    }
    r.key("F11");
    assert_eq!(r.ed.actions, [WindowAction::Fullscreen]);
    r.ed.actions.clear();
    r.key("F6");
    assert!(r.ed.play.is_some());
    r.key("F6");
    assert!(r.ed.play.is_none());
}

/// Ctrl+S during a stroke keeps what was drawn, once. What is saved is known through undo and redo.
#[test]
fn saving_while_drawing() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("stroke.strata");
    let mut r = robot();
    r.ed.load(World::default(), Some(file.clone())).expect("a project");
    r.steps(2);
    r.key("F2");
    let middle = part(&r, 0.5, 0.5);
    r.move_to(middle);
    r.button(RIGHT, true);
    assert!(r.ed.tools.busy() && r.ed.world.count == 1);
    r.key("Ctrl+S");
    rest(&mut r);
    assert!(!r.ed.tools.busy() && !r.ed.modified());
    r.button(RIGHT, false);
    r.steps(2);
    assert_eq!((r.ed.modified(), r.ed.world.history.len()), (false, 1));
    assert_eq!(load_file(&file).expect("the project").world.count, 1);
    r.key("Ctrl+Z");
    assert!(r.ed.modified() && r.ed.world.count == 0);
    r.key("Ctrl+Shift+Z");
    assert!(!r.ed.modified());
    // While something is typed, the keys of the project work as well.
    let other = folder.path().join("other.strata");
    r.key("/");
    r.answer_file(Some(other.clone()));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    assert!(other.exists());
    r.key("/");
    r.answer_file(Some(file));
    r.key("Ctrl+O");
    rest(&mut r);
    assert_eq!(r.ed.world.count, 1);
    r.key("/");
    r.key("Ctrl+N");
    rest(&mut r);
    assert_eq!(r.ed.world.count, 0);
    r.key("/");
    r.key("Ctrl+Q");
    assert_eq!(r.ed.actions, [WindowAction::Close]);
}

/// The tools take exactly the block that is drawn under the pointer, whatever the field of view.
#[test]
fn the_pixel_under_the_pointer() {
    const COLORS: [&str; 4] = ["red", "lime", "blue", "yellow"];
    let concrete = |i: i32| block(&format!("{}_concrete", COLORS[i.rem_euclid(4) as usize]));
    let mut w = World::default();
    for p in area([0, 0, 0], [11, 8, 11]).cells().filter(|p| p.y <= (11 - p.x) / 2 + p.z % 3) {
        w.put(p, concrete(p.x + 2 * p.y + 3 * p.z)).expect("a block");
    }
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    (r.ed.grid, r.ed.shadows) = (false, false);
    r.key("H");
    let color = |p: [u8; 3]| match p.map(|c| i32::from(c) / 12) {
        [r, g, b] if b > r && b > g => 2,
        [r, g, _] if g > r => 1,
        [r, g, _] if r > 2 * g => 0,
        _ => 3,
    };
    for angle in [45, 75] {
        r.ed.tools.camera.field_of_view = angle;
        r.key("F");
        r.steps(90);
        r.move_to(egui::Pos2::ZERO);
        let Some(shot) = picture(&mut r, &format!("pointer-{angle}")) else { return };
        let at = |x: usize, y: usize| {
            let i = (y * shot.width as usize + x) * 4;
            color([shot.rgba[i], shot.rgba[i + 1], shot.rgba[i + 2]])
        };
        let (view, mut seen, mut edges) = (r.view(), 0, 0);
        for part in [0.45, 0.6] {
            let y = ((view.min.y + view.height() * part) * 1.25) as usize;
            for x in (((view.min.x * 1.25) as usize + 10)..((view.max.x * 1.25) as usize - 10)).step_by(3) {
                let around: Vec<_> = (0..9).map(|i| at(x + i % 3 - 1, y + i / 3 - 1)).collect();
                if around.iter().any(|c| *c != around[4]) {
                    edges += 1;
                    continue;
                }
                r.move_to(egui::pos2(x as f32 + 0.5, y as f32 + 0.5) / 1.25);
                let hit = r.ed.tools.aim().hit.filter(|h| h.on_block());
                let Some(hit) = hit else { continue };
                assert_eq!(r.ed.world.get(hit.cell), concrete(around[4]), "{angle}°, pixel {x}, {y}");
                seen += 1;
            }
        }
        assert!(seen > 250 && edges > 15, "{seen} pixels and {edges} at edges");
    }
}

/// "Move the selected part with Ctrl+D or the arrow keys." Its record goes along, and the
/// other choices of the README stay as they are after a restart.
#[test]
fn a_part_moves_as_a_whole() {
    let mut r = robot();
    r.ed.open_example("exampleCottage");
    rest(&mut r);
    if r.ed.tools.camera.free() {
        r.key("F5");
    }
    let (source, count) = (r.ed.world.parts[0].source, r.ed.world.count);
    let there = |by: [i32; 3]| Area::new(source.lo + Pos::from(by), source.hi + Pos::from(by));
    r.key("PageUp");
    assert_eq!(
        (r.ed.world.parts[0].source, r.ed.world.selection),
        (there([0, 1, 0]), Some(there([0, 1, 0])))
    );
    r.key("Ctrl+D");
    ["moveX", "moveY", "moveZ"].into_iter().zip(["0", "20", "0"]).for_each(|(name, n)| r.fill(name, n));
    r.click("Move");
    rest(&mut r);
    assert_eq!(r.ed.world.parts[0].source, there([0, 21, 0]));
    assert_eq!(r.ed.world.count, count, "nothing was in the way up there");
    r.key("Ctrl+Z");
    r.key("Ctrl+Z");
    assert_eq!((r.ed.world.parts[0].source, r.ed.world.selection), (source, Some(source)));

    r.run_command("reduceMotion");
    let mut again = strata::gui::Editor::new(super::assets(), std::mem::take(&mut r.ed.settings));
    again.load(World::default(), None).expect("a project");
    assert!(!again.tools.camera.free(), "the camera that was chosen with F5");
    assert!(again.settings.flag("reduceMotion", false));
}

/// The cottage of the examples is one that was turned as a whole, with its linked roof.
#[test]
fn a_building_turns_with_its_links() {
    let mut r = robot();
    r.ed.open_example("exampleCottage");
    rest(&mut r);
    r.key("Ctrl+A");
    let size = r.ed.world.bounds().size();
    for turn in 1..=4 {
        r.key("R");
        rest(&mut r);
        let w = &r.ed.world;
        let turned = if turn % 2 == 1 { Pos::new(size.z, size.y, size.x) } else { size };
        assert_eq!((w.bounds().size(), w.count, w.parts[0].basis), (turned, 273, (1 + turn) % 4));
        let differences = compare_copies(w, &w.parts[0], true).expect("a comparison");
        assert_eq!((w.parts[0].copies.len(), differences.total()), (8, 0), "after {turn} turns");
        assert_eq!(check_build(w, w.bounds(), Around::Nothing, 0).count, 0);
    }
}

/// "Paint preserves compatible properties", and what is inside.
#[test]
fn paint_keeps_a_chest_as_it_is() {
    let chest = Tag::map([("id", "minecraft:chest".into()), ("CustomName", "Keep me".into())]);
    let mut w = World::default();
    w.put_with(Pos::ZERO, block("chest[facing=east]"), Some(Arc::new(chest))).expect("a chest");
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.steps(2);
    r.key("F2");
    r.key("Home");
    r.steps(60);
    material(&mut r, "trapped chest");
    r.key("P");
    let middle = part(&r, 0.5, 0.5);
    r.click_at(middle, LEFT);
    let painted = r.ed.world.get(Pos::ZERO);
    assert_eq!((painted.short(), painted.prop("facing")), ("trapped_chest", "east"));
    assert_eq!(r.ed.world.tile(Pos::ZERO).expect("its data").text("CustomName"), "Keep me");
}

/// Everything behind a dialog waits for it, also the dialog that opened it.
#[test]
fn nothing_behind_a_dialog_is_clicked() {
    let mut r = robot();
    r.ed.open_example("exampleCottage");
    r.key("Ctrl+A");
    r.click("clipY");
    let (slot, tool, count) = (r.ed.tools.slot, r.ed.tools.tool(), r.ed.world.count);
    r.key("Delete");
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("hiddenEditDialog"));
    let behind =
        ["slot7", "Orbit", "Blocks", "Play", "Edit", "clipY", "Toggle grid", "Material list", "Check build"];
    for name in behind {
        for button in [PointerButton::Primary, PointerButton::Secondary] {
            r.click_at(r.place(name).center(), button);
        }
        assert_eq!(r.ed.dialogs.top(), Some("hiddenEditDialog"), "{name}");
    }
    assert_eq!((r.ed.tools.slot, r.ed.tools.tool()), (slot, tool));
    assert!(r.ed.grid && r.ed.tools.planes.cut && r.ed.tab == Tab::Parts && r.ed.play.is_none());
    r.click("Cancel");
    assert_eq!((r.ed.dialogs.any(), r.ed.world.count), (false, count));
    // A dialog over another one.
    r.run_command("projectDetails");
    let below = r.place("Close");
    r.ed.warn("Something else.");
    r.steps(3);
    r.click_at(below.center(), PointerButton::Primary);
    assert_eq!(r.ed.dialogs.top(), Some("message"));
    r.click("OK");
    assert_eq!(r.ed.dialogs.top(), Some("projectDialog"));
}
