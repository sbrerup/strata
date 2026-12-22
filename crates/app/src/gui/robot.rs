//! The whole window without a screen, for tests and pictures. A test does what a person
//! does: move the pointer, click what has a name, press keys, choose files.

use super::editor::{Editor, Frame};
use super::jobs::{FileKind, Files};
use super::keys::Held;
use super::settings::Store;
use super::stage::{Sheets, Stage};
use super::theme;
use super::widgets::{COLLECT, Named, Names};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, ViewportId};
use glam::DVec2;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_render::Gpu;

/// The length of a frame.
const STEP: f64 = 1.0 / 150.0;

pub struct Robot {
    pub ed: Editor,
    egui: egui::Context,
    stage: Option<Stage>,
    size: (u32, u32),
    scale: f32,
    time: f64,
    events: Vec<Event>,
    turned: DVec2,
    /// Letters and pictures for the card, until there is one.
    textures: egui::TexturesDelta,
    mods: Modifiers,
    down: Held,
    pub pointer: Pos2,
    files: Arc<Mutex<(VecDeque<Option<PathBuf>>, Vec<Files>)>>,
    /// How long a frame lasts, in seconds.
    pub pace: f64,
    /// The window has the keyboard.
    active: bool,
    /// The last text that went to the clipboard.
    pub copied: String,
    /// What the last card showed of the panels.
    sheets: Sheets,
    /// The longest that the window worked on one frame, without drawing.
    pub longest: std::time::Duration,
    /// Nothing moves, so the window would wait for the next input.
    pub idle: bool,
}
impl Drop for Robot {
    fn drop(&mut self) {
        self.textures.clear();
    }
}
impl Robot {
    /// A window of so many points with the sample project. Its settings stay in memory.
    pub fn new(assets: Arc<Assets>, width: f32, height: f32, scale: f32) -> Self {
        COLLECT.store(true, std::sync::atomic::Ordering::Relaxed);
        let egui = egui::Context::default();
        theme::install(&egui);
        let mut ed = Editor::new(assets, Store::default());
        ed.load(super::document::sample(), None).expect("the sample project");
        let files: Arc<Mutex<(VecDeque<Option<PathBuf>>, Vec<Files>)>> = Arc::default();
        let answers = files.clone();
        let picker = move |asked: &Files| {
            let mut files = answers.lock().expect("files");
            files.1.push(asked.clone());
            files.0.pop_front().flatten()
        };
        ed.connect(Arc::new(picker), Arc::new(|| ()));
        let mut robot = Self {
            ed,
            egui,
            stage: None,
            size: ((width * scale) as u32, (height * scale) as u32),
            scale,
            time: 0.0,
            events: Vec::new(),
            turned: DVec2::ZERO,
            textures: egui::TexturesDelta::default(),
            mods: Modifiers::NONE,
            down: Held::default(),
            pointer: Pos2::ZERO,
            files,
            pace: STEP,
            active: true,
            copied: String::new(),
            sheets: Sheets::default(),
            longest: std::time::Duration::ZERO,
            idle: false,
        };
        robot.steps(3);
        robot
    }
    fn run(&mut self, dt: f64) -> egui::FullOutput {
        self.time += dt;
        let points = Vec2::new(self.size.0 as f32, self.size.1 as f32) / self.scale;
        self.down.keep(&mut self.events);
        let mut raw = RawInput {
            screen_rect: Some(super::editor::roomy(Rect::from_min_size(Pos2::ZERO, points))),
            time: Some(self.time),
            predicted_dt: dt as f32,
            events: std::mem::take(&mut self.events),
            focused: self.active,
            max_texture_side: Some(8192),
            ..RawInput::default()
        };
        raw.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(self.scale);
        let turned = std::mem::take(&mut self.turned);
        let frame = Frame { dt, turned, maximized: true, active: self.active, ..Frame::default() };
        Names::of(&self.egui).0.lock().expect("names").clear();
        let (ed, begin) = (&mut self.ed, std::time::Instant::now());
        let mut out = self.egui.run_ui(raw, |ui| ed.frame(ui, &frame));
        self.longest = self.longest.max(begin.elapsed());
        let soon = out.viewport_output.values().any(|v| v.repaint_delay.is_zero());
        self.idle = !soon && !self.ed.moving();
        for command in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                self.copied.clone_from(text);
            }
        }
        self.textures.append(std::mem::take(&mut out.textures_delta));
        if self.stage.is_some() {
            out.textures_delta = std::mem::take(&mut self.textures);
        }
        out
    }
    /// One frame.
    pub fn step(&mut self) {
        let mut out = self.run(self.pace);
        if let Some(stage) = &mut self.stage {
            let ready = stage.prepare(&mut self.ed, &self.egui, &mut out, self.size);
            let (commands, free) = ready.take();
            stage.gpu.queue.submit([commands.finish()]);
            stage.finish(&free);
        } else {
            self.ed.look();
            self.ed.world.dirty.clear();
        }
    }
    /// The graphics card stops, and another takes over with the next picture.
    pub fn lose_card(&mut self) {
        self.sheets = self.stage.take().map_or_else(Sheets::default, Stage::into_sheets);
    }
    /// Something that happens before the next frame.
    pub fn push(&mut self, event: Event) {
        self.events.push(event);
    }
    pub fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step());
    }
    /// Give the window the keyboard or take it away.
    pub fn focus(&mut self, on: bool) {
        self.active = on;
        self.events.push(Event::WindowFocused(on));
        self.steps(2);
    }
    /// Frames until work on other threads is done and its result was taken.
    pub fn wait(&mut self) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        // A result can start more work, which may be done before the next look.
        let mut quiet = 0;
        while quiet < 2 {
            assert!(std::time::Instant::now() < end, "work on another thread does not end");
            let busy = self.ed.workers.busy();
            if busy {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            self.steps(2);
            quiet = if busy || self.ed.workers.busy() { 0 } else { quiet + 1 };
        }
    }

    /// A field has the keys.
    pub fn typing(&self) -> bool {
        self.egui.text_edit_focused()
    }
    /// The control that has the keys: its name, or an empty one, and its place.
    pub fn focused(&self) -> Option<(String, Rect)> {
        let id = self.egui.memory(|m| m.focused())?;
        let rect = self.egui.read_response(id)?.interact_rect;
        let names = Names::of(&self.egui);
        let names = names.0.lock().expect("names");
        let name = names.iter().find(|(_, n)| n.rect == rect).map(|(name, _)| name.clone());
        Some((name.unwrap_or_default(), rect))
    }
    /// The controls of the last frame.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = Names::of(&self.egui).0.lock().expect("names").keys().cloned().collect();
        names.sort_unstable();
        names
    }
    pub fn find(&self, name: &str) -> Option<Named> {
        Names::of(&self.egui).0.lock().expect("names").get(name).copied()
    }
    pub fn place(&self, name: &str) -> Rect {
        self.find(name)
            .unwrap_or_else(|| panic!("no control named {name}. There are: {:?}", self.names()))
            .rect
    }
    pub fn enabled(&self, name: &str) -> bool {
        self.find(name).is_some_and(|n| n.enabled)
    }

    pub fn move_to(&mut self, at: Pos2) {
        self.pointer = at;
        self.events.push(Event::PointerMoved(at));
        self.step();
    }
    pub fn button(&mut self, button: PointerButton, pressed: bool) {
        self.events.push(Event::PointerButton { pos: self.pointer, button, pressed, modifiers: self.mods });
        self.step();
    }
    pub fn click_at(&mut self, at: Pos2, button: PointerButton) {
        self.move_to(at);
        self.button(button, true);
        self.button(button, false);
        // A dialog that opens needs a frame to find its place.
        self.steps(3);
    }
    /// Click a control by its name.
    pub fn click(&mut self, name: &str) {
        assert!(self.enabled(name), "{name} is missing or cannot be used now. There are: {:?}", self.names());
        self.click_at(self.place(name).center(), PointerButton::Primary);
    }
    pub fn right_click(&mut self, name: &str) {
        self.click_at(self.place(name).center(), PointerButton::Secondary);
    }
    pub fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        self.move_to(from);
        self.button(button, true);
        for i in 1..=12 {
            self.move_to(from + (to - from) * (i as f32 / 12.0));
        }
        self.button(button, false);
    }
    /// Whether the header is the title bar and has the buttons of the window, as on Windows.
    /// All these letters have a picture in the fonts that are loaded.
    pub fn can_write(&self, text: &str) -> bool {
        self.egui.fonts_mut(|f| text.chars().all(|c| f.has_glyph(&super::theme::font(13.0, 400), c)))
    }
    pub fn title_bar(&mut self, ours: bool) {
        self.ed.header.ours = ours;
        self.steps(2);
    }
    /// The window gets another size in points, or moves to a screen with another scale.
    pub fn resize(&mut self, width: f32, height: f32, scale: f32) {
        self.scale = scale;
        self.size = (((width * scale) as u32).max(1), ((height * scale) as u32).max(1));
        self.steps(2);
    }
    /// Raw movement of the mouse while it turns the view.
    pub fn turn(&mut self, counts: DVec2) {
        self.turned += counts;
        self.step();
    }
    pub fn wheel(&mut self, notches: f32) {
        self.events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: Vec2::new(0.0, notches),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: self.mods,
        });
        self.steps(30);
    }
    /// Hold these from now on.
    pub fn hold(&mut self, mods: Modifiers) {
        self.mods = mods;
        self.events.push(Event::ModifiersChanged(mods));
        self.step();
    }
    pub fn key_state(&mut self, key: Key, pressed: bool) {
        self.key_at(key, key, pressed);
    }
    /// A key of another keyboard: what is written on it, and its place on an American one.
    pub fn key_at(&mut self, key: Key, place: Key, pressed: bool) {
        let modifiers = self.mods;
        self.events.push(Event::Key { key, physical_key: Some(place), pressed, repeat: false, modifiers });
        self.step();
    }
    /// Press and release keys, such as "Ctrl+Shift+S".
    pub fn key(&mut self, keys: &str) {
        let (mods, key) = super::commands::parse(keys).unwrap_or_else(|| panic!("what is {keys}?"));
        let mods = Modifiers { command: mods.ctrl, ..mods };
        if mods != Modifiers::NONE {
            self.hold(mods);
        }
        self.key_state(key, true);
        self.key_state(key, false);
        if mods != Modifiers::NONE {
            self.hold(Modifiers::NONE);
        }
        self.step();
    }
    /// Type into the field that has the keys.
    pub fn text(&mut self, text: &str) {
        self.events.push(Event::Text(text.into()));
        self.steps(2);
    }
    /// Replace the content of a field.
    pub fn fill(&mut self, name: &str, text: &str) {
        self.click(name);
        self.key("Ctrl+A");
        self.text(text);
    }
    /// Choose a command as from its menu.
    pub fn run_command(&mut self, id: &str) {
        let c = super::commands::find(id).unwrap_or_else(|| panic!("no command {id}"));
        assert!((c.when)(&self.ed), "{id} cannot run now: {}", c.why);
        (c.run)(&mut self.ed);
        self.steps(3);
    }
    /// What the next file dialog answers. None is Cancel.
    pub fn answer_file(&mut self, path: Option<PathBuf>) {
        self.files.lock().expect("files").0.push_back(path);
    }
    /// The file dialogs that were shown, and of which kind.
    pub fn asked_files(&self) -> Vec<(FileKind, String, String)> {
        let files = self.files.lock().expect("files");
        files.1.iter().map(|f| (f.kind, f.title.clone(), f.name.clone())).collect()
    }
    /// The 3D view in points.
    pub fn view(&self) -> Rect {
        self.ed.viewport.rect.expect("a view")
    }

    /// Draw the window. None without a graphics card.
    pub fn picture(&mut self) -> Option<Picture> {
        if self.stage.is_none() {
            let (gpu, sheets) = (Gpu::headless()?, std::mem::take(&mut self.sheets));
            self.stage = Some(Stage::new(gpu, &self.ed.assets, Arc::new(|| ()), sheets));
        }
        self.wait();
        let mut out = self.run(self.pace);
        let stage = self.stage.as_mut()?;
        while stage.settle(&mut self.ed) {
            std::thread::sleep(std::time::Duration::from_millis(2));
            let mut none = egui::FullOutput::default();
            let ready = stage.prepare(&mut self.ed, &self.egui, &mut none, self.size);
            stage.gpu.queue.submit([ready.take().0.finish()]);
        }
        let ready = stage.prepare(&mut self.ed, &self.egui, &mut out, self.size);
        let (picture, free) = ready.draw(stage, self.size);
        stage.finish(&free);
        Some(picture)
    }
}
