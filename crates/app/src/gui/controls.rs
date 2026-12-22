//! Controls that find their own place in a dialog or panel.

use super::icons::{self, Icon};
use super::theme::{self, font};
use super::widgets::{Button, HEIGHT, Kind, Name, horizontal_line, line, tip};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextEdit, Ui, Vec2, WidgetInfo,
};
use std::ops::RangeInclusive;

pub fn heading(ui: &mut Ui, text: &str) -> Response {
    ui.label(egui::RichText::new(text).font(font(15.0, 650)))
}
/// Quiet text that wraps.
pub fn muted(ui: &mut Ui, text: &str) -> Response {
    note(ui, text, theme::MUTED)
}
pub fn tiny(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font(12.0, 400)).color(theme::TINY)).wrap())
}
pub fn note(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap())
}
/// Text on one line in a fixed width, for the names in front of controls.
pub fn caption(ui: &mut Ui, text: &str, width: f32) -> Response {
    let (_, rect) = ui.allocate_space(Vec2::new(width, HEIGHT));
    line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(13.0, 400), ink(ui), width);
    ui.interact(rect, ui.next_auto_id(), Sense::hover())
}
pub fn separator(ui: &mut Ui) {
    let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), 1.0));
    horizontal_line(ui, rect.min.x..rect.max.x, rect.min.y, theme::LINE);
}
pub fn icon(ui: &mut Ui, icon: Icon, side: f32, color: Color32) {
    let (_, rect) = ui.allocate_space(Vec2::new(side, HEIGHT.min(side + 14.0)));
    icons::paint(ui, icon, rect.center(), side, color);
}
/// A normal button, as wide as its text.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    Button { text, kind: Kind::Boxed, enabled: ui.is_enabled(), ..Button::default() }.add(ui)
}
/// A square button with only an icon. The tooltip names it.
pub fn icon_button(ui: &mut Ui, which: Icon, tip: &str) -> Response {
    let (_, rect) = ui.allocate_space(Vec2::splat(HEIGHT));
    super::widgets::icon_button(ui, rect, which, 17.0, false, ui.is_enabled(), tip)
}
/// Buttons side by side that share the width. Gives the one that was clicked.
pub fn button_row(ui: &mut Ui, texts: &[(&str, bool)]) -> Option<usize> {
    let gap = 6.0;
    let width = (ui.available_width() - gap * (texts.len() - 1) as f32) / texts.len() as f32;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (text, enabled)) in texts.iter().enumerate() {
            let b =
                Button { text, kind: Kind::Boxed, enabled: *enabled && ui.is_enabled(), ..Button::default() };
            if b.wide(ui, width).clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}
/// Buttons of which one is down. True when another was chosen.
pub fn choice(ui: &mut Ui, chosen: &mut usize, texts: &[(&str, Option<Icon>)]) -> bool {
    let gap = 6.0;
    let width = (ui.available_width() - gap * (texts.len() - 1) as f32) / texts.len() as f32;
    let before = *chosen;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (text, icon)) in texts.iter().enumerate() {
            let b = Button {
                text,
                icon: icon.map(|i| (i, 16.0)),
                kind: Kind::Boxed,
                checked: *chosen == i,
                enabled: ui.is_enabled(),
                ..Button::default()
            };
            if b.wide(ui, width).clicked() {
                *chosen = i;
            }
        }
    });
    *chosen != before
}

