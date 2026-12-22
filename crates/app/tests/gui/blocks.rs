//! The block library, the options of tools and the dialogs around them.

use super::{assets, floor, picture, robot};
use egui::{PointerButton, Vec2};
use std::sync::Arc;
use strata::gui::Robot;
use strata::gui::editor::Tab;
use strata_assets::catalog;
use strata_core::block::state_count;
use strata_core::mix::{Mix, apply_mix};
use strata_core::parts::compare_copies;
use strata_core::{Area, Clip, Id, LIMIT, Pattern, Pos, World, block};
use strata_edit::Tool;

fn example(name: &str) -> World {
    let file = format!("{}/../../examples/{name}.strata", env!("CARGO_MANIFEST_DIR"));
    strata_core::format::load_bytes(&std::fs::read(file).expect("an example")).expect("a project")
}
fn opened(w: World) -> Robot {
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.steps(3);
    r
}
fn smallest() -> Robot {
    Robot::new(assets(), 980.0, 670.0, 1.0)
}
fn hand(r: &Robot) -> &'static str {
    r.ed.tools.settings.selected.name()
}
fn select(r: &mut Robot, lo: [i32; 3], hi: [i32; 3]) {
    r.ed.world.selection = Some(Area::new(lo.into(), hi.into()));
    r.steps(2);
}
fn undone(r: &Robot) -> &str {
    r.ed.world.history.back().map_or("", |e| &e.name)
}

// The library.

#[test]
fn search_counts_every_letter() {
    let mut r = robot();
    assert!(r.ed.blocks.items.len() > 1200);
    r.key("/");
    for (typed, least) in [("s", 300), ("t", 100), ("airs oak", 1)] {
        let before = r.ed.blocks.items.len();
        r.text(typed);
        assert!((least..before).contains(&r.ed.blocks.items.len()), "after {typed}");
    }
    assert_eq!(r.ed.blocks.items[0].base(), "minecraft:oak_stairs");
    assert_eq!(r.ed.blocks.query, "stairs oak");
    r.key("Enter");
    assert_eq!(r.ed.tools.settings.selected.base(), "minecraft:oak_stairs");
    assert_eq!(r.ed.tools.hotbar[r.ed.tools.slot], r.ed.tools.settings.selected);
    // The next slash replaces the old search.
    r.key("/");
    r.text("spruce stairs");
    assert_eq!(r.ed.blocks.query, "spruce stairs");
    assert_eq!(r.ed.blocks.items[0].base(), "minecraft:spruce_stairs");
    r.click("Clear search");
    assert_eq!(r.ed.blocks.items.len(), catalog().len());
    r.text("no such block");
    assert!(r.ed.blocks.items.is_empty());
    r.key("Enter");
    r.key("/");
    r.key("Down");
    assert_eq!(hand(&r), "minecraft:oak_stairs");
}

#[test]
fn the_tiles_by_keyboard() {
    let mut r = robot();
    r.key("/");
    r.text("stairs oak");
    let items = r.ed.blocks.items.clone();
    assert!(items.len() > 1);
    let before = hand(&r);
    r.key("Down");
    assert_eq!(r.ed.blocks.grid.mark, Some(0));
    r.key("Right");
    assert_eq!(r.ed.blocks.grid.mark, Some(1));
    r.key("F");
    assert!(strata::gui::blocks::is_favorite(&r.ed, items[1]));
    assert_eq!(hand(&r), before, "a favorite is not the block in hand");
    r.key("Enter");
    assert_eq!(r.ed.tools.settings.selected.base(), items[1].base());
    assert_eq!(r.ed.tools.hotbar[r.ed.tools.slot].base(), items[1].base());
    assert_eq!(r.ed.blocks.grid.mark, None);

    // All blocks: whole pages, both ends, and back up into the search field.
    r.key("/");
    r.key("Backspace");
    let count = r.ed.blocks.items.len();
    r.key("Down");
    r.key("End");
    r.steps(60);
    assert_eq!(r.ed.blocks.grid.mark, Some(count - 1));
    assert!(r.ed.blocks.grid.tile(count - 1).is_some(), "the last tile is in sight");
    r.key("PageUp");
    r.steps(60);
    let up = r.ed.blocks.grid.mark.expect("a mark");
    assert!(up < count - 5 && up % 5 == (count - 1) % 5);
    assert!(r.ed.blocks.grid.tile(up).is_some());
    r.key("Home");
    r.steps(60);
    let tile = r.ed.blocks.grid.tile(0).expect("the first tile");
    assert!((tile.width() - tile.height()).abs() < 0.01, "the whole tile: {tile}");
    r.key("Up");
    r.text("glass");
    assert_eq!(r.ed.blocks.query, "glass");
    // Escape leaves the field and keeps the selection of the project.
    select(&mut r, [0, 0, 0], [1, 1, 1]);
    r.key("/");
    r.key("Escape");
    assert!(r.ed.world.selection.is_some());
    r.key("E");
    assert_eq!(r.ed.tools.tool(), Tool::Erase);
}

