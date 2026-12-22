//! Parts and linked copies: the tree, the review of updates, exceptions and radial copies.

use super::{floor, picture, robot};
use egui::Key;
use strata::gui::Robot;
use strata::gui::editor::Tab;
use strata_core::parts::{Copy, Part, stack_copies};
use strata_core::{Area, Pos, World, block};
use strata_edit::{Outline, Tool};

fn pos(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn area(lo: [i32; 3], hi: [i32; 3]) -> Area {
    Area::new(lo.into(), hi.into())
}
/// Blocks and parts, opened as a project with the parts in front.
fn project(change: impl FnOnce(&mut World)) -> Robot {
    let mut w = World { title: "Parts".into(), ..World::default() };
    w.begin("Build");
    change(&mut w);
    assert!(w.commit());
    w.history.clear();
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.ed.show_tab(Tab::Parts);
    r.steps(3);
    r
}
/// A bay of 3 × 3 × 1 stone blocks and eleven linked copies with a gap between them.
fn bays(w: &mut World) {
    let bay = area([0, 0, 0], [2, 2, 0]);
    for p in bay.cells() {
        w.put(p, block("stone")).expect("a block");
    }
    stack_copies(w, bay, 0, 11, 1, Some("Bay")).expect("copies");
}
fn named(w: &mut World, name: &str, area: Area) {
    w.parts_mut().push(Part::new(name, area));
}
fn chosen(r: &Robot) -> Option<String> {
    // Only the buttons of a chosen row can be used.
    r.enabled("Frame").then(|| r.ed.world.selection.map(|a| format!("{:?}", a.lo)).unwrap_or_default())
}

#[test]
fn a_part_is_saved_found_and_forgotten() {
    let mut r = floor();
    r.run_command("openParts");
    assert!(!r.enabled("Save selection as part") && r.find("partsTree").is_none());
    let region = area([-2, 0, -2], [1, 0, 0]);
    r.ed.with(|tools, cx| tools.select(cx.world, Some(region)));
    r.step();
    r.key("Ctrl+G");
    assert!(r.find("partNameDialog").is_some());
    // The name is selected, so typing replaces it. Nothing to save without one.
    r.key("Del");
    r.step();
    assert!(!r.enabled("Save"));
    r.text("Stage");
    r.key_state(Key::Enter, true);
    r.steps(2);
    assert_eq!(r.ed.world.parts[0].name, "Stage");
    assert_eq!((r.ed.world.parts[0].source, r.ed.tab), (region, Tab::Parts));
    assert_eq!(r.ed.world.history.back().map(|e| e.name.as_str()), Some("Save part"));
    assert!(r.enabled("Frame") && r.enabled("Rename…") && !r.enabled("Review updates…"));

    // The same region is not saved twice, but shown.
    r.run_command("deselect");
    r.click("partsTree:0");
    assert_eq!(r.ed.world.selection, Some(region));
    r.click("Save selection as part");
    assert!(!r.ed.dialogs.any() && r.ed.world.parts.len() == 1);

    // Another needs another name.
    r.ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(Pos::ZERO))));
    r.step();
    r.click("Save selection as part");
    r.fill("partName", " STAGE ");
    assert!(!r.enabled("Save"));
    r.key("Esc");
    assert!(!r.ed.dialogs.any() && r.ed.world.parts.len() == 1);

    let count = r.ed.world.count;
    r.click("partsTree:0");
    r.click("forgetPart");
    assert!(r.ed.world.parts.is_empty() && r.ed.world.count == count);
    assert_eq!(r.ed.toast_text(), Some("Part forgotten  ·  Blocks kept"));
    assert!(r.find("partsTree").is_none());
}

#[test]
fn forgetting_one_part_does_not_choose_another() {
    let mut r = project(|w| {
        w.put(pos(0, 0, 0), block("stone")).expect("a block");
        w.put(pos(3, 0, 0), block("stone")).expect("a block");
        named(w, "A", area([0, 0, 0], [0, 0, 0]));
        named(w, "B", area([3, 0, 0], [3, 0, 0]));
    });
    assert_eq!(chosen(&r), None);
    r.click("partsTree:0");
    assert!(chosen(&r).is_some());
    let selected = r.ed.world.selection;
    r.click("forgetPart");
    assert_eq!((r.ed.world.parts.len(), r.ed.world.count), (1, 2));
    assert_eq!(r.ed.world.selection, selected);
    assert!(!r.enabled("forgetPart") && chosen(&r).is_none());
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.parts.len(), 2);
    assert!(r.enabled("forgetPart"), "the selected region is a part again");
}

