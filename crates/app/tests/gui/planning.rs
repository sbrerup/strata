//! Materials, checks, phases, layers and progress.

use super::{picture, robot};
use std::path::Path;
use strata::gui::Robot;
use strata_core::format::{load_bytes, load_file};
use strata_core::intent::clear_count;
use strata_core::objects::{delivery_bounds, stamp_entities};
use strata_core::survey::attach_survey;
use strata_core::{Area, Id, Pos, Tag, World, block};
use strata_edit::Outline;
use strata_plan::phases::Phases;
use strata_plan::reconcile::{agree_survey, archive_items, reconcile_site, record_survey, remaining_work};
use strata_plan::revisions::{SavedView, checkpoint};

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn load(w: World) -> Robot {
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.steps(3);
    r
}
fn example(id: &str) -> Robot {
    let mut r = robot();
    r.ed.open_example(id);
    rest(&mut r);
    r
}
fn world(edit: impl FnOnce(&mut World)) -> World {
    let mut w = World::default();
    w.begin("Setup");
    edit(&mut w);
    assert!(w.commit());
    w
}
fn put(w: &mut World, p: Pos, name: &str) {
    w.put(p, block(name)).expect("a block");
}
fn select(r: &mut Robot, area: Area) {
    r.ed.with(|tools, cx| tools.select(cx.world, Some(area)));
    r.step();
}
/// Until nothing is under way, also what the end of other work started.
fn rest(r: &mut Robot) {
    (0..6).for_each(|_| r.wait());
}
fn run(r: &mut Robot, id: &str) {
    r.run_command(id);
    rest(r);
}
fn press(r: &mut Robot, name: &str) {
    r.click(name);
    rest(r);
}
/// Choose an entry of a list that opens.
fn pick(r: &mut Robot, list: &str, entry: &str) {
    r.click(list);
    press(r, entry);
}
/// What a text says that is known by its name.
fn said(r: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    r.names().iter().find_map(|n| n.strip_prefix(&start)).unwrap_or_default().to_owned()
}
/// The rows of a table that are in sight, from the top.
fn table(r: &Robot, name: &str) -> Vec<String> {
    (0..).map_while(|i| r.find(&format!("{name}:{i}")).map(|_| said(r, &format!("{name}:{i}")))).collect()
}
fn marks(r: &Robot, name: &str) -> Vec<Area> {
    let area = |m: &strata_edit::Mark| match m.outline {
        Outline::Cells(area) => Some(area),
        _ => None,
    };
    r.ed.marks.get(name).into_iter().flatten().filter_map(area).collect()
}
fn hits(r: &Robot, name: &str, start: &str) -> usize {
    table(r, name).iter().position(|row| row.starts_with(start)).unwrap_or_else(|| panic!("no {start}"))
}

fn cottage() -> World {
    load_bytes(include_bytes!("../../../../examples/Gabled Cottage.strata")).expect("the cottage")
}
fn choose(r: &mut Robot, name: &str, row: usize) {
    press(r, &format!("{name}:{row}"));
}
fn column(r: &Robot, name: &str, column: usize) -> Vec<String> {
    let cell = |row: String| row.split(" | ").nth(column).unwrap_or_default().to_owned();
    table(r, name).into_iter().map(cell).collect()
}

// ---- Material list ----

