//! The planning tools that Codex may call when the user allows it for one request. They
//! work on a copy of the project, only read, and answer in text. No tool of an outside
//! agent reaches further than that here.

use super::guide;
use crate::Plan;
use crate::schema::{OPERATIONS, choice};
use crate::session::{self, Session};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use strata_assets::Assets;
use strata_core::parts::take_utf16;
use strata_core::{Result, World, fail};

pub const MAX_CALLS: usize = 8;
const MAX_REQUEST: usize = 64 * 1024;
const MAX_RESULT: usize = 16 * 1024;
const MAX_RESULTS: usize = 64 * 1024;
const TOOLS: [&str; 5] = ["read_region", "lookup_blocks", "trace_route", "check_build", "preview_changes"];
const NO_DETAILS: &str = "Furnishing details are unavailable in this planning session.";

pub struct PlanningTools {
    session: Session,
    /// The plans that Codex has tried, by proposal id. The answer may name one of these.
    pub tested: BTreeMap<String, Plan>,
    calls: BTreeSet<String>,
    left: usize,
}
pub enum Refusal {
    /// Something that was never offered.
    Unsupported,
    OverBudget,
}

impl PlanningTools {
    pub fn new(project: World) -> Self {
        let session = Session::new(project, None, Assets::without_client());
        Self { session, tested: BTreeMap::new(), calls: BTreeSet::new(), left: MAX_RESULTS }
    }
    /// How many calls were served so far.
    pub fn used(&self) -> usize {
        self.calls.len()
    }
    /// Whether a call is one that was offered, and within the limits. Takes note of it.
    pub fn admit(&mut self, call: &Value) -> std::result::Result<(), Refusal> {
        let id = call["callId"].as_str().unwrap_or("");
        let plain = match call.get("namespace") {
            None | Some(Value::Null) => true,
            Some(namespace) => namespace == "",
        };
        if !plain || !call["arguments"].is_object() || offered(&call["tool"]).is_none() || id.is_empty() {
            return Err(Refusal::Unsupported);
        }
        if self.calls.contains(id) {
            return Err(Refusal::Unsupported);
        }
        if self.calls.len() >= MAX_CALLS || self.left < 256 {
            return Err(Refusal::OverBudget);
        }
        self.calls.insert(id.to_owned());
        Ok(())
    }
    /// The answer to an admitted call.
    pub fn answer(&mut self, call: &Value) -> Value {
        let result = self.run(offered(&call["tool"]).unwrap_or(""), &call["arguments"]).and_then(|result| {
            let text = result.to_string();
            if text.len() > MAX_RESULT.min(self.left) {
                fail!("The result is too large. Request a smaller area or fewer cells.");
            }
            Ok(text)
        });
        let success = result.is_ok();
        let text = result.unwrap_or_else(|e| {
            let text = take_utf16(&e.0, 512);
            text[..text.floor_char_boundary(self.left)].to_owned()
        });
        self.left -= text.len();
        json!({"success": success, "contentItems": [{"type": "inputText", "text": text}]})
    }
    fn run(&mut self, tool: &str, args: &Value) -> Result<Value> {
        if args.to_string().len() > MAX_REQUEST {
            fail!("Use a smaller tool request (64 KiB maximum).");
        }
        if tool == "read_region" && args.get("details").is_some() {
            fail!("{NO_DETAILS}");
        }
        let tests = tool == "preview_changes";
        if tests && (args.as_object().is_none_or(|args| args.len() != 1) || args.get("steps").is_none()) {
            fail!("Supply only the complete steps array.");
        }
        if args["steps"].as_array().into_iter().flatten().any(|step| step["op"] == "detail") {
            fail!("{NO_DETAILS}");
        }
        let mut result = self.session.call(tool, args)?;
        if tests && let Some(fields) = result.as_object_mut() {
            let plan = fields.remove("plan").unwrap_or_default();
            if let Some(id) = fields.get("proposal_id").and_then(Value::as_str) {
                self.tested.insert(id.to_owned(), Plan::read(&plan)?);
            }
            fields.remove("next");
            fields.remove("output_enabled");
        }
        Ok(result)
    }
}
/// `read_region` for `strata_read_region`.
fn offered(name: &Value) -> Option<&'static str> {
    let name = name.as_str()?.strip_prefix("strata_")?;
    TOOLS.into_iter().find(|tool| *tool == name)
}

