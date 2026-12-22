//! Reads results recorded from the old program and compares projects with them.
#![allow(dead_code)]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;
use strata_core::{Area, Map, Part, Pos, World};

/// The cases of one file. The data is compressed to keep the repository small.
pub fn cases(gz: &[u8]) -> Vec<Value> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(gz).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}
pub fn pos(v: &Value) -> Pos {
    let n = |i: usize| v[i].as_i64().unwrap_or_else(|| panic!("no position in {v}")) as i32;
    Pos::new(n(0), n(1), n(2))
}
pub fn area(v: &Value) -> Area {
    Area { lo: pos(&v[0]), hi: pos(&v[1]) }
}
pub fn names(w: &World) -> Map<&'static str> {
    let mut all = Map::default();
    w.visit(w.bounds(), |p, id| {
        all.insert(p, id.name());
    });
    all
}
pub fn sorted(blocks: &Map<&'static str>) -> Vec<(Pos, &'static str)> {
    let mut all: Vec<_> = blocks.iter().map(|(p, n)| (*p, *n)).collect();
    all.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
    all
}
/// Compare with a recorded dump. The first different cell is named when the
/// recording holds the blocks themselves.
pub fn compare(blocks: &Map<&'static str>, expected: &Value) -> Result<(), String> {
    let cells = sorted(blocks);
    let text: String = cells.iter().map(|(p, n)| format!("{} {} {} {n}\n", p.x, p.y, p.z)).collect();
    if hex(text.as_bytes()) == expected["sha256"].as_str().unwrap() {
        assert_eq!(cells.len() as u64, expected["cells"].as_u64().unwrap());
        return Ok(());
    }
    if let Some(layers) = expected["layers"].as_array() {
        let (lo, hi) = (pos(&expected["lo"]), pos(&expected["hi"]));
        let recorded = |p: Pos| {
            let q = p - lo;
            let row = layers.get(q.y as usize)?.get(q.z as usize)?.as_str()?;
            expected["palette"].get(row.get(q.x as usize..q.x as usize + 1)?)?.as_str()
        };
        let mut whole = Area::new(lo, hi);
        cells.iter().for_each(|(p, _)| whole.add(*p));
        for p in whole.cells() {
            let (now, then) = (blocks.get(&p).copied(), recorded(p));
            if now != then {
                return Err(format!("{p}: {now:?} instead of {then:?}"));
            }
        }
    }
    let mut count = std::collections::BTreeMap::<&str, i64>::new();
    cells.iter().for_each(|(_, n)| *count.entry(n).or_default() += 1);
    for (name, n) in expected["blocks"].as_object().unwrap() {
        *count.entry(name).or_default() -= n.as_i64().unwrap();
    }
    count.retain(|_, n| *n != 0);
    Err(format!("{} cells instead of {}, too many or too few: {count:?}", cells.len(), expected["cells"]))
}
pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
pub fn compare_parts(parts: &[Part], expected: &Value) {
    let expected = expected.as_array().unwrap();
    assert_eq!(parts.len(), expected.len());
    for (part, e) in parts.iter().zip(expected) {
        assert_eq!(part.name, e["name"].as_str().unwrap());
        assert_eq!(part.source, Area { lo: pos(&e["lo"]), hi: pos(&e["hi"]) }, "{}", part.name);
        let copies: Vec<_> = e["copies"].as_array().unwrap().iter().map(pos).collect();
        assert_eq!(part.copies.iter().map(|c| c.at).collect::<Vec<_>>(), copies, "{}", part.name);
        for (i, copy) in part.copies.iter().enumerate() {
            let turned = e["orientations"].get(i.to_string()).and_then(Value::as_u64).unwrap_or(0);
            assert_eq!(u64::from(copy.orientation), turned, "{} copy {i}", part.name);
        }
    }
}
