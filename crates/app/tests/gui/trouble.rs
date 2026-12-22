//! What must not cost any work: errors of the program, of the graphics card and of files.

use super::{floor, picture, robot};
use egui::PointerButton;
use serde_json::json;
use strata::gui::Editor;
use strata::gui::settings::Store;
use strata_core::{Area, Pos, Tag, World, block};

#[test]
fn an_error_of_the_program_leaves_a_copy() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = floor();
    r.ed.keep_copies(folder.path());
    assert_eq!(r.ed.rescue(), "All your work was saved.");
    assert!(std::fs::read_dir(folder.path()).expect("a folder").next().is_none());
    let above = Pos::new(0, 1, 0);
    r.ed.world.edit("One", |w| w.put(above, block("gold_block"))).expect("an edit");
    // In the middle of a stroke.
    r.ed.world.begin("Half");
    r.ed.world.put(above + Pos::Y, block("dirt")).expect("a block");
    assert_eq!(r.ed.rescue(), "Your work was kept. Start Strata again to get it back.");
    drop(r);

    let mut r = robot();
    r.ed.keep_copies(folder.path());
    r.ed.offer_recovery();
    r.steps(3);
    assert_eq!(r.ed.dialogs.top(), Some("recovery"));
    r.click("Recover");
    r.wait();
    assert_eq!(r.ed.world.get(above), block("gold_block"));
    assert!(r.ed.world.get(above + Pos::Y).is_air() && r.ed.modified());

    let file = folder.path().join("no folder");
    std::fs::write(&file, "").expect("a file");
    r.ed.keep_copies(file);
    assert_eq!(r.ed.rescue(), "Your last changes could not be kept.");
}

/// The driver was replaced under way. The next card shows the same.
#[test]
fn another_graphics_card() {
    let mut r = robot();
    r.ed.open_example("exampleShop");
    r.wait();
    r.key("Ctrl+R");
    r.wait();
    let Some(before) = picture(&mut r, "card-before") else { return };
    r.lose_card();
    let after = picture(&mut r, "card-after").expect("a picture");
    assert!(before == after, "something was not drawn again");
    r.key("Esc");
    r.click_at(super::part(&r, 0.5, 0.5), PointerButton::Secondary);
    r.lose_card();
    r.steps(5);
}

/// More than a card can hold at once.
#[test]
fn thousands_of_signs() {
    let mut r = floor();
    let sign = |i: i32| {
        let text = Tag::map([("messages", Tag::list(vec![Tag::from(i.to_string()); 4]))]);
        Tag::map([("id", "minecraft:sign".into()), ("front_text", text)])
    };
    let made = r.ed.world.edit("Signs", |w| {
        let mut cells = Area::new(Pos::new(0, 1, 0), Pos::new(49, 1, 44)).cells().enumerate();
        cells.try_for_each(|(i, p)| w.put_with(p, block("oak_sign"), Some(sign(i as i32).into())))
    });
    made.expect("signs");
    if picture(&mut r, "signs").is_none() {
        return;
    }
    assert_eq!(r.ed.warnings, [strata_picture::furnish::TOO_MANY]);
    r.ed.undo(false);
    r.wait();
    picture(&mut r, "no-signs");
    assert!(r.ed.warnings.is_empty());
}

/// Written by hand, by another program or by a version to come.
#[test]
fn settings_with_nonsense() {
    let keys = "sound agents assist/provider favorites hotbar hotbarPalettes camera/mode camera/mouseSensitivity \
                camera/flightSpeed camera/fieldOfView placement/autoOrient placement/connect placement/pair \
                reduceMotion lastDirectory saveFolder exportFolder";
    let values = [
        json!(null),
        json!(true),
        json!(-1),
        json!(1e300),
        json!(i64::MAX),
        json!("ß\u{0}\u{202e}/..\\"),
        json!([]),
        json!(["minecraft:stone[", "", "air", 7]),
        json!(vec!["stone"; 5000]),
        json!({"": [], "a/b\n": vec!["stone"; 8], "x": vec!["minecraft:oak_door[half=no]"; 9], "y": 3}),
    ];
    for value in values {
        let mut store = Store::default();
        keys.split_whitespace().for_each(|key| store.set(key, value.clone()));
        let mut r = robot();
        let settings = Editor::new(super::assets(), store);
        assert!(settings.tools.hotbar.iter().all(|id| !id.is_air()), "{value}");
        (r.ed.settings, r.ed.tools) = (settings.settings, settings.tools);
        for command in ["savedPalettes", "cameraSettings", "openAssist", "localAgent", "teamReview"] {
            r.run_command(command);
            r.steps(3);
            r.key("Esc");
        }
        for command in ["openProject", "saveProjectAs", "exportLitematic", "placementSounds"] {
            r.run_command(command);
        }
        r.click("Blocks");
        r.click("favorites");
        r.steps(3);
        r.wait();
        assert_eq!(r.ed.dialogs.top(), None, "{value}");
    }
}