#[test]
fn the_wheel_and_the_bar_reach_every_block() {
    let mut r = robot();
    let library = r.place("library");
    r.move_to(library.center());
    let first = r.ed.blocks.grid.tile(0).expect("a tile");
    r.wheel(-1.0);
    let moved = r.ed.blocks.grid.tile(5).expect("the second row").min.y;
    let row = first.height();
    assert!((first.min.y + row - moved - 1.5 * row).abs() < 1.0 || moved == library.min.y);
    r.wheel(5.0);
    assert_eq!(r.ed.blocks.grid.tile(0), Some(first), "exactly where it was");

    let mut seen = std::collections::HashSet::new();
    for _ in 0..200 {
        seen.extend(r.names().into_iter().filter(|n| n.starts_with("minecraft:")));
        r.wheel(-3.0);
    }
    assert_eq!(seen.len(), catalog().len());
    let last = catalog().len() - 1;
    let tile = r.ed.blocks.grid.tile(last).expect("the last tile");
    assert!((tile.max.y - library.max.y).abs() < 1.0, "the list ends with the last row");

    let bar = r.place("libraryScroll");
    r.drag(bar.center_bottom() - Vec2::Y * 10.0, bar.center_top(), PointerButton::Primary);
    assert_eq!(r.ed.blocks.grid.tile(0), Some(first));
}

#[test]
fn a_press_takes_a_block_and_the_other_button_keeps_it() {
    let mut r = robot();
    r.move_to(r.place("minecraft:grass_block").center());
    r.button(PointerButton::Primary, true);
    assert_eq!(hand(&r), "minecraft:grass_block", "at the press, not the release");
    r.button(PointerButton::Primary, false);
    for (tool, after) in
        [("Erase", Tool::Build), ("Pick", Tool::Build), ("Orbit", Tool::Build), ("Paint", Tool::Paint)]
    {
        r.click(tool);
        r.click("minecraft:grass_block");
        assert_eq!(r.ed.tools.tool(), after, "a block in hand is for building");
    }
    r.right_click("minecraft:stone");
    r.right_click("minecraft:grass_block");
    assert_eq!(hand(&r), "minecraft:grass_block");
    assert_eq!(r.ed.settings.list("favorites").unwrap(), ["minecraft:stone", "minecraft:grass_block"]);
    r.click("favorites");
    assert_eq!(r.ed.blocks.items, [block("minecraft:stone"), block("minecraft:grass_block")]);
    r.right_click("minecraft:stone");
    assert_eq!(r.ed.blocks.items, [block("minecraft:grass_block")]);
    r.right_click("minecraft:grass_block");
    assert!(r.ed.blocks.items.is_empty());
    r.click("favorites");
    assert_eq!(r.ed.blocks.items.len(), catalog().len());
}

#[test]
fn categories_and_the_blocks_of_the_build() {
    let mut r = opened(example("Gabled Cottage"));
    r.click("category");
    r.click("In this build");
    let used = r.ed.blocks.items.clone();
    assert!((5..60).contains(&used.len()), "{} states", used.len());
    assert!(used.iter().any(|id| id.name().contains("facing=")), "exact states");
    let stairs = *used.iter().find(|id| id.base().ends_with("_stairs")).expect("a roof");
    r.key("/");
    r.text(&format!("{}[facing", stairs.base()));
    let mark = r.ed.blocks.items.len() - 1;
    r.key("Down");
    r.key("End");
    let exact = r.ed.blocks.items[mark];
    r.key("Enter");
    assert_eq!(r.ed.tools.settings.selected, exact, "with every property it has in the build");
    // The list follows the build.
    r.key("/");
    r.key("Backspace");
    r.ed.apply("Test", |w| w.put(Pos::new(0, 30, 0), block("minecraft:sponge")));
    r.step();
    assert_eq!(r.ed.blocks.items.len(), used.len() + 1);
    let mut all = 0;
    for name in ["Nature", "Stone", "Wood", "Colors", "Glass", "Lighting", "Metal", "Redstone", "Decoration"]
    {
        r.click("category");
        assert!(r.find(name).is_some(), "{name} is missing: {:?}", r.names());
        r.click(name);
        all += r.ed.blocks.items.len();
    }
    assert!(all > 400);
}

