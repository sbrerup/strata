//! Tables for any number of rows. A click on a heading sorts, the mouse and the arrows choose,
//! Enter and a double click open. Only the rows in sight are built.

use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, horizontal_line, line, opened, tip};
use egui::style::{ScrollAnimation, TableStyle};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, EventFilter, Id, Key, Modifiers, Pos2, Rect, Response, Role,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo,
};
use egui_table::{CellInfo, HeaderCellInfo, HeaderRow, TableDelegate, TableState};
use std::cmp::Ordering;

const HEAD: f32 = 32.0;
const PAD: f32 = 10.0;
/// No column gets narrower than this.
const LEAST: f32 = 44.0;

#[derive(Clone, Copy, Debug)]
pub struct Column {
    pub title: &'static str,
    /// 0 takes what the others leave.
    pub width: f32,
    /// Numbers stand at the right, and the first click brings the largest to the top.
    pub number: bool,
}
pub const fn words(title: &'static str, width: f32) -> Column {
    Column { title, width, number: false }
}
pub const fn numbers(title: &'static str, width: f32) -> Column {
    Column { title, width, number: true }
}
/// A column, and whether its last value comes first.
pub type Sort = Option<(usize, bool)>;

/// How a table is shown in this frame.
pub struct View<'a> {
    pub size: Vec2,
    pub row: f32,
    /// The keys go here while nothing else has them.
    pub keys: bool,
    /// Rows open something. Otherwise Enter is for the dialog.
    pub opens: bool,
    /// Ctrl and Shift choose more than one row.
    pub many: bool,
    /// The headings sort.
    pub sorts: bool,
    /// Shown instead of rows.
    pub empty: &'a str,
}
impl Default for View<'_> {
    fn default() -> Self {
        Self { size: Vec2::ZERO, row: 34.0, keys: true, opens: false, many: false, sorts: true, empty: "" }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Nothing,
    Choose,
    /// Double click or Enter.
    Open,
    /// Another order is wanted.
    Sort,
}

/// Rows as bits: a hundred thousand of them are chosen, copied and counted at once.
#[derive(Default)]
struct Set {
    words: Vec<u64>,
    count: usize,
}
impl Set {
    fn has(&self, row: u32) -> bool {
        self.words.get(row as usize / 64).is_some_and(|w| w >> (row % 64) & 1 == 1)
    }
    fn put(&mut self, row: u32, on: bool) {
        if self.has(row) == on {
            return;
        }
        let word = row as usize / 64;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        self.words[word] ^= 1 << (row % 64);
        self.count = if on { self.count + 1 } else { self.count - 1 };
    }
    fn rows(&self) -> impl Iterator<Item = usize> {
        let words = self.words.iter().enumerate().filter(|(_, w)| **w != 0);
        words.flat_map(|(i, w)| {
            let mut left = *w;
            std::iter::from_fn(move || {
                let bit = left.trailing_zeros() as usize;
                left &= left.checked_sub(1)?;
                Some(i * 64 + bit)
            })
        })
    }
}
impl FromIterator<u32> for Set {
    fn from_iter<I: IntoIterator<Item = u32>>(rows: I) -> Self {
        let mut set = Self::default();
        rows.into_iter().for_each(|row| set.put(row, true));
        set
    }
}

