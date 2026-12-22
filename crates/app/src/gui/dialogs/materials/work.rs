//! What the lists of materials, checks, phases, layers and progress share: results that
//! follow the project, the choice of an area, and the lower edge of a dialog.

use crate::gui::controls::{check_with, combo};
use crate::gui::dialog::{Message, entered};
use crate::gui::editor::Editor;
use crate::gui::jobs::{Files, Task};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name};
use egui::{Rect, Sense, Ui, UiBuilder, Vec2};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};
use strata_core::{Area, Error, Result};
use strata_plan::materials::{Scope, scopes};

/// Something that is worked out on another thread whenever what it depends on changes. One
/// piece of work runs at a time, and only what is still wanted counts.
pub struct Latest<K, T> {
    task: Task<T>,
    asked: Option<K>,
    since: Instant,
}
impl<K, T> Default for Latest<K, T> {
    fn default() -> Self {
        Self { task: Task::default(), asked: None, since: Instant::now() }
    }
}
impl<K: PartialEq, T: Send + 'static> Latest<K, T> {
    /// The result, once. `prepare` takes what the work needs along.
    pub fn want<W: FnOnce() -> Result<T> + Send + 'static>(
        &mut self,
        ed: &Editor,
        key: K,
        prepare: impl FnOnce() -> W,
    ) -> Option<Result<T>> {
        let done = self.task.poll();
        if self.asked.as_ref() == Some(&key) {
            return done;
        }
        // Not in the middle of an edit, and not while older work still runs.
        if !self.task.running() && ed.world.active.is_none() {
            self.asked = Some(key);
            self.since = Instant::now();
            self.task = ed.task(prepare());
        }
        None
    }
    /// This is known already.
    pub fn known(&mut self, key: K) {
        self.asked = Some(key);
    }
    pub fn running(&self) -> bool {
        self.task.running()
    }
    /// True when it takes so long that it should be said. Quick work shows only its result.
    pub fn slow(&self, ui: &Ui) -> bool {
        const PATIENCE: Duration = Duration::from_millis(250);
        let over = self.since.elapsed();
        if self.running() && over < PATIENCE {
            ui.ctx().request_repaint_after(PATIENCE - over);
        }
        self.running() && over >= PATIENCE
    }
}
/// The contents of the open project. Undo brings back an earlier number.
pub fn state_of(ed: &Editor) -> (u64, i64) {
    (ed.projects, ed.world.revision)
}

/// The selection, the whole project or the current layer.
pub struct Scopes {
    list: Vec<Scope>,
    names: Vec<String>,
    at: usize,
    layer: (usize, i32),
    seen: (u64, i64),
}
impl Scopes {
    pub fn new(ed: &Editor) -> Self {
        let planes = ed.tools.planes;
        let mut new = Self {
            list: Vec::new(),
            names: Vec::new(),
            at: 0,
            layer: (planes.axis, planes.depth()),
            seen: (0, i64::MIN),
        };
        new.follow(ed);
        new
    }
    fn follow(&mut self, ed: &Editor) {
        if self.seen == state_of(ed) || ed.world.active.is_some() && !self.list.is_empty() {
            return;
        }
        self.seen = state_of(ed);
        self.list = scopes(&ed.world, self.layer.0, self.layer.1);
        let before = self.names.get(self.at).cloned();
        self.names = self.list.iter().map(|s| s.label.clone()).collect();
        self.at = self.names.iter().position(|n| before.as_ref() == Some(n)).unwrap_or(0);
    }
    pub fn area(&self) -> Area {
        self.list[self.at].area
    }
    pub fn show(&mut self, ui: &mut Ui, ed: &Editor, name: &str, width: f32) {
        self.follow(ed);
        combo(ui, name, &mut self.at, &self.names, width);
    }
}

/// A text of so many lines that keeps its place, whatever it says. Made before what stands
/// above it, which gets the rest of the height.
pub struct Quiet {
    text: std::sync::Arc<egui::Galley>,
    pub height: f32,
}
impl Quiet {
    pub fn new(ui: &Ui, text: &str, lines: usize) -> Self {
        let text = ui.painter().layout(text.to_owned(), font(12.0, 400), theme::TINY, ui.available_width());
        let line = ui.painter().layout_no_wrap("Ay".into(), font(12.0, 400), theme::TINY).size().y;
        Self { height: text.size().y.max(line * lines as f32).ceil(), text }
    }
    pub fn show(self, ui: &mut Ui, name: &str) {
        let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), self.height));
        let said = format!("{name}: {}", self.text.text());
        ui.painter().galley(rect.min, self.text, theme::TINY);
        ui.interact(rect, ui.scope_id().with(name), Sense::hover()).named(&said).named(name);
    }
}

