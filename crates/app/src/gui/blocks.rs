//! The block library: search, categories, favorites and the block in hand. The options of
//! the tool come below it, from the bottom up, so the tiles never move because of them.

pub mod find;
mod grid;
pub mod picker;
pub mod pictures;

use super::editor::{Editor, Tab};
use super::icons::{self, Icon};
use super::theme::{self, font};
use super::widgets::{Button, Kind, Name, horizontal_line, icon_button, line, tip};
use super::{dialogs, float, menu, options};
use egui::text::{CCursor, CCursorRange};
use egui::{Align2, Color32, Event, EventFilter, Key, Modifiers, Rect, Stroke, StrokeKind, TextEdit, Ui};
use egui::{UiBuilder, pos2, vec2};
use find::{CATEGORIES, USED};
use std::cell::OnceCell;
use strata_assets::catalog;
use strata_core::connect::placement_default;
use strata_core::number;
use strata_core::{Id, try_block};

#[derive(Default)]
pub struct State {
    pub query: String,
    /// A position in `CATEGORIES`.
    pub category: usize,
    /// Only favorites.
    pub starred: bool,
    /// What the grid shows.
    pub items: Vec<Id>,
    listed: Option<Listed>,
    favorites: OnceCell<Vec<Id>>,
    /// Counts changes of the favorites.
    changes: u64,
    /// Put the keys into the search field in the next frame.
    find: bool,
    pub grid: grid::Grid,
}
/// Everything that decides what is listed.
#[derive(Clone, PartialEq)]
struct Listed {
    query: String,
    category: usize,
    starred: bool,
    revision: i64,
    favorites: u64,
}
impl State {
    /// The entries are states someone chose, not blocks that still get their usual form.
    fn exact(&self) -> bool {
        self.starred || self.category == USED
    }
}

/// Another project was opened.
pub fn loaded(ed: &mut Editor) {
    ed.show_tab(Tab::Blocks);
    ed.blocks.listed = None;
}
/// Put the keys into the search field.
pub fn search(ed: &mut Editor) {
    ed.show_tab(Tab::Blocks);
    ed.blocks.find = true;
}
/// In the order they were added.
pub fn favorites(ed: &Editor) -> &[Id] {
    ed.blocks.favorites.get_or_init(|| {
        let names = ed.settings.list("favorites").unwrap_or_default();
        names.iter().filter_map(|n| try_block(n).ok()).filter(|id| !id.is_air()).collect()
    })
}
pub fn is_favorite(ed: &Editor, id: Id) -> bool {
    favorites(ed).contains(&id)
}
pub fn toggle_favorite(ed: &mut Editor, id: Id) {
    ed.settings.refresh("favorites");
    ed.blocks.favorites = OnceCell::new();
    let mut list = favorites(ed).to_vec();
    if let Some(i) = list.iter().position(|f| *f == id) {
        list.remove(i);
        ed.toast("Removed from favorites");
    } else {
        list.push(id);
        ed.toast(format!("{} added to favorites", id.title()));
    }
    ed.settings.set("favorites", list.iter().map(|id| id.name().to_owned()).collect::<Vec<_>>());
    ed.blocks.favorites = OnceCell::from(list);
    ed.blocks.changes += 1;
}
fn equip(ed: &mut Editor, id: Id) {
    ed.equip(if ed.blocks.exact() { id } else { placement_default(id) });
}