/// Blocks in all eight corners of what is allowed, and commands that would go beyond.
#[test]
fn the_edge_of_the_world() {
    const FAR: i32 = strata_core::LIMIT;
    let mut r = robot();
    let mut w = World { title: "Corners".into(), ..World::default() };
    for corner in Area::new(Pos::ZERO, Pos::ONE).cells() {
        w.put(corner * 2 * FAR - FAR, block("oak_fence")).expect("a corner");
    }
    r.ed.load(w, None).expect("a project");
    r.wait();
    picture(&mut r, "corners");
    let all = Area::new(Pos::splat(-FAR), Pos::splat(FAR));
    for area in [
        all,
        Area::new(Pos::splat(FAR - 1), Pos::splat(FAR)),
        Area::new(Pos::splat(-FAR), Pos::splat(1 - FAR)),
    ] {
        r.ed.with(|tools, cx| tools.select(cx.world, Some(area)));
        for keys in
            ["F", "R", "X", "Z", "Up", "Down", "Left", "Right", "PageUp", "PageDown", "Ctrl+C", "V", "B"]
        {
            r.key(keys);
            r.steps(2);
            if r.ed.dialogs.any() {
                r.key("Esc");
            }
        }
        let commands = "selectionBounds moveByOffset stackCopies radialCopies materialMix sculptTerrain \
                        resizeArchitecture placementInstructions materialList checkBuild layerGuide frameView \
                        topView rightView planeXY setClip exportSelectionLitematic";
        for command in commands.split_whitespace() {
            r.run_command(command);
            r.steps(3);
            r.wait();
            while r.ed.dialogs.any() {
                r.key("Esc");
            }
        }
        r.click_at(super::part(&r, 0.5, 0.5), PointerButton::Primary);
        r.steps(2);
        r.wait();
        while !r.ed.world.history.is_empty() {
            r.ed.undo(false);
        }
    }
    picture(&mut r, "corners-near");
    assert_eq!(r.ed.world.count, 8);
}

/// Texts as long as a file can hold, with characters of all kinds, wherever a text can be.
#[test]
fn texts_without_end() {
    let odd = "\u{202e}ß\u{0}\n\u{1f469}\u{200d}\u{1f680}\u{301}\u{e000}عربي漢字<b>%s{}\t\\/:*?\"|";
    let long = odd.repeat(40_000 / odd.len());
    let text = || Tag::from(long.as_str());
    let front = Tag::map([("messages", Tag::list(vec![text(); 4])), ("color", text())]);
    let item = Tag::map([("id", text()), ("Slot", Tag::Byte(1)), ("count", 5.into())]);
    let items = Tag::list(vec![item.clone(), item]);
    let feet = Tag::list([0.5, 1.0, 2.5].map(Tag::Double).to_vec());
    let mut w =
        World { title: long.clone(), author: long.clone(), description: long.clone(), ..World::default() };
    let blocks = [
        ("oak_sign", Tag::map([("id", "minecraft:sign".into()), ("front_text", front)])),
        ("chest", Tag::map([("id", "minecraft:chest".into()), ("CustomName", text()), ("Items", items)])),
    ];
    for (x, (name, data)) in (0..).zip(blocks) {
        w.put_with(Pos::new(x, 1, 0), block(name), Some(data.into())).expect("a block");
    }
    let stand = [("id", "minecraft:armor_stand".into()), ("CustomName", text()), ("Pos", feet)];
    w.entities_mut().push(Tag::map(stand));
    let bytes = strata_core::format::project_bytes(&w).expect("a file");
    let w = strata_core::format::load_bytes(&bytes).expect("the same");
    assert_eq!(w.title, long);
    let mut r = robot();
    r.ed.load(w, None).expect("a project");
    r.wait();
    picture(&mut r, "texts");
    let commands = "saveProjectAs exportLitematic projectDetails selectAll materialList placementInstructions \
                    checkBuild layerGuide detailTool openParts savePart teamReview siteChanges \
                    constructionPhases compareAlternatives reviewRevisions constructionProgress openAssist \
                    replaceMaterial styleLibrary modeling furnishings";
    for command in commands.split_whitespace() {
        r.run_command(command);
        r.steps(3);
        r.wait();
        while r.ed.dialogs.any() {
            r.key("Esc");
        }
    }
    assert!(r.asked_files().iter().all(|(_, _, name)| name.chars().count() < 160));
    assert_eq!((r.ed.world.title.as_str(), r.ed.world.count), (long.as_str(), 2));
}
