//! Agents and an open window, as the builder and the agent see them. Each test has its own
//! folder for open projects, so nothing here meets a window that is really open.

mod window;

use glam::DVec2;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use strata_assets::{Assets, decode};
use strata_assist::live::{self, BUSY, Notice, REVIEWING, Request, Server, Snapshot};
use strata_assist::picture::from_base64;
use strata_assist::{Plan, mcp, preview};
use strata_core::parts::compare_copies;
use strata_core::{Area, Pos, World, block};
use strata_edit::Tool;
use tempfile::TempDir;
use window::{Editor, STONE, Shared, Window, cottage, count, unsaved_cottage};

fn place() -> (TempDir, Shared) {
    let folder = tempfile::tempdir().unwrap();
    let shared = Shared::new(folder.path(), Assets::without_client());
    (folder, shared)
}
/// One request, as from the command line.
#[track_caller]
fn ask(folder: &Path, tool: &str, args: Value) -> Value {
    live::call(folder, tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}
#[track_caller]
fn refused(folder: &Path, tool: &str, args: Value) -> String {
    live::call(folder, tool, &args).expect_err(tool).0
}
/// An agent keeps its MCP server running while the builder works.
struct Connection {
    to: Option<PipeWriter>,
    from: BufReader<PipeReader>,
    server: Option<JoinHandle<()>>,
}
impl Connection {
    fn new(folder: &Path, compact: bool) -> Self {
        let ((input, to), (from, output)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
        let folder = folder.to_owned();
        let options = mcp::Options { editor: true, compact, input: None, output: None };
        let serve = move || mcp::serve_in(folder, options, BufReader::new(input), output).unwrap();
        Self { to: Some(to), from: BufReader::new(from), server: Some(std::thread::spawn(serve)) }
    }
    fn send(&mut self, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        writeln!(self.to.as_mut().unwrap(), "{request}").unwrap();
        let mut reply = String::new();
        self.from.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    }
    /// The answer, or the reason for refusing one.
    fn call(&mut self, tool: &str, args: Value) -> String {
        let reply = self.send("tools/call", json!({"name": tool, "arguments": args}));
        let text = reply["error"]["message"].as_str().or(reply["result"]["content"][0]["text"].as_str());
        text.unwrap().to_owned()
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.to = None;
        let ended = self.server.take().unwrap().join();
        if !std::thread::panicking() {
            ended.unwrap();
        }
    }
}
fn sessions(folder: &Path) -> Vec<String> {
    let names = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}
fn step() -> Value {
    json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true})
}
/// The same without a selection.
fn roof() -> Value {
    json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true, "part": "Roof profile"})
}
fn pause() {
    std::thread::sleep(Duration::from_millis(30)); // File times show which window was used last.
}

