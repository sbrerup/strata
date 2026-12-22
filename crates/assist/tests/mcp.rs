//! The MCP server on its own, with the answers of the old program.

use serde_json::{Value, json};
use std::path::Path;
use strata_assist::mcp::{self, Options};

const ROOM: usize = 1024 * 1024;

fn options(args: &[&str]) -> Result<Options, String> {
    mcp::options(&args.iter().map(Into::into).collect::<Vec<_>>()).map_err(|e| e.0)
}
/// What the server says to an input. No window is open.
fn say(args: &[&str], input: &[u8]) -> Vec<String> {
    let (nowhere, mut out) = (tempfile::tempdir().unwrap(), Vec::new());
    mcp::serve_in(nowhere.path().to_owned(), options(args).unwrap(), input, &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.is_empty() || text.ends_with('\n'));
    text.lines().map(Into::into).collect()
}
fn answers(args: &[&str], requests: &[Value]) -> Vec<Value> {
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    say(args, input.as_bytes()).iter().map(|l| serde_json::from_str(l).unwrap()).collect()
}
fn modern(id: Value, method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}
fn call(tool: &str, args: Value) -> Value {
    modern(json!(1), "tools/call", json!({"name": tool, "arguments": args}))
}

#[test]
fn every_message_rule() {
    let old: Value = serde_json::from_str(include_str!("data/protocol.json")).unwrap();
    let lists: Value = serde_json::from_str(include_str!("data/tools.json")).unwrap();
    let lines = |key: &str| old[key].as_array().unwrap().iter().map(|l| l.as_str().unwrap());
    // The last line has no end, so nobody answers it.
    let input = lines("requests").collect::<Vec<_>>().join("\n")
        + "\n"
        + r#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#;
    for (key, args, tools) in [
        ("full", vec![], "full"),
        ("compact", vec!["--compact"], "compact"),
        ("editor", vec!["--editor"], "live"),
    ] {
        let ours = say(&args, input.as_bytes());
        assert_eq!(ours.len(), lines(key).count());
        for (i, (ours, old)) in ours.into_iter().zip(lines(key)).enumerate() {
            let mut answer: Value = serde_json::from_str(&ours).unwrap();
            if answer["result"].get("tools").is_none() {
                assert_eq!(ours, old, "{key}, answer {i}");
                continue;
            }
            assert_eq!(answer["result"]["tools"], lists[tools], "{key}, answer {i}");
            answer["result"]["tools"] = "…".into();
            assert_eq!(answer, serde_json::from_str::<Value>(old).unwrap());
        }
    }
}

