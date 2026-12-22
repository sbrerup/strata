//! The large building tools: terrain, the waterfront, paths, the style library and resizing.

use super::{assets, picture, robot};
use strata::gui::Robot;
use strata_core::{Area, Pos, World, block};

const WATERFRONT: &[u8] = include_bytes!("../../../../trials/waterfront.strata");

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn area(a: [i32; 3], b: [i32; 3]) -> Area {
    Area::new(Pos::from_array(a), Pos::from_array(b))
}
/// A window with a project of its own.
fn with(mut robot: Robot, selection: Option<Area>, build: impl FnOnce(&mut World)) -> Robot {
    let mut w = World::default();
    build(&mut w);
    robot.ed.load(w, None).expect("a project");
    robot.ed.world.selection = selection;
    robot.steps(3);
    robot
}
fn open(robot: &mut Robot, command: &str, dialog: &str) {
    robot.run_command(command);
    robot.wait();
    assert!(robot.ed.dialogs.has(dialog), "{command} opens {dialog}");
}
/// What a text says that shows a result.
fn says(robot: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    robot.names().iter().find_map(|n| n.strip_prefix(&start).map(str::to_owned)).unwrap_or_default()
}
fn pick(robot: &mut Robot, list: &str, entry: &str) {
    robot.click(list);
    robot.click(entry);
    robot.wait();
}
fn set(robot: &mut Robot, field: &str, value: i32) {
    robot.fill(field, &value.to_string());
    robot.key("Tab");
    robot.wait();
}
/// Accept what has to be accepted, and apply.
fn apply(robot: &mut Robot, consent: &str, button: &str) {
    if robot.find(consent).is_some() {
        assert!(!robot.enabled(button), "{consent} comes first");
        robot.click(consent);
    }
    assert!(robot.enabled(button), "{button} is ready");
    robot.click(button);
    robot.wait();
}
fn get(robot: &Robot, p: [i32; 3]) -> &'static str {
    robot.ed.world.get(Pos::from_array(p)).name()
}

mod terrain {
    use super::*;

    fn shape(robot: &mut Robot, change: impl FnOnce(&mut Robot)) {
        open(robot, "sculptTerrain", "terrainDialog");
        change(robot);
        apply(robot, "terrainReplace", "Apply terrain");
        if robot.ed.dialogs.has("siteReview") {
            robot.click("Apply to proposal");
            robot.wait();
        }
        assert!(!robot.ed.dialogs.any(), "{}", says(robot, "terrainSummary"));
    }
    #[test]
    fn every_operation_changes_the_ground() {
        let gold = block("gold_block");
        let mut r = with(robot(), Some(area([-7, 0, -7], [7, 15, 7])), |w| {
            w.put(at(0, 6, 1), gold).unwrap();
            w.put(at(8, 0, 0), gold).unwrap();
        });
        open(&mut r, "sculptTerrain", "terrainDialog");
        assert!(says(&r, "terrainSummary").contains("added"));
        pick(&mut r, "terrainMode", "Flatten");
        r.key("Escape");
        r.wait();
        assert_eq!((r.ed.world.count, r.ed.dialogs.any()), (2, false), "cancel changes nothing");

        shape(&mut r, |r| {
            pick(r, "terrainMode", "Flatten");
            set(r, "terrainLevel", 4);
        });
        assert!(get(&r, [0, 4, 0]).starts_with("minecraft:grass_block"));
        assert_eq!(get(&r, [0, 0, 0]), "minecraft:stone");
        assert_eq!((get(&r, [0, 6, 1]), get(&r, [8, 0, 0])), (gold.name(), gold.name()));
        assert!(r.ed.world.get(at(0, 4, 1)).is_air(), "a column with something else stays");

        shape(&mut r, |r| set(r, "terrainAmount", 4));
        assert!(get(&r, [0, 8, 0]).starts_with("minecraft:grass_block"), "a hill");
        shape(&mut r, |r| {
            pick(r, "terrainMode", "Smooth heights");
            set(r, "terrainAmount", 3);
        });
        assert!(r.ed.world.get(at(0, 8, 0)).is_air() && !r.ed.world.get(at(0, 5, 0)).is_air());
    }
    /// One operation with everything given that it asks for.
    fn work(r: &mut Robot, mode: &str, biome: &str, amount: i32, level: i32, planting: i32) {
        shape(r, |r| {
            if mode != "Sculpt hill" {
                pick(r, "terrainMode", mode);
            }
            if biome != "Grassland" {
                pick(r, "terrainBiome", biome);
            }
            for (field, n) in
                [("terrainAmount", amount), ("terrainLevel", level), ("terrainDensity", planting)]
            {
                if r.find(field).is_some() {
                    set(r, field, n);
                }
            }
        });
    }
    #[test]
    fn terraces_water_layers_and_plants() {
        let mut r = with(robot(), Some(area([-7, 0, -7], [7, 15, 7])), |w| {
            w.put(at(0, 6, 1), block("gold_block")).unwrap();
        });
        work(&mut r, "Flatten", "Grassland", 2, 4, 0);
        work(&mut r, "Sculpt hill", "Grassland", 4, 4, 0);
        work(&mut r, "Smooth heights", "Grassland", 3, 4, 0);
        let air = "minecraft:air";
        let grass = block("grass_block").name();
        work(&mut r, "Terrace", "Grassland", 3, 0, 0);
        assert_eq!((get(&r, [7, 4, 0]), get(&r, [7, 3, 0])), (air, grass));
        work(&mut r, "Carve valley", "Grassland", 2, 0, 0);
        assert_eq!(get(&r, [0, 6, 0]), air);
        work(&mut r, "Geological layers", "Desert", 1, 0, 0);
        assert_eq!(
            [3, 2, 0].map(|y| get(&r, [7, y, 0])),
            ["sand", "sandstone", "terracotta"].map(|id| block(id).name())
        );
        let has = |r: &Robot, name: &str| {
            let w = &r.ed.world;
            w.bounds().cells().any(|p| w.get(p).base() == name)
        };
        work(&mut r, "Plant only", "Desert", 1, 0, 100);
        assert!(has(&r, "minecraft:cactus"));
        r.run_command("undo");
        assert!(!has(&r, "minecraft:cactus"));
        work(&mut r, "River", "Taiga", 2, 4, 0);
        assert!(get(&r, [0, 4, 0]).starts_with("minecraft:water"));
        r.run_command("undo");
        work(&mut r, "Coastline", "Grassland", 3, 4, 0);
        assert!(get(&r, [-6, 4, 0]).starts_with("minecraft:water") && get(&r, [6, 4, 0]) == grass);
        r.run_command("undo");
        work(&mut r, "Flatten", "Taiga", 2, 3, 100);
        assert!(has(&r, "minecraft:spruce_log"));
        let count = r.ed.world.count;
        r.run_command("undo");
        r.run_command("redo");
        assert_eq!(r.ed.world.count, count);
    }
    #[test]
    fn the_map_moves_the_center_also_from_a_field() {
        let mut r = with(robot(), Some(area([0, 0, 0], [29, 12, 29])), |w| {
            for p in area([0, 0, 0], [29, 1, 29]).cells() {
                w.put(p, block("stone")).unwrap();
            }
        });
        open(&mut r, "sculptTerrain", "terrainDialog");
        set(&mut r, "terrainAmount", 6);
        // The number has the keys while the map is pressed.
        r.click("terrainX");
        let map = r.place("terrainMap").center();
        r.click_at(map - egui::vec2(100.0, 0.0), egui::PointerButton::Primary);
        r.wait();
        apply(&mut r, "terrainReplace", "Apply terrain");
        let top = |x: i32| (0..13).rev().find(|y| !r.ed.world.get(at(x, *y, 15)).is_air()).unwrap_or(0);
        let highest = (0..30).max_by_key(|x| top(*x)).unwrap();
        assert!(highest < 12, "the hill is at {highest}");
    }
    #[test]
    fn a_surveyed_site_is_dug_and_what_is_protected_stays() {
        use strata_core::survey::{attach_survey, protect_area};
        let mut ground = World::default();
        for p in area([0, 0, 0], [6, 2, 6]).cells() {
            ground.put(p, block("stone")).unwrap();
        }
        let mut r = with(robot(), Some(area([0, 0, 0], [6, 3, 6])), |w| {
            attach_survey(w, &ground, Pos::ZERO, 0).unwrap();
            protect_area(w, area([3, 0, 3], [3, 2, 3]), true).unwrap();
        });
        work(&mut r, "Flatten", "Grassland", 2, 1, 0);
        let clears = |r: &Robot, p: [i32; 3]| r.ed.world.intent.clears(Pos::from_array(p));
        assert!(clears(&r, [1, 2, 1]) && !clears(&r, [3, 2, 3]));
        assert!(r.ed.world.get(at(3, 1, 3)).is_air());
        r.run_command("undo");
        assert!(r.ed.world.intent.is_empty() && r.ed.world.count == 0);
    }
}

