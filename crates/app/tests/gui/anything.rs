//! A person who tries everything without thinking. Nothing may break, whatever opens must close
//! again, no frame may take long, and everything can be taken back and done again.

use super::{assets, part};
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use strata::gui::jobs::{FileKind, Files};
use strata::gui::{Robot, assist};
use strata_assist::codex::Request;
use strata_core::World;
use strata_core::format::{load_project, project_bytes};

pub struct Random(u64);
impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    pub fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
    fn part(&mut self) -> f32 {
        self.below(1001) as f32 / 1000.0
    }
    pub fn once_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}
const KEYS: &str = "V H B E P I K L U C O T J 1 5 9 G R X Z Y F N M W A S D Q Home Delete [ ] / Left Up \
    PageDown PageUp Alt+Left Enter Enter Tab Tab Shift+Tab Esc Esc Esc Ctrl+A Ctrl+C Ctrl+X Ctrl+V Ctrl+Z \
    Ctrl+Z Ctrl+Y Ctrl+D Ctrl+R Ctrl+G Ctrl+M Ctrl+Shift+M Ctrl+L Ctrl+K Ctrl+Shift+P F1 F2 F3 F4 F5 F6 \
    F6 F7 F11 Space Shift+Space Ctrl+S Ctrl+Shift+S Ctrl+N Ctrl+O Ctrl+Q Alt+F Alt+E Alt+B Alt+P Alt+V \
    Alt+H Backspace Ctrl+Enter Ctrl+Backspace End";
const TEXTS: [&str; 26] = [
    "12",
    "-5",
    "0",
    "1",
    "64",
    "0.5",
    "999999999999",
    "2147483647",
    "-2147483648",
    "30000000",
    "-30000000",
    "1e9",
    "NaN",
    "abc",
    "",
    "  ",
    "ß→é 東屋 \u{202e}🏠\u{0}",
    "a/b\\c:d*?\"<>|",
    "oak",
    "minecraft:stone",
    "minecraft:stone[",
    "minecraft:oak_stairs[facing=east]",
    "0 0 0; 30 2 4; 60 0 0",
    "0,0,0 9,9,9",
    "Build a house 9x7x9 and a garden",
    "line\nbreak\ttab",
];
/// The commands that the keys above do not reach.
const COMMANDS: &str = "projectDetails selectAll selectionBounds moveByOffset fillSelection shellSelection \
    replaceMaterial savedPalettes materialMix stackCopies radialCopies detailTool furnishings styleLibrary \
    waterfrontDistrict sculptTerrain resizeArchitecture modeling openAssist localAgent openParts savePart \
    siteChanges placementInstructions materialList checkBuild compareAlternatives reviewRevisions teamReview \
    constructionPhases layerGuide constructionProgress cameraSettings showGrid clientPreview showShadows \
    placementSounds reduceMotion builderTutorial about exportLitematic exportAxiom exportSelectionLitematic \
    exportSiteAxiom exportPicture insertBuild orthographic perspective isometric planeXY planeYZ planeXZ setClip \
    autoOrient connectBlocks placePairs exampleCottage exampleAssist exampleCourt exampleViaduct exampleShop";

/// One person met a problem.
static STOP: AtomicBool = AtomicBool::new(false);
/// Errors on other threads, which nobody else would hear of.
static BROKEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
pub fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let thread = std::thread::current().name().unwrap_or("").to_owned();
            if thread.is_empty() || ["work", "recovery copy", "team", "sound"].contains(&&*thread) {
                BROKEN.lock().unwrap_or_else(|e| e.into_inner()).push(format!("{thread}: {info}"));
            }
            before(info);
        }));
    });
}
/// Codex that never answers.
struct Silent;
impl assist::Client for Silent {
    fn sign_in(&self) {}
    fn ask(&self, _: Request) {}
    fn cancel(&self) {}
    fn browser_failed(&self) {}
    fn sign_out(&self) {}
    fn details(&self) -> String {
        String::new()
    }
    fn browse(&self, _: &str) -> bool {
        true
    }
}

