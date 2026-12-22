//! Layer guide: one level of the build as a map, with a letter for every block state.

mod map;

use self::map::Map;
use super::materials::table::{Column, Table, View, numbers, words};
use super::materials::work::{FEET, Feet, Latest, Quiet, Working, state_of, total};
use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::combo;
use crate::gui::dialog::Dialog;
use crate::gui::editor::Editor;
use crate::gui::icons::Icon;
use crate::gui::jobs::Files;
use crate::gui::theme::font;
use crate::gui::widgets::{Button, Kind};
use egui::{Align2, Color32, Key, Modifiers, Rect, Ui, Vec2, vec2};
use std::path::Path;
use std::sync::Arc;
use strata_core::format::save_atomic;
use strata_core::{Area, Error, Id, Result, World};
use strata_plan::layers::{LayerIndex, LayerSheet, Rgb, TOO_LARGE, color, layer_png};

const NAME: &str = "Layer guide";
const KEY: f32 = 310.0;
const PICTURE: f32 = 26.0;
/// Rows of the key with a picture of their block.
const PICTURES: usize = 128;
const COLUMNS: [Column; 3] = [words("Key", 60.0), words("Block state", 0.0), numbers("Count", 66.0)];

fn rgb([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

type State = (u64, i64);
struct Read {
    index: Arc<LayerIndex>,
    sheet: LayerSheet,
}
fn read(w: &World, area: Area, index: Option<Arc<LayerIndex>>, y: i32, below: bool) -> Result<Read> {
    let index = match index {
        Some(index) => index,
        None => Arc::new(LayerIndex::new(w, area)?),
    };
    let mut sheet = index.start(y).map(|y| LayerSheet::new(w, area, y, &index)).unwrap_or_default();
    sheet.show_below(w, below);
    Ok(Read { index, sheet })
}

struct Guide {
    scope: usize,
    /// Kept when another scope or level is shown.
    y: i32,
    below: bool,
    reading: Latest<(State, Area, i32, bool), Read>,
    index: Arc<LayerIndex>,
    /// What the index was made of.
    of: Option<(State, Area)>,
    levels: Vec<String>,
    sheet: Arc<LayerSheet>,
    problem: String,
    key: Vec<(String, String, String)>,
    table: Table,
    pictures: Pictures,
    map: Map,
    working: Working,
}
pub fn open(ed: &mut Editor) {
    ed.finish_stroke();
    let dialog = Guide {
        scope: 0,
        y: ed.tools.planes.origin.y,
        below: false,
        reading: Latest::default(),
        index: Arc::default(),
        of: None,
        levels: Vec::new(),
        sheet: Arc::default(),
        problem: String::new(),
        key: Vec::new(),
        table: Table::new("layerKey", &COLUMNS),
        pictures: Pictures::default(),
        map: Map::default(),
        working: Working::default(),
    };
    ed.show_dialog(dialog);
}
impl Guide {
    fn read(&mut self, ed: &Editor) {
        let area = ed.world.selection.filter(|_| self.scope == 0).unwrap_or_else(|| ed.world.bounds());
        let (state, y, below) = (state_of(ed), self.y, self.below);
        let done = self.reading.want(ed, (state, area, y, below), || {
            let index = self.of.filter(|of| *of == (state, area)).map(|_| self.index.clone());
            let w = ed.world.snapshot();
            move || read(&w, area, index, y, below)
        });
        let read = match done {
            Some(Ok(read)) => read,
            Some(Err(Error(problem))) => {
                self.problem = problem;
                Read { index: Arc::default(), sheet: LayerSheet::default() }
            }
            None => return,
        };
        if !read.index.levels.is_empty() {
            self.problem.clear();
            self.y = read.sheet.area.lo.y;
            // The level that was found is the one that is wanted from now on.
            self.reading.known((state, area, self.y, below));
        }
        if self.of != Some((state, area)) {
            self.levels = read.index.levels.iter().map(|y| format!("Y = {y}")).collect();
            if self.of.is_some_and(|of| of.1 != area) {
                self.map.fit();
            }
        }
        let focus = self.focus();
        (self.of, self.index, self.sheet) = (Some((state, area)), read.index, Arc::new(read.sheet));
        self.key = self.sheet.key(&self.index);
        self.arrange();
        // The same state stays highlighted on another level.
        self.table.choose(focus.and_then(|id| self.sheet.types.iter().position(|t| t.0 == id)));
        self.map.take(self.sheet.clone(), self.index.clone());
        self.working.clear();
    }
    fn focus(&self) -> Option<Id> {
        self.sheet.types.get(self.table.chosen()?).map(|t| t.0)
    }
    fn arrange(&mut self) {
        let (types, key) = (&self.sheet.types, &self.key);
        self.table.arrange(0..key.len(), |a, b, column| match column {
            0 => self.index.symbol(types[a].0).cmp(&self.index.symbol(types[b].0)),
            1 => key[a].1.cmp(&key[b].1),
            _ => types[a].1.cmp(&types[b].1),
        });
    }
    fn level(&self) -> Option<usize> {
        self.index.levels.binary_search(&self.sheet.area.lo.y).ok()
    }
    /// What stands in the place of the map.
    fn message(&self) -> &str {
        match self.of {
            None => "",
            _ if !self.problem.is_empty() => &self.problem,
            _ if self.sheet.count == 0 => "No blocks in this area",
            _ if self.sheet.cells.is_empty() => TOO_LARGE,
            _ => "",
        }
    }
    fn note(&self) -> String {
        match self.working.text() {
            Some(said) => said,
            // The map says why it is not there.
            None if !self.message().is_empty() || self.of.is_none() => String::new(),
            None => self.sheet.note(self.focus()),
        }
    }
    fn save(&self, ed: &mut Editor) {
        let (sheet, index, title) = (self.sheet.clone(), self.index.clone(), ed.world.title.clone());
        let files = Files::save("Save layer guide", sheet.file_name()).filter("PNG image", &["png"]);
        let write = move |path: &Path| {
            let saved = layer_png(&sheet, &index, &title).and_then(|png| save_atomic(path, &png));
            saved.map_err(|e| Error(format!("Could not save PNG. {}", e.0)))
        };
        let said = |_: &mut Editor, (), path: &Path| {
            format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy())
        };
        self.working.save(ed, files, NAME, write, said);
    }
    /// Look at this level from above, cut off there. The selection stays.
    fn jump(&self, ed: &mut Editor) {
        ed.face(1);
        let planes = &mut ed.tools.planes;
        (planes.origin.y, planes.cut) = (self.sheet.area.lo.y, true);
        ed.tools.camera.fit(self.sheet.area, None, &ed.tools.planes, false);
    }
    fn top(&mut self, ui: &mut Ui, ed: &Editor) {
        ui.horizontal(|ui| {
            let names: &[&str] = if ed.world.selection.is_some() {
                &["Selection", "Whole project"]
            } else {
                &["Whole project"]
            };
            self.scope = self.scope.min(names.len() - 1);
            combo(ui, "layerScope", &mut self.scope, names, 150.0);
            let at = self.level();
            let mut to = at.unwrap_or(0);
            let step = |text, name, tip, enabled| Button {
                text,
                name,
                tip,
                enabled,
                kind: Kind::Boxed,
                ..Button::default()
            };
            let free = ui.memory(|m| m.focused()).is_none()
                && ui.memory(|m| m.allows_interaction(ui.layer_id()))
                && !ui.ctx().any_popup_open();
            let key = |key| free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            let (left, right) = (key(Key::ArrowLeft), key(Key::ArrowRight));
            let down = at.is_some_and(|i| i > 0);
            let up = at.is_some_and(|i| i + 1 < self.levels.len());
            if step("‹  Previous", "layerPrev", "The level below  ·  Left", down).add(ui).clicked()
                || left && down
            {
                to -= 1;
            }
            let mut chosen = to;
            ui.add_enabled_ui(!self.levels.is_empty(), |ui| {
                combo(ui, "layerChoice", &mut chosen, &self.levels, 115.0);
            });
            if step("Next  ›", "layerNext", "The level above  ·  Right", up).add(ui).clicked() || right && up
            {
                chosen += 1;
            }
            if Some(chosen) != at
                && let Some(y) = self.index.levels.get(chosen)
            {
                self.y = *y;
            }
            // Before anything of this frame is drawn.
            self.read(ed);
            let heading = match self.level() {
                _ if self.reading.slow(ui) => "Reading…".into(),
                Some(_) => self.index.heading(&self.sheet),
                None => String::new(),
            };
            total(ui, "layerHeading", &heading);
        });
    }
    fn key(&mut self, ui: &mut Ui, ed: &Editor, height: f32) {
        let (key, types) = (&self.key, &self.sheet.types);
        let pictures = &self.pictures;
        let mut seen = Vec::new();
        let index = &self.index;
        let shape = View { size: vec2(KEY, height), ..View::default() };
        let did = self.table.show(ui, shape, |cell| {
            let id = types[cell.row].0;
            let (letters, state, count) = &key[cell.row];
            match cell.column {
                0 => {
                    let chip = Rect::from_center_size(cell.rect.center(), vec2(46.0, 24.0));
                    cell.ui.painter().rect_filled(chip, 3.0, rgb(color(index.symbol(id))));
                    let ink = rgb(strata_plan::layers::BACKGROUND);
                    let at = chip.center();
                    cell.ui.painter().text(at, Align2::CENTER_CENTER, letters, font(12.0, 700), ink);
                    cell.say(letters);
                }
                1 => {
                    if cell.row < PICTURES {
                        seen.push(id);
                        pictures.paint(cell.ui, id, cell.picture(PICTURE));
                    }
                    cell.block(id.resolved(), state, PICTURE + 4.0);
                }
                _ => cell.text(count),
            }
        });
        let side = (PICTURE * ui.ctx().pixels_per_point()).round() as u32;
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, seen, &[]);
        if did == super::materials::table::Did::Sort {
            self.arrange();
        }
    }
}
impl Dialog for Guide {
    fn id(&self) -> &'static str {
        "layerDialog"
    }
    fn title(&self) -> String {
        NAME.into()
    }
    fn size(&self) -> Vec2 {
        vec2(980.0, 670.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.top(ui, ed);
        let note = Quiet::new(ui, &self.note(), 1);
        let height = ui.available_height() - note.height - 8.0 - FEET;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let size = vec2(ui.available_width() - KEY - 12.0, height);
            let message = self.message().to_owned();
            if let Some(cell) = self.map.show(ui, size, self.focus(), &message) {
                let known = |id: &Id| !id.is_air() && Some(*id) != self.focus();
                let row = Some(cell)
                    .filter(known)
                    .and_then(|id| self.sheet.types.iter().take(self.key.len()).position(|t| t.0 == id));
                self.table.choose(row);
                self.working.clear();
            }
            let before = self.table.chosen();
            self.key(ui, ed, height);
            if before != self.table.chosen() {
                self.working.clear();
                ui.ctx().request_repaint();
            }
        });
        note.show(ui, "layerNote");

        let drawn = !self.sheet.cells.is_empty();
        let mut feet = Feet::new(ui);
        let small = |text, name, tip| Button { text, name, tip, enabled: drawn, ..Button::default() };
        if feet.left(ui, small("−", "layerSmaller", "Zoom out")) {
            self.map.zoom(false);
        }
        if feet.left(ui, small("Fit", "layerFit", "Show the whole level")) {
            self.map.fit();
        }
        if feet.left(ui, small("+", "layerLarger", "Zoom in")) {
            self.map.zoom(true);
        }
        let hint = "Show blocks one level below in gray on the map and PNG. Counts cover only this level.";
        feet.check(ui, &mut self.below, "Show layer below", hint, drawn);
        let jump = Button {
            text: "Open in top view",
            name: "layerJump",
            icon: Some((Icon::Layers, 16.0)),
            kind: Kind::Primary,
            enabled: self.level().is_some(),
            ..Button::default()
        };
        if feet.right(ui, jump) {
            self.jump(ed);
            return false;
        }
        let enabled = drawn && !self.working.busy();
        if feet.right(ui, Button { text: "Save PNG…", name: "layerSave", enabled, ..Button::default() }) {
            self.save(ed);
        }
        !feet.right(ui, Button { text: "Close", name: "layerClose", ..Button::default() })
    }
}