/// The view and the library both have room for every tool in the smallest window.
#[test]
fn every_tool_leaves_room_for_the_library() {
    let mut r = smallest();
    let mut part = Pattern { size: Pos::new(3, 3, 3), ..Pattern::default() };
    part.blocks.insert(Pos::ZERO, block("minecraft:stone"));
    part.intent.mark(Area::sized(Pos::ZERO, part.size), true, "").unwrap();
    part.parts = example("Suncrest Viaduct").parts.to_vec();
    r.ed.tools.clipboard = Arc::new(Clip::from(&part));
    select(&mut r, [0, 0, 0], [3, 3, 3]);
    for free in [false, true] {
        for tool in strata_edit::input::Tool::ALL {
            r.ed.choose_tool(tool);
            r.steps(2);
            let library = r.place("library");
            let tile = r.ed.blocks.grid.tile(0).expect("a tile");
            assert!(library.height() >= tile.width(), "{} leaves {library}", tool.name());
            assert!((tile.width() - tile.height()).abs() < 0.01, "{}: {tile}", tool.name());
            // Everything of the panel is above the lower edge of the window.
            for name in r.names() {
                assert!(r.place(&name).max.y <= 670.5, "{name} of {} is cut off", tool.name());
            }
        }
        if !free {
            r.run_command("freeCam");
        }
    }
}

#[test]
fn the_tiles_stay_when_the_tool_changes() {
    let mut r = robot();
    let first = r.ed.blocks.grid.tile(0);
    r.move_to(r.place("library").center());
    r.wheel(-4.0);
    let some = r.ed.blocks.grid.tile(30).or(r.ed.blocks.grid.tile(20));
    for tool in ["Select", "Paint", "Box", "Fill", "Build"] {
        r.click(tool);
        assert_eq!(
            r.ed.blocks.grid.tile(30).or(r.ed.blocks.grid.tile(20)).map(|t| t.min),
            some.map(|t| t.min)
        );
    }
    r.move_to(r.place("library").center());
    r.wheel(20.0);
    assert_eq!(r.ed.blocks.grid.tile(0), first);
}

#[test]
fn icons_are_there_and_sharp() {
    let mut r = robot();
    let Some(shot) = picture(&mut r, "library") else { return };
    r.wait();
    let shot = r.picture().unwrap_or(shot);
    let tile = r.place("minecraft:grass_block").shrink(8.0);
    let mut colors = std::collections::HashSet::new();
    for y in (tile.min.y * 1.25) as usize..(tile.max.y * 1.25) as usize {
        for x in (tile.min.x * 1.25) as usize..(tile.max.x * 1.25) as usize {
            let at = (y * shot.width as usize + x) * 4;
            colors.insert([shot.rgba[at], shot.rgba[at + 1], shot.rgba[at + 2]]);
        }
    }
    assert!(colors.len() > 60, "a picture of grass, not {} colors", colors.len());
}

// The options.

#[test]
fn options_of_the_brush() {
    let mut r = robot();
    r.click("Build");
    r.fill("brushSize", "8");
    assert_eq!(r.ed.tools.settings.brush.radius, 0, "not before the number is complete");
    r.key("Enter");
    assert_eq!(r.ed.tools.settings.brush.radius, 3, "an even size becomes the odd one below");
    let slider = r.place("brushRadius");
    r.click_at(slider.right_center() - Vec2::X * 3.0, PointerButton::Primary);
    assert_eq!(r.ed.tools.settings.brush.radius, 24);
    r.click_at(slider.left_center() + Vec2::X * 3.0, PointerButton::Primary);
    assert_eq!(r.ed.tools.settings.brush.radius, 0);
    r.click("Cube");
    assert!(!r.ed.tools.settings.brush.round);
    r.click("Round");
    assert!(r.ed.tools.settings.brush.round);
    r.click("Paint");
    let keep = r.ed.tools.settings.preserve_paint;
    r.click("Preserve compatible states");
    assert_eq!(r.ed.tools.settings.preserve_paint, !keep);
    r.click("Box");
    r.fill("shapeHeight", "12");
    r.key("Enter");
    r.click("Hollow");
    assert_eq!((r.ed.tools.settings.height, r.ed.tools.settings.hollow), (12, true));
    r.click("Detail");
    r.click("Show detail labels");
    assert!(r.ed.details.labels);
    // Letters choose tools again after a number.
    r.key("B");
    assert_eq!(r.ed.tools.tool(), Tool::Build);
}

