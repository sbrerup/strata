//! One program for the desktop, the terminal and agents. With `--agent`, `--mcp` or `--help`
//! it answers in text and never opens a window.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::ExitCode;
use strata::gui::Start;
use strata_assist::session::{is_build_path, load_input};
use strata_core::World;

const REVIEW: &str = "Usage: strata --review plan.json [input.strata | input.bp | input.litematic]";

/// The same file also after a dialog of the system changed the current folder.
fn fixed(path: &OsStr) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.into())
}
/// What to show for these arguments, or why nothing can be shown.
fn first(args: &[OsString]) -> Result<Start, String> {
    let Some(word) = args.first() else { return Ok(Start::Sample) };
    let text = word.to_string_lossy();
    let (plan, rest) = if text == "--review" {
        (args.get(1), args.get(2..).unwrap_or_default())
    } else if text.to_ascii_lowercase().ends_with(".plan.json") {
        (Some(word), &args[1..])
    } else if text.starts_with('-') {
        return Err(format!("Unknown option {text}. Run strata --help."));
    } else {
        return Ok(Start::File(fixed(word)));
    };
    let plan = plan.map(|p| fixed(p)).filter(|p| p.is_file()).ok_or(REVIEW)?;
    let world = match rest {
        [] => World::default(),
        [input] if is_build_path(input.as_ref()) => load_input(input.as_ref()).map_err(|e| e.0)?.world,
        _ => return Err(REVIEW.into()),
    };
    Ok(Start::Review(Box::new(world), plan))
}
fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(code) = strata_assist::cli::run(&args) {
        return code.into();
    }
    let first = match first(&args) {
        Ok(first) => first,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };
    strata_platform::leave_own_console();
    let ended = std::panic::catch_unwind(|| strata::gui::run(strata_assets::Assets::open(), first));
    let why = match ended {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => e.0,
        Err(_) => "Strata cannot start because of a mistake in the program.".into(),
    };
    strata_platform::last_words(&why);
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(args: &[&str]) -> Result<Start, String> {
        first(&args.iter().map(OsString::from).collect::<Vec<_>>())
    }
    #[test]
    fn arguments() {
        assert!(matches!(start(&[]), Ok(Start::Sample)));
        let here = std::env::current_dir().expect("a folder");
        assert!(
            matches!(start(&["My build.strata"]), Ok(Start::File(p)) if p == here.join("My build.strata"))
        );
        assert!(start(&["--snapshot"]).is_err_and(|e| e.contains("--snapshot")));
        assert!(start(&["--review"]).is_err_and(|e| e == REVIEW));
        assert!(start(&["missing.plan.json"]).is_err_and(|e| e == REVIEW));
        let folder = tempfile::tempdir().expect("a folder");
        let plan = folder.path().join("One.Plan.json");
        std::fs::write(&plan, "{}").expect("a file");
        let plan = plan.to_str().expect("a path");
        assert!(matches!(start(&[plan]), Ok(Start::Review(..))));
        assert!(start(&[plan, "notes.txt"]).is_err_and(|e| e == REVIEW));
        assert!(start(&["--review", plan, "a.strata", "b.strata"]).is_err_and(|e| e == REVIEW));
        assert!(start(&["--review", plan, "missing.strata"]).is_err());
    }
}
