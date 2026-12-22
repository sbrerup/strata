//! The frame of the window, the view, menus and files.

use super::{floor, part, picture, robot};
use egui::{Modifiers, PointerButton, Vec2};
use glam::DVec2;
use strata::gui::editor::Tab;
use strata_edit::Tool;

#[test]
fn tools_by_click_and_by_letter() {
    let mut r = robot();
    for tool in
        ["Select", "Orbit", "Erase", "Paint", "Pick", "Fill", "Line", "Box", "Cylinder", "Sphere", "Detail"]
    {
        r.click(tool);
        assert_eq!(r.ed.tools.tool().name(), tool);
    }
    r.key("B");
    assert_eq!(r.ed.tools.tool(), Tool::Build);
    // In a field the letters belong to the field.
    r.click("workplaneCoordinate");
    r.key("E");
    assert_eq!(r.ed.tools.tool(), Tool::Build);
    r.key("Escape");
    r.key("E");
    assert_eq!(r.ed.tools.tool(), Tool::Erase);
}

#[test]
fn place_break_undo() {
    let mut r = floor();
    let count = r.ed.world.count;
    let at = part(&r, 0.5, 0.35);
    r.click_at(at, PointerButton::Secondary);
    assert_eq!(r.ed.world.count, count + 1);
    assert!(r.ed.modified());
    assert!(r.enabled("undo") && !r.enabled("redo"));
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, count);
    r.click("redo");
    assert_eq!(r.ed.world.count, count + 1);
    r.click("undo");
    let far = part(&r, 0.45, 0.35);
    r.click_at(far, PointerButton::Primary);
    assert_eq!(r.ed.world.count, count - 1);
    // One stroke is one step.
    r.key("Ctrl+Z");
    let (from, to) = (part(&r, 0.35, 0.35), part(&r, 0.6, 0.35));
    r.drag(from, to, PointerButton::Primary);
    assert!(r.ed.world.count < count - 3, "a stroke breaks several blocks");
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, count);
}

