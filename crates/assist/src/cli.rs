//! The text commands `strata --agent`, `strata --mcp` and `strata --help`.

mod export;
mod help;
mod receipt;

use crate::picture::from_base64;
use crate::session::{
    Fields, MAX_REQUEST, Session, input_schema, is_build_path, load_input, new_output, whole_numbers,
    write_new,
};
use crate::{engine, live, mcp, plan_file, read, schema};
use serde_json::{Map, Value, json};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use strata_assets::Assets;
use strata_core::{Error, Result, fail};

/// Runs a text command and returns the exit code. None when these arguments, without the
/// program name, ask for the window.
pub fn run(args: &[OsString]) -> Option<u8> {
    let (first, rest) = args.split_first()?;
    let result = match first.to_str()? {
        "--mcp" => return Some(mcp::run(rest)),
        "--agent" => agent(&texts(rest)),
        "--help" => help::help(&texts(rest)),
        _ => return None,
    };
    // Whoever reads the answer may be gone already. That is not worth a crash.
    Some(match result {
        Ok(answer) => {
            let _ = writeln!(std::io::stdout(), "{}", printable(answer));
            0
        }
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "{}", printable(json!({"error": e.0})));
            1
        }
    })
}
fn texts(args: &[OsString]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
}
/// One line of JSON. PowerShell decodes the output of a program with an old code page.
/// Escaped characters are the same JSON and survive that.
fn printable(value: Value) -> String {
    let text = whole_numbers(value).to_string();
    if !cfg!(windows) || text.is_ascii() {
        return text;
    }
    let escape = |unit| match char::from_u32(u32::from(unit)).filter(char::is_ascii) {
        Some(c) => c.to_string(),
        None => format!("\\u{unit:04x}"),
    };
    text.encode_utf16().map(escape).collect()
}

#[derive(Default)]
struct Options {
    editor: bool,
    png: Option<String>,
    approve: Option<String>,
    output: Option<String>,
    draft: Option<String>,
    checks: Option<String>,
}
impl Options {
    /// Options can stand anywhere. Everything else is left in order.
    fn read(args: &[String]) -> Result<(Self, Vec<String>)> {
        let (mut options, mut words) = (Self::default(), Vec::new());
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if !arg.starts_with("--") {
                words.push(arg.clone());
                continue;
            }
            let place = match arg.as_str() {
                "--editor" => {
                    options.editor = true;
                    continue;
                }
                "--png" => Some(&mut options.png),
                "--approve" => Some(&mut options.approve),
                "--output" => Some(&mut options.output),
                "--draft" => Some(&mut options.draft),
                "--checks" => Some(&mut options.checks),
                _ => None,
            };
            match (place, args.next()) {
                (Some(place @ None), Some(value)) if !value.is_empty() => *place = Some(value.clone()),
                _ => fail!("Invalid or missing option. Run strata --agent help."),
            }
        }
        Ok((options, words))
    }
}

fn agent(args: &[String]) -> Result<Value> {
    if let None | Some("help" | "--help") = args.first().map(String::as_str) {
        return help::help(args.get(1..).unwrap_or_default());
    }
    let (options, mut words) = Options::read(args)?;
    let input = words.first().map(PathBuf::from).filter(|path| is_build_path(path));
    if options.editor
        && (options.draft.is_some()
            || options.approve.is_some()
            || options.output.is_some()
            || input.is_some())
    {
        fail!("--editor cannot use a project path, --draft, --approve or --output.");
    }
    let input = input.as_deref();
    if input.is_some() {
        words.remove(0);
    }
    let mut args = None;
    if words.first().is_some_and(|word| word == "blocks") {
        args = Some(Fields::from_iter([("queries".to_owned(), json!(words[1..]))]));
        words = vec!["lookup_blocks".into()];
    }
    if words.len() > 2 {
        fail!("Run strata --agent help for usage.");
    }
    if let [word] = words.as_slice()
        && (word.starts_with('@') || word == "-" || word.trim().starts_with('{'))
    {
        words.insert(0, "preview_changes".into());
    }
    let name = words.first().map_or("inspect_project", String::as_str);
    let value = words.get(1).map_or("", String::as_str);
    match name {
        "export" => return export::run(input, value, &options),
        "help" => return help::help(&words[1..]),
        "diff" => return diff(input, words.get(1).map(Path::new), &options),
        _ => {}
    }
    let args = match args {
        Some(args) => args,
        None if name == "ask" => fields([("prompt", value.into())]),
        None => json_object(value)?,
    };
    let (tool, args) = as_tool(name, args, options.editor)?;
    call(input, &tool, args, &options)
}
/// Turns an operation, a request in words or a saved result into a tool and its arguments.
fn as_tool(name: &str, mut args: Fields, live: bool) -> Result<(String, Fields)> {
    if schema::OPERATIONS.contains(&name) {
        if args.contains_key("op") {
            fail!("The command already specifies the operation.");
        }
        return Ok(match name {
            "check" => ("check_build".into(), args),
            "route" => ("trace_route".into(), args),
            op => {
                args.insert("op".into(), op.into());
                ("preview_changes".into(), one_step(args))
            }
        });
    }
    Ok(match name {
        "ask" => ("preview_changes".into(), args),
        "preview_changes" => (name.into(), unwrap_plan(args)),
        // Their drafts would be gone with this command, so preview the step at once.
        "generate_structure" | "modify_component" if !live => {
            validate(name, &args)?;
            if name == "generate_structure" {
                args.insert("op".into(), "generate".into());
            }
            ("preview_changes".into(), one_step(args))
        }
        _ => (name.into(), args),
    })
}

