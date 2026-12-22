//! Files of all three kinds, also those written by the previous version of Strata.

use std::path::PathBuf;
use std::sync::Arc;
use strata_core::format::*;
use strata_core::intent::{Bits, Region, clear_count};
use strata_core::nbt::{List, compress, decode, decompress, encode};
use strata_core::objects::delivery_bounds;
use strata_core::parts::Copy;
use strata_core::*;

const KINDS: [Format; 3] = [Format::Strata, Format::Litematica, Format::Axiom];

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn span(a: i32, b: i32) -> Area {
    Area::new(at(a, 0, 0), at(b, 0, 0))
}
fn pass(w: &World, format: Format, area: Area) -> World {
    load_bytes(&export_bytes(w, format, area, None).unwrap()).unwrap()
}
/// The bytes of a mod file, and the file itself when tests/check-interop.sh asks for it.
fn exported(w: &World, name: &str, format: Format) -> Vec<u8> {
    let bytes = export_bytes(w, format, delivery_bounds(w), None).unwrap();
    if let Some(folder) = std::env::var_os("STRATA_FIXTURES") {
        let ending = if format == Format::Axiom { "bp" } else { "litematic" };
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.{ending}")), &bytes).unwrap();
    }
    bytes
}
fn root(bytes: &[u8]) -> Tag {
    decode(&decompress(bytes).unwrap()).unwrap()
}
fn packed(root: &Tag) -> Vec<u8> {
    compress(&encode(root).unwrap()).unwrap()
}
#[track_caller]
fn refuses(bytes: &[u8], message: &str) {
    assert_eq!(load_bytes(bytes).err().map(|e| e.0).as_deref(), Some(message));
}
fn unplaced(t: &Tag) -> Tag {
    let mut t = t.clone();
    ["x", "y", "z"].iter().for_each(|k| drop(t.remove(k)));
    t
}
#[track_caller]
fn same_build(a: &World, b: &World) {
    assert_eq!((a.count, a.bounds(), a.data_version), (b.count, b.bounds(), b.data_version));
    assert_eq!((&a.title, &a.author, &a.description), (&b.title, &b.author, &b.description));
    a.visit(a.bounds(), |p, id| {
        assert_eq!(b.get(p), id, "{p}");
        assert_eq!(a.tile(p).map(|t| unplaced(t)), b.tile(p).map(|t| unplaced(t)), "{p}");
    });
    assert_eq!(a.entities, b.entities);
}
#[track_caller]
fn same_project(a: &World, b: &World) {
    same_build(a, b);
    assert_eq!((&a.parts, &a.intent, &a.extensions), (&b.parts, &b.intent, &b.extensions));
}
fn creature(id: &str, x: f64, y: f64, z: f64) -> Tag {
    Tag::map([("id", id.into()), ("Pos", Tag::list([x, y, z].map(Tag::Double).into()))])
}