#[test]
fn look_fly_and_zoom() {
    let mut r = floor();
    let (yaw, eye) = (r.ed.tools.camera.yaw, r.ed.eye());
    let at = part(&r, 0.5, 0.5);
    r.move_to(at);
    r.button(PointerButton::Middle, true);
    for _ in 0..10 {
        r.turn(DVec2::new(12.0, 0.0));
    }
    assert!(r.ed.locks_pointer());
    assert_ne!(r.ed.tools.camera.yaw, yaw);
    r.button(PointerButton::Middle, false);
    assert!(!r.ed.locks_pointer());
    let looked = r.ed.tools.camera.yaw;
    r.turn(DVec2::new(50.0, 0.0));
    assert_eq!(r.ed.tools.camera.yaw, looked, "the mouse is free again");
    r.key_state(egui::Key::W, true);
    r.steps(75);
    let flown = r.ed.eye().distance(eye);
    assert!((2.0..=6.0).contains(&flown), "half a second at 8 blocks a second, but it was {flown}");
    r.key_state(egui::Key::W, false);
    r.steps(75);
    let rests = r.ed.eye();
    r.steps(20);
    assert_eq!(r.ed.eye(), rests);
    r.wheel(2.0);
    assert!(r.ed.eye().distance(rests) > 0.5);
    let speed = r.ed.tools.camera.speed;
    r.hold(Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
    r.wheel(1.0);
    r.hold(Modifiers::NONE);
    assert!(r.ed.tools.camera.speed > speed);
}

#[test]
fn select_copy_paste() {
    let mut r = floor();
    r.key("V");
    let (a, b) = (part(&r, 0.4, 0.28), part(&r, 0.55, 0.38));
    r.click_at(a, PointerButton::Primary);
    r.click_at(b, PointerButton::Primary);
    let selection = r.ed.world.selection.expect("a selection");
    assert!(selection.volume() > 2.0);
    r.key("Ctrl+C");
    r.key("Ctrl+V");
    assert_eq!(r.ed.tools.tool(), Tool::Paste);
    let count = r.ed.world.count;
    r.click_at(part(&r, 0.5, 0.3), PointerButton::Primary);
    assert!(r.ed.world.count > count, "pasted on top of the floor");
    r.key("Escape");
    r.key("Ctrl+A");
    r.key("Delete");
    assert_eq!(r.ed.world.count, 0);
    r.key("Ctrl+Z");
    assert!(r.ed.world.count > count);
}

#[test]
fn menus_open_by_mouse_and_keys() {
    let mut r = robot();
    r.click("File");
    assert!(r.find("newProject").is_some(), "{:?}", r.names());
    r.key("Escape");
    r.step();
    assert!(r.find("newProject").is_none());
    r.key("Alt+F");
    assert!(r.find("newProject").is_some());
    r.key("Escape");
    r.step();
    // Escape closed the menu and nothing else.
    assert!(r.find("newProject").is_none());
    r.click("View");
    r.click("showGrid");
    assert!(!r.ed.grid);
}

#[test]
fn unsaved_work_is_never_lost() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("One.strata");
    let mut r = floor();
    r.click_at(part(&r, 0.5, 0.6), PointerButton::Secondary);
    let count = r.ed.world.count;
    r.key("Ctrl+N");
    assert_eq!(r.ed.dialogs.top(), Some("unsavedDialog"));
    r.key("Escape");
    assert_eq!((r.ed.dialogs.top(), r.ed.world.count), (None, count));
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+S");
    r.wait();
    assert!(file.exists() && !r.ed.modified());
    r.key("Ctrl+N");
    r.wait();
    assert_eq!(r.ed.world.count, 0);
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+O");
    r.wait();
    assert_eq!((r.ed.world.count, r.ed.title()), (count, "Floor"));
    std::fs::write(&file, b"broken").expect("a file");
    r.answer_file(Some(file));
    r.key("Ctrl+O");
    r.wait();
    assert!(r.ed.dialogs.any(), "a broken file is reported");
    assert_eq!(r.ed.world.count, count, "and the project stays");
}

#[test]
fn details_of_the_project() {
    let mut r = robot();
    r.click("Project details");
    r.fill("buildName", "   ");
    assert!(!r.enabled("Apply"));
    r.fill("buildName", "Harbor");
    r.key("Enter");
    r.steps(2);
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.title(), "Harbor");
    assert!(r.ed.modified());
}

#[test]
fn camera_settings() {
    let mut r = robot();
    r.key("F7");
    r.fill("mouseSensitivity", "80");
    r.key("Enter");
    r.steps(2);
    if r.ed.dialogs.any() {
        r.click("Apply");
    }
    assert_eq!(r.ed.tools.camera.sensitivity, 80);
    r.key("F7");
    r.click("Reset defaults");
    r.click("Cancel");
    assert_eq!(r.ed.tools.camera.sensitivity, 80);
}

#[test]
fn every_command_runs_and_closes() {
    let mut r = floor();
    for c in strata::gui::commands::ALL {
        if ["quit", "newProject"].contains(&c.id) || !(c.when)(&r.ed) {
            continue;
        }
        r.run_command(c.id);
        r.wait();
        for _ in 0..4 {
            r.key("Escape");
        }
        assert!(!r.ed.dialogs.any(), "{} leaves {:?} open", c.id, r.ed.dialogs.top());
        if r.ed.play.is_some() {
            strata::gui::play::leave(&mut r.ed);
        }
        r.ed.show_tab(Tab::Blocks);
    }
}

