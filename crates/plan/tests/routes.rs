//! Walking from the street to the upper landing of house A1 on the waterfront.

use std::path::Path;
use strata_core::format::load_file;
use strata_core::{Area, Pos, World, block};
use strata_plan::routes::{WalkOptions, WalkRoute, trace_project};

const STREET: Pos = Pos::new(5, 1, 2);
const DOOR: Pos = Pos::new(5, 1, 5);

fn walk(w: &World, open_doors: bool, ladders: bool) -> WalkRoute {
    let area = Area::new(Pos::new(2, 0, 2), Pos::new(8, 6, 11));
    trace_project(w, area, STREET, Pos::new(4, 5, 8), WalkOptions { open_doors, ladders }).unwrap()
}

#[test]
fn from_the_street_to_the_landing() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/waterfront-a1.strata");
    let mut w = load_file(&path).unwrap().world;
    assert_eq!(w.count, 0, "everything here is part of the site");
    let open = walk(&w, true, true);
    assert!(open.found() && open.vertical == 4 && open.path[0] == STREET);
    assert_eq!(open.path.last(), Some(&Pos::new(4, 5, 8)));
    assert!(open.path.contains(&DOOR) && open.path.contains(&Pos::new(3, 3, 8)));
    let closed = walk(&w, false, true);
    assert!(!closed.found() && closed.obstacle == Some(DOOR));
    assert!(!walk(&w, true, false).found());

    let barrel = Pos::new(5, 1, 6);
    for p in [barrel, barrel + Pos::Y] {
        w.put(p, block("barrel")).unwrap();
    }
    let stopped = walk(&w, true, true);
    assert!(!stopped.found() && stopped.obstacle == Some(barrel) && stopped.reason.contains("barrel"));
    assert_eq!(stopped.path.last(), Some(&DOOR));
}