mod district {
    use super::*;
    use strata_core::format::{load_project, project_bytes};

    fn row(r: &Robot, plot: &str) -> String {
        says(r, &format!("row {plot}"))
    }
    fn summary(r: &Robot) -> String {
        says(r, "districtSummary")
    }
    fn finish(r: &mut Robot, button: &str) {
        apply(r, "districtReplace", button);
        if r.ed.dialogs.has("siteReview") {
            r.click("Apply to proposal");
            r.wait();
        }
        assert!(!r.ed.dialogs.any(), "{}", summary(r));
    }
    #[test]
    fn a_new_quay_and_its_collisions() {
        let mut r = with(robot(), None, |_| ());
        open(&mut r, "waterfrontDistrict", "districtDialog");
        assert!(summary(&r).contains("40 buildings"), "{}", summary(&r));
        assert!(row(&r, "A1").ends_with("| Clear | Reachable"), "{}", row(&r, "A1"));
        finish(&mut r, "Create district");
        assert_eq!(get(&r, [5, 1, 5]), block("spruce_door[facing=north,half=lower]").name());
        assert!(r.ed.world.count > 40_000 && !r.ed.world.get(at(-12, 5, 0)).is_air());
        assert!(r.ed.world.get(at(-12, 2, 0)).is_air(), "the gatehouse has its passage");
        r.run_command("undo");
        assert!(r.ed.world.count == 0 && r.ed.world.extensions.is_empty());

        let mut r = with(robot(), None, |w| w.put(at(5, 1, 5), block("gold_block")).unwrap());
        open(&mut r, "waterfrontDistrict", "districtDialog");
        assert!(summary(&r).contains("1 existing block affected"), "{}", summary(&r));
        assert!(!r.enabled("Create district"));
        r.click("Cancel");
        r.wait();
        assert!(!r.ed.dialogs.any() && r.ed.world.count == 1 && r.ed.world.extensions.is_empty());
        assert!(!r.ed.previews.contains_key("plan"));
    }
    #[test]
    fn the_published_quay_is_raised_and_replanned() {
        let mut r = robot();
        r.ed.load(load_project(WATERFRONT).unwrap(), None).unwrap();
        r.steps(3);
        let gate = area([-15, -4, -4], [-9, 10, 4]);
        let historic = |r: &Robot| gate.cells().map(|p| r.ed.world.get(p)).collect::<Vec<_>>();
        let (count, before) = (r.ed.world.count, historic(&r));
        open(&mut r, "waterfrontDistrict", "districtDialog");
        for (field, n) in [("districtRaise", 3), ("districtWidth", 9), ("districtFloors", 3)] {
            set(&mut r, field, n);
        }
        pick(&mut r, "districtRoof", "Brick");
        let text = summary(&r);
        assert!(text.contains("12 crossings") && text.contains("32,509 new grading cells"), "{text}");
        // The list shows the first houses, which now have their doors elsewhere.
        for plot in ["A1", "A2"] {
            let row = row(&r, plot);
            assert!(row.contains("→") && row.ends_with("| Clear | Reachable"), "{row}");
        }
        finish(&mut r, "Update district");
        let door = block("spruce_door[facing=north,half=lower]").name();
        assert_eq!((r.ed.world.count, get(&r, [5, 4, 7])), (120_143, door));
        assert_eq!(get(&r, [2, 16, 7]), block("brick_stairs[facing=east]").name());
        assert_eq!(historic(&r), before);
        r.run_command("undo");
        assert_eq!((r.ed.world.count, get(&r, [5, 1, 5])), (count, door));
        r.run_command("redo");

        let w = load_project(&project_bytes(&r.ed.world).unwrap()).unwrap();
        r.ed.load(w, None).unwrap();
        r.steps(3);
        open(&mut r, "waterfrontDistrict", "districtDialog");
        set(&mut r, "districtLimit", 1);
        assert!(summary(&r).contains("exceeds") && !r.enabled("Update district"), "{}", summary(&r));
        set(&mut r, "districtLimit", 4);
        r.click("build A1");
        r.wait();
        r.click("districtTable:13");
        pick(&mut r, "districtUse", "Shopfront");
        set(&mut r, "districtPlotSetback", 4);
        set(&mut r, "districtPlotLimit", 2);
        assert!(summary(&r).contains("A2") && !r.enabled("Update district"), "{}", summary(&r));
        set(&mut r, "districtPlotLimit", 3);
        assert!(summary(&r).contains("39 buildings"), "{}", summary(&r));
        finish(&mut r, "Update district");
        assert_eq!((get(&r, [5, 4, 7]), get(&r, [5, 4, 10])), ("minecraft:air", block("oak_log").name()));
        assert_eq!((get(&r, [16, 4, 9]), get(&r, [16, 6, 8])), (door, "minecraft:red_wool"));
    }
    #[test]
    fn a_blocked_staircase_is_shown_in_the_model() {
        let mut r = robot();
        r.ed.load(load_project(WATERFRONT).unwrap(), None).unwrap();
        r.steps(3);
        open(&mut r, "waterfrontDistrict", "districtDialog");
        r.click("districtLadders");
        r.wait();
        assert!(row(&r, "A1").ends_with("Blocked"), "{}", row(&r, "A1"));
        r.click("districtLadders");
        r.wait();
        assert!(row(&r, "A1").ends_with("| Clear | Reachable"), "{}", row(&r, "A1"));
        r.key("Escape");
        r.wait();
        // Barrels right behind the door, which have to stay.
        r.ed.world
            .edit("In the way", |w| {
                w.put(at(5, 1, 6), block("barrel"))?;
                w.put(at(5, 2, 6), block("barrel"))?;
                strata_core::survey::protect_area(w, area([5, 1, 6], [5, 2, 6]), true)
            })
            .unwrap();
        open(&mut r, "waterfrontDistrict", "districtDialog");
        assert!(row(&r, "A1").ends_with("| Clear | Blocked"), "{}", row(&r, "A1"));
        assert!(row(&r, "A2").ends_with("| Reachable"));
        assert!(says(&r, "districtAccess").contains("5, 1, 6"), "{}", says(&r, "districtAccess"));
        r.click("districtTrace");
        r.wait();
        assert!(!r.ed.dialogs.has("districtDialog"));
        assert!(r.ed.marks.values().any(|marks| !marks.is_empty()), "the way is drawn in the model");
        assert_eq!(get(&r, [5, 1, 6]), block("barrel").name());
    }
}