/// Looks at a cottage beside the project.
struct Look;
impl strata::gui::dialog::Dialog for Look {
    fn id(&self) -> &'static str {
        "look"
    }
    fn title(&self) -> String {
        "Look".into()
    }
    fn show(&mut self, ui: &mut egui::Ui, ed: &mut strata::gui::Editor) -> bool {
        ed.show_second(ui, Vec2::new(384.0, 300.0));
        true
    }
    fn closed(&mut self, ed: &mut strata::gui::Editor) {
        ed.second = None;
    }
}
#[test]
fn a_second_picture_in_a_dialog() {
    let mut r = floor();
    let Some(before) = r.picture() else { return };
    let cottage = include_bytes!("../../../../examples/Furnished Shop.strata");
    let world = strata_core::format::load_bytes(cottage).expect("an example");
    r.ed.second = Some(strata::gui::second::Second::new(world));
    r.ed.show_dialog(Look);
    r.steps(4);
    let picture = picture(&mut r, "second").expect("a picture");
    // Many colors inside the dialog, and the build behind it only got darker.
    let place = r.place("look");
    let mut colors = std::collections::HashSet::new();
    for y in (place.min.y as u32 + 60..place.max.y as u32 - 40).step_by(3) {
        for x in (place.min.x as u32 + 40..place.max.x as u32 - 40).step_by(3) {
            let at = (((y as f32 * 1.25) as u32 * picture.width + (x as f32 * 1.25) as u32) * 4) as usize;
            colors.insert(<[u8; 3]>::try_from(&picture.rgba[at..at + 3]).expect("a color"));
        }
    }
    assert!(colors.len() > 200, "{} colors", colors.len());
    r.key("Escape");
    r.steps(3);
    assert!(r.ed.second.is_none());
    assert!(r.picture().expect("a picture").rgba == before.rgba, "everything is as it was");
}

/// The model itself follows the pointer, not only an outline.
#[test]
fn furniture_moves_while_it_is_dragged() {
    use strata_core::{Id, Pos};
    let mut r = floor();
    let look_down = |r: &mut strata::gui::Robot| {
        r.key("J");
        let camera = &mut r.ed.tools.camera;
        camera.settle();
        camera.mode = strata_edit::camera::Mode::Orthographic;
        (camera.target, camera.distance) = (glam::DVec3::new(0.5, 1.0, 0.5), 14.0);
        (camera.yaw, camera.pitch) = (0.0, std::f64::consts::FRAC_PI_2);
        let corner = part(r, 0.02, 0.98);
        r.move_to(corner);
        r.steps(3);
    };
    look_down(&mut r);
    let Some(empty) = r.picture() else { return };
    let kind = strata_details::Kind::ArmorStand;
    let stand = strata_details::furniture::create(kind, Pos::Y, Pos::Y, Id::AIR);
    let mut w = r.ed.world.snapshot();
    w.entities_mut().push(stand);
    r.ed.load(w, None).expect("a project");
    look_down(&mut r);
    let still = picture(&mut r, "stand-still").expect("a picture");
    let from = part(&r, 0.5, 0.5);
    let step = r.view().height() / (14.0 * 0.68866);
    let to = from + Vec2::new(4.0 * step, 0.0);
    r.move_to(from);
    r.button(PointerButton::Primary, true);
    (1..=8).for_each(|i| r.move_to(from + (to - from) * (i as f32 / 8.0)));
    let moving = picture(&mut r, "stand-moving").expect("a picture");
    // How much a block's middle differs from the bare floor.
    let differs = |picture: &strata_core::format::Picture, at: egui::Pos2| {
        let (cx, cy, half) = ((at.x * 1.25) as usize, (at.y * 1.25) as usize, (step * 0.3) as usize);
        let cells = (cy - half..cy + half).flat_map(|y| (cx - half..cx + half).map(move |x| (x, y)));
        let far = |(x, y): &(usize, usize)| {
            let i = (y * picture.width as usize + x) * 4;
            (0..3).any(|c| picture.rgba[i + c].abs_diff(empty.rgba[i + c]) > 24)
        };
        cells.filter(far).count()
    };
    assert!(differs(&still, from) > 100 && differs(&still, to) == 0);
    assert!(differs(&moving, to) > 100, "it is where the pointer is");
    assert!(differs(&moving, from) < 40, "and not where it was: {}", differs(&moving, from));
    r.key("Escape");
    r.button(PointerButton::Primary, false);
    let corner = part(&r, 0.02, 0.98);
    r.move_to(corner);
    let back = r.picture().expect("a picture");
    assert!(differs(&back, from) > 100 && differs(&back, to) == 0, "Esc puts it back");
}