/// The files that come with Strata, or the few kept beside this test.
fn samples() -> Vec<PathBuf> {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::env::var_os("STRATA_SOURCE").map_or_else(|| here.join("../.."), PathBuf::from);
    let mut folders = vec![source.join("examples"), source.join("trials")];
    if !folders.iter().all(|f| f.is_dir()) {
        println!("examples/ and trials/ not found, using the copies in tests/data");
        folders = vec![here.join("tests/data")];
    }
    let files = folders.iter().flat_map(|f| std::fs::read_dir(f).unwrap()).map(|e| e.unwrap().path());
    let mut files: Vec<_> = files.filter(|p| Format::from_path(p).is_ok()).collect();
    files.sort();
    files
}
#[test]
fn examples_survive() {
    let files = samples();
    assert!(files.len() >= 10);
    for path in files {
        let Loaded { world, stamp } = load_file(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(stamp.digest == digest(&bytes) && stamp.holds(&path));
        assert!(!world.title.is_empty() && (world.count > 0 || !world.extensions.is_empty()));

        let saved = project_bytes(&world).unwrap();
        let again = load_project(&saved).unwrap();
        same_project(&world, &again);
        assert!(saved == project_bytes(&again).unwrap(), "{path:?} is not stable");
        // The field order and types of the previous version are kept too.
        if Format::from_path(&path) == Ok(Format::Strata) {
            let (old, new) = (root(&bytes), root(&saved));
            for key in ["StrataVersion", "DataVersion", "Project", "Entities"] {
                assert_eq!(old.get(key), new.get(key), "{path:?} {key}");
            }
            assert_eq!(old.list_of("BlockRegion").len(), new.list_of("BlockRegion").len());
            assert_eq!(old.list_of("BlockEntities").len(), new.list_of("BlockEntities").len());
        }
        let area = delivery_bounds(&world);
        if !area.valid() {
            continue; // A trial that starts with nothing but its survey.
        }
        for format in [Format::Litematica, Format::Axiom] {
            let result = pass(&world, format, area);
            same_build(&world, &result);
            assert_eq!(delivery_bounds(&result), area, "{path:?}");
            assert_eq!(clear_count(&result, area).unwrap(), clear_count(&world, area).unwrap());
        }
    }
}
#[test]
fn every_format_keeps_the_build() {
    let mut w = World { title: "Test 🌳".into(), author: "Æ".into(), ..World::default() };
    let stone = block("stone");
    for p in Area::new(Pos::splat(-12), Pos::splat(12)).cells() {
        w.put(p, stone).unwrap();
    }
    for i in 0..30 {
        let id = block(&format!("note_block[note={},powered={}]", i % 25, i >= 25));
        w.put(at(i % 10, 0, i / 10), id).unwrap();
    }
    let chest = Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![]))]);
    w.put_with(at(-8, -2, 5), block("chest"), Some(Arc::new(chest))).unwrap();
    for format in KINDS {
        same_build(&w, &pass(&w, format, w.bounds()));
    }
    w.put(at(12345, 4567, -10000), stone).unwrap();
    same_build(&w, &pass(&w, Format::Litematica, w.bounds()));
    let empty = World::default();
    assert_eq!(pass(&empty, Format::Strata, Area::EMPTY).count, 0);
    for format in [Format::Litematica, Format::Axiom] {
        assert_eq!(
            export_bytes(&empty, format, span(0, 3), None).unwrap_err().0,
            "No blocks, clear cells or objects in this export."
        );
    }
}
/// Files must not depend on the order of the work, only on the result.
#[test]
fn same_build_same_bytes() {
    let cells: Vec<_> = Area::new(at(-20, 0, -20), at(20, 33, 20)).cells().step_by(5).collect();
    let names = ["stone", "oak_log[axis=x]", "glass", "chest"];
    let make = |order: &mut dyn Iterator<Item = usize>| {
        let mut w = World::default();
        for i in order {
            let tile = (i % 4 == 3).then(|| Arc::new(Tag::map([("id", "minecraft:chest".into())])));
            w.put_with(cells[i], block(names[i % 4]), tile).unwrap();
        }
        let files = KINDS.map(|k| export_bytes(&w, k, w.bounds(), None).unwrap());
        // The time of writing is the only other difference, in one of the formats.
        let mut litematic = root(&files[1]);
        let data = litematic.get_mut("Metadata").unwrap();
        assert!(["TimeCreated", "TimeModified"].iter().all(|k| data.remove(k).is_some()));
        (files[0].clone(), encode(&litematic).unwrap(), files[2].clone())
    };
    let n = cells.len();
    let first = make(&mut (0..n));
    assert!(first == make(&mut (0..n).rev()));
    assert!(first == make(&mut (0..n).map(|i| i * 7919 % n)));
}
/// Any of the files that come with Strata.
fn sample(name: &str) -> World {
    let found = samples().into_iter().find(|p| p.file_name().is_some_and(|n| n == name));
    load_file(&found.unwrap()).unwrap().world
}
#[test]
fn the_viaduct() {
    let mut w = sample("Suncrest Viaduct.strata");
    assert!(w.selection.is_none() && w.history.is_empty() && w.revision == 0);
    parts::validate_parts(&w.parts).unwrap();
    let bay = w.parts[0].clone();
    assert_eq!((w.parts.len(), bay.copies.len()), (4, 10));
    assert!(bay.copies.iter().all(|c| c.at != at(78, 0, -6)), "the gate is detached");
    let differ = |w: &World| parts::compare_copies(w, &bay, false).unwrap();
    assert_eq!(differ(&w).total(), 0);
    for p in Area::new(at(0, 17, -2), at(155, 21, 2)).cells() {
        assert_eq!(w.get(p).is_air(), p.y > 17, "clear passage at {p}");
    }
    for i in 0..12 {
        w.visit(Area::new(at(13 * i + 4, 0, -4), at(13 * i + 8, 13, 4)), |p, _| panic!("arch at {p}"));
    }
    for y in 18..=25 {
        assert!(w.get(at(86, y, 3)) == block("ladder[facing=north]") && !w.get(at(86, y, 4)).is_air());
    }
    let before = w.snapshot();
    w.edit("Change bay light", |w| {
        w.put(at(6, 20, 4), block("soul_lantern"))?;
        assert_eq!(differ(w).replaced, 10, "ten lights to change");
        parts::update_copies(w, &bay, false)
    })
    .unwrap();
    assert_eq!(differ(&w).total(), 0);
    w.parts[1].source.cells().for_each(|p| assert_eq!(w.get(p), before.get(p), "the gatehouse stays"));
}
#[test]
fn the_mill() {
    let w = sample("Briarwind Mill.strata");
    parts::validate_parts(&w.parts).unwrap();
    assert_eq!(w.parts.len(), 3);
    for part in &*w.parts {
        let mut extent = Area::EMPTY;
        w.visit(part.source, |p, _| extent.add(p));
        assert_eq!(extent, part.source, "{} fits its blocks", part.name);
    }
    let solid = |p| !w.get(p).is_air();
    for p in [at(-5, 6, 2), at(6, 6, 3), at(-5, 11, 1)] {
        assert!(w.get(p).base() == "minecraft:spruce_door" && solid(p - Pos::Y));
        assert!([0, 1].iter().all(|y| !solid(p + at(0, *y, 1)) && !solid(p + at(0, *y, -1))));
    }
    w.visit(w.bounds(), |p, id| {
        if id.base() == "minecraft:water" {
            let held = DIRS.iter().filter(|d| **d != Pos::Y).all(|d| solid(p + *d));
            assert!(held, "water at {p} is contained");
        }
    });
}
#[test]
fn reversed_and_multiple_regions() {
    let (stone, wood) = (block("stone"), block("oak_stairs[facing=north,half=bottom,shape=straight]"));
    let mut small = World::default();
    small.put(at(0, 0, 0), stone).unwrap();
    small.put(at(2, 1, 1), wood).unwrap();
    small.entities_mut().push(creature("minecraft:pig", 0.5, 0.0, 0.5));
    small.intent.mark(small.bounds(), true, "Untitled").unwrap();
    let mut root = root(&export_bytes(&small, Format::Litematica, small.bounds(), None).unwrap());
    assert_eq!((root.int("Version", 0), root.int("SubVersion", 0)), (7, 1));
    let Some(Tag::Map(regions)) = root.get_mut("Regions") else { panic!() };
    let mut reverse = regions.get("Untitled").unwrap().clone();
    let corner = |x: i32, y: i32, z: i32| Tag::map([("x", x.into()), ("y", y.into()), ("z", z.into())]);
    reverse.set("Position", corner(-5, 2, 5)).set("Size", corner(-3, -2, -2));
    regions.insert("Reversed".into(), reverse);
    let combined = load_bytes(&packed(&root)).unwrap();
    assert_eq!(combined.count, 4);
    assert_eq!((combined.get(at(-7, 1, 4)), combined.get(at(-5, 2, 5))), (stone, wood));
    // Objects count from the anchor, which is another corner here.
    assert_eq!(combined.entities[0], creature("minecraft:pig", -4.5, 2.0, 5.5));
    let sub = pass(&combined, Format::Axiom, small.bounds());
    assert_eq!((sub.count, sub.entities.len()), (2, 1));
}
#[test]
fn clear_space_and_gaps() {
    let stone = block("stone");
    let mut piers = World { title: "Two piers".into(), ..World::default() };
    piers.put(at(1, 0, 0), stone).unwrap();
    piers.put(at(11, 0, 0), stone).unwrap();
    piers.intent.mark(span(10, 12), true, "East pier").unwrap();
    piers.intent.mark(span(0, 2), true, "West pier").unwrap();
    let verify = |w: &World| {
        let mut site = World::default();
        (-1..=13).for_each(|x| site.put(at(x, 0, 0), block("dirt")).unwrap());
        let p = Pattern::copy(w, delivery_bounds(w), false).unwrap();
        p.stamp(&mut site, delivery_bounds(w).lo, Default::default()).unwrap();
        for x in -1..=13 {
            let expected = match x {
                1 | 11 => stone,
                0 | 2 | 10 | 12 => Id::AIR,
                _ => block("dirt"),
            };
            assert_eq!(site.get(at(x, 0, 0)), expected, "{x}");
        }
    };
    let mut imported = pass(&piers, Format::Litematica, delivery_bounds(&piers));
    verify(&imported);
    assert_eq!(imported.intent, piers.intent);
    imported.extensions_mut().insert("Site".into(), Tag::map([("Version", 1.into())]));
    let encoded = project_bytes(&imported).unwrap();
    assert_eq!(root(&encoded).int("StrataVersion", 0), 3);
    let reopened = load_project(&encoded).unwrap();
    same_project(&reopened, &imported);
    verify(&reopened);

    let mut empty = World::default();
    empty.intent.mark(span(-2, 2), true, "Excavate").unwrap();
    let mut fresh = World::default();
    [-20, -18, 300_000].into_iter().for_each(|x| fresh.put(at(x, 0, 0), stone).unwrap());
    for format in KINDS {
        let result = pass(&reopened, format, delivery_bounds(&reopened));
        verify(&result);
        if format != Format::Strata {
            exported(&reopened, "piers", format);
            exported(&empty, "excavate", format);
        }
        if format == Format::Axiom {
            let masked = load_project(&project_bytes(&result).unwrap()).unwrap();
            assert_eq!(masked.intent, result.intent);
            verify(&masked);
            let mut copy = masked.intent.clipped(span(0, 12), Pos::ZERO);
            copy.transform(at(13, 1, 1), Transform::Rotate);
            copy.translate(at(-4, 2, 1));
            assert!(copy.clears(at(-4, 2, 3)) && !copy.clears(at(-4, 2, 4)));
            verify(&pass(&masked, format, delivery_bounds(&masked)));
        } else {
            assert_eq!(result.intent, piers.intent);
        }
        let excavate = pass(&empty, format, delivery_bounds(&empty));
        assert_eq!((excavate.count, delivery_bounds(&excavate)), (0, span(-2, 2)));
        assert_eq!(clear_count(&excavate, span(-3, 3)).unwrap(), 5);
        let sparse = pass(&fresh, format, delivery_bounds(&fresh));
        assert_eq!((sparse.count, clear_count(&sparse, delivery_bounds(&sparse)).unwrap()), (3, 0));
        if format != Format::Strata {
            let clipped = pass(&piers, format, span(2, 10));
            assert_eq!((clipped.count, delivery_bounds(&clipped)), (0, span(2, 10)));
            assert_eq!(clear_count(&clipped, span(0, 12)).unwrap(), 2);
        }
    }
}
#[test]
fn overlapping_regions_place_once() {
    let mut original = World::default();
    original.put(at(5, 0, 0), block("stone")).unwrap();
    original.intent.mark(span(0, 9), true, "Pier").unwrap();
    let mut twice = World::default();
    let p = Pattern::copy(&original, span(0, 9), false).unwrap();
    p.stamp(&mut twice, Pos::ZERO, Default::default()).unwrap();
    p.stamp(&mut twice, at(1, 0, 0), Default::default()).unwrap();
    let once = pass(&twice, Format::Litematica, delivery_bounds(&twice));
    let cells = |r: &Region| r.mask.as_ref().map_or(r.area.volume() as usize, |m| m.count());
    assert_eq!(once.intent.regions.iter().map(cells).sum::<usize>(), 11);
    assert_eq!((once.count, once.get(at(6, 0, 0))), (1, block("stone")));
    assert_eq!(clear_count(&once, span(0, 10)).unwrap(), 10);
}
#[test]
fn objects_outside_the_blocks() {
    let mut room = World::default();
    room.put(Pos::ZERO, block("stone")).unwrap();
    room.entities_mut().push(creature("minecraft:armor_stand", -2.5, 3.0, 0.5));
    let footprint = delivery_bounds(&room);
    assert_eq!(footprint, Area::new(at(-3, 0, 0), at(0, 3, 0)));
    let mut alone = room.clone();
    alone.put(Pos::ZERO, Id::AIR).unwrap();
    for format in KINDS {
        for w in [&room, &alone] {
            let loaded = pass(w, format, footprint);
            assert_eq!((loaded.count, &loaded.entities), (w.count, &room.entities));
            assert_eq!(clear_count(&loaded, footprint).unwrap(), 0);
        }
    }
    room.entities_mut()[0].remove("Pos");
    let refused = |w: &World| export_bytes(w, Format::Axiom, footprint, None).unwrap_err().0;
    assert!(refused(&room).starts_with("An entity has no usable position."));
    room.entities_mut()[0] =
        Tag::map([("id", "minecraft:painting".into()), ("block_pos", Tag::Ints(vec![0, 1, 0]))]);
    assert!(refused(&room).starts_with("An entity lacks a precise position."));
    same_project(&room, &pass(&room, Format::Strata, footprint));
}
/// Java 26.3 reads the block of a display in a new layout. Projects keep the old one.
#[test]
fn block_displays_in_the_layout_of_their_version() {
    let log = |name, properties| {
        Tag::map([(name, "minecraft:oak_log".into()), (properties, Tag::map([("axis", "x".into())]))])
    };
    let (old, new) = (log("Name", "Properties"), log("id", "properties"));
    let mut display = creature("minecraft:block_display", 0.5, 1.0, 0.5);
    display.set("block_state", old.clone());
    let mut cart = creature("minecraft:minecart", 0.5, 1.0, 0.5);
    cart.set("Passengers", Tag::list(vec![display.clone()]));
    let mut w = World::default();
    w.put(Pos::ZERO, block("stone")).unwrap();
    w.entities_mut().extend([display, cart]);
    let area = delivery_bounds(&w);
    for (version, expected) in [(5005, &old), (5006, &new)] {
        w.data_version = version;
        let file = root(&export_bytes(&w, Format::Litematica, area, None).unwrap());
        let objects = file.get("Regions").and_then(|r| r.get("Untitled")).unwrap().list_of("Entities");
        assert_eq!(objects[0].get("block_state"), Some(expected), "{version}");
        assert_eq!(objects[1].list_of("Passengers")[0].get("block_state"), Some(expected), "{version}");
        for format in KINDS {
            assert_eq!(pass(&w, format, area).entities, w.entities, "{version} {format:?}");
        }
        let file = root(&project_bytes(&w).unwrap());
        assert_eq!(file.list_of("Entities")[0].get("block_state"), Some(&old), "{version}");
    }
    w.entities_mut().truncate(1);
    w.entities_mut()[0].set("block_state", "minecraft:stone");
    let named = Tag::map([("Name", "minecraft:stone".into())]);
    assert_eq!(pass(&w, Format::Litematica, area).entities[0].get("block_state"), Some(&named));
}
#[test]
fn project_versions() {
    let mut w = World::default();
    w.put(at(-2, 0, 0), block("stone")).unwrap();
    w.put(at(1, 0, 0), block("stone")).unwrap();
    let mut plain = root(&project_bytes(&w).unwrap());
    assert_eq!(plain.int("StrataVersion", 0), 1);
    plain.get_mut("Project").unwrap().remove("Parts");
    let old = load_bytes(&packed(&plain)).unwrap();
    assert_eq!((old.count, old.parts.len()), (2, 0));

    let mut bay = Part::new("Bay", Area::new(at(-2, 0, 0), at(-1, 1, 1)));
    bay.copies.push(Copy { at: at(1, 0, 0), ..Copy::default() });
    w.parts_mut().push(bay);
    let mut linked = root(&project_bytes(&w).unwrap());
    assert_eq!(linked.int("StrataVersion", 0), 3);
    linked.set("StrataVersion", 1);
    assert_eq!(load_bytes(&packed(&linked)).unwrap().parts, w.parts);
    for version in [0, 4] {
        linked.set("StrataVersion", version);
        refuses(
            &packed(&linked),
            "Unsupported Strata project version. Open it with a compatible version of Strata.",
        );
    }

    let mut special = World::default();
    special.put(at(1, 0, 0), block("void_air")).unwrap();
    special.put(at(2, 0, 0), block("cave_air")).unwrap();
    let bytes = project_bytes(&special).unwrap();
    assert_eq!(root(&bytes).int("StrataVersion", 0), 2);
    same_project(&special, &load_bytes(&bytes).unwrap());
    let refused = export_bytes(&special, Format::Axiom, special.bounds(), None).unwrap_err();
    assert!(refused.0.starts_with("Axiom uses void_air"));
    special.put(at(1, 0, 0), block("structure_void")).unwrap();
    let refused = export_bytes(&special, Format::Litematica, special.bounds(), None).unwrap_err();
    assert!(refused.0.starts_with("Litematica skips structure void."));
    special.put(at(1, 40_000, 0), block("stone")).unwrap();
    let refused = export_bytes(&special, Format::Axiom, special.bounds(), None).unwrap_err();
    assert!(refused.0.starts_with("This height exceeds Axiom’s section range."));
}
#[test]
fn scheduled_updates_are_noted() {
    let mut w = World::default();
    w.put(Pos::ZERO, block("stone")).unwrap();
    let bytes = export_bytes(&w, Format::Litematica, w.bounds(), None).unwrap();
    assert!(load_bytes(&bytes).unwrap().extensions.is_empty());
    for key in ["PendingBlockTicks", "PendingFluidTicks"] {
        let mut data = root(&bytes);
        let Some(Tag::Map(regions)) = data.get_mut("Regions") else { panic!() };
        for region in regions.values_mut() {
            region.set(key, Tag::list(vec![Tag::default()]));
        }
        let loaded = load_bytes(&packed(&data)).unwrap();
        assert_eq!(loaded.extensions["ImportWarnings"].int("ScheduledUpdates", 0), 1);
        same_project(&loaded, &load_project(&project_bytes(&loaded).unwrap()).unwrap());
    }
}