mod style {
    use super::*;
    use strata_build::style::{self, Settings};

    /// A window in a wall, and the dialog that captures it.
    pub(super) fn harbour(robot: Robot) -> Robot {
        let mut r = with(robot, Some(area([-10, 0, 0], [-8, 1, 0])), |w| {
            for p in area([-10, 0, 0], [-8, 1, 0]).cells() {
                w.put(p, block(if p.x == -9 { "blue_stained_glass" } else { "oak_log" })).unwrap();
            }
        });
        open(&mut r, "styleLibrary", "styleDialog");
        r
    }
    pub(super) fn save(r: &mut Robot) {
        r.fill("styleName", " Harbour ");
        r.wait();
        apply(r, "", "Save new kit");
        assert!(!r.ed.dialogs.any(), "{}", says(r, "styleStatus"));
    }
    #[test]
    fn twenty_buildings_follow_their_kit() {
        let mut r = harbour(robot());
        assert_eq!(
            says(&r, "styleStatus"),
            "Capture a 3 × 2 × 1 panel. Empty cells make openings. The original stays independent."
        );
        save(&mut r);
        assert_eq!(style::kits(&r.ed.world).len(), 1);

        r.ed.world.selection = Some(area([0, 0, 0], [8, 4, 8]));
        open(&mut r, "styleLibrary", "styleDialog");
        assert!(says(&r, "styleStatus").starts_with("1 named part   ·   "), "it opens ready to build");
        set(&mut r, "styleCount", 20);
        set(&mut r, "styleSeed", 31);
        assert!(says(&r, "styleStatus").starts_with("20 named parts"), "{}", says(&r, "styleStatus"));
        assert_eq!((r.ed.world.parts.len(), r.ed.previews.contains_key("plan")), (0, true));
        apply(&mut r, "", "Build variations");
        assert!(!r.ed.dialogs.any() && !r.ed.previews.contains_key("plan"));
        let sizes: std::collections::HashSet<_> =
            r.ed.world.parts.iter().map(|p| (p.source.size().x, p.source.size().z)).collect();
        assert_eq!((r.ed.world.parts.len(), sizes.len()), (20, 20));
        assert_eq!(get(&r, [2, 1, 0]), "minecraft:blue_stained_glass", "the captured window appears");

        // The next batch starts beside the one that is still selected.
        open(&mut r, "styleLibrary", "styleDialog");
        assert!(r.enabled("Build variations"), "{}", says(&r, "styleStatus"));
        // The same place is taken now, but the picture still shows the building.
        let first = r.ed.world.parts[0].source;
        set(&mut r, "styleX", 0);
        assert!(r.ed.second.as_ref().is_some_and(|picture| picture.world.count > 100));
        assert_eq!(says(&r, "styleStatus"), "Existing block at 0  0  0. Move the batch to an empty area.");
        assert!(!r.enabled("Build variations"));

        // Another trim reaches every building, and gold put there by hand stays.
        r.key("Escape");
        let w = &mut r.ed.world;
        w.edit("By hand", |w| w.put(at(0, 1, 0), block("gold_block"))).unwrap();
        open(&mut r, "styleLibrary", "styleDialog");
        pick(&mut r, "styleAction", "Revise shared kit");
        assert!(!r.enabled("Revise shared kit"), "nothing was changed yet");
        r.fill("Trim", "birch_lo");
        r.step();
        assert!(r.find("birch_log").is_some(), "names that fit are offered");
        r.key("Enter");
        r.wait();
        assert!(says(&r, "styleStatus").contains(" in 20 designs. 1 manual edit protected."));
        apply(&mut r, "", "Revise shared kit");
        let trim = |r: &Robot| {
            let is = |p: &&strata_core::Part| r.ed.world.get(p.source.lo + at(0, 3, 0)) == block("birch_log");
            r.ed.world.parts.iter().filter(is).count()
        };
        assert_eq!((trim(&r), get(&r, [0, 1, 0])), (20, "minecraft:gold_block"));
        r.run_command("undo");
        assert_eq!(trim(&r), 0);
        r.run_command("redo");

        // A detached building no longer follows.
        r.ed.world.selection = Some(first);
        open(&mut r, "styleLibrary", "styleDialog");
        pick(&mut r, "styleAction", "Detach selected part");
        assert!(!r.enabled("styleName"));
        apply(&mut r, "", "Detach selected part");
        open(&mut r, "styleLibrary", "styleDialog");
        pick(&mut r, "styleAction", "Detach selected part");
        assert_eq!(says(&r, "styleStatus"), "This part is independent of the chosen kit.");
    }
    #[test]
    fn a_kit_without_a_panel_says_what_is_wrong() {
        let mut r = with(robot(), None, |_| ());
        open(&mut r, "styleLibrary", "styleDialog");
        assert_eq!(says(&r, "styleStatus"), "Saves the palette with a generated window layout.");
        r.fill("Stairs", "stone");
        r.key("Escape");
        r.wait();
        assert!(r.ed.dialogs.any(), "Esc only hides the names");
        assert_eq!(says(&r, "styleStatus"), "Select a stair block for the roof and steps.");
        r.fill("Stairs", "stone_stairs");
        r.key("Escape");
        set(&mut r, "styleMinY", 5);
        set(&mut r, "styleMaxY", 4);
        assert_eq!(says(&r, "styleStatus"), "Choose a valid weathering height range and exposure.");
        set(&mut r, "styleMaxY", 9);
        set(&mut r, "styleMinFaces", 2);
        r.click("captureBay");
        r.wait();
        assert!(says(&r, "styleStatus").starts_with("Select a one-block-deep wall or window"));
        r.click("captureBay");
        r.fill("styleAdjacent", "dark_oak_log");
        r.wait();
        apply(&mut r, "", "Save new kit");
        let kit = Settings::read(&style::kits(&r.ed.world)[0]);
        let expected = Settings {
            min_y: 5,
            max_y: 9,
            min_faces: 2,
            adjacent: "dark_oak_log".into(),
            ..Settings::fresh(0)
        };
        assert_eq!(kit.materials[3], "stone_stairs");
        assert_eq!(kit, Settings { materials: kit.materials.clone(), ..expected });
    }
}

