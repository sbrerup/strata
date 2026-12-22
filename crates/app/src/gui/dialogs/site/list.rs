//! Lists and tables for the keyboard as well as the mouse: arrows choose, Enter and a double
//! click open. Only the rows in sight are built.

use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, horizontal_line, opened, tip};
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, CornerRadius, EventFilter, Key, Modifiers, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use strata_plan::revisions::moment;

const HEAD: f32 = 28.0;

/// A line of an archive with its time the way this user reads dates.
pub fn dated(line: &str) -> String {
    match line.split_once(' ').and_then(|(time, rest)| Some((moment(time)?, rest))) {
        Some((at, rest)) => format!("{} {rest}", strata_platform::local_time(at)),
        None => line.to_owned(),
    }
}

pub struct List<'a> {
    /// Rows are named `name:0`, `name:1`, …
    pub name: &'a str,
    pub size: Vec2,
    pub row: f32,
    pub count: usize,
    /// Titles and widths. Columns without a width share the rest.
    pub columns: &'a [(&'a str, f32)],
    /// The keys go here while nothing else has them.
    pub keys: bool,
    /// Rows open something. Otherwise Enter is for the dialog.
    pub opens: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Nothing,
    Choose,
    /// Double click or Enter.
    Open,
}
#[derive(Clone, Copy, Default)]
struct Kept {
    offset: f32,
    chosen: Option<usize>,
}
impl List<'_> {
    pub fn show(
        self,
        ui: &mut Ui,
        chosen: &mut Option<usize>,
        mut draw: impl FnMut(&mut Ui, usize, &[Rect], Color32),
    ) -> Did {
        let (_, all) = ui.allocate_space(self.size);
        let id = ui.scope_id().with(self.name);
        let kept: Kept = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let head = if self.columns.is_empty() { 0.0 } else { HEAD };
        let mut body = all.shrink(1.0);
        body.min.y += head;

        let reach = if self.count > 0 { Sense::focusable_noninteractive() } else { Sense::hover() };
        let whole = ui.interact(all, id, reach).named(self.name);
        let mut did = Did::Nothing;
        if self.keys || whole.has_focus() {
            did = self.keyboard(ui, &whole, chosen, body.height());
        }
        *chosen = chosen.filter(|i| *i < self.count);

        let line = if whole.has_focus() { theme::FOCUS } else { theme::LINE };
        ui.painter().rect_filled(all, 6.0, theme::LIST);
        let content = self.columns_in(body);
        if head > 0.0 {
            let bar = Rect::from_min_max(all.min, Pos2::new(all.max.x, body.min.y));
            let round = CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
            ui.painter().rect_filled(bar, round, theme::TABLE_HEAD);
            for ((title, _), column) in self.columns.iter().zip(&content) {
                let at = Rect::from_x_y_ranges(column.x_range(), bar.y_range());
                text(ui, at, title, 650, theme::TEXT);
            }
            horizontal_line(ui, all.x_range().min..all.x_range().max, body.min.y - 1.0, theme::LINE);
        }

        let mut area = egui::ScrollArea::vertical().id_salt(self.name).auto_shrink(false);
        if let Some(i) = chosen.filter(|_| *chosen != kept.chosen) {
            // A row chosen with the keys or from elsewhere comes into sight.
            let top = i as f32 * self.row;
            let lowest = (top + self.row - body.height()).max(0.0);
            area = area.vertical_scroll_offset(kept.offset.clamp(lowest.min(top), top));
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt((self.name, "rows")));
        child.set_clip_rect(ui.clip_rect().intersect(body));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        let out = area.show_rows(&mut child, self.row, self.count, |ui, seen| {
            for i in seen {
                let size = Vec2::new(ui.available_width(), self.row);
                let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
                let on = *chosen == Some(i);
                let fill = match (on, response.hovered()) {
                    (true, _) => theme::ROW_ON,
                    (_, true) => theme::ROW_HOVER,
                    _ if i % 2 == 1 => theme::ROW_ALT,
                    _ => theme::LIST,
                };
                ui.painter().rect_filled(rect, 0.0, fill);
                let columns = self.columns_in(rect);
                draw(ui, i, &columns, if on { theme::ROW_ON_TEXT } else { theme::TEXT });
                let response = response.named(&format!("{}:{i}", self.name));
                if self.opens && opened(&response) {
                    (*chosen, did) = (Some(i), Did::Open);
                } else if response.clicked() {
                    (*chosen, did) = (Some(i), Did::Choose);
                }
            }
        });
        ui.painter().rect_stroke(all, 6.0, Stroke::new(1.0, line), StrokeKind::Inside);
        ui.data_mut(|d| d.insert_temp(id, Kept { offset: out.state.unclamped_offset().y, chosen: *chosen }));
        did
    }
    fn columns_in(&self, row: Rect) -> Vec<Rect> {
        if self.columns.is_empty() {
            return vec![row];
        }
        let fixed: f32 = self.columns.iter().map(|c| c.1).sum();
        let open = self.columns.iter().filter(|c| c.1 == 0.0).count().max(1);
        // The bar for scrolling keeps its place in the head as well.
        let rest = (row.width().min(self.size.x - 12.0) - fixed).max(0.0) / open as f32;
        let mut x = row.min.x;
        let column = |(_, width): &(&str, f32)| {
            let left = x;
            x += if *width == 0.0 { rest } else { *width };
            Rect::from_x_y_ranges(left..=x, row.y_range())
        };
        self.columns.iter().map(column).collect()
    }
    fn keyboard(&self, ui: &Ui, whole: &Response, chosen: &mut Option<usize>, height: f32) -> Did {
        if whole.has_focus() {
            let arrows = EventFilter { vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(whole.id, arrows));
        } else if ui.memory(|m| m.focused()).is_some()
            || ui.ctx().any_popup_open()
            // A question about this dialog is open.
            || !ui.memory(|m| m.allows_interaction(ui.layer_id()))
            || !ui.is_enabled()
            || self.count == 0
        {
            return Did::Nothing;
        }
        let last = self.count.saturating_sub(1);
        let page = ((height / self.row) as usize).max(2) - 1;
        let before = *chosen;
        let mut did = Did::Nothing;
        ui.input_mut(|i| {
            let mut hit = |key| i.count_and_consume_key(Modifiers::NONE, key);
            let down = hit(Key::ArrowDown) + page * hit(Key::PageDown);
            let up = hit(Key::ArrowUp) + page * hit(Key::PageUp);
            if down + up > 0 {
                let at = chosen.map_or(if down > 0 { down - 1 } else { last }, |c| c + down);
                *chosen = Some(at.saturating_sub(if before.is_some() { up } else { 0 }).min(last));
            }
            if hit(Key::Home) > 0 {
                *chosen = Some(0);
            }
            if hit(Key::End) > 0 {
                *chosen = Some(last);
            }
            if self.opens && chosen.is_some() && hit(Key::Enter) > 0 {
                did = Did::Open;
            }
        });
        if did == Did::Nothing && *chosen != before { Did::Choose } else { did }
    }
}
/// Text in a cell of a list. What does not fit shows as a whole under the pointer.
pub fn text(ui: &mut Ui, cell: Rect, what: &str, weight: u16, color: Color32) {
    let room = (cell.width() - 16.0).max(1.0);
    let mut job = LayoutJob::simple_singleline(what.to_owned(), font(13.0, weight), color);
    job.wrap = TextWrapping::truncate_at_width(room);
    let galley = ui.painter().layout_job(job);
    let at = Pos2::new(cell.min.x + 8.0, cell.center().y - galley.size().y / 2.0);
    let cut = galley.elided;
    ui.painter().galley(at, galley, color);
    if cut {
        let id = ui.scope_id().with(("cut", what, cell.min.y as i32, cell.min.x as i32));
        tip(ui.interact(cell, id, Sense::hover()), what);
    }
}
/// A text that is found by its name and by what it says.
pub fn says(response: Response, name: &str, what: &str) -> Response {
    response.named(&format!("{name}: {what}")).named(name)
}
/// One line that loses its middle when it is too long, because its end says something too.
pub fn middle(ui: &mut Ui, what: &str, weight: u16, width: f32) {
    let wide = |ui: &Ui, s: &str| {
        ui.painter().layout_no_wrap(s.to_owned(), font(13.0, weight), theme::BRIGHT).size().x
    };
    let letters: Vec<char> = what.chars().collect();
    let shorter = |keep: usize| {
        let (head, tail) = (keep.div_ceil(2), keep / 2);
        let part = |c: &[char]| c.iter().collect::<String>();
        format!("{}…{}", part(&letters[..head]).trim_end(), part(&letters[letters.len() - tail..]))
    };
    let id = ui.scope_id().with(("middle", what, width as i32));
    let known: Option<String> = ui.data(|d| d.get_temp(id));
    let shown = known.unwrap_or_else(|| {
        let mut shown = what.to_owned();
        if wide(ui, what) > width {
            let (mut fits, mut over) = (1, letters.len());
            while over - fits > 1 {
                let half = (fits + over) / 2;
                if wide(ui, &shorter(half)) <= width { fits = half } else { over = half }
            }
            shown = shorter(fits);
        }
        ui.data_mut(|d| d.insert_temp(id, shown.clone()));
        shown
    });
    let label = egui::RichText::new(&shown).font(font(13.0, weight)).color(theme::BRIGHT);
    let response = ui.add(egui::Label::new(label).sense(Sense::hover()));
    if shown != what {
        tip(response, what);
    }
}
