//! The tutorial and the README, followed word for word as a new user does.

use super::{part, picture, robot};
use egui::{PointerButton, Pos2, vec2};
use strata::gui::Robot;
use strata_core::format::load_file;
use strata_core::intent::clear_count;
use strata_core::objects::entity_cell;
use strata_core::survey::survey;
use strata_core::{Area, Pos, block};
use strata_edit::Tool;
use strata_plan::checks::{Around, check_build};
use strata_plan::materials::count_states;

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn rest(r: &mut Robot) {
    (0..4).for_each(|_| r.wait());
}
fn press(r: &mut Robot, name: &str) {
    r.click(name);
    rest(r);
}
/// Through the menus of the title bar, the last one is what to do.
fn menu(r: &mut Robot, path: &[&str]) {
    // A tool is called Build as well.
    if path[0] == "Build" {
        r.key("Alt+B")
    } else {
        r.click(path[0])
    }
    path[1..].iter().for_each(|name| r.click(name));
    rest(r);
}
fn said(r: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    r.names().iter().find_map(|n| n.strip_prefix(&start)).unwrap_or_default().to_owned()
}
fn table(r: &Robot, name: &str) -> Vec<String> {
    (0..).map_while(|i| r.find(&format!("{name}:{i}")).map(|_| said(r, &format!("{name}:{i}")))).collect()
}
fn take(r: &mut Robot, words: &str) {
    r.key("/");
    r.text(words);
    r.key("Enter");
}
/// Selection bounds, typed with Tab from field to field.
fn bounds(r: &mut Robot, corners: [[i32; 3]; 2]) {
    r.key("N");
    assert_eq!(r.ed.dialogs.top(), Some("boundsDialog"));
    for (i, value) in corners.iter().flatten().enumerate() {
        if i > 0 {
            r.key("Tab");
        }
        r.text(&value.to_string());
    }
}
/// Where a point of the model is in the window.
fn point(r: &Robot, p: [f64; 3]) -> Pos2 {
    let view = r.ed.tools.camera.settled(&r.ed.tools.planes);
    let (_, scale) = r.ed.view_size();
    let at = view.project(p.into()).expect("in front of the eye") / scale;
    r.view().min + vec2(at.x as f32, at.y as f32)
}

#[test]
fn build_a_room() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    r.key("Ctrl+N");
    rest(&mut r);
    assert_eq!(r.ed.world.count, 0);
    r.key("B");
    let ground = part(&r, 0.5, 0.7);
    r.click_at(ground, PointerButton::Secondary);
    assert_eq!(r.ed.world.count, 1, "a right click places");
    r.click_at(ground - vec2(0.0, 6.0), PointerButton::Primary);
    assert_eq!(r.ed.world.count, 0, "a left click breaks");

    take(&mut r, "stone bricks");
    assert_eq!(r.ed.tools.settings.selected, block("stone_bricks"));
    bounds(&mut r, [[0, 0, 0], [8, 4, 6]]);
    r.click("Select");
    r.key("G");
    assert_eq!(r.ed.world.count, 315, "filled by mistake");
    r.key("Ctrl+Z");
    menu(&mut r, &["Build", "shellSelection"]);
    r.key("F");
    r.key("H");
    let middle = part(&r, 0.5, 0.5);
    r.drag(middle, middle + vec2(120.0, 40.0), PointerButton::Primary);
    assert_eq!(r.ed.world.count, 210);
    r.steps(60);

    // The cutaway.
    r.key("F2");
    r.fill("workplaneCoordinate", "3");
    r.key("Escape");
    r.key("Y");
    assert_eq!((r.ed.tools.planes.cut, r.ed.tools.planes.origin.y), (true, 3));
    r.key("Y");
    r.key("Home");
    assert!(!r.ed.tools.planes.cut);

    bounds(&mut r, [[4, 1, 6], [4, 2, 6]]);
    r.key("Enter");
    assert_eq!(r.ed.world.selection, Some(Area::new(at(4, 1, 6), at(4, 2, 6))));
    r.key("Delete");
    assert_eq!(r.ed.world.count, 208);
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, 210);
    r.key("Ctrl+Shift+Z");

    take(&mut r, "glass");
    assert_eq!(r.ed.tools.settings.selected, block("glass"), "plain Glass comes first");
    for corners in [[[1, 2, 6], [2, 3, 6]], [[6, 2, 6], [7, 3, 6]]] {
        bounds(&mut r, corners);
        r.click("Select");
        r.key("G");
    }
    r.key("Ctrl+M");
    rest(&mut r);
    press(&mut r, "materialsMode");
    press(&mut r, "Placed blocks");
    assert!(table(&r, "materialsTable")[0].starts_with("Glass | 4"), "only the window that is selected");
    press(&mut r, "materialsScope");
    press(&mut r, "Whole project");
    assert!(table(&r, "materialsTable")[1].starts_with("Glass | 8"));
    r.key("Escape");
    r.key("Escape");
    r.key("F");
    r.steps(60);
    assert_eq!((r.ed.world.count, r.ed.world.selection), (208, None));
    r.key("Ctrl+M");
    rest(&mut r);
    press(&mut r, "materialsMode");
    press(&mut r, "Placed blocks");
    let rows = table(&r, "materialsTable");
    assert!(rows[0].starts_with("Stone Bricks | 200") && rows[1].starts_with("Glass | 8"), "{rows:?}");
    r.key("Escape");

    let file = folder.path().join("Stone room.strata");
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    assert_eq!(load_file(&file).expect("the room").world.count, 208);
    r.key("Ctrl+L");
    rest(&mut r);
    r.click("layerChoice");
    press(&mut r, "Y = 2");
    assert!(said(&r, "layerHeading").starts_with("3 of 5"), "{}", said(&r, "layerHeading"));
    r.key("Escape");
    r.key("Ctrl+Shift+M");
    rest(&mut r);
    assert!(said(&r, "checksSummary").ends_with("0 flagged"), "{}", said(&r, "checksSummary"));
    r.key("Escape");

    // The next lesson opens at once after saving, and asks when there is something to lose.
    r.key("B");
    r.click_at(part(&r, 0.5, 0.7), PointerButton::Secondary);
    assert_eq!(r.ed.world.count, 209);
    r.key("Ctrl+N");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("unsavedDialog"));
}

