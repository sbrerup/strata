//! Nobody loses work: files that others write too, copies after a crash, and every way out.

use super::{floor, robot};
use std::path::{Path, PathBuf};
use strata::gui::Robot;
use strata::gui::editor::WindowAction;
use strata_core::format::{load_file, save_project};
use strata_core::recovery::{Origin, Recovery};
use strata_core::{Pos, Tag, World, block};

const TOP: Pos = Pos::new(0, 5, 0);

fn place(r: &mut Robot, name: &str) {
    r.ed.apply("Place", |w| w.put(TOP, block(name)));
    r.steps(2);
}
fn open(r: &mut Robot, file: &Path) {
    r.ed.open_path(file.into(), false);
    r.wait();
}
fn house(name: &str) -> World {
    let mut w = World { title: "House".into(), ..World::default() };
    w.put(TOP, block(name)).expect("a block");
    w
}
fn top(file: &Path) -> strata_core::Id {
    load_file(file).expect("a project").world.get(TOP)
}

#[test]
fn a_file_that_someone_else_saved() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    save_project(&house("stone"), &file).expect("a file");
    let mut r = robot();
    open(&mut r, &file);
    place(&mut r, "gold_block");
    // The same content written again is no change.
    save_project(&house("stone"), &file).expect("a file");
    r.key("Ctrl+S");
    r.wait();
    assert!(!r.ed.dialogs.any() && !r.ed.modified() && top(&file) == block("gold_block"));

    save_project(&house("dirt"), &file).expect("a file");
    place(&mut r, "glass");
    r.key("Ctrl+S");
    r.wait();
    assert_eq!((r.ed.dialogs.top(), top(&file)), (Some("changedDialog"), block("dirt")));
    r.key("Escape");
    r.steps(2);
    assert!(r.ed.modified() && top(&file) == block("dirt"), "nothing was replaced");
    // Closing goes on after the copy is saved.
    let copy = folder.path().join("House (copy).strata");
    r.answer_file(Some(copy.clone()));
    r.ed.quit();
    r.steps(3);
    r.click("Save");
    r.wait();
    assert!(r.ed.actions.is_empty());
    r.key("Enter");
    r.wait();
    assert_eq!(r.asked_files().last().expect("a file dialog").2, "House (copy).strata");
    assert_eq!((top(&file), top(&copy)), (block("dirt"), block("glass")));
    assert_eq!(std::mem::take(&mut r.ed.actions), [WindowAction::Close]);

    save_project(&house("dirt"), &copy).expect("a file");
    place(&mut r, "sand");
    r.key("Ctrl+S");
    r.wait();
    r.click("Replace the file");
    r.wait();
    assert!(!r.ed.dialogs.any() && !r.ed.modified() && top(&copy) == block("sand"));
    // A file that is gone is simply written again.
    std::fs::remove_file(&copy).expect("a file");
    place(&mut r, "clay");
    r.key("Ctrl+S");
    r.wait();
    assert!(!r.ed.dialogs.any() && top(&copy) == block("clay"));
}

#[test]
fn a_file_that_cannot_be_written() {
    let folder = tempfile::tempdir().expect("a folder");
    let gone = folder.path().join("gone");
    let (file, other) = (gone.join("House.strata"), folder.path().join("House.strata"));
    std::fs::create_dir(&gone).expect("a folder");
    save_project(&house("stone"), &file).expect("a file");
    let mut r = robot();
    open(&mut r, &file);
    place(&mut r, "gold_block");
    std::fs::remove_dir_all(&gone).expect("a folder");
    r.ed.quit();
    r.steps(3);
    r.click("Save");
    r.wait();
    assert_eq!((r.ed.dialogs.top(), r.ed.modified()), (Some("notSavedDialog"), true));
    r.answer_file(Some(other.clone()));
    r.click("Save elsewhere…");
    r.wait();
    assert_eq!((r.ed.modified(), top(&other)), (false, block("gold_block")));
    assert_eq!(r.ed.actions, [WindowAction::Close]);
}