fn call(input: Option<&Path>, tool: &str, mut args: Fields, options: &Options) -> Result<Value> {
    let (live, edits) = (options.editor, tool == "preview_changes");
    if let Some(checks) = &options.checks {
        if !edits || args.contains_key("queries") {
            fail!("Use --checks with a preview and one batch object containing only queries.");
        }
        args.append(&mut batch(checks)?);
    }
    if !live && (tool == "apply_proposal" || args.contains_key("proposal_id")) {
        fail!(
            "A file command runs once. Use --draft to inspect a plan or --approve and --output to save a \
             reviewed preview."
        );
    }
    let draws = options.png.is_some() || tool == "render_view";
    let assets = if draws && !live { Assets::open() } else { Assets::without_client() };
    let (mut session, digest) = Session::load(input, assets)?;
    if let Some(plan) = &options.draft {
        if ["describe_step", "lookup_blocks"].contains(&tool) {
            fail!("Use --draft with a project query or edit.");
        }
        let (id, steps) = prepare_draft(&mut session, plan)?;
        args.insert("proposal_id".into(), id.into());
        if edits && args.contains_key("steps") && !args.contains_key("keep_steps") {
            args.insert("keep_steps".into(), steps.into());
        }
    }
    let saves = options.approve.is_some();
    if saves != options.output.is_some() || (saves && (!edits || options.png.is_some())) {
        fail!("To save, repeat a preview with --approve REVIEW_TOKEN and --output new.strata. Omit --png.");
    }
    if saves {
        // Pictures never change the design, so approving takes the same arguments without
        // asking for a file for them.
        validate(tool, &args)?;
        args.remove("views");
        args.remove("compare");
    }
    let pictured = args.contains_key("views") || args.get("compare") == Some(&Value::Bool(true));
    let mut png = None;
    if tool == "render_view" && args.contains_key("pixels") {
        if options.png.is_some() {
            fail!("Omit --png to get block information at pixels.");
        }
    } else if let Some(path) = &options.png {
        if !edits && tool != "render_view" {
            fail!("Use --png with a preview or render_view.");
        }
        png = Some(new_output(Path::new(path), "png")?);
        if edits && !pictured {
            args.insert("views".into(), json!([2]));
        }
    } else if tool == "render_view" || pictured {
        fail!("Choose a new PNG path with --png new.png.");
    }

    let mut answer = if live {
        live::call(&live::folder(), tool, &args.into())?
    } else {
        session.call(tool, &args.into())?
    };
    if live {
        return take_picture(answer, png);
    }
    let inspected = answer["inspection"] == true;
    if let Some(draft) = session.draft.as_ref().filter(|_| edits && !inspected) {
        let token = receipt::of_draft(digest, &session.world, &draft.preview)?;
        if let (Some(approved), Some(output)) = (&options.approve, &options.output) {
            if *approved != token {
                fail!("Review token mismatch. Preview this input and plan again before saving.");
            }
            session.output = Some(new_output(Path::new(output), "strata")?);
            let id = draft.id.clone();
            let mut saved = session.call("apply_proposal", &json!({"proposal_id": id, "approve": true}))?;
            remove(&mut saved, &["proposal_id"]);
            return Ok(saved);
        }
        remove(&mut answer, &["proposal_id", "output_enabled"]);
        answer["review_token"] = token.into();
    } else if saves {
        fail!("An inspection has no edits to save.");
    }
    let mut answer = take_picture(answer, png)?;
    forget_session(&mut answer);
    Ok(answer)
}
/// A path that any shell takes as it is, also on Windows.
fn shown(path: &Path) -> Value {
    let path = path.to_string_lossy();
    if cfg!(windows) { path.replace('\\', "/").into() } else { path.into() }
}
/// Writes the picture of an answer to its file and names the file instead.
fn take_picture(mut answer: Value, png: Option<PathBuf>) -> Result<Value> {
    let Some(path) = png else { return Ok(answer) };
    let picture = answer.get("png_base64").and_then(Value::as_str).and_then(from_base64);
    let Some(bytes) = picture.filter(|bytes| !bytes.is_empty()) else { fail!("Missing preview image.") };
    remove(&mut answer, &["png_base64"]);
    write_new(&path, &bytes)?;
    answer["png"] = shown(&path);
    Ok(answer)
}
fn diff(input: Option<&Path>, after: Option<&Path>, options: &Options) -> Result<Value> {
    let Options { editor: false, png: None, approve: None, output: None, draft, checks: None } = options
    else {
        return Err(not_a_comparison());
    };
    let after = after.ok_or_else(not_a_comparison)?;
    let (mut session, _) = Session::load(input, Assets::without_client())?;
    if let Some(plan) = draft {
        prepare_draft(&mut session, plan)?;
    }
    let before = session.draft.as_ref().map_or(&session.world, |d| &d.preview.model);
    read::compare(before, &load_input(after)?.world)
}
fn not_a_comparison() -> Error {
    Error::new("Use strata --agent [input] [--draft @plan.json] diff saved.strata for file comparison.")
}