#[test]
fn options_of_the_selection() {
    let mut r = floor();
    r.click("Select");
    r.click("selectionBounds");
    assert_eq!(r.ed.dialogs.top(), Some("boundsDialog"));
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.selection, Some(r.ed.world.bounds()));
    r.click("copy");
    assert_eq!(r.ed.tools.clipboard.world.count, 17 * 17);
    r.click("delete");
    assert_eq!(r.ed.world.count, 0);
    r.click("fillSelection");
    assert_eq!(r.ed.world.count, 17 * 17);
    for (name, dialog) in [("stackCopies", "stackDialog"), ("moveByOffset", "moveDialog")] {
        r.click(name);
        assert_eq!(r.ed.dialogs.top(), Some(dialog));
        r.key("Escape");
        r.step();
    }
    r.key("Ctrl+V");
    r.click("Clear all gaps");
    assert!(r.ed.tools.settings.include_air);
    r.click("placeByCoordinates");
    assert_eq!(r.ed.dialogs.top(), Some("pasteAtDialog"));
}

// The dialogs.

#[test]
fn block_states() {
    let mut r = robot();
    r.ed.equip(block("minecraft:oak_log[axis=x]"));
    r.click("blockStateButton");
    assert_eq!(r.ed.dialogs.top(), Some("stateDialog"));
    let states = state_count();
    r.fill("blockState", "half_a_nam");
    for wrong in ["oak_log[", "oak_log[axis=x,axis=y]", "minecraft:air", "", "Oak Log", "oak_log[axis]"] {
        r.fill("blockState", if wrong.is_empty() { " " } else { wrong });
        assert!(!r.enabled("Use block"), "{wrong} cannot be used");
        assert!(r.find("Use this unverified state anyway").is_none(), "{wrong}");
        r.key("Enter");
        assert_eq!(r.ed.dialogs.top(), Some("stateDialog"));
    }
    for unknown in ["mod:unknown", "oak_log[axis=invalid]", "oak_log[lit=true]"] {
        r.fill("blockState", unknown);
        assert!(!r.enabled("Use block"), "{unknown}");
        r.click("Use this unverified state anyway");
        assert!(r.enabled("Use block"), "{unknown}");
    }
    // The next edit needs no leave, and does not inherit one.
    r.fill("blockState", "oak_log[axis=x]");
    assert!(r.find("Use this unverified state anyway").is_none());
    assert!(r.enabled("Use block"));
    r.click("axis");
    r.click("z");
    // Other tests make states at the same time, but not these.
    for id in (states..state_count()).map(|i| Id(i as u16)) {
        let odd =
            ["half_a_nam", "mod:unknown", "invalid", "oak_log[lit"].iter().any(|t| id.name().contains(t));
        assert!(!odd, "typing left {} behind", id.name());
    }
    r.click("Use block");
    r.steps(2);
    assert_eq!(hand(&r), "minecraft:oak_log[axis=z]");
    assert_eq!(r.ed.tools.hotbar[r.ed.tools.slot].name(), "minecraft:oak_log[axis=z]");
    // Choosing one property writes them all, and the defaults remove them.
    r.click("blockStateButton");
    r.fill("blockState", "oak_stairs");
    r.click("half");
    r.click("top");
    r.key("Enter");
    r.steps(2);
    let state = r.ed.tools.settings.selected;
    assert_eq!((state.base(), state.given().len()), ("minecraft:oak_stairs", 4));
    r.click("blockStateButton");
    r.click("Use defaults");
    r.click("Use block");
    r.steps(2);
    assert_eq!(hand(&r), "minecraft:oak_stairs");
}

#[test]
fn palettes() {
    let mut r = floor();
    let (revision, selection) = (r.ed.world.revision, Some(Area::at(Pos::ZERO)));
    r.ed.world.selection = selection;
    let hotbar = r.ed.tools.hotbar;
    r.key("Ctrl+Shift+P");
    assert_eq!(r.ed.dialogs.top(), Some("palettesDialog"));
    assert!(!r.enabled("Load palette") && !r.enabled("Delete…") && !r.enabled("paletteSave"));
    r.text("  Harbor / north  ");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.dialogs.top(), Some("palettesDialog"), "Enter saves here, and does not load");
    let stored = r.ed.settings.value("hotbarPalettes").expect("palettes").clone();
    let names: Vec<_> = hotbar.iter().map(|id| id.name()).collect();
    assert_eq!(stored, serde_json::json!({ "Harbor / north": names }));
    r.text("HARBOR / NORTH");
    assert!(!r.enabled("paletteSave"), "names differ in more than their case");
    r.key("Ctrl+A");
    r.text("Attic");
    assert!(r.enabled("paletteSave"));
    r.key("Escape");
    r.steps(2);

    r.ed.tools.hotbar = [block("minecraft:sponge"); 9];
    r.key("5");
    r.click("palettes");
    r.click("paletteTable:0");
    r.click("Load palette");
    r.steps(2);
    assert_eq!((r.ed.tools.hotbar, r.ed.tools.slot), (hotbar, 4));
    assert_eq!(r.ed.tools.settings.selected, hotbar[4]);
    assert_eq!(r.ed.toast_text(), Some("Loaded Harbor / north"));

    r.click("palettes");
    r.click("paletteTable:0");
    r.click("Delete…");
    r.key("Enter");
    r.steps(2);
    assert!(r.find("paletteTable:0").is_some(), "Enter means Cancel where nothing can be undone");
    r.click("Delete…");
    r.step();
    r.click("Delete");
    r.steps(2);
    assert!(r.find("paletteTable:0").is_none());
    assert_eq!((r.ed.world.revision, r.ed.world.selection), (revision, selection));
    // What another version left behind does no harm.
    let odd = serde_json::json!({ "Nine": names, "Few": ["minecraft:stone"], "Odd": 7, "Bad": vec![""; 9] });
    r.ed.settings.set("hotbarPalettes", odd);
    r.step();
    r.click("paletteTable:0");
    assert!(!r.enabled("Load palette") && r.enabled("Delete…"));
    r.click("paletteTable:2");
    assert!(r.enabled("Load palette"));
}

