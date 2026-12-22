//! Sites, alternatives, revisions and teams.

use super::{part, picture, robot};
use egui::PointerButton;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use strata::gui::Robot;
use strata::gui::jobs::FileKind;
use strata_core::format::{load_bytes, load_file, write_file};
use strata_core::survey::{attach_survey, survey};
use strata_core::{Area, Part, Pos, World, block};
use strata_edit::{Mark, Outline};
use strata_plan::alternatives::Prices;
use strata_plan::delivery::site_changes;
use strata_plan::revisions::{
    SavedView, approved_design, approved_id, checkpoint, compare, pin, pins, revision_design, revisions,
};

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn area(a: [i32; 3], b: [i32; 3]) -> Area {
    Area::new(Pos::from_array(a), Pos::from_array(b))
}
fn fill(w: &mut World, area: Area, name: &str) {
    area.cells().for_each(|p| w.put(p, block(name)).expect("a block"));
}
fn world(edit: impl FnOnce(&mut World)) -> World {
    let mut w = World::default();
    change(&mut w, edit);
    w
}
fn change(w: &mut World, edit: impl FnOnce(&mut World)) {
    w.begin("Setup");
    edit(w);
    assert!(w.commit());
}
fn load(w: World) -> Robot {
    let mut r = robot();
    open(&mut r, w);
    r
}
fn open(r: &mut Robot, w: World) {
    r.ed.load(w, None).expect("a project");
    r.steps(3);
}
/// Nothing but surveyed ground.
fn surveyed(floor: Area) -> Robot {
    let ground = world(|w| fill(w, floor, "minecraft:dirt"));
    let mut design = World::default();
    change(&mut design, |w| attach_survey(w, &ground, floor.lo, 0).expect("a survey"));
    load(design)
}
fn viaduct() -> World {
    load_bytes(include_bytes!("../../../../examples/Suncrest Viaduct.strata")).expect("the viaduct")
}
fn select(r: &mut Robot, area: Area) {
    r.ed.with(|tools, cx| tools.select(cx.world, Some(area)));
    r.step();
}
/// Until nothing is under way, also what the end of other work started.
fn rest(r: &mut Robot) {
    (0..3).for_each(|_| r.wait());
}
/// What a text says that is known by its name.
fn said(r: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    r.names().iter().find_map(|n| n.strip_prefix(&start)).unwrap_or_default().to_owned()
}
fn boxes(r: &Robot, key: &str) -> Vec<(Area, [u8; 4])> {
    let one = |m: &Mark| match m.outline {
        Outline::Cells(area) => Some((area, m.color)),
        _ => None,
    };
    r.ed.marks.get(key).into_iter().flatten().filter_map(one).collect()
}
fn until(r: &mut Robot, what: &str, mut done: impl FnMut(&mut Robot) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(r) {
        assert!(Instant::now() < end, "{what} never happened");
        std::thread::sleep(Duration::from_millis(10));
        r.step();
    }
    r.steps(2);
}

// ---- Survey ----

/// The ground at Y 60 with a low wall across it.
fn ground() -> World {
    world(|w| {
        w.title = "Survey at Y60".into();
        fill(w, area([0, 60, 0], [155, 60, 12]), "minecraft:dirt");
        fill(w, area([25, 61, 6], [35, 61, 6]), "minecraft:dirt");
    })
}