/// A box with a tick and a label. True when it was changed.
pub fn check(ui: &mut Ui, on: &mut bool, text: &str) -> bool {
    check_with(ui, on, text, "").clicked()
}
pub fn check_with(ui: &mut Ui, on: &mut bool, text: &str, hint: &str) -> Response {
    let color = ink(ui);
    let room = (ui.available_width() - 24.0).max(40.0);
    let galley = ui.painter().layout(text.to_owned(), font(13.0, 400), color, room);
    let size = Vec2::new(24.0 + galley.size().x, galley.size().y.max(20.0));
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *on, text));
    let square = Rect::from_min_size(Pos2::new(rect.min.x, rect.min.y + 2.0), Vec2::splat(16.0));
    let edge = if response.hovered() { theme::rgb(0xad_de_fc) } else { theme::rgb(0x52_58_66) };
    let (fill, edge) = match (*on, ui.is_enabled()) {
        (true, true) => (theme::CHECK, theme::rgb(0x73_eb_c7)),
        (true, false) => (theme::rgb(0x6b_82_7e), theme::rgb(0x6b_82_7e)),
        (false, true) => (theme::HEADER, edge),
        (false, false) => (theme::HEADER, theme::rgb(0x44_4d_5c)),
    };
    ui.painter().rect(square, CornerRadius::same(4), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    if response.has_focus() {
        let edge = Stroke::new(1.0, theme::FOCUS);
        ui.painter().rect_stroke(square.expand(2.0), CornerRadius::same(5), edge, StrokeKind::Inside);
    }
    if *on {
        let at = |x: f32, y: f32| square.min + Vec2::new(x, y);
        let points = vec![at(3.3, 8.3), at(6.4, 11.5), at(12.7, 4.5)];
        ui.painter().line(points, Stroke::new(2.0, theme::ON_PRIMARY));
    }
    ui.painter().galley(
        Pos2::new(rect.min.x + 24.0, rect.min.y + (size.y - galley.size().y) / 2.0),
        galley,
        color,
    );
    if ui.is_enabled() {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    tip(response, hint).named(text)
}

/// The color of text on a control.
pub fn ink(ui: &Ui) -> Color32 {
    if ui.is_enabled() { theme::TEXT } else { theme::DISABLED }
}
/// The line around a field.
pub fn edge(ui: &Ui, focused: bool) -> Color32 {
    match (ui.is_enabled(), focused) {
        (false, _) => theme::LINE_OFF,
        (_, true) => theme::FIELD_FOCUS,
        _ => theme::CONTROL_LINE,
    }
}
/// The box that something is typed in.
pub fn sunken(ui: &Ui, rect: Rect, focused: bool) {
    let fill = if ui.is_enabled() { theme::FIELD } else { theme::CONTROL_OFF };
    let line = Stroke::new(1.0, edge(ui, focused));
    ui.painter().rect(rect, CornerRadius::same(6), fill, line, StrokeKind::Inside);
}
/// One line of text. Enter and leaving the field both end the input.
pub fn field(ui: &mut Ui, name: &str, text: &mut String, hint: &str, width: f32) -> Response {
    let id = ui.scope_id().with(name);
    let focused = ui.memory(|m| m.has_focus(id));
    let frame = egui::Frame::new()
        .fill(if ui.is_enabled() { theme::FIELD } else { theme::CONTROL_OFF })
        .stroke(Stroke::new(1.0, edge(ui, focused)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(9, 0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(frame)
        .hint_text(egui::RichText::new(hint).color(theme::PLACEHOLDER))
        .text_color(ink(ui))
        .align(egui::Align2::LEFT_CENTER)
        .min_size(Vec2::new(0.0, HEIGHT))
        .desired_width(width);
    ui.add(edit).named(name)
}
/// Several lines of text. Tab leaves the field.
pub fn text_area(ui: &mut Ui, name: &str, text: &mut String, hint: &str, size: Vec2) -> Response {
    let id = ui.scope_id().with(name);
    let line = if ui.memory(|m| m.has_focus(id)) { theme::FIELD_FOCUS } else { theme::rgb(0x3c_46_53) };
    let (_, rect) = ui.allocate_space(size);
    let edge = Stroke::new(1.0, line);
    ui.painter().rect(rect, 6.0, theme::TEXT_AREA, edge, egui::StrokeKind::Inside);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(1.0)).id_salt(name));
    let edit = TextEdit::multiline(text)
        .id(id)
        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(9, 7)))
        .hint_text(egui::RichText::new(hint).color(theme::PLACEHOLDER))
        .desired_rows(1)
        .min_size(Vec2::new(0.0, size.y - 2.0))
        .desired_width(f32::INFINITY);
    let area = egui::ScrollArea::vertical().id_salt(name).auto_shrink(false);
    area.show(&mut inside, |ui| ui.add(edit)).inner.named(name)
}