#[test]
fn exact_bounds() {
    let mut r = robot();
    r.ed.load(World::default(), None).unwrap();
    r.key("N");
    for (name, size) in [("sizeX", "9"), ("sizeY", "5"), ("sizeZ", "7")] {
        r.fill(name, size);
        r.key("Tab");
    }
    r.key("Enter");
    r.steps(2);
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.world.selection.map(|a| a.size()), Some(Pos::new(9, 5, 7)));
    assert_eq!(r.ed.tools.tool(), Tool::Select);
    r.ed.equip(block("minecraft:stone_bricks"));
    r.run_command("shellSelection");
    assert_eq!(r.ed.world.count, 210);

    // A box that runs down grows down, and the first corner stays.
    r.key("N");
    r.fill("firstY", "20");
    r.fill("oppositeY", "10");
    r.fill("sizeY", "1");
    r.text("2");
    r.click("Select");
    r.steps(2);
    let y = r.ed.world.selection.map(|a| (a.lo.y, a.hi.y));
    assert_eq!(y, Some((9, 20)));
    r.key("N");
    r.fill("firstX", "99999999");
    r.key("Escape");
    r.steps(2);
    assert_eq!(r.ed.world.selection.map(|a| (a.lo.y, a.hi.y)), y);
    assert!(!r.ed.marks.contains_key("bounds"));
}

#[test]
fn move_by_offset() {
    let mut r = floor();
    r.key("Ctrl+A");
    r.key("Ctrl+D");
    r.fill("moveY", "5");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.bounds(), Area::new(Pos::new(-8, 5, -8), Pos::new(8, 5, 8)));
    assert_eq!(r.ed.world.selection, Some(r.ed.world.bounds()));
    let steps = r.ed.world.history.len();
    r.key("Ctrl+D");
    r.fill("moveX", "99999999");
    r.key("Tab");
    r.key("Escape");
    r.key("Ctrl+D");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.history.len(), steps, "zero does nothing");
    r.key("Escape");
    r.key("Escape");
    dialogs_need_a_selection(&mut r);
}
fn dialogs_need_a_selection(r: &mut Robot) {
    r.ed.world.selection = None;
    strata::gui::dialogs::shift::open(&mut r.ed);
    assert_eq!(r.ed.toast_text(), Some("Select a region first  ·  V"));
    strata::gui::dialogs::gaps::open(&mut r.ed);
    assert_eq!(r.ed.toast_text(), Some("Select a region to control its empty cells"));
    assert!(!r.ed.dialogs.any());
}

#[test]
fn mirror_planes() {
    let mut r = floor();
    r.click("Build");
    r.click("Set mirror planes…");
    r.click("Mirror X");
    r.fill("mirrorPlaneX", "2.3");
    r.key("Enter");
    r.steps(2);
    let mirror = r.ed.tools.settings.mirror;
    assert_eq!((mirror.x, mirror.z, mirror.twice.x), (true, false, 5), "to the next half");
    r.click("Set mirror planes…");
    r.click("centerMirrors");
    r.click("Mirror Z");
    assert_ne!(r.ed.tools.settings.mirror, mirror, "the view shows it at once");
    r.key("Escape");
    r.steps(2);
    assert_eq!(r.ed.tools.settings.mirror, mirror, "and Cancel brings it back");
    r.click("mirrorAtX");
    r.click("mirrorAtZ");
    let mirror = r.ed.tools.settings.mirror;
    assert!(!mirror.x && mirror.z);
    r.ed.load(World::default(), None).unwrap();
    assert!(!r.ed.tools.settings.mirror.z, "another project starts without mirrors");
    r.step();
    r.click("Set mirror planes…");
    assert!(r.find("centerMirrors").is_none(), "nothing to center on");
}