#[test]
fn the_tree_and_the_view_follow_each_other() {
    let mut r = project(|w| {
        bays(w);
        named(w, "Row", area([0, 0, 0], [46, 2, 0]));
    });
    // The bay lies in the row.
    assert_eq!(r.find("partsTree:2").map(|_| ()), None);
    r.click("partsTree:1:open");
    assert!(r.find("partsTree:3").is_some());
    r.click("partsTree:3");
    assert_eq!(r.ed.world.selection, Some(area([8, 0, 0], [10, 2, 0])));
    assert_eq!(r.ed.tools.tool(), Tool::Select);
    assert!(r.enabled("forgetPart") && !r.enabled("Rename…") && !r.enabled("Stack linked…"));

    // Select another copy in the view, far down in the list.
    r.click("partsTree:1:open");
    r.ed.with(|tools, cx| tools.select(cx.world, Some(area([44, 0, 0], [46, 2, 0]))));
    r.steps(2);
    assert!(r.find("partsTree:12").is_some(), "its row was opened and scrolled to: {:?}", r.names());
    assert!(r.enabled("Frame"));

    // Pointing outlines the region, and nothing stays behind.
    r.wheel(10.0);
    let row = r.place("partsTree:0").center();
    r.move_to(row);
    assert_eq!(r.ed.marks["parts"][0].outline, Outline::Cells(area([0, 0, 0], [46, 2, 0])));
    r.ed.show_tab(Tab::Blocks);
    r.steps(2);
    assert!(!r.ed.marks.contains_key("parts"));
    r.ed.show_tab(Tab::Parts);
    r.steps(2);

    // Two clicks frame it, also above the clip.
    (r.ed.tools.planes.cut, r.ed.tools.planes.origin.y) = (true, 0);
    r.ed.tools.camera.target.x += 30.0;
    let before = r.ed.tools.camera.target;
    r.click_at(row, egui::PointerButton::Primary);
    assert!(r.ed.tools.planes.cut);
    r.click_at(row, egui::PointerButton::Primary);
    assert!(!r.ed.tools.planes.cut && r.ed.tools.camera.target != before);
}

#[test]
fn the_keyboard_walks_through_the_tree() {
    let mut r = project(|w| {
        bays(w);
        (0..9).for_each(|i| named(w, &format!("Room {i}"), area([i, 9, 0], [i, 9, 0])));
    });
    r.fill("partsSearch", "bay");
    r.key("Down");
    assert_eq!(r.ed.world.selection, Some(area([0, 0, 0], [2, 2, 0])));
    r.key("Right");
    assert!(r.find("partsTree:1").is_some(), "opened with the arrow");
    r.key("Down");
    assert_eq!(r.ed.world.selection.map(|a| a.lo), Some(pos(4, 0, 0)));
    r.key("Left");
    assert_eq!(r.ed.world.selection.map(|a| a.lo), Some(pos(0, 0, 0)));
    r.key("Left");
    assert!(r.find("partsTree:1").is_none());
    // Enter in the search takes the first that was found and frames it.
    r.fill("partsSearch", "room 7");
    r.key("Enter");
    assert_eq!(r.ed.world.selection.map(|a| a.lo), Some(pos(7, 9, 0)));
}

