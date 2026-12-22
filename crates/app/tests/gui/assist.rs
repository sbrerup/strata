//! Assist: commands, plan files, the review, project notes, Codex and agents.

use crate::{picture, robot};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use strata::gui::Robot;
use strata::gui::assist::{self, Tell};
use strata::gui::editor::Tab;
use strata::gui::settings::Store;
use strata_assist::codex::{Notice, Request};
use strata_assist::{Plan, live, notes};
use strata_core::format::{load_project, project_bytes};
use strata_core::parts::compare_copies;
use strata_core::{Area, Pos, Tag, World, block};
use strata_edit::pick::{Ray, Scene, no_boxes};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples").join(name)
}
fn project(name: &str) -> World {
    load_project(&std::fs::read(example(name)).expect(name)).expect(name)
}
/// The cottage with one of its linked roofs selected.
fn cottage() -> Robot {
    let mut robot = robot();
    robot.ed.load(project("Gabled Cottage.strata"), None).expect("a project");
    robot.ed.world.selection = Some(robot.ed.world.parts[0].source);
    robot.ed.settings.set("assist/provider", "offline");
    robot.steps(3);
    robot
}
/// A blank site.
fn blank() -> Robot {
    let mut robot = robot();
    robot.ed.load(World::default(), None).expect("a project");
    robot.steps(3);
    robot
}
fn count(w: &World, short: &str) -> usize {
    let mut n = 0;
    w.visit(w.bounds(), |_, id| n += usize::from(id.short() == short));
    n
}
/// What a text of the window says.
fn says(robot: &Robot, name: &str) -> String {
    let start = format!("{name}: ");
    let names = robot.names();
    let found = names.iter().find_map(|n| n.strip_prefix(&start));
    found.unwrap_or_else(|| panic!("nothing is called {name}. There are: {names:?}")).to_owned()
}
fn preview(robot: &mut Robot, request: &str) {
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    robot.fill("assistPrompt", request);
    robot.key("Ctrl+Enter");
    robot.wait();
}
fn pick(robot: &mut Robot, list: &str, item: &str) {
    robot.click(list);
    robot.steps(2);
    robot.click(item);
    robot.wait();
}

/// One request of an agent, while the window goes on as usual.
fn ask(robot: &mut Robot, folder: &Path, tool: &str, args: Value) -> Result<Value, String> {
    let (folder, tool) = (folder.to_owned(), tool.to_owned());
    let asked = std::thread::spawn(move || live::call(&folder, &tool, &args));
    while !asked.is_finished() {
        robot.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    robot.steps(2);
    asked.join().expect("an agent").map_err(|e| e.0)
}
fn step() -> Value {
    json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true})
}
fn propose(robot: &mut Robot, folder: &Path) -> String {
    let id = ask(robot, folder, "inspect_project", json!({"summary": true})).expect("a project");
    let args = json!({"steps": [step()], "title": "Oak roof", "snapshot_id": id["snapshot_id"]});
    let draft = ask(robot, folder, "preview_changes", args).expect("a draft");
    assert_eq!(draft["report"]["replaced"], 54);
    draft["proposal_id"].as_str().expect("an id").to_owned()
}