#[test]
fn an_agent_proposes_and_the_builder_decides() {
    let (folder, shared) = place();
    let folder = folder.path();
    let window = Window::open(&shared);
    window.with(|e| {
        e.load(cottage());
        e.tools.choose_tool(&mut e.world, Tool::Select);
        e.select(e.world.parts.first().map(|p| p.source));
        e.edit("Unsaved work", |w| w.put(STONE, block("stone")));
    });
    assert!(window.with(|e| !e.connected && !e.review_shown), "nobody is there yet");

    let project = ask(folder, "inspect_project", json!({}));
    assert!(
        window.soon(|e| e.connected && e.notices == [Notice::Connected]),
        "the builder sees an agent join"
    );
    let current = || ask(folder, "inspect_project", json!({"summary": true}));
    let outcome = || current()["editor"]["last_review"].clone();
    let initial = project["snapshot_id"].as_str().unwrap().to_owned();
    assert!(!initial.is_empty() && current()["snapshot_id"] == initial.as_str() && outcome().is_null());
    let scene = &project["editor"];
    assert_eq!(*scene, window.with(|e| e.state()));
    assert_eq!((&scene["tool"], &scene["block"]), (&json!("Select"), &json!("minecraft:grass_block")));
    assert_eq!((scene["hotbar"].as_array().unwrap().len(), &scene["plane"]["level"]), (9, &json!(0)));
    assert!(refused(folder, "read_region", json!({"pixels": [[10, 10]]})).contains("view_id"));
    let selection = window.with(|e| e.world.selection);
    let bounds = |a: Area| json!([a.lo.to_array(), a.hi.to_array()]);
    let selected = bounds(selection.unwrap());
    assert_eq!((&project["live"], &project["blocks"]), (&json!(true), &json!(274)));
    assert_eq!((&project["output_enabled"], &project["selection"]), (&json!(false), &selected));
    ask(folder, "query_selection", json!({"area": project["bounds"]}));
    assert_eq!(window.with(|e| e.world.selection), selection, "a query cannot select");
    let write = refused(folder, "apply_proposal", json!({"proposal_id": "fake", "approve": true}));
    assert!(write.contains("Only the builder can apply a live proposal."), "{write}");
    refused(folder, "query_selection", json!({"select": true}));
    let flags = ["--editor", "--output", "disabled.strata"].map(Into::into);
    assert!(mcp::options(&flags).is_err());

    window.with(|e| e.world.begin("in flight"));
    assert_eq!(refused(folder, "inspect_project", json!({})), BUSY, "no partial strokes");
    window.with(|e| {
        e.world.cancel();
        e.dialog = true;
    });
    assert_eq!(refused(folder, "lookup_blocks", json!({"query": "stone"})), BUSY);
    window.with(|e| e.dialog = false);

    let plain = window.with(|e| World { selection: None, ..e.world.snapshot() });
    let propose = || {
        let args = json!({"steps": [step()], "snapshot_id": current()["snapshot_id"]});
        let result = ask(folder, "preview_changes", args);
        assert_eq!(result["report"]["replaced"], 54);
        assert!(window.soon(|e| e.review_shown && e.world.history.len() == 1), "it waits for the builder");
        assert_eq!(result["plan"]["steps"][0]["area"], selected);
        let again = preview(&plain, &Plan::read(&result["plan"]).unwrap()).unwrap();
        assert_eq!(again.report, result["report"], "the plan no longer needs the selection");
        result["proposal_id"].as_str().unwrap().to_owned()
    };
    let stale = |snapshot: &str| {
        let error = refused(folder, "preview_changes", json!({"snapshot_id": snapshot, "steps": [step()]}));
        assert!(error.contains("snapshot expired"), "{error}");
    };
    let id = propose();
    stale("wrong");
    assert_eq!(current()["pending_proposal_id"], id.as_str(), "a wrong snapshot leaves the draft alone");
    let before = window.with(|e| e.world.revision);
    let mut agent = Connection::new(folder, true);
    let mut full = Connection::new(folder, false);
    for connection in [&mut agent, &mut full] {
        let tools = connection.send("tools/list", json!({})).to_string();
        assert!(tools.contains("inspect_project") && !tools.contains("apply_proposal"));
        let pending = json!({"proposal_id": id});
        assert_eq!(connection.call("read_region", pending.clone()), "Start with inspect_project.");
        assert!(connection.call("inspect_project", json!({"summary": true})).contains(&id));
        assert!(connection.call("inspect_project", pending).contains("oak_stairs"));
        let apply = json!({"proposal_id": id, "approve": true});
        assert_eq!(connection.call("apply_proposal", apply), "Unknown tool");
        assert_eq!(window.with(|e| e.world.revision), before);
    }
    assert!(full.call("query_selection", json!({"proposal_id": id})).contains("oak_stairs"));

    window.with(|e| e.review(false, false)).unwrap();
    assert!(window.soon(|e| !e.review_shown) && window.with(|e| e.world.revision) == before);
    assert_eq!(outcome(), json!({"proposal_id": id, "outcome": "not_applied"}));
    assert_eq!(current()["snapshot_id"], initial.as_str(), "nothing changed");
    refused(folder, "inspect_project", json!({"proposal_id": id}));

    let id = propose();
    window.with(|e| e.select(Some(e.world.bounds())));
    assert!(window.soon(|e| !e.review_shown), "a new selection expires the review");
    window.with(move |e| e.select(selection));
    assert!(window.with(|e| e.review(true, false)).unwrap_err().0.contains("proposal expired"));
    let error = refused(folder, "inspect_project", json!({"proposal_id": id}));
    assert!(error.contains("expired"), "the old selection does not bring it back");
    assert_ne!(current()["snapshot_id"], initial.as_str());
    assert_eq!(outcome(), json!({"proposal_id": id, "outcome": "expired"}), "not the same as discarded");
    stale(&initial);

    let snapshot = current()["snapshot_id"].as_str().unwrap().to_owned();
    let id = propose();
    assert_eq!(window.with(|e| e.review(true, false)), Ok(54));
    let applied = json!({
        "proposal_id": id, "outcome": "applied", "current_revision": true, "revised": false, "steps": 1,
        "replaced": 54, "added": 0, "removed": 0, "blocks": 274,
    });
    assert_eq!(outcome(), applied, "exact counts");
    stale(&snapshot);
    let done = window.with(|e| {
        let links = compare_copies(&e.world, &e.world.parts[0], true).unwrap().total();
        (e.world.history.len(), e.world.count, count(&e.world, "oak_stairs"), links)
    });
    assert_eq!(done, (2, 274, 54, 0), "one step of undo, with the links");
    window.with(Editor::undo);
    assert_eq!((window.with(|e| e.world.revision), &outcome()["current_revision"]), (before, &json!(false)));
    let kept = window.with(|e| (e.world.get(STONE), count(&e.world, "spruce_stairs")));
    assert_eq!(kept, (block("stone"), 54), "undo takes back the proposal only");

    let id = propose();
    assert_eq!(window.with(|e| e.review(true, true)), Ok(6));
    let partial = outcome();
    let told = ["proposal_id", "outcome", "current_revision", "revised", "replaced"].map(|k| &partial[k]);
    assert_eq!(told, [&json!(id), &json!("applied"), &json!(true), &json!(true), &json!(6)]);
    assert!(partial.get("plan").is_none(), "the agent never sees what the builder made of its plan");
    assert_eq!(window.with(|e| count(&e.world, "oak_stairs")), 6);
    window.with(Editor::undo);

    window.with(|e| e.allow(false));
    assert!(refused(folder, "inspect_project", json!({})).contains("Let agents connect"));
    assert!(window.with(|e| !e.connected) && sessions(folder).is_empty());
    window.with(|e| e.allow(true));
    assert!(outcome().is_null(), "a new session knows nothing of the last one");
    agent.call("inspect_project", json!({"summary": true}));
    propose();
    window.with(|e| e.load(World::default()));
    assert!(window.with(|e| !e.review_shown && !e.connected), "another project starts afresh");
    let stone = json!({"block": "stone"});
    let gone = "This project is no longer open. The builder may have switched projects or closed Strata. Start \
                again with inspect_project.";
    assert_eq!(agent.call("read_region", stone.clone()), gone);
    assert!(agent.call("inspect_project", json!({"summary": true})).contains("Untitled"));
    assert!(!agent.call("read_region", stone).contains("inspect_project"), "it follows by looking");
}