/// What a table keeps between frames. Rows are numbers of the owner's own list.
pub struct Table {
    name: &'static str,
    columns: Vec<Column>,
    widths: Vec<f32>,
    /// The width that the columns were made for.
    room: f32,
    sort: Sort,
    order: Vec<u32>,
    chosen: Set,
    /// Where the last chosen row stands, and where a range began.
    at: Option<usize>,
    from: usize,
    /// Bring the chosen row into sight.
    follow: bool,
}
impl Table {
    pub fn new(name: &'static str, columns: &[Column]) -> Self {
        Self {
            name,
            columns: columns.to_vec(),
            widths: Vec::new(),
            room: 0.0,
            sort: None,
            order: Vec::new(),
            chosen: Set::default(),
            at: None,
            from: 0,
            follow: false,
        }
    }
    pub fn sort(&self) -> Sort {
        self.sort
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    /// The chosen row, or the last one of several.
    pub fn chosen(&self) -> Option<usize> {
        self.at.and_then(|at| self.order.get(at)).map(|row| *row as usize)
    }
    pub fn all_chosen(&self) -> Vec<usize> {
        self.each_chosen().collect()
    }
    pub fn each_chosen(&self) -> impl Iterator<Item = usize> {
        self.chosen.rows()
    }
    pub fn count(&self) -> usize {
        self.chosen.count
    }
    /// Put other rows in, in this order. What is chosen stays so if it is still there.
    pub fn set(&mut self, order: Vec<u32>) {
        let (chosen, current) = (self.all_chosen(), self.chosen());
        self.refill(order, &chosen, current);
    }
    /// The same when the rows have other numbers now.
    pub fn refill(&mut self, order: Vec<u32>, chosen: &[usize], current: Option<usize>) {
        self.order = order;
        self.choose_all(chosen, current);
    }
    pub fn choose(&mut self, row: Option<usize>) {
        self.choose_all(row.as_slice(), row);
    }
    pub fn choose_first(&mut self) {
        self.choose(self.order.first().map(|row| *row as usize));
    }
    pub fn choose_all(&mut self, rows: &[usize], current: Option<usize>) {
        let wanted: Set = rows.iter().map(|row| *row as u32).collect();
        self.chosen = Set::default();
        // A row that stands where it was does not move the list.
        let before = self.at.take();
        if wanted.count == 0 {
            return;
        }
        for (i, row) in self.order.iter().enumerate().filter(|(_, row)| wanted.has(**row)) {
            self.chosen.put(*row, true);
            if self.at.is_none() || current == Some(*row as usize) {
                (self.at, self.from) = (Some(i), i);
            }
        }
        self.follow |= self.at != before;
    }
    /// Sort rows that are there at once. More than a few thousand belong on another thread.
    pub fn arrange(
        &mut self,
        rows: impl IntoIterator<Item = usize>,
        compare: impl Fn(usize, usize, usize) -> Ordering,
    ) {
        self.set(ordered(rows.into_iter().map(|row| row as u32).collect(), self.sort, compare));
    }

    pub fn show(&mut self, ui: &mut Ui, view: View, mut draw: impl FnMut(&mut Cell)) -> Did {
        let (_, all) = ui.allocate_space(view.size);
        let id = ui.scope_id().with(self.name);
        let reach = if self.order.is_empty() { Sense::hover() } else { Sense::focusable_noninteractive() };
        let whole = ui.interact(all, id, reach).named(self.name);
        let mut did = Did::Nothing;
        if (view.keys || whole.has_focus()) && self.keyboard(ui, &whole, &view) {
            did = Did::Choose;
        }
        if view.opens && self.at.is_some() && did == Did::Nothing && self.hears(ui, &whole) {
            let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            did = if enter && (view.keys || whole.has_focus()) { Did::Open } else { did };
        }

        ui.painter().rect_filled(all, 6.0, theme::LIST);
        let head = Rect::from_min_size(all.min, Vec2::new(all.width(), HEAD + 1.0));
        let round = CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
        ui.painter().rect_filled(head, round, theme::TABLE_HEAD);

        let body = all.shrink(1.0);
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).id_salt((self.name, "rows")));
        child.set_clip_rect(ui.clip_rect().intersect(body));
        child.spacing_mut().item_spacing = Vec2::ZERO;
        child.style_mut().scroll_animation = ScrollAnimation::none();
        let quiet = TableStyle { striped: false, cell_margin: egui::Margin::ZERO, ..TableStyle::default() };
        child.visuals_mut().table = quiet;
        let bar = self.order.len() as f32 * view.row > body.height() - HEAD;
        let bar = if bar { child.spacing().scroll.allocated_width() } else { 0.0 };
        self.lay_out(body.width() - bar);

