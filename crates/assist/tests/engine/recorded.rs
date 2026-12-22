//! A thousand random plans with the reports, refusals and projects of the old program.

use crate::*;
use std::io::Read;
use strata_assist::{read, schema};
use strata_core::format::digest;
use strata_core::nbt::encode;

fn recorded() -> Value {
    let mut text = String::new();
    let gz = &include_bytes!("../data/engine/plans.json.gz")[..];
    flate2::read::GzDecoder::new(gz).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}
/// Blocks, block data, clear instructions, parts and objects in one number.
fn fingerprint(w: &World) -> String {
    let mut cells = Vec::new();
    w.visit(w.bounds(), |p, id| {
        cells.push((p.y, p.z, p.x, id.name(), w.tile(p).map(|t| encode(t).unwrap())));
    });
    cells.sort();
    let mut text = format!("{cells:?}");
    let regions = w.intent.regions.iter();
    let clears: Vec<_> = regions.map(|r| (r.area, r.mask.as_ref().map(|m| m.to_bytes()))).collect();
    text += &format!("{clears:?}");
    for p in w.parts.iter() {
        let copies: Vec<_> = p.copies.iter().map(|c| (c.at, c.orientation, &c.overrides)).collect();
        text += &format!("{} {:?} {copies:?} {:?}", p.name, p.source, p.pivot_twice);
    }
    w.entities.iter().for_each(|e| text += &format!("{:?}", encode(e).unwrap()));
    digest(text.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect()
}
/// Equal values. The old program writes 5 and 5.0 alike.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            (a - b).abs() <= 1e-12 * a.abs().max(1.0)
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}
#[test]
fn plans_do_what_they_always_did() {
    let fields = [("title", schema::string(256)), ("steps", schema::steps(false))];
    let form = schema::object(fields.map(|(k, v)| (k.to_owned(), v)).into_iter().collect(), &["steps"]);
    let (mut wrong, mut tried) = (Vec::new(), 0);
    for (name, cases) in recorded().as_object().unwrap() {
        let mut w = match name.as_str() {
            "" => World::default(),
            "Suncrest Viaduct" => open("viaduct"),
            _ => open(name),
        };
        for case in cases.as_array().unwrap() {
            tried += 1;
            w.selection = case.get("selection").map(|v| read::read_area(v).unwrap());
            // The tools check the form of the complete plan before they run it.
            let checked = schema::validate(&case["plan"], &form, "");
            let result = checked.and_then(|()| Plan::read(&case["plan"])).and_then(|plan| preview(&w, &plan));
            let bad = match (result, case["error"].as_str()) {
                (Err(e), Some(old)) if e.0 == old => None,
                (Err(e), old) => Some(format!("refused: {e}\n  old: {old:?}")),
                (Ok(_), Some(old)) => Some(format!("no refusal, expected {old}")),
                (Ok(made), None) if !same(&made.report, &case["report"]) => {
                    Some(format!("{}\n  {}", case["report"], made.report))
                }
                (Ok(made), None) if made.plan.to_value() != case["pinned"] => {
                    Some(format!("{}\n  {}", case["pinned"], made.plan.to_value()))
                }
                (Ok(made), None) => {
                    let mut w = w.clone();
                    apply(&mut w, &made);
                    (case["digest"] != fingerprint(&w).as_str()).then(|| "another project".into())
                }
            };
            wrong.extend(bad.map(|why| format!("{name} {} {}\n  {why}", case["selection"], case["plan"])));
        }
    }
    assert!(tried > 1000);
    assert!(wrong.is_empty(), "{} of {tried}\n{}", wrong.len(), wrong[..wrong.len().min(9)].join("\n"));
}
