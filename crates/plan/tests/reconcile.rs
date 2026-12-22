//! Construction progress from the first survey to the next baseline.

use std::path::Path;
use std::sync::Arc;
use strata_core::format::{Format, export_bytes, load_bytes, load_file, project_bytes};
use strata_core::intent::clear_count;
use strata_core::objects::{delivery_bounds, stamp_entities};
use strata_core::pattern::Stamp;
use strata_core::site::object_key;
use strata_core::survey::{attach_survey, protect_area};
use strata_core::{Area, Id, Pattern, Pos, Tag, World, block};
use strata_plan::delivery::has_installed_objects;
use strata_plan::installed::{describe_detail, retained_objects};
use strata_plan::phases::{Phase, Phases, Work};
use strata_plan::reconcile::*;
use strata_plan::revisions::{SavedView, checkpoint, revision_design};

fn at(x: i32) -> Pos {
    Pos::new(x, 61, -2)
}
fn cell(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn approve(w: &mut World, name: &str) -> String {
    let view = SavedView {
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
    };
    w.edit("Approve revision", |w| checkpoint(w, name, true, &view)).unwrap()
}
fn import(w: &mut World, survey: &World, anchor: Pos) -> String {
    w.edit("Import construction survey", |w| record_survey(w, survey, anchor, 0)).unwrap()
}
fn again(w: &World) -> World {
    load_bytes(&project_bytes(w).unwrap()).unwrap()
}
fn place(w: &mut World, p: Pos, name: &str) {
    w.put(p, block(name)).unwrap();
}
fn doubles(v: [f64; 3]) -> Tag {
    Tag::list(v.map(Tag::Double).to_vec())
}
fn renew(e: &mut Tag) {
    let (a, b) = uuid::Uuid::new_v4().as_u64_pair();
    e.set("UUID", Tag::Ints(vec![(a >> 32) as i32, a as i32, (b >> 32) as i32, b as i32]));
}
fn stand(position: [f64; 3]) -> Tag {
    let mut e = Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", doubles(position))]);
    renew(&mut e);
    e
}
/// Paste a package at its own place, as a mod would.
fn paste(site: &mut World, package: &World) {
    let area = delivery_bounds(package);
    Pattern::copy(package, area, false).unwrap().stamp(site, area.lo, Stamp::default()).unwrap();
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

#[test]
fn a_base_from_survey_to_baseline() {
    let mut original = World { title: "Survival base".into(), ..World::default() };
    (0..8).for_each(|x| place(&mut original, at(x) - Pos::Y, "dirt"));
    place(&mut original, at(3), "stone");
    place(&mut original, at(5), "dirt");
    let anchor = original.bounds().lo;
    let mut w = World::default();
    attach_survey(&mut w, &original, anchor, 0).unwrap();
    for x in 0..4 {
        place(&mut w, at(x), if x == 2 { "oak_planks" } else { "stone" });
    }
    w.intent.mark(Area::at(at(5)), true, "").unwrap();
    let initial = approve(&mut w, "Initial base");
    let terrain = w.extensions["Survey"].clone();
    assert!(!reconcile_site(&w).unwrap().ready());

    let mut live = original.snapshot();
    live.title = "Mid-build".into();
    for (x, name) in [(0, "stone"), (2, "spruce_planks"), (3, "air"), (4, "glass")] {
        place(&mut live, at(x), name);
    }
    let incoming = import(&mut w, &live, anchor);
    let read = reconcile_site(&w).unwrap();
    assert_eq!((read.counts, read.approved, read.work), ([1, 2, 1, 1, 1], true, 2));
    let status: Vec<_> = read.cells.iter().map(|d| (d.at, d.status)).collect();
    use Completion::*;
    assert_eq!(
        status,
        [
            (at(0), Complete),
            (at(1), Outstanding),
            (at(2), Different),
            (at(3), Conflict),
            (at(4), NewOnSite),
            (at(5), Outstanding),
        ]
    );
    assert_eq!(read.matching(Filter::NeedsReview), [2, 3, 4]);
    assert_eq!(
        read.row(&w, 2)[2..],
        ["minecraft:air", "minecraft:spruce_planks", "minecraft:oak_planks", "Review"]
    );
    assert_eq!(
        read.row(&w, 5)[..5],
        ["→  Outstanding", "5, 61, -2", "minecraft:dirt", "minecraft:dirt", "Clear"]
    );
    assert_eq!(read.total(Outstanding), "→  Outstanding   2");
    let work = remaining_work(&w).unwrap();
    assert_eq!((work.count, work.get(at(1)), work.get(at(3))), (1, block("stone"), Id::AIR));
    assert!(work.intent.clears(at(5)));

    let mut guarded = w.snapshot();
    protect_area(&mut guarded, Area::at(at(2)), true).unwrap();
    let locked = reconcile_site(&guarded).unwrap();
    assert_eq!((locked.cells[2].status, locked.cells[2].protected), (Conflict, true));
    assert_eq!(locked.row(&guarded, 2)[5], "Protected");
    assert!(resolve_site(&mut guarded, &locked, &[2], Decision::Repair).is_err());

    assert!(read.available(&[3], Decision::Repair) && !read.available(&[3, 4], Decision::Repair));
    w.edit("Review site changes", |w| resolve_site(w, &read, &[3], Decision::Repair)).unwrap();
    assert_eq!(reconcile_site(&w).unwrap().work, 3);
    w.edit("Review site changes", |w| resolve_site(w, &read, &[2, 4], Decision::Adopt)).unwrap();
    assert_eq!((w.get(at(2)), w.get(at(4))), (block("spruce_planks"), block("glass")));
    let adopted = reconcile_site(&w).unwrap();
    assert_eq!((adopted.cells[4].status, adopted.cells[4].decision), (Complete, Decision::Adopt));
    assert_eq!(issue_work(&mut w).unwrap_err().0, "Approve this design and its site before issuing work.");
    let approval = approve(&mut w, "Updated base");
    let first = revision_design(&w, &initial).unwrap().unwrap();
    assert_eq!((first.get(at(2)), first.get(at(4))), (block("oak_planks"), Id::AIR));

    let id = w.edit("Issue work package", issue_work).unwrap();
    assert_eq!(issue_work(&mut w).unwrap(), id, "the same package is kept once");
    let items = archive_items(&w).unwrap();
    assert_eq!(items.iter().filter(|i| i.package).count(), 1);
    let package = items.iter().find(|i| i.package).unwrap();
    let opened = open_archive(&w, package).unwrap();
    assert!(opened.current && !opened.note.ends_with("3, 61, -2"));
    assert!(opened.note.starts_with("Approved Updated base   ·   Survey "), "{}", opened.note);
    assert!(reconcile_site(&w).unwrap().heading().ends_with("     ·     Approved Updated base"));
    let survey = open_archive(&w, items.iter().find(|i| !i.package).unwrap()).unwrap();
    assert!(!survey.current && survey.note.starts_with("Read-only survey "));

    let mut restored = again(&w);
    let archive = restored.extensions["Reconciliation"].clone();
    let record = archive.get("Packages").unwrap().get(&id).unwrap();
    assert_eq!((record.text("Survey"), record.text("Approval")), (&*incoming, &*approval));
    let Some(Tag::Bytes(data)) = record.get("Data") else { panic!() };
    let delta = load_bytes(data).unwrap();
    assert_eq!((delta.count, clear_count(&delta, delivery_bounds(&delta)).unwrap()), (2, 1));
    assert_eq!(delta.get(at(3)), block("stone"));
    let mut finished = live.snapshot();
    paste(&mut finished, &delta);
    for x in 0..8 {
        assert_eq!(finished.get(at(x) - Pos::Y), block("dirt"));
        assert_eq!(finished.get(at(x)), w.get(at(x)));
    }
    record_survey(&mut restored, &finished, anchor, 0).unwrap();
    let verified = reconcile_site(&restored).unwrap();
    assert_eq!((verified.work, verified.counts), (0, [6, 0, 0, 0, 0]));
    assert!(!open_archive(&restored, package).unwrap().current, "a newer survey makes it history");
    agree_survey(&mut restored).unwrap();
    finished.put(at(1), Id::AIR).unwrap();
    record_survey(&mut restored, &finished, anchor, 0).unwrap();
    let maintenance = reconcile_site(&restored).unwrap();
    assert_eq!((maintenance.counts[3], maintenance.work), (1, 0), "a loss after agreement is a conflict");
    assert_eq!(restored.extensions["Survey"], terrain);
}

#[test]
fn an_offset_site_with_furniture() {
    let mut floor = World::default();
    (0..=6).for_each(|x| place(&mut floor, cell(x, 0, 0), "stone_bricks"));
    place(&mut floor, cell(4, 1, 0), "dirt");
    let offset = cell(-20, 63, 42);
    let mut w = World::default();
    attach_survey(&mut w, &floor, offset, 0).unwrap();
    let object = stand([-17.5, 64.0, 42.5]);
    w.entities_mut().push(object.clone());
    place(&mut w, offset + cell(1, 1, 0), "stone");
    w.intent.mark(Area::at(offset + cell(4, 1, 0)), true, "").unwrap();
    let reference = approve(&mut w, "Furnished base");
    import(&mut w, &floor, offset);
    let package = remaining_work(&w).unwrap();
    let cleared = clear_count(&package, delivery_bounds(&package)).unwrap();
    assert_eq!((package.count, package.entities.len(), cleared), (1, 1, 1));
    let question = reconcile_site(&w).unwrap().issue_question(&package).unwrap();
    assert!(question.starts_with("Archive 1 block, 1 removal and 1 entity for the approved design?"));

    let mut staffed = again(&w);
    let mut floor_plan = Phase::new("Floor", "Masons", vec![delivery_bounds(&w)]);
    floor_plan.scope = Work::Blocks;
    let mut plan = Phases { rows: vec![floor_plan], prioritize: false };
    plan.save(&mut staffed).unwrap();
    let error = issue_work(&mut staffed).unwrap_err().0;
    assert!(error.ends_with("Construction phases. Check -18, 64, 42."), "{error}");
    let mut fit_out = Phase::new("Fit out", "Decorators", vec![]);
    fit_out.scope = Work::Furnishings;
    plan.rows.push(fit_out);
    plan.save(&mut staffed).unwrap();
    let id = issue_work(&mut staffed).unwrap();
    let Some(Tag::Bytes(data)) =
        staffed.extensions["Reconciliation"].get("Packages").and_then(|p| p.get(&id)?.get("Data")).cloned()
    else {
        panic!()
    };
    let assigned = load_bytes(&data).unwrap();
    assert_eq!(Phases::read(&assigned).unwrap(), plan);
    let csv = work_inventory(&assigned).unwrap();
    for part in [
        "\"Decorators\",\"Object\",\"minecraft:armor_stand\"",
        "\"Masons\",Action,\"Remove existing block\",1",
        &reference,
    ] {
        assert!(csv.contains(part), "{part}\n{csv}");
    }
    assert_eq!(work_sheets(&assigned).unwrap().pages, 2);

    for format in [Format::Axiom, Format::Litematica] {
        let imported = load_bytes(&exported(&package, "progress", format)).unwrap();
        assert_eq!((&imported.entities, imported.count), (&package.entities, 1));
        assert_eq!(imported.get(offset + cell(1, 1, 0)), block("stone"));
        assert!(imported.intent.clears(offset + cell(4, 1, 0)));
        let mut site = strata_core::survey::survey(&w).unwrap().unwrap().terrain.snapshot();
        paste(&mut site, &imported);
        let mut proposal = w.snapshot();
        record_survey(&mut proposal, &site, offset, 0).unwrap();
        let verified = reconcile_site(&proposal).unwrap();
        assert_eq!((verified.work, verified.counts[0], site.entities.len()), (0, 3, 1));
        assert_ne!(site.entities[0].get("UUID"), object.get("UUID"));
        site.entities_mut()[0].set("Small", Tag::Byte(1));
        record_survey(&mut proposal, &site, offset, 0).unwrap();
        let detail = reconcile_site(&proposal).unwrap();
        assert_eq!((detail.counts[2], detail.work), (1, 0), "no second stand to correct the first");
        let i = detail.cells.iter().position(|d| d.objects).unwrap();
        assert_eq!(detail.row(&proposal, i)[5], "Review in place");

        let furniture = World { entities: package.entities.clone(), ..World::default() };
        let furniture = load_bytes(&exported(&furniture, "furniture", format)).unwrap();
        assert!(furniture.count == 0 && furniture.intent.is_empty());
        assert_eq!(furniture.entities, package.entities);
    }
}

#[test]
fn a_lamp_keeps_its_floor() {
    let mut foundation = World::default();
    place(&mut foundation, Pos::ZERO, "stone");
    let mut w = World::default();
    attach_survey(&mut w, &foundation, Pos::ZERO, 0).unwrap();
    w.intent.mark(Area::at(Pos::ZERO), true, "").unwrap();
    place(&mut foundation, Pos::Y, "lantern");
    approve(&mut w, "Excavation");
    import(&mut w, &foundation, Pos::ZERO);
    let error = remaining_work(&w).unwrap_err().0;
    assert!(error.contains("site block at 0, 1, 0"), "{error}");
}

#[test]
fn a_withdrawn_deck() {
    let mut foundation = World::default();
    place(&mut foundation, Pos::ZERO, "stone");
    let mut w = World::default();
    attach_survey(&mut w, &foundation, Pos::ZERO, 0).unwrap();
    place(&mut w, Pos::Y, "oak_planks");
    approve(&mut w, "Built deck");
    let mut deck = foundation.snapshot();
    place(&mut deck, Pos::Y, "oak_planks");
    import(&mut w, &deck, Pos::ZERO);
    agree_survey(&mut w).unwrap();
    w.edit("Delete", |w| w.put(Pos::Y, Id::AIR)).unwrap();
    approve(&mut w, "Withdraw deck");
    import(&mut w, &deck, Pos::ZERO);
    let withdrawal = reconcile_site(&w).unwrap();
    assert_eq!((withdrawal.approved, withdrawal.work, withdrawal.counts[3]), (true, 0, 1));
    assert!(withdrawal.cells[0].withdrawn && remaining_work(&w).unwrap().intent.is_empty());
    assert_eq!(withdrawal.row(&w, 0)[4..], ["Withdrawn from design", "Keep or mark for removal"]);

    let mut keep = again(&w);
    let review = reconcile_site(&keep).unwrap();
    resolve_site(&mut keep, &review, &[0], Decision::Preserve).unwrap();
    assert_eq!(reconcile_site(&keep).unwrap().cells[0].decision, Decision::Preserve);
    agree_survey(&mut keep).unwrap();
    record_survey(&mut keep, &deck, Pos::ZERO, 0).unwrap();
    assert!(reconcile_site(&keep).unwrap().cells.is_empty() && !keep.intent.clears(Pos::Y));

    w.edit("Review site changes", |w| resolve_site(w, &withdrawal, &[0], Decision::Clear)).unwrap();
    assert!(w.intent.clears(Pos::Y) && !reconcile_site(&w).unwrap().approved);
    let error = resolve_site(&mut w, &withdrawal, &[0], Decision::Clear).unwrap_err().0;
    assert_eq!(error, "The draft changed. Review the withdrawn block again.");
    approve(&mut w, "Remove deck");
    let removal = remaining_work(&w).unwrap();
    assert!(removal.count == 0 && removal.intent.clears(Pos::Y));
    assert_eq!(clear_count(&removal, delivery_bounds(&removal)).unwrap(), 1);
}

struct Market {
    baseline: Vec<u8>,
    installed: World,
    shop: World,
    sign: Tag,
}
fn market() -> Market {
    let mut shop = World::default();
    (0..8).for_each(|x| place(&mut shop, cell(x, 0, 0), "stone"));
    let mut neighbor = stand([6.5, 1.0, 0.5]);
    neighbor.set("equipment", Tag::map([("head", Tag::map([("id", "minecraft:iron_helmet".into())]))]));
    assert!(describe_detail(Some(&neighbor)).contains("head=id=minecraft:iron_helmet"));
    shop.entities_mut().push(neighbor);
    let mut w = World::default();
    attach_survey(&mut w, &shop, Pos::ZERO, 0).unwrap();
    let mut sign = stand([2.5, 1.0, 0.5]);
    sign.set("id", "minecraft:text_display").set("text", "Market");
    sign.set("Rotation", Tag::list(vec![Tag::Float(90.0), Tag::Float(0.0)]));
    w.entities_mut().push(sign.clone());
    approve(&mut w, "Market");
    record_survey(&mut w, &shop, Pos::ZERO, 0).unwrap();
    let mut installed = shop.snapshot();
    stamp_entities(&mut installed, &remaining_work(&w).unwrap().entities, Pos::ZERO, true).unwrap();
    let kept: Vec<_> = retained_objects(&w, &installed).unwrap().into_iter().cloned().collect();
    assert_eq!(kept, *shop.entities, "an installed match is not drawn twice");
    record_survey(&mut w, &installed, Pos::ZERO, 0).unwrap();
    agree_survey(&mut w).unwrap();
    assert!(has_installed_objects(&w) && reconcile_site(&w).unwrap().changes.is_empty());
    Market { baseline: project_bytes(&w).unwrap(), installed, shop, sign }
}

#[test]
fn changes_of_installed_objects() {
    let market = market();
    for name in ["delete", "rename", "move"] {
        let mut w = load_bytes(&market.baseline).unwrap();
        match name {
            "delete" => w.entities_mut().clear(),
            "rename" => drop(w.entities_mut()[0].set("text", "Bakery")),
            _ => drop(w.entities_mut()[0].set("Pos", doubles([4.5, 1.0, 0.5]))),
        }
        assert_eq!(reconcile_site(&w).unwrap().changes.len(), 1);
        assert!(agree_survey(&mut w).is_err());
        approve(&mut w, name);
        let mut current = market.installed.snapshot();
        current.entities_mut().iter_mut().for_each(renew);
        record_survey(&mut w, &current, Pos::ZERO, 0).unwrap();
        let review = reconcile_site(&w).unwrap();
        let choice = if name == "delete" { Decision::Clear } else { Decision::Repair };
        assert_eq!((review.changes.len(), review.cells.len(), review.work), (1, 1, 0));
        assert!(remaining_work(&w).unwrap().entities.is_empty());
        assert!(
            corrected_survey_copy(&w).unwrap_err().0.starts_with("Confirm every installed object change")
        );
        assert!(agree_survey(&mut w).is_err() && issue_work(&mut w).is_err());
        let text = review.changes[0].instructions();
        assert!(text.contains("Market") && text.contains("Rotation=[90"), "{text}");
        assert!(name != "rename" || text.contains("Bakery"));
        assert!(name != "move" || text.contains("4.5"));
        assert!(review.available(&[0], choice) && !review.can_save_copy() && !review.can_agree());
        if name == "move" {
            moved_displays(&w, &current, &review);
        }
        resolve_site(&mut w, &review, &[0], choice).unwrap();
        assert!(agree_survey(&mut w).is_err(), "a confirmation still needs a survey");
        let reopened = again(&w);
        let corrected = corrected_survey_copy(&reopened).unwrap();
        let mut stale = again(&reopened);
        record_survey(&mut stale, &current, Pos::ZERO, 0).unwrap();
        assert!(corrected_survey_copy(&stale).is_err(), "it holds for one survey");
        assert_eq!(corrected.entities.len(), if name == "delete" { 1 } else { 2 });
        assert_eq!(corrected.entities[0], current.entities[0]);
        assert_eq!(reconcile_site(&reopened).unwrap().incoming.entities, current.entities);
        let align = Alignment::suggested(&w, &corrected).unwrap();
        assert_eq!((align.orientation, align.origin), (0, Pos::ZERO));
        for format in [Format::Axiom, Format::Litematica] {
            let mut delivered = load_bytes(&exported(&corrected, &format!("market-{name}"), format)).unwrap();
            assert_eq!(delivered.count, 8);
            let key = |w: &World| object_key(w.entities.iter()).unwrap();
            assert_eq!(key(&delivered), key(&corrected));
            let mut job = again(&reopened);
            for _ in 0..2 {
                delivered.entities_mut().iter_mut().for_each(renew);
                record_survey(&mut job, &delivered, Pos::ZERO, 0).unwrap();
                let result = reconcile_site(&job).unwrap();
                assert_eq!((result.work, result.changes.len()), (0, 0));
                assert_eq!(result.counts[0], i64::from(name != "delete"));
                assert!(remaining_work(&job).unwrap().entities.is_empty());
                agree_survey(&mut job).unwrap();
            }
        }
    }
}
fn moved_displays(w: &World, current: &World, review: &SiteReview) {
    let details = review.details(w, 0);
    assert!(details.starts_with("Agreed    ") && details.contains("Market") && details.contains("4.5"));
    assert_eq!(review.row(w, 0)[5], "Replace in copy");
    let mut anonymous = again(w);
    anonymous.entities_mut()[0].remove("UUID");
    let found = reconcile_site(&anonymous).unwrap();
    assert!(found.changes.len() == 1 && !found.changes[0].removal() && found.work == 0);

    let mut blocked = again(w);
    protect_area(&mut blocked, Area::at(cell(4, 1, 0)), true).unwrap();
    let guarded = reconcile_site(&blocked).unwrap();
    assert!(resolve_site(&mut blocked, &guarded, &[0], Decision::Repair).is_err());

    let mut both = current.snapshot();
    stamp_entities(&mut both, &w.entities, Pos::ZERO, true).unwrap();
    let mut conflict = again(w);
    record_survey(&mut conflict, &both, Pos::ZERO, 0).unwrap();
    let double = reconcile_site(&conflict).unwrap();
    assert!(double.changes.len() == 1 && double.changes[0].ambiguous && double.changes[0].removal());
    assert!(double.work == 0 && agree_survey(&mut conflict).is_err());
    resolve_site(&mut conflict, &double, &[0], Decision::Clear).unwrap();
    let fresh = corrected_survey_copy(&conflict).unwrap();
    assert_eq!((fresh.entities.len(), fresh.entities.last()), (2, both.entities.last()));

    let mut offset = current.snapshot();
    let last = offset.entities.len() - 1;
    offset.entities_mut()[last].set("Pos", doubles([3.5, 1.0, 0.5]));
    record_survey(&mut conflict, &offset, Pos::ZERO, 0).unwrap();
    let partial = reconcile_site(&conflict).unwrap();
    assert!(partial.changes.len() == 1 && partial.changes[0].ambiguous && !partial.changes[0].removal());
    assert!(partial.work == 0 && remaining_work(&conflict).unwrap().entities.is_empty());
}

#[test]
fn two_displays_on_one_cell() {
    let Market { shop, sign, .. } = market();
    let mut other = sign.clone();
    other.set("text", "Town map");
    renew(&mut other);
    let mut shared = shop.snapshot();
    shared.entities_mut().push(other);
    let mut w = World::default();
    attach_survey(&mut w, &shared, Pos::ZERO, 0).unwrap();
    w.entities_mut().push(sign);
    approve(&mut w, "Shared display");
    stamp_entities(&mut shared, &w.entities, Pos::ZERO, true).unwrap();
    record_survey(&mut w, &shared, Pos::ZERO, 0).unwrap();
    agree_survey(&mut w).unwrap();
    w.entities_mut()[0].set("text", "Bakery");
    approve(&mut w, "Shared site revision");
    shared.entities_mut().swap(1, 2);
    shared.entities_mut().iter_mut().for_each(renew);
    record_survey(&mut w, &shared, Pos::ZERO, 0).unwrap();
    let review = reconcile_site(&w).unwrap();
    assert_eq!((review.changes.len(), review.changes[0].index), (1, 1), "only the installed one is claimed");
    resolve_site(&mut w, &review, &[0], Decision::Repair).unwrap();
    let copy = corrected_survey_copy(&w).unwrap();
    assert_eq!((copy.entities[1].text("text"), &copy.entities[2]), ("Bakery", &shared.entities[2]));
    assert_eq!(copy.entities[1].get("UUID"), shared.entities[1].get("UUID"));
    record_survey(&mut w, &copy, Pos::ZERO, 0).unwrap();
    agree_survey(&mut w).unwrap();
}

/// A removed floor of 576 cells, adopted at once.
#[test]
fn many_removed_blocks_stay_a_few_regions() {
    let floor = Area::new(cell(-8, 0, -8), cell(15, 0, 15));
    let mut site = World::default();
    floor.cells().for_each(|p| place(&mut site, p, "stone"));
    place(&mut site, cell(0, 1, 0), "stone");
    let mut w = World::default();
    attach_survey(&mut w, &site, floor.lo, 0).unwrap();
    w.edit("Build", |w| floor.cells().try_for_each(|p| w.put(p, block("oak_planks")))).unwrap();
    approve(&mut w, "Floor");
    let mut now = World::default();
    place(&mut now, cell(0, 1, 0), "stone");
    let kept = |p: &Pos| p.x == p.z;
    floor.cells().filter(kept).for_each(|p| place(&mut now, p, "stone"));
    import(&mut w, &now, cell(-8, 0, -8));
    let before = w.snapshot();
    let review = reconcile_site(&w).unwrap();
    let rows: Vec<usize> =
        (0..review.cells.len()).filter(|i| review.cells[*i].may(Decision::Adopt)).collect();
    assert_eq!(rows.len(), 576 - 24);
    w.edit("Review site changes", |w| resolve_site(w, &review, &rows, Decision::Adopt)).unwrap();
    assert!(w.intent.regions.len() <= floor.sections().volume() as usize);
    for p in floor.cells() {
        assert_eq!((w.get(p).is_air(), w.intent.clears(p)), (!kept(&p), !kept(&p)), "{p:?}");
    }
    let after = reconcile_site(&w).unwrap();
    assert!(after.cells.iter().filter(|d| !kept(&d.at)).all(|d| d.decision == Decision::Adopt));
    w.undo();
    assert!(w.intent == before.intent && w.extensions == before.extensions);
    assert!(floor.cells().all(|p| w.get(p) == before.get(p)));
}
#[test]
fn a_changed_site_and_a_newer_archive() {
    let mut site = World::default();
    place(&mut site, Pos::ZERO, "stone");
    let mut w = World::default();
    assert_eq!(reconcile_site(&w).err().unwrap().0, "Attach an original survey first.");
    attach_survey(&mut w, &site, Pos::ZERO, 0).unwrap();
    record_survey(&mut w, &site, Pos::ZERO, 0).unwrap();
    let mut moved = w.snapshot();
    attach_survey(&mut moved, &site, Pos::X, 0).unwrap();
    let error = reconcile_site(&moved).err().unwrap().0;
    assert_eq!(error, "The original survey changed. Import a fresh complete snapshot for this site.");
    let mut newer = w.snapshot();
    newer.extensions_mut().get_mut("Reconciliation").unwrap().set("Version", 2);
    assert_eq!(reconcile_site(&newer).err().unwrap().0, "Unknown reconciliation format.");
    let mut empty = w.snapshot();
    let archive = empty.extensions_mut().get_mut("Reconciliation").unwrap();
    let id = archive.text("Current").to_owned();
    archive.get_mut("Surveys").unwrap().get_mut(&id).unwrap().remove("Data");
    assert_eq!(reconcile_site(&empty).err().unwrap().0, "Missing saved construction snapshot.");
    let _ = (Arc::<World>::default(), load_file(Path::new("missing.strata")).is_err());
}
