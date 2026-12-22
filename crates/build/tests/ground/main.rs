//! Paths, terrain and the waterfront against results of the first Strata.

mod district;
mod managed;
mod paths;
mod surveyed;
mod terrain;

use serde_json::Value;
use sha2::{Digest, Sha256};
use strata_build::managed::Writes;
use strata_core::{Area, Id, Pos, World, block};
use strata_plan::checks::{Around, check_build};

/// The cases of a compressed list in `tests/data`.
fn cases(bytes: &[u8]) -> Vec<Value> {
    serde_json::from_slice(&strata_core::nbt::decompress(bytes).unwrap()).unwrap()
}
fn hex(bytes: impl AsRef<[u8]>) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
fn int(v: &Value) -> i32 {
    v.as_i64().unwrap_or_else(|| panic!("not a number: {v}")) as i32
}
fn pos(v: &Value) -> Pos {
    Pos::new(int(&v[0]), int(&v[1]), int(&v[2]))
}
fn area(v: &Value) -> Area {
    Area { lo: pos(&v[0]), hi: pos(&v[1]) }
}
/// Every write as text, bottom to top.
fn listing(writes: &Writes) -> String {
    let mut cells: Vec<_> = writes.iter().collect();
    cells.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
    let line = |(p, c): (&Pos, &strata_build::managed::Cell)| {
        format!("{} {} {} {}{}\n", p.x, p.y, p.z, c.block.name(), if c.clear { "!clear" } else { "" })
    };
    cells.into_iter().map(line).collect()
}
fn assert_writes(label: &str, writes: &Writes, wanted: &Value) {
    assert_eq!(writes.len() as i32, int(&wanted["cells"]), "{label}: edits");
    assert_eq!(hex(listing(writes)), wanted["sha256"].as_str().unwrap(), "{label}: blocks");
}

fn at(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn fill(w: &mut World, lo: Pos, hi: Pos, id: Id) {
    Area::new(lo, hi).cells().for_each(|p| w.put(p, id).unwrap());
}
fn name(w: &World, x: i32, y: i32, z: i32) -> &'static str {
    w.get(at(x, y, z)).name().trim_start_matches("minecraft:")
}
/// The same project after closing and opening it again.
fn reopened(w: &World) -> World {
    let mut copy = w.snapshot();
    for record in copy.extensions_mut().values_mut() {
        let bytes = strata_core::nbt::encode(record).unwrap();
        *record = strata_core::nbt::decode(&bytes).unwrap();
    }
    copy
}
fn stone() -> Id {
    block("stone")
}
/// Repeatable numbers for a random scene.
fn dice(seed: &mut u32, sides: i32) -> i32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed % sides as u32) as i32
}
/// No floating plants, broken doors or loose rails.
fn assert_sound(w: &World) {
    let report = check_build(w, w.bounds(), Around::Project, 0);
    assert_eq!(report.count, 0, "{:?}", report.issues.first());
}
