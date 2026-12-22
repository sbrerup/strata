//! The same answers as the old program gave, and its projects read and continued.
//! The files in data/old were written by the old program's own code.

use std::path::{Path, PathBuf};
use strata_core::format::load_file;
use strata_core::intent::coverage_sections;
use strata_core::{Area, Pos, World};
use strata_plan::crew::crew_inventory;
use strata_plan::manifest::furnishing_tasks;
use strata_plan::phases::{Phase, Phases, Work, audit_phases};
use strata_plan::reconcile::*;
use strata_plan::routes::{WalkOptions, trace_project};
use strata_plan::sheets::print_phases;
use strata_plan::team::{Choices, MergePlan, merge_drafts};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}
fn open(name: &str) -> World {
    load_file(&data().join(name)).unwrap().world
}
fn old(name: &str) -> String {
    let path = data().join("old").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}
fn comma(p: Pos) -> String {
    format!("{},{},{}", p.x, p.y, p.z)
}
#[track_caller]
fn same_text(name: &str, ours: &str, theirs: &str) {
    for (i, (a, b)) in ours.lines().zip(theirs.lines()).enumerate() {
        assert_eq!(a, b, "{name}, line {}", i + 1);
    }
    assert_eq!(ours.len(), theirs.len(), "{name}");
}
/// Everything but the time of writing and the compression.
#[track_caller]
fn same_world(a: &World, b: &World) {
    assert_eq!((a.count, &a.title, &a.parts, &a.entities), (b.count, &b.title, &b.parts, &b.entities));
    // The same cells are cleared, though in other boxes.
    let cleared = |w: &World| coverage_sections(&w.intent, w.intent.bounds()).unwrap();
    assert!(cleared(a) == cleared(b), "the cleared cells differ");
    assert!(a.extensions == b.extensions, "the saved settings differ");
    let list = |w: &World| {
        let mut cells = vec![];
        w.visit(w.bounds(), |p, id| cells.push(((p.y, p.z, p.x), id, w.tile(p).cloned())));
        cells.sort_unstable_by_key(|c| c.0);
        cells
    };
    assert!(list(a) == list(b), "the blocks differ");
}

#[test]
fn furnishing_tasks_match() {
    let shop = open("Furnished Shop.strata");
    let ours: String = furnishing_tasks(&shop, None, 0)
        .unwrap()
        .iter()
        .map(|f| {
            format!(
                "{} | {} | {} | {} | {} | {}\n",
                comma(f.at),
                f.category,
                f.item,
                f.instruction,
                f.quantity,
                f.index
            )
        })
        .collect();
    same_text("tasks", &ours, &old("shop.tasks.txt"));
}

#[test]
fn audits_and_crew_lists_match() {
    let (shop, bridge) = (open("Furnished Shop.strata"), open("Suncrest Viaduct.strata"));
    let mill = open("Briarwind Mill.strata");
    let mut rooms = Phase::new("Construction", "Crew A", vec![strata_core::objects::delivery_bounds(&shop)]);
    rooms.scope = Work::Blocks;
    let mut fit = Phase::new("Furnishings", "Crew B", vec![]);
    fit.scope = Work::Furnishings;
    let parts = Phases::from_parts(&bridge);
    let ordered = Phases { prioritize: true, ..parts.clone() };
    let draft = Phases::from_parts(&mill);
    let mut whole = draft.clone();
    whole.rows.push(Phase::new("Complete mill", "Crew B", vec![]));
    assert_eq!(whole, Phases::read(&open("old/mill-phases.strata")).unwrap(), "saved phases read back");
    let mut saved = mill.snapshot();
    whole.save(&mut saved).unwrap();
    same_world(&saved, &open("old/mill-phases.strata"));
    for (name, w, plan) in [
        ("shop", &shop, Phases { rows: vec![rooms, fit], prioritize: false }),
        ("bridge-split", &bridge, Phases::split(bridge.bounds(), 0).unwrap()),
        ("bridge-parts", &bridge, parts),
        ("bridge-order", &bridge, ordered),
        ("mill-parts", &mill, draft),
        ("mill-all", &mill, whole),
    ] {
        let audit = audit_phases(w, &plan).unwrap();
        let mut text =
            format!("{} {} {} {}\n", audit.gaps, audit.duplicates, audit.missing_tasks, audit.repeated_tasks);
        audit.assigned.iter().chain(&audit.overlaps).for_each(|n| text += &format!("{n} "));
        same_text(name, &text, &old(&format!("{name}.audit.txt")));
        let list = data().join("old").join(format!("{name}.csv"));
        assert_eq!(audit.ready(), list.exists());
        if audit.ready() {
            same_text(name, &crew_inventory(&audit).unwrap(), &std::fs::read_to_string(list).unwrap());
            let pages = print_phases(w, &plan).unwrap().pages.to_string();
            same_text(name, &pages, &old(&format!("{name}.pages.txt")));
        }
    }
}