#[test]
fn a_survey_is_aligned_attached_and_built_on() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("ground.strata");
    save(&ground(), &file);
    let mut r = load(World::default());
    // Cancelling the file dialog changes nothing.
    r.answer_file(None);
    r.run_command("siteChanges");
    rest(&mut r);
    assert_eq!(r.asked_files()[0].1, "Choose read-only site survey");
    assert!(!r.ed.dialogs.any());

    r.answer_file(Some(file.clone()));
    r.run_command("siteChanges");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("alignDialog"));
    rest(&mut r);
    assert_eq!(boxes(&r, "site")[0].0, area([0, 60, 0], [155, 61, 12]), "where it would be");
    r.click("Orientation");
    r.click("90°");
    r.fill("X", "-99");
    r.key("Tab");
    assert_eq!(boxes(&r, "site")[0].0, area([-99, 60, 0], [-87, 61, 155]), "turned and moved");
    // The view shows both beside the dialog, and is as before after Cancel.
    let looked = r.ed.tools.camera;
    // Enter in a field is OK. Cancel still stops it while the survey is packed.
    r.click("X");
    r.key_state(egui::Key::Enter, true);
    if r.ed.dialogs.any() {
        r.key("Escape");
    } else {
        r.key("Ctrl+Z");
    }
    rest(&mut r);
    assert!(survey(&r.ed.world).expect("no survey").is_none());
    assert!(r.ed.marks.is_empty(), "{:?} {:?}", r.ed.dialogs.top(), r.ed.marks);
    assert_ne!(r.ed.tools.camera.target, looked.target);

    r.answer_file(Some(file));
    r.run_command("siteChanges");
    rest(&mut r);
    r.click("Attach survey");
    rest(&mut r);
    assert!(!r.ed.dialogs.any() && r.ed.marks.is_empty());
    let site = survey(&r.ed.world).expect("a survey").expect("a survey");
    assert_eq!((site.terrain.count, r.ed.world.count), (2039, 0));
    r.key("Ctrl+Z");
    assert!(survey(&r.ed.world).expect("no survey").is_none());
    r.key("Ctrl+Y");

    // The viaduct replaces two cells of the wall. Declining leaves everything.
    let bridge = viaduct();
    let build = |ed: &mut strata::gui::editor::Editor| {
        let pattern = strata_core::Pattern::copy(&bridge, bridge.bounds(), true).expect("a pattern");
        ed.apply("Insert viaduct", |w| {
            pattern.stamp(w, at(0, 61, 0), strata_core::pattern::Stamp::default()).map(|_| ())
        });
    };
    build(&mut r.ed);
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"));
    r.key("Escape");
    assert_eq!((r.ed.world.count, r.ed.world.parts.len()), (0, 0));
    build(&mut r.ed);
    rest(&mut r);
    r.click("Apply to proposal");
    rest(&mut r);
    assert_eq!(r.ed.world.count, 13344);
    r.run_command("siteChanges");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("siteDialog"));
    assert!(said(&r, "siteSummary").contains("2 replacements"), "{}", said(&r, "siteSummary"));
    picture(&mut r, "site");

    // Protected ground refuses a block.
    assert!(!r.enabled("Protect current selection") && !r.enabled("Remove selected protection"));
    r.key("Escape");
    let wall = Area::at(at(27, 61, 6));
    select(&mut r, wall);
    r.run_command("siteChanges");
    r.click("Protect current selection");
    let protected = |r: &Robot| survey(&r.ed.world).expect("a survey").expect("a survey").protected.clone();
    assert_eq!((protected(&r), r.ed.dialogs.any()), (vec![wall], false));
    let before = r.ed.world.get(wall.lo);
    r.ed.apply("Glass", |w| w.put(wall.lo, block("minecraft:glass")).map(|_| ()));
    rest(&mut r);
    assert!(r.ed.dialogs.any(), "says why");
    r.key("Escape");
    assert_eq!(r.ed.world.get(wall.lo), before);
    r.ed.marks.clear();
    // Enter frames a protected area, and a click with the button releases it.
    select(&mut r, Area::at(at(0, 61, 0)));
    r.run_command("siteChanges");
    r.key("Down");
    assert!(r.enabled("Remove selected protection"));
    r.key("Enter");
    r.step();
    assert_eq!((r.ed.dialogs.any(), r.ed.world.selection), (false, Some(wall)));
    r.run_command("siteChanges");
    r.click("Protected areas:0");
    r.click("Remove selected protection");
    assert!(protected(&r).is_empty());

    r.run_command("siteChanges");
    r.click("Hide survey in viewport");
    assert!(!r.ed.tools.settings.show_site && !r.ed.dialogs.any());
    r.answer_file(Some(folder.path().join("changes.litematic")));
    r.run_command("siteChanges");
    rest(&mut r);
    r.click("Export changes   ·   .litematic");
    rest(&mut r);
    let package = load_file(&folder.path().join("changes.litematic")).expect("a package").world;
    assert_eq!(package.count, 13344, "only what is new, without the ground");
    r.run_command("siteChanges");
    r.click("Detach survey");
    assert!(survey(&r.ed.world).expect("no survey").is_none());
}

#[test]
fn a_file_without_ground_is_refused() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = robot();
    for bytes in [&b""[..], b"broken"] {
        let file = folder.path().join("nothing.strata");
        std::fs::write(&file, bytes).expect("a file");
        r.answer_file(Some(file));
        r.run_command("siteChanges");
        rest(&mut r);
        assert!(!r.ed.dialogs.has("alignDialog") && r.ed.dialogs.any());
        r.key("Escape");
        assert!(!r.ed.dialogs.any() && survey(&r.ed.world).expect("no survey").is_none());
    }
}

