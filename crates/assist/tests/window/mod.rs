//! An editor without a screen: one thread owns the project, as in the real program, and
//! answers what the agent server asks. For the tests and for `examples/window.rs`.

use glam::DVec2;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use strata_assets::Assets;
use strata_assist::live::{BUSY, Notice, Outcome, Request, Server, Snapshot, TURNED_OFF, Viewport};
use strata_assist::{accept, preview};
use strata_core::format::{Picture, load_bytes};
use strata_core::survey::survey;
use strata_core::{Area, Id, Pos, Result, World, block};
use strata_edit::pick::{Hit, Scene};
use strata_edit::{Event, Mods, ToolState};

pub fn cottage() -> World {
    load_bytes(include_bytes!("../data/Gabled Cottage.strata")).unwrap()
}
/// Where the work that the builder has not saved yet is.
pub const STONE: Pos = Pos::new(-2, 0, 0);

/// How many blocks of one kind there are, in any state.
pub fn count(w: &World, short: &str) -> usize {
    let mut n = 0;
    w.visit(w.bounds(), |_, id| n += usize::from(id.short() == short));
    n
}

enum Message {
    Ask(Request),
    Tell(Notice),
    Do(Box<dyn FnOnce(&mut Editor) + Send>),
    Close,
}

/// What is true for all windows of one builder.
#[derive(Clone)]
pub struct Shared {
    pub folder: PathBuf,
    /// "Let agents connect".
    pub allowed: Arc<AtomicBool>,
    pub assets: Arc<Assets>,
}
impl Shared {
    pub fn new(folder: &Path, assets: Arc<Assets>) -> Self {
        Self { folder: folder.to_owned(), allowed: Arc::new(AtomicBool::new(true)), assets }
    }
}

pub struct Editor {
    shared: Shared,
    pub world: World,
    pub tools: ToolState,
    pub night: bool,
    /// A dialog is open, or Play is on.
    pub dialog: bool,
    pub server: Option<Server>,
    /// How often an agent was shown the project.
    pub looks: usize,
    /// Everything the server told, and what the interface shows of it.
    pub notices: Vec<Notice>,
    pub connected: bool,
    pub review_shown: bool,
    /// The revision that the last applied proposal made.
    applied: Option<i64>,
    to: Sender<Message>,
}
impl Editor {
    pub fn load(&mut self, world: World) {
        self.world = world;
        let look = self.shared.assets.look();
        self.tools.open(&mut self.world, &|id, show| show(&look.model(id).pick));
        (self.connected, self.review_shown, self.applied) = (false, false, None);
        if let Some(server) = &mut self.server {
            server.renew().unwrap();
        }
    }
    /// Starts or ends sharing as the builder chose, maybe in another window.
    fn follow(&mut self) {
        let allowed = self.shared.allowed.load(Ordering::Relaxed);
        if allowed == self.server.is_some() {
            return;
        }
        (self.connected, self.review_shown) = (false, false);
        self.server = None;
        if allowed {
            let (ask, tell) = (Mutex::new(self.to.clone()), Mutex::new(self.to.clone()));
            let ask = move |request| drop(ask.lock().unwrap().send(Message::Ask(request)));
            let tell = move |notice| drop(tell.lock().unwrap().send(Message::Tell(notice)));
            self.server = Some(Server::start(self.shared.folder.clone(), ask, tell).unwrap());
        }
    }
    /// The window comes to the front.
    pub fn activate(&mut self) {
        self.follow();
        if let Some(server) = &self.server {
            server.used();
        }
    }
    pub fn allow(&mut self, on: bool) {
        self.shared.allowed.store(on, Ordering::Relaxed);
        self.follow();
    }
    fn changed(&self) {
        if let Some(server) = &self.server {
            server.changed();
            server.still_current(self.applied == Some(self.world.revision));
        }
    }
    pub fn edit(&mut self, name: &str, change: impl FnOnce(&mut World) -> Result) {
        self.world.edit(name, change).unwrap();
        self.changed();
    }
    pub fn select(&mut self, area: Option<Area>) {
        self.world.selection = area;
        self.changed();
    }
    pub fn undo(&mut self) {
        self.world.undo().unwrap();
        self.changed();
    }
    /// The builder opens the review and applies the proposal or closes it. `source_only`
    /// leaves the linked copies alone. Returns the number of replaced blocks.
    pub fn review(&mut self, apply: bool, source_only: bool) -> Result<i64> {
        let server = self.server.as_ref().expect("sharing is on");
        let mut plan = server.take_proposal()?;
        self.review_shown = false;
        if source_only {
            plan.steps.iter_mut().for_each(|step| step["linked"] = false.into());
        }
        let result = preview(&self.world, &plan)?;
        if !apply {
            server.finish_review(Outcome::NotApplied);
            return Ok(0);
        }
        self.world.begin(&format!("Assist · {}", plan.title.as_deref().unwrap_or_default()));
        accept(&mut self.world, &result)?;
        assert!(self.world.commit());
        let (steps, report) = (plan.steps.len(), result.report.clone());
        self.applied = Some(self.world.revision);
        self.changed();
        let server = self.server.as_ref().expect("sharing is on");
        server.finish_review(Outcome::Applied { revised: source_only, steps, report });
        Ok(result.report["replaced"].as_i64().unwrap_or(0))
    }