/// The bars over the build keep their clicks, also between and beside the controls.
#[test]
fn clicks_do_not_fall_through() {
    let mut r = floor();
    r.key("F2");
    r.steps(3);
    let count = r.ed.world.count;
    let slots = r.place("slot1").union(r.place("slot9"));
    let bar = r.place("cameraButton").union(r.place("clipY"));
    for at in [
        slots.left_center() - Vec2::new(2.5, 0.0),
        slots.right_center() + Vec2::new(2.5, 0.0),
        bar.right_center() + Vec2::new(3.0, 0.0),
        r.place("Toggle shadows").left_center() - Vec2::new(1.5, 0.0),
    ] {
        r.click_at(at, PointerButton::Primary);
        r.click_at(at, PointerButton::Secondary);
        assert_eq!(r.ed.world.count, count, "a click at {at}");
    }
}

/// Letters that the font of the program lacks come from the fonts of the system.
#[test]
fn letters_of_the_world() {
    let mut r = robot();
    let text = "水車小屋 한국어 ไทย עברית العربية हिन्दी 😀 ★";
    assert!(r.can_write("Mühle, żółw, мельница, μύλος …") && !r.can_write(text));
    r.run_command("projectDetails");
    let before = r.place("buildName");
    if picture(&mut r, "letters-before").is_none() {
        return;
    }
    r.fill("buildName", text);
    picture(&mut r, "letters-first");
    r.wait();
    picture(&mut r, "letters");
    if cfg!(windows) {
        assert!(r.can_write(text));
    }
    assert_eq!(r.place("buildName"), before, "nothing jumps");
}
/// And they stay when another graphics card takes over.
#[test]
fn letters_on_the_next_card() {
    let mut r = robot();
    let (first, more) = ("水車小屋 한국어", "ქართული አማርኛ");
    r.run_command("projectDetails");
    r.fill("buildName", first);
    if picture(&mut r, "letters-first-card").is_none() {
        return;
    }
    r.wait();
    r.lose_card();
    picture(&mut r, "letters-next-card");
    r.fill("buildName", more);
    picture(&mut r, "letters-more");
    r.wait();
    picture(&mut r, "letters-more");
    if cfg!(windows) {
        assert_eq!([first, more].map(|t| r.can_write(t)), [true; 2]);
    }
}
/// A question lies over a dialog that is as dark as the rest, and what cannot be used looks
/// the same everywhere.
#[test]
fn shades() {
    let mut r = robot();
    let color = |r: &mut strata::gui::Robot, name: &str| {
        let picture = picture(r, "shades")?;
        let at = (r.place(name).min + egui::vec2(6.0, 4.0)) * picture.width as f32 / 1366.0;
        let i = 4 * (at.y as usize * picture.width as usize + at.x as usize);
        Some([picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2]])
    };
    r.run_command("clientPreview");
    r.steps(2);
    let Some(off) = color(&mut r, "Use default") else { return };
    assert_eq!(off, [0x20, 0x24, 0x2a]);
    r.key("Escape");
    r.run_command("savedPalettes");
    r.text("Harbor");
    r.key("Enter");
    r.steps(2);
    let before = color(&mut r, "Load palette").expect("a picture");
    r.click("Delete…");
    r.move_to(egui::Pos2::ZERO);
    r.steps(2);
    let after = color(&mut r, "Load palette").expect("a picture");
    assert!(before[1] > 200 && after[1] < 170, "{before:?} {after:?}");
}