#[test]
fn closing_while_a_file_is_written_or_read() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    let mut r = floor();
    place(&mut r, "stone");
    r.answer_file(Some(file.clone()));
    r.ed.save(false);
    while !r.ed.document.saving {
        r.step();
    }
    r.ed.quit();
    assert!(r.ed.actions.is_empty());
    r.wait();
    assert_eq!(std::mem::take(&mut r.ed.actions), [WindowAction::Close], "once it is written");
    assert_eq!(top(&file), block("stone"));

    // Nothing can be done to a project that is about to be replaced.
    r.ed.open_path(file, false);
    assert_eq!(r.ed.dialogs.top(), Some("openingDialog"));
    let before = r.ed.projects;
    r.ed.quit();
    r.wait();
    assert_eq!((r.ed.dialogs.any(), r.ed.projects), (false, before), "Esc and the cross stop it");
}

/// A chest with bread in it. Taking it away asks first.
const CHEST: Pos = Pos::new(3, 5, 0);
fn stocked() -> World {
    let mut w = house("stone");
    let bread = Tag::map([("id", "minecraft:bread".into()), ("Slot", Tag::Byte(0)), ("count", 5.into())]);
    let data = Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![bread]))]);
    w.put_with(CHEST, block("chest"), Some(data.into())).expect("a chest");
    w
}
fn break_chest(r: &mut Robot) {
    r.ed.apply("Place", |w| w.put(CHEST, block("dirt")));
    assert_eq!(r.ed.dialogs.top(), Some("detailLossDialog"));
}

/// The window takes input until the file dialog of the system is there. An edit from that
/// moment that still waits for an answer is not in the file.
#[test]
fn an_edit_that_waits_for_an_answer_is_not_saved() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    for answer in ["Cancel", "Remove details"] {
        let mut r = robot();
        r.ed.load(stocked(), None).expect("a project");
        r.steps(3);
        r.answer_file(Some(file.clone()));
        r.ed.save(true);
        break_chest(&mut r);
        r.wait();
        let saved = load_file(&file).expect("a project").world;
        assert_eq!(saved.get(CHEST), block("chest"), "nobody has agreed yet");
        assert!(saved.tile(CHEST).is_some() && r.ed.dialogs.top() == Some("detailLossDialog"));
        r.click(answer);
        let (now, kept) = (r.ed.world.get(CHEST), answer == "Cancel");
        assert_eq!((now == block("chest"), r.ed.modified()), (kept, !kept), "{answer}");
    }
    // Closing waited for the file, but somebody went on with the build.
    let mut r = robot();
    open(&mut r, &file);
    r.ed.save(false);
    r.ed.quit();
    break_chest(&mut r);
    r.wait();
    assert!(r.ed.actions.is_empty() && r.ed.dialogs.any(), "the question is still open");
}

/// Work goes on while a file is written, and Ctrl+S then is not forgotten.
#[test]
fn building_while_a_file_is_written() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    save_project(&house("stone"), &file).expect("a file");
    let mut r = robot();
    open(&mut r, &file);
    place(&mut r, "gold_block");
    r.ed.save(false);
    assert!(r.ed.document.saving);
    r.ed.apply("Place", |w| w.put(TOP, block("glass")));
    r.wait();
    assert_eq!((r.ed.modified(), top(&file)), (true, block("gold_block")), "only that moment is saved");
    r.ed.save(false);
    r.ed.apply("Place", |w| w.put(TOP, block("clay")));
    r.ed.save(false);
    r.wait();
    assert_eq!((r.ed.modified(), top(&file)), (false, block("clay")));
}

/// Every request to save counts, also those that come while a file is written.
#[test]
fn saving_again_and_elsewhere_while_a_file_is_written() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    for again in [false, true] {
        let copy = folder.path().join(format!("Copy {again}.strata"));
        save_project(&house("stone"), &file).expect("a file");
        let mut r = robot();
        open(&mut r, &file);
        place(&mut r, "gold_block");
        r.ed.save(false);
        r.ed.apply("Place", |w| w.put(TOP, block("glass")));
        if again {
            r.ed.save(false);
        }
        r.answer_file(Some(copy.clone()));
        r.ed.save(true);
        assert!(r.ed.document.saving && !r.ed.choosing, "one after the other");
        r.wait();
        assert_eq!(top(&file), block(if again { "glass" } else { "gold_block" }));
        assert_eq!((r.asked_files().len(), copy.exists()), (1, true), "asked for the copy");
        assert_eq!((top(&copy), r.ed.modified()), (block("glass"), false));
        assert_eq!(r.ed.document.path.as_deref(), Some(&*copy));
    }
}