/// The tools as Codex is told about them.
pub fn definitions() -> Value {
    TOOLS.iter().map(|name| definition(name)).collect()
}
fn definition(name: &str) -> Value {
    let info = session::tool(name, true, false).cloned().unwrap_or_default();
    let (mut description, mut input) = (info["description"].clone(), info["inputSchema"].clone());
    match name {
        "read_region" => {
            input["properties"].as_object_mut().map(|fields| fields.remove("details"));
            description = "Read block states as a map, points or a block search. Inspect part copies or \
                           preview changes."
                .into();
        }
        "preview_changes" => {
            let mut steps = input["properties"]["steps"].take();
            // The guide describes the steps. Codex cannot ask for the description of one.
            steps["items"].as_object_mut().map(|step| step.remove("description"));
            let operations: Vec<_> = OPERATIONS.into_iter().filter(|op| *op != "detail").collect();
            steps["items"]["properties"] = json!({"op": choice(&operations)});
            input["properties"] = json!({"steps": steps});
            input["required"] = json!(["steps"]);
            description = "Test a complete plan against the original. Returns measured impact, issues and a \
                           proposal_id for the final answer. No changes applied."
                .into();
        }
        _ => {}
    }
    json!({
        "type": "function",
        "name": format!("strata_{name}"),
        "description": description,
        "inputSchema": input,
    })
}
/// What Codex is told about writing plans.
pub fn instructions(with_tools: bool) -> String {
    if with_tools { [guide::PLANS, guide::TOOLS].concat() } else { guide::PLANS.into() }
}