/// Find out what to list. It takes well under a millisecond, so every letter counts at once.
fn list(ed: &mut Editor) {
    let s = &ed.blocks;
    let now = Listed {
        query: s.query.clone(),
        category: s.category,
        starred: s.starred,
        revision: if s.category == USED { ed.world.revision } else { 0 },
        favorites: if s.starred { s.changes } else { 0 },
    };
    if s.listed.as_ref() == Some(&now) {
        return;
    }
    let used = if s.category == USED { find::used(&ed.world) } else { Vec::new() };
    let mut items = match (s.starred, s.category == USED) {
        (false, true) => used,
        (true, true) => favorites(ed).iter().copied().filter(|id| used.contains(id)).collect(),
        (true, false) => favorites(ed).to_vec(),
        (false, false) => catalog().to_vec(),
    };
    items.retain(|id| CATEGORIES[now.category].has(*id));
    let s = &mut ed.blocks;
    s.items = find::matching(&s.query, items);
    // A change of the project or a favorite leaves the list where it is.
    let before = s.listed.replace(now);
    let kind = |l: &Listed| (l.query.clone(), l.category, l.starred);
    if before.as_ref().map(kind) != s.listed.as_ref().map(kind) {
        s.grid.jump(0.0);
    }
}

const SEARCH: &str = "Press / to search. Press Down to browse results or Enter to equip the first block.";

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    let page = ui.max_rect();
    let (left, right) = (page.min.x + 16.0, page.max.x - 16.0);
    let top = page.min.y + 9.0;
    search_field(ed, ui, Rect::from_min_max(pos2(left, top), pos2(right, top + 32.0)));
    filters(ed, ui, Rect::from_min_max(pos2(left, top + 42.0), pos2(right, top + 76.0)));
    list(ed);

    let height = options::height(ed, ui, page.width());
    let below = page.max.y - height;
    let block = below - 68.0;
    grid::show(
        ed,
        ui,
        Rect::from_min_max(pos2(page.min.x + 13.0, top + 81.0), pos2(page.max.x - 6.0, block)),
    );
    horizontal_line(ui, page.min.x..page.max.x, block, theme::LINE);
    in_hand(ed, ui, Rect::from_min_max(pos2(page.min.x, block + 1.0), pos2(page.max.x, below)));
    horizontal_line(ui, page.min.x..page.max.x, below - 1.0, theme::LINE);
    let place = Rect::from_min_max(pos2(page.min.x, below), page.max);
    ui.scope_builder(UiBuilder::new().max_rect(place).id_salt("options"), |ui| options::show(ed, ui));
}

fn search_field(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let id = egui::Id::unique("block search");
    if std::mem::take(&mut ed.blocks.find) {
        ui.memory_mut(|m| m.request_focus(id));
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = CCursor::new(ed.blocks.query.chars().count());
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
        state.store(ui.ctx(), id);
        // The slash that led here is not part of the search.
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
    }
    let focused = ui.memory(|m| m.has_focus(id));
    let pressed = |ui: &Ui, key| focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let (down, escape) = (pressed(ui, Key::ArrowDown), pressed(ui, Key::Escape));

    let edge = if focused { theme::FIELD_FOCUS } else { theme::CONTROL_LINE };
    ui.painter().rect(rect, 6.0, theme::FIELD, Stroke::new(1.0, edge), StrokeKind::Inside);
    icons::paint(ui, Icon::Search, rect.left_center() + vec2(17.0, 0.0), 15.0, theme::ICON);
    let inner = Rect::from_min_max(rect.min + vec2(37.0, 1.0), rect.max - vec2(30.0, 1.0));
    let edit = TextEdit::singleline(&mut ed.blocks.query)
        .id(id)
        .frame(egui::Frame::NONE)
        .align(Align2::LEFT_CENTER)
        .char_limit(200)
        .hint_text(egui::RichText::new("Search blocks   ( / )").color(theme::PLACEHOLDER))
        .min_size(inner.size())
        .desired_width(inner.width())
        .event_filter(EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            tab: false,
            escape: true,
        });
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("search"));
    let response = child.add(edit);
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let response = tip(response, SEARCH).named("blockSearch");

    if !ed.blocks.query.is_empty() {
        let cross = Rect::from_center_size(rect.right_center() - vec2(17.0, 0.0), vec2(24.0, 24.0));
        if icon_button(ui, cross, Icon::Close, 11.0, false, true, "Clear search").clicked() {
            ed.blocks.query.clear();
            response.request_focus();
        }
    }
    if entered || down {
        // Letters typed in this very frame count too.
        list(ed);
    }
    if entered && let Some(first) = ed.blocks.items.first().copied() {
        equip(ed, first);
    }
    if down {
        grid::focus(ed, ui, 0);
    }
    if escape {
        response.surrender_focus();
    }
}