#[test]
fn materials_are_counted_sorted_shown_and_used() {
    let mut r = example("exampleCottage");
    let camera = r.ed.tools.camera.target;
    r.key("Ctrl+M");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("materialsDialog"));
    pick(&mut r, "materialsScope", "Whole project");
    // A door is one item and two cells.
    let door = hits(&r, "materialsTable", "Oak Door");
    assert_eq!(table(&r, "materialsTable")[door], "Oak Door | 1 | 64 | 0 + 1 | 1");

    // The first click on a number brings the largest to the top, the next one the smallest.
    choose(&mut r, "materialsTable", door);
    assert_eq!(marks(&r, "materials"), [Area::at(at(0, 1, 4))]);
    assert_ne!(r.ed.tools.camera.target, camera, "it is brought into sight");
    press(&mut r, "materialsTable.Item");
    assert_eq!(table(&r, "materialsTable")[0], "Glass | 8 | 64 | 0 + 8 | 1");
    press(&mut r, "materialsTable.Quantity");
    assert_eq!(column(&r, "materialsTable", 1)[..2], ["200", "54"]);
    press(&mut r, "materialsTable.Quantity");
    assert_eq!(column(&r, "materialsTable", 1)[..2], ["1", "8"]);
    // A dragged edge moves only its own two columns, and does not sort.
    let place = |r: &Robot, name: &str| r.place(&format!("materialsTable.{name}"));
    let (item, last) = (place(&r, "Item"), place(&r, "Slots"));
    let edge = r.place("materialsTable/0").center();
    r.drag(edge, edge - egui::vec2(40.0, 0.0), egui::PointerButton::Primary);
    rest(&mut r);
    assert!((place(&r, "Item").width() - item.width() + 40.0).abs() < 1.5);
    assert_eq!(place(&r, "Slots"), last);
    assert_eq!(column(&r, "materialsTable", 1)[..2], ["1", "8"]);
    // Rows take clicks below it as well.
    let row = r.place("materialsTable:1");
    r.click_at(egui::pos2(edge.x - 40.0, row.center().y), egui::PointerButton::Primary);
    rest(&mut r);
    assert_ne!(marks(&r, "materials"), [Area::at(at(0, 1, 4))]);
    choose(&mut r, "materialsTable", 0);
    picture(&mut r, "materials");

    // The file has the order of the table, and the full names.
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("list.csv");
    r.answer_file(Some(path.clone()));
    press(&mut r, "Export CSV…");
    let text = std::fs::read_to_string(&path).expect("the list");
    let lines: Vec<&str> = text.lines().collect();
    let first = ["item,count,stack_size,full_stacks,remainder,slots", "minecraft:oak_door,1,64,0,1,1"];
    assert_eq!(lines[..2], first);
    assert_eq!(lines.len(), 6);

    // The same item stays chosen while the project changes under the list.
    r.ed.apply("One more", |w| w.put(at(0, 20, 0), block("glass")).map(drop));
    rest(&mut r);
    assert_eq!(column(&r, "materialsTable", 1)[..2], ["1", "9"]);
    press(&mut r, "Use block");
    assert!(!r.ed.dialogs.any() && !r.ed.marks.contains_key("materials"));
    assert_eq!(r.ed.tools.settings.selected.base(), "minecraft:oak_door");
    assert_eq!(r.ed.tools.camera.target, camera, "the view is as it was");
}
#[test]
fn materials_of_a_layer_and_of_nothing() {
    let mut r = example("exampleCottage");
    r.key("Ctrl+M");
    pick(&mut r, "materialsScope", "Whole project");
    pick(&mut r, "materialsMode", "Placed blocks");
    assert_eq!(said(&r, "materialsSummary"), "273 blocks");
    let door = hits(&r, "materialsTable", "Oak Door | 2");
    choose(&mut r, "materialsTable", door);
    // Each view keeps its own row. Enter uses it.
    pick(&mut r, "materialsMode", "Inventory estimate");
    assert!(!r.enabled("Use block"));
    pick(&mut r, "materialsMode", "Placed blocks");
    r.key("Enter");
    rest(&mut r);
    assert!(!r.ed.dialogs.any());

    let mut r = load(World::default());
    r.key("Ctrl+M");
    rest(&mut r);
    assert!(!r.enabled("Export CSV…") && !r.enabled("Use block"));
    picture(&mut r, "materials-empty");
    r.key("Escape");
    assert!(!r.ed.dialogs.any());
}

// ---- Check build and the review before an export ----

#[test]
fn findings_are_shown_where_they_are() {
    let mut w = cottage();
    w.begin("Lantern");
    put(&mut w, at(10, 10, 10), "lantern");
    w.commit();
    let mut r = load(w);
    (r.ed.tools.planes.cut, r.ed.tools.planes.origin.y) = (true, 2);
    r.key("Ctrl+Shift+M");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("checksDialog"));
    pick(&mut r, "checksScope", "Whole project");
    assert_eq!(column(&r, "checksTable", 1), ["10, 10, 10"]);
    assert_eq!(marks(&r, "checks"), [Area::at(at(10, 10, 10))]);
    assert_eq!(r.ed.tools.planes.origin.y, 10, "nothing hides it");
    picture(&mut r, "checks");
    // Without going there everything is as it was.
    r.key("Escape");
    assert_eq!((r.ed.tools.planes.origin.y, marks(&r, "checks").len()), (2, 0));

    run(&mut r, "checkBuild");
    pick(&mut r, "checksScope", "Whole project");
    press(&mut r, "jumpToIssue");
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.selection, Some(Area::at(at(10, 10, 10))));
    assert!(!r.ed.tools.planes.hides(at(10, 10, 10)));
}
#[test]
fn many_findings_come_in_pages() {
    let mut r = load(world(|w| (0..501).for_each(|x| put(w, at(x, 5, 0), "lantern"))));
    run(&mut r, "checkBuild");
    assert!(said(&r, "checksSummary").contains("501"), "{}", said(&r, "checksSummary"));
    assert!(!r.enabled("previousIssues"));
    press(&mut r, "nextIssues");
    assert_eq!(column(&r, "checksTable", 1), ["500, 5, 0"]);
    assert!(r.enabled("previousIssues") && !r.enabled("nextIssues"));
    // When the last page is gone the one before is shown.
    r.ed.apply("Remove", |w| w.put(at(500, 5, 0), Id::AIR).map(drop));
    rest(&mut r);
    assert_eq!(column(&r, "checksTable", 1)[0], "0, 5, 0");
    // A click on a heading keeps the row that was chosen.
    choose(&mut r, "checksTable", 3);
    let before = marks(&r, "checks");
    press(&mut r, "checksTable.X, Y, Z");
    press(&mut r, "checksTable.X, Y, Z");
    assert_eq!(marks(&r, "checks"), before);
    picture(&mut r, "checks-many");
}
#[test]
fn leaves_are_made_persistent_together() {
    let mut r = load(world(|w| (0..5).for_each(|x| put(w, at(x, 0, 0), "oak_leaves[waterlogged=true]"))));
    run(&mut r, "checkBuild");
    assert_eq!(table(&r, "checksTable").len(), 5);
    press(&mut r, "persistLeaves");
    assert!(table(&r, "checksTable").is_empty());
    let name = r.ed.world.get(at(2, 0, 0)).name();
    assert!(name.contains("persistent=true") && name.contains("waterlogged=true"), "{name}");
    assert!(r.find("persistLeaves").is_none());
    picture(&mut r, "checks-none");
    press(&mut r, "Close");
    r.key("Ctrl+Z");
    assert!(!r.ed.world.get(at(2, 0, 0)).name().contains("persistent=true"));
}