/// Give a field the keys with all of its text selected, so typing replaces it.
pub fn take_keys(field: &Response, text: &str) {
    let mut state = TextEdit::load_state(&field.ctx, field.id).unwrap_or_default();
    let at = egui::text::CCursor::new;
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(at(0), at(text.chars().count()))));
    state.store(&field.ctx, field.id);
    field.request_focus();
}

/// What is being typed into a number field.
#[derive(Clone)]
struct Typed {
    text: String,
    /// The number after the last frame, and whether this field had just changed it.
    value: f64,
    ours: bool,
}
/// Whether a number is being typed.
pub fn typing(ui: &Ui) -> bool {
    let id = ui.memory(|m| m.focused());
    id.is_some_and(|id| ui.data(|d| d.get_temp::<Typed>(id.with("typed")).is_some()))
}
/// A number that can be typed, stepped with the arrows, and that always stays in range.
/// It counts once Enter is pressed or the field is left, not with every digit.
pub struct Number<'a> {
    pub name: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    pub range: RangeInclusive<f64>,
    pub step: f64,
    pub decimals: usize,
    pub width: f32,
    pub centered: bool,
    /// It counts with every digit. For dialogs that show what they are about to do.
    pub live: bool,
    /// What a zero is called while nobody edits it.
    pub zero: &'a str,
    pub tip: &'a str,
}
impl Default for Number<'_> {
    fn default() -> Self {
        Self {
            name: "number",
            before: "",
            after: "",
            range: 0.0..=1.0,
            step: 1.0,
            decimals: 0,
            width: 96.0,
            centered: false,
            live: false,
            zero: "",
            tip: "",
        }
    }
}
impl<'a> Number<'a> {
    pub fn whole(name: &'a str, range: RangeInclusive<i32>) -> Self {
        Self { name, range: f64::from(*range.start())..=f64::from(*range.end()), ..Self::default() }
    }
    /// True when the value changed.
    pub fn show(self, ui: &mut Ui, value: &mut i32) -> bool {
        self.show_in(ui, value, None).changed()
    }
    /// A whole number at a place, or where the next control comes.
    pub fn show_in(self, ui: &mut Ui, value: &mut i32, place: Option<Rect>) -> Response {
        let mut number = f64::from(*value);
        let response = self.show_at(ui, &mut number, place);
        *value = number as i32;
        response
    }
    pub fn show_float(self, ui: &mut Ui, value: &mut f64) -> bool {
        let before = *value;
        self.show_at(ui, value, None);
        *value != before
    }
    fn fit(&self, n: f64) -> f64 {
        let scale = 10_f64.powi(self.decimals as i32);
        ((n * scale).round() / scale).clamp(*self.range.start(), *self.range.end())
    }
    pub fn show_at(self, ui: &mut Ui, value: &mut f64, place: Option<Rect>) -> Response {
        const ARROWS: f32 = 18.0;
        let rect = place.unwrap_or_else(|| ui.allocate_space(Vec2::new(self.width, HEIGHT)).1);
        let id = ui.scope_id().with(self.name);
        let typed = id.with("typed");
        let enabled = ui.is_enabled();
        let focused = ui.memory(|m| m.has_focus(id));
        let plain = |n: f64| format!("{n:.*}", self.decimals);
        let word = !self.zero.is_empty() && !focused && *value == 0.0;
        let shown = match word {
            true => self.zero.to_owned(),
            false => format!("{}{}", plain(*value), self.after),
        };
        let editing: Option<Typed> = ui.data(|d| d.get_temp(typed));
        // Something else may set the number meanwhile. An answer to what was typed here, such
        // as a limit, must not take the text away.
        let current = editing.filter(|t| t.ours || t.value == *value).map(|t| t.text);
        let mut text = current.clone().unwrap_or(shown);
        let mut steps = 0.0;
        if focused && enabled {
            ui.input_mut(|i| {
                for (key, by) in
                    [(Key::ArrowUp, 1.0), (Key::ArrowDown, -1.0), (Key::PageUp, 10.0), (Key::PageDown, -10.0)]
                {
                    steps += by * i.count_and_consume_key(Modifiers::NONE, key) as f64;
                }
            });
        }
        sunken(ui, rect, focused);
        let inner =
            Rect::from_min_max(rect.min + Vec2::new(1.0, 1.0), rect.max - Vec2::new(ARROWS + 1.0, 1.0));
        let align = if self.centered { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER };
        let mut edit = TextEdit::singleline(&mut text)
            .id(id)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(7, 0)))
            .align(align)
            .text_color(match (enabled, word) {
                (false, _) => theme::DISABLED,
                (_, true) => theme::MUTED,
                _ => theme::TEXT,
            })
            .min_size(inner.size())
            .desired_width(inner.width() - 14.0);
        // What stands before the number stays while it is typed.
        let caption = self.before.trim_end();
        if !word && !caption.is_empty() {
            edit = edit.prefix(egui::RichText::new(caption).color(ink(ui)));
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(self.name));
        child.spacing_mut().interact_size.y = inner.height();
        let mut response = child.add_enabled(enabled, edit);
        let before = *value;
        let read = |text: &str| {
            let n: Option<f64> = text.trim().replace(',', ".").replace('−', "-").parse().ok();
            n.filter(|n| n.is_finite())
        };
        if response.gained_focus() || (response.has_focus() && current.is_none()) {
            // Only the number, all of it selected, so typing replaces it.
            text = plain(*value);
            take_keys(&response, &text);
        } else if response.lost_focus() {
            // Also with Esc, which only gives the keys back to the view.
            if let Some(n) = current.as_ref().and_then(|_| read(&text)) {
                *value = self.fit(n);
            }
            ui.data_mut(|d| d.remove::<Typed>(typed));
        } else if response.has_focus()
            && let Some(n) = read(&text).filter(|_| self.live)
        {
            *value = self.fit(n);
        }
        for up in [true, false] {
            let middle = rect.center().y;
            let (top, bottom) = if up { (rect.min.y + 1.0, middle) } else { (middle, rect.max.y - 1.0) };
            let half = Rect::from_min_max(
                Pos2::new(rect.max.x - ARROWS - 1.0, top),
                Pos2::new(rect.max.x - 1.0, bottom),
            );
            // Not `click_and_drag()`, or Tab would stop at both arrows on its way to the next field.
            let sense = if enabled { Sense::CLICK | Sense::DRAG } else { Sense::hover() };
            let r = ui.interact(half, id.with(if up { "up" } else { "down" }), sense).named(&format!(
                "{}{}",
                self.name,
                if up { "+" } else { "-" }
            ));
            let held = r.is_pointer_button_down_on();
            let since = id.with("held");
            let now = ui.input(|i| i.time);
            if held && ui.input(|i| i.pointer.any_pressed()) {
                steps += if up { 1.0 } else { -1.0 };
                ui.data_mut(|d| d.insert_temp(since, now + 0.4));
            } else if held {
                let next: f64 = ui.data(|d| d.get_temp(since)).unwrap_or(now + 0.4);
                if now >= next {
                    steps += if up { 1.0 } else { -1.0 };
                    ui.data_mut(|d| d.insert_temp(since, now + 0.05));
                }
                ui.ctx().request_repaint();
            }
            let corner = if up {
                CornerRadius { ne: 5, ..CornerRadius::ZERO }
            } else {
                CornerRadius { se: 5, ..CornerRadius::ZERO }
            };
            let fill = if r.hovered() && enabled { theme::rgb(0x38_44_56) } else { theme::rgb(0x25_2a32) };
            ui.painter().rect_filled(half, corner, fill);
            let (c, d) = (half.center(), if up { 1.6 } else { -1.6 });
            let points = vec![c + Vec2::new(-3.6, d), c + Vec2::new(0.0, -d), c + Vec2::new(3.6, d)];
            let color = if enabled { theme::rgb(0xad_ba_c9) } else { theme::DISABLED };
            ui.painter().line(points, Stroke::new(1.5, color));
        }
        if steps != 0.0 {
            *value = self.fit(*value + steps * self.step);
            text = plain(*value);
        }
        if response.has_focus() {
            let now = Typed { text, value: *value, ours: *value != before };
            ui.data_mut(|d| d.insert_temp(typed, now));
        }
        if *value != before {
            response.mark_changed();
        }
        tip(response, self.tip).named(self.name)
    }
}