/// Ctrl+S while a file is written still counts when a later edit asks something.
#[test]
fn saving_again_before_an_edit_that_asks() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("House.strata");
    save_project(&stocked(), &file).expect("a file");
    let mut r = robot();
    open(&mut r, &file);
    place(&mut r, "gold_block");
    r.ed.save(false);
    r.ed.apply("Place", |w| w.put(TOP, block("glass")));
    r.ed.save(false);
    break_chest(&mut r);
    r.wait();
    let saved = load_file(&file).expect("a project").world;
    assert_eq!((saved.get(TOP), saved.get(CHEST)), (block("glass"), block("chest")));
    r.click("Cancel");
    assert!(!r.ed.modified());
}

/// Every way to another project, and out of the program, with every answer.
#[test]
fn no_way_out_without_a_question() {
    type Way = fn(&mut Robot, &Path);
    let ways: [(&str, Way); 5] = [
        ("new", |r, _| r.ed.new_project()),
        ("example", |r, _| r.ed.open_example("exampleShop")),
        ("open", |r, other| r.ed.open_path(other.into(), false)),
        ("drop", |r, other| r.ed.drop_file(other.into())),
        ("quit", |r, _| r.ed.quit()),
    ];
    let folder = tempfile::tempdir().expect("a folder");
    let (file, other) = (folder.path().join("House.strata"), folder.path().join("Other.strata"));
    save_project(&house("dirt"), &other).expect("a file");
    for (name, way) in ways {
        for answer in ["Cancel", "Discard", "Save"] {
            save_project(&house("stone"), &file).expect("a file");
            let mut r = robot();
            open(&mut r, &file);
            place(&mut r, "gold_block");
            let before = r.ed.projects;
            way(&mut r, &other);
            r.steps(3);
            assert_eq!(r.ed.dialogs.top(), Some("unsavedDialog"), "{name}");
            r.click(answer);
            r.wait();
            let saved = block(if answer == "Save" { "gold_block" } else { "stone" });
            assert_eq!(top(&file), saved, "{name}, {answer}");
            if answer == "Cancel" {
                assert_eq!((r.ed.projects, r.ed.modified()), (before, true), "{name}");
                assert_eq!(r.ed.world.get(TOP), block("gold_block"), "{name}");
            } else if name != "quit" {
                assert_eq!((r.ed.projects, r.ed.modified()), (before + 1, false), "{name}, {answer}");
            }
        }
    }
    // The other file turns out to be damaged. What was open is still there, and still not saved.
    std::fs::write(&other, "not a project").expect("a file");
    let mut r = robot();
    open(&mut r, &file);
    place(&mut r, "clay");
    r.ed.drop_file(other);
    r.steps(3);
    r.click("Discard");
    r.wait();
    assert_eq!((r.ed.modified(), r.ed.world.get(TOP)), (true, block("clay")));
}

/// A minimized window is closed from the taskbar. Nobody sees what it asks until it is shown.
#[test]
fn closing_a_window_that_nobody_sees() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut r = floor();
    assert!(!r.ed.quit_unseen(), "nothing to ask");
    assert_eq!(std::mem::take(&mut r.ed.actions), [WindowAction::Close]);
    place(&mut r, "stone");
    for _ in 0..2 {
        assert!(r.ed.quit_unseen(), "the window has to be shown");
        r.steps(3);
        assert_eq!(r.ed.dialogs.top(), Some("unsavedDialog"), "nobody has answered");
    }
    r.key("Escape");
    r.steps(2);
    r.answer_file(Some(folder.path().join("House.strata")));
    r.ed.save(false);
    while !r.ed.document.saving {
        r.step();
    }
    assert!(!r.ed.quit_unseen() && r.ed.actions.is_empty());
    while r.ed.workers.busy() || r.ed.document.saving {
        r.ed.unseen();
    }
    assert_eq!(r.ed.actions, [WindowAction::Close], "once it is written, without a frame");
}

/// Another project must not get in the way of a file that is being chosen for this one.
#[test]
fn a_file_dropped_while_another_is_chosen() {
    let folder = tempfile::tempdir().expect("a folder");
    let (file, other) = (folder.path().join("House.strata"), folder.path().join("Other.strata"));
    save_project(&house("dirt"), &other).expect("a file");
    let mut r = floor();
    place(&mut r, "gold_block");
    let before = r.ed.projects;
    r.answer_file(Some(file.clone()));
    r.ed.save(true);
    assert!(r.ed.choosing);
    r.ed.drop_file(other);
    assert!(!r.ed.dialogs.any());
    r.wait();
    assert_eq!((r.ed.projects, top(&file)), (before, block("gold_block")));
}

