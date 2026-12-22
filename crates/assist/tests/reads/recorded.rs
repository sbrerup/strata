//! The same questions on the same files, answered by the old program.
//!
//! Made with random regions, points, parts, blocks and routes. Answers of a session carry a
//! few more fields, which the recording leaves out.

use crate::*;
use std::io::Read;

fn recorded() -> Value {
    let mut text = String::new();
    let gz = &include_bytes!("../data/reads.json.gz")[..];
    flate2::read::GzDecoder::new(gz).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}
/// What a session answers, without the fields of the session itself.
fn call(w: &World, before: Option<&World>, tool: &str, args: &Value) -> Result<Value> {
    let on = |key: &str| args[key] == true;
    let named = args.get("area").is_some() || args.get("part").is_some();
    let scope = || read::scope(w, args);
    let label = |mut v: Value, op: &str| {
        v["op"] = op.into();
        v["label"] = op.into();
        v
    };
    match tool {
        "inspect_project" if on("summary") => read::summary(w),
        "inspect_project" => read::context(w, Some(if named { scope()? } else { read::visible_bounds(w)? })),
        "query_selection" => {
            let mut v = read::inspect(w, scope()?, args["sample_limit"].as_u64().unwrap_or(4) as usize)?;
            v["selection"] = json!(w.selection.map(read::bounds));
            v["samples_truncated"] =
                (v["occupied"].as_u64() > Some(v["samples"].as_array().unwrap().len() as u64)).into();
            Ok(v)
        }
        "read_region" => read::region(w, before, args),
        "lookup_blocks" => read::lookup(args),
        "check_build" => {
            let area = if before.is_some() && !named { read::visible_bounds(w)? } else { scope()? };
            let mut v = read::check(w, area, on("standalone"), on("summary"))?;
            v["area"] = read::bounds(area);
            Ok(label(v, "check"))
        }
        "trace_route" => {
            let (mut v, walk) = read::route(w, args)?;
            if !on("summary") {
                v["path"] = walk.path.iter().take(128).map(|p| read::point(*p)).collect();
                v["path_truncated"] = (walk.path.len() > 128).into();
            }
            Ok(label(v, "route"))
        }
        _ => panic!("no question for {tool}"),
    }
}
/// Which material pairs come first was a matter of chance in the old program.
fn tidy(mut v: Value) -> Value {
    if let Some(all) = v.get_mut("transitions").and_then(Value::as_array_mut) {
        let name = |t: &Value| match t.as_str() {
            Some(t) => t.to_owned(),
            None => json!([t["before"], t["after"], t["count"]]).to_string(),
        };
        let mut names: Vec<String> = all.iter().map(name).collect();
        names.sort();
        *all = names.into_iter().map(Value::from).collect();
    }
    v
}
#[test]
fn answers_match_the_old_program() {
    let (mut wrong, mut asked) = (Vec::new(), 0);
    for (name, questions) in recorded().as_object().unwrap() {
        let (file, before) = match name.strip_suffix('+') {
            Some("cottage") => ("cottage-draft".into(), Some(cottage())),
            Some("castle") => ("castle-draft".into(), Some(open("Assist Castle"))),
            Some(other) => (format!("{other}-draft"), Some(World::default())),
            None => (name.clone(), None),
        };
        let Some(path) = find(&file) else {
            println!("Skipped: {file}.strata was not found.");
            continue;
        };
        let w = load_file(&path).unwrap().world;
        for q in questions.as_array().unwrap() {
            asked += 1;
            let tool = q["tool"].as_str().unwrap();
            let bad = match (call(&w, before.as_ref(), tool, &q["args"]), q.get("error")) {
                (Err(e), Some(old)) => (*old != e.0.as_str()).then(|| format!("{old} became {:?}", e.0)),
                (Ok(new), None) => difference(&tidy(q["result"].clone()), &tidy(new), ""),
                (Ok(_), Some(old)) => Some(format!("no refusal, expected {old}")),
                (Err(e), None) => Some(format!("refused: {}", e.0)),
            };
            wrong.extend(bad.map(|why| format!("{name} {tool} {}\n  {why}", q["args"])));
        }
    }
    println!("{asked} answers compared");
    assert!(wrong.is_empty(), "{} of {asked}\n{}", wrong.len(), wrong[..wrong.len().min(9)].join("\n"));
}
#[test]
fn a_large_project_answers_at_once() {
    let Some(path) = find("waterfront") else {
        println!("Skipped: trials/waterfront.strata was not found.");
        return;
    };
    let w = load_file(&path).unwrap().world;
    let start = std::time::Instant::now();
    assert_eq!(read::summary(&w).unwrap()["blocks"], 113_149);
    read::context(&w, None).unwrap();
    read::check(&w, read::visible_bounds(&w).unwrap(), false, false).unwrap();
    for args in [json!({"details": true}), json!({"block": "spruce_stairs"}), json!({"y": 1})] {
        let _ = read::region(&w, None, &args);
    }
    let (route, _) = read::route(&w, &json!({"name": "A1"})).unwrap();
    assert_eq!((&route["horizontal"], &route["vertical"]), (&json!(9), &json!(4)));
    // About 0.1 seconds for all of this in a release build.
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}