#[test]
fn stacks() {
    let mut r = floor();
    select(&mut r, [-8, 0, -8], [8, 0, 8]);
    let count = r.ed.world.count;
    r.run_command("stackCopies");
    r.click("stackDirection");
    r.click("+Y");
    r.fill("stackCount", "2");
    r.fill("stackGap", "1");
    r.key("Enter");
    r.steps(2);
    assert!(!r.ed.dialogs.any(), "Enter in a number is Enter for the dialog");
    assert_eq!(r.ed.world.count, 3 * count);
    assert_eq!(r.ed.world.bounds().hi.y, 4);
    r.key("Ctrl+Z");
    assert_eq!(r.ed.world.count, count);

    // Outside of the world there is nothing to stack on.
    r.run_command("stackCopies");
    r.fill("stackCount", "1024");
    r.fill("stackGap", "10000");
    assert!(r.enabled("Stack"));
    r.key("Escape");
    r.key("Escape");
    r.ed.world.selection = Some(Area::new(Pos::new(LIMIT - 1, 0, 0), Pos::new(LIMIT, 0, 0)));
    r.run_command("stackCopies");
    assert!(!r.enabled("Stack"));
}

/// The roof of the cottage in the tutorial, from the profile to its eight copies.
#[test]
fn a_linked_roof_and_another_wood() {
    let mut w = World::default();
    w.begin("Profile");
    for z in 0..3 {
        w.put(Pos::new(0, 5 + z, z), block("minecraft:oak_stairs[facing=south]")).unwrap();
        w.put(Pos::new(0, 5 + z, 6 - z), block("minecraft:oak_stairs[facing=north,half=bottom]")).unwrap();
    }
    w.put(Pos::new(0, 8, 3), block("minecraft:oak_slab")).unwrap();
    w.commit();
    let mut r = opened(w);
    select(&mut r, [0, 5, 0], [0, 8, 6]);
    strata::gui::dialogs::stack::open(&mut r.ed, true);
    r.steps(2);
    r.fill("stackCount", "8");
    r.fill("sourceName", " ");
    assert!(!r.enabled("Stack"));
    r.fill("sourceName", " Roof profile ");
    r.click("Stack");
    r.wait();
    assert_eq!((r.ed.world.count, r.ed.world.parts.len()), (63, 1));
    let part = r.ed.world.parts[0].clone();
    assert_eq!((part.name.as_str(), part.copies.len()), ("Roof profile", 8));
    assert_eq!(r.ed.world.selection, Some(part.source));
    assert_eq!(r.ed.tab, Tab::Parts);
    assert_eq!(r.ed.toast_text(), Some("Source selected  ·  Review changes in Parts"));
    // The source keeps its name.
    r.ed.show_tab(Tab::Blocks);
    strata::gui::dialogs::stack::open(&mut r.ed, true);
    r.steps(2);
    assert!(!r.enabled("sourceName") && r.enabled("Stack"));
    r.key("Escape");

    r.ed.equip(block("minecraft:spruce_stairs"));
    r.key("Ctrl+R");
    r.wait();
    assert_eq!(r.ed.dialogs.top(), Some("replaceDialog"));
    r.fill("replaceFrom", "stairs[facing=south");
    r.key("Enter");
    assert_eq!(r.ed.dialogs.top(), Some("replaceDialog"), "Enter chose from the list");
    r.click("Match all states of this block");
    r.key("Enter");
    r.wait();
    assert_eq!(undone(&r), "Replace");
    let w = &r.ed.world;
    assert_eq!(w.get(Pos::new(0, 5, 0)).name(), "minecraft:spruce_stairs[facing=south]");
    assert_eq!(w.get(Pos::new(0, 5, 6)).base(), "minecraft:spruce_stairs");
    let changes = compare_copies(w, &w.parts[0], true).unwrap();
    assert_eq!((changes.replaced, changes.total()), (48, 48), "the copies wait for a review");
}

#[test]
fn replace_everywhere() {
    let mut r = floor();
    r.ed.equip(block("minecraft:oak_planks"));
    r.key("Ctrl+R");
    r.wait();
    r.click("replaceFromList");
    r.click("replaceFrom:minecraft:stone");
    r.click("Replace");
    r.wait();
    assert_eq!(r.ed.world.get(Pos::ZERO).name(), "minecraft:oak_planks");
    r.key("Ctrl+R");
    r.wait();
    assert!(!r.enabled("Replace"), "planks by planks changes nothing");
    r.fill("replaceFrom", "minecraft:oak_planks");
    assert!(r.find("replaceFrom:minecraft:oak_planks").is_some(), "the list is open");
    r.key("Tab");
    r.step();
    assert!(r.find("replaceFrom:minecraft:oak_planks").is_none(), "and does not cover the next control");
    r.fill("replaceFrom", "nothing like this");
    assert!(!r.enabled("Replace"));
    r.right_click("replaceFromList");
    assert!(!r.typing(), "the click took the keys from the field");
    r.key("Escape");
    assert_eq!(r.ed.dialogs.top(), Some("replaceDialog"), "Escape closed the list");
    r.key("Escape");
    r.step();
    assert!(!r.ed.dialogs.any());
    r.ed.load(World::default(), None).unwrap();
    r.key("Ctrl+R");
    r.wait();
    assert!(!r.ed.dialogs.any());
    assert_eq!(r.ed.toast_text(), Some("No blocks to replace"));
}

