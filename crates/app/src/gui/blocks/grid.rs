//! The tiles of the library. Only those in sight are drawn, on whole pixels.

use super::pictures::Pictures;
use super::{State, equip, is_favorite, search, toggle_favorite};
use crate::gui::editor::Editor;
use crate::gui::float;
use crate::gui::theme::{self, LINE_HEIGHT, rgb};
use crate::gui::widgets::{Name, tip};
use egui::{
    CursorIcon, Event, EventFilter, Key, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use strata_assets::catalog;
use strata_core::Id;

const COLUMNS: usize = 5;
/// The scroll bar with the space around it.
const BAR: f32 = 11.0;
/// Seconds after which a third of a scroll step is left.
const GLIDE: f32 = 0.045;

#[derive(Default)]
pub struct Grid {
    /// How far down the list is, and where it glides to.
    offset: f32,
    goal: f32,
    /// The tile that the arrow keys moved to.
    pub mark: Option<usize>,
    /// Where the pointer took the thumb of the scroll bar.
    held: Option<f32>,
    area: Option<Rect>,
    cell: f32,
    pub(super) pictures: Pictures,
}
pub fn id() -> egui::Id {
    egui::Id::unique("block library")
}
impl Grid {
    /// Rows that fit completely.
    fn page(&self) -> usize {
        self.area.map_or(1, |a| (a.height() / self.cell.max(1.0)) as usize).max(1)
    }
    /// Go there at once.
    pub fn jump(&mut self, offset: f32) {
        (self.offset, self.goal) = (offset, offset);
    }
    fn reveal(&mut self, index: usize) {
        let Some(area) = self.area else { return };
        let top = (index / COLUMNS) as f32 * self.cell;
        self.goal = self.goal.clamp((top + self.cell - area.height()).min(top), top);
    }
    /// The place of a tile, if any of it is in sight.
    pub fn tile(&self, index: usize) -> Option<Rect> {
        let area = self.area?;
        let (row, column) = (index / COLUMNS, index % COLUMNS);
        let at = vec2(column as f32 * self.cell, row as f32 * self.cell - self.offset);
        let rect = Rect::from_min_size(area.min + at, vec2(self.cell, self.cell)).intersect(area);
        rect.is_positive().then_some(rect)
    }
}
/// Take the keys: the arrows now move over the tiles.
pub fn focus(ed: &mut Editor, ui: &Ui, mark: usize) {
    if mark >= ed.blocks.items.len() {
        return;
    }
    ed.blocks.grid.mark = Some(mark);
    ed.blocks.grid.reveal(mark);
    ui.memory_mut(|m| m.request_focus(id()));
    keep_keys(ui);
}
fn keep_keys(ui: &Ui) {
    let all = EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true };
    ui.memory_mut(|m| m.set_focus_lock_filter(id(), all));
    // The view leaves the keys to whatever edits text, so F and Home arrive here as well.
    egui::text_edit::TextEditState::default().store(ui.ctx(), id());
}
/// The tile of the block in hand.
fn current(s: &State, block: Id) -> Option<usize> {
    let exact = s.items.iter().position(|id| *id == block);
    let alike = || s.items.iter().position(|id| id.base() == block.base());
    exact.or_else(|| if s.exact() { None } else { alike() })
}