#[test]
fn all_changes_are_looked_at_before_an_answer() {
    let row = area([1, 0, 0], [400, 0, 0]);
    let floor = world(|w| fill(w, row, "minecraft:dirt"));
    let mut design = World::default();
    change(&mut design, |w| attach_survey(w, &floor, floor.bounds().lo, 0).expect("a survey"));
    let mut r = load(design);
    r.ed.tools.settings.show_site = false;
    let (camera, planes) = (r.ed.tools.camera, r.ed.tools.planes);
    r.ed.apply("Revise floor", |w| {
        fill(w, area([1, 0, 0], [200, 0, 0]), "minecraft:stone");
        w.intent.mark(area([201, 0, 0], [400, 0, 0]), true, "")
    });
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"));
    r.click("Inspect locations…");
    rest(&mut r);
    assert_eq!(
        (r.ed.dialogs.top(), said(&r, "siteCount").as_str()),
        (Some("siteLocations"), "400 locations")
    );
    r.key("End");
    r.click("Frame on model");
    assert_eq!(boxes(&r, "site")[0].0.lo, at(400, 0, 0));
    r.steps(60);
    let seen = r.ed.tools.camera;
    assert!(seen.target.distance(at(400, 0, 0).as_dvec3()) < 12.0 && seen.distance >= 9.0, "glided there");
    assert!(r.ed.tools.settings.show_site && r.ed.tools.planes.cut);
    picture(&mut r, "inspect");
    r.click("siteOperation");
    let entries = r.names().iter().filter(|n| n.ends_with("   ·   200")).count();
    assert_eq!(entries, 2, "every kind with its number");
    r.click("Replace   ·   200");
    rest(&mut r);
    assert_eq!(said(&r, "siteCount"), "200 locations");
    r.click("siteArea");
    let section = r.names().into_iter().find(|n| n.contains(" to 15, 15, 15")).expect("a section");
    r.click(&section);
    rest(&mut r);
    let some = said(&r, "siteCount");
    assert!(["15 locations", "16 locations"].contains(&some.as_str()), "one section, but {some}");
    // Closing asks again, and nothing of the look around is left.
    r.key("Escape");
    r.steps(2);
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"));
    assert_eq!((r.ed.tools.camera.target, r.ed.tools.camera.distance), (camera.target, camera.distance));
    assert_eq!((r.ed.tools.planes, r.ed.tools.settings.show_site), (planes, false));
    assert!(r.ed.marks.is_empty() && r.ed.world.selection.is_none());
    r.click("Apply to proposal");
    rest(&mut r);
    let changes = site_changes(&r.ed.world, row).expect("changes");
    assert_eq!(changes.list.len(), 400);
}

/// Pixels of bare dirt in the middle of the ground.
fn dirt(r: &mut Robot, name: &str) -> Option<usize> {
    let picture = picture(r, name)?;
    let middle = part(r, 0.5, 0.35) * 1.25;
    let (x, y) = (middle.x as usize, middle.y as usize);
    let row = |y| (x - 100..x + 100).map(move |x| (y * picture.width as usize + x) * 4);
    let brown = |i: usize| picture.rgba[i] > picture.rgba[i + 2];
    Some((y - 40..y + 40).flat_map(row).filter(|i| brown(*i)).count())
}
#[test]
fn cleared_ground_leaves_the_picture() {
    let mut r = surveyed(area([-20, 0, -20], [20, 0, 20]));
    let Some(whole) = dirt(&mut r, "ground") else { return };
    assert!(whole > 15_000, "{whole} of 16,000 pixels");
    r.ed.apply("Placement instructions", |w| w.intent.mark(area([-16, 0, -16], [16, 0, 16]), true, ""));
    rest(&mut r);
    r.click("Apply to proposal");
    rest(&mut r);
    let left = dirt(&mut r, "hole").expect("a picture");
    assert!(left < 1_000, "{left} pixels: the cleared cells are still drawn");
    r.key("Ctrl+Z");
    r.steps(2);
    assert_eq!(dirt(&mut r, "filled"), Some(whole), "undo brings them back");
}

// ---- Alternatives ----

const PROPOSAL: &str = r#"{"format":"strata-option-1","type":"floor","shape":"border","material":"minecraft:stone","trim":"minecraft:bricks"}"#;

fn compare_alternatives(r: &mut Robot) {
    r.run_command("compareAlternatives");
    rest(r);
    assert_eq!(r.ed.dialogs.top(), Some("alternativesDialog"));
}
fn price(r: &mut Robot, item: &str, value: &str) {
    r.click("Item prices");
    r.fill(item, value);
    r.key("Enter");
}
fn walk(r: &mut Robot, ends: [[i32; 3]; 2]) {
    r.click("Routes and interior");
    for (end, name) in ends.iter().zip(["Start", "End"]) {
        for (value, axis) in end.iter().zip(["X", "Y", "Z"]) {
            r.fill(&format!("{name}{axis}"), &value.to_string());
        }
    }
    // The last number counts although its field still has the keys.
    r.click("analyzeRoute");
    rest(r);
}