#[test]
fn an_agent_proposes_and_the_user_decides() {
    let place = tempfile::tempdir().expect("a folder");
    let folder = place.path();
    let mut robot = cottage();
    assist::share(&mut robot.ed, folder);
    robot.ed.apply("Unsaved work", |w| w.put(Pos::new(-2, 0, 0), block("minecraft:stone")));
    robot.steps(2);
    assert!(!assist::connected(&robot.ed) && !assist::ready(&robot.ed));
    let seen = ask(&mut robot, folder, "inspect_project", json!({})).expect("a project");
    assert!(assist::connected(&robot.ed), "the user sees an agent join");
    assert_eq!(robot.ed.toast_text(), Some("Agent connected   ·   You review every change"));
    assert_eq!((&seen["blocks"], &seen["live"]), (&json!(274), &json!(true)), "unsaved work counts");
    let editor = &seen["editor"];
    assert_eq!(editor["tool"], robot.ed.tools.tool().name());
    assert_eq!(editor["block"], robot.ed.tools.settings.selected.name());
    assert_eq!(editor["hotbar"].as_array().map(Vec::len), Some(9));
    assert_eq!(editor["plane"], json!({"axis": "y", "level": 0}));
    let now = |robot: &mut Robot| {
        ask(robot, folder, "inspect_project", json!({"summary": true})).expect("a project")
    };
    let first = now(&mut robot);
    assert_eq!(first["snapshot_id"], seen["snapshot_id"], "the same project keeps its name");

    // Nobody reads half a stroke.
    robot.ed.world.begin("in flight");
    assert!(ask(&mut robot, folder, "inspect_project", json!({})).unwrap_err().contains("busy"));
    robot.ed.world.cancel();

    let id = propose(&mut robot, folder);
    assert!(assist::ready(&robot.ed));
    assert_eq!(robot.ed.toast_text(), Some("Agent proposal ready   ·   Ctrl+K to review"));
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    picture(&mut robot, "assist-ready");
    let revision = robot.ed.world.revision;
    robot.click("assistLocalReview");
    robot.wait();
    assert_eq!(says(&robot, "assistQuestion"), "Local agent proposal · Gabled Cottage");
    assert_eq!(says(&robot, "assistApply"), "Apply 54 block changes");
    assert_eq!(robot.ed.toast_text(), None, "the invitation is taken");
    picture(&mut robot, "assist-review-agent");
    robot.click("assistDiscard");
    robot.steps(3);
    assert_eq!(robot.ed.world.revision, revision);
    let review = now(&mut robot)["editor"]["last_review"].clone();
    assert_eq!(review, json!({"proposal_id": id, "outcome": "not_applied"}));

    // Another selection means another project to an agent.
    let id = propose(&mut robot, folder);
    let selection = robot.ed.world.selection;
    robot.ed.world.selection = Some(robot.ed.world.bounds());
    robot.steps(3);
    assert!(!assist::ready(&robot.ed), "a selection expires the proposal");
    robot.ed.world.selection = selection;
    robot.steps(3);
    assert!(!assist::ready(&robot.ed), "and does not bring it back");
    assert_eq!(now(&mut robot)["editor"]["last_review"], json!({"proposal_id": id, "outcome": "expired"}));

    // Ctrl+K and Enter are all it takes.
    let id = propose(&mut robot, folder);
    robot.ed.show_tab(Tab::Blocks);
    robot.key("Ctrl+K");
    robot.wait();
    robot.key("Enter");
    robot.wait();
    assert_eq!((count(&robot.ed.world, "oak_stairs"), robot.ed.world.count), (54, 274));
    let review = now(&mut robot)["editor"]["last_review"].clone();
    assert_eq!((&review["proposal_id"], &review["outcome"]), (&json!(id), &json!("applied")));
    assert_eq!((&review["replaced"], &review["steps"]), (&json!(54), &json!(1)));
    assert_eq!((&review["current_revision"], &review["revised"]), (&json!(true), &json!(false)));
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert_eq!(robot.ed.world.revision, revision, "one step back");
    assert_eq!(now(&mut robot)["editor"]["last_review"]["current_revision"], false);

    // The user takes only a part of it.
    propose(&mut robot, folder);
    robot.key("Ctrl+K");
    robot.wait();
    robot.click("assistLinked");
    robot.wait();
    robot.click("assistApply");
    robot.wait();
    let review = now(&mut robot)["editor"]["last_review"].clone();
    assert_eq!((&review["replaced"], &review["revised"]), (&json!(6), &json!(true)));
    assert_eq!(count(&robot.ed.world, "oak_stairs"), 6);
    robot.key("Ctrl+Z");
    robot.steps(2);

    // Another project starts afresh.
    propose(&mut robot, folder);
    robot.ed.load(World::default(), None).expect("a project");
    robot.steps(3);
    assert!(!assist::ready(&robot.ed) && !assist::connected(&robot.ed));
    assert_eq!(now(&mut robot)["title"], "Untitled");
}