#[test]
fn material_mix() {
    let mut r = floor();
    r.key("Ctrl+A");
    r.ed.tools.hotbar =
        ["stone_bricks", "oak_door", "cobblestone", "sand", "dirt", "clay", "glass", "bricks", "ice"]
            .map(|n| block(&format!("minecraft:{n}")));
    r.ed.tools.slot = 0;
    r.run_command("materialMix");
    r.wait();
    assert_eq!(r.ed.dialogs.top(), Some("mixDialog"));
    assert!(!r.enabled("mixWeight2"), "a door is two blocks");
    r.fill("mixWeight1", "3");
    r.fill("mixWeight3", "1");
    r.fill("mixSeed", "42");
    r.wait();
    let mut expected = r.ed.world.snapshot();
    let mut mix = Mix { items: r.ed.tools.hotbar, seed: 42, ..Mix::default() };
    (mix.weights[0], mix.weights[2]) = (3, 1);
    expected.begin("Mix");
    let outcome = apply_mix(&mut expected, r.ed.world.bounds(), &mix).unwrap();
    assert_eq!(outcome.changed, 289);
    r.click("Apply mix");
    r.wait();
    assert_eq!(undone(&r), "Material mix");
    let same = |p| r.ed.world.get(p) == expected.get(p);
    assert!(r.ed.world.bounds().cells().all(same), "the preview is what comes out");

    // Shuffle gives another pattern, and a source limits what changes.
    r.run_command("materialMix");
    r.wait();
    r.click("Shuffle");
    r.fill("mixSource", "cobble");
    r.key("Enter");
    r.wait();
    r.click("Apply mix");
    r.wait();
    assert!(r.ed.world.bounds().cells().all(|p| r.ed.world.get(p).base() == "minecraft:stone_bricks"));
    select(&mut r, [0, 9, 0], [1, 9, 1]);
    r.run_command("materialMix");
    r.wait();
    assert_eq!(r.ed.toast_text(), Some("No blocks in this selection"));
}

#[test]
fn placement_instructions() {
    let mut r = floor();
    select(&mut r, [0, 0, 0], [1, 2, 1]);
    for (button, clear) in [("Clear gaps", 8), ("Leave gaps untouched", 0)] {
        r.run_command("placementInstructions");
        r.wait();
        assert_eq!(r.ed.dialogs.top(), Some("intentDialog"));
        r.click(button);
        r.wait();
        let area = r.ed.world.selection.unwrap();
        assert_eq!(strata_core::intent::clear_count(&r.ed.world, area).unwrap(), clear);
        assert_eq!(undone(&r), "Placement instructions");
    }
    let steps = r.ed.world.history.len();
    r.run_command("placementInstructions");
    r.wait();
    r.key("Enter");
    r.wait();
    assert_eq!(r.ed.world.history.len(), steps, "Enter is Cancel here");
}

/// A viaduct over the dirt of a surveyed site.
#[test]
fn place_by_coordinates() {
    let viaduct = example("Suncrest Viaduct");
    let mut survey = World::default();
    survey.begin("Site");
    for p in Area::new(Pos::new(25, 61, 6), Pos::new(35, 61, 6)).cells() {
        survey.put(p, block("minecraft:dirt")).unwrap();
    }
    survey.commit();
    let mut site = World::default();
    let anchor = survey.bounds().lo;
    strata_core::survey::attach_survey(&mut site, &survey, anchor, 0).unwrap();
    let mut r = opened(site);
    let area = viaduct.selection.unwrap_or_else(|| viaduct.bounds());
    r.ed.tools.clipboard = Arc::new(Clip::copy(&viaduct, area, true).unwrap());
    r.ed.tools.settings.include_parts = true;
    r.ed.choose_tool(Tool::Paste);
    r.steps(2);
    r.click("placeByCoordinates");
    for (name, at) in [("pasteX", "0"), ("pasteY", "61"), ("pasteZ", "0")] {
        r.fill(name, at);
    }
    // Enter right after typing waits for the numbers of this place.
    r.key("Enter");
    r.wait();
    r.wait();
    assert_eq!(r.ed.dialogs.top(), Some("siteReview"), "blocks of the site are asked about");
    assert_eq!(r.ed.world.count, 13344);
    r.click("Apply to proposal");
    r.wait();
    assert!(!r.ed.dialogs.any());
    let w = &r.ed.world;
    assert_eq!((w.count, w.parts.len()), (13344, 4));
    assert_eq!(w.selection.map(|a| a.lo), Some(Pos::new(0, 61, 0)));
    assert_eq!((r.ed.tools.tool(), undone(&r)), (Tool::Select, "Place by coordinates"));
    r.key("Ctrl+Z");
    assert_eq!((r.ed.world.count, r.ed.world.parts.len()), (0, 0), "one step back");
}

