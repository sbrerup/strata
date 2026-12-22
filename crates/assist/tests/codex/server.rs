//! A stand-in for `codex app-server`. It checks everything that it is sent, and writes
//! down only the names of the requests. The file `scenario` in its home says how it acts.

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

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

struct Server {
    home: PathBuf,
    scenario: String,
    expected: &'static str,
    signed_in: bool,
    routing_pending: bool,
    calls: usize,
    tested: String,
}

/// Writes to a file for as long as it runs.
pub fn linger() -> ExitCode {
    let beat = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap()).join("beat");
    for _ in 0..2000 {
        std::fs::OpenOptions::new().create(true).append(true).open(&beat).unwrap().write_all(b".").unwrap();
        std::thread::sleep(Duration::from_millis(10));
    }
    ExitCode::SUCCESS
}
pub fn serve(args: &[String]) -> ExitCode {
    let home = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
    let scenario = std::fs::read_to_string(home.join("scenario")).unwrap();
    let complaint = home.join("complaint");
    std::panic::set_hook(Box::new(move |why| std::fs::write(&complaint, why.to_string()).unwrap()));
    assert_eq!(args, ARGUMENTS);
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy().to_uppercase();
        assert!(!name.starts_with("OPENAI_"), "{name} leaked");
        assert!(name != "CODEX_API_KEY" && name != "CODEX_THREAD_ID", "{name} leaked");
    }
    let folder = std::env::current_dir().unwrap();
    assert_eq!(folder.read_dir().unwrap().count(), 0);
    std::fs::write(home.join("folder"), folder.to_str().unwrap()).unwrap();
    if scenario == "read-only" {
        eprintln!(
            "Error: failed to initialize sqlite state runtime under /private/profile: Read-only file system \
             (os error 30)"
        );
        return ExitCode::FAILURE;
    }
    let mut server = Server {
        signed_in: !scenario.starts_with("browser") && scenario != "signed-out",
        routing_pending: ["delayed-workspace", "switched-late"].contains(&scenario.as_str()),
        home,
        scenario,
        expected: "initialize",
        calls: 0,
        tested: String::new(),
    };
    for line in std::io::stdin().lock().lines() {
        server.hear(&line.unwrap());
    }
    if server.scenario == "stubborn" {
        std::thread::sleep(Duration::from_secs(20));
    }
    ExitCode::SUCCESS
}
/// Nobody can write to it any more, although it still runs.
#[allow(unsafe_code)]
fn close_input() {
    #[cfg(unix)]
    use std::os::fd::{AsRawFd as _, FromRawFd, OwnedFd};
    #[cfg(windows)]
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle, OwnedHandle};
    let input = std::io::stdin();
    // SAFETY: nothing here reads the standard input after this.
    #[cfg(windows)]
    drop(unsafe { OwnedHandle::from_raw_handle(input.as_raw_handle()) });
    #[cfg(unix)]
    drop(unsafe { OwnedFd::from_raw_fd(input.as_raw_fd()) });
}
fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    // Strata does not wait for answers that it no longer needs.
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}
fn notify(method: &str, params: Value) {
    send(&json!({"method": method, "params": params}));
}
fn turn_completed(status: &str, items: Value, error: Value) {
    let turn = json!({"id": "u", "status": status, "items": items, "error": error});
    notify("turn/completed", json!({"threadId": "t", "turn": turn}));
}
fn message(phase: &str, text: &str) -> Value {
    json!({"type": "agentMessage", "id": "m", "phase": phase, "text": text})
}
fn roof(to: &str) -> Value {
    json!({"op": "replace", "from": "spruce_stairs", "to": to, "linked": true})
}

