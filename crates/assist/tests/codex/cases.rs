use crate::case;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use strata_assist::codex::{Account, Brief, Codex, Limits, Notice, Request};
use strata_assist::{Plan, preview};
use strata_core::World;
use strata_core::format::{Picture, load_bytes};

pub const CASES: &[(&str, fn())] = &[
    ("nothing_runs_until_asked", nothing_runs_until_asked),
    ("refused_sessions", refused_sessions),
    ("sign_in_with_the_browser", sign_in_with_the_browser),
    ("sign_in_that_fails", sign_in_that_fails),
    ("accounts_without_every_field", accounts_without_every_field),
    ("workspace_that_comes_later", workspace_that_comes_later),
    ("another_account", another_account),
    ("cancel", cancel),
    ("answers", answers),
    ("failures", failures),
    ("every_wait_ends", every_wait_ends),
    ("closed_input", closed_input),
    ("planning_tools", planning_tools),
    ("tools_that_were_not_offered", tools_that_were_not_offered),
    ("refine_with_a_picture", refine_with_a_picture),
    ("too_large_or_empty", too_large_or_empty),
    ("ends_what_it_started", ends_what_it_started),
    ("programs", programs),
];
/// Only somebody who would wait forever waits this long. Starting a program can take many
/// seconds on a busy computer.
const PATIENCE: Duration = Duration::from_secs(60);
const RECONNECT: &str = "Your Codex account changed or signed out. Connect again before sending.";
const UNSUPPORTED: &str = "Codex requested an unsupported action. The planning session was stopped.";

fn cottage() -> World {
    let mut w = load_bytes(include_bytes!("../data/cottage.strata")).unwrap();
    w.selection = Some(w.parts[0].source);
    w
}
fn request() -> Request {
    let prompt = "Warm up the cottage roof and carry it through the other sections.".into();
    Request { world: cottage(), prompt, ..Request::default() }
}
fn replaced(plan: &Plan) -> i64 {
    preview(&cottage(), plan).unwrap().report["replaced"].as_i64().unwrap()
}