        let columns: Vec<_> = (self.widths.iter())
            .map(|w| egui_table::Column::new(*w).range(w.min(LEAST)..=f32::INFINITY).resizable(false))
            .collect();
        let ids: Vec<Id> = columns.iter().enumerate().map(|(i, c)| c.id_for(i)).collect();
        let mut table = egui_table::Table::new()
            .id_salt(self.name)
            .num_rows(self.order.len() as u64)
            .columns(columns)
            .headers([HeaderRow::new(HEAD)]);
        let id = table.get_id(&child);
        // Known widths, or the table would hide one frame to measure all cells.
        let mut state = TableState::load(&child, id).unwrap_or_default();
        for (id, width) in ids.iter().zip(&self.widths) {
            let width = egui_table::ColumnState { width: *width, needs_refit: false };
            state.columns.insert(*id, width);
        }
        state.store(&child, id);
        if std::mem::take(&mut self.follow) {
            table = table.scroll_to_row(self.at.unwrap_or(0) as u64, None);
        }
        child.visuals_mut().widgets.noninteractive.bg_stroke = Stroke::NONE;
        let mut rows = Rows {
            columns: &self.columns,
            order: &self.order,
            chosen: &self.chosen,
            sort: self.sort,
            name: self.name,
            view: &view,
            draw: &mut draw,
            row: None,
            said: String::new(),
            sorted: None,
            pressed: None,
        };
        table.show(&mut child, &mut rows);
        let (sorted, pressed) = (rows.sorted, rows.pressed);
        self.edges(&mut child, body);

