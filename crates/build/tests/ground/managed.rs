use crate::*;
use std::sync::Arc;
use strata_build::managed::{Cell, EditCell, Owned, restore, store, write};
use strata_core::intent::Region;
use strata_core::{Tag, legal};

fn cell(id: Id, clear: bool) -> Cell {
    Cell { block: id, clear }
}

#[test]
fn records_keep_their_layout() {
    let new = EditCell { before: cell(Id::AIR, false), after: cell(stone(), false) };
    let owned = Owned::from_iter([(at(-1, 1, 1), new), (at(-1, 1, 0), new)]);
    let mut t = Tag::default();
    store(&mut t, &owned, &[stone()]).unwrap();
    let palette: Vec<_> = t.list_of("Palette").iter().filter_map(Tag::as_str).collect();
    assert_eq!(palette, ["minecraft:stone", "minecraft:air"]);
    let mut bytes = vec![0, 0];
    for z in [0, 1] {
        bytes.extend([255, 255, 255, 255, 0, 0, 0, 1, 0, 0, 0, z, 0, 1, 0, 0, 0]);
    }
    assert_eq!(t.get("Cells"), Some(&Tag::Bytes(bytes)));
    assert_eq!(restore(&t, 1).unwrap(), (vec![stone()], owned));

    // Partial states stay as they were written, and both flags survive.
    let stairs = block("oak_stairs[facing=north]");
    let cut = EditCell { before: cell(stairs, true), after: cell(Id::AIR, true) };
    let owned = Owned::from_iter([(at(29_999_999, -64, -30_000_000), cut)]);
    store(&mut t, &owned, &[]).unwrap();
    assert_eq!(t.list_of("Palette")[0].as_str(), Some("minecraft:oak_stairs[facing=north]"));
    assert_eq!(restore(&t, 0).unwrap().1, owned);
}
#[test]
fn damaged_records_are_refused() {
    let good = |bytes: Vec<u8>, palette: &[&str]| {
        let mut t = Tag::default();
        t.set("Palette", Tag::list(palette.iter().map(|n| (*n).into()).collect()));
        t.set("Cells", Tag::Bytes(bytes));
        t
    };
    let record = |x: i32, before: u8, after: u8, flags: u8| {
        let mut b = x.to_be_bytes().to_vec();
        b.extend([0; 8]);
        b.extend([0, before, 0, after, flags]);
        b
    };
    let names = ["minecraft:air", "minecraft:stone"];
    assert_eq!(restore(&good(record(5, 0, 1, 3), &names), 0).unwrap().1.len(), 1);
    assert_eq!(restore(&Tag::default(), 0).unwrap().1.len(), 0);
    let mut long = record(5, 0, 1, 0);
    long.push(0);
    for (t, profile) in [
        (good(record(5, 0, 2, 0), &names), 0),
        (good(record(5, 0, 1, 4), &names), 0),
        (good(record(30_000_001, 0, 1, 0), &names), 0),
        (good(long, &names), 0),
        (good(record(5, 0, 1, 0), &["minecraft:air", ""]), 0),
        (good(record(5, 0, 1, 0), &names), 1),
        (good(vec![0], &names), 1),
        (good(vec![0, 7], &names), 1),
        (good(vec![0; 2 * 4097], &names), 4097),
        (Tag::default(), 1),
    ] {
        assert_eq!(restore(&t, profile).unwrap_err().0, "Invalid generated cell record.");
    }
}
#[test]
fn a_later_survey_needs_a_removal() {
    let edit =
        EditCell { before: cell(Id::AIR, false), after: cell(block("oak_stairs[facing=north]"), false) };
    assert!(edit.baseline(block("oak_stairs[facing=north,half=bottom]").resolved()).clear);
    assert!(!edit.baseline(stone()).clear);
    assert!(!edit.baseline(Id::AIR).clear);
    let replaced = EditCell { before: cell(stone(), false), ..edit };
    assert_eq!(replaced.baseline(edit.after.block), replaced.before);
}

#[test]
fn writing_changes_only_the_given_cells() {
    let scene = Area::new(at(-20, -4, -20), at(40, 14, 20));
    let mut seed = 99;
    let mut w = World::default();
    // A wide region, a small one, a masked one and one that overlaps the first.
    w.intent.mark(Area::new(at(0, 0, 0), at(31, 9, 19)), true, "Site").unwrap();
    let mut regions = w.intent.regions.to_vec();
    regions.push(Region { name: "Small".into(), area: Area::new(at(-9, 0, 0), at(-6, 3, 3)), mask: None });
    let area = Area::new(at(-18, 2, -18), at(4, 6, 4));
    let mut mask = strata_core::intent::Bits::new(area.volume() as usize);
    (0..mask.len()).filter(|i| i % 3 == 0).for_each(|i| mask.set(i, true));
    regions.push(Region { name: "Holes".into(), area, mask: Some(Arc::new(mask)) });
    w.intent = regions.into();
    for round in 0..4 {
        let before = w.snapshot();
        let mut writes = Writes::default();
        for _ in 0..3000 {
            let size = scene.size();
            let mut axis = |n: i32| dice(&mut seed, n);
            let p = scene.lo + at(axis(size.x), axis(size.y), axis(size.z));
            let id = if dice(&mut seed, 2) == 0 { Id::AIR } else { stone() };
            assert!(legal(p));
            writes.insert(p, cell(id, dice(&mut seed, 2) == 0));
        }
        w.edit("Write", |w| write(w, &writes)).unwrap();
        for p in scene.grown(2).cells() {
            let old = cell(before.get(p), before.intent.clears(p));
            let now = cell(w.get(p), w.intent.clears(p));
            assert_eq!(now, writes.get(&p).copied().unwrap_or(old), "round {round}, {p}");
        }
        assert!(w.intent.regions.len() < 500, "one region for each section, not for each block");
        w.undo();
        assert_eq!(w.intent, before.intent);
        w.redo();
    }
}
#[test]
fn a_wide_cut_is_one_region_for_each_section() {
    let mut w = World::default();
    let area = Area::new(at(-16, 0, 0), at(15, 15, 31));
    let cut: Writes = area.cells().map(|p| (p, cell(Id::AIR, true))).collect();
    write(&mut w, &cut).unwrap();
    assert_eq!(w.intent.regions.len(), 4);
    assert!(w.intent.regions.iter().all(|r| r.name == "Grade" && r.area.volume() == 4096.0));
    let back: Writes = area.cells().map(|p| (p, cell(Id::AIR, false))).collect();
    write(&mut w, &back).unwrap();
    assert!(w.intent.is_empty());
}