#[test]
fn long_lines() {
    let ping = |id: i32, pad: usize| {
        let start = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping","params":{{"a":""#);
        let pad = "y".repeat(pad.saturating_sub(start.len() + 3));
        format!("{start}{pad}\"}}}}")
    };
    let long = r#"{"error":{"code":-32600,"message":"Request exceeds one MiB"},"id":null,"jsonrpc":"2.0"}"#;
    let hello = r#"{"jsonrpc":"2.0","id":0,"method":"ping"}"#;
    let input = [hello.into(), ping(1, ROOM), ping(2, ROOM + 1), "x".repeat(5 * ROOM), ping(3, 0)].join("\n");
    let pong = |id: i32| format!(r#"{{"id":{id},"jsonrpc":"2.0","result":{{}}}}"#);
    let all = [pong(0), pong(1), long.to_owned(), long.to_owned(), pong(3)];
    assert_eq!(say(&[], (input.clone() + "\n").as_bytes()), all);
    assert_eq!(say(&[], input.as_bytes()), all[..4], "the last line has no end");
    // The refusal does not wait for the end of the line.
    assert_eq!(say(&[], "x".repeat(ROOM + 1).as_bytes()).len(), 1);
    assert_eq!(say(&[], b""), Vec::<String>::new());
    let broken = say(&[], b"\xff\xfe\n{\"jsonrpc\":\"2.0\",\"id\":\"\xc3\x28\",\"method\":\"ping\"}\n");
    assert!(broken.iter().all(|l| l.contains("Parse error")) && broken.len() == 2, "{broken:?}");
}

#[test]
fn a_project_from_start_to_end() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("new.strata");
    let args = [concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/Gabled Cottage.strata"), "--output"];
    let args = [args[0], args[1], output.to_str().unwrap()];
    let step = json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true, "part": "Roof profile"});
    let looked = answers(
        &args,
        &[
            call("inspect_project", json!({"summary": true})),
            call("preview_changes", json!({"steps": [step], "views": [2]})),
            call("preview_changes", json!({"steps": [{"op": "replace"}]})),
            call("shell", json!({})),
        ],
    );
    let result = |i: usize| &looked[i]["result"];
    assert_eq!(result(0)["structuredContent"]["blocks"], 273);
    let text = result(0)["content"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), result(0)["structuredContent"]);
    let (image, drawn) = (&result(1)["content"][1], &result(1)["structuredContent"]);
    assert_eq!((&image["type"], &image["mimeType"]), (&json!("image"), &json!("image/png")));
    assert!(image["data"].as_str().unwrap().starts_with("iVBORw0KGgo"));
    assert!(drawn["proposal_id"].is_string() && drawn.get("png_base64").is_none());
    assert_eq!((&result(1)["isError"], &result(1)["resultType"]), (&json!(false), &json!("complete")));
    assert_eq!(result(2)["isError"], true, "a refusal is for the model to read");
    assert!(result(2).get("structuredContent").is_none());
    assert_eq!(looked[3]["error"], json!({"code": -32602, "message": "Unknown tool"}));
    assert!(!output.exists());

    assert!(options(&args).is_ok_and(|o| !o.editor && !o.compact));
    std::fs::write(&output, "").unwrap();
    let mut out = Vec::new();
    let error = mcp::serve(options(&args).unwrap(), &b""[..], &mut out).unwrap_err();
    assert!(out.is_empty() && !error.0.is_empty(), "nothing is ever overwritten");
}

#[test]
fn calls_in_a_loop() {
    let calls = vec![call("lookup_blocks", json!({"query": "air"})); 125];
    let started = std::time::Instant::now();
    let answers = answers(&["--compact"], &calls);
    let refused: Vec<_> = answers.iter().filter(|a| a["result"]["isError"] == true).collect();
    if started.elapsed().as_secs_f64() > 0.9 {
        return eprintln!("Skipped: this computer is too busy for 120 calls in a second.");
    }
    assert_eq!(refused.len(), 5);
    assert_eq!(refused[0]["result"]["content"][0]["text"], "Too many tool calls. Retry in a second.");
}

#[test]
fn command_lines() {
    let file =
        "Usage: strata --mcp [--compact] [input.strata | input.bp | input.litematic] [--output new.strata]";
    let editor = "Usage: strata --mcp [--compact] --editor";
    for (args, usage) in [
        (vec!["--output"], file),
        (vec!["a.strata", "b.strata"], file),
        (vec!["a.strata", "--output"], file),
        (vec!["--output", "b.strata", "c"], file),
        (vec!["--editor", "a.strata"], editor),
        (vec!["--compact", "--editor", "--output", "b.strata"], editor),
    ] {
        assert_eq!(options(&args).err().as_deref(), Some(usage), "{args:?}");
    }
    let o = options(&["--compact", "a.strata", "--output", "b.strata"]).unwrap();
    assert!(o.compact && !o.editor);
    assert_eq!(
        (o.input.as_deref(), o.output.as_deref()),
        (Some(Path::new("a.strata")), Some(Path::new("b.strata")))
    );
    let missing = options(&["no such file.strata"]).unwrap();
    let error = mcp::serve(missing, &b""[..], &mut Vec::new()).unwrap_err().0;
    assert_eq!(error, "Choose an existing .strata, .bp or .litematic input or omit it for a blank project.");
}

#[test]
fn an_agent_without_a_window() {
    let input = [call("inspect_project", json!({})), call("read_region", json!({"block": "stone"}))];
    let answers = answers(&["--compact", "--editor"], &input);
    let text = |i: usize| answers[i]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text(0).starts_with("Strata has no project open to agents. "));
    assert_eq!(text(1), "Start with inspect_project.");
}