mod paths {
    use super::*;
    use strata_build::paths::{Path, saved};
    use strata_core::Id;
    use strata_core::format::{load_project, project_bytes};

    fn brick() -> Id {
        block("stone_bricks")
    }
    fn holding(id: &str) -> Robot {
        let mut r = with(robot(), None, |_| ());
        r.ed.tools.settings.selected = block(id);
        r
    }
    fn begin(r: &mut Robot) {
        open(r, "modeling", "modelDialog");
    }
    fn finish(r: &mut Robot, button: &str) {
        apply(r, "modelReplace", button);
        if r.ed.dialogs.has("siteReview") {
            r.click("Apply to proposal");
            r.wait();
        }
        assert!(!r.ed.dialogs.any(), "{}", summary(r));
    }
    fn summary(r: &Robot) -> String {
        says(r, "modelSummary")
    }
    fn follow(r: &mut Robot, points: &str) {
        r.fill("modelPath", points);
        r.wait();
    }
    fn route(r: &mut Robot, preset: &str, points: &str) {
        follow(r, points);
        pick(r, "modelPreset", preset);
        r.click("modelReset");
        r.wait();
    }
    /// Choose the end that follows another path.
    fn join(r: &mut Robot, list: &str, target: &str) {
        r.click(list);
        let entry = r.names().into_iter().find(|n| n.contains(target)).expect("a point to follow");
        r.click(&entry);
        r.wait();
    }
    fn reload(r: &mut Robot) {
        let w = load_project(&project_bytes(&r.ed.world).unwrap()).unwrap();
        r.ed.load(w, None).unwrap();
        r.steps(3);
    }
    fn is(r: &Robot, p: [i32; 3]) -> Id {
        r.ed.world.get(Pos::from_array(p))
    }
    fn path(r: &Robot, name: &str) -> Path {
        saved(&r.ed.world).unwrap().into_values().find(|p| p.name == name).expect("a saved path")
    }

