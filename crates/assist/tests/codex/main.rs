//! The Codex client against a stand-in. This program is also that stand-in: it answers
//! as `codex app-server` does when it is started with those arguments. Every case runs in
//! a process of its own, with its own folder and variables, so that the real way of
//! finding and starting Codex is tested and the real Codex is never touched.

mod cases;
mod server;

use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("app-server") => return server::serve(&args),
        Some("--linger") => return server::linger(),
        Some("--case") => {
            cases::CASES.iter().find(|(name, _)| args[1] == *name).unwrap().1();
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let wanted: Vec<_> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let all = cases::CASES.iter().map(|(name, _)| *name);
    let picked: Vec<_> = all.filter(|n| wanted.is_empty() || wanted.iter().any(|w| n.contains(*w))).collect();
    if args.iter().any(|a| a == "--list") {
        picked.iter().for_each(|name| println!("{name}: test"));
        return ExitCode::SUCCESS;
    }
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                while let Some(name) = picked.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (mut case, _home) = case(name);
                    let output = case.output().unwrap();
                    let passed = output.status.success();
                    println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
                    if !passed {
                        failed.lock().unwrap().push((name, output.stderr));
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    for (name, errors) in &failed {
        println!("\n---- {name} ----\n{}", String::from_utf8_lossy(errors));
    }
    let result = if failed.is_empty() { "ok" } else { "FAILED" };
    println!("\ntest result: {result}. {} passed; {} failed", picked.len() - failed.len(), failed.len());
    ExitCode::from(u8::from(!failed.is_empty()))
}

/// One case, ready to start, and its home. `STRATA_TEST_CODEX` names another stand-in.
fn case(name: &str) -> (Command, TempDir) {
    let this = std::env::current_exe().unwrap();
    let home = tempfile::Builder::new().prefix("strata codex & test ").tempdir().unwrap();
    let mut case = Command::new(&this);
    let codex = std::env::var_os("STRATA_TEST_CODEX").unwrap_or_else(|| this.into());
    case.args(["--case", name]).stdin(Stdio::null());
    case.env("STRATA_CODEX_BIN", codex).env("CODEX_HOME", home.path());
    for key in ["CODEX_API_KEY", "OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_THREAD_ID"] {
        case.env(key, "fake-key");
    }
    (case, home)
}