#[test]
fn change_a_linked_roof() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    menu(&mut r, &["File", "Open example", "exampleCottage"]);
    let source = r.ed.world.parts[0].source;
    assert_eq!((r.ed.world.count, r.ed.world.selection), (273, Some(source)));
    r.click("Parts");
    rest(&mut r);
    take(&mut r, "oak stairs");
    assert_eq!(r.ed.tools.settings.selected, block("oak_stairs"));
    r.key("Ctrl+R");
    rest(&mut r);
    r.click("replaceFromList");
    let entries = r.names().into_iter().filter(|n| n.contains("minecraft:spruce_stairs")).collect::<Vec<_>>();
    assert_eq!(entries.len(), 2, "{entries:?}");
    press(&mut r, &entries[0]);
    press(&mut r, "Match all states of this block");
    assert_eq!(said(&r, "replaceSummary"), "6 blocks will change  ·  2 resulting states");
    press(&mut r, "Replace");
    r.click("Parts");
    rest(&mut r);
    press(&mut r, "partsTree:0");
    assert!(r.enabled("Pivot and exceptions…"));
    press(&mut r, "Review updates…");
    assert_eq!(table(&r, "changedCopies").len(), 8);
    press(&mut r, "Update copies");
    assert_eq!(r.ed.world.count, 273);
    r.key("Escape");
    r.key("F");
    let file = folder.path().join("Oak cottage.strata");
    r.answer_file(Some(file));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    let file = folder.path().join("Oak cottage.litematic");
    r.answer_file(Some(file.clone()));
    menu(&mut r, &["Export", "exportLitematic"]);
    // The picture for the file is drawn by the graphics card.
    if picture(&mut r, "guide-roof").is_none() {
        return;
    }
    rest(&mut r);
    assert_eq!(r.ed.toast_text(), Some("Exported Oak cottage.litematic"));
    r.answer_file(Some(file));
    r.key("Ctrl+O");
    rest(&mut r);
    r.key("Ctrl+M");
    rest(&mut r);
    press(&mut r, "materialsMode");
    press(&mut r, "Placed blocks");
    assert_eq!(said(&r, "materialsSummary"), "273 blocks");
    let rows = table(&r, "materialsTable");
    assert!(rows[1].starts_with("Oak Stairs | 54") && rows[2].starts_with("Oak Slab | 9"), "{rows:?}");
}

