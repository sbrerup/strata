//! The builder tutorial and the list of controls.

use super::{assets, picture, robot};
use egui::PointerButton;
use strata::gui::Robot;

#[test]
fn the_controls_can_be_searched() {
    let mut r = robot();
    r.key("F1");
    assert!(r.find("shortcutGuide").is_some());
    picture(&mut r, "guide");
    assert!(r.find("controls:1").is_some() && r.find("controls:0").is_none(), "a title is not a row");
    // The search has the keys from the start.
    r.text("no match here");
    assert!(r.find("noControls").is_some());
    r.click("controlsSearch:clear");
    r.text("workplane");
    assert!(r.find("noControls").is_none() && r.find("controls:1").is_some());
    r.key("Enter");
    r.text("s");
    assert!(r.find("controls:1").is_some(), "still open and still typing");
    r.key("F1");
    assert!(!r.ed.dialogs.any());
    r.key("F1");
    r.key("Down");
    r.key("PageDown");
    assert!(r.find("controls:1").is_none(), "the arrows scroll");
    r.key("Esc");
    assert!(!r.ed.dialogs.any());
    r.key("F1");
    r.click("Builder tutorial");
    r.step();
    assert!(!r.ed.dialogs.any() && r.find("tutorialDock").is_some());
}

/// The lesson and step that the tutorial shows, told by its buttons and its place.
fn click_next(r: &mut Robot, times: usize) {
    for _ in 0..times {
        r.click("tutorialNext");
    }
}
#[test]
fn the_tutorial_leads_through_all_steps() {
    let mut r = robot();
    let view = r.view();
    let (count, selection) = (r.ed.world.count, r.ed.world.selection);
    r.run_command("builderTutorial");
    r.wait();
    assert!(!r.enabled("tutorialBack") && r.enabled("tutorialImage"));
    let dock = r.place("tutorialDock");
    assert!((dock.min.x, dock.width()) == (0.0, 336.0));
    assert!((r.view().min.x - view.min.x - 336.0).abs() < 0.1, "the view gives way");
    assert!((r.view().max.x - view.max.x).abs() < 0.1);
    picture(&mut r, "tutorial");
    // The keys stay with the view.
    r.key("E");
    assert_eq!(r.ed.tools.tool(), strata_edit::Tool::Erase);

    r.click("tutorialImage");
    r.wait();
    assert!(r.find("tutorialPicture").is_some());
    r.key("Esc");
    assert!(!r.ed.dialogs.any());

    // Back from the second lesson is the last step of the first, which has no picture.
    r.click("tutorialLesson");
    r.click("2.  Change a linked roof");
    assert!(r.find("tutorialImage").is_some());
    r.click("tutorialBack");
    assert!(r.find("tutorialImage").is_none());
    r.click("tutorialNext");
    // It is closed and opened again at the same step.
    r.click("Close tutorial");
    assert!(r.find("tutorialDock").is_none() && r.view() == view);
    r.run_command("builderTutorial");
    r.click("tutorialBack");
    assert!(r.find("tutorialImage").is_none(), "step 6 of lesson 1 again");

    r.click("tutorialNext");
    r.click("tutorialLesson");
    r.click("1.  Build a room");
    click_next(&mut r, 20);
    assert!(r.find("tutorialDock").is_some());
    click_next(&mut r, 1);
    assert!(r.find("tutorialDock").is_none(), "finished");
    assert!(!r.ed.modified());
    assert_eq!((r.ed.world.count, r.ed.world.selection), (count, selection));
}

#[test]
fn every_step_begins_at_its_top_and_ends_in_sight() {
    let mut r = robot();
    r.run_command("builderTutorial");
    for step in 0..21 {
        let (dock, title) = (r.place("tutorialDock"), r.place("tutorialTitle"));
        assert!(dock.contains_rect(title), "step {step}");
        r.move_to(title.center());
        r.wheel(-40.0);
        let check = r.place("tutorialCheck");
        assert!(check.max.y < r.place("tutorialNext").min.y && check.min.x >= dock.min.x, "step {step}");
        r.click("tutorialNext");
    }
}

#[test]
fn in_a_small_window_the_tutorial_floats() {
    let mut r = Robot::new(assets(), 980.0, 670.0, 1.0);
    let view = r.view();
    r.run_command("builderTutorial");
    r.wait();
    assert_eq!(r.view(), view, "nothing moves");
    let dock = r.place("tutorialDock");
    let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(980.0, 670.0));
    assert!(whole.contains_rect(dock) && dock.min.x > r.place("Erase").max.x, "the tools stay free");
    picture(&mut r, "tutorial-small");
    // A click on it does not build.
    let count = r.ed.world.count;
    r.click_at(r.place("tutorialTitle").center(), PointerButton::Secondary);
    assert_eq!(r.ed.world.count, count);
    // It can be moved by its title, but never out of the window.
    let bar = dock.center_top() - egui::vec2(0.0, 18.0);
    r.drag(bar, bar + egui::vec2(200.0, 0.0), PointerButton::Primary);
    assert!((r.place("tutorialDock").min.x - dock.min.x - 200.0).abs() < 30.0);
    let bar = r.place("tutorialDock").center_top() - egui::vec2(0.0, 18.0);
    r.drag(bar, egui::pos2(-500.0, 2000.0), PointerButton::Primary);
    assert!(whole.contains_rect(r.place("tutorialDock")));
    r.click("tutorialNext");
    assert!(r.enabled("tutorialBack"));
}