impl Server {
    fn is(&self, scenarios: &[&str]) -> bool {
        scenarios.contains(&self.scenario.as_str())
    }
    fn hear(&mut self, line: &str) {
        let heard: Value = serde_json::from_str(line).unwrap();
        assert!(heard.get("jsonrpc").is_none());
        if heard["result"].is_object() {
            return self.tool_result(&heard);
        }
        let (method, id, p) = (heard["method"].as_str().unwrap(), &heard["id"], &heard["params"]);
        let mut log =
            std::fs::OpenOptions::new().create(true).append(true).open(self.home.join("calls")).unwrap();
        writeln!(log, "{method}").unwrap();
        let reply = |result: Value| send(&json!({"id": id, "result": result}));
        if method != "turn/start" {
            assert!(!line.contains("Roof profile") && !line.contains("data:image/"));
        }
        if ["turn/interrupt", "account/login/cancel"].contains(&method) {
            return reply(json!({}));
        }
        assert_eq!(method, self.expected);
        match method {
            "initialize" => {
                assert_eq!(p["capabilities"]["experimentalApi"], true);
                self.expected = "initialized";
                if self.is(&["mute"]) {
                    return;
                }
                if self.is(&["deaf"]) {
                    close_input();
                    reply(json!({"userAgent": "stand-in"}));
                    return std::thread::sleep(Duration::from_secs(20));
                }
                reply(json!({"userAgent": "stand-in"}));
            }
            "initialized" => {
                assert!(heard.get("id").is_none());
                self.expected = "config/read";
            }
            "config/read" => {
                self.expected = "account/read";
                let other =
                    if self.is(&["custom"]) { json!("https://custom.invalid/v1") } else { Value::Null };
                let login = if self.is(&["key-only"]) { json!("api") } else { Value::Null };
                reply(json!({"config": {
                    "model_provider": "openai",
                    "chatgpt_base_url": "https://chatgpt.com/backend-api/",
                    "openai_base_url": other,
                    "forced_login_method": login,
                }}));
            }
            "account/read" => self.account(&reply),
            "account/login/start" => {
                assert_eq!(p["type"], "chatgpt");
                if self.is(&["signed-out"]) {
                    let error = json!({"code": -32000, "message": "private details"});
                    return send(&json!({"id": id, "error": error}));
                }
                self.signed_in = true;
                self.expected = "account/read";
                let host = if self.is(&["browser-elsewhere"]) {
                    "auth.openai.com.example"
                } else {
                    "auth.openai.com"
                };
                let url = format!("https://{host}/authorize?state=fake");
                reply(json!({"type": "chatgpt", "loginId": "login", "authUrl": url}));
                if !self.is(&["browser-waits"]) {
                    let success = !self.is(&["browser-declined"]);
                    let done = json!({"loginId": "login", "success": success, "error": null});
                    notify("account/login/completed", done);
                }
            }
            "thread/start" => {
                self.check_thread(p);
                self.expected = "turn/start";
                reply(json!({
                    "thread": {"id": "t", "ephemeral": true},
                    "modelProvider": "openai",
                    "isolatedDynamicTools": !self.is(&["no-isolation"]),
                    "sandbox": {"type": "readOnly", "networkAccess": false},
                    "approvalPolicy": "never",
                }));
            }
            "turn/start" => {
                self.expected = "nothing";
                self.turn(p, &reply);
            }
            _ => panic!("unexpected method"),
        }
    }
    fn account(&mut self, reply: &impl Fn(Value)) {
        self.expected = if self.signed_in { "thread/start" } else { "account/login/start" };
        let switched = self.is(&["switched"]);
        let mail = if switched { "other@example.invalid" } else { "builder@example.invalid" };
        let account = if !self.signed_in {
            Value::Null
        } else if self.is(&["api"]) {
            json!({"type": "apiKey"})
        } else {
            json!({
                "type": "chatgpt",
                "email": if self.is(&["no-email"]) { Value::Null } else { mail.into() },
                "planType": "plus",
                "workspaceName": if self.is(&["personal"]) { Value::Null } else { "Lab".into() },
            })
        };
        let user = if switched { "other-id" } else { "user-id" };
        let mut answer = json!({"requiresOpenaiAuth": true, "account": account, "userId": user});
        if self.is(&["old-version"]) {
            self.expected = "account/read";
            return reply(answer);
        }
        answer["workspaceRouting"] = Value::Null;
        if self.routing_pending || self.is(&["signed-out-meanwhile"]) {
            self.routing_pending = false;
            self.expected = "account/read";
            reply(answer);
            let mode = if self.is(&["signed-out-meanwhile"]) { Value::Null } else { "chatgpt".into() };
            return notify(
                "account/updated",
                json!({"authMode": mode, "planType": "plus", "reason": "workspaceRoutingReady"}),
            );
        }
        let other = self.is(&["switched-workspace", "switched-late"]);
        answer["workspaceRouting"] = json!({"chatgptAccountId": if other { "other-lab" } else { "lab" }});
        reply(answer);
    }
    fn check_thread(&self, p: &Value) {
        let tools = p["dynamicTools"].as_array().unwrap();
        let guide = p["developerInstructions"].as_str().unwrap();
        assert!(guide.starts_with("You plan editable changes in Strata"));
        if self.scenario.starts_with("tools-") {
            let mut names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
            names.sort_unstable();
            assert_eq!(
                names,
                [
                    "strata_check_build",
                    "strata_lookup_blocks",
                    "strata_preview_changes",
                    "strata_read_region",
                    "strata_trace_route",
                ]
            );
            assert!(tools.iter().all(|t| t["type"] == "function" && t["inputSchema"]["type"] == "object"));
            let text = p["dynamicTools"].to_string();
            for word in ["describe_step", "\"details\"", "\"detail\"", "proposal_id\",\"steps", "view_id"] {
                assert!(!text.contains(word), "{word}");
            }
            assert!(guide.contains("strata_preview_changes"));
        } else {
            assert!(tools.is_empty() && !guide.contains("strata_preview_changes"));
        }
        assert_eq!(p["cwd"], std::env::current_dir().unwrap().to_str().unwrap());
        assert!(!p["baseInstructions"].as_str().unwrap().is_empty());
        for (key, value) in [
            ("isolatedDynamicTools", json!(true)),
            ("environments", json!([])),
            ("ephemeral", json!(true)),
            ("approvalPolicy", json!("never")),
            ("sandbox", json!("read-only")),
            ("modelProvider", json!("openai")),
        ] {
            assert_eq!(p[key], value);
        }
    }
    /// The answer to a request, after a look at what came with it.
    fn plan(&self, p: &Value) -> String {
        assert_eq!(p["threadId"], "t");
        let options: Vec<_> = p.as_object().unwrap().keys().collect();
        assert_eq!(options, ["input", "threadId"]);
        let input = p["input"].as_array().unwrap();
        assert_eq!(input[0]["type"], "text");
        assert!(input[1..].iter().all(|part| part["type"] == "image"));
        let text = input[0]["text"].as_str().unwrap();
        for word in ["api_key", "authorization", "bearer ", "_token", "@example.invalid", "fake-key"] {
            assert!(!text.to_lowercase().contains(word), "{word}");
        }
        let brief: Value = serde_json::from_str(text).unwrap();
        assert!(!brief["prompt"].as_str().unwrap().trim().is_empty());
        let context = &brief["context"];
        assert!(context["parts"].as_array().unwrap().iter().any(|part| part["name"] == "Roof profile"));
        let layers = json!([["A.....B"], [".A...B."], ["..A.B.."], ["...C..."]]);
        assert_eq!(context["selectionMap"]["layers"], layers);
        let refining = brief["previous"].as_object().is_some_and(|plan| !plan.is_empty());
        if refining {
            assert!(context["previousReport"].is_object());
            assert_eq!(brief["previous"]["steps"][0]["to"], "oak_stairs");
            let url = input[1]["url"].as_str().unwrap().strip_prefix("data:image/png;base64,").unwrap();
            let png = strata_assist::picture::from_base64(url).unwrap();
            assert_eq!(png[..8], *b"\x89PNG\r\n\x1a\n");
            assert_eq!(png[16..24], [0, 0, 4, 0, 0, 0, 1, 0x86]);
        } else {
            assert_eq!(input.len(), 1);
        }
        let (title, to) = if refining { ("Pale birch", "birch_stairs") } else { ("Warm oak", "oak_stairs") };
        let mut step = roof(to);
        if self.is(&["bad-plan"]) {
            step["op"] = "unknown".into();
        }
        json!({"plans": [{"title": title, "steps": [step]}]}).to_string()
    }
    // Strata has to end what this starts.
    #[allow(clippy::zombie_processes)]
    fn turn(&mut self, p: &Value, reply: &impl Fn(Value)) {
        let text = self.plan(p);
        let last = message("final_answer", &text);
        match self.scenario.as_str() {
            "hang" | "stubborn" => return reply(json!({"turn": {"id": "u", "status": "inProgress"}})),
            "lingering" => {
                let mut child = Command::new(std::env::current_exe().unwrap());
                child.arg("--linger").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                child.spawn().unwrap();
                return reply(json!({"turn": {"id": "u", "status": "inProgress"}}));
            }
            "already-complete" => {
                return reply(json!({"turn": {"id": "u", "status": "completed", "items": [last]}}));
            }
            "no-turn" => return reply(json!({"turn": {}})),
            "exits" => std::process::exit(0),
            _ => {}
        }
        reply(json!({"turn": {"id": "u", "status": "inProgress"}}));
        match self.scenario.as_str() {
            "tools-repair" | "unrequested" => {
                self.call("read_region", json!({"part": "Roof profile"}), json!({}))
            }
            "tools-budget" | "tools-duplicate" => {
                self.call("lookup_blocks", json!({"query": "stone"}), json!({"namespace": null}));
            }
            "tools-mismatch" => self.call("read_region", json!({}), json!({"turnId": "wrong"})),
            "tools-namespace" => self.call("read_region", json!({}), json!({"namespace": 5})),
            "tools-write" => {
                self.call("apply_proposal", json!({"approve": true, "proposal_id": "fake"}), json!({}));
            }
            "tools-fake" => {
                let text = json!({"plans": [{"proposal_id": "unknown"}]}).to_string();
                turn_completed("completed", json!([message("final_answer", &text)]), Value::Null);
            }
            "oversized" => {
                let text = "x".repeat(256 * 1024 + 1);
                turn_completed("completed", json!([message("final_answer", &text)]), Value::Null);
            }
            "model-error" | "unauthorized" => {
                let info = if self.is(&["model-error"]) {
                    json!("modelNotFound")
                } else {
                    json!({"httpConnectionFailed": {"httpStatusCode": 401}})
                };
                let error = json!({"codexErrorInfo": info, "message": "private details"});
                turn_completed("failed", json!([last]), error);
            }
            "turn-items" => {
                let items = json!([message("partial_answer", "no"), last, {"type": "reasoning"}]);
                turn_completed("completed", items, Value::Null);
            }
            "partial-only" => {
                turn_completed("completed", json!([message("partial_answer", &text)]), Value::Null)
            }
            "garbage" => println!("starting"),
            "asks" => {
                send(&json!({"method": "item/commandExecution/requestApproval", "id": 7, "params": {}}))
            }
            "endless" => {
                let mut out = std::io::stdout().lock();
                while out.write_all(&[b'x'; 65536]).is_ok() {}
            }
            _ => {
                // Another turn, a retry and an earlier thought must not matter.
                let other = message("final_answer", "{\"plans\":[]}");
                notify("item/completed", json!({"threadId": "t", "turnId": "other", "item": other}));
                notify("error", json!({"threadId": "t", "turnId": "u", "willRetry": true}));
                notify(
                    "item/completed",
                    json!({"threadId": "t", "turnId": "u", "item": message("commentary", "Looking")}),
                );
                notify("item/completed", json!({"threadId": "t", "turnId": "u", "item": last}));
                turn_completed("completed", Value::Null, Value::Null);
            }
        }
    }

