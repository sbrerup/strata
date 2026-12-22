//! One session with its single draft, as an agent uses it.

use serde_json::{Value, json};
use std::path::Path;
use strata_assets::Assets;
use strata_assist::session::{Session, load_input};
use strata_core::World;
use strata_core::format::load_bytes;

const EXPIRED: &str = "Unknown or expired proposal_id. Run inspect_project to find the pending draft.";

fn cottage() -> World {
    load_bytes(include_bytes!("data/cottage.strata")).unwrap()
}
fn open(world: World, output: Option<&Path>) -> Session {
    Session::new(world, output.map(Path::to_owned), Assets::without_client())
}
fn roof() -> Value {
    json!({"op": "replace", "part": "Roof profile", "from": "spruce_stairs", "to": "oak_stairs", "linked": true})
}
fn draw(block: &str, at: [i32; 3]) -> Value {
    json!({"op": "draw", "block": block, "points": [at]})
}
#[track_caller]
fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    s.call(tool, &args).unwrap_or_else(|e| panic!("{tool} {args}: {e}"))
}
#[track_caller]
fn refuse(s: &mut Session, tool: &str, args: Value) -> String {
    s.call(tool, &args).expect_err(&format!("{tool} {args} was accepted")).0
}

/// The size of the change and every inspection, for requests in words.
#[test]
fn same_answers_as_before() {
    let goldens: Value = serde_json::from_str(include_str!("data/prompts.json")).unwrap();
    let viaduct = load_bytes(include_bytes!("data/viaduct.strata")).unwrap();
    let projects = [
        ("examples/Gabled Cottage.strata", cottage()),
        ("examples/Suncrest Viaduct.strata", viaduct),
        ("(blank project)", World::default()),
    ];
    let (mut problems, mut count) = (Vec::new(), 0);
    for (name, world) in projects {
        for case in goldens[name].as_array().unwrap().iter().filter(|case| case["prompt"].is_string()) {
            let mut session = open(world.snapshot(), None);
            let answer = match session.call("preview_changes", &json!({"prompt": case["prompt"]})) {
                Ok(answer) => answer,
                Err(e) => json!({"error": e.0}),
            };
            let report = if answer["report"].is_object() { &answer["report"] } else { &answer };
            for (key, expected) in case.as_object().unwrap() {
                let found = match key.as_str() {
                    "prompt" | "alternatives" => continue,
                    "plan" | "options" => &answer[key],
                    key => &report[key],
                };
                // The old program named any one of the occupied cells, this one the lowest.
                let cell = |v: &Value| v.as_str().and_then(|v| Some(v.split_once("cell at ")?.0.to_owned()));
                if found != expected && (cell(expected).is_none() || cell(found) != cell(expected)) {
                    problems.push(format!("{name}, {}: {key} {found}, not {expected}", case["prompt"]));
                }
            }
            count += 1;
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert!(count > 80, "{count}");
}
#[test]
fn a_draft_is_reviewed_then_saved_once() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("copy.strata");
    let s = &mut open(cottage(), Some(&path));
    assert_eq!(run(s, "inspect_project", json!({}))["output_enabled"], true);
    run(s, "query_selection", json!({"part": "Roof profile"}));
    let edit = json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true});
    let id = run(s, "modify_component", edit)["proposal_id"].clone();
    let state = run(s, "inspect_project", json!({"summary": true}));
    assert_eq!((&state["pending_proposal_id"], &state["reviewed"]), (&id, &json!(false)));
    let apply = json!({"proposal_id": id, "approve": true});
    refuse(s, "apply_proposal", apply.clone());
    let shown = run(s, "preview_changes", json!({"proposal_id": id}));
    assert_eq!(shown["report"]["replaced"], 54);
    assert_eq!(shown["plan"]["steps"][0]["area"], json!([[0, 5, 0], [6, 8, 0]]));
    assert_eq!(shown["samples"].as_array().unwrap().len(), 3);
    assert_eq!(shown["samples_truncated"], true);
    for bad in [json!(false), json!("true"), json!(1)] {
        refuse(s, "apply_proposal", json!({"proposal_id": id, "approve": bad}));
    }
    assert_eq!(refuse(s, "apply_proposal", json!({"proposal_id": "x", "approve": true})), EXPIRED);
    assert!(!path.exists());
    assert_eq!(run(s, "apply_proposal", apply.clone())["saved"], true);
    assert_eq!(load_input(&path).unwrap().world.count, 273);
    assert_eq!(refuse(s, "apply_proposal", apply), EXPIRED);
    let state = run(s, "inspect_project", json!({}));
    assert_eq!((&state["output_enabled"], &state["saved"]), (&json!(false), &json!(true)));
    assert_eq!(state["materials"]["minecraft:oak_stairs"], 54);
}
#[test]
fn another_file_wins_the_race() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("claimed.strata");
    let s = &mut open(World::default(), Some(&path));
    let id = run(s, "preview_changes", json!({"steps": [draw("stone", [0, 0, 0])]}))["proposal_id"].clone();
    std::fs::write(&path, "keep this file").unwrap();
    refuse(s, "apply_proposal", json!({"proposal_id": id, "approve": true}));
    assert_eq!(std::fs::read(&path).unwrap(), b"keep this file");
    assert_eq!(run(s, "inspect_project", json!({}))["blocks"], 0);
    assert!(s.draft.is_some(), "the design is not lost");
    assert_eq!(folder.path().read_dir().unwrap().count(), 1);
}
#[test]
fn revisions_replace_the_draft() {
    let s = &mut open(cottage(), None);
    let first = run(s, "preview_changes", json!({"steps": [roof()], "title": "Oak"}))["proposal_id"].clone();
    let both = "Give a proposal_id or steps. To revise, also set keep_steps.";
    let glass = draw("glass", [-1, 0, 0]);
    assert_eq!(refuse(s, "preview_changes", json!({"proposal_id": first, "steps": [glass]})), both);
    assert_eq!(refuse(s, "preview_changes", json!({})), both);
    let four = json!({"proposal_id": first, "keep_steps": 4});
    assert_eq!(refuse(s, "preview_changes", four), "The draft contains only 1 steps.");
    let next = run(s, "preview_changes", json!({"proposal_id": first, "steps": [glass], "keep_steps": 1}));
    assert_ne!(next["proposal_id"], first);
    assert_eq!(next["plan"]["steps"], json!([roof(), glass]));
    assert_eq!((&next["plan"]["title"], &next["report"]["added"]), (&json!("Oak"), &json!(1)));
    assert_eq!(refuse(s, "preview_changes", json!({"proposal_id": first})), EXPIRED);

    // Whatever fails leaves the draft as it was.
    let id = &next["proposal_id"];
    let bad = json!({"op": "replace", "from": "bedrock", "to": "stone"});
    refuse(s, "preview_changes", json!({"proposal_id": id, "steps": [bad], "keep_steps": 1}));
    refuse(s, "generate_structure", json!({"proposal_id": id, "kind": "pyramid"}));
    let failing = json!([{"tool": "check_build", "expect": {"issues": 9}}]);
    let text = refuse(s, "preview_changes", json!({"steps": [roof()], "queries": failing}));
    assert_eq!(text, "queries[0] (check_build): Expected issues = 9, got 0.");
    assert_eq!(run(s, "inspect_project", json!({"proposal_id": id}))["blocks"], 274);

    // Steps of the two short tools go on from the draft, a new selection drops it.
    let tower =
        json!({"proposal_id": id, "kind": "floor", "material": "stone", "area": [[9, 0, 0], [11, 0, 2]]});
    let id = run(s, "generate_structure", tower)["proposal_id"].clone();
    assert_eq!(s.draft.as_ref().unwrap().preview.plan.steps.len(), 3);
    run(s, "query_selection", json!({"part": "Roof profile", "select": false}));
    assert!(s.draft.is_some());
    run(s, "query_selection", json!({"part": "Roof profile"}));
    assert_eq!(refuse(s, "preview_changes", json!({"proposal_id": id})), EXPIRED);
}
#[test]
fn generated_parts_can_be_named_by_uid() {
    let s = &mut open(World::default(), None);
    let floor = json!({"kind": "floor", "material": "stone", "area": [[0, 0, 0], [6, 0, 4]]});
    let id = run(s, "generate_structure", floor)["proposal_id"].clone();
    let part = run(s, "inspect_project", json!({"proposal_id": id}))["parts"][0]["uid"].clone();
    let edit = json!({"proposal_id": id, "op": "replace", "from": "stone", "to": "bricks", "part": part});
    let id = run(s, "modify_component", edit)["proposal_id"].clone();
    let shown = run(s, "preview_changes", json!({"proposal_id": id}));
    assert_eq!(shown["report"]["added"], 35);
    assert_eq!(shown["plan"]["steps"].as_array().unwrap().len(), 2);
}
#[test]
fn batches_and_expectations() {
    let s = &mut open(cottage(), None);
    let queries = json!([
        {"tool": "inspect_project", "summary": true, "expect": {"blocks": 273.0, "title": "Gabled Cottage"}},
        {"tool": "lookup_blocks", "query": "stairs", "limit": 1},
        {"tool": "check_build", "summary": true},
    ]);
    let results = run(s, "batch", json!({"queries": queries}))["results"].clone();
    assert_eq!(results[0], json!({"verified": true}));
    assert_eq!((&results[1]["matches"], &results[2]["issues"]), (&json!(["acacia_stairs"]), &json!(0)));
    let id = run(s, "preview_changes", json!({"steps": [roof()]}))["proposal_id"].clone();
    let draft = json!({"proposal_id": id, "queries": [{"tool": "read_region", "changes": true, "limit": 1}]});
    assert_eq!(run(s, "batch", draft)["results"][0]["cells"][0]["before"], "spruce_stairs[facing=east]");
    for (query, text) in [
        (json!({"tool": "inspect_project", "expect": {"blocks": 5}}), "Expected blocks = 5, got 273."),
        (json!({"tool": "inspect_project", "expect": {"walls": 5}}), "Expected walls = 5, got missing."),
        (
            json!({"tool": "inspect_project", "expect": {}}),
            "Use expect with a nonempty object of exact result fields.",
        ),
        (json!({"tool": "inspect_project", "proposal_id": id}), "Use one proposal_id on the batch."),
    ] {
        let text = format!("queries[1] (inspect_project): {text}");
        let queries = json!([{"tool": "describe_step", "op": "mix"}, query]);
        assert_eq!(refuse(s, "batch", json!({"queries": queries})), text);
    }
    let big = json!({"queries": vec![json!({"tool": "describe_step", "op": "draw"}); 17]});
    assert_eq!(refuse(s, "batch", big), "queries expects 1–16 array elements.");
    let nested = json!({"queries": [{"tool": "batch", "queries": []}]});
    assert!(refuse(s, "batch", nested).starts_with("queries[0].tool expects inspect_project | "));
}
#[test]
fn a_step_is_explained_by_its_own_fields() {
    // Three other operations have a "from", and there it is a material.
    let step = json!({"op": "draw", "block": "stone", "from": [0, 0, 0], "to": [1, 1, 1]});
    let refused = refuse(&mut open(cottage(), None), "preview_changes", json!({"steps": [step]}));
    let known = "area, axis, block, hollow, label, linked, name, op, overwrite, part, points, shape";
    assert_eq!(refused, format!("Step 1 (draw): Unexpected from. Allowed fields: {known}."));
}
#[test]
fn questions_in_words_are_not_drafts() {
    let s = &mut open(cottage(), None);
    let ask = |more: Value| {
        let mut args = json!({"prompt": "Check the roof"});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    let answer = run(s, "preview_changes", ask(json!({})));
    assert_eq!((&answer["inspection"], &answer["checked"]), (&json!(true), &json!(7)));
    assert!(s.draft.is_none());
    refuse(s, "preview_changes", ask(json!({"views": [1]})));
    refuse(s, "preview_changes", ask(json!({"queries": [{"tool": "check_build"}]})));
    refuse(s, "preview_changes", ask(json!({"option": 1})));
    refuse(s, "preview_changes", ask(json!({"steps": [roof()]})));
}
#[test]
fn a_window_answers_for_itself() {
    let s = &mut Session::live(cottage(), "now".into(), Assets::without_client());
    assert!(refuse(s, "render_view", json!({"viewport": true})).contains("live desktop session"));
    s.window = Some(Box::new(|query| Ok(json!({"asked": query}))));
    let state = run(s, "inspect_project", json!({"summary": true}));
    assert_eq!((&state["live"], &state["snapshot_id"]), (&json!(true), &json!("now")));
    assert_eq!(state["editor"], json!({"asked": {}}));
    let view = json!({"viewport": true});
    assert_eq!(run(s, "render_view", view.clone()), json!({"asked": view}));
    let pick = json!({"view_id": "a", "pixels": [[1, 2]]});
    assert_eq!(run(s, "read_region", pick.clone()), json!({"asked": pick}));
    refuse(s, "read_region", json!({"view_id": "a", "pixels": [[1, 2]], "limit": 5}));
    refuse(s, "render_view", json!({"viewport": true, "quarter_turns": 1}));

    let steps = json!([roof()]);
    let text = refuse(s, "preview_changes", json!({"steps": steps, "snapshot_id": "before"}));
    assert!(text.starts_with("The editor snapshot expired."), "{text}");
    let draft = run(s, "preview_changes", json!({"steps": steps, "snapshot_id": "now"}));
    refuse(s, "apply_proposal", json!({"proposal_id": draft["proposal_id"], "approve": true}));
    // Looking does not move the selection of the builder, nor drop the draft.
    let look = run(s, "query_selection", json!({"part": "Roof profile"}));
    assert_eq!((&look["selection"], s.draft.is_some()), (&Value::Null, true));
}
#[test]
fn only_new_projects_take_the_title() {
    let plan = json!({"steps": [draw("stone", [0, 0, 0])], "title": " My \n tower "});
    let title = |s: &mut Session| {
        run(s, "preview_changes", plan.clone());
        s.draft.as_ref().unwrap().preview.model.title.clone()
    };
    assert_eq!(title(&mut open(World::default(), None)), "My tower");
    let untitled = World { title: "Mill".into(), ..World::default() };
    assert_eq!(title(&mut open(untitled, None)), "Mill");
    let live = &mut Session::live(World::default(), "now".into(), Assets::without_client());
    assert_eq!(title(live), World::default().title);
}
#[test]
fn nothing_an_agent_sends_can_crash_it() {
    let s = &mut open(cottage(), None);
    let far = 30_000_000;
    let odd = [
        json!(null),
        json!([]),
        json!("x"),
        json!({"queries": null}),
        json!({"area": [[far, far, far], [-far, -far, -far]]}),
        json!({"area": [[-far, -far, -far], [far, far, far]]}),
        json!({"area": [[1e300, 0, 0], [0, 0, 0]]}),
        json!({"part": ""}),
        json!({"steps": [{}]}),
        json!({"steps": [{"op": "draw", "block": "stone", "area": [[-far, -far, -far], [far, far, far]]}]}),
        json!({"start": [far, far, far], "finish": [-far, -far, -far]}),
        json!({"query": "", "limit": 0}),
        json!({"op": ""}),
        json!({"kind": "tower", "area": [[far, far, far], [far, far, far]]}),
        json!({"prompt": "\u{0}\u{fffd}é ".repeat(20)}),
        json!({"queries": [[]]}),
        json!({"view_id": "", "pixels": []}),
        json!({"cut_y": -far, "views": [0]}),
    ];
    let tools = strata_assist::session::tools(false, true, true);
    let names = tools.iter().map(|t| t["name"].as_str().unwrap()).chain(["", "é".repeat(200).leak()]);
    for name in names {
        for args in &odd {
            let _ = s.call(name, args);
        }
    }
    assert_eq!(run(s, "inspect_project", json!({}))["blocks"], 273);
}