/// A client, and the home of the stand-in that it talks to.
struct Client {
    codex: Codex,
    heard: Receiver<Notice>,
    /// What was heard before the last answer.
    before: Vec<Notice>,
    home: PathBuf,
}
impl Client {
    fn new() -> Self {
        Self::with(Limits::default())
    }
    fn with(limits: Limits) -> Self {
        let (tell, heard) = channel();
        let codex = Codex::start_with(limits, move |notice| {
            let _ = tell.send(notice);
        });
        let home = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
        Self { codex, heard, before: Vec::new(), home }
    }
    /// A client that is signed in.
    fn ready() -> Self {
        let mut client = Self::new();
        assert_eq!(client.connect("normal").unwrap(), "ChatGPT Plus");
        client
    }
    fn act_as(&mut self, scenario: &str) {
        std::fs::write(self.home.join("scenario"), scenario).unwrap();
        std::fs::write(self.home.join("calls"), "").unwrap();
        self.before.clear();
    }
    fn calls(&self) -> String {
        std::fs::read_to_string(self.home.join("calls")).unwrap_or_default()
    }
    fn count(&self, call: &str) -> usize {
        self.calls().lines().filter(|line| *line == call).count()
    }
    fn next(&self) -> Notice {
        self.heard.recv_timeout(PATIENCE).expect("no notice")
    }
    /// Waits for a call that is written down.
    fn wait_for(&self, call: &str) {
        let end = Instant::now() + PATIENCE;
        while self.count(call) == 0 {
            assert!(Instant::now() < end, "no {call}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn answer(&mut self) -> Result<Notice, String> {
        loop {
            let notice = self.next();
            // What the stand-in did not expect.
            if let Ok(complaint) = std::fs::read_to_string(self.home.join("complaint")) {
                panic!("{complaint}");
            }
            match notice {
                Notice::Failed(why) => return Err(why),
                notice @ (Notice::Plans(_) | Notice::Account { signed_in: true, .. }) => return Ok(notice),
                notice => self.before.push(notice),
            }
        }
    }
    fn connect(&mut self, scenario: &str) -> Result<String, String> {
        self.act_as(scenario);
        self.codex.sign_in();
        self.answer().map(|notice| match notice {
            Notice::Account { name, .. } => name,
            other => panic!("{other:?}"),
        })
    }
    fn send(&mut self, scenario: &str, request: Request) -> Result<Vec<Plan>, String> {
        self.act_as(scenario);
        self.codex.ask(request);
        self.answer().map(|notice| match notice {
            Notice::Plans(plans) => plans,
            other => panic!("{other:?}"),
        })
    }
    fn ask(&mut self, scenario: &str) -> Result<Vec<Plan>, String> {
        self.send(scenario, Request { tools: scenario.starts_with("tools-"), ..request() })
    }
    fn account(&self) -> Option<Account> {
        self.codex.account()
    }
    fn said(&self, status: &str) -> bool {
        self.before.contains(&Notice::Status(status.into()))
    }
}

fn nothing_runs_until_asked() {
    let mut client = Client::new();
    client.act_as("normal");
    client.codex.cancel();
    client.codex.sign_out();
    client.codex.browser_failed();
    client.codex.ask(request());
    assert_eq!(client.answer().unwrap_err(), "Reconnect Codex in Assist before sending a request.");
    assert!(client.before.is_empty() && client.calls().is_empty() && client.account().is_none());
    // The account of the last connection is only read, and nothing is sent with it.
    assert_eq!(client.connect("normal").unwrap(), "ChatGPT Plus");
    assert!(client.said("Checking your Codex sign-in…"));
    let account = client.account().unwrap();
    assert_eq!(account.details(), "builder@example.invalid   ·   Lab");
    assert_eq!((client.count("account/read"), client.count("account/login/start")), (1, 0));
    client.codex.sign_out();
    assert_eq!(client.next(), Notice::Account { name: String::new(), signed_in: false });
    assert!(
        client.account().is_none()
            && !client.calls().contains("thread")
            && !client.calls().contains("logout")
    );
    // Its folder is gone with it.
    let folder = std::fs::read_to_string(client.home.join("folder")).unwrap();
    drop(client);
    assert!(folder.contains("strata-codex-") && !PathBuf::from(folder).exists());
}
fn refused_sessions() {
    let mut client = Client::new();
    for (scenario, words) in [
        (
            "read-only",
            "Codex needs a writable profile. Check permissions on CODEX_HOME (normally ~/.codex) and reopen \
             Strata.",
        ),
        (
            "api",
            "Sign in to Codex with ChatGPT, then reconnect. Strata cannot use API key or other provider \
             sessions.",
        ),
        ("signed-out", "Could not verify the Codex session. Check your ChatGPT sign-in and reconnect."),
        ("custom", "Codex is configured with a custom endpoint. Use the standard OpenAI provider."),
        ("key-only", "This Codex configuration requires an API key. Strata needs ChatGPT sign-in."),
    ] {
        assert_eq!(client.connect(scenario).unwrap_err(), words, "{scenario}");
        assert!(client.account().is_none() && client.count("thread/start") == 0);
        assert!(!client.before.iter().any(|n| matches!(n, Notice::SignIn { .. })));
    }
    assert_eq!(client.connect("no-email").unwrap(), "ChatGPT Plus");
}
fn sign_in_with_the_browser() {
    let mut client = Client::new();
    assert_eq!(client.connect("browser").unwrap(), "ChatGPT Plus");
    let page = Notice::SignIn { url: "https://auth.openai.com/authorize?state=fake".into() };
    assert!(client.before.contains(&page));
    assert!(client.said("Finish signing in with ChatGPT in your browser…"));
    assert_eq!((client.count("account/read"), client.count("account/login/start")), (2, 1));
    assert_eq!(client.count("thread/start"), 0);
}
fn sign_in_that_fails() {
    let mut client = Client::new();
    let declined = client.connect("browser-declined").unwrap_err();
    assert_eq!(declined, "ChatGPT sign-in failed or was cancelled. Connect again.");
    let elsewhere = client.connect("browser-elsewhere").unwrap_err();
    assert_eq!(elsewhere, "Codex returned an invalid ChatGPT sign-in destination.");
    assert!(!client.before.iter().any(|n| matches!(n, Notice::SignIn { .. })));
    for cancelled in [false, true] {
        client.act_as("browser-waits");
        client.codex.sign_in();
        while !matches!(client.next(), Notice::SignIn { .. }) {}
        if cancelled {
            client.codex.cancel()
        } else {
            client.codex.browser_failed()
        }
        let why = client.answer().unwrap_err();
        assert_eq!(
            why,
            if cancelled {
                "Codex request cancelled."
            } else {
                "Could not open the sign-in page. Run codex login in a terminal and reconnect."
            }
        );
        client.wait_for("account/login/cancel");
    }
}
fn accounts_without_every_field() {
    let mut client = Client::new();
    for scenario in ["personal", "no-email"] {
        client.connect(scenario).unwrap();
        let mail = "builder@example.invalid";
        assert_eq!(client.account().unwrap().details(), if scenario == "personal" { mail } else { "Lab" });
        assert_eq!(client.ask(scenario).unwrap().len(), 1);
        assert_eq!((client.count("account/read"), client.count("turn/start")), (1, 1));
        assert!(client.account().is_some());
        // With one more field it is not the account that was approved.
        assert_eq!(client.ask("normal").unwrap_err(), RECONNECT);
    }
}
fn workspace_that_comes_later() {
    let mut client = Client::ready();
    client.ask("delayed-workspace").unwrap();
    assert!(client.said("Checking your Codex workspace…"));
    assert_eq!((client.count("account/read"), client.count("turn/start")), (2, 1));
    assert_eq!(client.connect("signed-out-meanwhile").unwrap_err(), RECONNECT);
    // Older versions never tell it. They are asked again only once.
    let start = Instant::now();
    client.connect("old-version").unwrap();
    assert!(start.elapsed() >= Duration::from_millis(1500));
    assert_eq!(client.count("account/read"), 2);
}
fn another_account() {
    let mut client = Client::new();
    for scenario in ["switched", "switched-workspace", "switched-late", "api"] {
        client.connect("normal").unwrap();
        assert_eq!(client.ask(scenario).unwrap_err(), RECONNECT, "{scenario}");
        assert_eq!(client.before.last(), Some(&Notice::Account { name: String::new(), signed_in: false }));
        assert!(client.account().is_none());
        assert_eq!((client.count("thread/start"), client.count("turn/start")), (0, 0));
    }
}
fn cancel() {
    let mut client = Client::ready();
    client.act_as("hang");
    client.codex.ask(request());
    client.wait_for("turn/start");
    while client.next() != Notice::Status("Codex is preparing a proposal…".into()) {}
    // Until the answer to turn/start there is no turn to interrupt.
    std::thread::sleep(Duration::from_millis(100));
    client.codex.cancel();
    assert_eq!(client.answer().unwrap_err(), "Codex request cancelled.");
    client.wait_for("turn/interrupt");
    assert!(client.account().is_some());
    // A new request takes the place of one that still runs.
    client.act_as("hang");
    client.codex.ask(request());
    client.wait_for("turn/start");
    assert_eq!(client.ask("normal").unwrap()[0].title.as_deref(), Some("Warm oak"));
}
fn answers() {
    let mut client = Client::ready();
    for scenario in ["normal", "turn-items", "already-complete"] {
        let plans = client.ask(scenario).unwrap();
        assert_eq!((plans.len(), plans[0].title.as_deref()), (1, Some("Warm oak")), "{scenario}");
        assert_eq!(replaced(&plans[0]), 54);
    }
    client.ask("normal").unwrap();
    assert!(client.said("Codex is retrying the connection…"));
    // The review shows what is wrong with a plan.
    let plans = client.ask("bad-plan").unwrap();
    assert!(preview(&cottage(), &plans[0]).err().unwrap().0.starts_with("Step 1 (unknown): "));
}
fn failures() {
    let mut client = Client::ready();
    for (scenario, words) in [
        (
            "no-isolation",
            "This Codex version could not start an isolated planning session. Update Codex and reconnect. No \
             project data was sent.",
        ),
        ("model-error", "The configured Codex model is unavailable. Choose an available model in Codex."),
        ("partial-only", "Codex returned no final proposal. Try a more specific request."),
        ("oversized", "The Codex proposal exceeded 256 KiB."),
        ("no-turn", "Codex did not return a turn ID."),
        ("exits", "Codex exited before completing the request. Check the installation and reconnect."),
        ("garbage", "Codex sent an invalid response. Check your Codex version."),
        ("endless", "Codex sent an oversized message."),
        ("asks", UNSUPPORTED),
    ] {
        assert_eq!(client.ask(scenario).unwrap_err(), words, "{scenario}");
        assert_eq!(client.count("turn/start"), usize::from(scenario != "no-isolation"));
        assert!(client.account().is_some(), "{scenario}");
    }
    assert_eq!(client.ask("unauthorized").unwrap_err(), RECONNECT);
    assert!(client.account().is_none());
}
fn every_wait_ends() {
    let short = Duration::from_millis(200);
    let usual = Limits::default();
    let seconds = [usual.connect, usual.sign_in, usual.answer].map(|limit| limit.as_secs());
    assert_eq!(seconds, [30, 300, 180]);
    let late = "Codex timed out. Check your connection and try again.";
    let mut client = Client::with(Limits { connect: short, ..usual });
    assert_eq!(client.connect("mute").unwrap_err(), late);
    let mut client = Client::with(Limits { sign_in: short, ..usual });
    let why = client.connect("browser-waits").unwrap_err();
    assert_eq!(why, "ChatGPT sign-in timed out. Connect again.");
    client.wait_for("account/login/cancel");
    let mut client = Client::with(Limits { answer: short, ..usual });
    client.connect("normal").unwrap();
    assert_eq!(client.ask("hang").unwrap_err(), late);
    assert!(client.account().is_some(), "it was confirmed before");
    assert!(client.ask("normal").is_ok(), "and works again");
}
fn closed_input() {
    let mut client = Client::new();
    let start = Instant::now();
    let why = client.connect("deaf").unwrap_err();
    assert_eq!(why, "Communication with Codex failed. Please reconnect.");
    assert!(start.elapsed() < Duration::from_secs(8));
}
fn planning_tools() {
    let mut client = Client::ready();
    let plans = client.ask("tools-repair").unwrap();
    assert!(client.home.join("repaired").exists());
    assert_eq!(plans[0].title.as_deref(), Some("Verified stairs"));
    assert_eq!(replaced(&plans[0]), 54);
    for n in [1, 8] {
        assert!(client.said(&format!("Checking the project for Codex · {n} of 8")));
    }
    let fake = client.ask("tools-fake").unwrap_err();
    assert_eq!(fake, "A model proposal referred to an unknown draft or supplied extra fields.");
    let busy = client.ask("tools-budget").unwrap_err();
    assert_eq!(busy, "Codex exceeded the local check budget. Try a smaller request.");
}
fn tools_that_were_not_offered() {
    let mut client = Client::ready();
    for scenario in ["unrequested", "tools-mismatch", "tools-write", "tools-namespace", "tools-duplicate"] {
        assert_eq!(client.ask(scenario).unwrap_err(), UNSUPPORTED, "{scenario}");
    }
}
fn refine_with_a_picture() {
    let mut client = Client::ready();
    let first = client.ask("normal").unwrap().remove(0);
    let report = preview(&cottage(), &first).unwrap().report;
    let image = Picture::new(2048, 780).png().unwrap();
    let refinement = || Request {
        prompt: "Try birch instead".into(),
        current: Some(first.clone()),
        report: Some(report.clone()),
        image: Some(image.clone()),
        image_about: Some("Two opposing views of the proposed design.".into()),
        palette: vec!["bricks".into()],
        ..request()
    };
    let brief = Brief::new(&refinement()).unwrap();
    let context = &brief.text["context"];
    assert_eq!(context["imageDescription"], "Two opposing views of the proposed design.");
    assert_eq!((&context["referencePalette"], &context["previousReport"]), (&json!(["bricks"]), &report));
    assert_eq!(
        brief.summary(),
        "Your request\nTry birch instead\n\nProject details\nGabled Cottage  ·  273 blocks\n\
         Coordinates  0, 5, 0  →  6, 8, 0\nSelected part  ·  Roof profile\n\
         1 named part  ·  2 material types\nRoof profile\n\
         Block counts, inventory, prices and protected areas\n\
         Selected cells · exact block states and layout\nPalette from your reference image\n\n\
         The previous proposal and its check results are included."
    );
    let plans = client.send("normal", refinement()).unwrap();
    assert_eq!(plans[0].title.as_deref(), Some("Pale birch"));
    let after = preview(&cottage(), &plans[0]).unwrap();
    assert!(after.model.get((0, 5, 0).into()).name().starts_with("minecraft:birch_stairs"));
}
fn too_large_or_empty() {
    let mut client = Client::ready();
    let long = Request { prompt: "x".repeat(256 * 1024), ..request() };
    let bad_image = Request { image: Some(b"no picture".to_vec()), ..request() };
    let empty = Request { prompt: " \n".into(), ..request() };
    for (request, words) in [
        (long, "The design brief is too large to send. Select a smaller area."),
        (bad_image, "The reference image could not be opened."),
        (empty, "Describe an edit or choose an example."),
    ] {
        assert_eq!(client.send("normal", request).unwrap_err(), words);
        assert!(client.calls().is_empty() && client.account().is_some());
    }
}
fn ends_what_it_started() {
    // It does not end by itself when its input is closed.
    let mut client = Client::ready();
    client.act_as("stubborn");
    client.codex.ask(request());
    client.wait_for("turn/start");
    let start = Instant::now();
    drop(client);
    assert!(start.elapsed() < Duration::from_secs(2));

    let mut client = Client::ready();
    client.act_as("lingering");
    client.codex.ask(request());
    let beat = client.home.join("beat");
    let beats = || std::fs::metadata(&beat).map_or(0, |m| m.len());
    let end = Instant::now() + PATIENCE;
    while beats() < 3 {
        assert!(Instant::now() < end, "no child");
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(client);
    std::thread::sleep(Duration::from_millis(100));
    let count = beats();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(beats(), count, "its child still runs");
}
fn programs() {
    const EXPECT: &str = "STRATA_TEST_EXPECT";
    if let Some(words) = std::env::var_os(EXPECT) {
        let mut client = Client::new();
        let result = client.connect("normal").unwrap_or_else(|why| why);
        assert_eq!(result, words.to_str().unwrap());
        return;
    }
    let try_with = |codex: Option<&Path>, path: Option<&Path>, words: &str| {
        let (mut again, _home) = case("programs");
        again.env(EXPECT, words).env("STRATA_TEST_EXE", std::env::current_exe().unwrap());
        match codex {
            Some(codex) => again.env("STRATA_CODEX_BIN", codex),
            None => again.env_remove("STRATA_CODEX_BIN"),
        };
        if let Some(path) = path {
            again.env("PATH", path);
        }
        let output = again.output().unwrap();
        assert!(output.status.success(), "{words}: {}", String::from_utf8_lossy(&output.stderr));
    };
    let missing = "Codex was not found. Install the Codex CLI or set STRATA_CODEX_BIN to its executable.";
    let home = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
    try_with(Some(&home.join("nothing")), None, missing);
    try_with(None, Some(&home), missing);
    // As npm installs it: a command file for Windows beside a script for a shell.
    let folder = home.join("npm 100% & (x)");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("codex.ps1"), "exit 1").unwrap();
    if cfg!(windows) {
        std::fs::write(folder.join("codex"), "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::write(folder.join("codex.cmd"), "@echo off\r\n\"%STRATA_TEST_EXE%\" %*\r\n").unwrap();
        std::fs::write(folder.join("broken.exe"), "no program").unwrap();
    } else {
        std::fs::write(folder.join("codex"), "#!/bin/sh\nexec \"$STRATA_TEST_EXE\" \"$@\"\n").unwrap();
        std::fs::write(folder.join("broken.exe"), "\0").unwrap();
        #[cfg(unix)]
        for name in ["codex", "broken.exe"] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(folder.join(name), mode).unwrap();
        }
    }
    try_with(None, Some(&folder), "ChatGPT Plus");
    try_with(Some(&folder.join("codex")), None, "ChatGPT Plus");
    try_with(Some(&folder.join("broken.exe")), None, "Could not start Codex. Check STRATA_CODEX_BIN.");
}
