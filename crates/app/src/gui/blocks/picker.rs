//! A field with a list of blocks below it: choose one by hand, or type a part of its name.

use super::pictures::Pictures;
use crate::gui::controls::{ink, sunken, take_keys};
use crate::gui::editor::Editor;
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, Name, line};
use egui::{
    Align2, CursorIcon, EventFilter, Key, Modifiers, PopupCloseBehavior, Rect, Response, Sense, TextEdit, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use strata_core::Id;

const ROW: f32 = 30.0;
const SHOWN: usize = 9;

pub struct Entry {
    pub text: String,
    /// Air has no picture.
    pub icon: Id,
}
pub struct Picker {
    entries: Vec<Entry>,
    text: String,
    /// The entry whose text is in the field.
    chosen: Option<usize>,
    open: bool,
    mark: usize,
    /// How far the list is scrolled.
    offset: f32,
    pictures: Pictures,
}
impl Picker {
    /// The first entry is chosen.
    pub fn new(entries: Vec<Entry>) -> Self {
        let text = entries.first().map_or(String::new(), |e| e.text.clone());
        let chosen = (!entries.is_empty()).then_some(0);
        let pictures = Pictures::default();
        Self { entries, text, chosen, open: false, mark: 0, offset: 0.0, pictures }
    }
    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }
    pub fn take_keys(&self, field: &Response) {
        take_keys(field, &self.text);
    }
    fn choose(&mut self, index: usize) {
        self.text.clone_from(&self.entries[index].text);
        (self.chosen, self.open) = (Some(index), false);
    }
    /// What the list shows: everything until a part of a name is typed.
    fn listed(&self) -> Vec<usize> {
        let part = self.text.trim().to_lowercase();
        let all = self.chosen.is_some();
        (0..self.entries.len())
            .filter(|i| all || self.entries[*i].text.to_lowercase().contains(&part))
            .collect()
    }
    fn reveal(&mut self, mark: usize) {
        self.mark = mark;
        let top = mark as f32 * ROW;
        self.offset = self.offset.clamp(top + ROW - SHOWN as f32 * ROW, top).max(0.0);
    }
    fn open(&mut self) {
        self.open = true;
        self.reveal(self.chosen.unwrap_or(0));
    }

    pub fn show(&mut self, ed: &Editor, ui: &mut Ui, name: &str, width: f32) -> Response {
        let (_, rect) = ui.allocate_space(vec2(width, HEIGHT));
        let id = ui.scope_id().with(name);
        let focused = ui.memory(|m| m.has_focus(id));
        let mut listed = self.listed();
        let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
        if focused {
            let step = pressed(Key::ArrowDown) as i64 - pressed(Key::ArrowUp) as i64;
            if step != 0 && !self.open {
                self.open();
            } else if step != 0 {
                let last = listed.len().saturating_sub(1) as i64;
                self.reveal((self.mark as i64 + step).clamp(0, last) as usize);
            }
            if self.open && ui.input(|i| i.key_pressed(Key::Tab)) {
                match listed.get(self.mark) {
                    Some(i) if self.chosen.is_none() => self.choose(*i),
                    _ => self.open = false,
                }
            }
            // While the list is open these belong to it, not to the dialog.
            if self.open && pressed(Key::Enter) > 0 {
                match listed.get(self.mark) {
                    Some(i) => self.choose(*i),
                    None => self.open = false,
                }
            }
        }
        // Also when a click on the frame took the keys from the field.
        if self.open && pressed(Key::Escape) > 0 {
            self.open = false;
        }

        let icon = self.chosen.map_or(Id::AIR, |i| self.entries[i].icon);
        sunken(ui, rect, focused);
        let left = if icon.is_air() { 10.0 } else { 36.0 };
        let inner = Rect::from_min_max(rect.min + vec2(left, 1.0), rect.max - vec2(30.0, 1.0));
        let before = self.text.clone();
        let edit = TextEdit::singleline(&mut self.text)
            .id(id)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .text_color(ink(ui))
            .char_limit(200)
            .min_size(inner.size())
            .desired_width(inner.width())
            .event_filter(EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                tab: false,
                escape: self.open,
            });
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(name));
        child.spacing_mut().interact_size.y = inner.height();
        let response = child.add(edit);
        if response.clicked() && !self.open {
            self.open();
        }
        if response.gained_focus() {
            take_keys(&response, &self.text);
        }
        if self.text != before {
            let typed = self.text.trim().to_lowercase();
            let is = |e: &Entry| {
                e.text.to_lowercase() == typed || e.text.strip_prefix("minecraft:") == Some(&typed)
            };
            self.chosen = self.entries.iter().position(is);
            self.open = true;
            listed = self.listed();
            let mark = self.chosen.and_then(|c| listed.iter().position(|i| *i == c)).unwrap_or(0);
            self.reveal(mark);
        }
        let arrow = Rect::from_min_max(pos2(rect.max.x - 29.0, rect.min.y), rect.max);
        let toggle = ui.interact(arrow, id.with("arrow"), Sense::CLICK);
        let toggle = toggle.on_hover_cursor(CursorIcon::PointingHand).named(&format!("{name}List"));
        icons::paint(ui, Icon::Down, arrow.center(), 12.0, theme::rgb(0xad_ba_c9));
        if toggle.clicked() {
            if self.open {
                self.open = false
            } else {
                self.open()
            }
            response.request_focus();
        }

        let whole = response.with_new_rect(rect);
        let mut picked = None;
        if self.open {
            picked = self.list(ed, ui, &whole, name, &listed);
        } else {
            self.want(ed, ui, [icon]);
        }
        if !icon.is_air() {
            self.pictures.paint(ui, icon, rect.left_center() + vec2(20.0, 0.0));
        }
        if let Some(i) = picked {
            self.choose(i);
            whole.request_focus();
        }
        whole.named(name)
    }
    fn want(&mut self, ed: &Editor, ui: &Ui, ids: impl IntoIterator<Item = Id>) {
        let side = (22.0 * ui.ctx().pixels_per_point()).round() as u32;
        let ids = ids.into_iter().filter(|id| !id.is_air());
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, ids, &[]);
    }
    fn list(
        &mut self,
        ed: &Editor,
        ui: &Ui,
        field: &Response,
        name: &str,
        listed: &[usize],
    ) -> Option<usize> {
        let mut picked = None;
        let width = field.rect.width() - 12.0;
        let popup = egui::Popup::new(field.id.with("list"), ui.ctx().clone(), field.rect, ui.layer_id())
            .open(true)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .gap(4.0)
            .width(width);
        let shown = popup.show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if listed.is_empty() {
                let (_, rect) = ui.allocate_space(vec2(width, ROW));
                let at = rect.left_center() + vec2(10.0, 0.0);
                line(ui, at, Align2::LEFT_CENTER, "No results", font(13.0, 400), theme::MUTED, width);
                return;
            }
            let rows = listed.len().min(SHOWN) as f32;
            let area = egui::ScrollArea::vertical()
                .auto_shrink(false)
                .max_height(rows * ROW)
                .min_scrolled_height(0.0)
                .vertical_scroll_offset(self.offset);
            let out = area.show_rows(ui, ROW, listed.len(), |ui, seen| {
                self.want(ed, ui, seen.clone().map(|i| self.entries[listed[i]].icon).collect::<Vec<_>>());
                for at in seen {
                    let index = listed[at];
                    let entry = &self.entries[index];
                    let width = ui.available_width();
                    let (rect, r) = ui.allocate_exact_size(vec2(width, ROW), Sense::CLICK);
                    if at == self.mark || r.hovered() {
                        ui.painter().rect_filled(rect, 4.0, theme::MENU_HOVER);
                    }
                    let mut left = 10.0;
                    if !entry.icon.is_air() {
                        self.pictures.paint(ui, entry.icon, rect.left_center() + vec2(17.0, 0.0));
                        left = 36.0;
                    }
                    let place = rect.left_center() + vec2(left, 0.0);
                    let room = width - left - 8.0;
                    let on = self.chosen == Some(index);
                    let color = if on { theme::CHECKED_TEXT } else { theme::TEXT };
                    line(ui, place, Align2::LEFT_CENTER, &entry.text, font(13.0, 400), color, room);
                    let r = r.on_hover_cursor(CursorIcon::PointingHand);
                    if r.named(&format!("{name}:{}", entry.text)).clicked() {
                        picked = Some(index);
                    }
                }
            });
            self.offset = out.state.clamped_offset().y;
        });
        let over = |r: Rect| ui.ctx().pointer_interact_pos().is_some_and(|p| r.contains(p));
        let inside = over(field.rect) || shown.is_some_and(|s| over(s.response.rect));
        if ui.input(|i| i.pointer.any_pressed()) && !inside {
            self.open = false;
        }
        picked
    }
}