#[test]
fn agents_get_answers_while_the_window_is_minimized_or_a_dialog_is_open() {
    let place = tempfile::tempdir().expect("a folder");
    let mut robot = cottage();
    assist::share(&mut robot.ed, place.path());
    robot.run_command("localAgent");
    robot.steps(3);
    let seen = ask(&mut robot, place.path(), "inspect_project", json!({"summary": true}));
    assert_eq!(seen.expect("a project")["title"], "Gabled Cottage");
    assert_ne!(robot.ed.toast_text(), Some("Agent connected   ·   You review every change"));
    robot.key("Escape");
    robot.steps(2);
    assert_eq!(robot.ed.toast_text(), Some("Agent connected   ·   You review every change"), "said later");

    let folder = place.path().to_owned();
    let asked = std::thread::spawn(move || live::call(&folder, "inspect_project", &json!({"summary": true})));
    while !asked.is_finished() {
        robot.ed.unseen();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(asked.join().expect("an agent").expect("a project")["blocks"], 273);
}

#[test]
fn an_agent_sees_what_the_user_sees() {
    let place = tempfile::tempdir().expect("a folder");
    let folder = place.path();
    let mut robot = cottage();
    if robot.picture().is_none() {
        return;
    }
    assist::share(&mut robot.ed, folder);
    robot.ed.reset_view();
    robot.steps(3);
    let seen = ask(&mut robot, folder, "render_view", json!({"viewport": true})).expect("a picture");
    let (width, height) = (seen["width"].as_u64().expect("w"), seen["height"].as_u64().expect("h"));
    assert!(width <= 1280 && height <= 900 && seen["view_id"].is_string(), "{width} × {height}");
    let pixels: Vec<_> =
        (1..6).flat_map(|y| (1..6).map(move |x| json!([width * x / 6, height * y / 6]))).collect();
    let args = json!({"pixels": pixels, "view_id": seen["view_id"]});
    let hits = ask(&mut robot, folder, "read_region", args.clone()).expect("blocks");
    let hits = hits["cells"].as_array().expect("cells");
    let solid = hits.iter().filter(|h| h.get("at").is_some()).count();
    assert!(hits.len() == 25 && solid > 0 && solid < 25, "{solid} of {} hit the cottage", hits.len());
    robot.ed.tools.camera.target.x += 2.0;
    robot.steps(2);
    let stale = ask(&mut robot, folder, "read_region", args).unwrap_err();
    assert!(stale.contains("changed or expired"), "{stale}");
}

#[test]
fn agents_talk_to_the_window_that_was_used_last() {
    let place = tempfile::tempdir().expect("a folder");
    let folder = &place.path().join("sharing");
    std::fs::create_dir(folder).expect("a folder");
    let shared = || Store::at(place.path().join("settings.json"));
    let open = |world: World| {
        let mut robot = robot();
        robot.ed.settings = shared();
        assist::share(&mut robot.ed, folder);
        robot.ed.load(world, None).expect("a project");
        robot.steps(2);
        std::thread::sleep(Duration::from_millis(30));
        robot
    };
    let mut first = open(project("Gabled Cottage.strata"));
    let mut second = open(World::default());
    let title = |a: &mut Robot, b: &mut Robot| {
        let folder = folder.clone();
        let asked =
            std::thread::spawn(move || live::call(&folder, "inspect_project", &json!({"summary": true})));
        while !asked.is_finished() {
            a.step();
            b.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        asked.join().expect("an agent").map(|p| p["title"].as_str().unwrap_or("").to_owned()).map_err(|e| e.0)
    };
    assert_eq!(title(&mut first, &mut second).as_deref(), Ok("Untitled"), "the newest");
    assist::activated(&mut first.ed);
    assert_eq!(title(&mut first, &mut second).as_deref(), Ok("Gabled Cottage"), "used last");

    // The choice covers every window, also one in the background.
    assist::allow(&mut first.ed, false).expect("a setting");
    let refused = title(&mut first, &mut second).unwrap_err();
    assert!(refused.contains("turned off"), "{refused}");
    second.steps(2);
    assert!(title(&mut first, &mut second).unwrap_err().contains("Let agents connect"));
    assist::allow(&mut first.ed, true).expect("a setting");
    // The other window only heard of the choice. It must not write the old one again.
    second.ed.settings.write().expect("a file");
    assert!(shared().flag("agents", true));
    assert_eq!(title(&mut first, &mut second).as_deref(), Ok("Gabled Cottage"));
}

#[test]
fn the_agent_dialog_explains_itself_and_opens_plans() {
    let place = tempfile::tempdir().expect("a folder");
    let mut robot = cottage();
    assist::share(&mut robot.ed, place.path());
    robot.run_command("localAgent");
    robot.steps(3);
    assert_eq!(robot.ed.dialogs.top(), Some("assistLocal"));
    assert!(assist::allowed(&robot.ed), "on from the start");
    for (button, answer, text) in [
        (
            "assistLocalClaude",
            "to add strata_editor to Claude Code. New sessions can use it.",
            strata_assist::live::claude_setup(),
        ),
        (
            "assistLocalCodex",
            "to add strata_editor to your Codex settings.",
            strata_assist::live::codex_setup(),
        ),
        (
            "assistLocalMcp",
            "MCP configuration copied. Add it to your agent's settings.",
            serde_json::to_string_pretty(&strata_assist::live::mcp_config()).unwrap(),
        ),
    ] {
        robot.click(button);
        robot.steps(2);
        assert!(says(&robot, "assistLocalStatus").ends_with(answer), "{button}");
        assert_eq!(robot.copied, text);
    }
    picture(&mut robot, "assist-agents");
    robot.click("assistLocalAllow");
    robot.steps(2);
    assert!(!assist::allowed(&robot.ed));
    assert!(ask(&mut robot, place.path(), "inspect_project", json!({})).is_err(), "nobody gets in");
    robot.click("assistLocalAllow");
    robot.steps(2);
    assert!(ask(&mut robot, place.path(), "inspect_project", json!({})).is_ok(), "at once");
    robot.answer_file(Some(example("Oak Roof.plan.json")));
    robot.click("assistLocalFile");
    robot.wait();
    assert_eq!(robot.asked_files()[0].1, "Review local plan");
    assert!(!robot.ed.dialogs.has("assistLocal"), "one dialog at a time");
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"));
    robot.click("assistCopyPlan");
    robot.steps(2);
    assert!(serde_json::from_str::<Value>(&robot.copied).unwrap()["steps"].is_array());
}

#[test]
fn a_command_is_compared_refined_and_applied() {
    let mut robot = cottage();
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    assert_eq!(says(&robot, "assistScope"), "Roof profile   ·   7 × 4 × 1");
    robot.click("assistExample0");
    robot.steps(2);
    picture(&mut robot, "assist-panel");
    robot.key("Ctrl+Enter");
    robot.wait();
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"));
    let request = "Make the whole roof lighter. Keep the ridge and pitch.";
    assert_eq!(says(&robot, "assistQuestion"), request);
    assert_eq!(says(&robot, "assistApply"), "Apply 54 block changes");
    assert_eq!(says(&robot, "assistImpact"), "0 added   ·   54 replaced   ·   0 removed");
    assert!(robot.find("assistOption1").is_some(), "two options side by side");
    picture(&mut robot, "assist-review");
    robot.click("assistChanges");
    robot.wait();
    picture(&mut robot, "assist-review-changes");
    robot.click("assistBefore");
    robot.wait();
    picture(&mut robot, "assist-review-before");
    robot.click("assistLinked");
    robot.wait();
    assert_eq!(says(&robot, "assistApply"), "Apply 6 block changes");
    robot.click("assistOption1");
    robot.wait();
    robot.fill("assistFollowup", "Use oak instead");
    robot.key("Enter");
    robot.wait();
    assert_eq!(says(&robot, "assistQuestion"), "Use oak instead");
    assert_eq!(says(&robot, "assistApply"), "Apply 54 block changes");
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"), "Enter in the field only refines");
    robot.click("assistRefine");
    robot.steps(2);
    assert_eq!(says(&robot, "assistImpact"), "Enter a refinement first.");
    robot.key("Escape");
    robot.steps(2);
    assert!(!robot.ed.dialogs.any() && robot.ed.world.history.is_empty(), "discarded");

    preview(&mut robot, request);
    robot.click("assistApply");
    robot.wait();
    assert_eq!(robot.ed.world.history.len(), 1);
    assert_eq!(count(&robot.ed.world, "oak_stairs"), 54);
    assert_eq!(says(&robot, "assistStatus"), "Applied in one edit. Use Ctrl+Z in the viewport to undo.");
    assert!(robot.ed.world.history[0].name.starts_with("Assist · "));
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert_eq!(count(&robot.ed.world, "spruce_stairs"), 54);
}

#[test]
fn requests_that_lead_nowhere_say_why() {
    let mut robot = cottage();
    preview(&mut robot, "  ");
    assert_eq!(says(&robot, "assistStatus"), "Describe an edit or choose an example.");
    preview(&mut robot, r#"{"steps": 7}"#);
    assert!(!robot.ed.dialogs.any());
    let status = says(&robot, "assistStatus");
    assert!(!status.is_empty(), "{status}");
    robot.fill("assistPrompt", "Check the build");
    robot.ed.world.begin("in flight");
    robot.click("assistRun");
    robot.wait();
    assert_eq!(says(&robot, "assistStatus"), "Finish the current edit first.");
    robot.ed.world.cancel();

    // A plan that cannot be applied stays open, so that it can be corrected.
    preview(&mut robot, r#"{"title": "Gate", "steps": [{"op": "replace", "from": "stone", "to": "tnt"}]}"#);
    assert_eq!(says(&robot, "assistQuestion"), "Local plan · Gate");
    assert_eq!(says(&robot, "assistImpact"), "This option needs a revision");
    assert!(says(&robot, "assistFindings").starts_with("Step 1 (replace): "));
    assert!(!robot.enabled("assistApply") && !robot.enabled("assistCopyPlan"));
    let shown = robot.ed.second.as_ref().expect("the project as it is");
    assert_eq!(shown.world.count, robot.ed.world.count);
    picture(&mut robot, "assist-review-problem");
    robot.click("assistEdit");
    robot.steps(3);
    robot.fill("assistSteps", "nothing");
    robot.click("Recalculate");
    robot.wait();
    assert_ne!(
        says(&robot, "assistStepsMessage"),
        "Previewing rechecks the entire plan against the original project."
    );
    picture(&mut robot, "assist-steps");
    let long = format!("{{\"steps\": [], \"title\": \"{}\"}}", "x".repeat(65_536));
    robot.fill("assistSteps", &long);
    robot.click("Recalculate");
    robot.wait();
    assert_eq!(says(&robot, "assistStepsMessage"), "Use a plan under 64 KiB.");
    let good = json!({"title": "Oak", "steps": [step()]}).to_string();
    robot.fill("assistSteps", &good);
    robot.click("Recalculate");
    robot.wait();
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"));
    assert_eq!(says(&robot, "assistApply"), "Apply 54 block changes");
}

#[test]
fn a_single_detail_keeps_to_its_exceptions() {
    let mut robot = cottage();
    let parts = Arc::make_mut(&mut robot.ed.world.parts);
    let local = Pos::new(4, 7, 0) - parts[0].source.lo;
    parts[0].copies[0].overrides.push(Area::at(local));
    let plan = json!({"steps": [{
        "op": "draw", "part": "Roof profile", "linked": true, "overwrite": true,
        "block": "birch_stairs[facing=west]", "points": [[4, 7, 0]],
    }]});
    preview(&mut robot, &plan.to_string());
    assert_eq!(says(&robot, "assistApply"), "Apply 8 block changes");
    assert!(says(&robot, "assistFindings").contains("exception"));
    robot.click("assistLinked");
    robot.wait();
    assert_eq!(says(&robot, "assistApply"), "Apply 1 block change");
    assert!(!says(&robot, "assistFindings").contains("exception"));
    robot.click("assistLinked");
    robot.wait();
    robot.click("assistApply");
    robot.wait();
    assert_eq!(count(&robot.ed.world, "birch_stairs"), 8);
    assert_eq!(robot.ed.world.get(Pos::new(4, 7, 1)).short(), "spruce_stairs");
}

#[test]
fn a_saved_preview_is_checked_from_scratch() {
    let mut robot = blank();
    let saved = json!({
        "plan": {"title": "Trial beam", "steps": [
            {"op": "draw", "name": "Beam", "block": "oak_log[axis=x]", "area": [[-3, 5, 0], [3, 5, 0]]},
            {"op": "copy", "part": "Beam", "offset": [0, 0, 2], "linked": true, "count": 3},
        ]},
        "report": {"added": 1234},
        "review_token": "untrusted",
    });
    preview(&mut robot, &saved.to_string());
    assert_eq!(says(&robot, "assistApply"), "Apply 28 block changes");
    robot.click("assistApply");
    robot.wait();
    let w = &robot.ed.world;
    assert_eq!((w.count, w.history.len(), w.parts.len()), (28, 1, 1));
    assert_eq!(compare_copies(w, &w.parts[0], true).expect("copies").total(), 0);
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert!(robot.ed.world.count == 0 && robot.ed.world.parts.is_empty());
}

#[test]
fn a_plan_file_is_reviewed_over_unsaved_work() {
    let mut robot = blank();
    robot.ed.settings.set("assist/provider", "codex");
    robot.ed.apply("Unsaved work", |w| w.put(Pos::new(-6, 63, 0), block("minecraft:stone")));
    robot.ed.open_path(example("Lantern Walk.plan.json"), false);
    robot.wait();
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"));
    assert_eq!(says(&robot, "assistQuestion"), "Local plan · Lantern Walk");
    assert_eq!(says(&robot, "assistApply"), "Apply 723 block changes");
    picture(&mut robot, "assist-review-plan");
    robot.click("assistStage");
    robot.steps(2);
    let stages = robot.names().iter().filter(|n| n.starts_with("Through step ")).count();
    assert_eq!(stages, 9);
    picture(&mut robot, "assist-review-stages");
    robot.key("Escape");
    robot.steps(2);
    assert!(robot.ed.dialogs.any(), "Esc closed only the list");
    robot.click("assistApply");
    robot.wait();
    assert_eq!((robot.ed.world.count, robot.ed.world.history.len()), (724, 2));
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert_eq!((robot.ed.world.count, robot.ed.world.parts.len()), (1, 0));
    assert_eq!(robot.ed.settings.text("assist/provider"), Some("codex"));

    assist::review_file(&mut robot.ed, example("missing.plan.json"));
    robot.wait();
    assert_eq!(says(&robot, "assistStatus"), "Choose a readable JSON plan of up to one MiB.");
    robot.ed.world.begin("in flight");
    assist::review_file(&mut robot.ed, example("Oak Roof.plan.json"));
    let refusal = "Finish the current edit or Play session before reviewing a plan.";
    assert_eq!(robot.ed.toast_text(), Some(refusal));
    robot.ed.world.cancel();
}

#[test]
fn a_furnished_plan_changes_only_what_it_names() {
    let mut robot = robot();
    robot.ed.load(project("Furnished Shop.strata"), None).expect("a project");
    let before = robot.ed.world.snapshot();
    let plan = std::fs::read_to_string(example("East Counter.plan.json")).expect("a plan");
    preview(&mut robot, &plan);
    let findings = says(&robot, "assistFindings");
    for text in ["East gate", "West gate", "12 → 24", "slot 8"] {
        assert!(findings.contains(text), "{text} in {findings}");
    }
    assert_eq!(says(&robot, "assistImpact"), "Detail changes in 2 blocks");
    assert_eq!(says(&robot, "assistApply"), "Apply detail changes");
    picture(&mut robot, "assist-review-details");
    let site = robot.ed.tools.survey().expect("a survey").clone();
    let second = robot.ed.second.as_ref().expect("a preview");
    let scene = Scene { world: &second.world, site: Some(&site), boxes: &no_boxes };
    let origin = second.camera.settled(&second.planes).eye;
    let dir = (Pos::new(13, 62, 5).as_dvec3() + 0.5 - origin).normalize();
    let seen = scene.trace(&Ray { origin, dir }, 50.0, scene.bounds(), i32::MAX);
    assert_eq!(seen.map(|hit| hit.cell), Some(Pos::new(13, 62, 5)), "the chest, and no roof before it");
    robot.click("assistApply");
    robot.wait();
    let w = &robot.ed.world;
    assert_eq!((w.history.len(), w.count), (1, before.count));
    assert_eq!(w.tile(Pos::new(4, 62, 5)), before.tile(Pos::new(4, 62, 5)));
    assert_eq!(w.entities, before.entities);
}

#[test]
fn half_a_plan_now_and_the_rest_later() {
    let mut robot = blank();
    preview(&mut robot, "Build a Nordic house with a garden");
    pick(&mut robot, "assistStage", "Through step 1");
    assert!(robot.find("assistKeep").is_some());
    picture(&mut robot, "assist-review-half");
    robot.click("assistApply");
    robot.wait();
    let garden = |w: &World| w.parts.iter().any(|p| p.name.contains("Garden"));
    assert!(robot.ed.world.count > 0 && !garden(&robot.ed.world));
    assert!(robot.ed.world.extensions.contains_key("AssistCommission"));

    // A second plan asks before it takes the place of the first.
    let post = |x: i32| json!({"op": "draw", "block": "stone", "area": [[x, 0, 0], [x, 4, 0]]});
    preview(&mut robot, &json!({"title": "Posts", "steps": [post(60), post(64)]}).to_string());
    pick(&mut robot, "assistStage", "Through step 1");
    robot.click("assistApply");
    robot.steps(3);
    assert_eq!(robot.ed.dialogs.top(), Some("assistLater"));
    picture(&mut robot, "assist-review-later");
    robot.key("Enter");
    robot.steps(3);
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"), "Cancel is the usual answer");
    robot.click("assistKeep");
    robot.steps(2);
    robot.click("assistApply");
    robot.wait();
    assert!(!robot.ed.dialogs.any() && robot.ed.world.history.len() == 2, "nothing left to ask");
    assert_eq!(count(&robot.ed.world, "stone") % 5, 0);

    // The rest survives saving and opening.
    let bytes = project_bytes(&robot.ed.world).expect("a file");
    robot.ed.load(load_project(&bytes).expect("a project"), None).expect("a project");
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    picture(&mut robot, "assist-panel-continue");
    robot.click("assistResume");
    robot.wait();
    assert_eq!(says(&robot, "assistQuestion"), "Review remaining steps against the current project.");
    robot.click("assistApply");
    robot.wait();
    assert!(garden(&robot.ed.world) && !robot.ed.world.extensions.contains_key("AssistCommission"));
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert!(robot.ed.world.extensions.contains_key("AssistCommission"), "undo brings the steps back");
    robot.ed.world.extensions_mut().insert("AssistCommission".into(), Tag::Bytes(vec![]));
    robot.steps(2);
    robot.click("assistResume");
    robot.steps(2);
    assert_eq!(says(&robot, "assistStatus"), "Invalid saved commission.");
}

#[test]
fn castles_side_by_side() {
    let mut robot = blank();
    robot.run_command("openAssist");
    robot.steps(2);
    assert_eq!(says(&robot, "assistScope"), "Blank site · structures start at 0, 0, 0");
    picture(&mut robot, "assist-panel-empty");
    robot.click("assistExample0");
    robot.steps(2);
    robot.click("assistRun");
    robot.wait();
    assert!(robot.find("assistOption2").is_some() && robot.find("assistAlternatives").is_none());
    picture(&mut robot, "assist-castles");
    let first = says(&robot, "assistApply");
    robot.click("assistOption2");
    robot.wait();
    assert_ne!(says(&robot, "assistApply"), first);
    robot.click("assistOption0");
    robot.wait();
    robot.click("assistApply");
    robot.wait();
    assert_eq!(robot.ed.world.count, 3903);
    assert!((robot.ed.tools.camera.yaw + 2.62).abs() < 1e-9, "seen from its front");
    picture(&mut robot, "assist-castle");
}

#[test]
fn a_route_is_shown_and_changes_nothing() {
    let mut robot = robot();
    robot.ed.load(project("Briarwind Mill.strata"), None).expect("a project");
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    robot.click("assistExample2");
    robot.steps(2);
    robot.key("Ctrl+Enter");
    robot.wait();
    assert_eq!(says(&robot, "assistImpact"), "Inspection only · project unchanged");
    assert_eq!(says(&robot, "assistApply"), "Show route in editor");
    assert!(!robot.enabled("assistBefore") && !robot.enabled("assistChanges"));
    picture(&mut robot, "assist-review-route");
    robot.click("assistApply");
    robot.wait();
    assert!(robot.ed.marks.contains_key("route") && robot.ed.world.history.is_empty());
    picture(&mut robot, "assist-route");
}

#[test]
fn project_notes_are_one_undo_step() {
    let mut robot = cottage();
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    robot.click("assistMemory");
    robot.steps(3);
    robot.fill("assistStyle", "Nordic");
    robot.fill("assistPalette", "oak_planks, stone_bricks");
    robot.fill("assistBrief", "A calm house by the water.");
    robot.fill("assistDecisions", "Keep the west courtyard open.");
    robot.fill("assistPrices", "spruce_stairs=-3");
    robot.click("Save");
    robot.steps(2);
    let wrong = "Use item=price, with a price between 0 and 1,000,000.";
    assert_eq!(says(&robot, "assistNotesMessage"), wrong);
    picture(&mut robot, "assist-notes");
    robot.fill("assistPrices", "spruce_stairs=3\nminecraft:stone=0.5");
    robot.click("Save");
    robot.steps(3);
    assert!(!robot.ed.dialogs.any());
    assert_eq!(notes::notes(&robot.ed.world)["brief"], "A calm house by the water.");
    assert_eq!(notes::prices(&robot.ed.world)["minecraft:spruce_stairs"], 3.0);
    assert_eq!(robot.ed.world.history.back().expect("an edit").name, "Assist project notes");
    robot.click("assistMemory");
    robot.steps(3);
    robot.fill("assistPrices", "x");
    robot.key("Backspace");
    robot.click("Save");
    robot.steps(3);
    assert!(notes::prices(&robot.ed.world).is_empty());
    robot.key("Ctrl+Z");
    robot.key("Ctrl+Z");
    robot.steps(2);
    assert!(notes::notes(&robot.ed.world)["style"].is_empty());
}

#[test]
fn a_picture_lends_its_materials() {
    let place = tempfile::tempdir().expect("a folder");
    let mut robot = cottage();
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    let broken = place.path().join("broken.png");
    std::fs::write(&broken, b"not a picture").expect("a file");
    robot.answer_file(Some(broken));
    robot.click("assistImage");
    robot.wait();
    assert_eq!(robot.asked_files()[0].1, "Choose a design reference");
    assert_eq!(says(&robot, "assistStatus"), "The reference image could not be opened.");
    robot.answer_file(Some(example("Assist Castle.png")));
    robot.click("assistImage");
    robot.wait();
    assert!(says(&robot, "assistReference").starts_with("Reference · "));
    assert!(robot.find("assistStatus").is_none(), "the problem is solved");
    picture(&mut robot, "assist-panel-reference");
    robot.click("assistRemove");
    robot.steps(2);
    assert!(robot.find("assistReference").is_none());
}

/// Codex as the tests want it.
#[derive(Clone, Default)]
struct Fake {
    tell: Arc<Mutex<Option<Tell>>>,
    calls: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<Request>>>,
}
impl Fake {
    fn say(&self, robot: &mut Robot, notice: Notice) {
        (self.tell.lock().expect("a lock").as_ref().expect("a client"))(notice);
        robot.wait();
    }
    fn note(&self, call: &str) {
        self.calls.lock().expect("a lock").push(call.into());
    }
}
impl assist::Client for Fake {
    fn sign_in(&self) {
        self.note("sign in");
    }
    fn ask(&self, request: Request) {
        self.note("ask");
        self.asked.lock().expect("a lock").push(request);
    }
    fn cancel(&self) {
        self.note("cancel");
    }
    fn browser_failed(&self) {
        self.note("no browser");
    }
    fn sign_out(&self) {
        self.note("sign out");
    }
    fn details(&self) -> String {
        "builder@example.com   ·   Lab".into()
    }
    fn browse(&self, page: &str) -> bool {
        self.note(page);
        false
    }
}
#[test]
fn codex_gets_only_what_the_user_has_seen() {
    let mut robot = cottage();
    let codex = Fake::default();
    let fake = codex.clone();
    robot.ed.assist.use_codex(move |tell| {
        *fake.tell.lock().expect("a lock") = Some(tell);
        Box::new(fake.clone())
    });
    robot.ed.show_tab(Tab::Assist);
    robot.steps(2);
    pick(&mut robot, "assistProvider", "Codex");
    picture(&mut robot, "assist-codex");
    robot.click("assistRun");
    robot.steps(3);
    assert_eq!(robot.ed.dialogs.top(), Some("assistPending"));
    assert_eq!(says(&robot, "assistWaiting"), "Connecting to Codex…");
    codex.say(&mut robot, Notice::Status("Finish signing in with ChatGPT in your browser…".into()));
    picture(&mut robot, "assist-codex-waiting");
    codex.say(&mut robot, Notice::SignIn { url: "https://example.com/".into() });
    assert_eq!(*codex.calls.lock().unwrap(), ["sign in", "https://example.com/", "no browser"]);
    codex.say(&mut robot, Notice::Failed("ChatGPT sign-in timed out. Connect again.".into()));
    assert!(!robot.ed.dialogs.any());
    assert_eq!(says(&robot, "assistStatus"), "ChatGPT sign-in timed out. Connect again.");
    robot.click("assistRun");
    robot.steps(3);
    codex.say(&mut robot, Notice::Account { name: "ChatGPT Plus".into(), signed_in: true });
    assert_eq!(says(&robot, "assistConnected"), "ChatGPT Plus");

    robot.answer_file(Some(example("Assist Castle.png")));
    robot.click("assistImage");
    robot.wait();
    preview(&mut robot, "Make the roof warmer");
    assert_eq!(robot.ed.dialogs.top(), Some("assistShare"));
    assert_eq!(says(&robot, "assistIdentity"), "builder@example.com   ·   Lab");
    assert!(says(&robot, "assistPayload").contains("Selected part  ·  Roof profile"));
    picture(&mut robot, "assist-codex-share");
    robot.click("assistFullRequest");
    robot.steps(2);
    assert!(says(&robot, "assistPayload").contains("\"prompt\": \"Make the roof warmer\""));
    picture(&mut robot, "assist-codex-share-full");
    robot.key("Enter");
    robot.steps(3);
    assert!(!robot.ed.dialogs.any() && codex.asked.lock().unwrap().is_empty(), "Cancel is the usual answer");
    robot.key("Ctrl+K");
    robot.key("Ctrl+Enter");
    robot.wait();
    robot.click("assistToolConsent");
    robot.click("Send to Codex");
    robot.steps(3);
    assert_eq!(says(&robot, "assistWaiting"), "Waiting for Codex…");
    {
        let asked = codex.asked.lock().unwrap();
        assert!(asked[0].tools && asked[0].image.is_some() && !asked[0].palette.is_empty());
    }

    // What was cancelled is not shown later.
    robot.click("assistCancel");
    robot.steps(3);
    assert_eq!(says(&robot, "assistStatus"), "Codex request cancelled.");
    robot.click("assistRun");
    robot.wait();
    robot.click("Send to Codex");
    robot.steps(3);
    codex.say(&mut robot, Notice::Failed("Codex request cancelled.".into()));
    assert_eq!(robot.ed.dialogs.top(), Some("assistPending"), "that was the one before");
    assert!(!codex.asked.lock().unwrap()[1].tools, "allowed for one request only");
    let plan = Plan { title: Some("Warm roof".into()), steps: vec![step()] };
    codex.say(&mut robot, Notice::Plans(vec![plan.clone()]));
    assert_eq!(says(&robot, "assistQuestion"), "Make the roof warmer");
    assert_eq!(says(&robot, "assistApply"), "Apply 54 block changes");
    picture(&mut robot, "assist-codex-review");

    robot.click("assistAngles");
    robot.fill("assistFollowup", "Even warmer");
    robot.click("assistRefine");
    robot.wait();
    assert_eq!(robot.ed.dialogs.top(), Some("assistShare"));
    robot.click("Send to Codex");
    robot.steps(3);
    {
        let asked = codex.asked.lock().unwrap();
        let wish = asked.last().expect("a request");
        assert_eq!((wish.prompt.as_str(), wish.current.as_ref()), ("Even warmer", Some(&plan)));
        assert!(wish.image_about.is_some() && wish.report.as_ref().is_some_and(|r| r["replaced"] == 54));
        let pair = strata_assets::decode(wish.image.as_ref().expect("two views")).expect("a picture");
        assert_eq!((pair.width, pair.height), (1024, 390));
    }
    codex.say(&mut robot, Notice::Failed("Codex has reached a usage limit.".into()));
    assert_eq!(robot.ed.dialogs.top(), Some("assistReview"), "the proposal is still there");
    assert_eq!(says(&robot, "assistImpact"), "Codex has reached a usage limit.");
    robot.click("assistDiscard");
    robot.steps(3);
    robot.click("assistDisconnect");
    robot.steps(2);
    assert!(robot.find("assistConnected").is_none());
    assert_eq!(codex.calls.lock().unwrap().last().map(String::as_str), Some("sign out"));
}

#[test]
fn every_project_has_its_own_examples() {
    let mut robot = robot();
    let third = |name: &str, robot: &mut Robot| {
        robot.ed.load(project(name), None).expect("a project");
        robot.ed.show_tab(Tab::Assist);
        robot.steps(2);
        robot.click("assistExample1");
        robot.steps(2);
        robot.key("Ctrl+Enter");
        robot.wait();
        assert_eq!(robot.ed.dialogs.top(), Some("assistReview"), "{name}");
        let action = says(robot, "assistApply");
        robot.key("Escape");
        robot.steps(3);
        action
    };
    assert!(third("Suncrest Viaduct.strata", &mut robot).starts_with("Apply "));
    assert!(third("Briarwind Mill.strata", &mut robot).starts_with("Apply "));
}