        if let Some(column) = sorted {
            self.sort = next_sort(self.sort, column, self.columns[column].number);
            did = Did::Sort;
        }
        if let Some((at, twice)) = pressed {
            self.press(ui, at, view.many);
            did = if twice && view.opens { Did::Open } else { Did::Choose };
        }
        horizontal_line(ui, all.x_range().min..all.x_range().max, all.min.y + HEAD, theme::LINE);
        if self.order.is_empty() && !view.empty.is_empty() {
            let at = Pos2::new(all.center().x, (all.min.y + HEAD + all.max.y) / 2.0);
            let room = all.width() - 40.0;
            let text = ui.painter().layout(view.empty.to_owned(), font(13.0, 400), theme::MUTED, room);
            ui.painter().galley(at - text.size() / 2.0, text, theme::MUTED);
        }
        let edge = if whole.has_focus() { theme::FOCUS } else { theme::LINE };
        ui.painter().rect_stroke(all, 6.0, Stroke::new(1.0, edge), StrokeKind::Inside);
        did
    }
    fn lay_out(&mut self, room: f32) {
        let more = room - self.room;
        self.room = room;
        if self.widths.len() == self.columns.len() {
            // The window changed or the bar for scrolling came: the open column gives way.
            let open = self.columns.iter().position(|c| c.width == 0.0).unwrap_or(0);
            self.widths[open] += more;
            if self.widths[open] >= LEAST {
                return;
            }
        }
        let fixed: f32 = self.columns.iter().map(|c| c.width).sum();
        let open = self.columns.iter().filter(|c| c.width == 0.0).count().max(1);
        let rest = ((room - fixed) / open as f32).max(LEAST);
        self.widths = self.columns.iter().map(|c| if c.width == 0.0 { rest } else { c.width }).collect();
    }
    /// The edges of the headings are handles: what one column gains the next one loses.
    fn edges(&mut self, ui: &mut Ui, body: Rect) {
        let mut x = body.min.x;
        for i in 0..self.widths.len().saturating_sub(1) {
            let start = x;
            x += self.widths[i];
            let line = Rect::from_x_y_ranges(x..=x, body.min.y..=body.min.y + HEAD);
            let id = ui.scope_id().with(("edge", i));
            let edge = ui.interact(line.expand2(Vec2::new(4.0, 0.0)), id, Sense::CLICK | Sense::DRAG);
            if edge.double_clicked() {
                self.widths.clear();
                return ui.ctx().request_repaint();
            }
            if let Some(to) = edge.interact_pointer_pos().filter(|_| edge.dragged()) {
                let both = self.widths[i] + self.widths[i + 1];
                let left = (to.x - start).clamp(LEAST, (both - LEAST).max(LEAST));
                (self.widths[i], self.widths[i + 1]) = (left, both - left);
                x = start + left;
                ui.ctx().request_repaint();
            }
            if edge.hovered() || edge.dragged() {
                let color = if edge.dragged() { theme::ACCENT } else { theme::MUTED };
                ui.painter().vline(x, line.y_range().shrink(6.0), Stroke::new(1.0, color));
            }
            edge.named(&format!("{}/{i}", self.name)).on_hover_cursor(CursorIcon::ResizeHorizontal);
        }
    }
    fn press(&mut self, ui: &Ui, at: usize, many: bool) {
        let held = ui.input(|i| i.modifiers);
        if many && held.shift && self.chosen.count > 0 {
            return self.reach(at);
        }
        let row = self.order[at];
        if many && held.command {
            self.chosen.put(row, !self.chosen.has(row));
        } else {
            self.chosen = Set::from_iter([row]);
        }
        (self.at, self.from) = ((self.chosen.count > 0).then_some(at), at);
    }
    /// Choose everything from where the range began.
    fn reach(&mut self, at: usize) {
        let (first, last) = (self.from.min(at), self.from.max(at));
        self.chosen = self.order[first..=last.min(self.order.len() - 1)].iter().copied().collect();
        self.at = Some(at);
    }
    /// Whether keys are for this table and not for a field, a menu or a dialog above.
    fn hears(&self, ui: &Ui, whole: &Response) -> bool {
        let free = ui.memory(|m| m.focused()).is_none()
            && !ui.ctx().any_popup_open()
            && ui.memory(|m| m.allows_interaction(ui.layer_id()))
            && ui.is_enabled();
        whole.has_focus() || free
    }
    /// True when other rows are chosen.
    fn keyboard(&mut self, ui: &Ui, whole: &Response, view: &View) -> bool {
        if whole.has_focus() {
            let arrows = EventFilter { vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(whole.id, arrows));
        }
        if self.order.is_empty() || !self.hears(ui, whole) {
            return false;
        }
        let last = self.order.len() - 1;
        let page = (((view.size.y - HEAD) / view.row) as usize).max(2) - 1;
        let mut to = None;
        let mut everything = false;
        let shift = ui.input_mut(|i| {
            let shift = i.modifiers.shift;
            everything = view.many && i.consume_key(Modifiers::COMMAND, Key::A);
            let mut hit = |key| i.count_and_consume_key(Modifiers::NONE, key);
            let down = hit(Key::ArrowDown) + page * hit(Key::PageDown);
            let up = hit(Key::ArrowUp) + page * hit(Key::PageUp);
            if down + up > 0 {
                to = Some(match self.at {
                    Some(at) => (at + down).saturating_sub(up).min(last),
                    None if down > 0 => (down - 1).min(last),
                    None => last,
                });
            }
            if hit(Key::Home) > 0 {
                to = Some(0);
            }
            if hit(Key::End) > 0 {
                to = Some(last);
            }
            shift
        });
        if everything {
            self.chosen = self.order.iter().copied().collect();
            self.at = self.at.or(Some(0));
            return true;
        }
        let Some(to) = to else { return false };
        let before = (self.at, self.chosen.count);
        if view.many && shift && self.at.is_some() {
            self.reach(to);
        } else {
            self.chosen = Set::from_iter([self.order[to]]);
            (self.at, self.from) = (Some(to), to);
        }
        self.follow = true;
        before != (self.at, self.chosen.count)
    }
}
/// The first click on a heading sorts in its usual way, the second the other way round, and
/// the third gives back the order the rows came in.
fn next_sort(now: Sort, column: usize, number: bool) -> Sort {
    match now {
        Some((c, down)) if c == column => (down == number).then_some((column, !number)),
        _ => Some((column, number)),
    }
}
/// Rows that compare equal keep their order.
pub fn ordered(
    mut rows: Vec<u32>,
    sort: Sort,
    compare: impl Fn(usize, usize, usize) -> Ordering,
) -> Vec<u32> {
    if let Some((column, down)) = sort {
        rows.sort_by(|a, b| {
            let order = compare(*a as usize, *b as usize, column);
            if down { order.reverse() } else { order }
        });
    }
    rows
}