/// A list that opens below its field. True when another entry was chosen.
pub fn combo<T: AsRef<str>>(ui: &mut Ui, name: &str, chosen: &mut usize, items: &[T], width: f32) -> bool {
    let id = ui.scope_id().with(name);
    let before = *chosen;
    let text = items.get(*chosen).map_or("", |t| t.as_ref());
    let (_, rect) = ui.allocate_space(Vec2::new(width, HEIGHT));
    let enabled = ui.is_enabled();
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let popup = egui::Popup::default_response_id(&response);
    let open = egui::Popup::is_id_open(ui.ctx(), popup);
    let fill = match (enabled, response.hovered() || open) {
        (false, _) => theme::CONTROL_OFF,
        (_, true) => theme::CONTROL_HOVER,
        _ => theme::CONTROL,
    };
    let line_color = if response.has_focus() { theme::FOCUS } else { edge(ui, false) };
    ui.painter().rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, line_color), StrokeKind::Inside);
    let at = rect.left_center() + Vec2::new(10.0, 0.0);
    line(ui, at, Align2::LEFT_CENTER, text, font(13.0, 400), ink(ui), width - 36.0);
    icons::paint(ui, Icon::Down, rect.right_center() - Vec2::new(14.0, 0.0), 12.0, theme::rgb(0xad_ba_c9));
    if response.has_focus() {
        let step = ui.input_mut(|i| {
            i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown) as i32
                - i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp) as i32
        });
        *chosen = (*chosen as i32 + step).clamp(0, items.len().max(1) as i32 - 1) as usize;
    }
    let response = if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response };
    let popup = egui::Popup::menu(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    popup.width(width - 12.0).show(|ui| {
        ui.set_min_width(width - 12.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let (row, height) = (super::menu::ROW, 320.0);
        let mut area = egui::ScrollArea::vertical().max_height(height);
        if !open || *chosen != before {
            // Start at the chosen entry, and follow the arrow keys.
            area = area.vertical_scroll_offset((*chosen as f32 * row - (height - row) / 2.0).max(0.0));
        }
        area.show_rows(ui, row, items.len(), |ui, seen| {
            for i in seen {
                let item = items[i].as_ref();
                let r = super::menu::row(ui, item, "", None, i == *chosen, true, width - 12.0);
                if r.named(item).clicked() {
                    *chosen = i;
                    ui.close();
                }
            }
        });
    });
    response.widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, enabled, text));
    response.named(name);
    *chosen != before
}