#[test]
fn floors_are_compared_priced_and_applied() {
    let mut r = load(World::default());
    r.run_command("compareAlternatives");
    assert_eq!(r.ed.toast_text(), Some("Select a footprint or room to compare."));
    let floor = area([0, 0, 0], [6, 0, 4]);
    open(&mut r, world(|w| fill(w, floor, "minecraft:diamond_block")));
    select(&mut r, floor);
    let revision = r.ed.world.revision;
    compare_alternatives(&mut r);
    price(&mut r, "minecraft:diamond_block", "10");
    r.click("Alternatives");
    assert!(said(&r, "option1").ends_with("-90.0%"), "{}", said(&r, "option1"));
    assert!(said(&r, "targetCost").contains("245.00"));
    // The option stands in the model, see-through, as well as in the small picture.
    assert!(r.ed.previews.contains_key("alternative") && r.ed.second.is_some());
    picture(&mut r, "alternatives");

    r.click("Routes and interior");
    r.click("analyzeRoute");
    rest(&mut r);
    let route = said(&r, "routeSummary");
    for part in ["10 horizontal steps", "35 usable floor", "34 of 35"] {
        assert!(route.contains(part), "{route}");
    }
    assert!(!r.ed.previews.contains_key("alternative"));

    r.click("Local proposal");
    let command = PROPOSAL.replace("minecraft:stone", "minecraft:command_block");
    let more = PROPOSAL.replace('}', r#","x":123}"#);
    let long = "x".repeat(5000);
    for refused in [command.as_str(), &more, "", "[1", &long] {
        r.fill("proposalJson", refused);
        r.click("reviewProposal");
        assert!(r.find("proposalJson").is_some() && !said(&r, "proposalStatus").is_empty(), "{refused}");
    }
    r.fill("proposalJson", PROPOSAL);
    r.click("reviewProposal");
    rest(&mut r);
    assert!(r.enabled("Apply selected option"), "{:?}", said(&r, "alternativeScope"));
    assert_eq!(
        (r.ed.world.revision, r.ed.world.extensions.is_empty()),
        (revision, true),
        "nothing was edited"
    );
    r.click("alternativeTrim");
    r.steps(40);
    r.click("minecraft:brown_concrete");
    rest(&mut r);
    r.click("Apply selected option");
    rest(&mut r);
    assert!(!r.ed.dialogs.any() && r.ed.previews.is_empty() && r.ed.second.is_none());
    let w = &r.ed.world;
    assert_eq!(
        (w.get(Pos::ZERO), w.get(at(1, 0, 1))),
        (block("minecraft:brown_concrete"), block("minecraft:stone"))
    );
    assert_eq!(Prices::read(w).get("minecraft:diamond_block"), 10.0);
    r.key("Ctrl+Z");
    let w = &r.ed.world;
    assert_eq!(w.get(Pos::ZERO), block("minecraft:diamond_block"));
    assert_eq!(Prices::read(w).get("minecraft:diamond_block"), 1.0);

    // A roof over the same place.
    compare_alternatives(&mut r);
    r.click("alternativeMode");
    r.click("Roof");
    rest(&mut r);
    r.click("Apply selected option");
    rest(&mut r);
    let w = &r.ed.world;
    assert_eq!(w.bounds().size(), at(7, 4, 5));
    assert_eq!(w.get(Pos::ZERO).props().get("facing").map(|v| v.as_str()), Some("east"));
}

#[test]
fn without_a_selection_options_are_only_shown() {
    let mut r = load(world(|w| fill(w, area([0, 0, 0], [6, 3, 4]), "minecraft:stone")));
    compare_alternatives(&mut r);
    assert!(said(&r, "alternativeStatus").starts_with("Preview only."));
    assert!(!r.enabled("Apply selected option"));
    r.click("alternativeRows:0");
    assert!(!r.enabled("alternativeMaterial") && !r.enabled("alternativeTrim"));
    r.key("Down");
    r.key("Down");
    r.step();
    assert!(r.enabled("alternativeMaterial"));
    r.key("Escape");
    assert!(!r.ed.dialogs.any() && r.ed.previews.is_empty() && r.ed.second.is_none());
}

#[test]
fn a_brief_goes_out_and_a_proposal_comes_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = |name: &str| folder.path().join(name);
    let mut r = load(world(|w| fill(w, area([0, 0, 0], [6, 0, 4]), "minecraft:stone")));
    compare_alternatives(&mut r);
    r.click("Local proposal");
    r.answer_file(None);
    r.click("Save brief…");
    rest(&mut r);
    assert_eq!(said(&r, "proposalStatus"), "");
    r.answer_file(Some(file("brief.json")));
    r.click("Save brief…");
    rest(&mut r);
    assert_eq!(said(&r, "proposalStatus"), "Brief saved on this computer.");
    let asked = r.asked_files();
    assert_eq!(asked[1], (FileKind::Save, "Save design brief".into(), "brief.json".into()));
    let brief: serde_json::Value =
        serde_json::from_slice(&std::fs::read(file("brief.json")).expect("a brief")).expect("JSON");
    assert!(brief.is_object());
    std::fs::write(file("long.json"), "x".repeat(5000)).expect("a file");
    std::fs::write(file("good.json"), PROPOSAL).expect("a file");
    for (name, status) in [
        ("long.json", "Choose a readable JSON file up to 4 KiB."),
        ("none.json", "Choose a readable JSON file up to 4 KiB."),
        ("good.json", ""),
    ] {
        r.answer_file(Some(file(name)));
        r.click("Load JSON…");
        rest(&mut r);
        assert_eq!(said(&r, "proposalStatus"), status, "{name}");
    }
    r.click("reviewProposal");
    rest(&mut r);
    assert!(r.find("alternativeRows").is_some());
}