fn routes(name: &str, w: &World, area: Area) {
    let mut failures = vec![];
    let text = old(&format!("{name}.routes.txt"));
    for line in text.lines() {
        let (question, answer) = line.split_once('|').unwrap();
        let q: Vec<&str> = question.split(';').collect();
        let point = |s: &str| {
            let v: Vec<i32> = s.split(',').map(|n| n.parse().unwrap()).collect();
            Pos::new(v[0], v[1], v[2])
        };
        let options = WalkOptions { open_doors: q[2] == "1", ladders: q[3] == "1" };
        let r = trace_project(w, area, point(q[0]), point(q[1]), options).unwrap();
        let ours = format!(
            "{} {} {} {} {} {} {} {} {}|{}|{}|{}",
            r.floors,
            r.interior,
            r.stairs,
            r.blocked,
            r.columns,
            r.repeated,
            r.length.map_or(-1, |n| n as i64),
            r.vertical,
            r.path.len(),
            r.obstacle.filter(|_| !r.found()).map_or("-".into(), comma),
            r.uncertain.len(),
            r.reason
        );
        if ours != answer {
            failures.push(format!("{question}\n  old {answer}\n  new {ours}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{name}: {} of {}\n{}",
        failures.len(),
        text.lines().count(),
        failures[..failures.len().min(6)].join("\n")
    );
}

#[test]
fn walking_routes_match() {
    let (mill, bridge) = (open("Briarwind Mill.strata"), open("Suncrest Viaduct.strata"));
    routes("mill", &mill, mill.bounds());
    routes("bridge", &bridge, bridge.bounds());
    let shop = open("Furnished Shop.strata");
    routes("Furnished Shop", &shop, shop.bounds());
}

fn review_text(r: &SiteReview) -> String {
    let mut t: String = r.counts.iter().map(|n| format!("{n} ")).collect();
    t += &format!("work {} approved {}\n", r.work, i32::from(r.approved));
    for d in &r.cells {
        t += &format!(
            "{} | {} {} {}{}{}{} {}\n",
            comma(d.at),
            d.status as i32,
            d.decision as i32,
            i32::from(d.protected),
            i32::from(d.objects),
            i32::from(d.may_add),
            i32::from(d.withdrawn),
            d.change.map_or(-1, |i| i as i32)
        );
    }
    for c in &r.changes {
        let hash: String = c.fingerprint().unwrap().iter().map(|b| format!("{b:02x}")).collect();
        t += &format!("{}\n{hash}\n", c.instructions());
    }
    t
}

#[test]
fn construction_progress_continues() {
    let mut w = open("old/progress.strata");
    let review = reconcile_site(&w).unwrap();
    same_text("decided", &review_text(&review), &old("progress-decided.txt"));
    let issued = open("old/package.strata");
    let package = WorkPackage::new(&w).unwrap();
    same_world(&package.world, &issued);
    same_text("package", &work_inventory(&issued).unwrap(), &old("package.csv"));
    assert_eq!(package.id, old("package-id.txt"), "the issued package is recognised");
    let before = w.extensions["Reconciliation"].clone();
    issue_work(&mut w).unwrap();
    assert_eq!(w.extensions["Reconciliation"], before);

    let adopted = open("old/adopted.strata");
    same_text("adopted", &review_text(&reconcile_site(&adopted).unwrap()), &old("adopted.txt"));
    let i = review.cells.iter().position(|d| d.may(Decision::Adopt) && d.at.x == 2).unwrap();
    resolve_site(&mut w, &review, &[i], Decision::Adopt).unwrap();
    let time = |w: &World| {
        w.extensions["Reconciliation"]
            .get("Decisions")
            .unwrap()
            .get(&review.snapshot)
            .unwrap()
            .get("2,61,-2")
            .unwrap()
            .get("Time")
            .cloned()
            .unwrap()
    };
    let archive = w.extensions_mut().get_mut("Reconciliation").unwrap().get_mut("Decisions").unwrap();
    archive.get_mut(&review.snapshot).unwrap().get_mut("2,61,-2").unwrap().set("Time", time(&adopted));
    same_world(&w, &adopted);
}

#[test]
fn installed_object_changes_continue() {
    let w = open("old/market.strata");
    // A position is written as such now.
    let said = old("market.txt").replace("Pos=[", "").replace("0.5]", "0.5");
    same_text("market", &review_text(&reconcile_site(&w).unwrap()), &said);
    same_world(&corrected_survey_copy(&w).unwrap(), &open("old/market-copy.strata"));
    let agreed = open("old/market-agreed.strata");
    assert!(reconcile_site(&agreed).unwrap().can_agree());
}

#[test]
fn merged_drafts_match() {
    let (ours, theirs) = (open("old/ours.strata"), open("old/theirs.strata"));
    let text = |plan: &MergePlan| {
        let mut t = format!("incoming {} remote {}\n", plan.incoming, plan.remote.len());
        for c in &plan.conflicts {
            t += &format!("{} | {} | {} | {}\n", c.key, c.label, c.ours, c.theirs);
        }
        t
    };
    let plan = merge_drafts(&ours, &theirs, &Choices::new()).unwrap();
    same_text("merge", &text(&plan), &old("merge.txt"));
    for (take, side) in [(false, "ours"), (true, "theirs")] {
        let choices: Choices = plan.conflicts.iter().map(|c| (c.key.clone(), take)).collect();
        let done = merge_drafts(&ours, &theirs, &choices).unwrap();
        assert!(done.ready());
        same_text(side, &text(&done), &old(&format!("merged-{side}.txt")));
        same_world(&done.result, &open(&format!("old/merged-{side}.strata")));
    }
}