/// A whole number on a line. True while it changes.
pub fn slider(ui: &mut Ui, name: &str, value: &mut i32, range: RangeInclusive<i32>, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click_and_drag());
    let (low, high) = (*range.start() as f32, *range.end() as f32);
    let before = *value;
    let (left, right) = (rect.min.x + 8.0, rect.max.x - 8.0);
    if response.is_pointer_button_down_on()
        && let Some(at) = response.interact_pointer_pos()
    {
        let t = ((at.x - left) / (right - left)).clamp(0.0, 1.0);
        *value = (low + t * (high - low)).round() as i32;
    }
    if response.has_focus() {
        ui.memory_mut(|m| {
            let arrows =
                egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
            m.set_focus_lock_filter(response.id, arrows);
        });
        let step = ui.input_mut(|i| {
            let mut count = |key| i.count_and_consume_key(Modifiers::NONE, key) as i32;
            count(Key::ArrowRight) + count(Key::ArrowUp) - count(Key::ArrowLeft) - count(Key::ArrowDown)
        });
        *value = (*value + step).clamp(*range.start(), *range.end());
    }
    let t = (*value as f32 - low) / (high - low).max(1.0);
    let (x, y) = (left + t * (right - left), rect.center().y);
    let groove = |from: f32, to: f32, color| {
        let r = Rect::from_min_max(Pos2::new(from, y - 2.0), Pos2::new(to, y + 2.0));
        ui.painter().rect_filled(r, CornerRadius::same(2), color);
    };
    groove(left, right, theme::rgb(0x41_47_52));
    groove(left, x, theme::rgb(0x58_d4_af));
    let handle = if response.has_focus() { theme::rgb(0xb4_e1_ff) } else { theme::CHECK };
    ui.painter().circle_filled(Pos2::new(x, y), if response.hovered() { 7.5 } else { 7.0 }, handle);
    response.widget_info(|| WidgetInfo::slider(ui.is_enabled(), f64::from(*value), name));
    response.on_hover_cursor(CursorIcon::PointingHand).named(name);
    *value != before
}
pub fn progress(ui: &mut Ui, part: f32, width: f32) {
    let (_, rect) = ui.allocate_space(Vec2::new(width, 4.0));
    ui.painter().rect_filled(rect, CornerRadius::same(2), theme::rgb(0x37_3e_47));
    let done = Rect::from_min_size(rect.min, Vec2::new(width * part.clamp(0.0, 1.0), 4.0));
    ui.painter().rect_filled(done, CornerRadius::same(2), theme::PRIMARY);
}

