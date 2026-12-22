//! The program as the user sees it: one open project and everything around it.

use super::dialog::Dialogs;
use super::document::{Document, Guard, Then};
use super::jobs::{Job, Picker, Workers};
use super::settings::Store;
use super::viewport::Viewport;
use super::widgets;
use super::{assist, blocks, chrome, details, float, play, sidebar, sound, theme, tutorial};
use egui::{Rect, Ui, UiBuilder};
use glam::DVec2;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_core::{Id, Pos, Set, World, try_block};
use strata_edit::Mark;
use strata_edit::camera::{FIELD_OF_VIEW, Mode, SENSITIVITY, SPEED};
use strata_edit::plane::Planes;
use strata_edit::{Tool, ToolState};
use strata_render::{Loose, Stats};

/// The smallest window, in points.
pub const SMALLEST: egui::Vec2 = egui::vec2(980.0, 670.0);
/// The area for everything in a window. On a tiny screen its end is cut off, so that nothing
/// is laid out with less than no room.
pub fn roomy(window: Rect) -> Rect {
    Rect::from_min_size(window.min, window.size().max(SMALLEST))
}

/// What the window knows when a frame begins.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub dt: f64,
    /// Raw movement of the mouse while it steers.
    pub turned: DVec2,
    /// For every event of this frame, the part of the frame after which it came, 0 to 1.
    pub times: Vec<f64>,
    pub maximized: bool,
    pub fullscreen: bool,
    pub active: bool,
    /// Whether the pointer is over the maximize button, and presses it.
    pub maximize: (bool, bool),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Fullscreen,
    Close,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Blocks,
    Parts,
    Assist,
}
/// A short note over the view.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    /// In the time of egui.
    pub since: Option<f64>,
    pub seconds: f64,
}
type OnPicture = Box<dyn FnOnce(&mut Editor, Option<Picture>)>;

pub struct Editor {
    pub assets: Arc<Assets>,
    pub world: World,
    /// The tool in hand, the camera, the work planes and the clipboard.
    pub tools: ToolState,
    pub document: Document,
    pub settings: Store,

    pub workers: Workers,
    pub(super) jobs: Vec<Job>,
    pub(super) picker: Picker,
    /// A file dialog of the system is open.
    pub choosing: bool,
    pub(super) guard: Option<Guard>,
    pub(super) after: Option<Then>,
    /// What waits for the project to be saved, such as closing the window.
    pub(super) after_saving: Option<Then>,
    /// Held by everything that writes a file.
    pub(super) writing: Arc<()>,
    /// Look for unsaved work of an earlier run, once no dialog is open.
    pub recover: bool,
    pub(super) pictures: Vec<OnPicture>,

    pub dialogs: Dialogs,
    /// A menu was open when this frame began, so Esc was meant for it.
    pub(super) popup_was_open: bool,
    /// The window should do this after the frame.
    pub actions: Vec<WindowAction>,
    pub(super) note: Option<Toast>,
    pub tab: Tab,

    pub grid: bool,
    pub shadows: bool,
    pub night: bool,
    pub fullscreen: bool,
    /// Counts opened projects, so late results of the one before can be dropped.
    pub projects: u64,
    /// Drawings of panels and dialogs over the build. Each owner has its own name.
    pub marks: BTreeMap<&'static str, Vec<Mark>>,
    /// The same, as see-through blocks.
    pub previews: BTreeMap<&'static str, Loose>,
    /// Everything has to be drawn again, not only `world.dirty`.
    pub(super) redraw: bool,
    pub(super) first_view: bool,
    pub viewport: Viewport,
    /// A second picture of a build, for one dialog at a time.
    pub second: Option<super::second::Second>,
    pub(super) stats: Stats,
    /// What furnishings in the view cannot show exactly.
    pub warnings: Vec<&'static str>,
    /// The block of the library or hotbar under the pointer.
    pub hovered: Option<Id>,

    pub play: Option<play::Play>,
    pub sounds: sound::Sounds,
    pub blocks: blocks::State,
    pub parts: super::parts::State,
    pub assist: assist::State,
    pub details: details::State,
    pub team: super::dialogs::team::State,
    pub tutorial: tutorial::State,

    pub(super) header: chrome::Header,
    kept: Option<Kept>,
}
/// What is written to the settings whenever it changes.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    mode: Mode,
    camera: [i32; 3],
    hotbar: [Id; 9],
    placement: [bool; 4],
}

