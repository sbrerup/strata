//! Checkpoints, approval, comparison and comments on the viaduct example.

use std::path::Path;
use std::time::UNIX_EPOCH;
use strata_core::format::{load_file, load_project, project_bytes};
use strata_core::parts::{move_parts, selection_bounds, transform_offset, transform_parts};
use strata_core::{Area, Id, Pos, Tag, Transform, World, block};
use strata_plan::revisions::*;

fn example(name: &str) -> World {
    load_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap().world
}
fn viaduct() -> World {
    let mut w = example("Suncrest Viaduct.strata");
    w.extensions = Default::default();
    w
}
fn view(selection: Option<Area>) -> SavedView {
    SavedView {
        target: [28.5, 15.0, 12.0],
        yaw: 1.5,
        pitch: 0.3,
        distance: 154.25,
        ortho: false,
        clip: true,
        shadows: true,
        grid: false,
        terrain: true,
        night: true,
        plane: Pos::new(3, 64, -9),
        axis: 1,
        palette: ["stone", "oak_log[axis=x]", "air", "glass", "dirt", "sand", "clay", "torch", "ice"]
            .map(block)
            .to_vec(),
        slot: 4,
        selection,
        client: Some(Client { version: "26.3".into(), pack: "Dark.zip".into(), pack_hash: "ab12".into() }),
    }
}
fn reopened(w: &World) -> World {
    load_project(&project_bytes(w).unwrap()).unwrap()
}
/// Move every block and part together, the way the move command does.
fn lift(w: &mut World, by: i32) {
    w.edit("Move", |w| {
        let area = selection_bounds(w);
        let mut cells = Vec::new();
        w.visit(area, |p, id| cells.push((p, id, w.tile(p).cloned())));
        cells.iter().try_for_each(|(p, ..)| w.put(*p, Id::AIR))?;
        move_parts(w, area, Pos::Y * by)?;
        cells.into_iter().try_for_each(|(p, id, tile)| w.put_with(p + Pos::Y * by, id, tile))
    })
    .unwrap();
}