/// A project with one section that is written by hand.
fn by_hand(palette: Vec<Tag>, data: Option<Vec<i64>>) -> Tag {
    let mut states = Tag::map([("palette", Tag::list(palette))]);
    if let Some(data) = data {
        states.set("data", Tag::Longs(data));
    }
    let section = Tag::map([("X", 0.into()), ("Y", 0.into()), ("Z", 0.into()), ("BlockStates", states)]);
    Tag::map([("StrataVersion", 1.into()), ("BlockRegion", Tag::list(vec![section]))])
}
#[test]
fn palettes() {
    let one = |entry: Tag| load_bytes(&encode(&by_hand(vec![entry], None)).unwrap());
    let stairs = block("oak_stairs[facing=east]");
    let props = || Tag::map([("facing", "east".into())]);
    for entry in [
        Tag::map([("Name", "minecraft:oak_stairs".into()), ("Properties", props())]),
        Tag::map([("id", "oak_stairs".into()), ("properties", props())]),
        Tag::map([("", "minecraft:oak_stairs[facing=east]".into())]),
        Tag::from("minecraft:oak_stairs[facing=east]"),
    ] {
        let w = one(entry).unwrap();
        assert_eq!((w.count, w.get(at(15, 15, 15))), (4096, stairs));
    }
    let numbers = Tag::map([("layers", 3.into()), ("lit", true.into())]);
    let w = one(Tag::map([("Name", "snow".into()), ("Properties", numbers)])).unwrap();
    assert_eq!(w.get(Pos::ZERO), block("snow[layers=3,lit=1]"));
    assert_eq!(one(Tag::default()).unwrap_err().0, "Missing block name");
    // Names from a damaged file stay the same when they are saved again.
    let odd = Tag::map([("a\0é🏠", "1".into())]);
    let w = one(Tag::map([("Name", "x:y".into()), ("Properties", odd)])).unwrap();
    assert_eq!(load_bytes(&project_bytes(&w).unwrap()).unwrap().get(Pos::ZERO), w.get(Pos::ZERO));

    let (air, stone) = (Tag::from("air"), Tag::from("stone"));
    let bytes = |palette, data| encode(&by_hand(palette, data)).unwrap();
    refuses(&bytes(vec![], None), "Invalid block palette");
    refuses(&bytes(vec![air.clone(), stone.clone()], None), "Missing packed blocks");
    refuses(&bytes(vec![air.clone(), stone.clone()], Some(vec![0; 255])), "Missing packed blocks");
    let mut data = vec![0; 256];
    data[255] = 1 << 60;
    let w = load_bytes(&bytes(vec![air.clone(), stone.clone()], Some(data.clone()))).unwrap();
    assert_eq!((w.count, w.get(at(15, 15, 15))), (1, block("stone")));
    data[0] = 2;
    refuses(&bytes(vec![air, stone.clone()], Some(data)), "Missing palette entry");
    refuses(&encode(&Tag::map([("StrataVersion", 1.into())])).unwrap(), "Missing section list");
    let mut far = by_hand(vec![stone], None);
    let Some(Tag::List(sections)) = far.get_mut("BlockRegion") else { panic!() };
    sections.items[0].set("Y", 1_875_001);
    refuses(&encode(&far).unwrap(), "Invalid section coordinate");
    refuses(&encode(&Tag::map([("Regions", Tag::default())])).unwrap(), "No Litematica regions");
}
#[test]
fn files_of_other_kinds() {
    let foreign = "This is not a Strata project, a Litematica schematic or an Axiom blueprint.";
    let sponge = Tag::map([("Schematic", Tag::map([("Version", 3.into())]))]);
    let sponge = compress(&encode(&sponge).unwrap()).unwrap();
    for bytes in [&b"hello"[..], b"\x89PNG\r\n\x1a\n", b"PK\x03\x04", &[0; 5000], &sponge] {
        refuses(bytes, foreign);
    }
    refuses(b"", "This file is empty.");
    refuses(&sponge[..20], "Damaged or incomplete compressed file");
}
#[test]
fn many_states_in_one_section() {
    let mut w = World::default();
    let states: Vec<Id> = (0..700).map(|i| block(&format!("test:state_{i}[n={i}]"))).collect();
    for (i, p) in Area::of_section(at(-1, 0, 2)).cells().enumerate() {
        w.put(p, if i % 7 == 0 { Id::AIR } else { states[i % states.len()] }).unwrap();
    }
    for format in KINDS {
        same_build(&w, &pass(&w, format, w.bounds()));
    }
}
#[test]
fn blueprint_layout() {
    let mut w = World { title: "Layout".into(), ..World::default() };
    w.put(at(1, 1, 1), block("oak_stairs[facing=east]")).unwrap();
    w.intent.mark(span(0, 1), true, "").unwrap();
    let area = delivery_bounds(&w);
    let bytes = export_bytes(&w, Format::Axiom, area, None).unwrap();
    assert_eq!(bytes[..4], [0x0a, 0xe5, 0xbb, 0x36]);
    let part = |at: usize| {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        (&bytes[at + 4..at + 4 + size], at + 4 + size)
    };
    let (header, next) = part(4);
    let (picture, next) = part(next);
    let (body, end) = part(next);
    assert_eq!(end, bytes.len());
    let mut header = decode(header).unwrap();
    let expected = Tag::map([
        ("Name", "Layout".into()),
        ("Author", "".into()),
        ("Description", "".into()),
        ("Version", 2i64.into()),
        ("Tags", List { element: Tag::TEXT, items: vec![] }.into()),
        ("ThumbnailYaw", 135f32.into()),
        ("ThumbnailPitch", 30f32.into()),
        ("LockedThumbnail", false.into()),
        ("BlockCount", 1.into()),
        ("ContainsAir", true.into()),
    ]);
    assert_eq!(header, expected);
    assert!(picture.starts_with(b"\x89PNG"));
    let entries =
        root(body).list_of("BlockRegion")[0].get("BlockStates").unwrap().list_of("palette").to_vec();
    assert_eq!(
        entries.iter().map(|e| e.text("id")).collect::<Vec<_>>(),
        ["minecraft:void_air", "minecraft:air", "minecraft:oak_stairs"]
    );
    assert_eq!(entries[2].get("Properties"), entries[2].get("properties"));
    refuses(&bytes[..end - 1], "Truncated blueprint");
    refuses(&bytes[..next], "Missing blueprint section");

    // The first version of the format skipped cells with structure void.
    header.set("Version", 1i64);
    let mut old = root(body);
    let Some(Tag::List(sections)) = old.get_mut("BlockRegion") else { panic!() };
    let Some(Tag::List(palette)) = sections.items[0].get_mut("BlockStates").unwrap().get_mut("palette")
    else {
        panic!()
    };
    palette.items[0] = Tag::map([("Name", "structure_void".into())]);
    let mut bytes = vec![0x0a, 0xe5, 0xbb, 0x36];
    for part in [encode(&header).unwrap(), vec![], packed(&old)] {
        bytes.extend((part.len() as u32).to_be_bytes());
        bytes.extend(part);
    }
    let read = load_bytes(&bytes).unwrap();
    assert_eq!((read.count, clear_count(&read, area).unwrap()), (1, 2));
}
#[test]
fn pictures() {
    let mut w = World::default();
    w.put(Pos::ZERO, block("stone")).unwrap();
    let mut picture = Picture::new(300, 200);
    picture.rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = [10, 200, 30, 255]);
    let bytes = export_bytes(&w, Format::Litematica, w.bounds(), Some(&picture)).unwrap();
    let meta = root(&bytes).get("Metadata").cloned().unwrap();
    let Some(Tag::Ints(pixels)) = meta.get("PreviewImageData") else { panic!() };
    assert_eq!((pixels.len(), pixels[0]), (140 * 140, 0xff0a_c81e_u32 as i32));
    assert!(!meta.has("Thumbnail") && meta.int("TotalBlocks", 0) == 1 && meta.int("RegionCount", 0) == 1);
}
#[test]
fn damaged_metadata() {
    let mut w = World::default();
    w.put(Pos::ZERO, block("stone")).unwrap();
    let mask = Some(Arc::new(Bits::from_bytes(9, &[0b101, 1])));
    let area = span(0, 8);
    w.intent.append(&vec![Region { name: "Yard".into(), area, mask }].into()).unwrap();
    let good = root(&project_bytes(&w).unwrap());
    let place = good.get("Project").unwrap().list_of("Placement")[0].clone();
    assert_eq!(place.get("Mask"), Some(&Tag::Bytes(vec![0b101, 1])));
    let with = |key: &str, value: Tag| {
        let mut bad = good.clone();
        bad.get_mut("Project").unwrap().set(key, value);
        encode(&bad).unwrap()
    };
    refuses(&with("Placement", 1.into()), "Invalid placement region list");
    let region = |key: &'static str, value: Tag| {
        let mut place = place.clone();
        place.set(key, value);
        with("Placement", Tag::list(vec![place]))
    };
    refuses(&region("Mask", Tag::Bytes(vec![1])), "Invalid placement mask");
    refuses(&region("Min", Tag::default()), "Missing part coordinate");
    let far = Tag::map([("x", (LIMIT + 1).into()), ("y", 0.into()), ("z", 0.into())]);
    refuses(&region("Max", far), "Invalid placement region bounds");
    refuses(&with("Parts", Tag::list(vec![Tag::default(); 1025])), "Too many named parts");
}
#[test]
fn too_many_sections() {
    // Refused while reading, before an edit could make it worse.
    let section = |i: i32| {
        let states = Tag::map([("palette", Tag::list(vec!["stone".into()]))]);
        Tag::map([("X", i.into()), ("BlockStates", states)])
    };
    let many = Tag::list((0..150_001).map(section).collect());
    let root = Tag::map([("StrataVersion", 1.into()), ("BlockRegion", many)]);
    refuses(&encode(&root).unwrap(), "Too many occupied sections");
}