/// Export the selection, or everything, and stop at the review.
fn export(r: &mut Robot, id: &str) {
    run(r, id);
    assert_eq!(r.ed.dialogs.top(), Some("exportChecksDialog"));
}
#[test]
fn an_export_waits_for_the_review() {
    let folder = tempfile::tempdir().expect("a folder");
    let (top, floor) = (at(0, 2, 4), at(0, 0, 4));
    let mut r = load(cottage());
    select(&mut r, Area::at(top));
    export(&mut r, "exportSelectionAxiom");
    assert_eq!(table(&r, "exportChecksTable").len(), 1);
    picture(&mut r, "export-review");
    press(&mut r, "Cancel");
    assert!(r.asked_files().is_empty() && !r.ed.dialogs.any());

    export(&mut r, "exportSelectionAxiom");
    let path = folder.path().join("door.bp");
    r.answer_file(Some(path.clone()));
    press(&mut r, "exportAnyway");
    assert_eq!(r.ed.world.selection, Some(Area::at(top)));
    assert_eq!(load_file(&path).expect("the export").world.count, 1);

    // The missing half, then what carries the door. After that nothing is in the way.
    export(&mut r, "exportSelectionAxiom");
    press(&mut r, "extendCheckedSelection");
    assert_eq!(r.ed.world.selection, Some(Area::new(at(0, 1, 4), top)));
    assert_eq!(r.asked_files().len(), 1, "the export stops");
    export(&mut r, "exportSelectionAxiom");
    press(&mut r, "extendCheckedSelection");
    assert_eq!(r.ed.world.selection, Some(Area::new(floor, top)));
    r.answer_file(None);
    run(&mut r, "exportSelectionAxiom");
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.asked_files().len(), 2);

    r.ed.apply("Remove the floor", |w| w.put(floor, Id::AIR).map(drop));
    rest(&mut r);
    (r.ed.tools.planes.cut, r.ed.tools.planes.origin.y) = (true, 0);
    export(&mut r, "exportLitematic");
    assert_eq!(table(&r, "exportChecksTable").len(), 1);
    press(&mut r, "jumpToIssue");
    assert_eq!(r.ed.world.selection, Some(Area::at(at(0, 1, 4))));
    assert!(r.ed.tools.planes.origin.y >= 1);
}
#[test]
fn repairs_in_the_review_are_exported() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = load(world(|w| (0..5).for_each(|x| put(w, at(x, 0, 0), "oak_leaves"))));
    export(&mut r, "exportAxiom");
    press(&mut r, "persistLeaves");
    assert!(table(&r, "exportChecksTable").is_empty());
    // The file gets a picture of the build.
    picture(&mut r, "export-repaired");
    let path = folder.path().join("hedge.bp");
    r.answer_file(Some(path.clone()));
    press(&mut r, "exportAnyway");
    let hedge = load_file(&path).expect("the export").world;
    assert_eq!(hedge.count, 5);
    assert!(hedge.get(at(2, 0, 0)).name().contains("persistent=true"));

    // Names that Strata does not know share the review.
    r.ed.apply("Custom", |w| {
        w.put(at(0, 0, 0), block("oak_leaves"))?;
        w.put(at(6, 0, 0), block("custom:hedge")).map(drop)
    });
    export(&mut r, "exportAxiom");
    assert_eq!(table(&r, "exportChecksTable").len(), 2);
}