#[test]
fn nothing_goes_above_the_clip_plane() {
    let mut r = floor();
    r.key("Ctrl+A");
    r.key("Ctrl+C");
    r.ed.tools.planes.origin.y = 4;
    r.ed.tools.planes.cut = true;
    r.ed.choose_tool(Tool::Paste);
    r.steps(2);
    r.click("placeByCoordinates");
    r.fill("pasteY", "5");
    r.wait();
    assert!(!r.enabled("Place"));
    r.fill("pasteY", "4");
    r.wait();
    assert!(r.enabled("Place"));
    r.fill("pasteX", "99999999");
    r.key("Tab");
    r.wait();
    r.click("Place");
    r.wait();
    assert_eq!(r.ed.world.bounds().hi, Pos::new(LIMIT, 4, r.ed.world.bounds().hi.z));
}

/// Every dialog fits into the smallest window, with everything in it.
#[test]
fn dialogs_fit() {
    let mut r = smallest();
    let mut w = World::default();
    w.begin("Odd");
    let states = ["stone", "oak_stairs[facing=north,half=top,shape=outer_left,waterlogged=true]", "glass"];
    for (i, state) in states.iter().enumerate() {
        w.put(Pos::new(-LIMIT + i as i32, LIMIT - 1, 0), block(&format!("minecraft:{state}"))).unwrap();
    }
    w.commit();
    r.ed.load(w, None).unwrap();
    r.key("Ctrl+A");
    r.key("Ctrl+C");
    // Nothing has more rows of properties than this.
    let most = strata_core::block::registry().iter().max_by_key(|(_, options)| options.len());
    let (path, options) = most.expect("blocks");
    assert!(options.len() > 5);
    r.ed.equip(block(&format!("minecraft:{path}")));
    r.steps(2);
    use strata::gui::dialogs;
    let all: [(&str, fn(&mut strata::gui::Editor)); 10] = [
        ("stateDialog", dialogs::state::open),
        ("palettesDialog", dialogs::palettes::open),
        ("replaceDialog", dialogs::replace::open),
        ("stackDialog", |ed| dialogs::stack::open(ed, true)),
        ("boundsDialog", dialogs::bounds::open),
        ("moveDialog", dialogs::shift::open),
        ("mirrorDialog", dialogs::mirror::open),
        ("mixDialog", dialogs::mix::open),
        ("pasteAtDialog", dialogs::paste_at::open),
        ("intentDialog", dialogs::gaps::open),
    ];
    for (name, open) in all {
        open(&mut r.ed);
        r.wait();
        assert_eq!(r.ed.dialogs.top(), Some(name));
        let place = r.place(name);
        assert!(place.width() <= 948.0 && place.height() <= 610.0, "{name} is {place}");
        assert!(place.min.y >= 0.0 && place.max.y <= 670.0, "{name} is at {place}");
        picture(&mut r, &format!("smallest-{name}"));
        r.key("Escape");
        r.steps(2);
        assert!(!r.ed.dialogs.any(), "{name} closes with Escape");
        assert!(r.ed.marks.is_empty(), "{name} leaves outlines behind");
    }
}

/// A dialog opens with its first field ready, and Tab goes from field to field.
#[test]
fn typing_starts_at_once() {
    let mut r = floor();
    r.key("Ctrl+A");
    r.key("Ctrl+D");
    r.text("7");
    r.key("Tab");
    r.text("2");
    r.key("Tab");
    r.text("-4");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.bounds().lo, Pos::new(-1, 2, -12));
    r.key("N");
    r.text("3");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.selection.map(|a| a.lo.x), Some(3));
    r.run_command("stackCopies");
    r.text("2");
    r.key("Enter");
    r.steps(2);
    assert_eq!(r.ed.world.bounds().hi.x, 15 + 2 * 13);
    r.ed.equip(block("minecraft:dirt"));
    r.key("Ctrl+R");
    r.wait();
    r.text("sto");
    r.key("Tab");
    r.click("Replace");
    r.wait();
    assert!(r.ed.world.get(Pos::new(3, 2, -4)).name() == "minecraft:dirt");
}
