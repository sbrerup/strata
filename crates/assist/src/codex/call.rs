//! The conversation with one Codex process, and the thread that leads it.

use super::account::{Account, is_sign_in_page, is_standard};
use super::process::{Output, Server};
use super::tools::{self, MAX_CALLS, PlanningTools, Refusal};
use super::{Brief, Limits, Notice, Request};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use strata_core::{Error, Result, fail};

const WORKSPACE: Duration = Duration::from_millis(1500);
const MAX_ANSWER: usize = 256 * 1024;

const RECONNECT: &str = "Your Codex account changed or signed out. Connect again before sending.";
const NOT_ISOLATED: &str = "This Codex version could not start an isolated planning session. Update Codex and \
                            reconnect. No project data was sent.";
const UNSUPPORTED: &str = "Codex requested an unsupported action. The planning session was stopped.";
const TOO_LONG: &str = "The Codex proposal exceeded 256 KiB.";

pub enum Event {
    SignIn,
    Ask(Box<Request>),
    Cancel,
    NoBrowser,
    SignOut,
    Stop,
    /// From the process with this number.
    Server(u32, Output),
}
type Tell = Arc<dyn Fn(Notice) + Send + Sync>;

pub struct Worker {
    events: Sender<Event>,
    account: Arc<Mutex<Option<Account>>>,
    tell: Tell,
    limits: Limits,
    call: Option<Call>,
    /// Numbers the processes, so that nothing late from an old one counts.
    number: u32,
}
impl Worker {
    pub fn new(
        events: Sender<Event>,
        account: Arc<Mutex<Option<Account>>>,
        tell: Tell,
        limits: Limits,
    ) -> Self {
        Self { events, account, tell, limits, call: None, number: 0 }
    }
    pub fn run(mut self, inbox: &Receiver<Event>) {
        loop {
            let event = match &self.call {
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(call) => inbox.recv_timeout(call.next_check().saturating_duration_since(Instant::now())),
            };
            match event {
                Ok(Event::SignIn) => self.begin(None),
                Ok(Event::Ask(request)) => self.begin(Some(request)),
                Ok(Event::Cancel) => self.cancel(),
                Ok(Event::NoBrowser) if self.call.as_ref().is_some_and(|call| call.login.is_some()) => {
                    self.finish(Err(Error::new(
                        "Could not open the sign-in page. Run codex login in a terminal and reconnect.",
                    )));
                }
                Ok(Event::SignOut) => {
                    self.cancel();
                    self.remember(None);
                }
                Ok(Event::Server(number, output)) if number == self.number => {
                    self.proceed(|call| call.hear(output));
                }
                Ok(Event::NoBrowser | Event::Server(..)) => {}
                Err(RecvTimeoutError::Timeout) => self.proceed(Call::overdue),
                Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
    /// Signs in, or sends a request with the account that is signed in.
    fn begin(&mut self, request: Option<Box<Request>>) {
        self.call = None;
        self.number += 1;
        match self.start(request) {
            Ok(call) => self.call = Some(call),
            Err(e) => (self.tell)(Notice::Failed(e.0)),
        }
    }
    fn start(&self, request: Option<Box<Request>>) -> Result<Call> {
        let plan = request.map(|request| {
            let Some(account) = self.account.lock().unwrap_or_else(PoisonError::into_inner).clone() else {
                fail!("Reconnect Codex in Assist before sending a request.")
            };
            let input = Brief::new(&request)?.input();
            let tools = request.tools.then(|| PlanningTools::new(request.world));
            Ok(Planning { account, input, tools, thread: None, turn: None, answer: String::new() })
        });
        let plan = plan.transpose()?;
        let (events, number) = (self.events.clone(), self.number);
        let server = Server::start(move |output| {
            let _ = events.send(Event::Server(number, output));
        });
        // Without the process the account cannot be confirmed any more.
        let server = server.inspect_err(|_| self.remember(None))?;
        Ok(Call::new(server, self.tell.clone(), plan, self.limits))
    }
    fn proceed(&mut self, step: impl FnOnce(&mut Call) -> Result<bool>) {
        match self.call.as_mut().map(step) {
            None | Some(Ok(false)) => {}
            Some(Ok(true)) => self.finish(Ok(())),
            Some(Err(e)) => self.finish(Err(e)),
        }
    }
    fn finish(&mut self, result: Result) {
        let Some(mut call) = self.call.take() else { return };
        // An account counts only when this very process has confirmed it.
        let account = call.verified.take();
        let connected = account.as_ref().filter(|_| call.plan.is_none()).map(Account::name);
        self.remember(account);
        let plans = result.map(|()| {
            let plan = call.plan.as_mut()?;
            let tested = plan.tools.as_mut().map(|t| std::mem::take(&mut t.tested)).unwrap_or_default();
            Some((std::mem::take(&mut plan.answer), tested))
        });
        (self.tell)(match plans {
            Ok(Some((answer, tested))) => decoded(&answer, &tested),
            Ok(None) => Notice::Account { name: connected.unwrap_or_default(), signed_in: true },
            Err(e) => Notice::Failed(e.0),
        });
    }
    fn cancel(&mut self) {
        if self.call.take().is_some() {
            (self.tell)(Notice::Failed("Codex request cancelled.".into()));
        }
    }
    fn remember(&self, account: Option<Account>) {
        let gone = account.is_none();
        let before =
            std::mem::replace(&mut *self.account.lock().unwrap_or_else(PoisonError::into_inner), account);
        if gone && before.is_some() {
            (self.tell)(Notice::Account { name: String::new(), signed_in: false });
        }
    }
}
fn decoded(answer: &str, tested: &BTreeMap<String, crate::Plan>) -> Notice {
    tools::decode(answer, tested).map_or_else(|e| Notice::Failed(e.0), Notice::Plans)
}

/// A request that waits for its turn.
struct Planning {
    /// The account that the user has seen and approved.
    account: Account,
    input: Value,
    tools: Option<PlanningTools>,
    thread: Option<String>,
    turn: Option<String>,
    answer: String,
}
struct Call {
    server: Server,
    tell: Tell,
    /// None when only the account is wanted.
    plan: Option<Planning>,
    limits: Limits,
    /// The request that waits for its answer, and its id.
    pending: Option<&'static str>,
    id: i64,
    deadline: Instant,
    /// When to ask once more which workspace is used.
    workspace: Option<Instant>,
    asked_again: bool,
    jammed: bool,
    signing_in: bool,
    login: Option<String>,
    verified: Option<Account>,
}
impl Call {
    fn new(server: Server, tell: Tell, plan: Option<Planning>, limits: Limits) -> Self {
        let mut call = Self {
            server,
            tell,
            plan,
            limits,
            pending: None,
            id: 0,
            deadline: Instant::now() + limits.connect,
            workspace: None,
            asked_again: false,
            jammed: false,
            signing_in: false,
            login: None,
            verified: None,
        };
        call.status("Checking your Codex sign-in…");
        let client = json!({"name": "strata_assist", "title": "Strata", "version": "2.0"});
        call.request("initialize", json!({"clientInfo": client, "capabilities": {"experimentalApi": true}}));
        call
    }
    fn status(&self, text: impl Into<String>) {
        (self.tell)(Notice::Status(text.into()));
    }
    fn request(&mut self, method: &'static str, params: Value) {
        self.id += 1;
        self.pending = Some(method);
        self.server.send(&json!({"method": method, "params": params, "id": self.id}));
    }
    fn read_account(&mut self) {
        self.request("account/read", json!({"refreshToken": false}));
    }

    fn next_check(&self) -> Instant {
        self.workspace.map_or(self.deadline, |at| at.min(self.deadline))
    }
    fn overdue(&mut self) -> Result<bool> {
        let now = Instant::now();
        if now >= self.deadline {
            if self.jammed {
                fail!("Communication with Codex failed. Please reconnect.");
            }
            if self.login.is_some() {
                fail!("ChatGPT sign-in timed out. Connect again.");
            }
            fail!("Codex timed out. Check your connection and try again.");
        }
        if self.workspace.is_some_and(|at| now >= at) {
            self.workspace = None;
            self.asked_again = true;
            self.read_account();
        }
        Ok(false)
    }

    /// Takes what the process says. True when the work is done.
    fn hear(&mut self, output: Output) -> Result<bool> {
        let line = match output {
            Output::Line(line) => line,
            Output::TooLong => fail!("Codex sent an oversized message."),
            Output::Jammed => {
                // A process that has ended does not read either, and can say why it did.
                self.deadline = self.deadline.min(Instant::now() + Duration::from_millis(500));
                self.jammed = true;
                return Ok(false);
            }
            Output::Closed(log) if self.pending == Some("initialize") => fail!("{}", startup_error(&log)),
            Output::Closed(_) => {
                fail!("Codex exited before completing the request. Check the installation and reconnect.")
            }
        };
        let message: Value = serde_json::from_slice(&line).unwrap_or(Value::Null);
        if message.as_object().is_none_or(|m| m.is_empty()) {
            fail!("Codex sent an invalid response. Check your Codex version.");
        }
        let method = message["method"].as_str().unwrap_or("");
        if message.get("id").is_none() {
            return self.notification(method, &message["params"]);
        }
        // The only thing that Codex may ask for is a planning tool, if the user agreed.
        if method == "item/tool/call" {
            return self.tool_call(&message);
        }
        if message.get("method").is_some() {
            fail!("{UNSUPPORTED}");
        }
        if crate::read::whole(&message["id"]) != Some(self.id) {
            return Ok(false);
        }
        let Some(method) = self.pending.take() else { return Ok(false) };
        if message.get("error").is_some() || !message["result"].is_object() {
            fail!(
                "{}",
                match method {
                    "thread/start" | "initialize" => NOT_ISOLATED,
                    "turn/start" => "Codex could not start the request. Check your model and plan limits.",
                    _ => "Could not verify the Codex session. Check your ChatGPT sign-in and reconnect.",
                }
            );
        }
        self.response(method, &message["result"])
    }
    fn response(&mut self, method: &str, result: &Value) -> Result<bool> {
        match method {
            "initialize" => {
                self.server.send(&json!({"method": "initialized", "params": {}}));
                self.request("config/read", json!({"includeLayers": false}));
            }
            "config/read" => {
                let config = &result["config"];
                if !is_standard(config) {
                    fail!("Codex is configured with a custom endpoint. Use the standard OpenAI provider.");
                }
                if config["forced_login_method"] == "api" {
                    fail!("This Codex configuration requires an API key. Strata needs ChatGPT sign-in.");
                }
                self.read_account();
            }
            "account/read" => return self.account(result),
            "account/login/start" => {
                let id = result["loginId"].as_str().filter(|id| !id.is_empty());
                let url = result["authUrl"].as_str().filter(|url| is_sign_in_page(url));
                let (Some(id), Some(url), true) = (id, url, result["type"] == "chatgpt") else {
                    fail!("Codex returned an invalid ChatGPT sign-in destination.")
                };
                self.login = Some(id.to_owned());
                self.deadline = Instant::now() + self.limits.sign_in;
                self.status("Finish signing in with ChatGPT in your browser…");
                (self.tell)(Notice::SignIn { url: url.to_owned() });
            }
            "thread/start" => return self.thread(result),
            "turn/start" => {
                let turn = &result["turn"];
                let Some(id) = turn["id"].as_str().filter(|id| !id.is_empty()) else {
                    fail!("Codex did not return a turn ID.")
                };
                if let Some(plan) = &mut self.plan {
                    plan.turn = Some(id.to_owned());
                }
                if ["completed", "failed", "interrupted"].iter().any(|end| turn["status"] == *end) {
                    return self.turn_ended(turn);
                }
            }
            _ => {}
        }
        Ok(false)
    }
    fn account(&mut self, result: &Value) -> Result<bool> {
        let connecting = self.plan.is_none();
        if result["account"].is_null() && connecting && !self.signing_in {
            self.signing_in = true;
            self.request("account/login/start", json!({"type": "chatgpt"}));
            return Ok(false);
        }
        if result["account"]["type"] != "chatgpt" {
            if connecting {
                fail!(
                    "Sign in to Codex with ChatGPT, then reconnect. Strata cannot use API key or other \
                     provider sessions."
                );
            }
            fail!("{RECONNECT}");
        }
        let Some(account) = Account::read(result) else {
            fail!("Codex could not identify your ChatGPT account. Sign in again.")
        };
        // A Codex that has just started can know the user before the workspace. Older ones
        // never tell it. A workspace seen earlier must not stand in for it.
        let expected = self.plan.as_ref().map(|plan| &plan.account);
        let wanted = expected.is_none_or(|account| account.workspace_id.is_some());
        if !self.asked_again && result["workspaceRouting"].is_null() && wanted {
            self.workspace = Some(Instant::now() + WORKSPACE);
            self.status("Checking your Codex workspace…");
            return Ok(false);
        }
        if expected.is_some_and(|expected| *expected != account) {
            fail!("{RECONNECT}");
        }
        self.verified = Some(account);
        let Some(plan) = &self.plan else { return Ok(true) };
        // Nothing of the user goes into the thread before Codex has confirmed that it is
        // cut off from files, commands, other tools and saved instructions.
        let params = json!({
            "cwd": self.server.folder(),
            "modelProvider": "openai",
            "ephemeral": true,
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "isolatedDynamicTools": true,
            "dynamicTools": plan.tools.as_ref().map_or_else(|| json!([]), |_| tools::definitions()),
            "environments": [],
            "baseInstructions": "You are Strata Assist. Respond with only a JSON object following the \
                                 developer instructions. Omit Markdown.",
            "developerInstructions": tools::instructions(plan.tools.is_some()),
        });
        self.request("thread/start", params);
        Ok(false)
    }
    fn thread(&mut self, result: &Value) -> Result<bool> {
        let (thread, sandbox) = (&result["thread"], &result["sandbox"]);
        let isolated = thread["ephemeral"] == true
            && result["isolatedDynamicTools"] == true
            && result["modelProvider"] == "openai"
            && result["approvalPolicy"] == "never"
            && sandbox["type"] == "readOnly"
            && sandbox["networkAccess"] == false;
        let id = thread["id"].as_str().filter(|id| !id.is_empty() && isolated);
        let (Some(id), Some(plan)) = (id, &mut self.plan) else { fail!("{NOT_ISOLATED}") };
        plan.thread = Some(id.to_owned());
        let input = plan.input.take();
        self.deadline = Instant::now() + self.limits.answer;
        self.request("turn/start", json!({"threadId": id, "input": input}));
        self.status("Codex is preparing a proposal…");
        Ok(false)
    }

    fn notification(&mut self, method: &str, params: &Value) -> Result<bool> {
        if method == "account/login/completed" {
            if self.login.is_some() && params["loginId"].as_str() == self.login.as_deref() {
                self.login = None;
                if params["success"] != true {
                    fail!("ChatGPT sign-in failed or was cancelled. Connect again.");
                }
                self.deadline = Instant::now() + self.limits.connect;
                self.read_account();
            }
            return Ok(false);
        }
        if method == "account/updated" {
            let known = self.verified.is_some() || self.workspace.is_some();
            if known && params["authMode"] != "chatgpt" {
                self.verified = None;
                fail!("{RECONNECT}");
            }
            if self.workspace.is_some() && params["reason"] == "workspaceRoutingReady" {
                self.workspace = Some(Instant::now());
            }
            return Ok(false);
        }
        let Some(plan) = &mut self.plan else { return Ok(false) };
        let same = |a: &Value, b: &Option<String>| b.is_some() && a.as_str() == b.as_deref();
        if !same(&params["threadId"], &plan.thread) || plan.turn.is_none() {
            return Ok(false);
        }
        if method == "turn/completed" {
            return self.turn_ended(&params["turn"]);
        }
        if !same(&params["turnId"], &plan.turn) {
            return Ok(false);
        }
        if method == "error" && params["willRetry"] == true {
            self.status("Codex is retrying the connection…");
        } else if method == "item/completed"
            && let Some(text) = final_answer(&params["item"])?
        {
            plan.answer = text;
        }
        Ok(false)
    }
    fn turn_ended(&mut self, turn: &Value) -> Result<bool> {
        let Some(plan) = &mut self.plan else { return Ok(false) };
        if plan.turn.is_none() || turn["id"].as_str() != plan.turn.as_deref() {
            return Ok(false);
        }
        plan.turn = None;
        if let Some(reason) = turn_error(turn) {
            if reason == RECONNECT {
                self.verified = None;
            }
            fail!("{reason}");
        }
        // Some versions put the answer only here.
        if plan.answer.is_empty() {
            for item in turn["items"].as_array().into_iter().flatten().rev() {
                if let Some(text) = final_answer(item)? {
                    plan.answer = text;
                    break;
                }
            }
        }
        if plan.answer.is_empty() {
            fail!("Codex returned no final proposal. Try a more specific request.");
        }
        Ok(true)
    }

    fn tool_call(&mut self, message: &Value) -> Result<bool> {
        let (call, id) = (&message["params"], &message["id"]);
        let ours = |plan: &&mut Planning| {
            let same =
                |key: &str, own: &Option<String>| own.is_some() && call[key].as_str() == own.as_deref();
            same("threadId", &plan.thread) && same("turnId", &plan.turn) && (id.is_string() || id.is_number())
        };
        let tools = self.plan.as_mut().filter(ours).and_then(|plan| plan.tools.as_mut());
        let Some(tools) = tools.filter(|_| self.verified.is_some()) else { fail!("{UNSUPPORTED}") };
        match tools.admit(call) {
            Ok(()) => {}
            Err(Refusal::Unsupported) => fail!("{UNSUPPORTED}"),
            Err(Refusal::OverBudget) => {
                fail!("Codex exceeded the local check budget. Try a smaller request.")
            }
        }
        let used = tools.used();
        (self.tell)(Notice::Status(format!("Checking the project for Codex · {used} of {MAX_CALLS}")));
        let result = tools.answer(call);
        self.server.send(&json!({"id": id, "result": result}));
        Ok(false)
    }
}
impl Drop for Call {
    /// Lets Codex know that nobody waits any more. The process ends after this.
    fn drop(&mut self) {
        if let Some(id) = self.login.take() {
            self.request("account/login/cancel", json!({"loginId": id}));
        } else if let Some(Planning { thread: Some(thread), turn: Some(turn), .. }) = &self.plan {
            let turn = json!({"threadId": thread, "turnId": turn});
            self.request("turn/interrupt", turn);
        }
    }
}

/// The text of a message to the user. Drafts and thoughts of the model are never used.
fn final_answer(item: &Value) -> Result<Option<String>> {
    let done = matches!(item["phase"].as_str().unwrap_or(""), "" | "final_answer");
    let text = item["text"].as_str().unwrap_or("").trim();
    if item["type"] != "agentMessage" || !done || text.is_empty() {
        return Ok(None);
    }
    if text.len() > MAX_ANSWER {
        fail!("{TOO_LONG}");
    }
    Ok(Some(text.to_owned()))
}
/// Why a turn has failed. What the service wrote about it may hold private details.
fn turn_error(turn: &Value) -> Option<&'static str> {
    let info = &turn["error"]["codexErrorInfo"];
    let status = |detail: &Value| crate::read::whole(&detail["httpStatusCode"]).filter(|n| *n != 0);
    let http = info.as_object().and_then(|kinds| kinds.values().find_map(status)).unwrap_or(0);
    Some(match (info.as_str().unwrap_or(""), http) {
        ("unauthorized", _) | (_, 401) => RECONNECT,
        ("usageLimitExceeded" | "rateLimitExceeded" | "sessionBudgetExceeded", _) | (_, 429) => {
            "Codex has reached a usage limit. Check your plan or try again later."
        }
        ("modelNotFound", _) => {
            "The configured Codex model is unavailable. Choose an available model in Codex."
        }
        ("contextWindowExceeded", _) => {
            "The proposal exceeds the Codex context limit. Select a smaller area or shorten the request."
        }
        ("badRequest", _) | (_, 400) => {
            "Codex rejected the request. Check the selected model and its input settings."
        }
        ("serverOverloaded", _) | (_, 500..) => {
            "The Codex service is temporarily unavailable. Try again later."
        }
        _ if turn["status"] != "completed" || turn["error"].is_object() => {
            "Codex did not complete the proposal. Check your connection and try again."
        }
        _ => return None,
    })
}
/// What to do when Codex does not start. Its own words can hold paths and settings.
fn startup_error(log: &[u8]) -> &'static str {
    let log = String::from_utf8_lossy(log);
    let says = |any: &[&str]| any.iter().any(|text| log.contains(text));
    if says(&["Read-only file system", "Permission denied", "unable to open database file"]) {
        "Codex needs a writable profile. Check permissions on CODEX_HOME (normally ~/.codex) and reopen \
         Strata."
    } else if says(&["config.toml"]) {
        "Codex could not load its settings. Check config.toml and try running codex in a terminal."
    } else if says(&["unexpected argument", "Unknown feature", "unrecognized subcommand"]) {
        "This Codex CLI does not support Strata's startup options. Update Codex or check STRATA_CODEX_BIN."
    } else {
        "Codex could not start its app server. Try running codex app-server in a terminal for details."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons() {
        let why = |info: Value| turn_error(&json!({"status": "failed", "error": {"codexErrorInfo": info}}));
        let http = |status: i64| why(json!({"httpConnectionFailed": {"httpStatusCode": status}})).unwrap();
        assert_eq!(why(json!("unauthorized")), Some(RECONNECT));
        assert_eq!(http(401), RECONNECT);
        for (text, end) in [
            (http(429), "try again later."),
            (http(400), "its input settings."),
            (http(503), "Try again later."),
            (http(302), "connection and try again."),
            (why(json!("sessionBudgetExceeded")).unwrap(), "try again later."),
            (why(json!("modelNotFound")).unwrap(), "available model in Codex."),
            (why(json!("contextWindowExceeded")).unwrap(), "shorten the request."),
            (why(json!("serverOverloaded")).unwrap(), "temporarily unavailable. Try again later."),
            (
                why(json!("other")).unwrap(),
                "did not complete the proposal. Check your connection and try again.",
            ),
            (
                why(Value::Null).unwrap(),
                "did not complete the proposal. Check your connection and try again.",
            ),
        ] {
            assert!(text.ends_with(end), "{text}");
        }
        assert!(turn_error(&json!({"status": "interrupted"})).is_some());
        assert!(turn_error(&json!({"status": "completed", "error": {}})).is_some());
        assert_eq!(turn_error(&json!({"status": "completed", "error": null})), None);
    }
    #[test]
    fn starts() {
        for (log, words) in [
            ("Error: /private/x: Permission denied (os error 13)", "writable profile"),
            ("Error loading /private/config.toml: key", "Check config.toml"),
            ("error: unexpected argument '--listen' found", "does not support"),
            ("", "could not start its app server"),
        ] {
            let text = startup_error(log.as_bytes());
            assert!(text.contains(words) && !text.contains("private"), "{text}");
        }
    }
}