#[test]
fn agents_find_the_window_that_was_used_last() {
    let (folder, shared) = place();
    let folder = folder.path();
    let title = || ask(folder, "inspect_project", json!({"summary": true}))["title"].clone();
    let e = Window::open(&shared);
    e.with(|e| e.load(cottage()));
    assert_eq!((sessions(folder).len(), title()), (1, json!("Gabled Cottage")), "one name for each window");

    // A crash leaves a name that nothing answers, here as the newest.
    pause();
    let leftover = format!("strata-{}", "a".repeat(32));
    std::fs::write(folder.join(&leftover), "").unwrap();
    std::fs::write(folder.join("notes.txt"), "Something else").unwrap();
    assert_eq!(title(), "Gabled Cottage", "agents pass over a crash");
    e.with(|e| e.load(cottage()));
    let clean = (0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        !sessions(folder).contains(&leftover)
    });
    assert!(clean && sessions(folder).len() == 2, "the next session clears it away, and nothing else");
    std::fs::remove_file(folder.join("notes.txt")).unwrap();

    let mut agent = Connection::new(folder, true);
    let (summary, roof) = (json!({"summary": true}), json!({"part": "Roof profile"}));
    assert!(agent.call("inspect_project", summary.clone()).contains("Gabled Cottage"));
    pause();
    let other = Window::open(&shared);
    assert_eq!((sessions(folder).len(), title()), (2, json!("Untitled")));
    assert!(
        agent.call("read_region", roof.clone()).contains("spruce_stairs"),
        "it stays until it looks again"
    );
    assert!(agent.call("inspect_project", summary).contains("Untitled"));
    assert!(!agent.call("read_region", roof).contains("spruce_stairs"));
    pause();
    e.with(Editor::activate);
    assert_eq!(title(), "Gabled Cottage");

    // The choice covers every window, also one in the background and later ones.
    e.with(|e| e.allow(false));
    assert_eq!(sessions(folder).len(), 1);
    let off = "The builder turned off Let agents connect under Plan → Local agent in Strata.";
    assert_eq!(refused(folder, "inspect_project", json!({})), off);
    assert_eq!(agent.call("read_region", json!({"block": "stone"})), off);
    assert!(other.with(|o| !o.connected || o.notices.len() == 1), "a refusal is not a visit");
    let closed = || {
        let error = refused(folder, "inspect_project", json!({}));
        assert!(sessions(folder).is_empty() && error.contains("Let agents connect"), "{error}");
        assert!(error.starts_with("Strata has no project open to agents. "));
    };
    other.with(Editor::activate);
    closed();
    e.with(|e| e.load(cottage()));
    other.with(|o| o.load(World::default()));
    closed();
    other.with(|o| o.allow(true));
    assert_eq!((sessions(folder).len(), title()), (1, json!("Untitled")));
    pause();
    e.with(Editor::activate);
    assert_eq!((sessions(folder).len(), title()), (2, json!("Gabled Cottage")));
    drop((agent, e, other));
    closed();
}