#[test]
fn routes_go_around_walls_and_up_stairs() {
    let mut r = load(world(|w| {
        fill(w, area([0, 0, 0], [6, 0, 4]), "minecraft:stone");
        fill(w, area([3, 1, 0], [3, 1, 4]), "minecraft:stone");
    }));
    let room = area([0, 0, 0], [6, 3, 4]);
    let up = [[0, 1, 0], [6, 2, 2]];
    let found = |r: &Robot| said(r, "routeSummary").starts_with("Route found");
    select(&mut r, room);
    compare_alternatives(&mut r);
    walk(&mut r, [[0, 1, 0], [6, 1, 4]]);
    assert!(!found(&r));
    r.key("Escape");
    r.ed.apply("Stairs", |w| {
        w.put(at(3, 1, 2), block("minecraft:oak_stairs[facing=east]"))?;
        fill(w, area([4, 1, 2], [6, 1, 2]), "minecraft:stone");
        Ok(())
    });
    select(&mut r, room);
    compare_alternatives(&mut r);
    walk(&mut r, up);
    assert!(found(&r), "{}", said(&r, "routeSummary"));
    // Any change to the question takes the answer away.
    r.click("Allow ladders");
    r.step();
    assert!(!r.enabled("showRoute") && said(&r, "routeSummary").is_empty());
    r.click("analyzeRoute");
    rest(&mut r);
    r.click("showRoute");
    assert!(!r.ed.dialogs.any());
    let marks = boxes(&r, "route");
    let partial = marks.iter().find(|m| m.1 == [0xf5, 0xb4, 0x55, 255]).expect("a partial block");
    assert_eq!(partial.0, Area::at(at(3, 1, 2)));
    // Esc takes the route away before the selection.
    r.key("Escape");
    assert_eq!((r.ed.marks.contains_key("route"), r.ed.world.selection), (false, Some(room)));

    r.ed.apply("Beam", |w| w.put(at(3, 3, 2), block("minecraft:stone")).map(|_| ()));
    compare_alternatives(&mut r);
    walk(&mut r, up);
    assert!(!found(&r), "no room for the head");
    r.click("showRoute");
    assert!(r.ed.marks.contains_key("route"));
    r.ed.apply("Edit", |w| w.put(at(0, 3, 0), block("minecraft:stone")).map(|_| ()));
    r.step();
    assert!(!r.ed.marks.contains_key("route"), "the build changed");
}

#[test]
fn a_walk_through_the_waterfront() {
    let mut r = robot();
    r.run_command("exampleWaterfront");
    rest(&mut r);
    select(&mut r, area([2, 0, 2], [8, 6, 11]));
    let ends = [[5, 1, 2], [4, 5, 8]];
    compare_alternatives(&mut r);
    walk(&mut r, ends);
    assert!(said(&r, "routeSummary").starts_with("Route found"), "{}", said(&r, "routeSummary"));
    r.click("showRoute");
    let ring = |r: &Robot| boxes(r, "route").iter().map(|b| b.0.lo).collect::<Vec<_>>();
    assert_eq!(ring(&r)[..2], ends.map(Pos::from_array));
    picture(&mut r, "route");
    compare_alternatives(&mut r);
    r.click("Routes and interior");
    r.click("Allow opening wooden doors");
    walk(&mut r, ends);
    r.click("showRoute");
    assert_eq!(boxes(&r, "route").last(), Some(&(Area::at(at(5, 1, 5)), [0xff, 0x68, 0x69, 255])));
}

#[test]
fn enter_answers_one_question_at_a_time() {
    let floor = area([0, 0, 0], [6, 0, 4]);
    let mut r = surveyed(floor);
    select(&mut r, floor);
    compare_alternatives(&mut r);
    // Enter applies, which asks about the ground that is there.
    r.key("Enter");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"));
    // Enter again is Cancel there, and not another Apply behind it.
    r.key("Enter");
    rest(&mut r);
    assert_eq!((r.ed.dialogs.top(), r.ed.world.count), (Some("alternativesDialog"), 0));
    r.click("Apply selected option");
    rest(&mut r);
    r.click("Apply to proposal");
    rest(&mut r);
    assert_eq!((r.ed.dialogs.top(), r.ed.world.count), (None, 35));
}

// ---- Revisions ----

fn view() -> SavedView {
    SavedView {
        target: [28.5, 15.0, 12.0],
        yaw: 1.5,
        pitch: 0.3,
        distance: 154.25,
        ortho: false,
        clip: false,
        shadows: true,
        grid: true,
        terrain: true,
        night: false,
        plane: Pos::ZERO,
        axis: 1,
        palette: vec![block("minecraft:gold_block"); 9],
        slot: 3,
        selection: Some(Area::at(Pos::ZERO)),
        client: None,
    }
}