/// The window takes keys until the file dialog of the system is there.
#[test]
fn one_file_dialog_at_a_time() {
    let mut r = floor();
    r.ed.choose_project(false);
    r.ed.choose_project(false);
    r.wait();
    assert_eq!(r.asked_files().len(), 1);
    place(&mut r, "stone");
    r.ed.save(false);
    r.ed.save(false);
    r.wait();
    assert_eq!((r.asked_files().len(), r.ed.choosing), (2, false), "a new one once the first is gone");
}

/// What a run that ended without closing leaves behind.
fn left_behind(folder: &Path, w: &World, origin: &Origin) {
    let mut recovery = Recovery::new(folder);
    recovery.update(w, origin, true);
    assert_eq!(recovery.wait(), None);
}
fn copies(folder: &Path) -> usize {
    let files = folder.read_dir().expect("a folder").map(|e| e.expect("a file").path());
    files.filter(|p| p.extension().is_some_and(|e| e == "strata")).count()
}

#[test]
fn work_of_a_run_that_ended() {
    let folder = tempfile::tempdir().expect("a folder");
    let kept = folder.path().join("copies");
    let file = folder.path().join("House.strata");
    let stamp = save_project(&house("stone"), &file).expect("a file");
    let origin = Origin { path: file.to_str().expect("a path").into(), digest: Some(stamp.digest) };
    left_behind(&kept, &house("gold_block"), &origin);
    // Started with a file: the question comes when that file is open.
    let mut r = robot();
    r.ed.keep_copies(&kept);
    let other = folder.path().join("Other.strata");
    save_project(&house("dirt"), &other).expect("a file");
    r.ed.open_path(other, false);
    r.ed.recover = true;
    r.wait();
    assert_eq!((r.ed.dialogs.top(), r.ed.world.get(TOP)), (Some("recovery"), block("dirt")));
    r.key("Escape");
    r.steps(3);
    assert_eq!((r.ed.dialogs.any(), copies(&kept)), (false, 1), "kept for the next start");

    // Unsaved work of this run is not replaced without a question.
    place(&mut r, "glass");
    r.ed.recover = true;
    r.steps(4);
    r.click("Recover");
    assert_eq!(r.ed.dialogs.top(), Some("unsavedDialog"));
    r.click("Cancel");
    assert_eq!((r.ed.world.get(TOP), copies(&kept)), (block("glass"), 1));
    r.ed.recover = true;
    r.steps(4);
    r.click("Recover");
    r.click("Discard");
    r.steps(2);
    assert_eq!((r.ed.world.get(TOP), r.ed.document.path.as_deref()), (block("gold_block"), Some(&*file)));
    assert!(r.ed.modified() && copies(&kept) == 1, "protected until it is saved");
    // The file was saved again since the copy was made.
    save_project(&house("clay"), &file).expect("a file");
    r.key("Ctrl+S");
    r.wait();
    assert_eq!((r.ed.dialogs.top(), top(&file)), (Some("changedDialog"), block("clay")));
    r.click("Replace the file");
    r.wait();
    assert_eq!((r.ed.modified(), top(&file), copies(&kept)), (false, block("gold_block"), 0));
}

/// Copies of versions before this one do not say what the file held.
#[test]
fn an_old_copy_of_a_newer_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let kept = folder.path().join("copies");
    let file: PathBuf = folder.path().join("House.strata");
    left_behind(&kept, &house("gold_block"), &file.to_str().expect("a path").into());
    std::thread::sleep(std::time::Duration::from_millis(20));
    save_project(&house("clay"), &file).expect("a file");
    let mut r = robot();
    r.ed.keep_copies(&kept);
    r.ed.recover = true;
    r.steps(4);
    super::picture(&mut r, "recovery");
    r.click("Recover");
    r.key("Ctrl+S");
    r.wait();
    super::picture(&mut r, "changed");
    assert_eq!((r.ed.dialogs.top(), top(&file)), (Some("changedDialog"), block("clay")));
}