// ---- Construction phases ----

#[test]
fn a_plan_is_not_lost_by_a_key() {
    let mut r = example("exampleViaduct");
    run(&mut r, "constructionPhases");
    r.key("Escape");
    r.steps(2);
    assert!(!r.ed.dialogs.any(), "nothing to lose");
    for (answer, saved) in [("Discard", false), ("Save", true)] {
        run(&mut r, "constructionPhases");
        press(&mut r, "phaseParts");
        r.key("Escape");
        r.steps(2);
        assert_eq!(r.ed.dialogs.top(), Some("phaseChangesDialog"));
        picture(&mut r, "phases-unsaved");
        r.key("Escape");
        r.steps(2);
        assert_eq!(r.ed.dialogs.top(), Some("phaseDialog"), "going on with the plan");
        // The cross and Alt+F4 ask as well.
        r.ed.quit();
        r.steps(3);
        r.click(answer);
        r.steps(3);
        assert_eq!((r.ed.dialogs.any(), r.ed.modified()), (false, saved));
    }
}
#[test]
fn phases_from_parts_overlap_until_the_order_is_agreed() {
    let mut r = example("exampleViaduct");
    run(&mut r, "constructionPhases");
    assert_eq!(r.ed.dialogs.top(), Some("phaseDialog"));
    picture(&mut r, "phases-empty");
    press(&mut r, "phaseParts");
    let summary = said(&r, "phaseSummary");
    assert!(summary.contains("Unassigned 0 blocks") && summary.contains("4,595 extra claims"), "{summary}");
    assert!(!r.enabled("phasePDF") && !r.enabled("phaseCSV"));
    choose(&mut r, "phaseTable", 1);
    assert_eq!(marks(&r, "phases").len(), 2, "its region and the first overlap");
    picture(&mut r, "phases");

    // Crews are renamed in their cell. Enter there does not save the plan.
    let cell = r.place("phaseTable:1");
    let crew = cell.min + egui::vec2(230.0, cell.height() / 2.0);
    let click = |r: &mut Robot| {
        r.click_at(crew, egui::PointerButton::Primary);
        r.click_at(crew, egui::PointerButton::Primary);
        r.step();
    };
    click(&mut r);
    r.text("Gate team");
    r.key("Enter");
    rest(&mut r);
    assert_eq!(column(&r, "phaseTable", 2), ["Crew A", "Gate team", "Crew A", "Crew A"]);
    // Esc keeps the old name and the dialog, and so does an empty name.
    click(&mut r);
    r.text("Nobody");
    r.key("Escape");
    click(&mut r);
    r.key("Delete");
    r.key("Enter");
    rest(&mut r);
    assert_eq!(column(&r, "phaseTable", 2)[1], "Gate team");
    // F2 starts with the name of the phase, and Tab goes on to its crew.
    r.key("F2");
    r.text("Gate");
    r.key("Tab");
    r.steps(2);
    r.text("Gate team");
    r.key("Enter");
    rest(&mut r);
    assert!(table(&r, "phaseTable")[1].starts_with("2 | Gate | Gate team | 1,970 | 0"));

    press(&mut r, "Give overlapping work to the earliest phase");
    assert!(r.enabled("phasePDF") && r.enabled("phaseCSV"));
    assert!(said(&r, "phaseSummary").ends_with("4,595 extra claims resolved"));
    let blocks: i64 =
        column(&r, "phaseTable", 3).iter().map(|n| n.replace(',', "").parse::<i64>().unwrap()).sum();
    assert_eq!(blocks, 13_344);
    pick(&mut r, "phaseCrew", "Inventory   ·   Gate team");
    assert!(table(&r, "phaseInventory").len() > 3);
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("crews.csv");
    r.answer_file(Some(path.clone()));
    press(&mut r, "phaseCSV");
    assert!(std::fs::read_to_string(&path).expect("a list").contains("\"Gate team\",Item,"));
    assert_eq!(said(&r, "phaseNote"), format!("Saved inventory in {}", path.display()));
    press(&mut r, "phaseSave");
    let saved = Phases::read(&r.ed.world).expect("a plan");
    assert_eq!((saved.prioritize, &*saved.rows[1].crew), (true, "Gate team"));
    r.key("Ctrl+Z");
    assert!(Phases::read(&r.ed.world).expect("a plan").rows.is_empty());
}
#[test]
fn gaps_are_found_and_the_rest_is_assigned() {
    let mut r = example("exampleMill");
    run(&mut r, "constructionPhases");
    press(&mut r, "phaseParts");
    assert!(said(&r, "phaseSummary").contains("Unassigned 3,877 blocks"));
    assert!(!r.enabled("phaseCSV") && r.enabled("phaseLocate"));
    press(&mut r, "phaseRest");
    assert!(said(&r, "phaseSummary").contains("Unassigned 0 blocks") && !r.enabled("phaseRest"));
    let rows = table(&r, "phaseTable");
    assert!(rows.last().unwrap().contains("Remaining blocks | Crew B | 3,877"), "{rows:?}");
    // What takes the rest stays last.
    assert!(!r.enabled("phaseUp") && !r.enabled("phaseDown"));
    choose(&mut r, "phaseTable", 0);
    assert!(!r.enabled("phaseUp"));
    if rows.len() > 2 {
        press(&mut r, "phaseDown");
        assert!(table(&r, "phaseTable")[1].contains(rows[0].split(" | ").nth(1).unwrap()));
    }
    // Other phases are only taken once the user agreed.
    press(&mut r, "phaseSplit");
    r.key("Escape");
    rest(&mut r);
    assert_eq!(table(&r, "phaseTable").len(), rows.len());
    press(&mut r, "phaseSplit");
    press(&mut r, "Replace");
    assert_eq!(column(&r, "phaseTable", 1).len(), 2);
    press(&mut r, "phaseRemove");
    press(&mut r, "phaseLocate");
    assert!(!r.ed.dialogs.any());
    let place = r.ed.world.selection.expect("the gap");
    assert_eq!(place.volume(), 1.0);
    assert_eq!(Phases::read(&r.ed.world).expect("a plan").rows.len(), 1, "the plan was kept");
}
#[test]
fn furnishings_get_their_own_crew_and_sheets() {
    let shop = load_bytes(include_bytes!("../../../../examples/Furnished Shop.strata")).expect("the shop");
    let mut r = load(shop);
    run(&mut r, "constructionPhases");
    assert!(said(&r, "phaseSummary").starts_with("68 blocks   ·   20 furnishing tasks"));
    press(&mut r, "phaseFurnish");
    press(&mut r, "Replace");
    assert_eq!(column(&r, "phaseTable", 5), ["0", "20"]);
    pick(&mut r, "phaseCrew", "Inventory   ·   Crew B");
    choose(&mut r, "phaseInventory", 0);
    assert!(marks(&r, "phases").iter().any(|a| a.volume() == 1.0), "the place of a task");
    picture(&mut r, "phases-shop");
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("sheets.pdf");
    r.answer_file(Some(path.clone()));
    press(&mut r, "phasePDF");
    let bytes = std::fs::read(&path).expect("sheets");
    assert!(bytes.starts_with(b"%PDF"));
    let note = said(&r, "phaseNote");
    let pages: usize =
        note.strip_prefix("Saved ").and_then(|n| n.split(' ').next()).unwrap().parse().unwrap();
    assert!(pages >= 3, "{note}");
    // A smaller scope leaves tasks without a crew.
    pick(&mut r, "phaseScope", "Blocks only");
    assert!(said(&r, "phaseSummary").contains("and 20 tasks") && !r.enabled("phasePDF"));
}