    #[test]
    fn a_path_can_be_revised_and_detached() {
        let mut r = holding("stone_bricks");
        begin(&mut r);
        assert!(!r.enabled("detachModel") && says(&r, "modelSummary").contains("5 × 1 × 13"));
        r.fill("modelName", "Curved approach");
        r.click("modelSmooth");
        r.fill("modelPath", "0 1 0\n0 2 4\n5 3 8");
        // Pressing this at once must use what was just typed.
        r.click("Create path");
        r.wait();
        assert!(!r.ed.dialogs.any(), "{}", summary(&r));
        assert_eq!((is(&r, [0, 1, 0]), is(&r, [5, 3, 8])), (brick(), brick()));
        let count = r.ed.world.count;
        assert!(count > 40);
        r.run_command("undo");
        assert!(r.ed.world.count == 0 && r.ed.world.extensions.is_empty(), "one step takes it back");
        r.run_command("redo");
        assert_eq!(r.ed.world.count, count);

        // What was changed by hand stays when the path is raised later.
        let gold = block("gold_block");
        r.ed.world
            .edit("By hand", |w| {
                w.put(at(0, 1, 0), gold)?;
                w.put(at(1, 1, 0), Id::AIR)
            })
            .unwrap();
        reload(&mut r);
        begin(&mut r);
        pick(&mut r, "modelSaved", "Curved approach");
        set(&mut r, "modelLift", 2);
        finish(&mut r, "Update path");
        assert_eq!((is(&r, [0, 1, 0]), is(&r, [1, 1, 0])), (gold, Id::AIR));
        assert_eq!((is(&r, [5, 3, 8]), is(&r, [5, 5, 8])), (Id::AIR, brick()));
        assert!(path(&r, "Curved approach").smooth);

        begin(&mut r);
        pick(&mut r, "modelSaved", "Curved approach");
        r.click("detachModel");
        r.wait();
        assert!(!r.ed.dialogs.any() && saved(&r.ed.world).unwrap().is_empty());
        assert_eq!(is(&r, [5, 5, 8]), brick(), "the blocks stay");
    }
    #[test]
    fn the_profile_and_the_map_are_drawn_on() {
        let mut r = holding("stone_bricks");
        r.ed.world.edit("In the way", |w| w.put(at(0, 0, 2), block("gold_block"))).unwrap();
        begin(&mut r);
        route(&mut r, "Arch", "0, 0, 0\n0, 0, 4");
        finish(&mut r, "Create path");
        assert_eq!(get(&r, [0, 0, 2]), "minecraft:gold_block");
        assert_eq!((is(&r, [0, 6, 2]), is(&r, [4, 0, 0])), (brick(), brick()));
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        r.click("modelProfile");
        finish(&mut r, "Update path");
        assert_eq!(is(&r, [0, 3, 2]), brick(), "the middle was painted");
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        r.right_click("modelProfile");
        r.wait();
        finish(&mut r, "Update path");
        assert_eq!(is(&r, [0, 3, 2]), Id::AIR, "and erased");

        begin(&mut r);
        r.steps(40);
        let map = r.place("modelMap");
        r.click_at(map.center() + egui::vec2(60.0, 0.0), egui::PointerButton::Primary);
        r.wait();
        r.steps(60);
        finish(&mut r, "Create path");
        let points = path(&r, "Path 2").points;
        assert_eq!(points.len(), 3);
        assert!(points[2].x > 0 && points[2].y == points[1].y, "{points:?}");
    }
    #[test]
    fn blocks_turn_with_the_path() {
        let mut r = holding("oak_log[axis=x]");
        begin(&mut r);
        set(&mut r, "modelWidth", 1);
        follow(&mut r, "0 0 0\n5 0 0");
        finish(&mut r, "Create path");
        assert_eq!((r.ed.world.count, is(&r, [3, 0, 0])), (6, block("oak_log[axis=z]")));
    }
    #[test]
    fn a_linked_arm_follows_its_road() {
        let mut r = holding("stone_bricks");
        begin(&mut r);
        assert!(r.find("modelJoin").is_none(), "there is nothing to follow yet");
        route(&mut r, "Road", "0 1 0\n0 1 5\n0 1 10");
        finish(&mut r, "Create path");
        begin(&mut r);
        route(&mut r, "Road", "9 4 5\n10 1 5");
        join(&mut r, "modelJoin", "Link Path 1  ·  2");
        finish(&mut r, "Create path");
        assert_eq!(path(&r, "Path 2").points[0], at(0, 1, 5), "the end moved to the road");
        let gold = block("gold_block");
        r.ed.world.edit("By hand", |w| w.put(at(9, 1, 6), gold)).unwrap();
        reload(&mut r);

        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        set(&mut r, "modelLift", 2);
        assert!(summary(&r).contains("Also revises Path 2"), "{}", summary(&r));
        finish(&mut r, "Update path");
        assert_eq!(
            [[0, 3, 5], [0, 1, 5], [5, 2, 5], [10, 1, 5], [9, 1, 6]].map(|p| is(&r, p)),
            [brick(), Id::AIR, brick(), brick(), gold]
        );
        r.run_command("undo");
        assert_eq!((is(&r, [0, 1, 5]), is(&r, [5, 1, 5])), (brick(), brick()), "both in one step");
        r.run_command("redo");

        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        follow(&mut r, "0 1 0\n0 1 10");
        assert!(summary(&r).contains("Disconnected joint") && !r.enabled("Update path"));
        r.key("Escape");
        r.wait();
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        join(&mut r, "modelJoinEnd", "Link Path 2  ·  2");
        assert!(summary(&r).contains("cycle") && !r.enabled("Update path"), "{}", summary(&r));
    }
    #[test]
    fn bridges_keep_their_abutments() {
        let mut r = holding("stone_bricks");
        begin(&mut r);
        route(&mut r, "Bridge", "0 4 0\n78 4 0\n156 4 0");
        set(&mut r, "modelBays", 12);
        r.click("modelFixed");
        r.wait();
        let text = summary(&r);
        assert!(text.contains("12 bays") && text.contains("Fixed abutments"), "{text}");
        finish(&mut r, "Create path");
        for x in 0..=156 {
            assert_eq!(is(&r, [x, 3, 0]).is_air(), x % 13 != 0, "a pier at {x}");
        }
        reload(&mut r);
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        set(&mut r, "modelWidth", 9);
        set(&mut r, "modelLift", 2);
        finish(&mut r, "Update path");
        assert_eq!([[0, 4, 0], [156, 4, 0], [78, 6, 0], [78, 7, 4]].map(|p| is(&r, p)), [brick(); 4]);
        assert_eq!(path(&r, "Path 1").bays, 12);
    }
    #[test]
    fn warnings_have_to_be_accepted() {
        let mut r = holding("stone_bricks");
        let gold = block("gold_block");
        r.ed.world.edit("In the way", |w| w.put(at(0, 6, 3), gold)).unwrap();
        begin(&mut r);
        route(&mut r, "Bridge", "0 4 0\n0 4 10");
        assert!(summary(&r).contains("1 blocked") && !r.enabled("Create path"), "{}", summary(&r));
        r.click("modelReplace");
        r.step();
        assert!(r.enabled("Create path"));
        set(&mut r, "modelLift", 0);
        r.wait();
        set(&mut r, "modelClearance", 4);
        assert!(!r.enabled("Create path"), "a change takes the agreement back");
        set(&mut r, "modelClearance", 3);
        finish(&mut r, "Create path");
        assert!(!is(&r, [0, 3, 8]).is_air());
        assert_eq!((is(&r, [3, 5, 4]), is(&r, [0, 6, 3])), (brick(), gold));

        begin(&mut r);
        route(&mut r, "Aqueduct", "40 5 0\n40 5 9");
        set(&mut r, "modelWidth", 7);
        assert!(summary(&r).contains("spill risks"), "{}", summary(&r));
        finish(&mut r, "Create path");
        assert_eq!((get(&r, [42, 6, 3]), is(&r, [43, 6, 3])), ("minecraft:water", brick()));
        assert!(!is(&r, [40, 4, 8]).is_air());
    }
    #[test]
    fn rails_tunnels_and_crossings() {
        let mut r = holding("stone_bricks");
        begin(&mut r);
        route(&mut r, "Railway", "0 0 0\n0 0 5\n5 0 5");
        finish(&mut r, "Create path");
        let shape = |r: &Robot, p| is(r, p).prop("shape").to_owned();
        assert_eq!((shape(&r, [0, 1, 5]), shape(&r, [3, 1, 5])), ("north_east".into(), "east_west".into()));
        begin(&mut r);
        route(&mut r, "Railway", "0 0 40\n8 2 40");
        finish(&mut r, "Create path");
        assert_eq!(shape(&r, [1, 1, 40]), "ascending_east");

        let mut r = holding("stone_bricks");
        r.ed.world
            .edit("Rock", |w| area([-3, 0, 0], [3, 5, 5]).cells().try_for_each(|p| w.put(p, block("stone"))))
            .unwrap();
        begin(&mut r);
        route(&mut r, "Tunnel", "0 0 0\n0 0 5");
        assert!(!r.enabled("Create path"), "the rock has to go");
        finish(&mut r, "Create path");
        assert_eq!((is(&r, [0, 2, 2]), is(&r, [0, 4, 2])), (Id::AIR, brick()));
        assert_eq!(is(&r, [0, 5, 2]), block("stone"));

        // A snapped end stays where the other path was.
        let mut r = holding("stone_bricks");
        begin(&mut r);
        route(&mut r, "Road", "0 1 0\n0 1 5\n0 1 10");
        finish(&mut r, "Create path");
        begin(&mut r);
        route(&mut r, "Road", "9 4 5\n10 1 5");
        join(&mut r, "modelJoin", "Snap once to Path 1  ·  2");
        set(&mut r, "modelWidth", 7);
        finish(&mut r, "Create path");
        assert_eq!([[10, 1, 8], [0, 1, 5], [1, 1, 10]].map(|p| is(&r, p)), [brick(); 3]);
        reload(&mut r);
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        set(&mut r, "modelLift", 3);
        finish(&mut r, "Update path");
        assert_eq!([[0, 1, 5], [0, 4, 5]].map(|p| is(&r, p)), [brick(); 2], "the crossing is shared");
        assert!(is(&r, [0, 1, 10]).is_air());
    }
    #[test]
    fn grading_returns_old_cuts_to_the_survey() {
        use strata_core::survey::{attach_survey, attached_survey, protect_area, site_block};
        let (slope, locked) = (at(0, 3, 2), at(1, 2, 2));
        let mut ground = World::default();
        for p in area([-2, 0, 0], [2, 0, 4]).cells().chain([slope]) {
            ground.put(p, block("dirt")).unwrap();
        }
        ground.put(locked, block("gold_block")).unwrap();
        let mut r = with(robot(), None, |w| {
            attach_survey(w, &ground, ground.bounds().lo, 0).unwrap();
            protect_area(w, strata_core::Area::at(locked), true).unwrap();
        });
        r.ed.tools.settings.selected = brick();
        let grade = |r: &mut Robot| {
            begin(r);
            follow(r, "0 2 0\n0 2 4");
            pick(r, "modelMode", "Grade terrain");
            assert!(!r.enabled("Create path"), "digging has to be allowed");
        };
        grade(&mut r);
        r.click("modelReplace");
        r.key("Escape");
        r.wait();
        assert!(!r.ed.dialogs.any() && r.ed.world.count == 0 && !r.ed.world.intent.clears(slope));
        grade(&mut r);
        finish(&mut r, "Create path");
        assert_eq!((is(&r, [0, 2, 2]), is(&r, [0, 1, 2])), (brick(), block("dirt")));
        assert!(r.ed.world.intent.clears(slope) && r.ed.world.get(locked).is_air());
        reload(&mut r);
        begin(&mut r);
        pick(&mut r, "modelSaved", "Path 1");
        set(&mut r, "modelLift", 2);
        finish(&mut r, "Update path");
        let site = attached_survey(&r.ed.world).unwrap();
        let there = |p: Pos| site_block(&r.ed.world, Some(&site), p);
        assert_eq!((is(&r, [0, 4, 2]), there(locked)), (brick(), block("gold_block")));
        assert!(!r.ed.world.intent.clears(slope));
        assert_eq!(there(slope), block("dirt"));
    }
    #[test]
    fn what_cannot_be_read_is_told_until_it_is_mended() {
        let mut r = holding("stone_bricks");
        begin(&mut r);
        follow(&mut r, "0, 0, 0\n0, 0");
        assert_eq!(summary(&r), "Enter X, Y, Z as whole numbers on each line.");
        assert!(!r.enabled("Create path"));
        follow(&mut r, "0, 0, 0\n0, 0, 6");
        assert!(r.enabled("Create path"), "{}", summary(&r));
        pick(&mut r, "modelPreset", "Selection slice");
        r.click("modelReset");
        r.wait();
        assert!(!r.enabled("Create path") && !summary(&r).is_empty());
        set(&mut r, "modelWidth", 3);
        assert!(r.enabled("Create path"), "any change goes on without the preset");
    }
    /// Both landings stay at the terraces, and the way between them can be walked before and
    /// after it is raised.
    #[test]
    fn an_approach_between_two_landings() {
        use strata_build::walk::{WalkOptions, trace_route};
        use strata_core::survey::{attached_survey, site_block};
        const COURT: &[u8] = include_bytes!("../../../../trials/courtyard.strata");
        let mut r = robot();
        r.ed.load(load_project(COURT).unwrap(), None).unwrap();
        r.ed.tools.settings.selected = brick();
        let landing = |r: &mut Robot, name: &str, points: &str| {
            begin(r);
            route(r, "Road", points);
            pick(r, "modelMode", "Grade terrain");
            set(r, "modelWidth", 3);
            r.fill("modelName", name);
        };
        landing(&mut r, "Lower landing", "12 61 1\n18 61 1");
        finish(&mut r, "Create path");
        landing(&mut r, "Upper landing", "12 64 45\n18 64 45");
        finish(&mut r, "Create path");
        landing(&mut r, "Approach", "12 61 1\n8 61 9\n7 62 12\n7 63 28\n7 64 37\n12 64 45");
        r.click("modelSmooth");
        r.click("modelSteps");
        r.wait();
        join(&mut r, "modelJoin", "Link Lower landing  ·  1");
        join(&mut r, "modelJoinEnd", "Link Upper landing  ·  1");
        finish(&mut r, "Create path");
        let site = attached_survey(&r.ed.world).unwrap();
        let walk = |r: &Robot| {
            let read = |p: Pos| site_block(&r.ed.world, Some(&site), p);
            trace_route(
                read,
                area([4, 60, 0], [18, 68, 46]),
                at(18, 62, 1),
                at(18, 65, 45),
                WalkOptions::default(),
            )
            .unwrap()
        };
        let way = walk(&r);
        assert!(way.length > Some(44) && way.obstacle.is_none() && way.stairs >= 3, "{}", way.reason);
        reload(&mut r);
        begin(&mut r);
        pick(&mut r, "modelSaved", "Approach");
        set(&mut r, "modelLift", 2);
        finish(&mut r, "Update path");
        let way = walk(&r);
        assert!(way.length > Some(44) && way.obstacle.is_none() && way.stairs >= 7, "{}", way.reason);
        assert!(!is(&r, [7, 65, 28]).is_air());
        for p in site.protected[0].cells() {
            assert!(r.ed.world.get(p).is_air() && !r.ed.world.intent.clears(p), "{p} is protected");
        }
    }
}