pub struct Person {
    pub robot: Robot,
    n: Random,
    held: Vec<Key>,
    buttons: Vec<PointerButton>,
    /// What was done last, to tell when something breaks.
    done: Arc<Mutex<Vec<String>>>,
    /// The project when the history was empty.
    start: Option<Vec<u8>>,
    projects: u64,
    /// The slowest frame, and after what.
    pub slowest: (Duration, String),
    pub steps: usize,
    /// Tell about every frame that takes long.
    pub loud: bool,
}
const SLOW: Duration = Duration::from_millis(50);
impl Drop for Person {
    fn drop(&mut self) {
        if std::thread::panicking() {
            STOP.store(true, Relaxed);
            let done = self.done.lock().expect("steps");
            println!("{}, the last steps:\n{}", done[0], done[done.len().saturating_sub(60)..].join("\n"));
        }
    }
}
/// Without what is no step of its own, such as names and notes.
fn bytes(w: &World) -> Vec<u8> {
    let mut w = w.snapshot();
    (w.title, w.author, w.description) = Default::default();
    w.data_version = 0;
    for key in ["Notes", "Assist", "UnitPrices"] {
        w.extensions_mut().remove(key);
    }
    project_bytes(&w).expect("a project")
}
fn same(a: &[u8], b: &[u8], what: &str) {
    if a == b {
        return;
    }
    if let Some(folder) = std::env::var_os("STRATA_KEEP").map(PathBuf::from) {
        for (name, bytes) in [("a.strata", a), ("b.strata", b)] {
            std::fs::write(folder.join(name), bytes).expect("a file");
        }
    }
    panic!("{what}");
}
impl Person {
    pub fn new(seed: u64, folder: &Path) -> Self {
        listen();
        let mut n = Random::new(seed);
        let mut robot =
            Robot::new(assets(), n.of(&[980.0, 1366.0]), n.of(&[670.0, 768.0]), n.of(&[1.0, 1.25]));
        let mut choice = Random::new(seed + 1000);
        let folder = folder.to_owned();
        let picker = move |asked: &Files| -> Option<PathBuf> { choose(&mut choice, &folder, asked) };
        let picker = Mutex::new(picker);
        let ask = move |files: &Files| (picker.lock().expect("a picker"))(files);
        robot.ed.connect(Arc::new(ask), Arc::new(|| ()));
        robot.ed.assist.use_codex(|_| Box::new(Silent));
        let mut person = Self {
            robot,
            n,
            held: Vec::new(),
            buttons: Vec::new(),
            done: Arc::new(Mutex::new(vec![format!("seed {seed}")])),
            start: None,
            projects: 0,
            slowest: (Duration::ZERO, String::new()),
            steps: 0,
            loud: false,
        };
        person.look_at_project();
        person
    }
    fn note(&mut self, what: String) {
        let top = self.robot.ed.dialogs.top().unwrap_or("");
        self.done.lock().expect("steps").push(format!("{top}: {what}"));
    }
    /// Opening another project starts a new history.
    fn look_at_project(&mut self) {
        let ed = &self.robot.ed;
        if self.projects != ed.projects {
            self.projects = ed.projects;
            self.start = (ed.world.history.is_empty() && ed.world.active.is_none()).then(|| bytes(&ed.world));
        }
    }
    pub fn act(&mut self) {
        let r = &mut self.robot;
        match self.n.below(24) {
            0..=8 => {
                // Mostly in the dialog, sometimes behind it.
                let top = r.ed.dialogs.top();
                let open = top.and_then(|t| r.find(t)).map(|d| d.rect).filter(|_| self.n.below(5) > 0);
                let can = |name: &String| {
                    r.find(name).is_some_and(|c| {
                        c.enabled && open.is_none_or(|d| d.contains(c.rect.center())) && c.rect.is_positive()
                    })
                };
                let names: Vec<_> = r.names().into_iter().filter(can).collect();
                if !names.is_empty() {
                    let name = self.n.of(&names);
                    let rect = r.place(&name);
                    let at = if self.n.once_in(4) {
                        rect.min + rect.size() * egui::vec2(self.n.part(), self.n.part())
                    } else {
                        rect.center()
                    };
                    let button = self.n.of(&[
                        PointerButton::Primary,
                        PointerButton::Primary,
                        PointerButton::Primary,
                        PointerButton::Secondary,
                    ]);
                    self.note(format!("{button:?} on {name}"));
                    let r = &mut self.robot;
                    r.click_at(at, button);
                    match self.n.below(6) {
                        0 => r.click_at(at, button),
                        1 | 2 if r.typing() => {
                            let text = self.n.of(&TEXTS);
                            self.note(format!("types {text:?}"));
                            let r = &mut self.robot;
                            r.key("Ctrl+A");
                            r.text(text);
                            if self.n.once_in(2) {
                                r.key("Enter");
                            }
                        }
                        3 => {
                            let to =
                                at + egui::vec2(self.n.part() * 300.0 - 150.0, self.n.part() * 300.0 - 150.0);
                            self.note(format!("drags to {to}"));
                            self.robot.drag(at, to, button);
                        }
                        _ => {}
                    }
                }
            }
            9..=12 => {
                let (from, to) = (self.spot(), self.spot());
                let button =
                    self.n.of(&[PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle]);
                let drag = self.n.once_in(2);
                self.note(format!("{button:?} {from} {}", if drag { to.to_string() } else { String::new() }));
                if drag {
                    self.robot.drag(from, to, button);
                } else {
                    self.robot.click_at(from, button);
                }
            }
            13..=15 => {
                let keys: Vec<_> = KEYS.split_whitespace().collect();
                let key = self.n.of(&keys);
                self.note(format!("key {key}"));
                self.robot.key(key);
            }
            16 => {
                let all: Vec<_> = COMMANDS.split_whitespace().collect();
                let command = strata::gui::commands::find(self.n.of(&all)).expect("a command");
                if !r.ed.dialogs.any() && r.ed.play.is_none() && (command.when)(&r.ed) {
                    self.note(format!("command {}", command.id));
                    self.robot.run_command(command.id);
                }
            }
            17 => {
                let notches = self.n.below(9) as f32 - 4.0;
                self.note(format!("wheel {notches}"));
                self.robot.wheel(notches);
            }
            18 => {
                // Halves of a gesture, as when the other half went to another window.
                let button = self.n.of(&[PointerButton::Primary, PointerButton::Secondary]);
                let down = !self.buttons.contains(&button);
                self.note(format!("{button:?} {}", if down { "down" } else { "up" }));
                if down {
                    self.buttons.push(button);
                } else {
                    self.buttons.retain(|b| *b != button);
                }
                self.robot.button(button, down);
                let to = self.spot();
                self.robot.move_to(to);
            }
            19 => {
                let key = self.n.of(&[Key::W, Key::S, Key::D, Key::Space, Key::E]);
                let down = !self.held.contains(&key);
                self.note(format!("{key:?} {}", if down { "down" } else { "up" }));
                if down {
                    self.held.push(key);
                } else {
                    self.held.retain(|k| *k != key);
                }
                self.robot.key_state(key, down);
            }
            20 => {
                let mods = self.n.of(&[Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT, Modifiers::CTRL]);
                self.note(format!("holds {mods:?}"));
                self.robot.hold(mods);
            }
            21 => {
                let (x, y) = (self.n.below(4000) as f64 - 2000.0, self.n.below(2000) as f64 - 1000.0);
                self.note(format!("turns {x} {y}"));
                self.robot.turn(glam::DVec2::new(x, y));
            }
            22 => {
                let text = self.n.of(&TEXTS);
                self.note(format!("pastes {text:?}"));
                self.robot.push(Event::Paste(text.to_owned()));
                self.robot.step();
            }
            _ => match self.n.below(8) {
                0 => {
                    let (w, h) = self.n.of(&[(980.0, 670.0), (1600.0, 900.0), (300.0, 200.0), (1.0, 1.0)]);
                    let scale = self.n.of(&[1.0, 1.25, 2.0]);
                    self.note(format!("window {w} × {h} at {scale}"));
                    self.robot.resize(w, h, scale);
                    self.robot.steps(3);
                    if w < 900.0 {
                        self.robot.resize(1366.0, 768.0, scale);
                    }
                }
                1 => {
                    self.note("leaves the window".into());
                    self.robot.focus(false);
                    self.robot.focus(true);
                }
                2 => {
                    self.robot.pace = self.n.of(&[1.0 / 150.0, 1.0 / 30.0, 0.1, 0.0]);
                    self.note(format!("frames of {} s", self.robot.pace));
                }
                3 => {
                    self.note("waits".into());
                    self.robot.wait();
                }
                4 if self.loud => {
                    self.note("looks at the picture".into());
                    if self.n.once_in(8) {
                        self.robot.lose_card();
                    }
                    self.robot.picture();
                }
                _ => self.robot.steps(3),
            },
        }
        self.check();
    }
    fn spot(&mut self) -> Pos2 {
        if self.robot.ed.viewport.rect.is_none() {
            return Pos2::ZERO;
        }
        part(&self.robot, self.n.part(), self.n.part())
    }
    /// True after every step.
    fn check(&mut self) {
        self.steps += 1;
        let took = std::mem::take(&mut self.robot.longest);
        if took > self.slowest.0 {
            self.slowest = (took, self.done.lock().expect("steps").last().cloned().unwrap_or_default());
        }
        if took > SLOW && self.loud {
            let ed = &self.robot.ed;
            let tool = (ed.tools.tool().name(), ed.world.count, ed.play.is_some());
            let done = self.done.lock().expect("steps");
            let last = &done[done.len().saturating_sub(6)..];
            println!("{}: step {} took {took:?} with {tool:?}: {last:?}", done[0], self.steps);
        }
        let broken = BROKEN.lock().unwrap_or_else(|e| e.into_inner()).last().cloned();
        assert_eq!(broken, None, "on another thread");
        let ed = &mut self.robot.ed;
        ed.actions.clear();
        let w = &ed.world;
        let count: i64 = w.chunks.values().map(|c| c.count() as i64).sum();
        assert_eq!(count, w.count, "the number of blocks");
        assert!(w.chunks.iter().all(|(_, c)| c.count() > 0), "an empty section stays");
        assert!(
            w.active.is_none() || ed.tools.busy() || ed.tools.waiting(),
            "an edit is forgotten: {:?}",
            w.active.as_ref().map(|e| &e.name)
        );
        assert!(!ed.tools.waiting() || ed.dialogs.any(), "an edit waits for a question that nobody sees");
        strata_core::parts::validate_parts(&w.parts).expect("parts");
        self.look_at_project();
    }
    /// Let go of everything and close what is open. All must be as before then.
    pub fn calm(&mut self) {
        self.note("calms down".into());
        let r = &mut self.robot;
        r.pace = 1.0 / 60.0;
        std::mem::take(&mut self.held).into_iter().for_each(|k| r.key_state(k, false));
        std::mem::take(&mut self.buttons).into_iter().for_each(|b| r.button(b, false));
        r.hold(Modifiers::NONE);
        r.wait();
        for _ in 0..40 {
            r.key("Esc");
            r.steps(2);
            if r.ed.dialogs.top().is_some_and(|d| d.ends_with("ChangesDialog")) {
                r.click("Discard");
            } else if r.ed.play.is_some() && !r.ed.dialogs.any() {
                r.key("F6");
            } else if !r.ed.dialogs.any() && !r.ed.tools.busy() && !r.ed.workers.busy() {
                break;
            }
            r.wait();
        }
        r.wait();
        let ed = &r.ed;
        assert_eq!(ed.dialogs.top(), None, "a dialog stays open");
        assert!(ed.world.active.is_none() && !ed.tools.busy() && !ed.tools.waiting(), "an edit stays open");
        assert!(ed.play.is_none() && !ed.choosing && !ed.document.saving);
        self.check();
    }
    /// Everything can be taken back and done again, and what is there can be saved.
    pub fn take_back(&mut self) {
        let r = &mut self.robot;
        let end = project_bytes(&r.ed.world).expect("a project");
        let again = load_project(&end).expect("a saved project");
        same(&project_bytes(&again).expect("a project"), &end, "a saved project differs");
        let end = bytes(&r.ed.world);
        let steps = r.ed.world.history.len();
        let ahead = r.ed.world.future.len();
        while !r.ed.world.history.is_empty() {
            r.ed.undo(false);
        }
        r.steps(2);
        // Only so many steps are kept.
        if let Some(start) = self.start.as_ref().filter(|_| steps < 100) {
            same(start, &bytes(&r.ed.world), "undo does not lead back to the start");
        }
        while r.ed.world.future.len() > ahead {
            r.ed.undo(true);
        }
        r.steps(2);
        same(&end, &bytes(&r.ed.world), "redo does not lead to the same end");
    }
}
/// What the person picks in a file dialog.
fn choose(n: &mut Random, folder: &Path, asked: &Files) -> Option<PathBuf> {
    if n.once_in(4) {
        return None;
    }
    let kind = asked.filters.first().and_then(|f| f.1.first()).copied().unwrap_or("txt");
    let names = ["A", "Mühle am Bach", "東屋", "a.b", ".", "no such folder/x"];
    Some(match asked.kind {
        FileKind::Folder => folder.join(n.of(&["", "team", "none"])),
        FileKind::Save => folder.join(format!("{}.{kind}", n.of(&names))),
        FileKind::Open => {
            let all: Vec<_> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).collect();
            if all.is_empty() { folder.join("missing") } else { n.of(&all) }
        }
    })
}
/// A folder with copies of the examples, and with files that are none. `STRATA_PROJECTS` names
/// a folder with more projects.
pub fn place(large: bool) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let more = std::env::var_os("STRATA_PROJECTS").filter(|_| large).map(PathBuf::from);
    for dir in ["examples", "trials", "tutorial"].map(|d| from.join(d)).into_iter().chain(more) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let size = e.metadata().map_or(0, |m| m.len());
            let name = e.file_name().to_string_lossy().into_owned();
            let kind = name.rsplit('.').next().unwrap_or("");
            let project = ["strata", "litematic", "bp"].contains(&kind) || name.ends_with(".plan.json");
            if project && (large || size < 30_000) {
                std::fs::copy(e.path(), folder.path().join(&name)).expect("a copy");
            }
        }
    }
    for (name, bytes) in [("empty.strata", &b""[..]), ("text.litematic", b"hello"), ("odd.plan.json", b"[{")]
    {
        std::fs::write(folder.path().join(name), bytes).expect("a file");
    }
    std::fs::create_dir(folder.path().join("team")).expect("a folder");
    folder
}
/// Tells which person does not come back.
struct Watch(Arc<AtomicBool>);
impl Watch {
    fn new(seed: u64, steps: Arc<Mutex<Vec<String>>>) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let seen = done.clone();
        std::thread::spawn(move || {
            for seconds in 1.. {
                std::thread::sleep(Duration::from_secs(1));
                if seen.load(Relaxed) {
                    break;
                }
                if seconds % 30 == 0 {
                    let steps = steps.lock().expect("steps");
                    let last = steps[steps.len().saturating_sub(60)..].join("\n");
                    println!("seed {seed} works for {seconds} s after:\n{last}");
                }
            }
        });
        Self(done)
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}
fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(otherwise)
}