/// Previews a plan so that the command can go on from it. Returns its id and how many
/// steps it has.
fn prepare_draft(session: &mut Session, plan: &str) -> Result<(String, usize)> {
    let mut plan = unwrap_plan(json_object(plan)?);
    validate("preview_changes", &plan)?;
    ["views", "compare", "queries"].iter().for_each(|key| drop(plan.remove(*key)));
    plan.insert("sample_limit".into(), 0.into());
    session.call("preview_changes", &plan.into())?;
    match &session.draft {
        Some(draft) => Ok((draft.id.clone(), draft.preview.plan.steps.len())),
        None => fail!("Use an editable plan with --draft."),
    }
}
fn validate(name: &str, args: &Fields) -> Result {
    schema::validate(&args.clone().into(), input_schema(name, false).unwrap_or(&Value::Null), "")
}
/// The answer to a preview can stand in for its plan.
fn unwrap_plan(mut args: Fields) -> Fields {
    let answers = args.get("report").is_some_and(Value::is_object) && !args.contains_key("steps");
    match args.get_mut("plan") {
        Some(Value::Object(plan)) if answers => std::mem::take(plan),
        _ => args,
    }
}
fn one_step(step: Fields) -> Fields {
    fields([("steps", json!([step]))])
}
fn fields<const N: usize>(fields: [(&str, Value); N]) -> Fields {
    fields.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}
fn batch(value: &str) -> Result<Fields> {
    let batch = json_object(value)?;
    if batch.len() != 1 || !batch.contains_key("queries") {
        fail!("Use --checks with one batch object containing only queries.");
    }
    Ok(batch)
}
fn remove(answer: &mut Value, keys: &[&str]) {
    if let Some(fields) = answer.as_object_mut() {
        fields.retain(|key, _| !keys.contains(&key.as_str()));
    }
}
/// Drafts end with the command, so their state would only confuse.
fn forget_session(answer: &mut Value) {
    const STATE: [&str; 2] = ["pending_proposal_id", "reviewed"];
    remove(answer, &STATE);
    if let Some(results) = answer.get_mut("results").and_then(Value::as_array_mut) {
        results.iter_mut().for_each(|result| remove(result, &STATE));
    }
}