#[test]
fn a_picture_and_the_blocks_in_it() {
    let (folder, shared) = place();
    let folder = folder.path();
    let window = Window::open(&shared);
    window.with(|e| {
        unsaved_cottage(e);
        // Close and almost level, so that house, ground and sky all show.
        let (bounds, planes) = (e.world.bounds(), e.tools.planes);
        let camera = &mut e.tools.camera;
        camera.fit(bounds, None, &planes, true);
        (camera.pitch, camera.distance) = (0.2, camera.distance * 0.75);
    });
    let (camera, revision) = window.with(|e| (e.tools.camera, e.world.revision));
    let shot = || {
        let shot = ask(folder, "render_view", json!({"viewport": true}));
        let png = decode(&from_base64(shot["png_base64"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!((&shot["width"], &shot["height"]), (&json!(png.width), &json!(png.height)));
        assert_eq!(shot["viewport"], true);
        let id = shot["view_id"].as_str().unwrap().to_owned();
        assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
        (id, png)
    };
    let (id, png) = shot();
    assert_eq!(png, window.with(|e| e.picture()), "exactly what the builder sees");
    let pixels: Vec<[u32; 2]> =
        (1..6).flat_map(|y| (1..6).map(move |x| [400 * x / 6, 300 * y / 6])).collect();
    let pick = |id: &str, pixels: &[[u32; 2]]| {
        live::call(folder, "read_region", &json!({"view_id": id, "pixels": pixels}))
    };
    let agrees = |pixels: &[[u32; 2]], cells: &Value, scale: f64| {
        let (mut solids, mut links, mut planes, mut misses) = (0, 0, 0, 0);
        assert_eq!(cells.as_array().unwrap().len(), pixels.len());
        for (pixel, cell) in pixels.iter().zip(cells.as_array().unwrap()) {
            assert_eq!(cell["pixel"], json!(pixel));
            let on_screen = (DVec2::new(pixel[0].into(), pixel[1].into()) + 0.5) * scale;
            match window.with(move |e| (e.aim(on_screen.floor()), e.world.clone())) {
                (None, _) => {}
                (Some(Some(hit)), world) if hit.on_block() => {
                    solids += 1;
                    links += usize::from(cell.get("link").is_some());
                    assert_eq!(cell["at"], json!(hit.cell.to_array()));
                    assert_eq!(cell["normal"], json!(hit.normal.to_array()));
                    let name = format!("minecraft:{}", cell["state"].as_str().unwrap());
                    assert_eq!(block(&name), world.get(hit.cell));
                }
                (Some(Some(hit)), _) => {
                    planes += 1;
                    assert_eq!(*cell, json!({"pixel": pixel, "plane": hit.cell.to_array()}));
                }
                (Some(None), _) => {
                    misses += 1;
                    assert_eq!(*cell, json!({"pixel": pixel}));
                }
            }
        }
        (solids, links, planes, misses)
    };
    let (solids, links, planes, misses) = agrees(&pixels, &pick(&id, &pixels).unwrap()["cells"], 1.0);
    assert!(solids > 5 && links > 0 && planes > 0 && misses > 0, "{solids} {links} {planes} {misses}");
    let left = window.with(|e| (e.tools.camera, e.world.revision, e.world.selection));
    assert_eq!(left, (camera, revision, None), "looking changes nothing");

    let outside = pick(&id, &[[10, 10], [400, 300]]).unwrap_err().0;
    assert_eq!(outside, "Pixel outside the 400×300 viewport PNG.");
    let expired = "The editor view changed or expired. Request render_view with viewport=true again.";
    assert_eq!(pick("0", &pixels).unwrap_err().0, expired);
    let moved: [fn(&mut Editor); 7] = [
        |e| e.tools.camera.target.x += 2.0,
        |e| e.tools.camera.size.x += 1.0,
        |e| e.tools.planes.set_depth(3),
        |e| e.tools.planes.cut = true,
        |e| e.tools.settings.show_site = false,
        |e| e.night = true,
        |e| e.select(Some(Area::at(Pos::ZERO))),
    ];
    for change in moved {
        let (id, _) = shot();
        assert!(pick(&id, &pixels).is_ok());
        window.with(change);
        assert_eq!(pick(&id, &pixels).unwrap_err().0, expired);
    }
    let (id, _) = shot();
    let cut = pick(&id, &pixels).unwrap();
    assert!(cut["cells"].as_array().unwrap().iter().all(|c| c["at"][1].as_i64().unwrap_or(0) <= 3));
    agrees(&pixels, &cut["cells"], 1.0);

    // Batches can pick as well.
    let batch = json!({"queries": [{"tool": "read_region", "view_id": id, "pixels": [[200, 150]]}]});
    let batch = ask(folder, "batch", batch);
    assert_eq!(batch["results"][0]["cells"][0], pick(&id, &[[200, 150]]).unwrap()["cells"][0]);

    // A large view is made smaller, and picks still agree.
    window.with(|e| e.tools.camera.size = DVec2::new(1600.0, 1125.0));
    let (id, png) = shot();
    assert_eq!((png.width, png.height), (1280, 900));
    let pixels = [[640, 450], [500, 500], [901, 333], [3, 896]];
    agrees(&pixels, &pick(&id, &pixels).unwrap()["cells"], 1.25);
    let alone = refused(folder, "render_view", json!({"viewport": true, "views": [1]}));
    assert_eq!(alone, "Use viewport=true alone to view the open project. Use views for a draft.");
}

#[test]
fn pictures_use_the_current_resource_pack() {
    let (folder, shared) = place();
    let window = Window::open(&shared);
    window.with(unsaved_cottage);
    // The stone block gets a cyan texture with a hole. The builder may switch packs between
    // two calls of an agent.
    let mut texture = strata_core::format::Picture::new(16, 16);
    for (i, pixel) in texture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let hole = (6..10).contains(&(i % 16)) && (6..10).contains(&(i / 16));
        *pixel = if hole { [0; 4] } else { [0, 255, 255, 255] };
    }
    let pack = folder.path().join("local pack.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&pack).unwrap());
    let files = [
        ("pack.mcmeta", b"{}".to_vec()),
        ("assets/minecraft/textures/block/stone.png", texture.png().unwrap()),
    ];
    for (name, bytes) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
    let args = json!({"area": [[-2, 0, 0], [-2, 0, 0]], "views": ["south"]});
    let hole = || {
        let mut query = args.clone();
        query["pixels"] = json!([[250, 320], [420, 320]]);
        let cells = ask(folder.path(), "render_view", query)["cells"].take();
        assert_eq!(cells[0]["state"], "stone");
        cells[1].get("at").is_none()
    };
    assert!(!hole(), "solid before");
    shared.assets.set_pack(Some(&pack)).unwrap();
    let report = ask(folder.path(), "render_view", args.clone());
    let png = decode(&from_base64(report["png_base64"].as_str().unwrap()).unwrap()).unwrap();
    let at = |x: usize, y: usize| &png.rgba[(y * png.width as usize + x) * 4..][..4];
    let cyan = at(250, 320);
    assert!(cyan[0] < 5 && cyan[1] > 150 && cyan[2] > 150, "{cyan:?}");
    assert_eq!(at(420, 320), at(0, 0), "through the hole");
    assert!(!report.to_string().contains("local pack") && hole());
    shared.assets.set_pack(None).unwrap();
    assert!(!hole(), "solid again");
}

/// What an old or a foreign client sends and gets.
#[cfg(windows)]
fn raw(session: &str) -> std::io::Result<std::fs::File> {
    std::fs::File::options().read(true).write(true).open(format!(r"\\.\pipe\{session}"))
}
#[cfg(unix)]
fn raw(session: &str) -> std::io::Result<std::os::unix::net::UnixStream> {
    std::os::unix::net::UnixStream::connect(std::env::temp_dir().join(session))
}
fn exchange(session: &str, request: &[u8]) -> String {
    let mut stream = raw(session).unwrap();
    let mut reply = String::new();
    if stream.write_all(request).is_ok() {
        // An end without a last word is a closed connection.
        let _ = std::io::Read::read_to_string(&mut stream, &mut reply);
    }
    reply
}

#[test]
fn the_wire_keeps_its_format() {
    let (folder, shared) = place();
    let window = Window::open(&shared);
    let session = live::open_session(folder.path()).unwrap();
    assert!(session.len() == 39 && session[7..].bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert_eq!(sessions(folder.path()), std::slice::from_ref(&session));
    assert_eq!(std::fs::metadata(folder.path().join(&session)).unwrap().len(), 0);
    let invalid = "{\"error\":\"Invalid local session request.\"}\n";
    for bad in
        ["\n", "{}\n", "[]\n", "nonsense\n", "{\"name\":\"batch\",\"arguments\":[]}\n", "{\"name\":\"x\"}\n"]
    {
        assert_eq!(exchange(&session, bad.as_bytes()), invalid, "{bad}");
    }
    assert_eq!(
        exchange(&session, b"{\"arguments\":{},\"name\":5}\n"),
        "{\"error\":\"Unknown or unavailable tool: . Run strata --agent help.\"}\n"
    );
    assert!(window.with(|e| !e.connected), "nobody has read anything");
    let looked = exchange(&session, b"{\"arguments\":{\"query\":\"air\"},\"name\":\"lookup_blocks\"}\nmore");
    assert!(looked.starts_with("{\"result\":{") && looked.ends_with("}\n"), "{looked}");
    assert!(window.soon(|e| e.connected));
    let mut long = br#"{"arguments":{"query":""#.to_vec();
    long.resize(1024 * 1024 + 70_000, b'a');
    assert_eq!(exchange(&session, &long), "", "too long without an end");
    let query = "a".repeat(1024 * 1024);
    let long = refused(folder.path(), "lookup_blocks", json!({"query": query}));
    assert_eq!(long, "Request exceeds one MiB.");
}

#[test]
fn many_clients_take_turns() {
    let (folder, shared) = place();
    let window = Window::open(&shared);
    window.with(unsaved_cottage);
    let session = live::open_session(folder.path()).unwrap();
    // More than eight at a time, yet nobody finds the door locked.
    let seen = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                for _ in 0..15 {
                    let answer = live::call_session(&session, "inspect_project", &json!({"summary": true}));
                    assert_eq!(answer.unwrap()["blocks"], 274);
                    seen.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    assert_eq!(seen.into_inner(), 90);
    // Eight silent connections fill it. The ninth ends at once, and then there is room again.
    let mut silent: Vec<_> = (0..8).map(|_| raw(&session).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(exchange(&session, b"{\"arguments\":{},\"name\":\"inspect_project\"}\n"), "");
    // Unless somebody leaves just then.
    let leaves = silent.pop();
    let answer = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(leaves);
        });
        live::call_session(&session, "inspect_project", &json!({"summary": true}))
    });
    assert_eq!(answer.unwrap()["blocks"], 274);
    silent.clear();
    let free = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(5));
        live::call_session(&session, "inspect_project", &json!({"summary": true})).is_ok()
    });
    assert!(free);
    // An agent in a loop is told to slow down.
    std::thread::sleep(Duration::from_millis(1000));
    let lookup = json!({"query": "air"});
    let calls = (0..125).map(|_| live::call_session(&session, "lookup_blocks", &lookup));
    let refusals: Vec<_> = calls.filter_map(Result::err).collect();
    if refusals.is_empty() {
        eprintln!("Skipped: this computer is too busy for 120 calls in a second.");
    }
    assert!(refusals.iter().all(|e| e.0 == "Too many tool calls. Retry in a second."));
}