/// What `Feet` take, with the space above.
pub const FEET: f32 = 8.0 + 6.0 + HEIGHT + 2.0;
/// The last row of a dialog, as `Footer` draws it, for buttons with an icon, an explanation or
/// a name of their own. They fill the row from both ends.
pub struct Feet {
    row: Rect,
}
impl Feet {
    pub fn new(ui: &mut Ui) -> Self {
        ui.add_space(6.0);
        Self { row: ui.allocate_space(Vec2::new(ui.available_width(), HEIGHT + 2.0)).1 }
    }
    /// A row in the middle of a dialog.
    pub fn line(ui: &mut Ui) -> Self {
        Self { row: ui.allocate_space(Vec2::new(ui.available_width(), HEIGHT)).1 }
    }
    /// Room for another control after the buttons on the left.
    pub fn place(&mut self, ui: &mut Ui, width: f32, show: impl FnOnce(&mut Ui)) {
        let rect = self.row.with_max_x(self.row.min.x + width);
        self.row.min.x = rect.max.x + 8.0;
        ui.scope_builder(UiBuilder::new().max_rect(rect), show);
    }
    /// Room for another control at the right end.
    pub fn end(&mut self, ui: &mut Ui, width: f32, show: impl FnOnce(&mut Ui)) {
        let rect = self.row.with_min_x(self.row.max.x - width);
        self.row.max.x = rect.min.x - 8.0;
        ui.scope_builder(UiBuilder::new().max_rect(rect), show);
    }
    /// The next button from the left. True when it was clicked.
    pub fn left(&mut self, ui: &mut Ui, button: Button) -> bool {
        let button = Button { kind: Kind::Boxed, ..button };
        let rect = self.row.with_max_x(self.row.min.x + button.width(ui) + 24.0);
        self.row.min.x = rect.max.x + 8.0;
        button.show(ui, rect).clicked()
    }
    /// The next button from the right. Enter means the primary one.
    pub fn right(&mut self, ui: &mut Ui, button: Button) -> bool {
        let (main, able) = (button.kind == Kind::Primary, button.enabled);
        let kind = if main { Kind::Primary } else { Kind::Boxed };
        let button = Button { kind, font: font(13.0, if main { 700 } else { 550 }), ..button };
        let rect = self.row.with_min_x(self.row.max.x - (button.width(ui) + 30.0).max(76.0));
        self.row.max.x = rect.min.x - 8.0;
        let clicked = button.show(ui, rect).clicked();
        clicked || main && able && ui.memory(|m| m.focused()).is_none() && entered(ui)
    }
    /// A box with a tick after the buttons on the left. True when it was changed.
    pub fn check(&mut self, ui: &mut Ui, on: &mut bool, text: &str, hint: &str, able: bool) -> bool {
        let mut place = self.row;
        (place.min.x, place.min.y) = (place.min.x + 6.0, place.center().y - 10.0);
        let inside = ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
            if !able {
                ui.disable();
            }
            check_with(ui, on, text, hint)
        });
        self.row.min.x = inside.inner.rect.max.x + 16.0;
        inside.inner.clicked()
    }
}
/// Work that a dialog started once, and what the dialog says about it.
#[derive(Clone, Default)]
pub struct Working(Rc<RefCell<Status>>);
#[derive(Default)]
struct Status {
    text: String,
    busy: bool,
}
impl Working {
    pub fn text(&self) -> Option<String> {
        Some(self.0.borrow().text.clone()).filter(|text| !text.is_empty())
    }
    pub fn busy(&self) -> bool {
        self.0.borrow().busy
    }
    pub fn say(&self, text: String) {
        self.0.borrow_mut().text = text;
    }
    /// Something else is worth saying now. Work under way stays.
    pub fn clear(&self) {
        if !self.busy() {
            self.say(String::new());
        }
    }
    /// Do something on another thread and go on with the result, unless the dialog is gone by
    /// then. Problems come under `title`.
    pub fn start<T: Send + 'static>(
        &self,
        ed: &mut Editor,
        saying: &str,
        title: &'static str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Editor, T) + 'static,
    ) {
        self.run(ed, saying, title, work, |ed, result, here| {
            if here {
                done(ed, result);
            }
            String::new()
        });
    }
    /// Ask for a file and write it on another thread. It is finished even when the dialog is
    /// closed meanwhile.
    pub fn save<T: Send + 'static>(
        &self,
        ed: &mut Editor,
        files: Files,
        title: &'static str,
        write: impl FnOnce(&Path) -> Result<T> + Send + 'static,
        said: impl FnOnce(&mut Editor, T, &Path) -> String + 'static,
    ) {
        let place = self.clone();
        let files = files.within(ed.settings.folder("exportFolder"));
        ed.choose_file(files, move |ed, path| {
            let (file, writing) = (path.clone(), ed.writing.clone());
            place.run(
                ed,
                "Saving…",
                title,
                move || {
                    let _writing = writing;
                    write(&file)
                },
                move |ed, what, _| {
                    if let Some(folder) = path.parent() {
                        ed.settings.set("exportFolder", folder.to_string_lossy().into_owned());
                    }
                    said(ed, what, &path)
                },
            );
        });
    }
    fn run<T: Send + 'static>(
        &self,
        ed: &mut Editor,
        saying: &str,
        title: &'static str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Editor, T, bool) -> String + 'static,
    ) {
        *self.0.borrow_mut() = Status { text: saying.into(), busy: true };
        let place = Rc::downgrade(&self.0);
        ed.later(work, move |ed, result| {
            let place = place.upgrade();
            place.iter().for_each(|p| drop(p.take()));
            match result {
                Ok(what) => {
                    let text = done(ed, what, place.is_some());
                    match place {
                        Some(place) => place.borrow_mut().text = text,
                        None if text.is_empty() => {}
                        None => ed.toast(text),
                    }
                }
                Err(Error(reason)) => ed.ask(Message::new(title, reason), |_, _| ()),
            }
        });
    }
}
/// A line of text at the right end of a row, such as a total.
pub fn total(ui: &mut Ui, name: &str, text: &str) {
    let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), HEIGHT));
    let at = rect.right_center();
    let align = egui::Align2::RIGHT_CENTER;
    let place = crate::gui::widgets::line(ui, at, align, text, font(13.0, 600), theme::BRIGHT, rect.width());
    let response = ui.interact(place, ui.scope_id().with(name), Sense::hover());
    response.named(&format!("{name}: {text}")).named(name);
}