/// JSON from the argument itself, from `@file`, or from `-` for the standard input.
fn json_object(value: &str) -> Result<Fields> {
    if value.is_empty() {
        return Ok(Map::new());
    }
    let limited = |source: &mut dyn Read| {
        let mut bytes = Vec::new();
        source.take(MAX_REQUEST as u64 + 1).read_to_end(&mut bytes).map(|_| bytes)
    };
    let bytes = if value == "-" {
        limited(&mut std::io::stdin().lock()).map_err(|_| Error::new("Cannot read stdin."))?
    } else if let Some(path) = value.strip_prefix('@') {
        let file = Some(path).filter(|p| Path::new(p).is_file()).and_then(|p| std::fs::File::open(p).ok());
        let Some(mut file) = file else { fail!("Choose a readable JSON file.") };
        limited(&mut file).map_err(|e| Error(format!("Cannot read JSON input. {e}")))?
    } else {
        value.as_bytes().to_vec()
    };
    if bytes.len() > MAX_REQUEST {
        fail!("JSON exceeds one MiB.");
    }
    let bytes = engine::utf8(&bytes);
    match serde_json::from_slice(&bytes) {
        Ok(Value::Object(fields)) => Ok(fields),
        Ok(_) => fail!("Supply one JSON object. Use {{\"steps\":[...]}} for a multi-step plan."),
        Err(e) => {
            let (at, reason) = plan_file::json_error(&bytes, &e);
            // Windows PowerShell drops the double quotes inside an argument.
            let hint = if cfg!(windows) && value.len() > 2 && value.starts_with('{') && !value.contains('"') {
                ". Windows PowerShell removes double quotes from arguments. Write \\\" for each one, use \
                 @file, or pipe the JSON to -"
            } else {
                ""
            };
            fail!("Invalid JSON at byte {at}: {reason}{hint}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tool;

    fn agent(args: &[&str]) -> Result<Value> {
        super::agent(&args.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
    }
    fn refused(args: &[&str]) -> String {
        agent(args).unwrap_err().0
    }

    #[test]
    fn same_help_as_before() {
        let old: Value = serde_json::from_str(include_str!("../tests/data/help.json")).unwrap();
        let overview = agent(&[]).unwrap();
        assert_eq!(old["overview"], overview);
        assert!(overview.to_string().len() < 1400);
        assert_eq!(agent(&["--help"]).unwrap(), overview);
        assert_eq!(agent(&["help", "export"]).unwrap(), old["export"]);
        assert_eq!(agent(&["help", "diff"]).unwrap(), old["diff"]);
        assert_eq!(refused(&["help", "bogus"]), old["unknown"]);
        let short = old["short"].as_object().unwrap();
        let names: Vec<_> = std::iter::once("help").chain(short.keys().map(String::as_str)).collect();
        assert_eq!(agent(&names).unwrap(), old["short"]);
        for name in ["preview_changes", "check_build", "blocks"] {
            let wanted = if name == "blocks" { "lookup_blocks" } else { name };
            let info = tool(wanted, name == "preview_changes", false).unwrap();
            assert_eq!(&agent(&["help", name]).unwrap(), info);
            assert!(info.to_string().len() < 2000);
        }
        assert_eq!(agent(&["help", "generate"]).unwrap(), schema::step("generate").unwrap());
    }
    #[test]
    fn words_and_options() {
        let option = "Invalid or missing option. Run strata --agent help.";
        for args in [["--bad", "x"], ["--png", ""], ["check", "--png"], ["--editor=1", "check"]] {
            assert_eq!(refused(&args), option);
        }
        assert_eq!(refused(&["--png", "a.png", "check", "--png", "b.png"]), option);
        assert_eq!(refused(&["a", "b", "c"]), "Run strata --agent help for usage.");
        let live = "--editor cannot use a project path, --draft, --approve or --output.";
        assert_eq!(refused(&["Shop.Strata", "--editor"]), live);
        assert_eq!(refused(&["--editor", "check", "--draft", "@plan.json"]), live);
        let input = "Choose an existing .strata, .bp or .litematic input or omit it for a blank project.";
        assert_eq!(refused(&["missing.bp"]), input);
        let taken = "The command already specifies the operation.";
        assert_eq!(refused(&["draw", r#"{"op":"draw"}"#]), taken);
        let once = "A file command runs once. Use --draft to inspect a plan or --approve and --output to save \
                    a reviewed preview.";
        assert_eq!(refused(&["apply_proposal"]), once);
        assert_eq!(refused(&["check", r#"{"proposal_id":"a"}"#]), once);
        let checks = "Use --checks with a preview and one batch object containing only queries.";
        assert_eq!(refused(&["check", "--checks", r#"{"queries":[]}"#]), checks);
        let one = "Use --checks with one batch object containing only queries.";
        assert_eq!(refused(&["draw", "{}", "--checks", r#"{"queries":[],"title":"x"}"#]), one);
        let save =
            "To save, repeat a preview with --approve REVIEW_TOKEN and --output new.strata. Omit --png.";
        assert_eq!(refused(&["check", "--approve", "a", "--output", "b.strata"]), save);
        assert_eq!(refused(&["draw", "{}", "--output", "b.strata"]), save);
        assert_eq!(refused(&["render_view"]), "Choose a new PNG path with --png new.png.");
        let format = "Use export bp or export litematic with a file or --draft. See --agent help export.";
        assert_eq!(refused(&["export", "strata"]), format);
        assert_eq!(refused(&["export", "bp", "--editor"]), format);
        let compare =
            "Use strata --agent [input] [--draft @plan.json] diff saved.strata for file comparison.";
        assert_eq!(refused(&["diff"]), compare);
        assert_eq!(refused(&["diff", "a.strata", "--png", "b.png"]), compare);
    }
    #[test]
    fn json_from_anywhere() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("input.json");
        let from = format!("@{}", path.display());
        let wide: Vec<u8> = "\u{feff}{\"op\":\"é\"}".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(&path, wide).unwrap();
        assert_eq!(json_object(&from).unwrap()["op"], "é");
        std::fs::write(&path, vec![b'['; MAX_REQUEST + 1]).unwrap();
        assert_eq!(json_object(&from).unwrap_err().0, "JSON exceeds one MiB.");
        std::fs::write(&path, vec![b'['; MAX_REQUEST]).unwrap();
        assert!(json_object(&from).unwrap_err().0.starts_with("Invalid JSON at byte "), "nested too deep");
        assert_eq!(json_object("@missing.json").unwrap_err().0, "Choose a readable JSON file.");
        assert_eq!(json_object(&format!("@{}", folder.path().display())).unwrap_err().0.len(), 28);
        let list = "Supply one JSON object. Use {\"steps\":[...]} for a multi-step plan.";
        assert_eq!(json_object("[]").unwrap_err().0, list);
        assert_eq!(json_object("").unwrap(), Fields::new());
        let text = json_object("{\"a\":1,\n \"b\":x}").unwrap_err().0;
        assert_eq!(text, "Invalid JSON at byte 14: expected value");
        let hint = json_object("{summary:true}").unwrap_err().0.contains("PowerShell removes double quotes");
        assert_eq!(hint, cfg!(windows));
    }
    #[test]
    fn output_survives_old_code_pages() {
        let text = printable(json!({"a": "é·\u{1f3f0}", "b": 2.0, "c": [0.5]}));
        if cfg!(windows) {
            assert_eq!(text, r#"{"a":"\u00e9\u00b7\ud83c\udff0","b":2,"c":[0.5]}"#);
        } else {
            assert_eq!(text, "{\"a\":\"é·\u{1f3f0}\",\"b\":2,\"c\":[0.5]}");
        }
    }
    #[test]
    fn answers_become_plans() {
        let plan = json!({"steps": [{"op": "check"}]});
        let answer = json!({"plan": plan, "report": {"added": 99}, "review_token": "x"});
        let unwrap = |v: &Value| Value::Object(unwrap_plan(v.as_object().unwrap().clone()));
        assert_eq!(unwrap(&answer), plan);
        assert_eq!(unwrap(&plan), plan);
        let both = json!({"plan": plan, "report": {}, "steps": []});
        assert_eq!(unwrap(&both), both);
    }
    #[test]
    fn drafts_and_receipts() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        let (input, plan) = (at("Hytte \u{e6}\u{f8}\u{e5}.strata"), at("plan.json"));
        std::fs::write(&input, include_bytes!("../tests/data/cottage.strata")).unwrap();
        let steps = r#"{"steps": [{"op": "replace", "part": "Roof profile", "from": "spruce_stairs",
            "to": "oak_stairs", "linked": true}]}"#;
        let preview = agent(&[&input, steps]).unwrap();
        let token = preview["review_token"].as_str().unwrap();
        assert!(token.len() == 32 && token.bytes().all(|c| c.is_ascii_hexdigit()), "{token}");
        assert!(preview.get("proposal_id").is_none() && preview.get("output_enabled").is_none());
        // The whole answer works as the plan, and other questions about it change nothing.
        std::fs::write(&plan, preview.to_string()).unwrap();
        let from = format!("@{plan}");
        let checks = r#"{"queries": [{"tool": "check_build", "expect": {"issues": 0}}]}"#;
        let again = agent(&[&input, &from, "--checks", checks]).unwrap();
        assert_eq!((&again["review_token"], &again["results"][0]["verified"]), (&token.into(), &true.into()));
        let seen = agent(&[&input, "--draft", &from, "inspect_project"]).unwrap();
        assert_eq!(seen["materials"]["minecraft:oak_stairs"], 54);
        assert!(seen.get("pending_proposal_id").is_none() && seen.get("reviewed").is_none());
        let more = r#"{"block": "glass", "points": [[-1, 0, 0]]}"#;
        let more = agent(&[&input, "--draft", &from, "draw", more]).unwrap();
        assert_eq!(more["plan"]["steps"].as_array().unwrap().len(), 2);
        assert_ne!(more["review_token"], *token);

        let copy = at("copy.strata");
        let save =
            |token: &str, output: &str| agent(&[&input, &from, "--approve", token, "--output", output]);
        let text = save("0123", &copy).unwrap_err().0;
        assert_eq!(text, "Review token mismatch. Preview this input and plan again before saving.");
        assert!(save(token, &input).is_err() && save(token, &at("copy.bp")).is_err());
        let saved = save(token, &copy).unwrap();
        assert_eq!((&saved["saved"], saved.get("proposal_id")), (&true.into(), None));
        assert!(save(token, &copy).is_err(), "never replaced");
        assert_eq!(agent(&[&input, "--draft", &from, "diff", &copy]).unwrap()["same_design"], true);
        let diff = agent(&[&input, "diff", &copy]).unwrap();
        assert_eq!((&diff["same_design"], &diff["replaced"]), (&false.into(), &54.into()));
        // The same plan on another input needs another review.
        let text =
            agent(&[&copy, more_steps(), "--approve", token, "--output", &at("b.strata")]).unwrap_err().0;
        assert!(text.starts_with("Review token mismatch."), "{text}");
        assert_eq!(folder.path().read_dir().unwrap().count(), 3);
    }
    fn more_steps() -> &'static str {
        r#"{"steps": [{"op": "draw", "block": "glass", "points": [[-1, 0, 0]]}]}"#
    }
    #[test]
    fn receipts_ignore_new_identifiers() {
        let castle = ["generate", r#"{"kind": "castle", "seed": 853}"#];
        let first = agent(&castle).unwrap();
        for _ in 0..3 {
            assert_eq!(agent(&castle).unwrap()["review_token"], first["review_token"]);
        }
        assert!(first["report"]["added"].as_u64().unwrap() > 1000);
        let other = agent(&["generate", r#"{"kind": "castle", "seed": 854}"#]).unwrap();
        assert_ne!(other["review_token"], first["review_token"]);
    }
    #[test]
    fn exports_are_checked_first() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        assert!(agent(&["export", "bp"]).unwrap_err().0.starts_with("Nothing to export."));
        for format in ["bp", "litematic"] {
            let seen = agent(&["--draft", more_steps(), "export", format]).unwrap();
            let export = &seen["export"];
            assert_eq!((&export["blocks"], &export["roundtrip_verified"]), (&1.into(), &true.into()));
            assert_eq!(seen["report"]["added"], 1);
            let (token, output) = (seen["review_token"].as_str().unwrap(), at(&format!("a.{format}")));
            let save = |token, output: &str| {
                agent(&["--draft", more_steps(), "export", format, "--approve", token, "--output", output])
            };
            assert!(save("x", &output).unwrap_err().0.starts_with("Review token mismatch."));
            assert!(save(token, &at("a.strata")).is_err());
            assert_eq!(save(token, &output).unwrap()["file"], format!("a.{format}"));
            assert!(save(token, &output).is_err(), "never replaced");
            assert_eq!(load_input(Path::new(&output)).unwrap().world.count, 1);
        }
        assert_eq!(folder.path().read_dir().unwrap().count(), 2);
    }
}