/// The list look for rows of any content: stripes, hover and selection. Only the rows in
/// sight are built, so a list can have a million of them.
pub fn rows(
    ui: &mut Ui,
    name: &str,
    size: Vec2,
    height: f32,
    count: usize,
    chosen: Option<usize>,
    mut row: impl FnMut(&mut Ui, usize, Rect, Color32),
) -> Option<Response> {
    let mut hit = None;
    let frame = egui::Frame::new().fill(theme::LIST).stroke(Stroke::new(1.0, theme::LINE)).corner_radius(6);
    frame.show(ui, |ui| {
        ui.set_min_size(size - Vec2::splat(2.0));
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = egui::ScrollArea::vertical().id_salt(name).auto_shrink(false).max_height(size.y - 2.0);
        area.show_rows(ui, height, count, |ui, seen| {
            for i in seen {
                let width = ui.available_width();
                let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
                let on = chosen == Some(i);
                let fill = match (on, response.hovered()) {
                    (true, _) => theme::ROW_ON,
                    (_, true) => theme::ROW_HOVER,
                    _ if i % 2 == 1 => theme::ROW_ALT,
                    _ => theme::LIST,
                };
                ui.painter().rect_filled(rect, 0.0, fill);
                row(ui, i, rect, if on { theme::ROW_ON_TEXT } else { theme::TEXT });
                if response.has_focus() {
                    ui.painter().rect_stroke(rect, 4.0, Stroke::new(1.0, theme::FOCUS), StrokeKind::Inside);
                }
                let response = response.named(&format!("{name}:{i}"));
                if response.clicked() || response.double_clicked() || response.secondary_clicked() {
                    hit = Some((i, response));
                }
            }
        });
    });
    hit.map(|(i, r)| {
        r.ctx.data_mut(|d| d.insert_temp(Id::unique("chosen row"), i));
        r
    })
}
/// Which row the response of `rows` belongs to.
pub fn row_of(response: &Response) -> usize {
    response.ctx.data(|d| d.get_temp(Id::unique("chosen row"))).unwrap_or_default()
}