#[test]
fn hands_that_press_everything() {
    let examples = ["exampleCottage", "exampleShop", "exampleViaduct", "exampleCourt", "exampleMill", ""];
    std::thread::scope(|s| {
        for (seed, example) in examples.into_iter().enumerate() {
            let person = std::thread::Builder::new().name("person".into());
            let run = move || {
                let folder = place(false);
                let mut person = Person::new(seed as u64 + 1, folder.path());
                person.robot.ed.open_example(example);
                (0..200).for_each(|_| person.act());
                person.calm();
                person.take_back();
            };
            person.spawn_scoped(s, run).expect("a thread");
        }
    });
}
/// Hours of it: `STRATA_SECONDS=600 STRATA_SEED=1 cargo test --profile quick -p strata --test gui --
/// --ignored --nocapture anything::for_long`. The seeds that follow run at the same time.
#[test]
#[ignore = "takes as long as you want"]
fn for_long() {
    let end = Instant::now() + Duration::from_secs(number("STRATA_SECONDS", 60));
    let first = number("STRATA_SEED", 1);
    let only = std::env::var_os("STRATA_SEED").is_some() && number("STRATA_THREADS", 6) == 1;
    std::thread::scope(|s| {
        for worker in 0..number("STRATA_THREADS", 6) {
            let person = std::thread::Builder::new().name("person".into());
            let run = move || {
                let mut seed = first + worker * 100_000;
                while Instant::now() < end && !STOP.load(Relaxed) {
                    let folder = place(true);
                    let mut person = Person::new(seed, folder.path());
                    person.loud = true;
                    if let Some(path) = choose(&mut person.n, folder.path(), &Files::default()) {
                        person.note(format!("starts with {}", path.display()));
                        person.robot.ed.open_path(path, false);
                    }
                    let watch = Watch::new(seed, person.done.clone());
                    for _ in 0..person.n.below(12) + 1 {
                        for _ in 0..person.n.below(250) + 1 {
                            person.act();
                            if STOP.load(Relaxed) || Instant::now() > end {
                                break;
                            }
                        }
                        person.calm();
                        person.take_back();
                    }
                    drop(watch);
                    let (took, after) = &person.slowest;
                    println!("seed {seed}: {} steps, slowest {took:?} after {after}", person.steps);
                    seed += 1;
                    if only {
                        break;
                    }
                }
            };
            person.spawn_scoped(s, run).expect("a thread");
        }
    });
}