mod resize {
    use super::*;
    use strata_core::format::{load_project, project_bytes};
    use strata_core::{Id, Part, Tag};

    pub(super) const VIADUCT: &[u8] = include_bytes!("../../../../examples/Suncrest Viaduct.strata");
    const COTTAGE: ([i32; 3], [i32; 3]) = ([0, 0, 0], [10, 5, 6]);

    fn chest() -> Tag {
        Tag::map([("id", "minecraft:chest".into()), ("CustomName", "Key chest".into())])
    }
    pub(super) fn cottage(w: &mut World) {
        for p in area(COTTAGE.0, COTTAGE.1).cells() {
            let wall = if p.x % 3 == 0 && p.y == 2 { "glass" } else { "spruce_planks" };
            if p.y == 0 {
                w.put(p, block("spruce_planks")).unwrap();
            }
            if p.z == 0 && p.y > 0 && p.y < 4 {
                w.put(p, block(wall)).unwrap();
            }
            if p.y == 4 + i32::from(p.z > 1 && p.z < 5) {
                w.put(p, block("deepslate_tiles")).unwrap();
            }
        }
        w.put(at(1, 1, 0), block("oak_door[half=lower]")).unwrap();
        w.put(at(1, 2, 0), block("oak_door[half=upper]")).unwrap();
        w.put(at(9, 1, 2), block("oak_stairs[facing=north]")).unwrap();
        w.put_with(at(9, 1, 4), block("chest"), Some(chest().into())).unwrap();
        w.parts_mut().push(Part::new("Roof", area([0, 4, 0], [10, 5, 6])));
    }
    pub(super) fn started(robot: Robot) -> Robot {
        let mut r = with(robot, Some(area(COTTAGE.0, COTTAGE.1)), cottage);
        open(&mut r, "resizeArchitecture", "dimensionDialog");
        r
    }
    fn info(r: &Robot) -> String {
        says(r, "dimensionInfo")
    }
    #[test]
    fn a_cottage_grows_by_two_bays() {
        let mut r = started(robot());
        assert!(!r.enabled("Apply"), "nothing changes yet");
        assert!(info(&r).starts_with("11 × 6 × 7    ·    Same number of blocks"));
        for (field, n) in [("fixedStart", 3), ("fixedEnd", 4), ("bayWidth", 4), ("spanLength", 19)] {
            set(&mut r, field, n);
        }
        let text = info(&r);
        assert!(
            text.starts_with("19 × 6 × 7    ·    ") && text.contains("\n3 full bays   ·   0 spare columns"),
            "{text}"
        );
        assert!(says(&r, "dimensionItems").contains("   glass"), "{}", says(&r, "dimensionItems"));
        assert_eq!(r.ed.world.bounds().size(), at(11, 6, 7), "the project waits");
        apply(&mut r, "", "Apply");
        assert!(!r.ed.dialogs.any() && r.ed.second.is_none());
        let w = &r.ed.world;
        assert_eq!((w.bounds().size(), w.selection), (at(19, 6, 7), Some(w.bounds())));
        assert_eq!(get(&r, [17, 1, 2]), block("oak_stairs[facing=north]").name());
        assert_eq!(w.tile(at(17, 1, 4)).map(|t| &**t), Some(&chest()));
        assert_eq!(get(&r, [1, 1, 0]), block("oak_door[half=lower]").name());
        assert_eq!((w.parts[0].source.size().x, w.parts.len()), (19, 2), "the roof follows");
        r.run_command("undo");
        assert_eq!(r.ed.world.bounds().size().x, 11);
        r.run_command("redo");
        let w = &r.ed.world;
        let again = load_project(&project_bytes(w).unwrap()).unwrap();
        assert!(again.parts == w.parts && again.extensions == w.extensions);
        // The rules of this span come back.
        open(&mut r, "resizeArchitecture", "dimensionDialog");
        set(&mut r, "spanLength", 23);
        assert!(info(&r).contains("4 full bays"), "{}", info(&r));
    }
    #[test]
    fn the_end_can_be_dragged_and_the_middle_marked() {
        let mut r = started(robot());
        // The chest and the staircase stand there.
        set(&mut r, "fixedEnd", 4);
        let handle = r.place("resizeHandle").center();
        // The line runs from the near end of the build to the handle.
        let block = |r: &Robot| {
            let second = r.ed.second.as_ref().unwrap();
            let view = second.camera.view(&second.planes);
            let on = |x: f64| view.project(glam::DVec3::new(x, 3.0, 3.5)).unwrap() / second.camera.scale;
            let one = (on(11.0) - on(0.0)) / 11.0;
            egui::vec2(one.x as f32, one.y as f32)
        };
        let one = block(&r);
        r.drag(handle, handle + one * 4.0, egui::PointerButton::Primary);
        r.wait();
        assert!(info(&r).starts_with("15 × 6 × 7"), "{}", info(&r));
        r.steps(60);
        let (handle, one) = (r.place("resizeHandle").center(), block(&r));
        r.drag(handle, handle - one * 4.0, egui::PointerButton::Primary);
        r.wait();
        assert!(info(&r).starts_with("11 × 6 × 7"), "{}", info(&r));
        r.steps(60);

        // Shift and a drag over the roof mark columns 4 to 7.
        let second = r.ed.second.as_ref().unwrap();
        let view = second.camera.view(&second.planes);
        let corner = r.place("resizeView").min;
        let on = |x: f64| {
            let p = view.project(glam::DVec3::new(x, 5.0, 6.5)).unwrap() / second.camera.scale;
            corner + egui::vec2(p.x as f32, p.y as f32)
        };
        let (from, to) = (on(4.5), on(7.5));
        r.hold(egui::Modifiers::SHIFT);
        r.step();
        r.drag(from, to, egui::PointerButton::Primary);
        r.hold(egui::Modifiers::NONE);
        r.wait();
        set(&mut r, "spanLength", 15);
        assert!(info(&r).contains("\n2 full bays   ·   0 spare columns"), "{}", info(&r));
        r.key("Escape");
        assert!(!r.ed.dialogs.any() && r.ed.world.count > 0 && r.ed.world.undo().is_none());
    }
    #[test]
    fn a_roof_only_rises_and_errors_are_told() {
        let mut r = started(robot());
        pick(&mut r, "resizeMode", "Raise roof ridge");
        assert!(!r.enabled("resizeAxis") && !r.enabled("fixedStart") && !r.enabled("bayWidth"));
        pick(&mut r, "resizeMode", "Stretch evenly");
        assert!(r.enabled("resizeAxis") && r.enabled("fixedStart") && !r.enabled("bayWidth"));
        pick(&mut r, "resizeAxis", "X  ·  Width");
        set(&mut r, "spanLength", 2);
        assert_eq!(
            info(&r),
            "Keep at least one editable column between the fixed ends. Maximum span is 8,192."
        );
        assert!(!r.enabled("Apply"));
    }
    #[test]
    fn linked_road_sections_grow_together() {
        let bridge = load_project(VIADUCT).unwrap();
        let road = bridge.parts.last().unwrap().source;
        let mut r = robot();
        r.ed.load(bridge, None).unwrap();
        r.ed.world.selection = Some(road);
        open(&mut r, "resizeArchitecture", "dimensionDialog");
        assert!(r.find("centerLinked").is_some());
        pick(&mut r, "resizeAxis", "Z  ·  Depth");
        set(&mut r, "spanLength", 13);
        assert!(info(&r).contains("11 linked regions"), "{}", info(&r));
        let spire: Vec<Id> = r.ed.world.parts[1].source.cells().map(|p| r.ed.world.get(p)).collect();
        apply(&mut r, "", "Apply");
        let w = &r.ed.world;
        assert_eq!(w.parts.last().unwrap().source, area([0, 16, -6], [155, 20, 6]));
        assert!(w.parts[1].source.cells().map(|p| w.get(p)).eq(spire), "the gate stays");
        let gate = w.parts[1].source;
        for p in area([0, 17, -2], [155, 17, 2]).cells().filter(|p| !gate.has(*p)) {
            assert_eq!(w.get(p), block("polished_andesite"), "{p}");
        }
        r.run_command("undo");
        assert_eq!(r.ed.world.parts.last().unwrap().source, road);
    }
}

