//! The column at the right: blocks, parts and Assist.

use super::editor::{Editor, Frame, Tab};
use super::icons::Icon;
use super::theme;
use super::widgets::{Button, icon_button};
use super::{assist, blocks, dialogs, parts};
use egui::{Rect, Ui, UiBuilder, vec2};

pub const WIDTH: f32 = 318.0;

pub fn show(ed: &mut Editor, ui: &mut Ui, _: &Frame) {
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, theme::WINDOW);
    let agent = if assist::ready(ed) {
        "An agent has a proposal for you  ·  Ctrl+K"
    } else if assist::connected(ed) {
        "An agent has read this project  ·  Ctrl+K"
    } else {
        "Strata Assist  ·  Ctrl+K"
    };
    let tabs = [
        (Tab::Blocks, "Blocks", Icon::Library, ""),
        (Tab::Parts, "Parts", Icon::Layers, ""),
        (Tab::Assist, "Assist", Icon::Assist, agent),
    ];
    let mut at = area.min + vec2(9.0, 13.0);
    let width = ((area.width() - 18.0 - 2.0 * 34.0 - 4.0 * 2.0) / 3.0).floor();
    for (tab, text, icon, tip) in tabs {
        let checked = ed.tab == tab;
        let button = Button { text, icon: Some((icon, 18.0)), checked, tip, ..Button::default() };
        let place = Rect::from_min_size(at, vec2(width, 30.0));
        if button.show(ui, place).clicked() {
            if tab == Tab::Assist { assist::open(ed) } else { ed.show_tab(tab) }
        }
        if tab == Tab::Assist && assist::connected(ed) {
            // Bright while a proposal waits.
            let color = if assist::ready(ed) { theme::PRIMARY } else { theme::ICON_ON };
            ui.painter().circle(place.right_top() + vec2(-7.0, 7.0), 3.5, color, (1.5, theme::WINDOW));
        }
        at.x += width + 2.0;
    }
    let mut small = |ed: &mut Editor, icon, tip, open: fn(&mut Editor)| {
        if icon_button(ui, Rect::from_min_size(at, vec2(34.0, 30.0)), icon, 18.0, false, true, tip).clicked()
        {
            open(ed);
        }
        at.x += 36.0;
    };
    small(ed, Icon::List, "Material list  ·  Ctrl+M", dialogs::materials::open);
    small(ed, Icon::Check, "Check build  ·  Ctrl+Shift+M", dialogs::checks::open);

    let page = Rect::from_min_max(area.min + vec2(0.0, 49.0), area.max);
    let name = match ed.tab {
        Tab::Blocks => "blocks",
        Tab::Parts => "parts",
        Tab::Assist => "assist",
    };
    ui.scope_builder(UiBuilder::new().max_rect(page).id_salt(name), |ui| match ed.tab {
        Tab::Blocks => blocks::show(ed, ui),
        Tab::Parts => parts::show(ed, ui),
        Tab::Assist => assist::show(ed, ui),
    });
}
/// Another project was opened.
pub fn loaded(ed: &mut Editor) {
    blocks::loaded(ed);
    parts::loaded(ed);
    assist::loaded(ed);
    dialogs::team::leave(ed);
}