#[test]
fn revise_a_furnished_shop() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    menu(&mut r, &["File", "Open example", "exampleShop"]);
    let file = folder.path().join("Bakery.strata");
    r.answer_file(Some(file.clone()));
    r.key("Ctrl+Shift+S");
    rest(&mut r);
    assert!(r.ed.tools.planes.cut && r.ed.tools.planes.origin.y == 63);
    r.key("J");
    assert_eq!(r.ed.tools.tool(), Tool::Detail);
    let shown =
        r.ed.world.entities.iter().find(|e| entity_cell(e) == Some(at(3, 62, 7))).expect("it").clone();
    let place = shown.get("Pos").expect("a place").items();
    let place = [0, 1, 2].map(|i| place[i].as_f64().expect("a number"));
    let on = point(&r, [place[0], place[1] + 0.15, place[2]]);
    r.move_to(on);
    r.steps(4);
    r.click_at(on, PointerButton::Primary);
    rest(&mut r);
    assert_eq!(r.ed.world.entities.iter().filter(|e| e.text("text").contains("Market")).count(), 2);
    r.fill("displayText", "Bakery");
    rest(&mut r);
    assert!(r.ed.details.said.changes.contains("Market  →  Bakery"), "{:?}", r.ed.details.said);
    press(&mut r, "Apply");
    assert!(!r.ed.dialogs.any());

    // The chest behind the stand.
    let camera = r.ed.tools.camera;
    r.steps(60);
    let on = point(&r, [4.5, 62.6, 5.5]);
    r.move_to(on);
    r.steps(4);
    r.click_at(on, PointerButton::Primary);
    rest(&mut r);
    press(&mut r, "Block details");
    r.click("detailBlock");
    press(&mut r, "Chest    ·    4  62  5");
    r.click("storage8");
    r.fill("count8", "8");
    rest(&mut r);
    r.steps(60);
    let (panel, chest) = (r.place("detailPanel"), point(&r, [4.5, 62.5, 5.5]));
    assert!(r.view().contains(chest) && !panel.contains(chest), "{chest:?} is behind {panel:?}");
    assert!(r.ed.details.said.changes.contains("12  →  8"), "{:?}", r.ed.details.said);
    press(&mut r, "Apply");
    assert!(!r.ed.dialogs.any(), "{:?}", r.ed.details.said);
    let diamonds = [at(4, 62, 5), at(13, 62, 5)].map(|p| {
        let chest = r.ed.world.tile(p).expect("a chest");
        let items = chest.get("Items").expect("items").items();
        let diamonds = items.iter().filter(|i| i.text("id") == "minecraft:diamond");
        diamonds.filter_map(|i| i.get("count")?.as_i64()).sum::<i64>()
    });
    assert_eq!(diamonds, [8, 12]);

    assert_eq!((r.ed.tools.camera.target, r.ed.tools.camera.distance), (camera.target, camera.distance));

    // Day and night.
    for light in ["Night", "Day"] {
        menu(&mut r, &["View", "clientPreview"]);
        press(&mut r, light);
        press(&mut r, "Apply");
        let file = folder.path().join(format!("{light}.png"));
        r.answer_file(Some(file.clone()));
        menu(&mut r, &["Export", "exportPicture"]);
        if picture(&mut r, light).is_some() {
            rest(&mut r);
            assert_eq!(r.ed.toast_text(), Some(&*format!("Exported {light}.png")));
        }
    }

    menu(&mut r, &["Plan", "reviewRevisions"]);
    press(&mut r, "revisionList:0");
    let summary = said(&r, "revisionSummary");
    assert!(summary.starts_with("0 added   ·   1 changed   ·   0 removed"), "{summary}");
    assert!(summary.ends_with("Entity data changed"), "{summary}");
    r.fill("revisionName", "Bakery");
    press(&mut r, "Approve current");
    r.key("Escape");
    r.key("Ctrl+S");
    rest(&mut r);
    assert_eq!(r.ed.toast_text(), Some("Saved Bakery.strata"));

    menu(&mut r, &["Plan", "constructionPhases"]);
    let summary = said(&r, "phaseSummary");
    assert!(
        summary.starts_with("68 blocks   ·   20 furnishing tasks   ·   Unassigned 0 blocks"),
        "{summary}"
    );
    r.click("phaseCrew");
    press(&mut r, "Inventory   ·   Merchants");
    for (button, name) in [("phaseCSV", "crews.csv"), ("phasePDF", "sheets.pdf")] {
        let file = folder.path().join(name);
        r.answer_file(Some(file.clone()));
        press(&mut r, button);
        assert!(said(&r, "phaseNote").starts_with("Saved ") && file.exists(), "{}", said(&r, "phaseNote"));
    }
    let list = std::fs::read_to_string(folder.path().join("crews.csv")).expect("a list");
    let stock = list.lines().filter(|l| l.contains("minecraft:diamond")).map(|l| l.split(',').nth(4));
    assert_eq!(stock.collect::<Vec<_>>(), [Some("8"), Some("12")]);
    press(&mut r, "phaseCancel");
    assert!(!r.ed.dialogs.any());

    menu(&mut r, &["Plan", "constructionProgress"]);
    press(&mut r, "issueRemaining");
    press(&mut r, "Issue package");
    let file = folder.path().join("bakery.litematic");
    r.answer_file(Some(file.clone()));
    press(&mut r, ".litematic…");
    assert_eq!(
        (r.ed.dialogs.top(), &*said(&r, "archiveNote")),
        (Some("constructionArchive"), "Saved bakery.litematic")
    );
    let package = load_file(&file).expect("a package").world;
    assert_eq!((package.count, package.entities.len()), (68, 8));
    assert_eq!(clear_count(&package, package.bounds()).expect("a count"), 0, "nothing is removed");
    let shell = survey(&r.ed.world).expect("a survey").expect("a site").terrain.bounds();
    assert_eq!((shell.lo, r.ed.world.bounds().lo), (at(0, 60, 0), at(1, 61, 2)));
}

