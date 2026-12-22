//! One `codex app-server` process. Other threads serve its pipes, so that a program that
//! hangs or writes without end never holds up the worker.

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use strata_core::{Result, fail};
use tempfile::TempDir;

/// A turn can echo the picture of the user as a data URL.
const MAX_LINE: usize = 8 * 1024 * 1024;
const MAX_LOG: usize = 8192;
/// How long the process gets to hear a cancellation and end by itself.
const GRACE: Duration = Duration::from_millis(250);

const ARGUMENTS: [&str; 17] = [
    "app-server",
    "--listen",
    "stdio://",
    "-c",
    "model_provider=\"openai\"",
    "-c",
    "web_search=\"disabled\"",
    "--disable",
    "hooks",
    "--disable",
    "plugins",
    "--disable",
    "apps",
    "--disable",
    "shell_tool",
    "--disable",
    "unified_exec",
];

pub enum Output {
    Line(Vec<u8>),
    TooLong,
    /// It no longer reads what is sent.
    Jammed,
    /// It has ended. With the last it wrote to the error stream.
    Closed(Vec<u8>),
}

pub struct Server {
    child: Child,
    /// Closing it closes the input of the process.
    lines: Option<Sender<Vec<u8>>>,
    folder: Option<TempDir>,
    #[cfg(windows)]
    job: Option<super::job::Job>,
}
impl Server {
    /// Starts the installed Codex in an empty folder. `tell` hears what comes back.
    pub fn start(tell: impl Fn(Output) + Clone + Send + 'static) -> Result<Self> {
        let Some(program) = find() else {
            fail!("Codex was not found. Install the Codex CLI or set STRATA_CODEX_BIN to its executable.")
        };
        let Ok(folder) = tempfile::Builder::new().prefix("strata-codex-").tempdir() else {
            fail!("Could not create an empty working directory for Codex.")
        };
        let mut command = Command::new(program);
        command.args(ARGUMENTS).current_dir(folder.path());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for (name, _) in std::env::vars_os().filter(|(name, _)| is_private(name)) {
            command.env_remove(name);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let Ok(mut child) = command.spawn() else { fail!("Could not start Codex. Check STRATA_CODEX_BIN.") };
        #[cfg(windows)]
        let job = super::job::Job::of(&child);
        let (lines, queue) = channel::<Vec<u8>>();
        if let Some(mut input) = child.stdin.take() {
            let tell = tell.clone();
            thread::spawn(move || {
                for line in queue {
                    if input.write_all(&line).is_err() {
                        return tell(Output::Jammed);
                    }
                }
            });
        }
        let log = child.stderr.take().map(|errors| thread::spawn(move || last_words(errors)));
        if let Some(output) = child.stdout.take() {
            thread::spawn(move || read_lines(output, log, &tell));
        }
        Ok(Self {
            child,
            lines: Some(lines),
            folder: Some(folder),
            #[cfg(windows)]
            job,
        })
    }
    pub fn folder(&self) -> &Path {
        self.folder.as_ref().map_or(Path::new("."), TempDir::path)
    }
    pub fn send(&self, message: &serde_json::Value) {
        if let Some(lines) = &self.lines {
            // The reader reports a process that has ended.
            let _ = lines.send(format!("{message}\n").into_bytes());
        }
    }
    /// Ends the process with everything it has started.
    fn kill(&mut self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.end();
        }
        #[cfg(unix)]
        {
            let group = format!("-{}", self.child.id());
            let _ = Command::new("kill").args(["-s", "KILL", "--", &group]).stderr(Stdio::null()).status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.lines = None;
        let end = Instant::now() + GRACE;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        self.kill();
        // Windows keeps the folder of a process until the last one in it is gone.
        if let Some(folder) = self.folder.take() {
            for _ in 0..20 {
                if std::fs::remove_dir_all(folder.path()).is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

fn read_lines(from: impl Read, log: Option<JoinHandle<Vec<u8>>>, tell: &impl Fn(Output)) {
    let mut from = BufReader::new(from);
    loop {
        let mut line = Vec::new();
        let read = from.by_ref().take(MAX_LINE as u64).read_until(b'\n', &mut line);
        if read.is_ok() && line.ends_with(b"\n") {
            tell(Output::Line(line));
        } else if line.len() >= MAX_LINE {
            return tell(Output::TooLong);
        } else {
            return tell(Output::Closed(log.and_then(|log| log.join().ok()).unwrap_or_default()));
        }
    }
}
fn last_words(mut from: ChildStderr) -> Vec<u8> {
    let (mut log, mut some) = (Vec::new(), [0; 4096]);
    while let Ok(n @ 1..) = from.read(&mut some) {
        log.extend_from_slice(&some[..n]);
        log.drain(..log.len().saturating_sub(MAX_LOG));
    }
    log
}

fn find() -> Option<PathBuf> {
    match std::env::var_os("STRATA_CODEX_BIN").filter(|name| !name.is_empty()) {
        Some(name) => which::which(name).ok(),
        None => which::which("codex").or_else(|_| which::which("/usr/lib/chatgpt/resources/codex")).ok(),
    }
}
/// Keys, and what a surrounding Codex sets. `CODEX_HOME` stays, since that is where the
/// user is signed in.
fn is_private(name: &OsStr) -> bool {
    const SESSION: [&str; 4] =
        ["CODEX_API_KEY", "CODEX_THREAD_ID", "CODEX_APP_SERVER_URL", "CODEX_INTERNAL_ORIGINATOR_OVERRIDE"];
    // Windows ignores case in these names.
    let name = if cfg!(windows) { name.to_ascii_uppercase() } else { OsString::from(name) };
    let name = name.to_string_lossy();
    ["OPENAI_", "CHATGPT_"].iter().any(|start| name.starts_with(start)) || SESSION.contains(&&*name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_here() {
        let private = |name: &str| is_private(OsStr::new(name));
        for name in ["OPENAI_API_KEY", "CHATGPT_X", "CODEX_API_KEY", "CODEX_THREAD_ID"] {
            assert!(private(name), "{name}");
            assert_eq!(private(&name.to_lowercase()), cfg!(windows), "{name}");
        }
        for name in ["CODEX_HOME", "PATH", "STRATA_CODEX_BIN", "MY_OPENAI_API_KEY", "CODEX_API_KEY_2"] {
            assert!(!private(name), "{name}");
        }
    }
    #[test]
    fn lines() {
        let read = |bytes: Vec<u8>| {
            let (tell, heard) = channel();
            read_lines(&bytes[..], None, &|output| tell.send(output).unwrap());
            heard.try_iter().collect::<Vec<_>>()
        };
        assert!(matches!(&read(b"a\nb".to_vec())[..], [Output::Line(a), Output::Closed(_)] if a == b"a\n"));
        let mut long = vec![b'x'; MAX_LINE - 1];
        long.push(b'\n');
        assert!(matches!(&read(long.clone())[..], [Output::Line(_), Output::Closed(_)]));
        long.insert(0, b'x');
        assert!(matches!(&read(long)[..], [Output::TooLong]));
    }
}
