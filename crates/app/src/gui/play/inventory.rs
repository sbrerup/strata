//! All blocks and the nine slots, while playing.

use crate::gui::blocks::pictures::Pictures;
use crate::gui::blocks::{favorites, find, is_favorite, toggle_favorite};
use crate::gui::dialog::Dialog;
use crate::gui::editor::Editor;
use crate::gui::float::{block_icon, star};
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font, rgb};
use crate::gui::widgets::{Button, Kind, Name, icon_button, line, square, tip};
use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::text_edit::TextEditState;
use egui::{
    Align, Align2, Color32, CursorIcon, Event, EventFilter, FontId, Key, Modifiers, PointerButton, Rect,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};
use strata_assets::catalog;
use strata_core::Id;
use strata_core::amount;
use strata_core::connect::placement_default;

const COLUMNS: usize = 5;
const CELL: f32 = 60.0;
const SLOT: f32 = 56.0;
/// Room for the scroll bar beside the tiles.
const BAR: f32 = 11.0;
const WIDTH: f32 = 9.0 * SLOT;
const GRID: f32 = COLUMNS as f32 * CELL;
/// The rows of the dialog, from the top: height and the gap below.
const ROWS: [(f32, f32); 5] = [(36.0, 12.0), (GRID, 12.0), (SLOT, 12.0), (16.0, 12.0), (32.0, 0.0)];
const TURN: &str = "Right-click a block\nto toggle a favorite.";

pub fn open(ed: &mut Editor) {
    let mut inventory = Inventory {
        query: String::new(),
        starred: false,
        items: Vec::new(),
        mark: None,
        by_keys: false,
        jump: None,
        offset: 0.0,
        note: TURN,
        pictures: Pictures::default(),
        large: Pictures::default(),
    };
    inventory.filter(ed);
    ed.show_dialog(inventory);
}

struct Inventory {
    query: String,
    /// Only favorites.
    starred: bool,
    items: Vec<Id>,
    /// The tile that the arrow keys are on.
    mark: Option<usize>,
    /// The keys moved last, not the pointer.
    by_keys: bool,
    /// Scroll here in the next frame.
    jump: Option<f32>,
    offset: f32,
    note: &'static str,
    pictures: Pictures,
    /// For the preview.
    large: Pictures,
}
#[derive(Default)]
struct Acts {
    equip: Option<Id>,
    favorite: Option<Id>,
    slot: Option<usize>,
    hovered: Option<Id>,
    close: bool,
}

impl Inventory {
    fn filter(&mut self, ed: &Editor) {
        let all = if self.starred { favorites(ed).to_vec() } else { catalog().to_vec() };
        self.items = find::matching(&self.query, all);
        self.mark = self.mark.filter(|_| !self.items.is_empty()).map(|m| m.min(self.items.len() - 1));
    }
    /// Another search shows its best matches.
    fn restart(&mut self, ed: &Editor) {
        self.filter(ed);
        (self.jump, self.note) = (Some(0.0), TURN);
    }
    /// The state that a tile puts into the hand.
    fn taken(&self, id: Id) -> Id {
        if self.starred { id } else { placement_default(id) }
    }
    fn current(&self, held: Id) -> Option<usize> {
        let exact = self.items.iter().position(|id| *id == held);
        exact.or_else(|| {
            let same = |id: &Id| id.name() == held.base();
            self.items.iter().position(same).filter(|_| !self.starred)
        })
    }
    fn move_to(&mut self, mark: usize) {
        let mark = mark.min(self.items.len().saturating_sub(1));
        (self.mark, self.by_keys) = ((!self.items.is_empty()).then_some(mark), true);
        let y = (mark / COLUMNS) as f32 * CELL;
        if y < self.offset {
            self.jump = Some(y);
        } else if y + CELL > self.offset + GRID {
            self.jump = Some(y + CELL - GRID);
        }
    }