#[test]
fn revisions_are_saved_compared_and_restored() {
    let mut design = viaduct();
    let mut first = String::new();
    change(&mut design, |w| {
        first = checkpoint(w, "Bridge concept", true, &view()).expect("a revision");
    });
    let mut r = load(design);
    let (bar, camera) = (r.ed.tools.hotbar, r.ed.tools.camera);
    r.run_command("reviewRevisions");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("revisionsDialog"));
    assert!(r.find("revisionList:0").is_some() && r.find("revisionList:1").is_none());
    let [dialog, name, save, approve] =
        ["revisionsDialog", "revisionName", "Checkpoint", "Approve current"].map(|n| r.place(n));
    assert!(name.max.x < save.min.x && save.max.x < approve.min.x && approve.max.x <= dialog.max.x - 18.0);
    assert!(said(&r, "revisionSummary").starts_with("0 added"), "{}", said(&r, "revisionSummary"));
    r.click("Recall view and palette");
    let tools = &r.ed.tools;
    assert_eq!((tools.camera.target.to_array(), tools.camera.distance), ([28.5, 15.0, 12.0], 154.25));
    assert_eq!((tools.camera.yaw, tools.camera.pitch, tools.slot), (1.5, 0.3, 3));
    assert_eq!((tools.hotbar, r.ed.world.selection), ([block("minecraft:gold_block"); 9], view().selection));
    assert!(!r.ed.dialogs.any() && !r.ed.modified(), "a look is no edit");
    (r.ed.tools.hotbar, r.ed.tools.camera) = (bar, camera);

    // The name has the keys at once. Enter saves without approving.
    r.run_command("reviewRevisions");
    r.key("Enter");
    rest(&mut r);
    assert_eq!(revisions(&r.ed.world).len(), 1, "a revision needs a name");
    r.text("Review two");
    r.key("Enter");
    rest(&mut r);
    let all = revisions(&r.ed.world);
    assert_eq!((all.len(), all[0].name.as_str()), (2, "Review two"));
    assert_eq!(approved_id(&r.ed.world), Some(first.as_str()));
    assert_eq!(r.ed.dialogs.top(), Some("revisionsDialog"), "it stays open");

    // Remove a piece, add a piece, and see both beside the dialog.
    r.key("Escape");
    let (gone, new) = (area([0, 0, -6], [3, 4, -3]), area([0, 50, 0], [4, 50, 0]));
    let removed = gone.cells().filter(|p| !r.ed.world.get(*p).is_air()).count();
    r.ed.apply("Change", |w| {
        gone.cells().try_for_each(|p| w.put(p, strata_core::Id::AIR).map(|_| ()))?;
        fill(w, new, "minecraft:glass");
        Ok(())
    });
    rest(&mut r);
    let changed = r.ed.world.count;
    r.run_command("reviewRevisions");
    rest(&mut r);
    let summary = said(&r, "revisionSummary");
    assert!(summary.starts_with("5 added") && summary.contains(&format!("{removed} removed")), "{summary}");
    let marks = boxes(&r, "difference");
    assert!(marks.iter().any(|m| m.0 == new) && r.ed.previews.len() == 2, "{marks:?}");
    picture(&mut r, "revisions");
    r.click("Changed blocks:0");
    r.key("Enter");
    r.step();
    assert!(r.ed.world.selection.is_some_and(|s| s.volume() == 1.0));
    if r.ed.dialogs.any() {
        r.key("Escape");
    }
    assert!(r.ed.marks.is_empty() && r.ed.previews.is_empty(), "nothing is left in the view");

    r.run_command("reviewRevisions");
    rest(&mut r);
    r.click("revisionList:1");
    rest(&mut r);
    r.click("Restore design…");
    r.step();
    assert_eq!(r.ed.dialogs.top(), Some("restoreDialog"));
    r.key("Enter");
    rest(&mut r);
    assert_eq!((r.ed.dialogs.top(), r.ed.world.count), (Some("revisionsDialog"), changed), "Enter is Cancel");
    r.click("Restore design…");
    r.step();
    r.click("Restore design");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), None);
    let old = revision_design(&r.ed.world, &first).expect("a design").expect("a design");
    assert!(compare(&old, &r.ed.world).expect("a comparison").is_same());
    assert_eq!(revisions(&r.ed.world).len(), 2, "the archive stays");
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, changed);
    r.key("Ctrl+Y");
    assert!(compare(&old, &r.ed.world).expect("a comparison").is_same());
}

