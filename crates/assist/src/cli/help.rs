//! `strata --agent help`: an overview, one topic in full, or several in short.

use crate::session::{tool, tools};
use crate::{live, schema};
use serde_json::{Map, Value, json};
use strata_core::{Error, Result};

pub fn help(names: &[String]) -> Result<Value> {
    match names {
        [] => Ok(overview()),
        [name] => topic(name),
        names => names.iter().map(|name| Ok((name.clone(), short(name)?))).collect(),
    }
}
fn overview() -> Value {
    let tools = tools(false, false, true).into_iter().map(|mut t| t["name"].take());
    json!({
        "usage": "strata --agent [input.strata | input.bp | input.litematic | --editor] [tool | operation] \
                  [JSON | @file | -]",
        "help": "help NAME [NAME ...] for schemas. See help editor for the project open in Strata.",
        "diff": "[--draft @plan.json] diff saved.strata checks a copy.",
        "export": "[--draft @plan.json] export bp|litematic. See help export.",
        "batch": "blocks ID [ID ...] for 32 lookups. batch {queries:[{tool,...fields}]} for 16 reads. Use \
                  --checks @batch.json with previews.",
        "tools": tools.filter(|name| name != "apply_proposal").collect::<Value>(),
        "operations": schema::OPERATIONS,
        "coordinates": "Inclusive [[x,y,z],[x,y,z]], Y up, north -Z. Scope by area or part.",
        "review": "Preview an operation, @plan.json or ask \"offline command\". Add --png new.png. Inspect \
                   or refine via --draft @plan.json. Open with strata --review plan.json [input.strata].",
        "save": "After explicit approval repeat the preview with --approve REVIEW_TOKEN --output new.strata.",
        "examples": [
            r#"strata --agent 'examples/Gabled Cottage.strata' read_region '{"part":"Roof profile"}'"#,
            r#"strata --agent generate '{"kind":"tower"}' --png tower.png"#,
        ],
    })
}
/// Topics that are neither a tool nor an operation.
fn special(name: &str) -> Option<Value> {
    Some(match name {
        "export" => json!({
            "usage": "strata --agent [input] [--draft @plan.json] export bp|litematic [--checks \
                      @batch.json] [--png preview.png]",
            "review": "Verifies a full independent design in memory. Review clear_cells, standalone \
                       findings, warnings and any draft. The survey and project links stay in Strata.",
            "save": "With approval, repeat with --approve REVIEW_TOKEN --output new.FORMAT. Omit --png. For \
                     site changes or installed objects use the editor.",
        }),
        "diff" => json!({
            "usage": "strata --agent [before] [--draft @plan.json] diff after.strata",
            "same_design": "Compares block states and data, clear cells, objects and part layout. Metadata \
                            and internal part IDs are reported separately.",
            "limits": "Up to 64 transitions and eight sample locations. File inputs only.",
        }),
        "editor" => json!({
            "use": "Put --editor in place of a file to work on the project open in Strata. With several \
                    windows open this is the one used last.",
            "inspect": r#"strata --agent --editor inspect_project '{"summary":true}'"#,
            "see": r#"strata --agent --editor render_view '{"viewport":true}' --png view.png"#,
            "pick": r#"strata --agent --editor read_region '{"view_id":"ID","pixels":[[30,50]]}'"#,
            "claude_setup": live::claude_setup(),
            "codex_setup": live::codex_setup(),
            "mcp_config": live::mcp_config(),
            "snapshot": "Pass inspect_project's snapshot_id to preview_changes to require that state.",
            "review": "The builder reviews in Assist. Match editor.last_review.proposal_id to the draft and \
                       check outcome, revised and current_revision.",
        }),
        _ => return None,
    })
}
fn topic(name: &str) -> Result<Value> {
    if let Some(topic) = special(name) {
        return Ok(topic);
    }
    let name = if name == "blocks" { "lookup_blocks" } else { name };
    // The combined fields of every operation would hide the rest.
    if let Some(info) = tool(name, name == "preview_changes", false) {
        return Ok(info.clone());
    }
    schema::step(name).ok_or_else(|| Error(schema::unknown_operation()))
}
/// What it does and one word for each field.
fn short(name: &str) -> Result<Value> {
    if let Some(topic) = special(name) {
        return Ok(topic);
    }
    let topic = topic(name)?;
    let input = topic.get("inputSchema");
    // The name of an operation already says its `op`.
    let given = |key: &str| input.is_none() && key == "op";
    let schema = input.unwrap_or(&topic);
    let fields = schema["properties"].as_object().into_iter().flatten().filter(|(key, _)| !given(key));
    let fields: Map<_, _> = fields.map(|(key, field)| (key.clone(), signature(field).into())).collect();
    let required = schema["required"].as_array().into_iter().flatten();
    let required: Vec<_> = required.filter(|key| !key.as_str().is_some_and(given)).collect();
    let mut entry = json!({"use": topic["description"], "fields": fields});
    if !required.is_empty() {
        entry["required"] = json!(required);
    }
    Ok(entry)
}
fn signature(field: &Value) -> String {
    if let Some(options) = field["enum"].as_array() {
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        return options.iter().map(text).collect::<Vec<_>>().join("|");
    }
    match field["type"].as_str().unwrap_or_default() {
        "array" if *field == schema::coordinate() => "xyz".into(),
        "array" if *field == schema::area() => "[xyz,xyz]".into(),
        "array" => format!("[{}]", signature(&field["items"])),
        "integer" => format!("{}..{}", field["minimum"], field["maximum"]),
        "number" => format!("{}..{} by 0.5", field["minimum"], field["maximum"]),
        other => other.to_owned(),
    }
}