pub fn show(ed: &mut Editor, ui: &mut Ui, area: Rect) {
    let scale = ui.ctx().pixels_per_point();
    let whole = |n: f32| (n * scale).round() / scale;
    let cell = ((area.width() - BAR) * scale / COLUMNS as f32).floor() / scale;
    let gap = whole(2.0);
    let side = ((cell - 2.0 * gap - 9.0) * scale).round().max(1.0) as u32;
    let area = Rect::from_min_max(
        pos2(whole(area.min.x), whole(area.min.y)),
        pos2(whole(area.max.x), whole(area.max.y)),
    );
    if !area.is_positive() || cell < 1.0 {
        return;
    }
    ed.blocks.grid.area = Some(area);
    ed.blocks.grid.cell = cell;

    let tiles = Rect::from_min_size(area.min, vec2(cell * COLUMNS as f32, area.height()));
    let count = ed.blocks.items.len();
    let content = count.div_ceil(COLUMNS) as f32 * cell;
    let whole_area = ui.interact(area, id(), Sense::focusable_noninteractive());
    whole_area.widget_info(|| egui::WidgetInfo::labeled(egui::Role::List, true, "Blocks"));
    if whole_area.has_focus() {
        keep_keys(ui);
        if whole_area.gained_focus() && ed.blocks.grid.mark.is_none() {
            let mark = current(&ed.blocks, ed.tools.settings.selected).unwrap_or(0);
            focus(ed, ui, mark);
        }
        keys(ed, ui);
    } else {
        ed.blocks.grid.mark = None;
    }
    let moving = scroll(ed, ui, area, content, whole_area.contains_pointer());

    if count == 0 {
        let text = nothing(ed);
        let width = area.width() - 40.0;
        let font = theme::font(13.0, 400);
        let mut job = egui::text::LayoutJob::simple(text.into(), font, rgb(0xad_b9_c8), width);
        job.halign = egui::Align::Center;
        let galley = ui.painter().layout_job(job);
        let at = area.center() - vec2(0.0, galley.size().y / 2.0);
        ui.painter_at(area).galley(at, galley, rgb(0xad_b9_c8));
        whole_area.named("library");
        return;
    }
    let offset = whole(ed.blocks.grid.offset);
    let rows = (offset / cell) as usize..((offset + area.height()) / cell).ceil() as usize;
    let seen = rows.start * COLUMNS..(rows.end * COLUMNS).min(count);
    let (list, pictures) = (&ed.blocks.items[seen.clone()], &mut ed.blocks.grid.pictures);
    pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, list.iter().copied(), catalog());

    let current = current(&ed.blocks, ed.tools.settings.selected);
    let mut clicked = None;
    ui.scope(|ui| {
        ui.set_clip_rect(tiles.expand(0.5).intersect(area));
        for i in seen {
            let id = ed.blocks.items[i];
            let corner = vec2((i % COLUMNS) as f32 * cell, (i / COLUMNS) as f32 * cell - offset);
            let place = Rect::from_min_size(area.min + corner, vec2(cell, cell));
            let r = ui.interact(place.intersect(area), whole_area.id.with(i), Sense::CLICK);
            let hovered = r.hovered() && !moving;
            let marked = ed.blocks.grid.mark == Some(i);
            // On the press, not the release, so it feels instant.
            for button in [PointerButton::Primary, PointerButton::Secondary] {
                if r.contains_pointer()
                    && !ed.popup_was_open
                    && ui.input(|i| i.pointer.button_pressed(button))
                {
                    clicked = Some((id, button));
                }
            }
            if hovered || marked {
                ed.hovered = Some(id);
            }
            let (mut line, mut width, mut fill) = (rgb(0x39_3f_49), 1.0, rgb(0x272b32));
            if hovered {
                (line, fill) = (rgb(0x95_a4_b9), rgb(0x3b_41_4b));
            }
            if current == Some(i) {
                (line, width, fill) = (rgb(0x73_ef_ca), 1.8, rgb(0x25_47_3f));
            }
            if marked {
                (line, width) = (rgb(0xc1_dd_ff), 2.0);
            }
            let tile = place.shrink(gap);
            ui.painter().rect(tile, 6.0, fill, Stroke::new(width, line), StrokeKind::Inside);
            ed.blocks.grid.pictures.paint(ui, id, tile.center() + vec2(1.0, 1.0));
            let favorite = is_favorite(ed, id);
            if favorite {
                float::star(ui, tile.right_top() + vec2(-8.5, 8.5));
            }
            r.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, current == Some(i), id.title())
            });
            let r = r.on_hover_cursor(CursorIcon::PointingHand).named(id.name());
            if hovered {
                tip(r, &about(id, favorite));
            }
        }
    });
    whole_area.named("library");
    match clicked {
        Some((id, PointerButton::Primary)) => {
            equip(ed, id);
            ui.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
        }
        Some((id, _)) => toggle_favorite(ed, id),
        None => {}
    }
}
/// The name of a block, its properties, and what a right click does.
fn about(id: Id, favorite: bool) -> String {
    let state: Vec<_> = id.given().iter().map(|(k, v)| format!("{k}={v}")).collect();
    let state = if state.is_empty() { String::new() } else { format!("{}\n", state.join(", ")) };
    let last = if favorite { "Right-click to remove from favorites" } else { "Right-click to favorite" };
    format!("{}\n{state}{last}", id.title())
}
/// Why the list is empty.
fn nothing(ed: &Editor) -> &'static str {
    let s = &ed.blocks;
    if s.starred && super::favorites(ed).is_empty() {
        "No favorites yet. Right-click a block in the library or hotbar to add one."
    } else if s.category == super::find::USED && ed.world.count == 0 {
        "No blocks in this build yet. Choose All blocks to get started."
    } else if s.starred {
        "No matching favorites. Clear the star filter to see more blocks."
    } else if s.category != 0 {
        "No matches in this category. Try All blocks."
    } else {
        "No results. Try a shorter name or block ID."
    }
}