    fn search(&mut self, ui: &mut Ui, ed: &mut Editor, row: Rect, acts: &mut Acts) {
        let star = Button {
            text: "Favorites",
            icon: Some((Icon::Star, 16.0)),
            kind: Kind::Boxed,
            checked: self.starred,
            name: "inventoryFavorites",
            tip: "Show favorites only",
            ..Button::default()
        };
        let place = Rect::from_min_max(pos2(row.max.x - star.width(ui) - 28.0, row.min.y), row.max);
        if star.show(ui, place).clicked() {
            self.starred ^= true;
            self.restart(ed);
        }
        let rect = Rect::from_min_max(row.min, pos2(place.min.x - 10.0, row.max.y));
        let id = search_id();
        let focused = ui.memory(|m| m.has_focus(id));
        if focused {
            self.search_keys(ui, acts);
        }
        let edge = if focused { theme::FIELD_FOCUS } else { theme::CONTROL_LINE };
        let frame = egui::Frame::new().fill(theme::FIELD).stroke(Stroke::new(1.0, edge)).corner_radius(6);
        let before = self.query.clone();
        let edit = TextEdit::singleline(&mut self.query)
            .id(id)
            .frame(frame.inner_margin(egui::Margin { left: 35, right: 32, top: 0, bottom: 0 }))
            .hint_text(egui::RichText::new("Search blocks…").color(theme::PLACEHOLDER))
            .align(Align2::LEFT_CENTER)
            .min_size(vec2(0.0, rect.height()))
            .desired_width(rect.width());
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| ui.add(edit)).inner.named("buildSearch");
        icons::paint(ui, Icon::Search, rect.left_center() + vec2(18.0, 0.0), 16.0, rgb(0x9c_a7_b6));
        if !self.query.is_empty() {
            let cross = square(rect.right_center() - vec2(18.0, 0.0), 26.0);
            if icon_button(ui, cross, Icon::Close, 12.0, false, true, "Clear search").clicked() {
                self.query.clear();
            }
        }
        if self.query != before {
            self.restart(ed);
        }
        // Whatever was clicked, the next letter goes into the search.
        if ui.memory(|m| m.focused()).is_none() {
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
    fn search_keys(&mut self, ui: &Ui, acts: &mut Acts) {
        // The key that opened the inventory may still be down and repeat its letter.
        let opener = ui.input(|i| i.key_down(Key::E) || i.key_down(Key::Slash));
        if opener && self.query.is_empty() {
            let letter = |e: &Event| matches!(e, Event::Text(t) if matches!(&**t, "e" | "E" | "/"));
            let repeats =
                |i: &egui::InputState| i.events.iter().any(|e| matches!(e, Event::Key { repeat: true, .. }));
            if ui.input(repeats) {
                ui.input_mut(|i| i.events.retain(|e| !letter(e)));
            }
        }
        let digit = |e: &Event| match e {
            Event::Text(t) => t.parse::<usize>().ok().filter(|n| t.len() == 1 && *n > 0),
            _ => None,
        };
        ui.input_mut(|i| {
            acts.slot = i.events.iter().find_map(digit).map(|n| n - 1).or(acts.slot);
            i.events.retain(|e| digit(e).is_none());
        });
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if !self.items.is_empty() && pressed(Key::ArrowDown) {
            ui.memory_mut(|m| m.request_focus(grid_id()));
            self.move_to(0);
        }
        if pressed(Key::Enter)
            && let Some(first) = self.items.first()
        {
            (acts.equip, acts.close) = (Some(self.taken(*first)), true);
        }
    }
    fn grid_keys(&mut self, ui: &Ui, acts: &mut Acts) {
        let filter =
            EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false };
        ui.memory_mut(|m| m.set_focus_lock_filter(grid_id(), filter));
        let Some(mark) = self.mark else { return };
        let page = COLUMNS * (GRID / CELL) as usize;
        let keys = [
            (Key::Home, 0),
            (Key::End, usize::MAX),
            (Key::ArrowLeft, mark.saturating_sub(1)),
            (Key::ArrowRight, mark + 1),
            (Key::ArrowDown, mark + COLUMNS),
            (Key::PageUp, mark.saturating_sub(page)),
            (Key::PageDown, mark + page),
        ];
        let events = ui.input(|i| i.events.clone());
        for event in events {
            let Event::Key { key, pressed: true, repeat, modifiers: Modifiers::NONE, .. } = event else {
                continue;
            };
            let chosen = self.items.get(mark).copied();
            match key {
                Key::ArrowUp if mark < COLUMNS => {
                    self.mark = None;
                    ui.memory_mut(|m| m.request_focus(search_id()));
                }
                Key::ArrowUp => self.move_to(mark - COLUMNS),
                Key::F if !repeat => acts.favorite = chosen,
                Key::Enter | Key::Space if !repeat => {
                    acts.equip = chosen.map(|id| self.taken(id));
                    acts.close = chosen.is_some();
                }
                _ => {
                    let number = Key::name(key).parse::<usize>().ok().filter(|n| (1..=9).contains(n));
                    acts.slot = number.map(|n| n - 1).or(acts.slot);
                    if let Some((_, to)) = keys.iter().find(|(k, _)| *k == key) {
                        self.move_to(*to);
                    }
                }
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui, ed: &Editor, area: Rect, acts: &mut Acts) {
        let whole = ui.interact(area, grid_id(), Sense::focusable_noninteractive());
        whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::List, true, "Block results"));
        if whole.gained_focus() && self.mark.is_none() {
            self.move_to(self.current(ed.tools.settings.selected).unwrap_or(0));
        }
        if whole.has_focus() {
            self.grid_keys(ui, acts);
        } else if ui.memory(|m| m.focused()).is_some_and(|id| id != grid_id()) {
            self.mark = None;
        }
        whole.named("inventoryCatalog");
        if self.items.is_empty() {
            let text = if self.starred && favorites(ed).is_empty() {
                "Right-click a block to add your first favorite."
            } else {
                "No matches. Try another name or clear the filters."
            };
            let room = Rect::from_min_size(area.min, Vec2::splat(GRID));
            centered(ui, room.shrink(60.0), text, font(13.0, 400), theme::MUTED, true);
            return;
        }
        let current = self.current(ed.tools.settings.selected);
        let mut scroll = ScrollArea::vertical().id_salt("inventory tiles").auto_shrink(false);
        if let Some(y) = self.jump.take() {
            scroll = scroll.vertical_scroll_offset(y);
        }
        let mut inside = ui.new_child(UiBuilder::new().max_rect(area));
        let out = scroll.max_height(GRID).show_viewport(&mut inside, |ui, seen| {
            let rows = self.items.len().div_ceil(COLUMNS);
            ui.set_min_size(vec2(GRID, rows as f32 * CELL));
            let corner = ui.min_rect().min;
            let first = (seen.min.y / CELL).max(0.0) as usize;
            let last = ((seen.max.y / CELL).ceil().max(0.0) as usize).min(rows);
            for i in first * COLUMNS..(last * COLUMNS).min(self.items.len()) {
                let at = vec2((i % COLUMNS) as f32, (i / COLUMNS) as f32) * CELL;
                let id = self.items[i];
                let look = Tile {
                    index: i,
                    id,
                    rect: Rect::from_min_size(corner + at, Vec2::splat(CELL)),
                    slot: None,
                    current: current == Some(i),
                    marked: self.mark == Some(i),
                };
                let pressed = self.tile(ui, ed, look, acts);
                acts.equip = pressed.map(|()| self.taken(id)).or(acts.equip);
            }
        });
        self.offset = out.state.clamped_offset().y;
        // What is in sight comes first, then everything else, so scrolling finds it ready.
        let first = (self.offset / CELL) as usize * COLUMNS;
        let seen = self.items.iter().skip(first).take(COLUMNS * (COLUMNS + 1)).copied();
        let side = ((CELL - 13.0) * ui.ctx().pixels_per_point()).round() as u32;
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, seen, catalog());
    }
    /// One tile of the grid or slot. Gives a click on it.
    fn tile(&self, ui: &Ui, ed: &Editor, tile: Tile, acts: &mut Acts) -> Option<()> {
        let Tile { index, id, rect, slot, current, marked } = tile;
        let r = ui.interact(rect, ui.scope_id().with((slot, index)), Sense::CLICK);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, id.title()));
        let hovered = r.hovered();
        // On the press, not the release, so it feels instant.
        let pressed = |b| hovered && ui.input(|i| i.pointer.button_pressed(b));
        if pressed(PointerButton::Secondary) {
            acts.favorite = Some(id);
        }
        if hovered && !self.by_keys {
            acts.hovered = Some(id);
        }
        let (mut edge, mut width, mut fill) = (rgb(0x39_3f_49), 1.0, rgb(0x0027_2b32));
        if hovered && !self.by_keys {
            (edge, fill) = (rgb(0x95_a4_b9), rgb(0x3b_41_4b));
        }
        if current {
            (edge, width, fill) = (rgb(0x73_ef_ca), 1.8, rgb(0x25_47_3f));
        }
        if marked {
            (edge, width) = (rgb(0xc1_dd_ff), 2.0);
        }
        let inner = rect.shrink(3.0);
        ui.painter().rect(inner, 6.0, fill, Stroke::new(width, edge), StrokeKind::Inside);
        let name = if let Some(slot) = slot {
            let side = square(rect.center() + vec2(1.0, 3.0), SLOT - 17.0);
            block_icon(ed, ui, id, side.center(), side.width(), Color32::WHITE);
            let color = if current { rgb(0x73_ef_ca) } else { rgb(0xbc_c7_d5) };
            let at = rect.min + vec2(8.0, 3.0);
            line(ui, at, Align2::LEFT_TOP, &(slot + 1).to_string(), font(11.0, 700), color, 20.0);
            if current {
                let mark = pos2(rect.center().x, rect.max.y - 6.5);
                ui.painter().rect_filled(Rect::from_center_size(mark, vec2(17.0, 3.0)), 1.5, color);
            }
            format!("inventorySlot{}", slot + 1)
        } else {
            self.pictures.paint(ui, id, rect.center());
            id.name().to_owned()
        };
        if is_favorite(ed, id) {
            star(ui, inner.right_top() + vec2(-8.5, 8.5));
        }
        r.on_hover_cursor(CursorIcon::PointingHand).named(&name);
        pressed(PointerButton::Primary).then_some(())
    }

    fn preview(&mut self, ui: &mut Ui, ed: &Editor, area: Rect, shown: Option<Id>) {
        let edge = Stroke::new(1.0, theme::FLOAT_LINE);
        ui.painter().rect(area, 8.0, theme::FLOAT, edge, StrokeKind::Inside);
        let id = shown.unwrap_or(ed.tools.settings.selected);
        let title = shown.map_or_else(|| format!("Slot {}", ed.tools.slot + 1), |_| "Preview".into());
        let part = |y: f32, height: f32| {
            Rect::from_min_size(area.min + vec2(12.0, y), vec2(area.width() - 24.0, height))
        };
        centered(ui, part(16.0, 20.0), &title, font(13.0, 650), theme::ACCENT, true);
        let side = 96.0;
        let middle = area.center_top() + vec2(0.0, 48.0 + side / 2.0);
        let pixels = (side * ui.ctx().pixels_per_point()).round() as u32;
        self.large.want(ui.ctx(), (&ed.assets, &ed.workers), pixels, [id], &[]);
        self.large.paint(ui, id, middle);
        let name = centered(ui, part(158.0, 76.0), &id.title(), font(15.0, 650), theme::TEXT, false);
        let r = ui.interact(name, ui.scope_id().with("inventoryName"), Sense::hover());
        tip(r, id.name()).named("inventoryName");
        centered(ui, part(248.0, 36.0), self.note, font(12.0, 400), theme::TINY, true);
    }
}
fn search_id() -> egui::Id {
    egui::Id::unique("inventory search")
}
fn grid_id() -> egui::Id {
    egui::Id::unique("inventory grid")
}
/// Text in lines around the middle of a place, or from its upper edge.
fn centered(ui: &Ui, area: Rect, text: &str, font: FontId, color: Color32, middle: bool) -> Rect {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, area.width());
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let top = if middle { area.center().y - galley.size().y / 2.0 } else { area.min.y };
    let size = galley.size();
    ui.painter().galley(pos2(area.center().x, top), galley, color);
    Rect::from_min_size(pos2(area.center().x - size.x / 2.0, top), size)
}