#[test]
fn comments_are_pinned_to_places() {
    let mut r = load(world(|w| fill(w, area([0, 0, 0], [6, 0, 4]), "minecraft:stone")));
    r.run_command("reviewRevisions");
    rest(&mut r);
    assert!(!r.enabled("Recall view and palette") && !r.enabled("Restore design…"));
    assert!(!r.enabled("Pin comment") && r.find("revisionList").is_none());
    r.key("Escape");
    let place = area([2, 0, 2], [3, 0, 3]);
    select(&mut r, place);
    r.run_command("reviewRevisions");
    r.fill("Comment on selection", "Keep west pier");
    r.click("Pin comment");
    let all = pins(&r.ed.world);
    assert_eq!((all.len(), all[0].area, all[0].text.as_str()), (1, place, "Keep west pier"));
    r.ed.world.selection = None;
    r.run_command("reviewRevisions");
    r.click("Pinned comments:0");
    r.key("Enter");
    r.step();
    assert_eq!(r.ed.world.selection, Some(place));
}

#[test]
fn the_shop_opens_as_it_was_approved() {
    let mut r = robot();
    r.run_command("exampleShop");
    rest(&mut r);
    assert!(r.ed.tools.planes.cut && r.ed.tools.planes.origin.y == 63);
}

// ---- Team ----

const GATE: Pos = Pos::new(0, 1, 0);
const WEST: Pos = Pos::new(-5, 1, 0);
const EAST: Pos = Pos::new(5, 1, 0);
const BLUE: [u8; 4] = [0x75, 0xba, 0xff, 255];
const RED: [u8; 4] = [0xff, 0x64, 0x64, 255];

fn castle() -> World {
    let mut w = world(|w| {
        fill(w, area([-9, 0, -1], [9, 0, 1]), "minecraft:stone");
        w.put(GATE, block("minecraft:oak_planks")).expect("a block");
        w.parts_mut().push(Part::new("Gatehouse", area([-1, 0, -1], [1, 4, 1])));
    });
    change(&mut w, |w| drop(checkpoint(w, "Castle", true, &view()).expect("a revision")));
    w
}
fn save(w: &World, path: &Path) {
    write_file(w, path, w.bounds(), None).expect("a file");
}
fn share(r: &mut Robot, folder: &Path) -> PathBuf {
    r.answer_file(Some(folder.into()));
    r.run_command("teamReview");
    r.click("Share a live branch…");
    rest(r);
    assert_eq!(r.ed.dialogs.top(), Some("shareDialog"));
    assert!(!r.enabled("Share"));
    r.text("west");
    r.key("Enter");
    until(r, "sharing", |r| r.ed.team.file().is_some());
    assert!(!r.ed.dialogs.any());
    r.ed.team.file().expect("a draft").into()
}

#[test]
fn a_team_shares_drafts_and_merges() {
    let folder = tempfile::tempdir().expect("a folder");
    let base = castle();
    let mut r = load(base.snapshot());
    let file = share(&mut r, folder.path());
    assert!(file.starts_with(folder.path()) && file.to_string_lossy().ends_with(".draft.strata"));
    r.ed.apply("West wing", |w| {
        w.put(WEST, block("minecraft:stone_bricks"))?;
        w.put(GATE, block("minecraft:spruce_planks"))?;
        pin(w, Some(Area::at(GATE)), "Deepen the arch")
    });
    let mut peer = base.snapshot();
    change(&mut peer, |w| {
        w.put(EAST, block("minecraft:bricks")).expect("a block");
        w.put(GATE, block("minecraft:dark_oak_planks")).expect("a block");
        w.intent.mark(area([6, 1, 0], [6, 2, 0]), true, "").expect("a region");
        pin(w, Some(Area::at(EAST)), "East wing complete").expect("a comment");
    });
    let theirs = folder.path().join("east.draft.strata");
    save(&peer, &theirs);
    // Their changes and the conflict appear without a click.
    until(&mut r, "the peer", |r| boxes(r, "team").contains(&(Area::at(GATE), RED)));
    assert!(boxes(&r, "team").iter().any(|(area, color)| area.has(EAST) && *color == BLUE));
    assert!(r.ed.toast_text().is_some_and(|t| t.starts_with("Team updates")));
    assert!(r.ed.world.get(EAST).is_air(), "nothing is merged by itself");
    until(&mut r, "our draft", |_| load_file(&file).is_ok_and(|f| !f.world.get(WEST).is_air()));

    r.run_command("teamReview");
    picture(&mut r, "team");
    r.key("Enter");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("mergeDialog"));
    assert!(!r.ed.marks.contains_key("team"), "the comparison draws its own");
    assert!(said(&r, "mergeHeading").starts_with("1 unresolved"), "{}", said(&r, "mergeHeading"));
    assert!(!r.enabled("Merge into draft"));
    picture(&mut r, "compare");
    r.click("use:0");
    r.click("Peer draft");
    rest(&mut r);
    assert!(r.enabled("Merge into draft"), "{}", said(&r, "mergeHeading"));
    r.click("Merge into draft");
    rest(&mut r);
    assert!(!r.ed.dialogs.any() && !r.ed.marks.contains_key("difference"));
    let ours = &r.ed.world;
    assert_eq!((ours.get(GATE), ours.get(EAST)), (peer.get(GATE), peer.get(EAST)));
    assert_eq!(ours.get(WEST), block("minecraft:stone_bricks"));
    assert!(pins(ours).len() == 2 && ours.intent.clears(at(6, 2, 0)));
    assert_eq!(approved_id(ours), approved_id(&base));
    assert!(revisions(ours).iter().any(|v| v.name == "Before merge"));
    r.key("Ctrl+Z");
    assert!(r.ed.world.get(EAST).is_air() && r.ed.world.get(GATE) == block("minecraft:spruce_planks"));
    r.key("Ctrl+Y");

    // A new approval ends sharing, and theirs stays as it is.
    r.run_command("reviewRevisions");
    r.text("Combined castle");
    r.click("Approve current");
    rest(&mut r);
    r.key("Escape");
    until(&mut r, "the end of sharing", |r| r.ed.team.file().is_none());
    assert!(r.ed.toast_text().is_some_and(|t| t.starts_with("Approval changed")));
    assert!(!r.ed.marks.contains_key("team") && file.exists());
    let approved = approved_design(&r.ed.world).expect("a design").expect("a design");
    assert!(approved.get(WEST) != approved.get(at(-5, 5, 0)) && approved.get(EAST) == peer.get(EAST));
    assert!(load_file(&theirs).expect("their draft").world.get(WEST).is_air());
}

