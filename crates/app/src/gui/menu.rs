//! Menus: rows with icons, ticks and shortcuts, all made from the table of commands.

use super::commands::Command;
use super::editor::Editor;
use super::icons::{self, Icon};
use super::theme::{self, font};
use super::widgets::{Name, horizontal_line, line, tip};
use egui::containers::menu::SubMenu;
use egui::{Align2, Color32, CursorIcon, Popup, Response, Sense, Ui, Vec2};

/// What a menu shows from top to bottom.
pub enum Entry {
    Item(&'static Command),
    Line,
    Sub(&'static str, &'static [Entry]),
    /// Open the submenu only when this holds.
    SubWhen(&'static str, &'static [Entry], fn(&Editor) -> bool),
}
pub const ROW: f32 = 28.0;
/// Where the text of a row begins, after ticks and icons.
const INDENT: f32 = 32.0;

/// One row of a menu.
pub fn row(
    ui: &mut Ui,
    text: &str,
    keys: &str,
    icon: Option<Icon>,
    on: bool,
    enabled: bool,
    width: f32,
) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, ROW), sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, enabled, on, text));
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 4.0, theme::MENU_HOVER);
    }
    let color = if enabled { theme::TEXT } else { theme::rgb(0x8d_97_a6) };
    let mark = rect.left_center() + Vec2::new(15.0, 0.0);
    match (on, icon) {
        (true, _) => icons::paint(ui, Icon::Tick, mark, 16.0, theme::ICON_ON),
        (_, Some(which)) => icons::paint(ui, which, mark, 16.0, if enabled { theme::ICON } else { color }),
        _ => {}
    }
    let at = rect.left_center() + Vec2::new(INDENT, 0.0);
    line(ui, at, Align2::LEFT_CENTER, text, font(13.0, 400), color, width - INDENT - 8.0);
    let at = rect.right_center() - Vec2::new(12.0, 0.0);
    line(
        ui,
        at,
        Align2::RIGHT_CENTER,
        keys,
        font(12.0, 400),
        if enabled { theme::TINY } else { color },
        160.0,
    );
    if enabled { response.on_hover_cursor(CursorIcon::PointingHand) } else { response }
}
fn text_width(ui: &Ui, text: &str, size: f32) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font(size, 400), Color32::WHITE).size().x
}
/// The rows of a menu. Runs what is clicked.
pub fn entries(ui: &mut Ui, ed: &mut Editor, entries: &'static [Entry]) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let mut width: f32 = 190.0;
    for entry in entries {
        width = width.max(match entry {
            Entry::Item(c) => {
                let keys = if c.keys.is_empty() { 0.0 } else { text_width(ui, c.keys, 12.0) + 24.0 };
                INDENT + text_width(ui, &(c.text)(ed), 13.0) + keys + 14.0
            }
            Entry::Sub(text, _) | Entry::SubWhen(text, ..) => INDENT + text_width(ui, text, 13.0) + 40.0,
            Entry::Line => 0.0,
        });
    }
    for entry in entries {
        match entry {
            Entry::Line => {
                let (_, rect) = ui.allocate_space(Vec2::new(width, 11.0));
                horizontal_line(
                    ui,
                    rect.min.x + 4.0..rect.max.x - 4.0,
                    rect.center().y,
                    theme::rgb(0x38_3d_45),
                );
            }
            Entry::Item(c) => {
                let (enabled, on) = ((c.when)(ed), c.on.is_some_and(|on| on(ed)));
                let text = (c.text)(ed);
                let response = row(ui, &text, c.keys, c.icon, on, enabled, width).named(c.id);
                let why = if enabled { c.tip } else { c.why };
                if tip(response, why).clicked() {
                    ui.close();
                    (c.run)(ed);
                }
            }
            Entry::Sub(text, inner) => submenu(ui, ed, text, inner, true, width),
            Entry::SubWhen(text, inner, when) => {
                let enabled = when(ed);
                submenu(ui, ed, text, inner, enabled, width);
            }
        }
    }
}
fn submenu(ui: &mut Ui, ed: &mut Editor, text: &str, inner: &'static [Entry], enabled: bool, width: f32) {
    let response = row(ui, text, "", None, false, enabled, width).named(text);
    let at = response.rect.right_center() - Vec2::new(14.0, 0.0);
    icons::paint(ui, Icon::Right, at, 12.0, if enabled { theme::TINY } else { theme::DISABLED });
    if enabled {
        SubMenu::new().show(ui, &response, |ui| entries(ui, ed, inner));
    }
}
/// The menu that belongs to a button. It opens below, 4 pixels away.
pub fn under(ed: &mut Editor, button: &Response, list: &'static [Entry]) {
    Popup::menu(button).gap(4.0).show(|ui| entries(ui, ed, list));
}
/// Header menus: with one open, the pointer opens the next by moving over it.
pub fn bar(ed: &mut Editor, ui: &Ui, buttons: &[(Response, &'static [Entry])]) {
    let ctx = ui.ctx();
    let id = |r: &Response| Popup::default_response_id(r);
    let open = buttons.iter().position(|(r, _)| Popup::is_id_open(ctx, id(r)));
    if let Some(now) = open {
        let pointer = ctx.pointer_hover_pos();
        let moved = ui.input(|i| i.pointer.is_moving());
        let over = buttons.iter().position(|(r, _)| pointer.is_some_and(|p| r.rect.contains(p)));
        let step = ui.input(|i| {
            i32::from(i.key_pressed(egui::Key::ArrowRight)) - i32::from(i.key_pressed(egui::Key::ArrowLeft))
        });
        let submenu = step != 0 && {
            let menu = id(&buttons[now].0);
            !egui::containers::menu::MenuState::is_deepest_open_sub_menu(ctx, menu)
        };
        let count = buttons.len() as i32;
        let next = match over.filter(|_| moved) {
            Some(i) => i,
            None if step != 0 && !submenu => (now as i32 + step).rem_euclid(count) as usize,
            None => now,
        };
        if next != now {
            Popup::open_id(ctx, id(&buttons[next].0));
        }
    }
    for (response, list) in buttons {
        under(ed, response, list);
    }
}
