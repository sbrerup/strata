//! Designs on a surveyed site: what they change, what they may not, and their files.

use std::path::Path;
use std::sync::Arc;
use strata_core::format::{Format, digest, export_bytes, load_bytes, load_file, load_project, project_bytes};
use strata_core::intent::clear_count;
use strata_core::objects::{delivery_bounds, entity_cell, entity_footprint, entity_support};
use strata_core::parts::{move_parts, selection_bounds};
use strata_core::site::check_supports;
use strata_core::survey::{attach_survey, over_site, protect_area, survey};
use strata_core::{Area, Id, Pattern, Pos, Tag, World, block};
use strata_plan::delivery::*;
use strata_plan::materials::{Materials, furnishing_items};

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn example(name: &str) -> World {
    load_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap().world
}
fn fill(w: &mut World, lo: Pos, hi: Pos, name: &str) {
    Area::new(lo, hi).cells().for_each(|p| w.put(p, block(name)).unwrap());
}
fn blocks(cells: &[(Pos, &str)]) -> World {
    let mut w = World::default();
    cells.iter().for_each(|(p, name)| w.put(*p, block(name)).unwrap());
    w
}
/// Run an edit through the gate. Declining the question or a refusal cancels it.
fn gate(w: &mut World, accept: bool, change: impl FnOnce(&mut World)) -> Result<Option<SiteReview>, Refusal> {
    w.begin("Edit");
    change(w);
    let answer = review_edit(w);
    if answer.is_err() || (matches!(answer, Ok(Some(_))) && !accept) {
        w.cancel();
    } else {
        w.commit();
    }
    answer
}
fn dirt_strip() -> World {
    let mut terrain = World { title: "Survey at Y60".into(), ..World::default() };
    fill(&mut terrain, at(0, 60, 0), at(155, 60, 12), "dirt");
    fill(&mut terrain, at(25, 61, 6), at(35, 61, 6), "dirt");
    terrain
}
/// Every block and part of the viaduct, one level above the ground.
fn insert_viaduct(w: &mut World) {
    let mut bridge = example("Suncrest Viaduct.strata");
    let area = selection_bounds(&bridge);
    let by = at(0, 61, 0) - area.lo;
    bridge.visit(area, |p, id| w.put_with(p + by, id, bridge.tile(p).cloned()).unwrap());
    move_parts(&mut bridge, area, by).unwrap();
    w.parts = bridge.parts;
}