#[test]
fn check_a_route() {
    let mut r = robot();
    menu(&mut r, &["File", "Open example", "exampleWaterfront"]);
    assert_eq!(r.ed.world.count, 113_149);
    menu(&mut r, &["Build", "waterfrontDistrict"]);
    assert!(r.find("row A1").is_some() && r.enabled("districtTrace"), "A1 is chosen at first");
    assert!(said(&r, "row A1").ends_with("| Clear | Reachable"), "{}", said(&r, "row A1"));
    press(&mut r, "districtLadders");
    assert!(said(&r, "row A1").ends_with("| Clear | Blocked"), "{}", said(&r, "row A1"));
    press(&mut r, "districtLadders");
    press(&mut r, "districtTrace");
    assert!(!r.ed.dialogs.any() && r.ed.marks.contains_key("route"));
    r.steps(60);
    picture(&mut r, "guide-route-2");
    r.key("Escape");
    assert!(!r.ed.marks.contains_key("route"));

    bounds(&mut r, [[2, 0, 2], [8, 6, 11]]);
    r.key("Enter");
    menu(&mut r, &["Plan", "compareAlternatives"]);
    press(&mut r, "Routes and interior");
    for (name, value) in ["StartX", "StartY", "StartZ", "EndX", "EndY", "EndZ"].iter().zip([5, 1, 2, 4, 5, 8])
    {
        r.fill(name, &value.to_string());
    }
    press(&mut r, "analyzeRoute");
    let summary = said(&r, "routeSummary");
    assert!(summary.starts_with("Route found in 9 horizontal steps and 4 ladder steps."), "{summary}");
    press(&mut r, "Allow opening wooden doors");
    press(&mut r, "analyzeRoute");
    let summary = said(&r, "routeSummary");
    assert!(summary.starts_with("This route requires opening a door. Inspect 5, 1, 5"), "{summary}");
}

#[test]
fn the_field_trial_starts_from_equal_sites() {
    let trials = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../trials");
    let load = |name: String| load_file(&trials.join(name)).expect("a trial file").world;
    for (name, lo, hi) in [
        ("cottage", [0, 59, 0], [24, 60, 20]),
        ("courtyard", [0, 60, 0], [47, 67, 47]),
        ("bridge", [0, 60, 0], [155, 61, 12]),
        ("shop", [0, 60, 0], [16, 66, 10]),
        ("waterfront", [-15, -10, -7], [111, 15, 90]),
    ] {
        let corners = Area::new(Pos::from_array(lo), Pos::from_array(hi));
        let start = load(format!("{name}.strata"));
        let site = survey(&start).expect("a survey").expect("a site");
        for kind in ["bp", "litematic"] {
            let copy = load(format!("{name}-site.{kind}"));
            assert_eq!(copy.bounds(), corners, "{name} {kind}");
            assert!(corners.cells().all(|p| copy.get(p) == site.terrain.get(p)), "{name} {kind}");
        }
        assert_eq!(site.terrain.bounds(), corners);
        assert_eq!(check_build(&site.terrain, corners, Around::Nothing, 0).count, 0, "{name}");
        assert_eq!(start.count, if name == "waterfront" { 113_149 } else { 0 });
        assert_eq!(site.protected.len(), usize::from(name != "cottage"));
    }
}

