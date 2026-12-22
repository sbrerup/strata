//! Previews of plans, against the results of the old program and its own tests.

mod details;
mod drawing;
mod orders;
mod recorded;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use strata_assist::{Plan, Preview, accept, planner, preview};
use strata_core::format::{Format, export_bytes, load_bytes, load_file};
use strata_core::objects::delivery_bounds;
use strata_core::parts::compare_copies;
use strata_core::{Part, World};
use strata_plan::revisions::compare;

/// A project beside this test, or one that comes with Strata.
fn find(name: &str) -> Option<PathBuf> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::env::var_os("STRATA_SOURCE").map_or_else(|| here.join("../.."), PathBuf::from);
    let folders = ["tests/data/engine", "tests/data", "../core/tests/data"].map(|f| here.join(f)).into_iter();
    let mut files = folders
        .chain([source.join("examples"), source.join("trials")])
        .map(|f| f.join(format!("{name}.strata")));
    files.find(|p| p.is_file())
}
fn open(name: &str) -> World {
    load_file(&find(name).unwrap_or_else(|| panic!("{name} is missing"))).unwrap().world
}
fn plan(steps: &[Value]) -> Plan {
    Plan::read(&json!({"steps": steps})).unwrap()
}
/// A preview whose report agrees with a comparison of the complete projects.
fn draft(w: &World, plan: &Plan) -> Preview {
    let made = preview(w, plan).unwrap_or_else(|e| panic!("{}: {e}", plan.to_value()));
    let full = compare(w, &made.model).unwrap();
    let r = &made.report;
    assert_eq!(
        json!([
            r["added"],
            r["removed"],
            r["replaced"],
            r["changedIntent"],
            r["partsChanged"],
            r["objectsChanged"]
        ]),
        json!([full.added, full.removed, full.updated, full.changed_intent, full.parts, full.objects]),
    );
    made
}
fn run(w: &World, steps: &[Value]) -> Preview {
    draft(w, &plan(steps))
}
/// What the offline planner makes of a request.
fn order(w: &World, request: &str) -> Preview {
    draft(w, &planner::plans(w, request, None).unwrap()[0])
}
fn refusal(w: &World, steps: &[Value]) -> String {
    match preview(w, &plan(steps)) {
        Ok(made) => panic!("accepted {}", made.report),
        Err(e) => e.0,
    }
}
fn apply(w: &mut World, made: &Preview) {
    w.edit("Review", |w| accept(w, made)).unwrap();
}
fn milestone(made: &Preview, i: usize) -> &Value {
    &made.report["milestones"][i]
}
/// How many cells of the copies differ from the part.
fn stale(w: &World, part: &Part) -> usize {
    compare_copies(w, part, true).unwrap().total()
}
fn round_trip(w: &World) {
    for format in [Format::Strata, Format::Litematica, Format::Axiom] {
        let loaded = load_bytes(&export_bytes(w, format, delivery_bounds(w), None).unwrap()).unwrap();
        assert!(compare(w, &loaded).unwrap().is_same_build(), "{format:?}");
        if format == Format::Strata {
            assert!(loaded.parts == w.parts && loaded.extensions == w.extensions);
        }
    }
}