#[test]
fn a_part_is_renamed_in_its_row() {
    let mut r = project(|w| {
        w.put(pos(0, 0, 0), block("stone")).expect("a block");
        named(w, "A", area([0, 0, 0], [0, 0, 0]));
        named(w, "B", area([0, 0, 0], [3, 0, 0]));
    });
    r.click("partsTree:1");
    r.click("Rename…");
    r.text("b");
    assert_eq!(r.ed.world.parts[0].name, "A", "nothing happens before Enter");
    r.key_state(Key::Enter, true);
    r.steps(2);
    assert!(r.find("partName").is_some(), "the name is taken, so the field stays");
    r.fill("partName", " Cap ");
    r.key_state(Key::Enter, true);
    r.steps(2);
    let names = |r: &Robot| r.ed.world.parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&r), ["Cap", "B"]);
    assert_eq!(r.ed.world.history.back().map(|e| e.name.as_str()), Some("Rename part"));
    // Esc and an empty name leave it as it is.
    for (text, key) in [("Roof", Key::Escape), ("  ", Key::Enter)] {
        r.right_click("partsTree:1");
        r.click("partMenu:Rename…");
        r.steps(2);
        r.key("Ctrl+A");
        r.text(text);
        r.key_state(key, true);
        r.steps(2);
        assert!(r.find("partName").is_none());
    }
    assert_eq!(names(&r), ["Cap", "B"]);
}

#[test]
fn many_parts_can_be_searched() {
    let mut r = project(|w| {
        w.put(pos(0, 0, 0), block("stone")).expect("a block");
        for i in 0..30 {
            named(w, &format!("Room {i}"), area([i * 4, 0, 0], [i * 4 + 2, 2, 2]));
        }
        named(w, "House", area([0, 0, 0], [130, 5, 5]));
    });
    r.fill("partsSearch", "room 2");
    r.step();
    // The house around them, room 2 and rooms 20 to 29.
    assert!(r.find("partsTree:0").is_some());
    r.click("partsTree:1");
    assert_eq!(r.ed.world.selection.map(|a| a.lo), Some(pos(8, 0, 0)));
    r.fill("partsSearch", "nothing like it");
    assert!(r.find("partsTree:0").is_none());
    r.click("partsSearch:clear");
    r.step();
    assert!(r.find("partsTree:0").is_some());
    // What is selected in the view is found again, whatever was searched.
    r.fill("partsSearch", "house");
    r.ed.with(|tools, cx| tools.select(cx.world, Some(area([100, 0, 0], [102, 2, 2]))));
    r.steps(3);
    assert!(r.find("partsTree:26").is_some(), "{:?}", r.names());
}

#[test]
fn copies_are_reviewed_and_updated() {
    let mut r = project(bays);
    r.click("partsTree:0");
    r.click("Review updates…");
    r.wait();
    assert_eq!(r.ed.toast_text(), Some("All copies match the source"));
    assert!(!r.ed.dialogs.any());

    // One block more, one other and one less in the source.
    r.ed.apply("Edit", |w| {
        w.put(pos(0, 0, 0), block("oak_planks"))?;
        w.put(pos(1, 1, 0), strata_core::Id::AIR)?;
        w.put(pos(2, 2, 0), block("glass"))
    });
    r.click("Review updates…");
    r.wait();
    assert!(r.find("reviewUpdatesDialog").is_some());
    assert!(!r.ed.previews["updates"].vertices.is_empty());
    assert!(!r.ed.previews["updates removed"].vertices.is_empty());
    assert_eq!(r.ed.marks["updates"].len(), 11);
    // A look at one copy, and at the positions.
    let before = r.ed.tools.camera.target;
    r.click("changedCopies:2");
    assert_ne!(r.ed.tools.camera.target, before);
    r.click("Changed positions");
    r.click("changedPositions:1");
    let count = r.ed.world.count;
    // Enter does not overwrite anything.
    r.key("Enter");
    assert!(!r.ed.dialogs.any() && r.ed.world.count == count);
    assert!(r.ed.previews.is_empty() && !r.ed.marks.contains_key("updates"));

    r.click("Review updates…");
    r.wait();
    r.click("Update copies");
    assert_eq!(r.ed.world.count, count - 11);
    assert_eq!(r.ed.world.get(pos(44, 0, 0)), block("oak_planks"));
    assert_eq!(r.ed.world.history.back().map(|e| e.name.as_str()), Some("Update linked copies"));
    r.click("Review updates…");
    r.wait();
    assert_eq!(r.ed.toast_text(), Some("All copies match the source"));
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, count);
}