fn filters(ed: &mut Editor, ui: &mut Ui, row: Rect) {
    let square = |x: f32| Rect::from_min_size(pos2(x, row.min.y), vec2(34.0, 34.0));
    // The count keeps its room, so the box does not change with every letter.
    let category = Rect::from_min_size(row.min + vec2(0.0, 1.0), vec2(row.width() - 122.0, 30.0));
    let name = CATEGORIES[ed.blocks.category].name;
    let button = Button { name: "category", kind: Kind::Boxed, ..Button::default() }.show(ui, category);
    let at = category.left_center() + vec2(11.0, 0.0);
    line(ui, at, Align2::LEFT_CENTER, name, font(13.0, 550), theme::TEXT, category.width() - 40.0);
    icons::paint(ui, Icon::Down, category.right_center() - vec2(16.0, 0.0), 15.0, theme::ICON);
    egui::Popup::menu(&button).gap(4.0).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, c) in CATEGORIES.iter().enumerate() {
            let on = i == ed.blocks.category;
            if menu::row(ui, c.name, "", None, on, true, 222.0).named(c.name).clicked() {
                ed.blocks.category = i;
                ui.close();
            }
        }
    });
    list(ed);

    let count = number(ed.blocks.items.len() as i64);
    let at = pos2(square(row.max.x - 76.0).min.x - 8.0, category.center().y);
    line(ui, at, Align2::RIGHT_CENTER, &count, font(12.0, 400), theme::TINY, 40.0);
    let star = Button {
        icon: Some((Icon::Star, 16.0)),
        kind: Kind::Boxed,
        checked: ed.blocks.starred,
        name: "favorites",
        tip: "Show favorites  ·  Right-click a block to favorite it",
        ..Button::default()
    };
    if star.show(ui, square(row.max.x - 76.0)).clicked() {
        ed.blocks.starred ^= true;
    }
    let palettes = Button {
        icon: Some((Icon::Palette, 16.0)),
        kind: Kind::Boxed,
        name: "palettes",
        tip: "Saved hotbar palettes  ·  Ctrl+Shift+P",
        ..Button::default()
    };
    if palettes.show(ui, square(row.max.x - 34.0)).clicked() {
        dialogs::palettes::open(ed);
    }
}

/// The block that the tools use, with its full state.
fn in_hand(ed: &mut Editor, ui: &mut Ui, row: Rect) {
    let id = ed.tools.settings.selected;
    let y = row.center().y;
    float::block_icon(ed, ui, id, pos2(row.min.x + 39.0, y), 43.0, Color32::WHITE);
    let x = row.min.x + 71.0;
    let width = row.max.x - 16.0 - 34.0 - 10.0 - x;
    let name =
        line(ui, pos2(x, y - 11.0), Align2::LEFT_CENTER, &id.title(), font(15.0, 650), theme::TEXT, width);
    let state =
        line(ui, pos2(x, y + 11.5), Align2::LEFT_CENTER, id.name(), font(12.0, 400), theme::TINY, width);
    let over = ui.interact(name.union(state), ui.scope_id().with("block in hand"), egui::Sense::hover());
    tip(over, id.name()).named("blockInHand");
    let button = Button {
        icon: Some((Icon::Settings, 16.0)),
        kind: Kind::Boxed,
        name: "blockStateButton",
        tip: "Block state…",
        ..Button::default()
    };
    let place = Rect::from_center_size(pos2(row.max.x - 33.0, y), vec2(34.0, 34.0));
    if button.show(ui, place).clicked() {
        dialogs::state::open(ed);
    }
}
