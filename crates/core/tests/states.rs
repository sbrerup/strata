//! The table of block states is shared by the whole process, so its limits are looked at
//! in a process of their own, in one test.

use strata_core::block;
use strata_core::block::{state_count, try_block};
use strata_core::connect::partner;
use strata_core::support::name_problem;

#[test]
fn a_table_that_fills_up() {
    // Checking what somebody types adds nothing.
    let before = state_count();
    let typed = |axis: &str| name_problem(&format!("minecraft:oak_log[axis={axis}]"));
    assert_eq!(typed("typed_by_hand").unwrap(), "Invalid value for axis = typed_by_hand");
    assert_eq!((typed("x"), state_count()), (None, before));

    let door = block("oak_door[half=lower,facing=east]");
    let upper = partner(door).unwrap().other;
    assert_eq!(upper.prop("half"), "upper");
    let rest = ["birch_door[half=lower]", "red_bed[part=foot]"].map(block);
    let full = (0..70_000).find(|n| try_block(&format!("some_mod:block_{n}")).is_err());
    assert!(full.is_some_and(|n| n > 60_000));
    // A half that is known still belongs to the other. For a new one there is no room.
    assert_eq!(partner(door).unwrap().other, upper);
    assert_eq!(rest.map(partner), [None, None]);
    assert_eq!(name_problem("minecraft:birch_door[half=upper]"), None);
}