    /// The `editor` part of `inspect_project`.
    pub fn state(&self) -> Value {
        let (t, name) = (&self.tools, |id: Id| id.name());
        let mut state = json!({
            "tool": t.tool().name(),
            "block": name(t.settings.selected),
            "hotbar": t.hotbar.map(name),
            "plane": {"axis": t.planes.letter().to_lowercase().to_string(), "level": t.planes.depth()},
            "night": self.night,
            "terrain_visible": t.settings.show_site,
        });
        if t.planes.cut {
            state["cut_y"] = t.planes.origin.y.into();
        }
        state
    }
    fn snapshot(&self) -> Result<Snapshot> {
        if !self.shared.allowed.load(Ordering::Relaxed) {
            return Err(strata_core::Error::new(TURNED_OFF));
        }
        if self.world.active.is_some() || self.dialog {
            return Err(strata_core::Error::new(BUSY));
        }
        let view = self.tools.camera.view(&self.tools.planes);
        Ok(Snapshot::new(&self.world, self.shared.assets.clone(), self.state(), Some(view)))
    }
    /// Every pixel shows the block that a click there would hit.
    pub fn picture(&self) -> Picture {
        let (view, look) = (self.tools.camera.view(&self.tools.planes), self.shared.assets.look());
        let site = survey(&self.world).unwrap().filter(|_| self.tools.settings.show_site);
        let boxes = |id: Id, show: &mut dyn FnMut(&[_])| show(&look.model(id).pick);
        let scene = Scene { world: &self.world, site: site.as_deref(), boxes: &boxes };
        let (bounds, ceiling) = (scene.bounds(), self.tools.planes.ceiling());
        let mut picture = Picture::new(view.size.x as u32, view.size.y as u32);
        let width = picture.width as usize;
        for (i, pixel) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let ray = view.ray(DVec2::new((i % width) as f64, (i / width) as f64));
            let hit = scene.trace(&ray, view.reach(&ray), bounds, ceiling);
            *pixel = hit.map_or([180, 200, 220, 255], |hit| {
                let light = 160 + 30 * hit.normal.dot(Pos::new(1, 2, 0));
                let color =
                    scene.block(hit.cell).name().bytes().fold(7u32, |h, b| h.wrapping_mul(31) ^ u32::from(b));
                [color as u8 / 2, (color >> 8) as u8 / 2, light as u8, 255]
            });
        }
        picture
    }
    fn viewport(&self) -> Result<Viewport> {
        let (picture, planes) = (self.picture(), &self.tools.planes);
        Ok(Viewport {
            width: picture.width,
            height: picture.height,
            png: picture.png()?,
            view: self.tools.camera.view(planes),
            ceiling: planes.ceiling(),
            plane: (planes.axis, planes.depth()),
            show_site: self.tools.settings.show_site,
        })
    }
    /// What the tools of the editor have under this pixel, unless a handle covers it.
    pub fn aim(&mut self, pixel: DVec2) -> Option<Option<Hit>> {
        let look = self.shared.assets.look();
        let boxes = |id: Id, show: &mut dyn FnMut(&[_])| show(&look.model(id).pick);
        let mut review = |_: &mut World| strata_edit::Verdict::Keep;
        let mut cx = strata_edit::Context { world: &mut self.world, boxes: &boxes, review: &mut review };
        self.tools.event(&mut cx, Mods::default(), Event::Move(pixel));
        self.tools.refresh(&self.world, &boxes);
        let aim = self.tools.aim();
        aim.gizmo.is_none().then_some(aim.hit)
    }

    fn run(mut self, messages: &Receiver<Message>) {
        for message in messages {
            match message {
                Message::Ask(Request::Snapshot(reply)) => {
                    self.looks += 1;
                    reply.send(self.snapshot());
                }
                Message::Ask(Request::Viewport(reply)) => reply.send(self.viewport()),
                Message::Tell(notice) => {
                    match notice {
                        Notice::Connected => self.connected = true,
                        Notice::Ready(ready) => self.review_shown = ready,
                    }
                    self.notices.push(notice);
                }
                Message::Do(work) => work(&mut self),
                Message::Close => return,
            }
        }
    }
}