/// Whatever can be built can be saved, also with more than the C++ version reads.
#[test]
fn more_than_four_million_entries() {
    let mut w = World::default();
    let many = Tag::list(vec![Tag::Byte(1); 5_000_000]);
    w.extensions_mut().insert("Notes".into(), many);
    assert!(load_project(&project_bytes(&w).unwrap()).unwrap().extensions == w.extensions);
}

#[test]
fn saving_replaces_all_or_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("My build.strata");
    let mut w = World { title: String::new(), ..World::default() };
    w.put(Pos::ZERO, block("stone")).unwrap();
    write_file(&w, &path, w.bounds(), None).unwrap();
    assert_eq!(load_file(&path).unwrap().world.title, "My build");
    let saved = std::fs::read(&path).unwrap();
    // Every entity sits two levels below the root, so this one is too deep.
    let deep = (0..99).fold(Tag::default(), |t, _| Tag::map([("child", t)]));
    encode(&deep).unwrap();
    w.entities_mut().push(deep);
    let refused = write_file(&w, &path, w.bounds(), None).unwrap_err().0;
    assert_eq!(refused, "This build is too large for one file. Split it into parts.");
    assert_eq!(
        write_file(&w, &folder.path().join("a.txt"), w.bounds(), None).unwrap_err().0,
        "Choose .strata, .bp or .litematic"
    );
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    save_atomic(&path, b"new").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    let missing = save_atomic(&folder.path().join("missing/a"), b"").unwrap_err().0;
    assert!(!missing.contains("os error"), "{missing}");
    assert!(save_atomic(folder.path(), b"").unwrap_err().0.ends_with(" is a folder."));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1, "no temporary file stays behind");
}
#[cfg(windows)]
#[test]
fn a_file_in_use_is_named() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("House.strata");
    std::fs::write(&path, b"old").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    let refused = save_atomic(&path, b"new").unwrap_err();
    assert_eq!(refused.0, "Another program is using House.strata. Close it there and save again.");
    drop(held);
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    save_atomic(&path, b"new").unwrap();
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}
#[test]
fn long_paths() {
    let temp = tempfile::tempdir().unwrap();
    // Windows takes a long path in its full form only.
    let mut folder = temp.path().canonicalize().unwrap();
    (0..6).for_each(|_| folder.push("d".repeat(50)));
    std::fs::create_dir_all(&folder).unwrap();
    let plain = folder.join("house.strata").to_str().unwrap().trim_start_matches(r"\\?\").to_owned();
    for bytes in [b"old", b"new"] {
        save_atomic(plain.as_ref(), bytes).unwrap();
        assert_eq!(read_file(plain.as_ref()).unwrap(), bytes);
    }
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
}
#[test]
fn damaged_files_never_panic() {
    // Cut and flipped bytes of real files must give an error or a build.
    for path in samples().iter().filter(|p| std::fs::metadata(p).unwrap().len() < 1000) {
        let packed = std::fs::read(path).unwrap();
        let bytes = if packed.starts_with(&[0x1f]) { decompress(&packed).unwrap() } else { packed };
        let step = bytes.len() / 300 + 1;
        for i in (0..bytes.len()).step_by(step) {
            let _ = load_bytes(&bytes[..i]);
            let mut bad = bytes.clone();
            bad[i] ^= 0x41;
            let _ = load_bytes(&bad);
        }
    }
}
