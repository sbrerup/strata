//! Hotbars saved under a name, for every project on this computer.

use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::{field, row_of, rows, tiny};
use crate::gui::dialog::{Answer, Dialog, Footer, Message, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, line, opened, tip};
use egui::{Align2, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
use serde_json::{Map, Value};
use strata_core::{Id, try_block};

/// Names are keys of one map, so a slash is simply a part of the name.
const KEY: &str = "hotbarPalettes";
const ROW: f32 = 42.0;

struct Palette {
    name: String,
    /// None when it does not hold nine blocks.
    blocks: Option<[Id; 9]>,
}
#[derive(Default)]
struct Palettes {
    /// What the list was read from.
    stored: Option<Map<String, Value>>,
    list: Vec<Palette>,
    chosen: Option<String>,
    name: String,
    pictures: Pictures,
}
pub fn open(ed: &mut Editor) {
    ed.settings.refresh(KEY);
    ed.show_dialog(Palettes::default());
}
fn stored(ed: &Editor) -> Option<&Map<String, Value>> {
    ed.settings.value(KEY).and_then(Value::as_object)
}
fn store(ed: &mut Editor, change: impl FnOnce(&mut Map<String, Value>)) {
    ed.settings.refresh(KEY);
    let mut all = stored(ed).cloned().unwrap_or_default();
    change(&mut all);
    ed.settings.set(KEY, all);
    if ed.settings.write().is_err() {
        ed.warn("Could not save palettes to the editor settings.");
    }
}
fn read(name: &str, value: &Value) -> Palette {
    let block = |v: &Value| v.as_str().filter(|n| !n.is_empty()).and_then(|n| try_block(n).ok());
    let blocks: Option<Vec<Id>> = value.as_array().and_then(|all| all.iter().map(block).collect());
    let blocks = blocks.filter(|all| all.iter().all(|id| !id.is_air()));
    Palette { name: name.to_owned(), blocks: blocks.and_then(|all| all.try_into().ok()) }
}
impl Palettes {
    fn refresh(&mut self, ed: &Editor) {
        let now = stored(ed);
        if self.stored.is_some() && self.stored.as_ref() == Some(now.unwrap_or(&Map::new())) {
            return;
        }
        let now = now.cloned().unwrap_or_default();
        self.list = now.iter().map(|(name, value)| read(name, value)).collect();
        self.list.sort_by_cached_key(|p| (p.name.to_lowercase(), p.name.clone()));
        self.stored = Some(now);
    }
    fn chosen(&self) -> Option<usize> {
        let name = self.chosen.as_ref()?;
        self.list.iter().position(|p| p.name == *name)
    }
    fn save(&mut self, ed: &mut Editor) {
        let name = std::mem::take(&mut self.name).trim().to_owned();
        let blocks = ed.tools.hotbar.map(|id| id.name().to_owned()).to_vec();
        store(ed, |all| drop(all.insert(name.clone(), blocks.into())));
        self.chosen = Some(name);
        self.refresh(ed);
    }
    fn remove(&self, ed: &mut Editor) {
        let Some(name) = self.chosen.clone() else { return };
        let message = Message::new("Delete palette", format!("Delete “{name}”?"))
            .id("deletePalette")
            .buttons("Delete", "Cancel")
            .careful();
        ed.ask(message, move |ed, answer| {
            if answer == Answer::Yes {
                store(ed, |all| drop(all.remove(&name)));
            }
        });
    }
    /// True when the nine blocks are in the hotbar.
    fn load(&self, ed: &mut Editor) -> bool {
        let Some(palette) = self.chosen().map(|i| &self.list[i]) else { return false };
        let Some(blocks) = palette.blocks else { return false };
        ed.tools.hotbar = blocks;
        let slot = ed.tools.slot;
        ed.with(|tools, cx| tools.choose_slot(cx.world, slot));
        ed.toast(format!("Loaded {}", palette.name));
        true
    }
    fn table(&mut self, ed: &Editor, ui: &mut Ui, height: f32) -> bool {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width();
        let side = (30.0 * ui.ctx().pixels_per_point()).round() as u32;
        let columns = |rect: Rect| {
            let right = rect.max.x - 9.0;
            move |i: usize| egui::pos2(right - (8 - i) as f32 * ROW - ROW / 2.0, rect.center().y)
        };
        let (_, head) = ui.allocate_space(vec2(width, 34.0));
        let round = egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
        ui.painter().rect_filled(head, round, theme::TABLE_HEAD);
        let at = head.left_center() + vec2(12.0, 0.0);
        line(ui, at, Align2::LEFT_CENTER, "Palette", font(13.0, 550), theme::TEXT, 200.0);
        let place = columns(head);
        for i in 0..9 {
            let number = (i + 1).to_string();
            line(ui, place(i), Align2::CENTER_CENTER, &number, font(13.0, 550), theme::TEXT, 30.0);
        }
        let chosen = self.chosen();
        let (list, pictures) = (&self.list, &mut self.pictures);
        let size = vec2(width, height - 34.0);
        let hit = rows(ui, "paletteTable", size, ROW, list.len(), chosen, |ui, i, rect, color| {
            let palette = &list[i];
            let icons = rect.with_max_x(ui.max_rect().min.x + width);
            let place = columns(icons);
            let room = place(0).x - ROW / 2.0 - rect.min.x - 20.0;
            let at = rect.left_center() + vec2(12.0, 0.0);
            line(ui, at, Align2::LEFT_CENTER, &palette.name, font(13.0, 400), color, room);
            let mut hint = palette.name.as_str();
            let mut over = rect.with_max_x(rect.min.x + room + 12.0);
            if let Some(blocks) = palette.blocks {
                pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, blocks, &[]);
                for (i, id) in blocks.into_iter().enumerate() {
                    pictures.paint(ui, id, place(i));
                }
                if let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p))
                    && let Some(i) = (0..9).find(|i| (place(*i).x - at.x).abs() < ROW / 2.0)
                {
                    hint = blocks[i].name();
                    over = Rect::from_center_size(place(i), vec2(ROW, ROW));
                }
            } else {
                hint = "Incomplete palette. Save the hotbar again under a new name.";
                over = rect;
            }
            tip(ui.interact(over, ui.scope_id().with(("palette", i, hint)), Sense::hover()), hint);
        });
        let Some(hit) = hit else { return false };
        self.chosen = self.list.get(row_of(&hit)).map(|p| p.name.clone());
        opened(&hit)
    }
}
impl Dialog for Palettes {
    fn id(&self) -> &'static str {
        "palettesDialog"
    }
    fn title(&self) -> String {
        "Saved palettes".into()
    }
    fn size(&self) -> Vec2 {
        vec2(636.0, 480.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.refresh(ed);
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let (_, rect) = ui.allocate_space(vec2(width, 38.0));
            let at = rect.left_center();
            line(ui, at, Align2::LEFT_CENTER, "Current hotbar", font(15.0, 650), theme::TEXT, 200.0);
            let hotbar = ed.tools.hotbar;
            let side = (30.0 * ui.ctx().pixels_per_point()).round() as u32;
            self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, hotbar, &[]);
            for (i, id) in hotbar.into_iter().enumerate() {
                let x = rect.max.x - (8 - i) as f32 * 48.0 - 38.0;
                let tile = Rect::from_min_size(egui::pos2(x, rect.min.y), vec2(38.0, 38.0));
                let edge = Stroke::new(1.0, theme::rgb(0x35_3a_42));
                ui.painter().rect(tile, 6.0, theme::rgb(0x272b32), edge, StrokeKind::Inside);
                self.pictures.paint(ui, id, tile.center());
                tip(ui.interact(tile, ui.scope_id().with(("tile", i)), Sense::hover()), id.name());
            }
        });
        let typed = self.name.trim().to_lowercase();
        let used = self.list.iter().any(|p| p.name.to_lowercase() == typed);
        let can_save = !typed.is_empty() && !used;
        ui.horizontal(|ui| {
            let save = Button {
                text: "Save palette",
                kind: Kind::Boxed,
                enabled: can_save,
                name: "paletteSave",
                ..Button::default()
            };
            let width = (save.width(ui) + 24.0).ceil();
            let room = ui.available_width() - width - ui.spacing().item_spacing.x;
            let input = field(ui, "paletteName", &mut self.name, "Name this hotbar…", room);
            if ed.dialogs.fresh {
                input.request_focus();
            }
            if let Some((end, _)) = self.name.char_indices().nth(80) {
                self.name.truncate(end);
            }
            // Enter belongs to the name here, and must not load a palette as well.
            let enter = input.lost_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if save.wide(ui, width).clicked() || (enter && can_save) {
                self.save(ed);
                input.request_focus();
            } else if enter {
                input.request_focus();
            }
        });

        let free = ui.memory(|m| m.focused()).is_none() && ed.dialogs.top() == Some(self.id());
        if free && !self.list.is_empty() {
            let step = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i64
                    - i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i64
            });
            if step != 0 {
                let at = self.chosen().map_or(0, |i| i as i64 + step);
                let at = at.clamp(0, self.list.len() as i64 - 1) as usize;
                self.chosen = Some(self.list[at].name.clone());
            }
        }
        // Below it are the note, the buttons and the space between them.
        let height = ui.available_height() - 2.0 * HEIGHT - 6.0;
        let twice = ui.scope(|ui| self.table(ed, ui, height)).inner;
        tiny(
            ui,
            if used {
                "That name is already in use. Choose another name."
            } else if self.list.is_empty() {
                "Save the current nine slots to reuse them in other projects."
            } else {
                "Loading replaces all nine slots and keeps the active slot. Saved palettes stay on this \
                 computer."
            },
        );
        let chosen = self.chosen();
        let enabled = chosen.is_some_and(|i| self.list[i].blocks.is_some());
        let left = [("Delete…", chosen.is_some())];
        let footer =
            Footer { left: &left, cancel: "Close", primary: "Load palette", enabled, careful: false };
        match footer.show(ui) {
            Pressed::Left(_) => self.remove(ed),
            Pressed::Cancel => return false,
            Pressed::Primary => return !self.load(ed),
            Pressed::None if twice => return !self.load(ed),
            Pressed::None => {}
        }
        true
    }
}
