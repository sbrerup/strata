//! Phases, furnishing tasks, crews and sheets on finished builds.

use std::collections::BTreeMap;
use std::path::Path;
use strata_core::format::{load_bytes, load_file, project_bytes};
use strata_core::{Area, Pos, World, block};
use strata_plan::crew::crew_inventory;
use strata_plan::manifest::furnishing_tasks;
use strata_plan::materials::Materials;
use strata_plan::phases::{Phase, Phases, Work, audit_phases};
use strata_plan::sheets::print_phases;

fn open(name: &str) -> World {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
    load_file(&path).unwrap().world
}

#[test]
fn a_viaduct_from_its_parts() {
    let mut w = open("Suncrest Viaduct.strata");
    let mut plan = Phases::from_parts(&w);
    let audit = audit_phases(&w, &plan).unwrap();
    assert_eq!((audit.duplicates, audit.gaps, audit.ready()), (4595, 0, false));
    assert!(crew_inventory(&audit).unwrap_err().0.starts_with("Resolve overlapping work"));
    plan.prioritize = true;
    let audit = audit_phases(&w, &plan).unwrap();
    assert!(audit.ready() && !crew_inventory(&audit).unwrap().is_empty());
    assert_eq!(audit.assigned.iter().sum::<i64>(), 13_344);
    assert_eq!(
        audit.summary(w.count),
        "13,344 blocks   ·   0 furnishing tasks   ·   Unassigned 0 blocks and 0 tasks   ·   4,595 extra claims resolved"
    );

    let plan = Phases::split(w.bounds(), 0).unwrap();
    let audit = audit_phases(&w, &plan).unwrap();
    assert!(audit.ready() && audit.crews.len() == 2 && audit.claims() == 0);
    let sum = |list: fn(&Materials) -> &BTreeMap<String, i64>| {
        let mut total = BTreeMap::new();
        for (item, n) in audit.crews.values().flat_map(list) {
            *total.entry(item.clone()).or_insert(0) += n;
        }
        total
    };
    let all = Materials::of(&w, w.bounds());
    assert_eq!(sum(|m| &m.inventory), all.inventory);
    assert_eq!(sum(|m| &m.blocks), all.blocks);
    assert_eq!(sum(|m| &m.actions), all.actions);
    let csv = crew_inventory(&audit).unwrap();
    assert!(["Crew A", "Crew B", "minecraft:cut_sandstone"].iter().all(|s| csv.contains(s)));

    w.edit("Assign phases", |w| plan.save(w)).unwrap();
    let mut saved = load_bytes(&project_bytes(&w).unwrap()).unwrap();
    saved.parts_mut().clear();
    assert_eq!(Phases::read(&saved).unwrap(), plan);
    w.undo();
    assert_eq!(Phases::read(&w).unwrap(), Phases::default());
}
#[test]
fn a_mill_with_gaps() {
    let w = open("Briarwind Mill.strata");
    let mut plan = Phases::from_parts(&w);
    let audit = audit_phases(&w, &plan).unwrap();
    assert_eq!((audit.gaps, audit.duplicates), (3877, 0));
    // The gap that is shown is the first one from the bottom up.
    let mut lowest: Option<Pos> = None;
    w.visit(w.bounds(), |p, _| {
        let free = !plan.rows.iter().any(|r| r.areas.iter().any(|a| a.has(p)));
        if free && lowest.is_none_or(|q| (p.y, p.z, p.x) < (q.y, q.z, q.x)) {
            lowest = Some(p);
        }
    });
    assert_eq!(audit.gap, lowest);
    plan.rows.push(Phase::new("Complete mill", "Crew B", vec![]));
    assert!(audit_phases(&w, &plan).unwrap().ready());
}
#[test]
fn a_shop_and_its_furnishings() {
    let w = open("Furnished Shop.strata");
    let tasks = furnishing_tasks(&w, None, 0).unwrap();
    assert_eq!((w.count, w.entities.len(), tasks.len()), (68, 8, 20));
    let plan = Phases::separate_furnishings(&w);
    let audit = audit_phases(&w, &plan).unwrap();
    assert!(audit.ready());
    assert_eq!((audit.assigned[0], audit.assigned_tasks[1], audit.missing_tasks), (68, 20, 0));
    let sheets = print_phases(&w, &plan).unwrap();
    assert!(sheets.pages >= 3);
    // Blocks alone leave every task without a crew.
    let mut blocks = plan.clone();
    blocks.rows.truncate(1);
    let audit = audit_phases(&w, &blocks).unwrap();
    assert_eq!((audit.missing_tasks, audit.gaps, audit.ready()), (20, 0, false));
    assert_eq!(audit.gap, Some(tasks[0].at));
    let area = Area::at(tasks[0].at);
    let there = furnishing_tasks(&w, Some(area), 0).unwrap();
    assert!(!there.is_empty() && there.len() < 20 && there.iter().all(|t| t.at == area.lo));
}
#[test]
fn saved_plans() {
    let mut w = World::default();
    let area = Area::new(Pos::ZERO, Pos::new(3, 0, 0));
    area.cells().for_each(|p| w.put(p, block("stone")).unwrap());
    let mut plan = Phases::split(area, 0).unwrap();
    plan.save(&mut w).unwrap();
    assert_eq!(w.extensions["ConstructionPhases"].int("Version", 0), 1);
    plan.rows[1].scope = Work::Furnishings;
    plan.save(&mut w).unwrap();
    let tag = &w.extensions["ConstructionPhases"];
    assert_eq!((tag.int("Version", 0), tag.list_of("Rows")[0].has("Scope")), (2, false));
    assert_eq!(Phases::read(&w).unwrap(), plan);
    let mut newer = w.snapshot();
    newer.extensions_mut().get_mut("ConstructionPhases").unwrap().set("Version", 3);
    assert_eq!(Phases::read(&newer).unwrap_err().0, "Unknown construction plan format.");
    let mut odd = w.snapshot();
    let rows = odd.extensions_mut().get_mut("ConstructionPhases").unwrap().get_mut("Rows").unwrap();
    rows.items_mut().unwrap()[1].set("Scope", 9);
    assert_eq!(Phases::read(&odd).unwrap_err().0, "Unknown phase work type.");
    Phases::default().save(&mut w).unwrap();
    assert!(w.extensions.is_empty());

    assert!(Phases::split(Area::at(Pos::ZERO), 0).is_err());
    let odd = Phases::split(Area::new(Pos::ZERO, Pos::new(4, 0, 0)), 0).unwrap();
    assert_eq!((odd.rows[0].areas[0].hi.x, odd.rows[1].areas[0].lo.x), (1, 2));
    assert_eq!(Phases::split_axis(Area::new(Pos::ZERO, Pos::new(2, 2, 2))), 0);
    assert_eq!(Phases::split_axis(Area::new(Pos::ZERO, Pos::new(1, 2, 2))), 2);

    let mut bad = plan.clone();
    bad.rows[0].areas.clear();
    assert_eq!(bad.validate().unwrap_err().0, "Only the last phase can take the remaining blocks.");
    bad = plan.clone();
    bad.rows[0].name = " ".into();
    assert_eq!(bad.validate().unwrap_err().0, "Use 1–80 characters for each phase and crew name.");
    bad = plan.clone();
    bad.rows[0].areas = vec![area; 8193];
    assert_eq!(bad.validate().unwrap_err().0, "Use up to 8,192 phase regions inside the project limits.");
    plan.assign_remaining();
    assert_eq!((plan.add_region(area), plan.remainder(), &*plan.rows[2].name), (2, Some(3), "Phase 3"));
    assert_eq!((plan.shift(2, true), plan.shift(3, false), plan.shift(2, false)), (None, None, Some(1)));
}
#[test]
fn regions_of_one_phase_never_clash() {
    let mut w = World::default();
    let area = Area::new(Pos::ZERO, Pos::new(3, 0, 0));
    area.cells().for_each(|p| w.put(p, block("stone")).unwrap());
    let same = Phase::new("A", "One", vec![area, Area::at(Pos::X), Area::at(Pos::X)]);
    let other = Phase::new("B", "Two", vec![Area::at(Pos::X), Area::at(Pos::X), Area::at(Pos::new(2, 0, 0))]);
    let audit = audit_phases(&w, &Phases { rows: vec![same, other], prioritize: false }).unwrap();
    assert_eq!((audit.assigned, audit.overlaps, audit.duplicates), (vec![4, 0], vec![0, 2], 2));
    assert_eq!(audit.conflict, Some(Pos::X));
}
