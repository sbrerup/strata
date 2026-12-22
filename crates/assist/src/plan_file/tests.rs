use super::*;
use serde_json::json;
use strata_core::{Area, Pos};

fn refused(bytes: &[u8]) -> String {
    read(bytes).unwrap_err().0
}

#[test]
fn json_errors_name_the_byte() {
    for (text, message) in [
        ("{\"steps\":[}", "11. expected value"),
        ("{\n\"steps\":[\n x]}", "14. expected value"),
        ("{\"a\":\"é\",}", "11. trailing comma"),
        ("{} {}", "4. trailing characters"),
        ("{", "1. EOF while parsing an object"),
    ] {
        assert_eq!(parse(text).unwrap_err().0, format!("Invalid JSON at byte {message}"), "{text}");
    }
}
#[test]
fn one_form_of_a_number() {
    let value = parse("{\"steps\":[{\"n\":3.0,\"x\":0.5,\"p\":[1e2,-0.0]}]}").unwrap();
    assert_eq!(value, json!({"steps": [{"n": 3, "x": 0.5, "p": [100, 0]}]}));
}
#[test]
fn only_the_plan_of_a_saved_preview() {
    let plan = json!({"title": "Oak roof", "steps": [{"op": "check"}]});
    let saved = json!({"plan": plan, "report": {"added": 1}, "review_token": "x", "options": ["Oak roof"]});
    assert_eq!(parse(&saved.to_string()).unwrap(), plan);
    let kept = json!({"plan": plan, "report": {}, "steps": []});
    assert_eq!(parse(&kept.to_string()).unwrap(), kept);
}
#[test]
fn refusals() {
    assert_eq!(refused(b""), "Unable to read a complete plan from this file.");
    assert_eq!(refused(&vec![b' '; MAX_BYTES + 1]), "Choose a readable JSON plan of up to one MiB.");
    assert_eq!(open(Path::new(".")).unwrap_err().0, "Choose a readable JSON plan of up to one MiB.");
    assert_eq!(
        open(Path::new("missing.plan.json")).unwrap_err().0,
        "Choose a readable JSON plan of up to one MiB."
    );
    for text in ["", "  ", "[]", "\"steps\"", "Build a tower"] {
        let message = from_text(text).unwrap_err().0;
        assert_eq!(message, "Choose a JSON object containing a steps array.", "{text}");
    }
    for text in ["{}", "{\"steps\":[]}", "{\"steps\":{}}"] {
        assert_eq!(from_text(text).unwrap_err().0, "Use a JSON plan containing 1–12 steps.", "{text}");
    }
    assert!(is_plan_file(Path::new("C:/a/Oak Roof.PLAN.json")));
    assert!(!is_plan_file(Path::new("a.json")) && !is_plan_file(Path::new("plan.json")));
}
#[test]
fn files_do_not_need_the_selection() {
    let mut w = World::default();
    let steps = [
        json!({"op": "replace", "from": "stone", "to": "dirt"}),
        json!({"op": "route", "name": "A1"}),
        json!({"op": "draw", "block": "stone", "points": [[0, 0, 0]]}),
        json!({"op": "check"}),
    ];
    let plan = Plan { title: Some("A \"b\"".into()), steps: steps.to_vec() };
    let written = |w: &World| -> Value { serde_json::from_slice(&write(w, &plan).unwrap()).unwrap() };
    assert_eq!(written(&w), json!({"title": "A \"b\"", "steps": steps}));
    w.selection = Some(Area::new(Pos::ZERO, Pos::new(1, 2, 3)));
    let area = json!([[0, 0, 0], [1, 2, 3]]);
    let text = String::from_utf8(write(&w, &plan).unwrap()).unwrap();
    assert!(text.contains("    {\"op\":\"replace\",\"area\":[[0,0,0],[1,2,3]],\"from\":"), "{text}");
    let after = written(&w);
    assert_eq!((&after["steps"][0]["area"], &after["steps"][3]["area"]), (&area, &area));
    assert_eq!((&after["steps"][1], &after["steps"][2]), (&steps[1], &steps[2]));
    let left = remaining(&w, &plan, 2).unwrap();
    assert_eq!((left.steps.len(), left.title.as_deref()), (2, Some("Continue commission")));
    assert_eq!(remaining(&w, &plan, 3), None);
    assert_eq!(remaining(&w, &plan, 9), None);
}