/// The plans in the final answer. Their steps are checked when they are previewed.
pub fn decode(answer: &str, tested: &BTreeMap<String, Plan>) -> Result<Vec<Plan>> {
    let value = serde_json::from_str(unfenced(answer.trim())).unwrap_or(Value::Null);
    let plans = match &value {
        Value::Object(fields) if fields.len() == 1 => fields.get("plans").and_then(Value::as_array),
        _ => None,
    };
    let Some(plans) = plans.filter(|plans| plans.len() <= 3) else {
        fail!("The model did not return a valid JSON proposal. Try a more specific request.")
    };
    if plans.is_empty() {
        fail!("No supported plan was returned. Specify the selection and desired changes.");
    }
    plans.iter().map(|plan| decode_one(plan, tested)).collect()
}
fn decode_one(plan: &Value, tested: &BTreeMap<String, Plan>) -> Result<Plan> {
    let none = Map::new();
    let fields = plan.as_object().unwrap_or(&none);
    // An unusable title is left for the preview to refuse, like an unusable step.
    let title = fields.get("title").map(|title| title.as_str().unwrap_or("").to_owned());
    if let Some(id) = fields.get("proposal_id") {
        let known = id.as_str().and_then(|id| tested.get(id));
        let Some(known) = known.filter(|_| fields.keys().all(|k| k == "title" || k == "proposal_id")) else {
            fail!("A model proposal referred to an unknown draft or supplied extra fields.")
        };
        return Ok(Plan { title: title.or_else(|| known.title.clone()), steps: known.steps.clone() });
    }
    let Some(steps) = fields.get("steps").and_then(Value::as_array) else {
        fail!("A model proposal has no step list.")
    };
    if steps.iter().any(|step| step["op"] == "detail") {
        fail!("Review furnishing changes as a local plan.");
    }
    if let Some(other) = fields.keys().find(|k| *k != "title" && *k != "steps") {
        fail!("Unknown proposal field: {}", take_utf16(other, 64));
    }
    Ok(Plan { title, steps: steps.iter().cloned().map(session::whole_numbers).collect() })
}
/// Without the code fence that models like to put around JSON.
fn unfenced(text: &str) -> &str {
    let inside = text.split_once('\n').and_then(|(first, rest)| {
        let fence = first.strip_prefix("```")?;
        (fence.is_empty() || fence.eq_ignore_ascii_case("json")).then_some(rest)
    });
    inside.and_then(|rest| rest.strip_suffix("\n```")).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::format::load_bytes;

    fn plan(title: Option<&str>, to: &str) -> Plan {
        let step = json!({"op": "replace", "from": "spruce_stairs", "to": to});
        Plan { title: title.map(str::to_owned), steps: vec![step] }
    }
    fn step(to: &str) -> Value {
        plan(None, to).steps.remove(0)
    }

    #[test]
    fn answers() {
        let none = BTreeMap::new();
        let text = json!({"plans": [{"title": "Oak", "steps": [step("oak_stairs")]}]}).to_string();
        for fence in [
            text.clone(),
            format!("  {text}\n"),
            format!("```\n{text}\n```"),
            format!("```json\n{text}\n```"),
            format!("\n```JSON\n{text}\n```\n"),
        ] {
            assert_eq!(decode(&fence, &none).unwrap(), [plan(Some("Oak"), "oak_stairs")], "{fence}");
        }
        let invalid = "The model did not return a valid JSON proposal. Try a more specific request.";
        for bad in [
            "",
            "Here is a plan",
            "[]",
            "{}",
            "{\"plans\":{}}",
            "{\"plans\":[],\"note\":1}",
            "{\"plans\":[{},{},{},{}]}",
            "```yaml\n{\"plans\":[]}\n```",
            "```json\n{\"plans\":[]}",
            &format!("Sure!\n{text}"),
        ] {
            assert_eq!(decode(bad, &none).unwrap_err().0, invalid, "{bad}");
        }
        let why = |text: &str| decode(text, &none).unwrap_err().0;
        let empty = "No supported plan was returned. Specify the selection and desired changes.";
        assert_eq!(why("{\"plans\":[]}"), empty);
        for bad in ["{\"plans\":[7]}", "{\"plans\":[{\"title\":\"x\"}]}", "{\"plans\":[{\"steps\":{}}]}"] {
            assert_eq!(why(bad), "A model proposal has no step list.");
        }
        let detail = "{\"plans\":[{\"steps\":[{\"op\":\"detail\"}]}]}";
        assert_eq!(why(detail), "Review furnishing changes as a local plan.");
        assert_eq!(why("{\"plans\":[{\"steps\":[],\"why\":1}]}"), "Unknown proposal field: why");
        // The preview refuses what cannot work, and the user can go on from there.
        let odd =
            decode("{\"plans\":[{\"title\":5,\"steps\":[{\"n\":2.0}]},{\"steps\":[]}]}", &none).unwrap();
        assert_eq!((odd[0].title.as_deref(), &odd[0].steps[0]["n"]), (Some(""), &json!(2)));
        assert_eq!(odd[1], Plan::default());
    }
    #[test]
    fn tested_plans() {
        let tested = BTreeMap::from([("a1".to_owned(), plan(Some("Draft"), "oak_stairs"))]);
        let read = |plan: Value| decode(&json!({"plans": [plan]}).to_string(), &tested);
        assert_eq!(read(json!({"proposal_id": "a1"})).unwrap(), [plan(Some("Draft"), "oak_stairs")]);
        let named = read(json!({"proposal_id": "a1", "title": "Oak"})).unwrap();
        assert_eq!(named, [plan(Some("Oak"), "oak_stairs")]);
        for bad in [
            json!({"proposal_id": "a2"}),
            json!({"proposal_id": 1}),
            json!({"proposal_id": "a1", "steps": []}),
            json!({"proposal_id": "a1", "title": "x", "note": ""}),
        ] {
            let why = read(bad).unwrap_err().0;
            assert_eq!(why, "A model proposal referred to an unknown draft or supplied extra fields.");
        }
    }
    #[test]
    fn what_codex_is_told() {
        let tools = definitions();
        let find = |name: &str| tools.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap().clone();
        let preview = find("strata_preview_changes")["inputSchema"].clone();
        assert_eq!(preview["required"], json!(["steps"]));
        assert_eq!(preview["properties"].as_object().unwrap().len(), 1);
        let step = &preview["properties"]["steps"]["items"];
        assert!(step.get("description").is_none());
        let operations = step["properties"]["op"]["enum"].as_array().unwrap();
        assert_eq!((operations.len(), operations.contains(&"detail".into())), (OPERATIONS.len() - 1, false));
        assert_eq!(step["properties"].as_object().unwrap().len(), 1);
        let region = find("strata_read_region");
        assert!(region["inputSchema"]["properties"].get("copies").is_some());
        for word in ["details", "view_id", "pixels"] {
            assert!(region["inputSchema"]["properties"].get(word).is_none(), "{word}");
        }
        assert!(instructions(true).len() > instructions(false).len());
        assert!(instructions(true).contains("(booleans).\nThe builder enabled up to 8 Strata calls"));
    }
    #[test]
    fn limits() {
        let w = load_bytes(include_bytes!("../../tests/data/cottage.strata")).unwrap();
        let mut tools = PlanningTools::new(w);
        let call = |id: &str, tool: &str, args: Value| json!({"callId": id, "tool": tool, "arguments": args});
        for bad in [
            call("", "strata_read_region", json!({})),
            call("1", "read_region", json!({})),
            call("1", "strata_render_view", json!({})),
            call("1", "strata_read_region", json!([])),
            json!({"callId": 1, "tool": "strata_read_region", "arguments": {}}),
            json!({"callId": "1", "tool": "strata_read_region", "arguments": {}, "namespace": "x"}),
        ] {
            assert!(matches!(tools.admit(&bad), Err(Refusal::Unsupported)), "{bad}");
        }
        assert_eq!(tools.used(), 0);
        let mut ask = |tool: &str, args: Value| {
            let answer = tools.answer(&call("1", tool, args));
            (answer["success"] == true, answer["contentItems"][0]["text"].as_str().unwrap().to_owned())
        };
        let long = "x".repeat(MAX_REQUEST);
        let too_much = "Use a smaller tool request (64 KiB maximum).";
        assert_eq!(ask("strata_lookup_blocks", json!({"query": long})), (false, too_much.into()));
        let details = json!({"steps": [{"op": "detail"}]});
        assert_eq!(ask("strata_preview_changes", details), (false, NO_DETAILS.into()));
        let (worked, text) = ask("strata_read_region", json!({"nothing": "é".repeat(600)}));
        assert!(!worked && text.encode_utf16().count() <= 512, "{text}");
        tools.left = 80;
        let answer = tools.answer(&call("1", "strata_lookup_blocks", json!({"query": "stone"})));
        assert_eq!(
            answer["contentItems"][0]["text"],
            "The result is too large. Request a smaller area or fewer cells."
        );
        assert!(tools.left < 80);
        assert!(matches!(
            tools.admit(&call("9", "strata_lookup_blocks", json!({}))),
            Err(Refusal::OverBudget)
        ));
    }
}
