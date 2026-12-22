//! A window without a screen, for suites that need a live editor.
//!
//! `window --fixture` opens the cottage with one unsaved block, announces it in
//! `STRATA_SHARING_DIR`, prints "ready" and waits 15 seconds for a proposal. It applies
//! that as a builder would and checks what became of the house.
//!
//! `window [file]` stays open until its input ends. Each line of the input is one thing
//! the builder does: `apply`, `source` (apply without the linked copies), `discard`,
//! `undo`, `stone`, `clear` or `select` (part of) the selection, `new`, `activate`,
//! `allow`, `deny`, `busy`, `free`. Each gets one line back, "ok" or "error: reason".
//!
//! Everything else is a text command as in the real program, so that one path serves both.

#[path = "../tests/window/mod.rs"]
#[allow(dead_code)] // The tests use more of it.
mod window;

use std::io::{BufRead, Write};
use std::process::ExitCode;
use std::time::Duration;
use strata_assets::Assets;
use strata_core::format::load_file;
use strata_core::parts::compare_copies;
use strata_core::{Area, Error, Result, World, block, fail};
use window::{Editor, STONE, Shared, Window, count, unsaved_cottage};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(code) = strata_assist::cli::run(&args) {
        return code.into();
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let done = if std::env::var_os("STRATA_SHARING_DIR").is_none_or(|f| f.is_empty()) {
        Err(Error::new("Set STRATA_SHARING_DIR, so that this never meets a project that is really open."))
    } else if has("--fixture") {
        fixture()
    } else {
        let file = args.last().filter(|a| !a.to_string_lossy().starts_with("--"));
        serve(file.map(std::path::Path::new))
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
fn open() -> Window {
    Window::open(&Shared::new(&strata_assist::live::folder(), Assets::open()))
}
fn say(text: &str) {
    println!("{text}");
    let _ = std::io::stdout().flush();
}

fn fixture() -> Result {
    let window = open();
    window.with(unsaved_cottage);
    let revision = window.with(|e| e.world.revision);
    say("ready");
    let ready = window.within(Duration::from_secs(15), |e| e.review_shown);
    if !ready || window.with(|e| (e.world.revision, e.world.history.len())) != (revision, 1) {
        fail!("Local agent: client submitted a review only");
    }
    window.with(|e| e.review(true, false))?;
    let intact = window.with(|e| {
        let w = &e.world;
        let linked = compare_copies(w, &w.parts[0], true).is_ok_and(|c| c.total() == 0);
        w.count == 274 && w.get(STONE) == block("stone") && count(w, "oak_stairs") == 54 && linked
    });
    if !intact {
        fail!("Local agent: client proposal preserves unsaved work and links");
    }
    Ok(())
}

fn serve(file: Option<&std::path::Path>) -> Result {
    let window = open();
    match file {
        Some(file) => {
            let world = load_file(file)?.world;
            window.with(move |e| e.load(world));
        }
        None => window.with(unsaved_cottage),
    }
    say("ready");
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        match window.with(move |e| act(e, line.trim())) {
            Ok(()) => say("ok"),
            Err(e) => say(&format!("error: {e}")),
        }
    }
    Ok(())
}
fn act(e: &mut Editor, what: &str) -> Result {
    match what {
        "apply" => drop(e.review(true, false)?),
        "source" => drop(e.review(true, true)?),
        "discard" => drop(e.review(false, false)?),
        "undo" => e.undo(),
        "stone" => {
            let at = Area::at(STONE);
            e.edit("Unsaved work", move |w| w.put(at.lo, block("stone")));
        }
        "clear" => e.select(None),
        "select" => e.select(e.world.parts.first().map(|p| p.source)),
        "new" => e.load(World::default()),
        "activate" => e.activate(),
        "allow" => e.allow(true),
        "deny" => e.allow(false),
        "busy" => e.dialog = true,
        "free" => e.dialog = false,
        _ => fail!("Unknown: {what}"),
    }
    Ok(())
}
