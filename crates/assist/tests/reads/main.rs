//! Reads, checks, routes and pictures of a project, against the answers of the old program.

mod blocks;
mod cells;
mod links;
mod pictures;
mod recorded;

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use strata_assist::engine::{Plan, Preview, preview};
use strata_assist::read;
use strata_core::format::load_file;
use strata_core::{Area, Pos, Result, Tag, World, block};

/// A project beside this test, or one that comes with Strata.
pub fn find(name: &str) -> Option<PathBuf> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = std::env::var_os("STRATA_SOURCE").map_or_else(|| here.join("../.."), PathBuf::from);
    let folders = [here.join("tests/data"), here.join("../core/tests/data"), source.join("trials")];
    folders.iter().map(|f| f.join(format!("{name}.strata"))).find(|p| p.is_file())
}
pub fn open(name: &str) -> World {
    load_file(&find(name).unwrap_or_else(|| panic!("{name} is missing"))).unwrap().world
}
/// The cottage of the examples. Its roof profile has eight linked copies.
pub fn cottage() -> World {
    open("Gabled Cottage")
}
pub fn world(blocks: &[([i32; 3], &str)]) -> World {
    let mut w = World::default();
    put(&mut w, blocks);
    w
}
pub fn put(w: &mut World, blocks: &[([i32; 3], &str)]) {
    w.edit("Test", |w| blocks.iter().try_for_each(|(p, id)| w.put(Pos::from(*p), block(id)))).unwrap();
}
pub fn area(lo: [i32; 3], hi: [i32; 3]) -> Area {
    Area::new(lo.into(), hi.into())
}
pub fn text(s: &str) -> Tag {
    Tag::from(s)
}
pub fn read(w: &World, args: Value) -> Value {
    read::region(w, None, &args).unwrap_or_else(|e| panic!("{args}: {}", e.0))
}
pub fn refuse<T>(result: Result<T>, part: &str) {
    let message = result.err().expect("accepted instead of refused").0;
    assert!(message.contains(part), "{message}");
}
pub fn at(cells: &Value) -> Vec<Pos> {
    let cells = cells.as_array().unwrap();
    cells.iter().map(|c| read::position(&c["at"]).unwrap()).collect()
}
/// Equal answers. The old program writes 5 and 5.0 alike.
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9,
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}
/// The first difference between two answers.
pub fn difference(old: &Value, new: &Value, path: &str) -> Option<String> {
    if same(old, new) {
        return None;
    }
    let inner = match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let keys = a.keys().chain(b.keys());
            keys.map(|k| (k.clone(), &old[k.as_str()], &new[k.as_str()])).find(|(_, a, b)| !same(a, b))
        }
        (Value::Array(a), Value::Array(b)) => {
            (0..a.len().max(b.len())).map(|i| (i.to_string(), &old[i], &new[i])).find(|(_, a, b)| !same(a, b))
        }
        _ => None,
    };
    inner
        .and_then(|(key, a, b)| difference(a, b, &format!("{path}/{key}")))
        .or_else(|| Some(format!("{path}: {old} became {new}")))
}
/// The cottage, and a draft that swaps the stairs of its roof and of every copy.
pub fn oak_roof() -> (World, Preview) {
    let w = cottage();
    let step = json!({
        "op": "replace", "part": "Roof profile", "from": "spruce_stairs", "to": "oak_stairs", "linked": true,
    });
    let draft = preview(&w, &Plan::read(&json!({ "steps": [step] })).unwrap()).unwrap();
    (w, draft)
}
/// A chest holding some items, each with its slot and number.
pub fn chest(items: &[(i8, &str, i32)]) -> Arc<Tag> {
    let item = |(slot, id, count): &(i8, &str, i32)| {
        Tag::map([
            ("Slot", Tag::Byte(*slot)),
            ("id", format!("minecraft:{id}").as_str().into()),
            ("count", Tag::Int(*count)),
        ])
    };
    let items = Tag::list(items.iter().map(item).collect());
    Arc::new(Tag::map([("id", "minecraft:chest".into()), ("Items", items)]))
}
