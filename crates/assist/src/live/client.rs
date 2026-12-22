//! The agent's side: which window is open, and one request to it.

use super::system::{self, Stream};
use super::wire::{MAX_REPLY, MAX_REQUEST, line, read_line};
use crate::session;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use strata_core::{Result, fail};

/// How long to wait for a window that is there to take the connection.
pub(super) const CONNECT: Duration = Duration::from_secs(3);
/// How long an answer may take.
pub(super) const ANSWER: Duration = Duration::from_secs(60);

/// `STRATA_SHARING_DIR`, or the user's own folder. The versions before 2.0 use the same.
pub fn folder() -> PathBuf {
    match std::env::var_os("STRATA_SHARING_DIR").filter(|f| !f.is_empty()) {
        Some(folder) => folder.into(),
        None => system::data_folder().map(|f| f.join("Strata/Strata/sharing")).unwrap_or_default(),
    }
}
/// The names that windows left in the folder, the one used last first.
pub(super) fn sessions(folder: &Path) -> Vec<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<(SystemTime, String)> = files
        .filter_map(|file| {
            let name = file.file_name().into_string().ok().filter(|n| n.starts_with("strata-"))?;
            // Reads the file itself. Windows updates its lists of files late.
            let about = std::fs::symlink_metadata(file.path()).ok().filter(|f| f.is_file())?;
            Some((about.modified().ok()?, name))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, name)| name).collect()
}
pub(super) fn answers(session: &str) -> bool {
    Stream::connect(session, CONNECT).is_ok()
}

/// The name of the window that was used last, for a client that stays with one project.
pub fn open_session(folder: &Path) -> Result<String> {
    let Some(session) = sessions(folder).into_iter().find(|s| answers(s)) else {
        fail!(
            "Strata has no project open to agents. Ask the builder to open Strata and to check that Let \
             agents connect is on under Plan → Local agent."
        )
    };
    Ok(session)
}
/// Asks one window to run a tool.
pub fn call_session(session: &str, tool: &str, args: &Value) -> Result<Value> {
    if session::tool(tool, false, true).is_none() {
        fail!(
            "Unknown or unavailable tool. Only the builder can apply a live proposal. Run strata --agent help."
        );
    }
    let request = line(&json!({"name": tool, "arguments": args}));
    if request.len() > MAX_REQUEST {
        fail!("Request exceeds one MiB.");
    }
    let Ok(mut window) = Stream::connect(session, CONNECT) else {
        fail!(
            "This project is no longer open. The builder may have switched projects or closed Strata. Start \
             again with inspect_project."
        )
    };
    let until = Instant::now() + ANSWER;
    if window.write_all(&request, until).is_err() {
        fail!("Could not send this request to Strata.");
    }
    let Ok(Some(answer)) = read_line(&mut window, MAX_REPLY, until) else {
        fail!(
            "Strata did not finish this answer. The builder may have switched projects or closed it. Start again \
             with inspect_project."
        )
    };
    let mut answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
    if !answer["result"].is_object() {
        fail!("{}", answer["error"].as_str().unwrap_or("Invalid local response."));
    }
    Ok(answer["result"].take())
}
/// Asks the window that was used last to run a tool.
pub fn call(folder: &Path, tool: &str, args: &Value) -> Result<Value> {
    call_session(&open_session(folder)?, tool, args)
}
