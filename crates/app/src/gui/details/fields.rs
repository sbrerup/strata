//! Fields that the shared controls do not have: a list with pictures for any number of
//! entries, and names that complete themselves.

use super::art::Thing;
use crate::gui::controls::{edge, ink, sunken};
use crate::gui::editor::Editor;
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, Name, line, tip};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Event, Id, Key, Modifiers, Painter, Popup, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use std::sync::Arc;

const ROW: f32 = 28.0;

/// What stands before the text of an entry, painted around a point.
type Before<'a> = &'a dyn Fn(&Painter, usize, Pos2);

/// A list that opens below its field, like `controls::combo`. Only the rows in sight are made,
/// so there can be ten thousand of them.
pub struct Pick<'a> {
    pub name: &'a str,
    pub count: usize,
    pub width: f32,
    /// Of the open list. As wide as the field when that is wider.
    pub list: f32,
    pub text: &'a dyn Fn(usize) -> String,
    /// The room it needs, and how it is painted.
    pub before: Option<(f32, Before<'a>)>,
    /// The closed field shows only the picture.
    pub small: bool,
    pub tip: &'a str,
}
impl Pick<'_> {
    /// True when another entry was chosen.
    pub fn show(self, ui: &mut Ui, chosen: &mut usize) -> bool {
        let id = ui.scope_id().with(self.name);
        let start = *chosen;
        let text = if *chosen < self.count { (self.text)(*chosen) } else { String::new() };
        let (_, rect) = ui.allocate_space(Vec2::new(self.width, HEIGHT));
        let enabled = ui.is_enabled() && self.count > 0;
        let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
        let popup = Popup::default_response_id(&response);
        let open = Popup::is_id_open(ui.ctx(), popup);
        let fill = match (enabled, response.hovered() || open) {
            (false, _) => theme::CONTROL_OFF,
            (_, true) => theme::CONTROL_HOVER,
            _ => theme::CONTROL,
        };
        let edge = if response.has_focus() { theme::FOCUS } else { edge(ui, false) };
        ui.painter().rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        let color = if enabled { theme::TEXT } else { theme::DISABLED };
        let mut x = rect.min.x + 9.0;
        if let Some((room, paint)) = self.before.filter(|_| *chosen < self.count) {
            paint(ui.painter(), *chosen, Pos2::new(x + room / 2.0, rect.center().y));
            x += room + 7.0;
        }
        if !self.small {
            let at = Pos2::new(x, rect.center().y);
            line(ui, at, Align2::LEFT_CENTER, &text, font(13.0, 400), color, rect.max.x - 26.0 - x);
        }
        let arrow = rect.right_center() - Vec2::new(if self.small { 11.0 } else { 14.0 }, 0.0);
        icons::paint(ui, Icon::Down, arrow, 12.0, theme::rgb(0xad_ba_c9));
        // The arrows go through the entries, and Enter takes one from the open list.
        let mut at = ui.data(|d| d.get_temp(id)).filter(|_| open).unwrap_or(*chosen);
        let mut moved = !open;
        if open || response.has_focus() {
            let arrows = egui::EventFilter { vertical_arrows: true, ..egui::EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, arrows));
            let to = self.step(ui, at);
            moved |= to != at;
            at = to;
            let take = open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if take && !response.clicked() {
                Popup::close_id(ui.ctx(), popup);
            }
            if take || !open {
                *chosen = at;
            }
        }
        let response = if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response };
        let width = self.list.max(self.width) - 12.0;
        Popup::menu(&response).width(width).show(|ui| {
            ui.set_min_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut area = egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]);
            if moved {
                // It opens with the chosen entry in the middle.
                let to = (at as f32 + 0.5) * ROW - 160.0;
                area = area.vertical_scroll_offset(to.max(0.0));
            }
            area.show_rows(ui, ROW, self.count, |ui, seen| {
                for i in seen {
                    let text = (self.text)(i);
                    let row = self.row(ui, i, i == *chosen, i == at, &text).named(&text);
                    if row.hovered() && ui.input(|i| i.pointer.is_moving()) {
                        at = i;
                    }
                    if row.clicked() {
                        *chosen = i;
                        ui.close();
                    }
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(id, at));
        response.widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, enabled, &text));
        tip(response, self.tip).named(self.name);
        *chosen != start
    }
    fn row(&self, ui: &mut Ui, i: usize, on: bool, at: bool, text: &str) -> Response {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::CLICK);
        row_back(ui.painter(), rect, on, at);
        let mut x = rect.min.x + 9.0;
        if let Some((room, paint)) = self.before {
            paint(ui.painter(), i, Pos2::new(x + room / 2.0, rect.center().y));
            x += room + 9.0;
        }
        let color = if on { theme::ROW_ON_TEXT } else { theme::TEXT };
        let at = Pos2::new(x, rect.center().y);
        line(ui, at, Align2::LEFT_CENTER, text, font(13.0, 400), color, rect.max.x - 8.0 - x);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
    /// The arrows go to the next entry, and a letter to the next one that begins with it.
    fn step(&self, ui: &Ui, from: usize) -> usize {
        let last = self.count.saturating_sub(1);
        let (by, typed) = ui.input_mut(|i| {
            let down = i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as isize;
            let up = i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as isize;
            let typed = i.events.iter().find_map(|e| match e {
                Event::Text(t) => t.chars().next().filter(|c| c.is_alphanumeric()),
                _ => None,
            });
            (down - up, typed)
        });
        if let Some(letter) = typed {
            let begins = |i: &usize| {
                let first = (self.text)(*i).chars().next();
                first.is_some_and(|c| c.to_lowercase().eq(letter.to_lowercase()))
            };
            if let Some(found) = (from + 1..self.count).chain(0..from).find(begins) {
                return found;
            }
        }
        from.saturating_add_signed(by).min(last)
    }
}
fn row_back(painter: &Painter, rect: Rect, on: bool, hovered: bool) {
    let fill = match (on, hovered) {
        (true, _) => theme::ROW_ON,
        (_, true) => theme::MENU_HOVER,
        _ => return,
    };
    painter.rect_filled(rect, 4.0, fill);
}
/// A dye or ink.
pub fn chip(painter: &Painter, center: Pos2, side: f32, [r, g, b]: [u8; 3]) {
    let rect = Rect::from_center_size(center, Vec2::splat(side));
    let edge = Stroke::new(1.0, Color32::from_white_alpha(70));
    painter.rect(rect, 3.0, Color32::from_rgb(r, g, b), edge, StrokeKind::Inside);
}
/// What fits the text so far.
#[derive(Clone, Default)]
struct Offer {
    open: bool,
    text: String,
    names: Arc<Vec<String>>,
    /// The row that Enter takes.
    at: usize,
}
/// A field for a name out of a long list. Names that contain the text appear below it. The
/// arrows go through them, Enter or a click takes one, and Esc hides them.
pub struct Names<'a> {
    pub name: &'a str,
    pub hint: &'a str,
    pub width: f32,
    pub find: &'a dyn Fn(&str) -> Vec<String>,
    pub thing: &'a dyn Fn(&str) -> Option<Thing>,
}
impl Names<'_> {
    /// The field, and whether names are offered below it.
    pub fn show(self, ui: &mut Ui, ed: &Editor, text: &mut String) -> (Response, bool) {
        const SHOWN: f32 = 7.0;
        let id = ui.scope_id().with(self.name);
        let (key, popup) = (id.with("offer"), id.with("names"));
        let mut offer: Offer = ui.data(|d| d.get_temp(key)).unwrap_or_default();
        let focused = ui.memory(|m| m.has_focus(id));
        let mut moved = false;
        if focused {
            let count = |i: &mut egui::InputState, key| i.count_and_consume_key(Modifiers::NONE, key);
            let (down, up) = ui.input_mut(|i| (count(i, Key::ArrowDown), count(i, Key::ArrowUp)));
            if offer.open {
                let last = offer.names.len().saturating_sub(1);
                offer.at = (offer.at + down).min(last).saturating_sub(up);
                moved = down + up > 0;
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                    if let Some(name) = offer.names.get(offer.at) {
                        text.clone_from(name);
                        put_cursor_last(ui, id, text);
                    }
                    offer.open = false;
                }
            } else if down > 0 {
                offer = Offer { open: true, names: Arc::new((self.find)(text)), ..offer };
                offer.at = offer.names.iter().position(|n| n == text).unwrap_or(0);
                moved = true;
            }
        }
        let response = text_field(ui, id, self.name, text, self.hint, self.width, false);
        if response.changed() {
            let names = (self.find)(text);
            // The only name left is already there.
            let done = names.first().is_some_and(|n| n == text) && names.len() == 1;
            let open = !text.trim().is_empty() && !names.is_empty() && !done;
            offer = Offer { open, names: Arc::new(names), at: 0, text: text.clone() };
            moved = true;
        }
        if !text.is_empty() && ui.is_enabled() {
            let cross = Rect::from_center_size(
                response.rect.right_center() - Vec2::new(16.0, 0.0),
                Vec2::splat(22.0),
            );
            ui.painter().rect_filled(cross.expand(2.0), 5.0, theme::FIELD);
            let clear = ui.interact(cross, id.with("clear"), Sense::click());
            let color = if clear.hovered() { theme::BRIGHT } else { theme::MUTED };
            icons::paint(ui, Icon::Close, cross.center(), 11.0, color);
            let clear = tip(clear.on_hover_cursor(CursorIcon::PointingHand), "Clear");
            if clear.named(&format!("{}Clear", self.name)).clicked() {
                text.clear();
                offer = Offer::default();
                response.request_focus();
            }
        }
        let shown = Popup::is_id_open(ui.ctx(), popup);
        if offer.open != shown {
            if offer.open { Popup::open_id(ui.ctx(), popup) } else { Popup::close_id(ui.ctx(), popup) }
        }
        if offer.open {
            let width = self.width.max(270.0) - 12.0;
            let inside = Popup::from_response(&response)
                .id(popup)
                .open_memory(None)
                .width(width)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut area = egui::ScrollArea::vertical()
                        .id_salt((id, &offer.text))
                        .max_height(SHOWN * ROW)
                        .auto_shrink([false, true]);
                    if moved {
                        let to = (offer.at as f32 + 0.5) * ROW - SHOWN * ROW / 2.0;
                        area = area.vertical_scroll_offset(to.max(0.0));
                    }
                    let mut taken = None;
                    area.show_rows(ui, ROW, offer.names.len(), |ui, seen| {
                        for i in seen {
                            let name = &offer.names[i];
                            let size = Vec2::new(ui.available_width(), ROW);
                            let (rect, row) = ui.allocate_exact_size(size, Sense::click());
                            row_back(ui.painter(), rect, i == offer.at, row.hovered());
                            if let Some(thing) = (self.thing)(name) {
                                let center = rect.left_center() + Vec2::new(18.0, 0.0);
                                ed.details.art.paint(ui.painter(), thing, center, 20.0);
                            }
                            let at = rect.left_center() + Vec2::new(36.0, 0.0);
                            let color = if i == offer.at { theme::ROW_ON_TEXT } else { theme::TEXT };
                            let font = font(13.0, 400);
                            line(ui, at, Align2::LEFT_CENTER, name, font, color, size.x - 44.0);
                            if row.named(name).clicked() {
                                taken = Some(name.clone());
                            }
                        }
                    });
                    taken
                });
            match inside.map(|i| (i.inner, i.response)) {
                Some((Some(name), _)) => {
                    *text = name;
                    offer.open = false;
                }
                // Pressing a name takes the keys from the field, which is no reason to hide it.
                Some((None, list)) if !response.has_focus() && !list.contains_pointer() => {
                    offer.open = false;
                }
                _ => offer.open &= Popup::is_id_open(ui.ctx(), popup),
            }
            if !offer.open {
                Popup::close_id(ui.ctx(), popup);
            }
        }
        let open = offer.open;
        ui.data_mut(|d| d.insert_temp(key, offer));
        (response, open)
    }
}
/// One line of text of exactly this width.
pub fn text_field(
    ui: &mut Ui,
    id: Id,
    name: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    centered: bool,
) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let (_, rect) = ui.allocate_space(Vec2::new(width, HEIGHT));
    sunken(ui, rect, focused);
    let inner = rect.shrink2(Vec2::new(1.0, 0.0));
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)))
        .hint_text(egui::RichText::new(hint).color(theme::PLACEHOLDER))
        .text_color(ink(ui))
        .align(if centered { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER })
        .min_size(inner.size())
        .desired_width(inner.width());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(name));
    child.set_clip_rect(ui.clip_rect().intersect(inner));
    child.add(edit).named(name)
}
fn put_cursor_last(ui: &Ui, id: Id, text: &str) {
    select(ui, id, text.chars().count()..text.chars().count());
}
/// Select a part of a field, counted in letters.
pub fn select(ui: &Ui, id: Id, part: std::ops::Range<usize>) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let range = CCursorRange::two(CCursor::new(part.start), CCursor::new(part.end));
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
}
/// A column of its own inside a row.
pub fn column(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(size.x);
        add(ui);
    });
}