#[test]
fn a_review_follows_changes_behind_it() {
    let mut r = project(bays);
    r.click("partsTree:0");
    r.ed.apply("Edit", |w| w.put(pos(0, 0, 0), block("glass")));
    r.click("Review updates…");
    r.wait();
    assert!(r.enabled("Update copies"));
    // Somebody else, such as Claude, builds on.
    r.ed.apply("Edit", |w| w.put(pos(1, 0, 0), block("glass")));
    r.step();
    assert!(!r.enabled("Update copies"), "the figures are of an earlier state");
    r.wait();
    r.click("Update copies");
    assert_eq!(r.ed.world.get(pos(45, 0, 0)), block("glass"));
}

#[test]
fn the_cottage_of_the_tutorial() {
    let mut r = robot();
    r.ed.open_example("exampleCottage");
    r.wait();
    assert_eq!((r.ed.world.count, r.ed.world.parts.len(), r.ed.tab), (273, 1, Tab::Parts));
    let part = r.ed.world.parts[0].clone();
    assert_eq!((part.name.as_str(), part.copies.len()), ("Roof profile", 8));
    assert_eq!(r.ed.world.selection, Some(part.source));
    assert!(r.find("partsTree:3").is_some(), "its copies are shown");
    r.ed.apply("Replace", move |w| {
        let mut stairs = Vec::new();
        w.visit(part.source, |p, id| stairs.push((p, id)));
        for (p, id) in stairs.into_iter().filter(|(_, id)| id.name().contains("spruce_stairs")) {
            w.put(p, block(&id.name().replace("spruce_stairs", "oak_stairs")))?;
        }
        Ok(())
    });
    r.click("Review updates…");
    r.wait();
    picture(&mut r, "parts-review-cottage");
    r.click("Update copies");
    let mut oak = 0;
    r.ed.world.visit(r.ed.world.bounds(), |_, id| oak += usize::from(id.name().contains("oak_stairs")));
    assert_eq!(oak, 54);
    r.click("Review updates…");
    r.wait();
    assert_eq!(r.ed.toast_text(), Some("All copies match the source"));
}

#[test]
fn a_copy_is_detached() {
    let mut r = project(bays);
    r.click("partsTree:0:open");
    r.click("partsTree:2");
    let count = r.ed.world.count;
    r.click("forgetPart");
    assert_eq!(r.ed.world.parts[0].copies.len(), 10);
    assert_eq!(r.ed.world.count, count);
    assert_eq!(r.ed.toast_text(), Some("Copy detached  ·  Blocks kept"));
    // The part stays chosen, not another copy.
    assert_eq!(r.ed.world.selection, Some(r.ed.world.parts[0].source));
    assert!(r.enabled("Rename…"));
}

#[test]
fn a_region_is_protected_from_updates() {
    let mut r = project(bays);
    r.click("partsTree:0");
    r.click("partSettings");
    assert!(!r.enabled("Protect current selection"));
    assert!(!r.enabled("pivotX"));
    r.click("Anchor source rotations and reflections at this pivot");
    r.fill("pivotX", "1.7");
    r.key("Tab");
    assert_eq!(r.ed.marks["part"].len(), 4);
    r.click("Save");
    assert_eq!(r.ed.world.parts[0].pivot_twice, Some(pos(3, 2, 0)));
    assert!(!r.ed.marks.contains_key("part"));

    let corner = area([4, 0, 0], [5, 0, 0]);
    r.ed.with(|tools, cx| tools.select(cx.world, Some(corner)));
    r.steps(2);
    r.click("partSettings");
    r.click("Protect current selection");
    assert!(!r.enabled("Protect current selection"));
    r.click("partExceptions:0");
    r.click("Remove exception");
    r.click("Protect current selection");
    r.click("Save");
    assert_eq!(r.ed.world.parts[0].copies[0].overrides, [area([0, 0, 0], [1, 0, 0])]);
    assert_eq!(r.ed.world.history.back().map(|e| e.name.as_str()), Some("Part settings"));
    r.ed.apply("Edit", |w| w.put(pos(0, 0, 0), block("glass")));
    r.click("Review updates…");
    r.wait();
    r.click("Update copies");
    let blocks = [4, 8].map(|x| r.ed.world.get(pos(x, 0, 0)));
    assert_eq!(blocks, [block("stone"), block("glass")]);
    // Nothing changed, so there is nothing to undo.
    let steps = r.ed.world.history.len();
    r.click("partSettings");
    r.click("Save");
    assert_eq!(r.ed.world.history.len(), steps);
}