impl Editor {
    pub fn new(assets: Arc<Assets>, settings: Store) -> Self {
        let mut tools = ToolState::default();
        let c = &mut tools.camera;
        c.sensitivity = settings.number("camera/mouseSensitivity", SENSITIVITY, c.sensitivity);
        c.speed = settings.number("camera/flightSpeed", SPEED, c.speed);
        c.field_of_view = settings.number("camera/fieldOfView", FIELD_OF_VIEW, c.field_of_view);
        let s = &mut tools.settings;
        s.auto_orient = settings.flag("placement/autoOrient", true);
        s.connect = settings.flag("placement/connect", true);
        s.pair = settings.flag("placement/pair", true);
        s.reduce_motion = settings.flag("reduceMotion", false);
        let slots = settings.list("hotbar").unwrap_or_default();
        let slots: Vec<Id> = slots.iter().filter_map(|n| try_block(n).ok()).filter(|b| !b.is_air()).collect();
        if let Ok(slots) = slots.try_into() {
            tools.hotbar = slots;
        }
        tools.settings.selected = tools.hotbar[0];
        let mut editor = Self {
            assets,
            world: World::default(),
            tools,
            document: Document::default(),
            settings,
            workers: Workers::default(),
            jobs: Vec::new(),
            picker: Arc::new(|_| None),
            choosing: false,
            guard: None,
            after: None,
            after_saving: None,
            writing: Arc::default(),
            recover: false,
            pictures: Vec::new(),
            dialogs: Dialogs::default(),
            popup_was_open: false,
            actions: Vec::new(),
            note: None,
            tab: Tab::default(),
            grid: true,
            shadows: true,
            night: false,
            fullscreen: false,
            projects: 0,
            marks: BTreeMap::new(),
            previews: BTreeMap::new(),
            redraw: true,
            first_view: true,
            viewport: Viewport::default(),
            second: None,
            stats: Stats::default(),
            warnings: Vec::new(),
            hovered: None,
            play: None,
            sounds: sound::Sounds::default(),
            blocks: blocks::State::default(),
            parts: super::parts::State::default(),
            assist: assist::State::default(),
            details: details::State::default(),
            team: super::dialogs::team::State::default(),
            tutorial: tutorial::State::default(),
            header: chrome::Header::default(),
            kept: None,
        };
        editor.tools.camera.mode = editor.stored_mode();
        editor
    }
    /// Files are chosen in this way, and finished work asks for a frame in that way.
    pub fn connect(&mut self, picker: Picker, wake: super::jobs::Waker) {
        self.picker = picker;
        self.workers.wake = wake;
    }
    /// Keep copies of unsaved work here.
    pub fn keep_copies(&mut self, folder: impl Into<PathBuf>) {
        self.guard = Some(Guard::new(folder));
    }
    pub fn window_title(&self) -> String {
        format!("{}{} — Strata", self.title(), if self.modified() { "  •" } else { "" })
    }

    /// The short message over the hotbar.
    pub fn toast_text(&self) -> Option<&str> {
        self.note.as_ref().map(|t| t.text.as_str())
    }
    /// Say something for a moment.
    pub fn toast(&mut self, text: impl Into<String>) {
        let text = text.into();
        let seconds = (1.4 + 0.032 * text.chars().count() as f64).clamp(2.1, 7.5);
        self.note = Some(Toast { text, since: None, seconds });
        (self.workers.wake)();
    }
    pub fn note(&self) -> Option<&str> {
        self.note.as_ref().map(|n| n.text.as_str())
    }
    pub fn sound(&mut self, block: Id, remove: bool) {
        sound::play(self, block, remove);
    }

    pub fn choose_tool(&mut self, tool: Tool) {
        self.with(|tools, cx| tools.choose_tool(cx.world, tool));
    }
    /// Take a block, from anywhere. It goes into the current slot.
    pub fn equip(&mut self, block: Id) {
        self.tools.equip(block);
        if matches!(self.tools.tool(), Tool::Erase | Tool::Hand | Tool::Pick) {
            self.choose_tool(Tool::Build);
        }
    }
    pub fn undo(&mut self, redo: bool) {
        self.with(|tools, cx| tools.undo(cx.world, redo));
    }
    pub fn set_mode(&mut self, mode: Mode) {
        self.with(|tools, cx| tools.set_mode(cx, mode));
    }
    pub fn set_plane(&mut self, axis: usize) {
        self.with(|tools, cx| tools.set_plane(cx, axis, false));
    }
    /// Look straight at a work plane.
    pub fn face(&mut self, axis: usize) {
        self.with(|tools, cx| tools.set_plane(cx, axis, true));
    }
    pub fn reset_view(&mut self) {
        self.set_plane(1);
        self.tools.fit(&self.world, true);
    }
    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    /// Keep in the settings what changed by a tool, a menu or the wheel.
    fn remember(&mut self) {
        let (c, s) = (&self.tools.camera, &self.tools.settings);
        let now = Kept {
            mode: c.mode,
            camera: [c.sensitivity, c.speed, c.field_of_view],
            hotbar: self.tools.hotbar,
            placement: [s.auto_orient, s.connect, s.pair, s.reduce_motion],
        };
        let Some(before) = self.kept.replace(now.clone()).filter(|b| *b != now) else { return };
        // Looking straight at a plane for a while does not change how Strata starts.
        let straight =
            now.mode == Mode::Orthographic && (c.yaw, c.pitch) == Planes::facing(self.tools.planes.axis);
        let store = &mut self.settings;
        if before.mode != now.mode && !straight {
            store.set("camera/mode", now.mode.name());
        }
        let cameras = ["camera/mouseSensitivity", "camera/flightSpeed", "camera/fieldOfView"];
        for (i, key) in cameras.into_iter().enumerate().filter(|(i, _)| before.camera[*i] != now.camera[*i]) {
            store.set(key, now.camera[i]);
        }
        if before.hotbar != now.hotbar {
            store.set("hotbar", now.hotbar.map(|b| b.name().to_owned()).to_vec());
        }
        let flags = ["placement/autoOrient", "placement/connect", "placement/pair", "reduceMotion"];
        for (i, key) in flags.into_iter().enumerate() {
            if before.placement[i] != now.placement[i] {
                store.set(key, now.placement[i]);
            }
        }
    }
    /// What must happen from time to time even when nothing is drawn.
    pub(super) fn tend(&mut self) {
        self.guard_work();
        self.settings.tick();
        if self.recover && !self.dialogs.any() {
            self.recover = false;
            self.offer_recovery();
        }
    }
    pub(super) fn tend_due(&self) -> Option<Duration> {
        self.guard_due().into_iter().chain(self.settings.due()).min()
    }
    /// Something moves by itself, so another frame must follow.
    pub(super) fn moving(&self) -> bool {
        self.tools.moving() || self.play.as_ref().is_some_and(play::Play::moving)
    }