#[test]
fn sharing_ends_with_the_project() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = load(castle());
    let file = share(&mut r, folder.path());
    r.run_command("teamReview");
    r.click("Stop sharing");
    assert!(r.ed.team.file().is_none() && file.exists());
    share(&mut r, folder.path());
    open(&mut r, World::default());
    assert!(r.ed.team.file().is_none(), "another project is not theirs to see");
}

#[test]
fn what_cannot_be_shared_or_compared() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = load(world(|w| fill(w, area([0, 0, 0], [2, 0, 2]), "minecraft:stone")));
    r.run_command("teamReview");
    assert!(!r.enabled("Review selected branch…") && !r.enabled("Save selection to component library…"));
    r.click("Share a live branch…");
    assert!(r.asked_files().is_empty() && r.ed.dialogs.any(), "an approved revision comes first");
    r.key("Escape");
    let file = folder.path().join("other.strata");
    save(&castle(), &file);
    std::fs::write(folder.path().join("broken.strata"), "nothing").expect("a file");
    for file in [file, folder.path().join("broken.strata"), folder.path().join("missing.strata")] {
        r.answer_file(Some(file));
        r.run_command("teamReview");
        r.click("Compare another project…");
        rest(&mut r);
        assert!(r.ed.dialogs.any() && !r.ed.dialogs.has("mergeDialog"));
        r.key("Escape");
        assert!(!r.ed.dialogs.any());
    }
}

#[test]
fn every_conflict_at_once() {
    let folder = tempfile::tempdir().expect("a folder");
    let base = castle();
    let (mut ours, mut theirs) = (base.snapshot(), base.snapshot());
    let row = area([-9, 1, 1], [9, 1, 1]);
    change(&mut ours, |w| fill(w, row, "minecraft:glass"));
    change(&mut theirs, |w| fill(w, row, "minecraft:bricks"));
    let file = folder.path().join("theirs.strata");
    save(&theirs, &file);
    let mut r = load(ours);
    r.answer_file(Some(file));
    r.run_command("teamReview");
    r.click("Compare another project…");
    rest(&mut r);
    assert!(said(&r, "mergeHeading").starts_with("19 unresolved"), "{}", said(&r, "mergeHeading"));
    r.click("useTheirs");
    rest(&mut r);
    assert!(r.enabled("Merge into draft"));
    r.click("useOurs");
    rest(&mut r);
    r.click("Merge into draft");
    rest(&mut r);
    assert_eq!(r.ed.world.get(row.lo), block("minecraft:glass"));
}

#[test]
fn components_go_to_the_library_and_back() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = load(castle());
    let gate = area([-1, 0, -1], [1, 4, 1]);
    select(&mut r, gate);
    let file = folder.path().join("Gate.strata");
    r.answer_file(Some(file.clone()));
    r.run_command("teamReview");
    r.click("Save selection to component library…");
    rest(&mut r);
    let kit = load_file(&file).expect("a component").world;
    assert_eq!((kit.title.as_str(), kit.parts[0].source.size()), ("Gate", gate.size()));
    // A name without the ending that means an existing file asks first.
    r.answer_file(Some(folder.path().join("Gate")));
    r.run_command("teamReview");
    r.click("Save selection to component library…");
    rest(&mut r);
    assert!(r.ed.dialogs.any());
    r.click("Replace");
    rest(&mut r);
    assert!(!r.ed.dialogs.any());
    r.answer_file(Some(file));
    r.run_command("teamReview");
    r.click("Insert library component…");
    rest(&mut r);
    assert_eq!(r.ed.tools.clipboard.world.parts.len(), 1);
    r.click_at(part(&r, 0.5, 0.5), PointerButton::Primary);
}