/// Pictures of every dialog, to look at: `STRATA_PICTURES=<folder> cargo test … -- --ignored`.
#[test]
#[ignore = "draws pictures to look at"]
fn pictures() {
    let sizes = [("a", 1920.0, 1040.0, 1.0), ("b", 1536.0, 832.0, 1.25), ("c", 980.0, 670.0, 1.0)];
    let only = std::env::var("ONLY").unwrap_or_default();
    for (size, w, h, scale) in sizes {
        let show = |name: &str, r: &mut Robot| drop(picture(r, &format!("{name}-{size}")));
        let window = || Robot::new(assets(), w, h, scale);
        if only.is_empty() || only == "terrain" {
            let mut r = with(window(), Some(area([-20, 0, -20], [19, 20, 19])), |w| {
                for p in area([-20, 0, -20], [19, 2, 19]).cells() {
                    w.put(p, block("stone")).unwrap();
                }
            });
            open(&mut r, "sculptTerrain", "terrainDialog");
            r.wait();
            r.steps(40);
            show("terrain-hill", &mut r);
            set(&mut r, "terrainAmount", 12);
            pick(&mut r, "terrainMode", "River");
            set(&mut r, "terrainDensity", 60);
            show("terrain-river", &mut r);
        }
        if only.is_empty() || only == "district" {
            let mut r = with(window(), None, |_| ());
            open(&mut r, "waterfrontDistrict", "districtDialog");
            r.wait();
            r.steps(40);
            show("district-new", &mut r);
        }
        if only.is_empty() || only == "paths" {
            let mut r = with(window(), None, |w| {
                for p in area([-12, 0, -6], [30, 0, 24]).cells() {
                    w.put(p, block("grass_block")).unwrap();
                }
            });
            open(&mut r, "modeling", "modelDialog");
            r.steps(40);
            show("paths-new", &mut r);
            pick(&mut r, "modelPreset", "Bridge");
            r.click("modelReset");
            r.fill("modelPath", "0, 4, 0\n4, 6, 10\n20, 5, 18");
            r.click("modelSmooth");
            r.wait();
            r.steps(40);
            show("paths-bridge", &mut r);
            apply(&mut r, "modelReplace", "Create path");
            assert!(!r.ed.dialogs.any(), "{}", says(&r, "modelSummary"));
            show("paths-done", &mut r);
            open(&mut r, "modeling", "modelDialog");
            pick(&mut r, "modelPreset", "Road");
            r.click("modelReset");
            pick(&mut r, "modelMode", "Grade terrain");
            r.fill("modelPath", "0, 4, 0\n-10, 1, 8");
            r.wait();
            r.steps(40);
            r.click("modelJoin");
            show("paths-ends", &mut r);
            r.key("Escape");
            pick(&mut r, "modelRoute", "Aqueduct");
            pick(&mut r, "modelMode", "Sweep profile");
            r.steps(40);
            show("paths-full", &mut r);
            r.fill("modelPath", "0, 4\n");
            r.wait();
            show("paths-problem", &mut r);
        }
        if only.is_empty() || only == "style" {
            let mut r = style::harbour(window());
            r.steps(40);
            show("style-save", &mut r);
            r.fill("Trim", "birch");
            r.steps(20);
            show("style-names", &mut r);
            r.key("Escape");
            r.fill("Trim", "birch_log");
            style::save(&mut r);
            r.ed.world.selection = None;
            open(&mut r, "styleLibrary", "styleDialog");
            r.steps(40);
            show("style-build", &mut r);
            set(&mut r, "styleX", 20);
            r.steps(60);
            show("style-one", &mut r);
            set(&mut r, "styleCount", 20);
            r.steps(60);
            show("style-twenty", &mut r);
            r.click("Build variations");
            r.wait();
            r.steps(20);
            show("style-done", &mut r);
            open(&mut r, "styleLibrary", "styleDialog");
            show("style-taken", &mut r);
            pick(&mut r, "styleAction", "Revise shared kit");
            r.fill("Wall", "bricks");
            r.key("Escape");
            r.wait();
            r.steps(60);
            show("style-revise", &mut r);
            pick(&mut r, "styleAction", "Detach selected part");
            show("style-detach", &mut r);
        }
        if only.is_empty() || only == "resize" {
            let mut r = resize::started(window());
            r.steps(40);
            show("resize-same", &mut r);
            for (field, n) in [("fixedStart", 3), ("fixedEnd", 4), ("bayWidth", 4), ("spanLength", 19)] {
                set(&mut r, field, n);
            }
            r.steps(60);
            show("resize-cottage", &mut r);
            set(&mut r, "spanLength", 5);
            show("resize-problem", &mut r);
            pick(&mut r, "resizeMode", "Raise roof ridge");
            r.steps(60);
            show("resize-roof", &mut r);
            r.key("Escape");
            let w = strata_core::format::load_project(resize::VIADUCT).unwrap();
            let road = w.parts.last().unwrap().source;
            r.ed.load(w, None).unwrap();
            r.ed.world.selection = Some(road);
            open(&mut r, "resizeArchitecture", "dimensionDialog");
            pick(&mut r, "resizeAxis", "Z  ·  Depth");
            set(&mut r, "spanLength", 17);
            r.steps(60);
            show("resize-viaduct", &mut r);
        }
        if only.is_empty() || only == "revise" {
            let mut r = window();
            r.ed.load(strata_core::format::load_bytes(WATERFRONT).expect("the waterfront"), None).unwrap();
            r.steps(3);
            open(&mut r, "waterfrontDistrict", "districtDialog");
            r.wait();
            r.steps(40);
            show("district-saved", &mut r);
            set(&mut r, "districtRaise", 3);
            set(&mut r, "districtFloors", 4);
            r.steps(40);
            show("district-raised", &mut r);
            set(&mut r, "districtLimit", 1);
            show("district-problem", &mut r);
        }
    }
}