    pub(super) fn frame(&mut self, ui: &mut Ui, frame: &Frame) {
        let ctx = ui.ctx().clone();
        self.popup_was_open = egui::Popup::is_any_open(&ctx);
        self.fullscreen = frame.fullscreen;
        self.run_jobs();
        assist::tick(self);
        self.tend();
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            self.drop_target(ui);
        }
        if let Some(path) = ui.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned())) {
            self.drop_file(path);
        }

        let full = ui.max_rect();
        let (w, h) = (full.width(), full.height());
        let part = |x0: f32, y0: f32, x1: f32, y1: f32| {
            Rect::from_min_max(full.min + egui::vec2(x0, y0), full.min + egui::vec2(x1, y1))
        };
        let mut show = |this: &mut Self, rect: Rect, name: &str, what: fn(&mut Self, &mut Ui, &Frame)| {
            ui.scope_builder(UiBuilder::new().max_rect(rect).id_salt(name), |ui| {
                ui.set_clip_rect(rect);
                what(this, ui, frame);
            });
        };
        self.header.begin();
        self.hovered = None;
        if self.play.is_some() {
            show(self, full, "view", Self::viewport);
            show(self, full, "floats", float::show);
        } else {
            let (top, bottom) = (chrome::HEADER + 1.0, h - chrome::STATUS - 1.0);
            let left = tutorial::docked(self, w);
            let rail = left + chrome::RAIL;
            let right = w - sidebar::WIDTH;
            let body = part(rail + 1.0, top, right, bottom);
            show(self, body, "view", Self::viewport);
            show(self, body, "floats", float::show);
            show(self, part(0.0, 0.0, w, chrome::HEADER), "header", chrome::header);
            show(self, part(left, top, rail, bottom), "rail", chrome::rail);
            show(self, part(right, top, w, bottom), "sidebar", sidebar::show);
            show(self, part(0.0, bottom + 1.0, w, h), "status", chrome::status);
            if self.tutorial.open {
                show(self, part(0.0, top, left, bottom), "tutorial", tutorial::show);
            }
            let edge = theme::LINE;
            widgets::horizontal_line(ui, 0.0..w, chrome::HEADER, edge);
            widgets::horizontal_line(ui, 0.0..w, bottom, edge);
            widgets::vertical_line(ui, rail, top..bottom, edge);
        }
        self.show_dialogs(ui);
        // Clicking a button leaves the keys with the view.
        if ui.input(|i| i.pointer.any_released()) && !ctx.text_edit_focused() {
            ui.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
        }
        // Commands may have changed something that was drawn before they ran.
        let acted = |e: &egui::Event| {
            !matches!(
                e,
                egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_) | egui::Event::MouseWheel { .. }
            )
        };
        if ui.input(|i| i.events.iter().any(acted)) {
            ctx.request_repaint();
        }
        self.remember();
    }
    /// Files hang over the window.
    fn drop_target(&self, ui: &Ui) {
        let painter =
            ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drop")));
        let rect = ui.max_rect().shrink(6.0);
        painter.rect(
            rect,
            10.0,
            theme::alpha(theme::HEADER, 150),
            egui::Stroke::new(2.0, theme::ACCENT),
            egui::StrokeKind::Inside,
        );
        let font = theme::font(20.0, 700);
        painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Drop to open", font, theme::BRIGHT);
    }
    /// Sections to draw again since the last time.
    pub(super) fn take_dirty(&mut self) -> Set {
        std::mem::take(&mut self.world.dirty)
    }
    /// The cell that the pointer is over, or the corner of the work plane.
    pub fn place(&self) -> Pos {
        let aim = self.tools.aim();
        if aim.hit.is_some() { aim.focus } else { self.tools.planes.origin }
    }
}