// ---- Layer guide ----

#[test]
fn a_layer_is_read_highlighted_saved_and_opened() {
    let mut r = example("exampleCottage");
    let selection = r.ed.world.selection;
    r.key("Ctrl+L");
    rest(&mut r);
    assert_eq!(r.ed.dialogs.top(), Some("layerDialog"));
    pick(&mut r, "layerScope", "Whole project");
    pick(&mut r, "layerChoice", "Y = 0");
    assert!(!r.enabled("layerPrev"));
    for _ in 0..5 {
        press(&mut r, "layerNext");
    }
    assert_eq!(said(&r, "layerHeading"), "6 of 9    ·    18 blocks");
    press(&mut r, "Show layer below");
    choose(&mut r, "layerKey", 0);
    assert!(said(&r, "layerNote").contains("minecraft:spruce_stairs[facing=east"));
    picture(&mut r, "layers");
    // The map and the list highlight the same state.
    r.click("layerMap");
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("layer.png");
    r.answer_file(Some(path.clone()));
    press(&mut r, "layerSave");
    assert_eq!(r.asked_files().last().unwrap().2, "layer-Y5.png");
    assert!(std::fs::read(&path).expect("a picture").starts_with(b"\x89PNG"));
    assert_eq!(said(&r, "layerNote"), "Saved layer.png");
    press(&mut r, "layerJump");
    assert!(!r.ed.dialogs.any());
    let (planes, camera) = (r.ed.tools.planes, &r.ed.tools.camera);
    assert_eq!((planes.axis, planes.origin.y, planes.cut), (1, 5, true));
    assert!(camera.flat());
    assert_eq!(r.ed.world.selection, selection);
}
#[test]
fn the_map_zooms_at_the_pointer_and_moves() {
    let mut r = example("exampleMill");
    run(&mut r, "layerGuide");
    let map = r.place("layerMap");
    r.move_to(map.center());
    (0..6).for_each(|_| r.wheel(1.0));
    r.drag(map.center(), map.center() + egui::vec2(-60.0, 40.0), egui::PointerButton::Primary);
    picture(&mut r, "layers-zoomed");
    press(&mut r, "layerFit");
    (0..20).for_each(|_| r.click("layerSmaller"));
    (0..20).for_each(|_| r.click("layerLarger"));
    r.key("Right");
    rest(&mut r);
    assert!(said(&r, "layerHeading").starts_with("2 of "));

    let mut r = load(World::default());
    run(&mut r, "layerGuide");
    assert!(!r.enabled("layerSave") && !r.enabled("layerJump"));
    picture(&mut r, "layers-empty");
}