/// What the dialogs cost on the largest project: the usual frame, and the longest one while
/// they open, follow a change and close.
#[test]
#[ignore = "prints times"]
fn speed() {
    use std::time::Instant;
    let frame = |r: &mut Robot| {
        let start = Instant::now();
        r.step();
        start.elapsed().as_secs_f64() * 1000.0
    };
    // Frames until work on other threads is done.
    let busy = |r: &mut Robot| {
        let mut longest = (0..4).map(|_| frame(r)).fold(0.0, f64::max);
        while r.ed.workers.busy() {
            longest = longest.max(frame(r));
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (0..60).map(|_| frame(r)).fold(longest, f64::max)
    };
    let usual = |r: &mut Robot| {
        let mut times: Vec<_> = (0..101).map(|_| frame(r)).collect();
        times.sort_by(f64::total_cmp);
        times[50]
    };
    let window = || {
        let mut r = Robot::new(assets(), 1920.0, 1040.0, 1.0);
        r.ed.load(strata_core::format::load_project(WATERFRONT).unwrap(), None).unwrap();
        r.steps(30);
        r
    };
    for (command, change, value) in [
        ("waterfrontDistrict", "districtRaise", 3),
        ("sculptTerrain", "terrainAmount", 6),
        ("modeling", "modelLift", 9),
        ("styleLibrary", "styleMinY", 2),
        ("resizeArchitecture", "spanLength", 140),
    ] {
        let mut r = window();
        let all = r.ed.world.bounds();
        r.ed.world.selection = Some(match command {
            "sculptTerrain" => area([0, 0, 0], [99, 20, 79]),
            _ => all,
        });
        if std::env::var_os("DRAWN").is_some() {
            r.picture();
        }
        r.steps(30);
        let without = usual(&mut r);
        let start = Instant::now();
        r.run_command(command);
        let first = start.elapsed().as_millis();
        let opening = busy(&mut r);
        let with = usual(&mut r);
        r.fill(change, &value.to_string());
        let start = Instant::now();
        let changing = busy(&mut r);
        let took = start.elapsed().as_millis();
        let button = ["Update district", "Apply terrain", "Create path", "Save new kit", "Apply"]
            .into_iter()
            .find(|name| r.find(name).is_some())
            .expect("the button of the dialog");
        for consent in ["districtReplace", "terrainReplace", "modelReplace"] {
            if r.find(consent).is_some() {
                r.click(consent);
            }
        }
        let start = Instant::now();
        r.click(button);
        let (applying, slow) = (start.elapsed().as_millis(), busy(&mut r));
        println!(
            "{command:20} without {without:.2}  open {with:.2}  first three frames {first}, longest after \
             {opening:.1}, changing {changing:.1} (new preview and 60 frames in {took}), {button}: click \
             {applying}, longest frame after it {slow:.1} ms"
        );
    }
}