fn keys(ed: &mut Editor, ui: &Ui) {
    if ed.dialogs.any() || ed.popup_was_open {
        return;
    }
    let count = ed.blocks.items.len();
    for event in ui.input(|i| i.events.clone()) {
        let Event::Key { key, pressed: true, repeat, modifiers, .. } = event else { continue };
        let Some(mark) = ed.blocks.grid.mark.filter(|m| *m < count && !modifiers.any()) else {
            if key == Key::Escape {
                ui.memory_mut(|m| m.surrender_focus(id()));
            }
            continue;
        };
        let page = ed.blocks.grid.page() * COLUMNS;
        let to = match key {
            Key::ArrowLeft => mark.saturating_sub(1),
            Key::ArrowRight => mark + 1,
            Key::ArrowUp if mark < COLUMNS => {
                ed.blocks.grid.mark = None;
                search(ed);
                ui.ctx().request_repaint();
                return;
            }
            Key::ArrowUp => mark - COLUMNS,
            // The last row may be shorter.
            Key::ArrowDown if mark / COLUMNS == (count - 1) / COLUMNS => mark,
            Key::ArrowDown => mark + COLUMNS,
            Key::Home => 0,
            Key::End => count - 1,
            Key::PageUp => mark.checked_sub(page).unwrap_or(mark % COLUMNS),
            Key::PageDown => mark + page,
            Key::F if !repeat => {
                toggle_favorite(ed, ed.blocks.items[mark]);
                continue;
            }
            Key::Enter | Key::Space if !repeat => {
                equip(ed, ed.blocks.items[mark]);
                ui.memory_mut(|m| m.surrender_focus(id()));
                return;
            }
            Key::Escape => {
                ui.memory_mut(|m| m.surrender_focus(id()));
                return;
            }
            _ => continue,
        };
        let to = to.min(count - 1);
        ed.blocks.grid.mark = Some(to);
        ed.blocks.grid.reveal(to);
    }
}

/// Wheel, touchpad and scroll bar. True while the list moves.
fn scroll(ed: &mut Editor, ui: &mut Ui, area: Rect, content: f32, over: bool) -> bool {
    let calm = ed.tools.settings.reduce_motion;
    let limit = (content - area.height()).max(0.0);
    let blocked = ed.dialogs.any() || ed.popup_was_open;
    let grid = &mut ed.blocks.grid;
    let before = grid.offset;
    if over && !blocked {
        // Half a row for each line of a notch.
        let notch = ui.options(|o| o.input_options.line_scroll_speed) / LINE_HEIGHT * 0.5 * grid.cell;
        ui.input(|i| {
            for event in &i.events {
                let Event::MouseWheel { unit, delta, modifiers, .. } = event else { continue };
                if modifiers.ctrl {
                    continue;
                }
                match unit {
                    MouseWheelUnit::Line => grid.goal -= delta.y * notch,
                    MouseWheelUnit::Page => grid.goal -= delta.y * area.height(),
                    MouseWheelUnit::Point => {
                        // The fingers are on the list itself, so it follows them exactly.
                        grid.goal -= delta.y;
                        grid.offset = grid.goal;
                    }
                }
            }
        });
    }
    grid.goal = grid.goal.clamp(0.0, limit);
    grid.offset = grid.offset.clamp(0.0, limit);

    if limit > 0.0 {
        // It starts and ends with the tiles, which keep some space around them.
        let track = Rect::from_min_max(pos2(area.max.x - BAR, area.min.y + 2.0), area.max - vec2(0.0, 2.0));
        let bar = ui.interact(track, id().with("bar"), Sense::DRAG).named("libraryScroll");
        let height = (track.height() * area.height() / content).max(35.0).min(track.height());
        let room = track.height() - height;
        let top = |offset: f32| track.min.y + offset / limit * room;
        if let Some(at) = bar.interact_pointer_pos().filter(|_| bar.is_pointer_button_down_on()) {
            let inside = at.y - top(grid.offset);
            let held =
                *grid.held.get_or_insert(if (0.0..height).contains(&inside) { inside } else { height / 2.0 });
            grid.jump(((at.y - held - track.min.y) / room.max(1.0) * limit).clamp(0.0, limit));
        } else {
            grid.held = None;
        }
        let bright = bar.hovered() || grid.held.is_some();
        let thumb = Rect::from_min_size(Pos2::new(track.min.x + 2.0, top(grid.offset)), vec2(7.0, height));
        let color = if bright { rgb(0x89_98_aa) } else { rgb(0x56_61_72) };
        ui.painter().rect_filled(thumb, 3.0, color);
    }
    if grid.offset != grid.goal {
        let dt = ui.input(|i| i.stable_dt).min(0.05);
        let left = grid.goal - grid.offset;
        // Never slower than this, so it arrives and does not creep over the last pixels.
        let step = (left.abs() * (1.0 - (-dt / GLIDE).exp())).max(300.0 * dt);
        if calm || left.abs() <= step {
            grid.offset = grid.goal;
        } else {
            grid.offset += step * left.signum();
            ui.ctx().request_repaint();
        }
    }
    grid.offset != before
}