// ---- Construction progress ----

fn view() -> SavedView {
    SavedView {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.5,
        distance: 20.0,
        ortho: false,
        clip: false,
        shadows: true,
        grid: true,
        terrain: true,
        night: false,
        plane: Pos::ZERO,
        axis: 1,
        palette: vec![block("stone"); 9],
        slot: 0,
        selection: None,
        client: None,
    }
}
fn approve(w: &mut World, name: &str) {
    w.edit("Approve", |w| checkpoint(w, name, true, &view())).expect("an approval");
}
fn cell(x: i32) -> Pos {
    at(x, 61, -2)
}
/// A design on a site, and the site with all five states of progress.
fn base() -> (World, World) {
    let mut site = World { title: "Survival base".into(), ..World::default() };
    (0..8).for_each(|x| put(&mut site, cell(x) - Pos::Y, "dirt"));
    put(&mut site, cell(3), "stone");
    put(&mut site, cell(5), "dirt");
    let mut w = World::default();
    attach_survey(&mut w, &site, site.bounds().lo, 0).expect("a site");
    (0..4).for_each(|x| put(&mut w, cell(x), if x == 2 { "oak_planks" } else { "stone" }));
    w.intent.mark(Area::at(cell(5)), true, "").expect("a clear cell");
    approve(&mut w, "Initial base");
    let mut live = site.snapshot();
    live.title = "Mid-build".into();
    for (x, name) in [(0, "stone"), (2, "spruce_planks"), (3, "air"), (4, "glass")] {
        put(&mut live, cell(x), name);
    }
    (w, live)
}
fn save(w: &World, path: &Path) {
    strata_core::format::write_file(w, path, delivery_bounds(w), None).expect("a file");
}