/// A server whose window does something between its answer and the tool.
struct Meddler {
    server: Arc<Mutex<Option<Server>>>,
    folder: TempDir,
}
impl Meddler {
    fn new(meddle: impl Fn(&Server) + Send + Sync + 'static) -> Self {
        let (folder, world, assets) = (tempfile::tempdir().unwrap(), cottage(), Assets::without_client());
        let server = Arc::new(Mutex::new(None::<Server>));
        let own = server.clone();
        let ask = move |request| {
            if let Request::Snapshot(reply) = request {
                reply.send(Ok(Snapshot::new(&world, assets.clone(), json!({}), None)));
                own.lock().unwrap().as_ref().map(&meddle);
            }
        };
        *server.lock().unwrap() = Some(Server::start(folder.path().to_owned(), ask, |_| ()).unwrap());
        Self { server, folder }
    }
    fn with<T>(&self, f: impl FnOnce(&mut Server) -> T) -> T {
        f(self.server.lock().unwrap().as_mut().unwrap())
    }
}

#[test]
fn a_change_during_a_call_expires_its_draft() {
    let meddler = Meddler::new(Server::changed);
    let folder = meddler.folder.path();
    let error = refused(folder, "preview_changes", json!({"steps": [roof()]}));
    assert_eq!(
        error,
        "The editor snapshot expired. Inspect the current project and selection before retrying."
    );
    assert!(!meddler.with(|s| s.ready()));
    let project = ask(folder, "inspect_project", json!({}));
    assert!(project.get("pending_proposal_id").is_none() && project["editor"] == json!({}));
}