#[test]
fn a_bridge_over_a_path() {
    let terrain = dirt_strip();
    let mut w = World::default();
    attach_survey(&mut w, &terrain, at(0, 60, 0), 0).unwrap();
    assert_eq!((w.count, survey(&w).unwrap().unwrap().terrain.count), (0, 2039));
    assert_eq!(
        survey_title(&survey(&w).unwrap().unwrap()),
        "Survey at Y60   ·   2,039 blocks   ·   anchor 0, 60, 0   ·   0°"
    );

    let review = gate(&mut w, false, insert_viaduct).unwrap().unwrap();
    assert_eq!(review.text, "This edit affects 2 existing site blocks.");
    assert_eq!((w.count, w.parts.len()), (0, 0), "declined");
    let again = gate(&mut w, true, insert_viaduct).unwrap().unwrap();
    assert_eq!((again.changes == review.changes, w.parts.len()), (true, 4));
    let report = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert_eq!((report.replacements, report.total(), report.conflicts().count()), (2, 13_344, 2));

    let mut design = load_project(&project_bytes(&w).unwrap()).unwrap();
    assert_eq!((design.parts.len(), design.parts[0].copies.len()), (4, 10));
    assert_eq!(survey(&design).unwrap().unwrap().terrain.count, 2039);
    let locked = at(30, 61, 6);
    gate(&mut design, false, |w| protect_area(w, Area::at(locked), true).unwrap()).unwrap();
    let refused = gate(&mut design, true, |w| w.put(locked, block("glass")).unwrap()).unwrap_err();
    assert_eq!(
        refused.message,
        "This edit affects a protected site cell at 30, 61, 6. Move it or revise the protected area."
    );
    assert_eq!((refused.edit, design.get(locked)), (Some(locked), Id::AIR));

    let review = gate(&mut design, true, |w| {
        w.put(at(0, 79, 6), block("gold_block")).unwrap();
        w.intent.mark(Area::new(at(0, 60, 0), at(0, 60, 1)), true, "").unwrap();
    });
    assert_eq!(
        review.unwrap().unwrap().details.lines().skip(2).collect::<Vec<_>>(),
        ["First change    0, 60, 0", "minecraft:dirt → Clear"]
    );
    design.undo();
    assert!(!design.intent.clears(at(0, 60, 0)));
    design.redo();
    let (changes, package) = change_package(&design, delivery_bounds(&design)).unwrap();
    assert_eq!((changes.excavation, changes.replacements, changes.blocked().count()), (2, 2, 0));
    assert_eq!(package.count, design.count);
    assert_eq!(package.description, "Changes against Survey at Y60 at 0, 60, 0");
    let needed = materials(&design, delivery_bounds(&design)).unwrap();
    assert_eq!(needed, Materials::of(&package, delivery_bounds(&package)));
    assert!(!needed.blocks.contains_key("minecraft:dirt"));

    for format in [Format::Axiom, Format::Litematica] {
        let bytes = export_bytes(&package, format, delivery_bounds(&package), None).unwrap();
        let read = load_bytes(&bytes).unwrap();
        let area = delivery_bounds(&read);
        assert_eq!((read.count, clear_count(&read, area).unwrap()), (package.count, 2));
        let mut applied = terrain.snapshot();
        Pattern::copy(&read, area, false).unwrap().stamp(&mut applied, area.lo, Default::default()).unwrap();
        let path = Area::new(at(25, 61, 6), at(35, 61, 6));
        assert_eq!(path.cells().filter(|p| applied.get(*p) == block("dirt")).count(), 9);
        for p in Area::new(at(0, 60, 0), at(155, 102, 12)).cells() {
            assert_eq!(applied.get(p), over_site(&design, &terrain, p), "{format:?} {p}");
        }
    }
    let ready = Delivery::prepare(&design, None).unwrap();
    assert_eq!(
        (ready.cleared, ready.package.count, ready.area),
        (2, package.count, delivery_bounds(&package))
    );
    assert_eq!(ready.questions().last().unwrap().title, "Review clear cells");
}
fn stand() -> Tag {
    let position = [0.5, 1.0, 0.5].map(Tag::Double);
    Tag::map([
        ("id", "minecraft:armor_stand".into()),
        ("Pos", Tag::list(position.to_vec())),
        ("UUID", Tag::Ints(vec![1, 2, 3, 4])),
    ])
}
#[test]
fn furniture_on_a_site() {
    let mut ground = blocks(&[(Pos::ZERO, "dirt"), (at(2, 0, 0), "dirt")]);
    let mut w = World::default();
    attach_survey(&mut w, &ground, Pos::ZERO, 0).unwrap();
    assert_eq!(gate(&mut w, false, |w| w.entities_mut().push(stand())), Ok(None));
    let area = delivery_bounds(&w);
    let (only, package) = change_package(&w, area).unwrap();
    assert_eq!((only.total(), only.entities, package.count), (1, 1, 0));
    assert_eq!((only.list[0].operation.label(), &package.entities), ("Place object", &w.entities));
    for format in [Format::Axiom, Format::Litematica] {
        let bytes = export_bytes(&package, format, delivery_bounds(&package), None).unwrap();
        let read = load_bytes(&bytes).unwrap();
        assert_eq!((read.count, read.intent.is_empty(), &read.entities), (0, true, &package.entities));
    }

    // The same stand is on the site now, with the identity that Minecraft gave it.
    let mut installed = stand();
    installed.set("UUID", Tag::Ints(vec![9, 9, 9, 9]));
    ground.entities_mut().push(installed);
    attach_survey(&mut w, &ground, Pos::ZERO, 0).unwrap();
    w.put(at(2, 1, 0), block("dirt")).unwrap();
    let (same, package) = change_package(&w, delivery_bounds(&w)).unwrap();
    assert_eq!((same.total(), same.same, package.count, package.entities.len()), (1, 1, 1, 0));
    protect_area(&mut w, area, true).unwrap();
    assert_eq!(validate_site(&w), Ok(()));
    protect_area(&mut w, area, false).unwrap();
    let small = |w: &mut World| {
        w.entities_mut()[0].set("Small", Tag::Byte(1));
    };
    let refused = gate(&mut w, true, small).unwrap_err();
    assert_eq!(refused.message, "An existing object or protected area blocks placement at 0, 1, 0.");
    small(&mut w);
    let (different, package) = change_package(&w, area).unwrap();
    assert_eq!((different.blocked().count(), different.total(), package.entities.len()), (1, 0, 0));

    w.entities_mut().clear();
    let head = at(0, 2, 0);
    let refused = gate(&mut w, true, |w| w.put(head, block("dirt")).unwrap()).unwrap_err();
    assert_eq!(refused.edit, Some(head));
    assert!(refused.message.starts_with("This edit affects an existing site object at 0, 2, 0."));
    let dig = |w: &mut World| w.intent.mark(Area::at(Pos::ZERO), true, "").unwrap();
    let refused = gate(&mut w, true, dig).unwrap_err();
    assert_eq!(
        refused.message,
        "Retained site object at 0, 1, 0. minecraft:armor_stand needs support. Edit at 0, 0, 0. Keep the \
         support or revise the detail first."
    );
    dig(&mut w);
    let (blocked, package) = change_package(&w, delivery_bounds(&w)).unwrap();
    assert!(blocked.blocked().any(|p| p == Pos::ZERO) && package.intent.is_empty());
    assert_eq!(validate_site(&w).unwrap_err(), refused);

    ground.entities_mut().clear();
    ground.put(Pos::Y, block("lantern")).unwrap();
    attach_survey(&mut w, &ground, Pos::ZERO, 0).unwrap();
    assert_eq!(validate_site(&w).unwrap_err().detail, Some(Pos::Y), "a lantern needs its floor");
}
#[test]
fn frames_and_paintings_keep_their_wall() {
    for name in ["item_frame", "glow_item_frame", "painting"] {
        let painting = name == "painting";
        let mut object = Tag::map([
            ("id", format!("minecraft:{name}").as_str().into()),
            (if painting { "facing" } else { "Facing" }, Tag::Byte(2)),
            ("block_pos", Tag::Ints(vec![15, 15, 15])),
        ]);
        if painting {
            object.set("variant", "minecraft:match");
        }
        let (p, mut wall) = (entity_cell(&object).unwrap(), entity_support(&object).unwrap());
        assert_eq!(wall, at(15, 15, 16));
        let mut site = World::default();
        entity_footprint(&object).cells().for_each(|c| site.put(c + Pos::Z, block("dirt")).unwrap());
        site.entities_mut().push(object);
        let mut w = World::default();
        attach_survey(&mut w, &site, delivery_bounds(&site).lo, 0).unwrap();
        protect_area(&mut w, Area::at(p), true).unwrap();
        if painting {
            wall += at(-1, 1, 0);
        }
        let refused = gate(&mut w, true, |w| w.intent.mark(Area::at(wall), true, "").unwrap()).unwrap_err();
        assert_eq!((refused.detail, refused.edit), (Some(p), Some(wall)), "{name}");
        assert!(refused.message.starts_with("Protected site object at 15, 15, 15. "));
        w.intent.mark(Area::at(wall), true, "").unwrap();
        let (part, package) = change_package(&w, Area::at(wall)).unwrap();
        assert!(part.blocked().eq([wall]) && package.intent.is_empty());
        let unsafe_design = World { intent: w.intent.clone(), ..World::default() };
        let audit = check_supports(&site, &unsafe_design, &[Area::at(p)]).unwrap_err();
        assert_eq!((audit.detail, audit.edit), (Some(p), Some(wall)));
        assert_eq!(
            Delivery::prepare(&w, None).unwrap_err().0,
            "Protected cells or existing objects would be affected."
        );
    }
}
#[test]
fn a_chest_and_four_hundred_changes() {
    let chest = |n: i32| {
        let stack = Tag::map([("id", "minecraft:diamond".into()), ("count", n.into()), ("Slot", 0.into())]);
        Some(Arc::new(Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![stack]))])))
    };
    let mut floor = World::default();
    floor.put_with(Pos::ZERO, block("chest"), chest(4)).unwrap();
    fill(&mut floor, at(1, 0, 0), at(400, 0, 0), "dirt");
    let mut w = World::default();
    attach_survey(&mut w, &floor, Pos::ZERO, 0).unwrap();
    let review = gate(&mut w, true, |w| w.put_with(Pos::ZERO, block("chest"), chest(8)).unwrap());
    let details = review.unwrap().unwrap().details;
    assert!(
        details.ends_with("minecraft:chest  ·  4 × diamond → minecraft:chest  ·  8 × diamond"),
        "{details}"
    );
    // The next edit in the same section does not ask about the chest again.
    assert_eq!(gate(&mut w, false, |w| w.put(at(1, 1, 0), block("dirt")).unwrap()), Ok(None));
    let review = gate(&mut w, true, |w| {
        fill(w, at(1, 0, 0), at(200, 0, 0), "stone");
        w.intent.mark(Area::new(at(201, 0, 0), at(400, 0, 0)), true, "").unwrap();
    });
    let changes = review.unwrap().unwrap().changes;
    let expected = [(Operation::Replace, 200), (Operation::Excavate, 200)];
    assert_eq!((changes.conflicts().count(), changes.operations()), (400, expected.to_vec()));
    assert_eq!(changes.sections(None).len(), 26);
    let first = changes.sections(Some(Operation::Replace))[0];
    assert_eq!(section_label(first.0, first.1), "0, 0, 0 to 15, 15, 15   ·   15");
    assert_eq!(changes.rows(Some(Operation::Excavate), Some(at(25, 0, 0))).last(), Some(&399));
    assert_eq!(changes.list[399].at, at(400, 0, 0));
    let all = site_changes(&w, delivery_bounds(&w)).unwrap();
    assert_eq!((all.conflicts().count(), all.fill), (401, 1));
}
#[test]
fn a_turned_survey() {
    let mut w = World::default();
    attach_survey(&mut w, &dirt_strip(), at(-99, 30, 0), 1).unwrap();
    assert_eq!(survey(&w).unwrap().unwrap().terrain.bounds().size(), at(13, 2, 156));
    assert!(survey_title(&survey(&w).unwrap().unwrap()).ends_with("anchor -99, 30, 0   ·   90°"));
}
#[test]
fn exports_that_wait() {
    let mut w = World::default();
    assert_eq!(site_changes(&w, Area::at(Pos::ZERO)).unwrap_err().0, "Attach a survey first.");
    attach_survey(&mut w, &blocks(&[(Pos::ZERO, "dirt")]), Pos::ZERO, 0).unwrap();
    w.put(Pos::ZERO, block("dirt")).unwrap();
    assert_eq!(Delivery::prepare(&w, None).unwrap_err().0, "No remaining changes on this site.");
    // A bed without its head and a torch on the site's own ground.
    w.put(Pos::Y, block("torch")).unwrap();
    w.put(at(5, 0, 0), block("red_bed")).unwrap();
    let ready = Delivery::prepare(&w, None).unwrap();
    assert_eq!((ready.changes.additions, ready.changes.same, ready.findings.count), (2, 1, 1));
    assert_eq!(
        ready.questions()[0].text,
        "1 finding with survey support. First at 5  0  0\nMissing matching head block\nExport anyway?"
    );

    let bytes = w.extensions["Survey"].get("Terrain").cloned().unwrap();
    let Tag::Bytes(terrain) = &bytes else { panic!() };
    let agreed = |site: &[u8]| {
        let survey = Tag::map([
            ("Site", Tag::Bytes(strata_core::format::digest(site).to_vec())),
            ("Installed", Tag::list(vec![stand()])),
        ]);
        Tag::map([("Version", 1.into()), ("Agreed", "a".into()), ("Surveys", Tag::map([("a", survey)]))])
    };
    w.extensions_mut().insert("Reconciliation".into(), agreed(b"another site"));
    assert!(!has_installed_objects(&w));
    w.extensions_mut().insert("Reconciliation".into(), agreed(terrain));
    let refused = Delivery::prepare(&w, None).unwrap_err();
    assert!(refused.0.starts_with("Installed objects need a fresh survey."));
    w.extensions_mut().get_mut("Reconciliation").unwrap().set("Version", 2);
    assert_eq!(Delivery::prepare(&w, None).unwrap_err().0, "Unknown reconciliation format.");
}
#[test]
fn starter_sites() {
    for (name, blocks, protected) in [("bridge", 2039, 1), ("courtyard", 5808, 1)] {
        let w = example(&format!("{name}.strata"));
        let site = survey(&w).unwrap().unwrap();
        assert_eq!((w.count, site.terrain.count, site.protected.len()), (0, blocks, protected), "{name}");
        assert_eq!(project_bytes(&w).unwrap(), {
            let again = load_project(&project_bytes(&w).unwrap()).unwrap();
            project_bytes(&again).unwrap()
        });
    }
    let shop = example("Furnished Shop.strata");
    let area = delivery_bounds(&shop);
    assert_eq!(
        (shop.count, shop.entities.len(), Materials::of(&shop, area).blocks.values().sum::<i64>()),
        (68, 8, 68)
    );
    let items = furnishing_items(&shop, area).unwrap();
    let items: Vec<_> = items.iter().map(|(k, n)| (k.trim_start_matches("minecraft:"), *n)).collect();
    assert_eq!(items, [("apple", 2), ("armor_stand", 2), ("diamond", 24), ("iron_helmet", 2)]);
    assert_eq!(Materials::of(&shop, area).shulkers(), 1);
    let record = &shop.extensions["Reconciliation"];
    let survey_record = record.get("Surveys").unwrap().get(record.text("Current")).unwrap();
    let Some(Tag::Bytes(terrain)) = shop.extensions["Survey"].get("Terrain") else { panic!() };
    assert_eq!(
        survey_record.get("Site"),
        Some(&Tag::Bytes(digest(terrain).to_vec())),
        "the site it was imported for"
    );
    assert!(!has_installed_objects(&shop), "not agreed yet");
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
/// The published waterfront: forty houses that move, grow and stand on a higher quay.
#[test]
fn a_waterfront_revision() {
    use strata_build::district::{Settings, apply, plan, saved};
    let change = |w: &mut World, s: &Settings| {
        let (site, before) = (survey(w).unwrap(), saved(w).unwrap());
        let plan = plan(w, site.as_deref(), s, before.as_ref(), Default::default()).unwrap();
        w.begin("Update waterfront");
        apply(w, &plan).unwrap();
        let review = review_edit(w).unwrap();
        w.commit();
        review
    };
    let mut w = World::default();
    change(&mut w, &Settings::default());
    let built = w.snapshot();
    let gate = Settings::default().gatehouse();
    attach_survey(&mut w, &built, built.bounds().lo, 0).unwrap();
    protect_area(&mut w, gate, true).unwrap();
    assert_eq!(site_changes(&w, built.bounds()).unwrap().same, built.count);
    let revised = Settings { raise: 3, half: 4, floors: 3, roof: 1, ..Settings::default() };
    // The same with one more thing to preserve, for the readers of the mods.
    let landmark = Area::at(Pos::new(20, 0, -1));
    let mut extra = w.snapshot();
    change(&mut extra, &Settings { landmarks: vec![landmark], ..revised.clone() });
    let (_, package) = change_package(&extra, delivery_bounds(&extra)).unwrap();
    let cleared = clear_count(&package, delivery_bounds(&package)).unwrap();
    assert_eq!((extra.count, package.count, cleared), (120_138, 79_877, 37_036));
    assert_eq!((package.get(landmark.lo), extra.get(landmark.lo)), (Id::AIR, built.get(landmark.lo)));
    let fixtures = |after: &World, delta: &World, kind: &str| {
        let after = World { intent: Default::default(), ..after.snapshot() };
        for format in [Format::Axiom, Format::Litematica] {
            exported(&built, &format!("waterfront{kind}-before"), format);
            exported(&after, &format!("waterfront{kind}-after"), format);
            exported(delta, &format!("waterfront{kind}-delta"), format);
        }
    };
    fixtures(&extra, &package, "");

    let review = change(&mut w, &revised);
    let area = delivery_bounds(&w);
    let (changes, package) = change_package(&w, area).unwrap();
    let cleared = clear_count(&package, delivery_bounds(&package)).unwrap();
    assert_eq!((w.count, package.count, cleared), (120_143, 79_880, 37_031));
    assert_eq!((changes.fill, changes.excavation, changes.blocked().count()), (23_376, 37_031, 0));
    assert_eq!(changes.additions + changes.fill + changes.replacements, 79_880);
    // The gate counts the same in an edit that makes all of them.
    let gate = review.unwrap().changes;
    assert_eq!((&gate.list, gate.replacements), (&changes.list, changes.replacements));
    let ready = Delivery::prepare(&w, None).unwrap();
    assert_eq!((ready.findings.count, ready.cleared), (0, 37_031));
    fixtures(&w, &package, "-brief");
    for format in [Format::Axiom, Format::Litematica] {
        let read =
            load_bytes(&export_bytes(&package, format, delivery_bounds(&package), None).unwrap()).unwrap();
        let mut applied = built.snapshot();
        let area = delivery_bounds(&read);
        Pattern::copy(&read, area, false).unwrap().stamp(&mut applied, area.lo, Default::default()).unwrap();
        applied.intent = Default::default();
        assert_eq!(applied.count, w.count);
        w.visit(w.bounds(), |p, id| assert_eq!(applied.get(p), id, "{p}"));
        // Surveyed again, nothing is left to do.
        attach_survey(&mut w, &applied, applied.bounds().lo, 0).unwrap();
        assert_eq!(site_changes(&w, w.bounds()).unwrap().total(), 0);
        attach_survey(&mut w, &built, built.bounds().lo, 0).unwrap();
    }
}