pub struct Window {
    to: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}
impl Window {
    /// With a blank project, in front of all others.
    pub fn open(shared: &Shared) -> Self {
        let (to, messages) = channel();
        let (shared, from_server) = (shared.clone(), to.clone());
        let run = move || {
            let mut tools = ToolState::default();
            tools.camera.size = DVec2::new(400.0, 300.0);
            let mut editor = Editor {
                shared,
                world: World::default(),
                tools,
                night: false,
                dialog: false,
                server: None,
                looks: 0,
                notices: Vec::new(),
                connected: false,
                review_shown: false,
                applied: None,
                to: from_server,
            };
            editor.load(World::default());
            editor.activate();
            editor.run(&messages);
        };
        let window = Self { to, thread: Some(std::thread::spawn(run)) };
        window.with(|_| ()); // It shares now.
        window
    }
    /// Does something on the thread of the window.
    pub fn with<T: Send + 'static>(&self, work: impl FnOnce(&mut Editor) -> T + Send + 'static) -> T {
        let (to, result) = channel();
        let work = move |editor: &mut Editor| drop(to.send(work(editor)));
        self.to.send(Message::Do(Box::new(work))).expect("the window is open");
        result.recv().expect("the window did it")
    }
    /// Whether something becomes true soon. What the server tells takes a moment.
    pub fn soon(&self, test: impl Fn(&Editor) -> bool + Send + Sync + 'static) -> bool {
        self.within(Duration::from_secs(5), test)
    }
    pub fn within(&self, time: Duration, test: impl Fn(&Editor) -> bool + Send + Sync + 'static) -> bool {
        let (until, test) = (Instant::now() + time, Arc::new(test));
        loop {
            let test = test.clone();
            if self.with(move |editor| test(editor)) {
                return true;
            }
            if Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.to.send(Message::Close);
        let ended = self.thread.take().map(JoinHandle::join);
        if !std::thread::panicking() {
            assert!(ended.is_some_and(|e| e.is_ok()), "the window failed");
        }
    }
}

/// The cottage with one more block that is not saved, 274 in all.
pub fn unsaved_cottage(editor: &mut Editor) {
    editor.load(cottage());
    editor.edit("Unsaved work", |w| w.put(STONE, block("stone")));
}
