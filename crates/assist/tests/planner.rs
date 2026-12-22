//! Requests with the answers that Strata has always given to them.

use serde_json::{Value, json};
use std::path::PathBuf;
use strata_assist::{Plan, plan_file, planner, preview, read};
use strata_core::format::{load_bytes, load_file};
use strata_core::{Error, Result, World};

fn goldens(project: &str) -> Vec<Value> {
    let all: Value = serde_json::from_str(include_str!("data/prompts.json")).unwrap();
    all[project].as_array().unwrap().clone()
}
/// What the program answers to a request, in the words of the golden data. With a draft
/// the request goes on from there.
fn ask(project: &World, case: &Value, draft: Option<(&World, &Plan)>) -> Result<Value> {
    let request = case["prompt"].as_str().unwrap();
    let source = draft.map_or(project, |(model, _)| model);
    let plans = planner::plans(source, request, draft.map(|(_, plan)| plan))?;
    if let [step] = &plans[0].steps[..]
        && (step["op"] == "check" || step["op"] == "route")
    {
        return inspect(source, step, case);
    }
    let plan_of = |plan: &Plan| json!({"title": plan.title, "steps": plan.steps});
    let after = preview(project, &plans[0])?;
    let mut answer = json!({
        "prompt": request,
        "plan": plan_of(&plans[0]),
        "options": plans.iter().map(|p| p.title.clone()).collect::<Vec<_>>(),
        "blocks": after.model.count,
    });
    for key in ["added", "removed", "replaced", "issues"] {
        answer[key] = after.report[key].clone();
    }
    if plans.len() > 1 {
        answer["alternatives"] = plans[1..].iter().map(plan_of).collect();
    }
    Ok(answer)
}
fn inspect(world: &World, step: &Value, case: &Value) -> Result<Value> {
    let named = step.get("name").is_some();
    let area = if named { strata_core::Area::EMPTY } else { read::scope(world, step)? };
    let mut answer = if step["op"] == "check" {
        read::check(world, area, false, true)?
    } else {
        read::route_in(world, area, step)?.0
    };
    if !named {
        answer["area"] = read::bounds(area);
    }
    answer["prompt"] = case["prompt"].clone();
    answer["inspection"] = true.into();
    answer["op"] = step["op"].clone();
    // The golden data holds only some of the fields.
    answer.as_object_mut().unwrap().retain(|key, _| case.get(key).is_some());
    Ok(answer)
}
fn compare(result: Result<Value>, case: &Value, problems: &mut Vec<String>) {
    let answer = result.unwrap_or_else(|e: Error| json!({"prompt": case["prompt"], "error": e.0}));
    // Which of several occupied cells is named used to depend on chance.
    let any_cell = |v: &Value| {
        let error = v["error"].as_str()?;
        error.split_once("Occupied cell at ").map(|(before, _)| before.to_owned())
    };
    if answer != *case && (any_cell(case).is_none() || any_cell(case) != any_cell(&answer)) {
        problems.push(format!("  {answer}\nnot\n  {case}"));
    }
}
fn check(world: &World, cases: &[Value]) {
    let mut problems = vec![];
    for case in cases {
        let Some(first) = case["follow_up_to"].as_str() else {
            compare(ask(world, case, None), case, &mut problems);
            continue;
        };
        let plan = planner::plans(world, first, None).unwrap().remove(0);
        let draft = preview(world, &plan).unwrap();
        for case in case["results"].as_array().unwrap() {
            compare(ask(world, case, Some((&draft.model, &draft.plan))), case, &mut problems);
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn cottage() {
    let w = load_bytes(include_bytes!("data/cottage.strata")).unwrap();
    check(&w, &goldens("examples/Gabled Cottage.strata"));
}
#[test]
fn blank_project() {
    check(&World::default(), &goldens("(blank project)"));
}
#[test]
fn viaduct() {
    let w = load_bytes(include_bytes!("data/viaduct.strata")).unwrap();
    check(&w, &goldens("examples/Suncrest Viaduct.strata"));
}
#[test]
fn waterfront() {
    // Too large for the data folder.
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::env::var_os("STRATA_SOURCE").map_or_else(|| here.join("../.."), PathBuf::from);
    let file = source.join("trials/waterfront.strata");
    if !file.exists() {
        return println!("skipped: {} is missing", file.display());
    }
    check(&load_file(&file).unwrap().world, &goldens("trials/waterfront.strata"));
}

#[test]
fn plan_files_that_come_with_strata() {
    let cottage = load_bytes(include_bytes!("data/cottage.strata")).unwrap();
    for (name, bytes, steps) in [
        // What the C++ version printed for a preview, sent to a file.
        ("Saved preview", &include_bytes!("data/plans/Saved preview.json")[..], 2),
        ("Oak Roof", include_bytes!("data/plans/Oak Roof.plan.json"), 1),
        ("Blue Sails", include_bytes!("data/plans/Blue Sails.plan.json"), 4),
        ("East Counter", include_bytes!("data/plans/East Counter.plan.json"), 2),
        ("Four Lanterns Court", include_bytes!("data/plans/Four Lanterns Court.plan.json"), 5),
        ("Lantern Walk", include_bytes!("data/plans/Lantern Walk.plan.json"), 10),
    ] {
        let plan = plan_file::read(bytes).unwrap();
        assert_eq!(plan.steps.len(), steps, "{name}: {:?}", plan.title);
        let written = plan_file::write(&World::default(), &plan).unwrap();
        assert_eq!(plan_file::read(&written).unwrap(), plan, "{name}");
        // PowerShell writes UTF-16 with a mark when it redirects.
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let wide: Vec<u8> = "\u{feff}"
            .chars()
            .chain(text.chars())
            .collect::<String>()
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(plan_file::read(&wide).unwrap(), plan, "{name}");
        if name == "Oak Roof" {
            assert_eq!(preview(&cottage, &plan).unwrap().report["replaced"], 54);
        }
    }
}