/// One cell while it is drawn.
pub struct Cell<'a> {
    pub ui: &'a mut Ui,
    pub row: usize,
    pub column: usize,
    pub rect: Rect,
    /// For text, by whether the row is chosen.
    pub color: Color32,
    number: bool,
    said: &'a mut String,
}
impl Cell<'_> {
    pub fn text(&mut self, what: &str) {
        self.hinted(what, "");
    }
    /// Text with an explanation under the pointer. Without one, a text that is cut shows as a
    /// whole there.
    pub fn hinted(&mut self, what: &str, hint: &str) {
        self.write(what, hint, 0.0);
    }
    /// Text after a picture that is `indent` wide.
    pub fn write(&mut self, what: &str, hint: &str, indent: f32) {
        self.say(what);
        let cut = self.line(what, 13.0, 0.0, indent);
        self.hint(if hint.is_empty() && cut { what } else { hint });
    }
    /// A block with its state in a smaller line below the name. The hint has all of it.
    pub fn block(&mut self, id: strata_core::Id, hint: &str, indent: f32) {
        self.say(hint);
        let state =
            id.name().split_once('[').map(|(_, state)| state.trim_end_matches(']').replace(',', ", "));
        self.line(&id.title(), 13.0, if state.is_some() { -7.0 } else { 0.0 }, indent);
        if let Some(state) = state {
            self.line(&state, 11.0, 8.0, indent);
        }
        self.hint(hint);
    }
    /// One line, so far below the middle. True when it does not fit.
    fn line(&mut self, what: &str, size: f32, below: f32, indent: f32) -> bool {
        let mut job = egui::text::LayoutJob::simple_singleline(what.to_owned(), font(size, 400), self.color);
        let room = (self.rect.width() - 2.0 * PAD - indent).max(1.0);
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = self.ui.painter().layout_job(job);
        let x = match self.number {
            true => self.rect.max.x - PAD - galley.size().x,
            false => self.rect.min.x + PAD + indent,
        };
        let cut = galley.elided;
        let at = Pos2::new(x, self.rect.center().y + below - galley.size().y / 2.0);
        self.ui.painter().galley(at, galley, self.color);
        cut
    }
    fn hint(&mut self, hint: &str) {
        if !hint.is_empty() {
            let id = self.ui.scope_id().with("hint");
            tip(self.ui.interact(self.rect, id, Sense::hover()), hint);
        }
    }
    /// What the row says to someone who cannot see it.
    pub fn say(&mut self, what: &str) {
        if !self.said.is_empty() {
            self.said.push_str(" | ");
        }
        self.said.push_str(what);
    }
    /// Where a picture goes that stands before the text.
    pub fn picture(&self, side: f32) -> Pos2 {
        Pos2::new(self.rect.min.x + 7.0 + side / 2.0, self.rect.center().y)
    }
}
struct Rows<'a> {
    columns: &'a [Column],
    order: &'a [u32],
    chosen: &'a Set,
    sort: Sort,
    name: &'a str,
    view: &'a View<'a>,
    draw: &'a mut dyn FnMut(&mut Cell),
    /// The row whose cells are being drawn.
    row: Option<Response>,
    said: String,
    sorted: Option<usize>,
    /// A row that was pressed, and whether twice.
    pressed: Option<(usize, bool)>,
}
impl TableDelegate for Rows<'_> {
    fn header_cell_ui(&mut self, ui: &mut Ui, cell: &HeaderCellInfo) {
        let i = cell.col_range.start;
        let column = self.columns[i];
        let rect = ui.max_rect();
        let sorted = self.sort.filter(|s| s.0 == i);
        let sense = if self.view.sorts && !self.order.is_empty() { Sense::CLICK } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with("heading"), sense);
        response.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, column.title));
        let response = response.named(&format!("{}.{}", self.name, column.title));
        let mut color = theme::TEXT;
        if sense == Sense::CLICK {
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, theme::CONTROL_HOVER);
                color = theme::BRIGHT;
            }
            if response.clicked() {
                self.sorted = Some(i);
            }
        }
        let arrow = if sorted.is_some() { 14.0 } else { 0.0 };
        let room = rect.width() - 2.0 * PAD - arrow;
        let (at, align) = match column.number {
            true => (rect.right_center() - Vec2::new(PAD, 0.0), Align2::RIGHT_CENTER),
            false => (rect.left_center() + Vec2::new(PAD, 0.0), Align2::LEFT_CENTER),
        };
        let text = line(ui, at, align, column.title, font(13.0, 650), color, room);
        if let Some((_, down)) = sorted {
            let x = if column.number { text.min.x - 9.0 } else { text.max.x + 9.0 };
            let (c, d) = (Pos2::new(x, rect.center().y), if down { 2.0 } else { -2.0 });
            let points = vec![c + Vec2::new(-3.8, -d), c + Vec2::new(0.0, d), c + Vec2::new(3.8, -d)];
            ui.painter().line(points, Stroke::new(1.6, theme::ACCENT));
        }
        if sense == Sense::CLICK {
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
    fn row_ui(&mut self, ui: &mut Ui, at: u64) {
        let rect = ui.max_rect().with_max_x(ui.clip_rect().max.x);
        // Tab stops once at the whole table, where the arrow keys choose a row.
        let response = ui.interact(rect, ui.scope_id().with("row"), Sense::CLICK);
        let on = self.chosen.has(self.order[at as usize]);
        let fill = match (on, response.contains_pointer()) {
            (true, _) => theme::ROW_ON,
            (_, true) => theme::ROW_HOVER,
            _ if at % 2 == 1 => theme::ROW_ALT,
            _ => theme::LIST,
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        // Pressing chooses at once. Assistive technology only clicks.
        let pressed = ui.input(|i| i.pointer.primary_pressed()) && response.is_pointer_button_down_on();
        if pressed || response.clicked() && !ui.input(|i| i.pointer.any_released()) {
            self.pressed = Some((at as usize, false));
        }
        // A click on another row just before makes it three.
        if opened(&response) {
            self.pressed = Some((at as usize, true));
        }
        self.said.clear();
        self.row = Some(response);
    }
    fn cell_ui(&mut self, ui: &mut Ui, cell: &CellInfo) {
        let row = self.order[cell.row_nr as usize];
        let on = self.chosen.has(row);
        (self.draw)(&mut Cell {
            rect: ui.max_rect(),
            row: row as usize,
            column: cell.col_nr,
            color: if on { theme::ROW_ON_TEXT } else { theme::TEXT },
            number: self.columns[cell.col_nr].number,
            said: &mut self.said,
            ui,
        });
        if cell.col_nr + 1 == self.columns.len()
            && let Some(response) = self.row.take()
        {
            response.widget_info(|| WidgetInfo::selected(Role::Row, true, on, &self.said));
            let name = format!("{}:{}", self.name, cell.row_nr);
            response.named(&format!("{name}: {}", self.said)).named(&name);
        }
    }
    fn default_row_height(&self) -> f32 {
        self.view.row
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_sort_both_ways_and_give_the_order_back() {
        assert_eq!(next_sort(None, 1, true), Some((1, true)));
        assert_eq!(next_sort(Some((1, true)), 1, true), Some((1, false)));
        assert_eq!(next_sort(Some((1, false)), 1, true), None);
        assert_eq!(next_sort(Some((1, false)), 0, false), Some((0, false)));
        let list = [3, 1, 2, 1];
        let by = |a: usize, b: usize, _| list[a].cmp(&list[b]);
        assert_eq!(ordered(vec![0, 1, 2, 3], Some((0, false)), by), [1, 3, 2, 0]);
        assert_eq!(ordered(vec![0, 1, 2, 3], Some((0, true)), by), [0, 2, 1, 3]);
        assert_eq!(ordered(vec![2, 0], None, by), [2, 0]);
    }
    #[test]
    fn what_is_chosen_stays_so_in_another_order() {
        let mut t = Table::new("t", &[words("Name", 0.0)]);
        t.arrange(0..5, |a, b, _| a.cmp(&b));
        t.choose(Some(1));
        t.sort = Some((0, true));
        t.arrange(0..5, |a, b, _| a.cmp(&b));
        assert_eq!((t.at, t.chosen()), (Some(3), Some(1)));
        t.reach(4);
        assert_eq!(t.all_chosen(), [0, 1]);
        // A row that is gone is no longer chosen.
        t.arrange([4, 1], |a, b, _| a.cmp(&b));
        assert_eq!(t.all_chosen(), [1]);
        t.arrange([4], |a, b, _| a.cmp(&b));
        assert_eq!(t.chosen(), None);
    }
}
