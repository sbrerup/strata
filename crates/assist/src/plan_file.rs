//! Plans kept as `.plan.json` files.

mod findings;

use crate::session::whole_numbers;
use crate::{Plan, engine, read};
use serde_json::Value;
use std::path::Path;
use strata_core::{Error, Result, World, fail};

pub use findings::findings;
pub(crate) use findings::place;

/// The longest plan that is read, from a file or from the prompt.
pub const MAX_BYTES: usize = 1 << 20;

pub fn is_plan_file(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().ends_with(".plan.json"))
}
/// Reads a plan file, or a saved answer of `strata --agent ... preview`.
pub fn open(path: &Path) -> Result<Plan> {
    let size = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len());
    if size.is_none_or(|n| n > MAX_BYTES as u64) {
        fail!("Choose a readable JSON plan of up to one MiB.");
    }
    let bytes = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => Error::new("Choose a readable JSON plan of up to one MiB."),
        _ => Error::new("Unable to read a complete plan from this file."),
    })?;
    read(&bytes)
}
/// The same from the bytes of a file, also in the UTF-16 that PowerShell writes.
pub fn read(bytes: &[u8]) -> Result<Plan> {
    if bytes.len() > MAX_BYTES {
        fail!("Choose a readable JSON plan of up to one MiB.");
    }
    if bytes.is_empty() {
        fail!("Unable to read a complete plan from this file.");
    }
    let text = engine::utf8(bytes);
    from_text(&String::from_utf8_lossy(&text))
}
/// The plan in a JSON text.
pub fn from_text(text: &str) -> Result<Plan> {
    if !text.trim_start().starts_with('{') {
        fail!("Choose a JSON object containing a steps array.");
    }
    let plan = parse(text)?;
    if !plan["steps"].as_array().is_some_and(|steps| (1..=12).contains(&steps.len())) {
        fail!("Use a JSON plan containing 1–12 steps.");
    }
    Plan::read(&plan)
}
/// A JSON object, and of a saved preview only its plan. Only title and steps can be used
/// again. The report, the changes and any approval are worked out for the project at hand.
pub(crate) fn parse(text: &str) -> Result<Value> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| {
        let (at, reason) = json_error(text.as_bytes(), &e);
        Error::new(format!("Invalid JSON at byte {at}. {reason}"))
    })?;
    if value["report"].is_object() && value["plan"].is_object() && value.get("steps").is_none() {
        value = value["plan"].take();
    }
    Ok(whole_numbers(value))
}
/// How many bytes could be read, and what is wrong there. The parser itself names a line.
pub(crate) fn json_error(text: &[u8], e: &serde_json::Error) -> (usize, String) {
    let lines = text.split_inclusive(|b| *b == b'\n').take(e.line().saturating_sub(1));
    let at = lines.map(<[u8]>::len).sum::<usize>() + e.column();
    let reason = e.to_string();
    let reason = reason.rsplit_once(" at line ").map_or(reason.as_str(), |(reason, _)| reason);
    (at.min(text.len()), reason.to_owned())
}
/// The bytes of a plan file, with one step on each line. Steps that rely on the selection
/// get it as their area, so that the file means the same when nothing is selected.
pub fn write(world: &World, plan: &Plan) -> Result<Vec<u8>> {
    let mut lines = vec![];
    if let Some(title) = &plan.title {
        lines.push(format!("  \"title\": {},\n  \"steps\": [", Value::from(title.as_str())));
    } else {
        lines.push("  \"steps\": [".into());
    }
    let steps = pinned(world, &plan.steps);
    for (i, step) in steps.iter().enumerate() {
        let mut fields: Vec<_> = step.as_object().into_iter().flatten().collect();
        // The operation says how to read the rest.
        fields.sort_by_key(|(key, _)| *key != "op");
        let fields: Vec<_> = fields.iter().map(|(k, v)| format!("{}:{v}", Value::from(k.as_str()))).collect();
        lines.push(format!("    {{{}}}{}", fields.join(","), if i + 1 < steps.len() { "," } else { "" }));
    }
    let text = format!("{{\n{}\n  ]\n}}\n", lines.join("\n"));
    if text.len() > MAX_BYTES {
        fail!("A plan file holds up to one MiB. Shorten the plan.");
    }
    Ok(text.into_bytes())
}
/// The steps with the selection written out where they rely on it.
fn pinned(world: &World, steps: &[Value]) -> Vec<Value> {
    let mut steps = steps.to_vec();
    let Some(selection) = world.selection else { return steps };
    for step in &mut steps {
        let has = |key: &str| step.get(key).is_some();
        let free = ["area", "part", "points", "at"].into_iter().any(has)
            || step["op"] == "district"
            || step["op"] == "pattern"
            || (step["op"] == "route" && has("name"));
        if step.is_object() && !free {
            step["area"] = read::bounds(selection);
        }
    }
    steps
}
/// What is left of a plan after its first `done` steps, to continue later. None when no
/// edit is left.
pub fn remaining(world: &World, plan: &Plan, done: usize) -> Option<Plan> {
    let left = plan.steps.get(done..).unwrap_or_default();
    let edits = left.iter().any(|step| step["op"] != "route" && step["op"] != "check");
    edits.then(|| Plan { title: Some("Continue commission".into()), steps: pinned(world, left) })
}

#[cfg(test)]
mod tests;