#[test]
fn a_site_is_surveyed_decided_approved_and_issued() {
    let folder = tempfile::tempdir().expect("a folder");
    let (w, live) = base();
    let mut r = load(w);
    run(&mut r, "constructionProgress");
    assert_eq!(r.ed.dialogs.top(), Some("reconcileDialog"));
    assert!(!r.enabled("agreeBaseline") && !r.enabled("issueRemaining") && !r.enabled("Archive…"));
    picture(&mut r, "progress-empty");

    let survey = folder.path().join("live.strata");
    save(&live, &survey);
    r.answer_file(Some(survey));
    press(&mut r, "importSurvey");
    assert_eq!(r.ed.dialogs.top(), Some("alignSurvey"));
    assert!(r.find("Aligned coordinates: 0, 60, -2   to   7, 61, -2").is_some());
    assert!(!r.enabled("Import survey"));
    let agreed = "I checked the alignment and full survey coverage. Missing cells count as air.";
    r.click(agreed);
    assert!(r.enabled("Import survey"));
    // Any other place has to be checked again.
    r.fill("surveyX", "3");
    r.key("Enter");
    r.step();
    assert!(!r.enabled("Import survey"));
    r.fill("surveyX", "0");
    r.key("Enter");
    r.click(agreed);
    picture(&mut r, "progress-align");
    press(&mut r, "Import survey");
    assert_eq!(r.ed.dialogs.top(), Some("reconcileDialog"));
    for total in
        ["✓  Complete   1", "→  Outstanding   2", "≠  Different   1", "!  Conflict   1", "+  New on site   1"]
    {
        assert!(r.find(total).is_some(), "{total}");
    }
    assert_eq!(column(&r, "siteDifferences", 0), ["≠  Different", "!  Conflict", "+  New on site"]);

    // Several rows are decided together, as far as all of them allow it.
    choose(&mut r, "siteDifferences", 1);
    assert_eq!(marks(&r, "progress"), [Area::at(cell(3))]);
    assert!(said(&r, "changeDetails").contains("Incoming    minecraft:air"));
    assert!(r.enabled("scheduleRepair") && !r.enabled("markRemoval"));
    r.steps(60);
    picture(&mut r, "progress");
    press(&mut r, "scheduleRepair");
    assert_eq!(reconcile_site(&r.ed.world).expect("a review").work, 3);
    assert_eq!(table(&r, "siteDifferences").len(), 2);
    r.key("Ctrl+A");
    r.step();
    assert!(r.enabled("adoptChanges") && !r.enabled("scheduleRepair") && !r.enabled("Locate"));
    press(&mut r, "adoptChanges");
    assert_eq!(r.ed.world.get(cell(2)), block("spruce_planks"));
    assert_eq!(r.ed.world.get(cell(4)), block("glass"));
    assert!(table(&r, "siteDifferences").is_empty() && !r.enabled("issueRemaining"));
    picture(&mut r, "progress-decided");
    press(&mut r, "Show all cells");
    assert_eq!(table(&r, "siteDifferences").len(), 6);

    press(&mut r, "Approve design…");
    assert!(!r.enabled("Approve"));
    r.text("Updated base");
    r.key("Enter");
    rest(&mut r);
    assert!(!r.enabled("Approve design…"));
    press(&mut r, "issueRemaining");
    let question = "Archive 2 blocks, 1 removal and 0 entities for the approved design? Unresolved cells \
                    are excluded.";
    assert!(r.names().iter().any(|n| n.contains("Issue package")), "{question}");
    press(&mut r, "Issue package");
    assert_eq!(r.ed.dialogs.top(), Some("constructionArchive"));
    assert!(said(&r, "archiveNote").contains("2 blocks   ·   1 removal "), "{}", said(&r, "archiveNote"));
    picture(&mut r, "progress-archive");
    for (button, name) in [
        (".strata…", "p.strata"),
        (".litematic…", "p.litematic"),
        (".bp…", "p.bp"),
        ("Sheets PDF…", "p.pdf"),
        ("Materials CSV…", "p.csv"),
    ] {
        let path = folder.path().join(name);
        r.answer_file(Some(path.clone()));
        press(&mut r, button);
        assert_eq!(said(&r, "archiveNote"), format!("Saved {name}"));
        assert!(path.is_file());
    }
    let package = load_file(&folder.path().join("p.bp")).expect("a package").world;
    assert_eq!((package.count, package.get(cell(3))), (2, block("stone")));
    assert_eq!(clear_count(&package, delivery_bounds(&package)).expect("a count"), 1);
    let csv = std::fs::read_to_string(folder.path().join("p.csv")).expect("a list");
    assert!(csv.contains("Remove existing block"));
    // A survey is only kept as a project.
    choose(&mut r, "archiveList", 1);
    assert!(said(&r, "archiveNote").starts_with("Read-only survey") || !r.enabled(".bp…"));
    press(&mut r, "Close");

    // The same work is archived once.
    let count = archive_items(&r.ed.world).expect("an archive").len();
    press(&mut r, "issueRemaining");
    press(&mut r, "Issue package");
    assert_eq!(r.ed.dialogs.top(), Some("constructionArchive"));
    assert_eq!(archive_items(&r.ed.world).expect("an archive").len(), count);
    press(&mut r, "Close");
    choose(&mut r, "siteDifferences", 1);
    r.key("Enter");
    rest(&mut r);
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.selection, Some(Area::at(cell(1))));
}
#[test]
fn a_baseline_is_agreed_and_a_withdrawn_block_waits() {
    let mut ground = World::default();
    put(&mut ground, Pos::ZERO, "stone");
    let mut w = World::default();
    attach_survey(&mut w, &ground, Pos::ZERO, 0).expect("a site");
    put(&mut w, Pos::Y, "oak_planks");
    approve(&mut w, "Built deck");
    let mut deck = ground.snapshot();
    put(&mut deck, Pos::Y, "oak_planks");
    record_survey(&mut w, &deck, Pos::ZERO, 0).expect("a survey");
    let mut r = load(w);
    run(&mut r, "constructionProgress");
    press(&mut r, "agreeBaseline");
    press(&mut r, "Agree");
    let mut w = r.ed.world.snapshot();
    put(&mut w, Pos::Y, "air");
    approve(&mut w, "Withdraw deck");
    record_survey(&mut w, &deck, Pos::ZERO, 0).expect("a survey");

    let mut r = load(w);
    run(&mut r, "constructionProgress");
    choose(&mut r, "siteDifferences", 0);
    assert_eq!(column(&r, "siteDifferences", 4), ["Withdrawn from design"]);
    assert!(r.enabled("markRemoval") && r.enabled("keepAsContext"));
    press(&mut r, "markRemoval");
    assert!(r.ed.world.intent.clears(Pos::Y));
    assert!(!r.enabled("issueRemaining") && r.enabled("Approve design…"), "removal needs an approval");
}
#[test]
fn installed_objects_are_corrected_in_a_copy() {
    let numbers = |v: [f64; 3]| Tag::list(v.map(Tag::Double).to_vec());
    let object = |id: &str, place: [f64; 3], n: i32| {
        Tag::map([("id", id.into()), ("Pos", numbers(place)), ("UUID", Tag::Ints(vec![1, 2, 3, n]))])
    };
    let mut shop = World::default();
    (0..8).for_each(|x| put(&mut shop, at(x, 0, 0), "stone"));
    shop.entities_mut().push(object("minecraft:armor_stand", [6.5, 1.0, 0.5], 1));
    let mut w = World::default();
    attach_survey(&mut w, &shop, Pos::ZERO, 0).expect("a site");
    let mut sign = object("minecraft:text_display", [2.5, 1.0, 0.5], 2);
    sign.set("text", "Market");
    w.entities_mut().push(sign);
    approve(&mut w, "Market");
    record_survey(&mut w, &shop, Pos::ZERO, 0).expect("a survey");
    let mut installed = shop.snapshot();
    let package = remaining_work(&w).expect("work");
    stamp_entities(&mut installed, &package.entities, Pos::ZERO, true).expect("objects");
    record_survey(&mut w, &installed, Pos::ZERO, 0).expect("a survey");
    agree_survey(&mut w).expect("a baseline");
    // The sign moves in the design, but no paste can move it on the site.
    w.entities_mut()[0].set("Pos", numbers([4.5, 1.0, 0.5]));
    approve(&mut w, "Move");
    record_survey(&mut w, &installed, Pos::ZERO, 0).expect("a survey");

    let mut r = load(w);
    run(&mut r, "constructionProgress");
    choose(&mut r, "siteDifferences", 0);
    let details = said(&r, "changeDetails");
    assert!(details.contains("Market") && details.contains("4.5"), "{details}");
    assert!(r.enabled("scheduleRepair") && !r.enabled("correctedCopy") && !r.enabled("agreeBaseline"));
    assert!(r.find("scheduleRepair").is_some());
    picture(&mut r, "progress-installed");
    // The question starts with no.
    press(&mut r, "scheduleRepair");
    r.key("Enter");
    rest(&mut r);
    assert!(!r.enabled("correctedCopy"));
    press(&mut r, "scheduleRepair");
    press(&mut r, "Confirm");
    assert!(r.enabled("correctedCopy"));
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("corrected.strata");
    r.answer_file(Some(path.clone()));
    press(&mut r, "correctedCopy");
    let copy = load_file(&path).expect("a copy").world;
    assert_eq!((copy.count, copy.entities.len()), (8, 2));
    press(&mut r, "OK");
    // Never over a file that is there.
    r.answer_file(Some(path.clone()));
    press(&mut r, "correctedCopy");
    assert_eq!(r.ed.dialogs.top(), Some("message"));
}
#[test]
fn progress_without_a_site_says_what_is_missing() {
    let mut r = example("exampleCottage");
    run(&mut r, "constructionProgress");
    assert!(said(&r, "reviewHeading").contains("survey"), "{}", said(&r, "reviewHeading"));
    press(&mut r, "importSurvey");
    assert_eq!(r.ed.dialogs.top(), Some("message"));
    assert!(r.asked_files().is_empty());
}
/// What an edit would break on the site is in sight beside the message.
#[test]
fn a_refused_edit_shows_where() {
    let mut site = World::default();
    for x in 0..60 {
        put(&mut site, at(x, 0, 0), "stone");
    }
    put(&mut site, at(50, 1, 0), "torch");
    let mut w = World::default();
    attach_survey(&mut w, &site, site.bounds().lo, 0).expect("a site");
    put(&mut w, at(2, 1, 0), "oak_planks");
    let mut r = load(w);
    r.run_command("frameView");
    rest(&mut r);
    r.ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(at(50, 0, 0)))));
    // The builder looks elsewhere.
    r.ed.tools.camera.target.x -= 400.0;
    r.steps(2);
    let camera = r.ed.tools.camera;
    run(&mut r, "placementInstructions");
    press(&mut r, "Clear gaps");
    assert_eq!(r.ed.dialogs.top(), Some("message"));
    r.steps(60);
    picture(&mut r, "refused");
    let place = r.ed.tools.camera.settled(&r.ed.tools.planes).project(at(50, 0, 0).as_dvec3() + 0.5);
    let place = place.expect("in front of the eye") / r.ed.view_size().1;
    let shown = r.view().min + egui::vec2(place.x as f32, place.y as f32);
    assert!(r.view().contains(shown) && !r.place("message").contains(shown), "{shown}");
    press(&mut r, "OK");
    assert!(!r.ed.dialogs.any() && !r.ed.marks.contains_key("refusal"));
    assert_eq!(r.ed.tools.camera.target, camera.target);
    assert!(!r.ed.world.intent.clears(at(50, 0, 0)));
}