    fn call(&mut self, tool: &str, args: Value, extra: Value) {
        self.calls += 1;
        let id = format!("test-{}", self.calls);
        let mut params = json!({
            "threadId": "t",
            "turnId": "u",
            "callId": id,
            "tool": format!("strata_{tool}"),
            "arguments": args,
        });
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        send(&json!({"method": "item/tool/call", "id": id, "params": params}));
    }
    fn tool_result(&mut self, heard: &Value) {
        let (id, result) = (&heard["id"], &heard["result"]);
        assert_eq!(*id, format!("test-{}", self.calls).as_str());
        assert_eq!(result["contentItems"].as_array().unwrap().len(), 1);
        assert_eq!(result["contentItems"][0]["type"], "inputText");
        let text = result["contentItems"][0]["text"].as_str().unwrap();
        for word in ["fake-key", "@example.invalid", "png_base64", "output_enabled"] {
            assert!(!text.contains(word), "{word}");
        }
        match self.scenario.as_str() {
            "tools-budget" => return self.call("lookup_blocks", json!({"query": "stone"}), json!({})),
            "tools-duplicate" => {
                return self.call("lookup_blocks", json!({"query": "stone"}), json!({"callId": id}));
            }
            _ => assert_eq!(self.scenario, "tools-repair"),
        }
        assert_eq!(result["success"], ![2, 3, 8].contains(&self.calls), "{text}");
        let data: Value = serde_json::from_str(text).unwrap_or_default();
        let palette = |name: &str| data["palette"].to_string().contains(name);
        match self.calls {
            1 => {
                assert!(palette("spruce_stairs"));
                self.call("preview_changes", json!({"steps": [roof("oak_planks")]}), json!({}));
            }
            2 => {
                assert!(text.starts_with("Step 1 ") && text.contains("matching shapes"), "{text}");
                let args = json!({"steps": [roof("oak_stairs")], "views": [0]});
                self.call("preview_changes", args, json!({}));
            }
            3 => {
                assert_eq!(text, "Supply only the complete steps array.");
                self.call("lookup_blocks", json!({"query": "oak_stairs"}), json!({}));
            }
            4 => {
                assert!(data["material"] == true && data["states"]["facing"].to_string().contains("west"));
                self.call("preview_changes", json!({"steps": [roof("oak_stairs")]}), json!({}));
            }
            5 => {
                assert_eq!((&data["report"]["replaced"], &data["report"]["issues"]), (&json!(54), &json!(0)));
                assert!(data.get("plan").is_none() && data.get("next").is_none());
                self.tested = data["proposal_id"].as_str().unwrap().into();
                let args = json!({"part": "Roof profile", "proposal_id": self.tested});
                self.call("read_region", args, json!({}));
            }
            6 => {
                assert!(palette("oak_stairs"));
                self.call("check_build", json!({"proposal_id": self.tested}), json!({}));
            }
            7 => {
                assert_eq!(data["materials"]["minecraft:oak_stairs"], 54);
                self.call("read_region", json!({"details": true}), json!({}));
            }
            8 => {
                assert_eq!(text, "Furnishing details are unavailable in this planning session.");
                std::fs::write(self.home.join("repaired"), "").unwrap();
                let plan = json!({"plans": [{"title": "Verified stairs", "proposal_id": self.tested}]});
                turn_completed("completed", json!([message("final_answer", &plan.to_string())]), Value::Null);
            }
            _ => panic!("unexpected planning call"),
        }
    }
}