struct Tile {
    index: usize,
    id: Id,
    rect: Rect,
    slot: Option<usize>,
    current: bool,
    marked: bool,
}

impl Dialog for Inventory {
    fn id(&self) -> &'static str {
        "buildInventory"
    }
    fn title(&self) -> String {
        "Inventory".into()
    }
    fn size(&self) -> Vec2 {
        let content: f32 = ROWS.iter().map(|(height, gap)| height + gap).sum();
        vec2(WIDTH + 36.0, content + 32.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let mut acts = Acts::default();
        if ed.dialogs.fresh {
            ui.memory_mut(|m| m.request_focus(search_id()));
        }
        if ui.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed()) {
            self.by_keys = false;
        }
        let mut y = ui.max_rect().min.y;
        let left = ui.max_rect().min.x;
        let [search, body, bar, keys, last] = ROWS.map(|(height, gap)| {
            let row = Rect::from_min_size(pos2(left, y), vec2(WIDTH, height));
            y += height + gap;
            row
        });
        self.search(ui, ed, search, &mut acts);
        let tiles = Rect::from_min_size(body.min, vec2(GRID + BAR, GRID));
        self.grid(ui, ed, tiles, &mut acts);

        let edge = Stroke::new(1.0, Color32::from_rgba_unmultiplied(132, 155, 175, 125));
        let back = Color32::from_rgba_unmultiplied(16, 21, 28, 230);
        ui.painter().rect(bar, 10.0, back, edge, StrokeKind::Inside);
        for slot in 0..9 {
            let look = Tile {
                index: slot,
                id: ed.tools.hotbar[slot],
                rect: Rect::from_min_size(bar.min + vec2(slot as f32 * SLOT, 0.0), Vec2::splat(SLOT)),
                slot: Some(slot),
                current: ed.tools.slot == slot,
                marked: false,
            };
            if self.tile(ui, ed, look, &mut acts).is_some() {
                acts.slot = Some(slot);
            }
        }
        let shown = acts.hovered.or_else(|| self.mark.and_then(|m| self.items.get(m)).copied());
        let panel = Rect::from_min_max(pos2(tiles.max.x + 10.0, body.min.y), body.max);
        self.preview(ui, ed, panel, shown);

        let hint = "1–9   Select slot       Click   Equip       Enter   Equip first match       Esc   Close";
        centered(ui, keys, hint, font(12.0, 400), theme::TINY, true);
        let count = amount(self.items.len() as i64, "block");
        line(ui, last.left_center(), Align2::LEFT_CENTER, &count, font(12.0, 400), theme::TINY, 200.0);
        let done = Rect::from_min_max(pos2(last.max.x - 84.0, last.min.y), last.max);
        let button = Button { text: "Done", kind: Kind::Primary, font: font(13.0, 700), ..Button::default() };
        acts.close |= button.show(ui, done).clicked();

        if let Some(id) = acts.favorite {
            toggle_favorite(ed, id);
            self.note = if is_favorite(ed, id) { "Added to favorites" } else { "Removed from favorites" };
            if self.starred {
                self.filter(ed);
            }
        }
        if let Some(slot) = acts.slot {
            let world = &mut ed.world;
            ed.tools.choose_slot(world, slot);
        }
        if let Some(id) = acts.equip {
            ed.tools.equip(id);
        }
        if acts.slot.is_some() || acts.equip.is_some() {
            self.note = TURN;
            // The next letter begins another search.
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(self.query.chars().count()));
            let mut state = TextEditState::load(ui.ctx(), search_id()).unwrap_or_default();
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), search_id());
            ui.ctx().request_repaint();
        }
        !acts.close
    }
}