/// "Try a revision" in the README.
#[test]
fn try_a_revision() {
    let mut r = robot();
    menu(&mut r, &["File", "Open example", "exampleCottage"]);
    take(&mut r, "oak stairs");
    r.key("Ctrl+R");
    rest(&mut r);
    press(&mut r, "replaceFromList");
    let entry = r.names().into_iter().find(|n| n.contains("minecraft:spruce_stairs")).expect("spruce stairs");
    press(&mut r, &entry);
    press(&mut r, "Match all states of this block");
    press(&mut r, "Replace");
    press(&mut r, "Parts");
    press(&mut r, "Review updates…");
    assert_eq!((0..9).filter(|i| r.find(&format!("changedCopies:{i}")).is_some()).count(), 8);
    press(&mut r, "Update copies");
    let of = |r: &Robot, area, name: &str| {
        let states = count_states(&r.ed.world, area);
        states.iter().filter(|(id, _)| id.base() == name).map(|(_, n)| n).sum::<i64>()
    };
    let oak = |r: &Robot| of(r, r.ed.world.bounds(), "minecraft:oak_stairs");
    assert_eq!(oak(&r), 54);
    r.key("Ctrl+Z");
    assert_eq!(oak(&r), 6, "the copies first");
    r.key("Ctrl+Z");
    assert_eq!(oak(&r), 0);

    menu(&mut r, &["File", "Open example", "exampleViaduct"]);
    assert_eq!(r.ed.world.count, 13_344);
    let (bay, gate) = (r.ed.world.parts[0].clone(), r.ed.world.parts[1].source);
    assert_eq!((&*bay.name, bay.copies.len()), ("Arcade bay", 10));
    press(&mut r, "partsTree:0");
    let sand = |r: &Robot| [bay.source, gate].map(|area| of(r, area, "minecraft:cut_sandstone"));
    assert_eq!(sand(&r), [472, 560]);
    let whole = of(&r, r.ed.world.bounds(), "minecraft:cut_sandstone");
    take(&mut r, "cut red sandstone");
    r.key("Ctrl+R");
    rest(&mut r);
    press(&mut r, "replaceFromList");
    press(&mut r, "replaceFrom:minecraft:cut_sandstone");
    press(&mut r, "Replace");
    assert_eq!(sand(&r), [0, 560]);
    press(&mut r, "Parts");
    press(&mut r, "Review updates…");
    press(&mut r, "Update copies");
    assert_eq!(sand(&r), [0, 560], "the gate keeps its own design");
    let red = of(&r, r.ed.world.bounds(), "minecraft:cut_red_sandstone");
    assert_eq!((red, whole - of(&r, r.ed.world.bounds(), "minecraft:cut_sandstone")), (472 * 11, 472 * 11));
    assert_eq!(r.ed.world.count, 13_344);

    menu(&mut r, &["File", "Open example", "exampleMill"]);
    press(&mut r, "Discard");
    assert_eq!(r.ed.world.count, 9869);
    r.key("Ctrl+L");
    rest(&mut r);
    press(&mut r, "layerChoice");
    press(&mut r, "Y = 6");
    assert!(said(&r, "layerHeading").starts_with("7 of 36"), "{}", said(&r, "layerHeading"));
    r.move_to(r.place("layerKey").center());
    r.wheel(-20.0);
    let shown = r.names().join("\n");
    assert!(shown.contains("spruce_door[facing=north") && shown.contains("ladder[facing=south"), "{shown}");
    press(&mut r, "layerJump");
    let planes = r.ed.tools.planes;
    assert_eq!((planes.axis, planes.origin.y, planes.cut), (1, 6, true));
    r.key("Y");
    assert!(!r.ed.tools.planes.cut, "the whole structure again");
}
