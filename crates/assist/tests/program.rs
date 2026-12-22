//! The text commands as a terminal or an agent starts them: exit codes, and what goes to
//! which stream. This test is also the program that it starts.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitCode, Stdio};

const PROGRAM: &str = "STRATA_TEST_PROGRAM";

fn main() -> ExitCode {
    if std::env::var_os(PROGRAM).is_some() {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        return strata_assist::cli::run(&args).map_or(ExitCode::from(99), ExitCode::from);
    }
    if std::env::args().any(|arg| arg == "--list") {
        println!("program: test");
        return ExitCode::SUCCESS;
    }
    std::thread::scope(|scope| {
        for check in [answers, refusals, input, servers, nobody_listens] {
            scope.spawn(check);
        }
    });
    println!("test program ... ok");
    ExitCode::SUCCESS
}

fn start(args: &[&str]) -> Child {
    let mut program = Command::new(std::env::current_exe().unwrap());
    program.args(args).env(PROGRAM, "1").env("STRATA_SHARING_DIR", std::env::temp_dir().join("no-sessions"));
    program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
}
/// The exit code and both streams.
fn run(args: &[&str], input: &[u8]) -> (i32, String, String) {
    let mut child = start(args);
    // A command that does not read its input may be done already.
    let _ = child.stdin.take().unwrap().write_all(input);
    let output = child.wait_with_output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (output.status.code().unwrap(), text(output.stdout), text(output.stderr))
}
/// The one line that a command prints.
fn line(text: &str) -> Value {
    assert!(text.ends_with('\n') && text.matches('\n').count() == 1 && !text.contains('\r'), "{text:?}");
    serde_json::from_str(text).unwrap()
}

fn answers() {
    let help = run(&["--agent", "help"], b"");
    assert_eq!((help.0, help.2.as_str()), (0, ""));
    assert!(line(&help.1)["usage"].is_string());
    for args in [&["--help"][..], &["--agent"], &["--agent", "--help"], &["--agent", "--editor", "help"]] {
        assert_eq!(run(args, b""), help);
    }
    let draw = run(&["--help", "draw"], b"");
    assert_eq!(draw, run(&["--agent", "help", "draw"], b""));
    // Nothing for this crate to do. The program opens its window then.
    for args in [&[][..], &["--editor"], &["castle.strata"], &["agent"]] {
        assert_eq!(run(args, b"").0, 99);
    }
}
fn refusals() {
    for (args, words) in [
        (&["--agent", "bogus"][..], "Unknown or unavailable tool: bogus. Run strata --agent help."),
        (&["--help", "bogus"], "Unknown operation. Choose check, "),
        (&["--agent", "missing.strata"], "Choose an existing .strata, "),
        (&["--agent", "{"], "Invalid JSON at byte "),
        (&["--agent", "--editor", "check"], "Strata has no project open to agents. "),
    ] {
        let (code, out, errors) = run(args, b"");
        assert_eq!((code, out.as_str()), (1, ""), "{args:?}");
        let error = line(&errors);
        assert!(error["error"].as_str().unwrap().starts_with(words), "{error}");
        assert_eq!(error.as_object().unwrap().len(), 1);
    }
}
fn input() {
    let plan =
        json!({"title": "Tårn · 🏰", "steps": [{"op": "draw", "block": "stone", "points": [[0, 0, 0]]}]});
    let (code, out, _) = run(&["--agent", "-"], plan.to_string().as_bytes());
    assert_eq!((code, &line(&out)["plan"]), (0, &plan));
    assert_eq!(out.is_ascii(), cfg!(windows), "PowerShell would garble anything else");
    let wide: Vec<u8> = format!("\u{feff}{plan}").encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(line(&run(&["--agent", "preview_changes", "-"], &wide).1)["plan"], plan);
    let (code, _, errors) = run(&["--agent", "-"], b"");
    assert!(code == 1 && errors.contains("Invalid JSON at byte 0"), "{errors}");
}
fn servers() {
    assert_eq!(run(&["--mcp"], b""), (0, String::new(), String::new()));
    let (code, out, errors) = run(&["--mcp", "a", "b"], b"");
    assert!(code == 1 && out.is_empty(), "{out}");
    let usage =
        "Usage: strata --mcp [--compact] [input.strata | input.bp | input.litematic] [--output new.strata]";
    assert_eq!(errors, format!("Strata MCP: {usage}\n"));
    let ping = |id| json!({"jsonrpc": "2.0", "id": id, "method": "ping"}).to_string();
    let notice = json!({"jsonrpc": "2.0", "method": "ping"});
    let hello =
        json!({"jsonrpc": "2.0", "id": "é", "method": "initialize", "params": {"protocolVersion": "x"}});
    // The last one has no end, so it was never sent.
    let input = [ping(1), notice.to_string(), String::new(), hello.to_string(), ping(2)].join("\n");
    let (code, out, errors) = run(&["--mcp"], input.as_bytes());
    assert_eq!((code, errors.as_str()), (0, ""));
    assert!(out.ends_with('\n') && !out.contains('\r') && out.contains("\"é\""), "{out}");
    let replies: Vec<Value> = out.lines().map(|reply| serde_json::from_str(reply).unwrap()).collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0], json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
    assert_eq!(replies[1]["error"]["code"], -32700);
    assert_eq!(replies[2]["result"]["protocolVersion"], "2025-11-25");
}
/// Whoever started it may be gone before the answer. That is no crash.
fn nobody_listens() {
    let mut child = start(&["--agent", "-"]);
    drop(child.stdout.take());
    child.stdin.take().unwrap().write_all(br#"{"prompt": "Draw a stone box from 0,0,0 to 4,4,4"}"#).unwrap();
    let mut errors = String::new();
    child.stderr.take().unwrap().read_to_string(&mut errors).unwrap();
    assert_eq!((child.wait().unwrap().code(), errors.as_str()), (Some(0), ""));
}