#[test]
fn radial_copies_show_before_they_are_made() {
    let mut r = project(|w| {
        w.put(pos(0, 0, 0), block("minecraft:oak_stairs[facing=east,half=bottom,shape=straight]"))
            .expect("a");
        w.put(pos(1, 0, 0), block("stone")).expect("a block");
    });
    r.ed.with(|tools, cx| tools.select(cx.world, Some(area([0, 0, 0], [1, 0, 0]))));
    r.steps(2);
    r.run_command("radialCopies");
    r.wait();
    assert!(!r.ed.previews["radial"].vertices.is_empty() && r.enabled("Create copies"));
    // The view beside the dialog can show all of them.
    let camera = r.ed.tools.camera.target;
    r.click("Frame copies");
    assert!(r.ed.tools.camera.target != camera && r.ed.dialogs.any());
    assert!(r.place("radialDialog").min.x > r.view().center().x);
    let count = r.ed.world.count;
    let first = r.ed.previews["radial"].vertices.clone();
    // Moving the pivot moves the copies, and nothing is built yet.
    r.fill("pivotX", "8,5");
    r.fill("pivotZ", "8.5");
    r.key("Tab");
    r.wait();
    assert_ne!(first.len(), 0);
    assert!(*first != *r.ed.previews["radial"].vertices);
    // A half and a whole coordinate cannot be turned by 90°.
    r.fill("pivotZ", "8");
    r.key("Tab");
    r.wait();
    assert!(!r.enabled("Create copies") && r.ed.previews["radial"].vertices.is_empty());
    r.click("2 positions   ·   180° apart");
    r.wait();
    assert!(r.enabled("Create copies"));
    r.click("4 positions   ·   90° steps");
    r.click("Beside selection");
    r.wait();
    r.click("Link wings to source");
    r.wait();
    r.click("Create copies");
    assert!(!r.ed.dialogs.any() && r.ed.previews.is_empty() && !r.ed.marks.contains_key("radial"));
    assert_eq!(r.ed.world.count, count * 4);
    let part = &r.ed.world.parts[0];
    assert_eq!((part.name.as_str(), part.copies.len()), ("Radial 1", 3));
    assert_eq!(part.copies.iter().map(|c: &Copy| c.orientation).collect::<Vec<_>>(), [1, 2, 3]);
    r.key("Ctrl+Z");
    assert_eq!((r.ed.world.count, r.ed.world.parts.len()), (count, 0));
}

#[test]
fn radial_copies_ask_before_they_replace() {
    let mut r = project(|w| {
        w.put(pos(1, 0, 0), block("oak_planks")).expect("a block");
        w.put(pos(-1, 0, 0), block("stone")).expect("a block");
    });
    r.run_command("openParts");
    r.ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(pos(1, 0, 0)))));
    r.steps(2);
    r.run_command("radialCopies");
    r.click("Origin");
    r.wait();
    assert!(!r.enabled("Create copies"));
    assert!(!r.ed.previews["radial occupied"].vertices.is_empty());
    r.click("Replace occupied blocks");
    assert!(r.enabled("Create copies"));
    // Any change takes the permission back.
    r.click("2 positions   ·   180° apart");
    r.wait();
    assert!(!r.enabled("Create copies"));
    r.click("Replace occupied blocks");
    r.click("Create copies");
    assert_eq!(r.ed.world.get(pos(-1, 0, 0)), block("oak_planks"));
    // Stairs cannot stand on end.
    r.ed.apply("Stairs", |w| w.put(pos(1, 0, 0), block("oak_stairs[facing=east]")));
    r.ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(pos(1, 0, 0)))));
    r.steps(2);
    r.run_command("radialCopies");
    r.click("XY   ·   Front");
    r.wait();
    assert!(!r.enabled("Create copies") && !r.enabled("Link wings to source"));
    r.key("Esc");
    assert!(r.ed.previews.is_empty());
}