#[test]
fn a_review_during_a_call_takes_the_draft_away() {
    // The builder opens the first proposal while the agent already works on the next.
    let taken = Arc::new(AtomicUsize::new(0));
    let count = taken.clone();
    let meddler = Meddler::new(move |server| {
        if server.ready() {
            assert_eq!(server.take_proposal().unwrap().steps.len(), 1);
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    let folder = meddler.folder.path();
    let plan = json!({"steps": [roof()]});
    let first = ask(folder, "preview_changes", plan.clone())["proposal_id"].clone();
    assert!(meddler.with(|s| s.ready()));
    assert_eq!(refused(folder, "preview_changes", plan.clone()), REVIEWING);
    assert_eq!((taken.load(Ordering::Relaxed), meddler.with(|s| s.ready())), (1, false));
    assert_eq!(refused(folder, "inspect_project", json!({})), REVIEWING, "until the builder is done");
    meddler.with(|s| s.finish_review(strata_assist::live::Outcome::NotApplied));
    let project = ask(folder, "inspect_project", json!({}));
    assert_eq!(project["editor"]["last_review"], json!({"proposal_id": first, "outcome": "not_applied"}));
    assert!(project.get("pending_proposal_id").is_none());
    assert!(ask(folder, "preview_changes", plan)["proposal_id"].is_string());
}

#[test]
fn a_tool_never_makes_the_window_wait() {
    // This tool lasts until the window gives it a picture, or for ten seconds.
    let (folder, world, assets) = (tempfile::tempdir().unwrap(), cottage(), Assets::without_client());
    let (to, pictures) = channel();
    let to = Mutex::new(to);
    let ask = move |request| match request {
        Request::Snapshot(reply) => {
            reply.send(Ok(Snapshot::new(&world, assets.clone(), json!({}), None)));
        }
        Request::Viewport(reply) => drop(to.lock().unwrap().send(reply)),
    };
    let mut server = Server::start(folder.path().to_owned(), ask, |_| ()).unwrap();
    let begin = || {
        let session = live::open_session(folder.path()).unwrap();
        let look = move || live::call_session(&session, "render_view", &json!({"viewport": true}));
        (std::thread::spawn(look), pictures.recv().unwrap())
    };
    let (agent, picture) = begin();
    assert!(!server.ready() && !server.connected() && server.take_proposal().is_err());
    server.used();
    server.changed();
    server.still_current(false);
    assert!(!agent.is_finished(), "the tool went on meanwhile");
    drop(picture);
    assert_eq!(agent.join().unwrap().unwrap_err().0, BUSY);

    // Nor does another project or the end of the program.
    let ends: [fn(&mut Option<Server>); 2] = [|s| s.as_mut().unwrap().renew().unwrap(), |s| *s = None];
    for end in ends {
        let (agent, picture) = begin();
        let (started, mut open) = (std::time::Instant::now(), Some(server));
        end(&mut open);
        assert!(started.elapsed() < Duration::from_secs(8), "it waited for the tool");
        let error = agent.join().unwrap().unwrap_err().0;
        assert!(error.starts_with("Strata did not finish this answer."), "{error}");
        drop(picture);
        let Some(next) = open else { return };
        server = next;
    }
}

#[test]
fn a_folder_that_cannot_be_used_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a file");
    std::fs::write(&file, "").unwrap();
    let error = Server::start(file.join("sharing"), |_| (), |_| ()).err().unwrap().0;
    assert!(error.starts_with("Cannot write to ") && error.contains("a file"), "{error}");
    assert!(live::open_session(&file.join("sharing")).is_err());
}