#[test]
fn approve_change_and_restore() {
    let mut w = viaduct();
    let source = w.parts[0].source;
    w.edit("Note", |w| pin(w, Some(Area::at(source.lo)), "  Keep west pier\n")).unwrap();
    let id =
        w.edit("Approve revision", |w| checkpoint(w, "Bridge concept", true, &view(Some(source)))).unwrap();
    assert_eq!(approved_id(&w), Some(id.as_str()));
    let mut w = reopened(&w);
    let saved = revision_view(&w, &id).unwrap();
    assert_eq!(saved, view(Some(source)));

    lift(&mut w, 55);
    let pinned = pins(&w);
    assert_eq!((pinned.len(), pinned[0].area), (1, Area::at(source.lo + Pos::Y * 55)));
    assert_eq!((pinned[0].text.as_str(), pinned[0].revision.as_str()), ("Keep west pier", ""));
    let approved = approved_design(&w).unwrap().unwrap();
    assert!(!approved.extensions.contains_key("History") && approved.extensions.contains_key("Notes"));

    let moved = compare(&approved, &w).unwrap();
    assert!(moved.parts && moved.added > 0 && moved.added == moved.removed && !moved.is_same());
    assert_eq!(moved.samples.len(), SAMPLES);
    assert_eq!(moved.samples[0], {
        let mut lowest = Vec::new();
        approved.visit(approved.bounds(), |p, _| lowest.push(p));
        lowest.into_iter().min_by_key(|p| (p.y, p.z, p.x)).unwrap()
    });
    assert!(moved.samples.is_sorted_by_key(|p| (p.y, p.z, p.x)));

    w.edit("Restore revision", |w| restore(w, &id)).unwrap();
    assert!(compare(&approved, &w).unwrap().is_same() && w.parts == approved.parts);
    assert_eq!(
        (w.count, approved_id(&w), pins(&w)[0].area.lo),
        (approved.count, Some(id.as_str()), source.lo)
    );
    w.undo();
    assert_eq!(compare(&approved, &w).unwrap(), moved);
    w.redo();
    assert!(compare(&approved, &w).unwrap().is_same());

    let mut cleared = w.snapshot();
    cleared.intent.mark(Area::new(Pos::new(10, 50, 20), Pos::new(10, 50, 24)), true, "").unwrap();
    let clears = compare(&w, &cleared).unwrap();
    assert_eq!((clears.changed_intent, clears.is_same_build()), (5, false));
    assert_eq!(
        clears.summary(),
        "0 added   ·   0 changed   ·   0 removed   ·   5 clear instructions changed"
    );

    // A second checkpoint leaves the approval alone.
    let second = w.edit("Checkpoint", |w| checkpoint(w, "Review two", false, &view(None))).unwrap();
    let list = revisions(&w);
    assert_eq!((list.len(), &list[0].id, &list[0].parent), (2, &second, &id));
    assert_eq!((approved_id(&w), list[1].approved, list[0].approved), (Some(id.as_str()), true, false));
    assert!(list[1].label().ends_with("Z    Bridge concept    ✓ Approved"), "{}", list[1].label());
    let third = w.edit("Approve revision", |w| checkpoint(w, "Final", true, &view(None))).unwrap();
    let list = revisions(&w);
    assert_eq!((list[0].id == third, list[0].approved), (true, true));
    assert!(list[2].label().ends_with("Bridge concept    Previously approved"));
}
#[test]
fn a_checkpoint_made_in_the_background() {
    let mut w = viaduct();
    let snapshot = w.snapshot();
    let made = std::thread::spawn(move || Checkpoint::new(&snapshot, &"n".repeat(300), true, &view(None)));
    let made = made.join().unwrap().unwrap();
    let id = made.id.clone();
    w.edit("Approve revision", |w| {
        made.add(w);
        Ok(())
    })
    .unwrap();
    assert_eq!((approved_id(&w), revisions(&w)[0].name.len()), (Some(id.as_str()), 160));
    assert!(compare(&approved_design(&w).unwrap().unwrap(), &w).unwrap().is_same());
    w.undo();
    assert!(revisions(&w).is_empty() && approved_design(&w).unwrap().is_none());
}
#[test]
fn refusals_change_nothing() {
    let mut w = viaduct();
    let text = |e: strata_core::Error| e.0;
    let blank = w.edit("Checkpoint", |w| checkpoint(w, " \t", false, &view(None)));
    assert_eq!(blank.map_err(text).unwrap_err(), "Give this revision a name.");
    assert_eq!(
        restore(&mut w, "x").map_err(text).unwrap_err(),
        "Restore a checkpoint inside a project edit."
    );
    let lost = w.edit("Restore revision", |w| restore(w, "x"));
    assert_eq!(lost.map_err(text).unwrap_err(), "Unable to find the chosen revision.");
    let other = World::default();
    assert_eq!(adopt(&mut w, &other).map_err(text).unwrap_err(), "Restoring a revision requires an edit.");
    for (area, words) in [(None, "Here"), (Some(Area::at(Pos::ZERO)), "  ")] {
        let refused = w.edit("Pin comment", |w| pin(w, area, words));
        assert_eq!(refused.map_err(text).unwrap_err(), "Select a location and enter a comment.");
    }
    assert!(w.extensions.is_empty());
}
#[test]
fn damaged_views() {
    let good = view(Some(Area::at(Pos::ONE))).to_tag();
    assert_eq!(SavedView::from_tag(&good).unwrap(), view(Some(Area::at(Pos::ONE))));
    let with = |key: &str, value: Tag| {
        let mut bad = good.clone();
        bad.set(key, value);
        SavedView::from_tag(&bad).map_err(|e| e.0)
    };
    for (key, value) in [("X", f64::NAN), ("Distance", 3e8), ("Pitch", 1.6), ("Yaw", -2e6)] {
        assert_eq!(with(key, value.into()).unwrap_err(), "Invalid saved view.", "{key}");
    }
    let camera = "Invalid checkpoint camera or palette";
    assert_eq!(with("Axis", 3.into()).unwrap_err(), camera);
    assert_eq!(with("Distance", 0.0.into()).unwrap_err(), camera);
    assert_eq!(with("Palette", Tag::list(vec!["stone".into()])).unwrap_err(), camera);
    assert_eq!(with("Plane", Tag::default()).unwrap_err(), "Invalid project coordinate");
    assert_eq!(with("Slot", 12.into()).unwrap().slot, 8);
}
#[test]
fn what_a_view_was_made_with() {
    let (mut saved, here) = (view(None), Client { version: "26.3".into(), ..Client::default() });
    assert_eq!(
        saved.client_warning(&here).unwrap(),
        "Client preview differs · Check Java 26.3 and Dark.zip in View → Client preview"
    );
    assert_eq!(
        saved.summary(&here).unwrap(),
        "Saved view · Night · Java 26.3 · Dark.zip · Local resources differ"
    );
    saved.client = Some(here.clone());
    assert_eq!(saved.client_warning(&here), None);
    assert_eq!(saved.summary(&here).unwrap(), "Saved view · Night · Java 26.3 · Default");
    saved.client = None;
    assert_eq!((saved.client_warning(&here), saved.summary(&here)), (None, None));
}
#[test]
fn comments_follow_their_copy() {
    let mut w = viaduct();
    let copy = w.parts[0].copy_area(2);
    let next = w.parts[0].copy_area(3);
    w.edit("Pin comment", |w| pin(w, Some(copy), "Copy\n four")).unwrap();
    // The copy before it leaves the part, and this one moves.
    w.parts_mut()[0].detach(0);
    move_parts(&mut w, copy, Pos::Y * 52).unwrap();
    let mut w = reopened(&w);
    let found = pins(&w);
    assert_eq!(
        (found[0].area, found[0].caption().as_str()),
        (copy.moved(Pos::Y * 52), "Review   ·   Copy four")
    );
    assert_eq!(w.parts[0].copy_area(2), next, "the others stay");
    // A damaged id is not mistaken for that of a copy without one.
    let mut damaged = w.snapshot();
    let notes = damaged.extensions_mut().get_mut("Notes").unwrap();
    notes.get_mut(&found[0].id).unwrap().set("CopyId", 7);
    assert!(w.parts[0].copies.iter().any(|c| c.uid.is_none()));
    assert_eq!(pins(&damaged)[0].area, copy);
    // Without its part it stays where it was written.
    w.parts_mut().clear();
    assert_eq!(pins(&w)[0].area, copy);
    let Some(Tag::Map(_)) = w.extensions_mut().get_mut("Notes") else { panic!() };
    w.extensions_mut().get_mut("Notes").unwrap().set("broken", Tag::map([("Text", "?".into())]));
    assert_eq!(pins(&w).len(), 1, "a damaged one is left out");
}
#[test]
fn comments_turn_with_their_part() {
    for turn in [Transform::Rotate, Transform::MirrorX] {
        let mut w = viaduct();
        let source = w.parts[0].source;
        let corner = Area::new(source.lo, source.lo + Pos::new(1, 4, 0));
        w.edit("Pin comment", |w| pin(w, Some(corner), "Corner")).unwrap();
        let marker = |w: &World| pins(w)[0].area;
        let offset = transform_offset(&w, source, turn, Some(0)).unwrap();
        transform_parts(&mut w, source, turn, offset).unwrap();
        let (now, frame) = (marker(&w), w.parts[0].source);
        let expected = if turn == Transform::Rotate { Pos::new(1, 5, 2) } else { Pos::new(2, 5, 1) };
        assert!(frame.contains(now), "{now:?} in {frame:?}");
        assert_eq!(now.size(), expected);
        assert_eq!((now.lo.y, now.hi.x), (frame.lo.y, frame.hi.x), "the corner that turned to the east");
    }
}
#[test]
fn times_come_back() {
    let milliseconds = |iso| moment(iso).unwrap().duration_since(UNIX_EPOCH).unwrap().as_millis();
    assert_eq!(milliseconds("2026-12-17T23:42:15.177Z"), 1_797_550_935_177);
    assert_eq!(milliseconds("2024-02-29T00:00:00.001Z"), 1_709_164_800_001);
    assert!(moment(&timestamp()).unwrap().elapsed().unwrap().as_secs() < 60);
    for wrong in ["", "yesterday", "2026-12-17", "2026-13-17T23:42:15.177Z", "2026-12-17T2é:42:15.17Z"] {
        assert_eq!(moment(wrong), None, "{wrong}");
    }
}
#[test]
fn comparing_cells() {
    let mut a = World::default();
    let chest = |n: i32| Tag::map([("Items", Tag::list(vec![Tag::map([("count", n.into())])]))]);
    for (x, name) in [(0, "stone"), (1, "stone"), (2, "chest")] {
        a.put(Pos::new(x, 0, 0), block(name)).unwrap();
    }
    let mut b = a.snapshot();
    b.put(Pos::ZERO, Id::AIR).unwrap();
    b.put(Pos::X, block("dirt")).unwrap();
    b.put_with(Pos::new(2, 0, 0), block("chest"), Some(chest(4).into())).unwrap();
    b.put(Pos::new(0, 0, 99), block("glass")).unwrap();
    let mut seen = Vec::new();
    let found = compare_each(&a, &b, |p, change| seen.push((p, change))).unwrap();
    assert_eq!((found.added, found.removed, found.updated), (1, 1, 2));
    use CellChange::*;
    let expected = [(0, 0, Removed), (1, 0, Updated), (2, 0, Updated), (0, 99, Added)];
    assert_eq!(seen, expected.map(|(x, z, change)| (Pos::new(x, 0, z), change)));
    assert_eq!(cell_line(&a, &b, Pos::X), "1, 0, 0    minecraft:stone → minecraft:dirt");
    assert_eq!(
        cell_line(&a, &b, Pos::new(2, 0, 0)),
        "2, 0, 0    minecraft:chest    Slot 0    Empty  →  count=4"
    );
    // Objects count, but not protected areas, phases or comments.
    let mut c = a.snapshot();
    c.extensions_mut().insert("Phases".into(), Tag::default());
    assert!(compare(&a, &c).unwrap().is_same());
    c.entities_mut().push(Tag::map([("id", "minecraft:armor_stand".into())]));
    assert!(compare(&a, &c).unwrap().summary().ends_with("\nEntity data changed"));
}
/// An old file with an archive, comments left out and a survey under the design.
#[test]
fn the_furnished_shop() {
    let shop = example("Furnished Shop.strata");
    assert_eq!(reopened(&shop).extensions, shop.extensions, "archives keep every byte");
    let list = revisions(&shop);
    let labels: Vec<_> = list.iter().map(Revision::label).collect();
    let expected = [
        "2026-12-17T23:42:15.177Z    Two furnished bays    ✓ Approved",
        "2026-12-17T23:42:15.176Z    Oak display bay",
    ];
    assert_eq!(labels, expected);
    let approved = approved_design(&shop).unwrap().unwrap();
    assert!(compare(&approved, &shop).unwrap().is_same());
    let first = revision_design(&shop, &list[1].id).unwrap().unwrap();
    let grown = compare(&first, &shop).unwrap();
    assert_eq!(
        (first.count, grown.added, grown.updated, grown.removed, grown.objects),
        (34, 42, 26, 8, true)
    );
    let view = revision_view(&shop, &list[0].id).unwrap();
    assert_eq!((view.target, view.palette[0], view.night), ([8.5, 62.5, 5.0], block("stone_bricks"), false));

    let mut w = shop.snapshot();
    w.edit("Restore revision", |w| restore(w, &list[1].id)).unwrap();
    assert!(compare(&first, &w).unwrap().is_same() && w.count == 34);
    assert_eq!((w.extensions.get("History"), revisions(&w).len()), (shop.extensions.get("History"), 2));
    assert_eq!(w.extensions.get("Reconciliation"), shop.extensions.get("Reconciliation"));
    w.undo();
    assert!(w.extensions == shop.extensions && compare(&shop, &w).unwrap().is_same());
}
