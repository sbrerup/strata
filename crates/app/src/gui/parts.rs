//! Parts and linked copies: the tree of them, and what can be done with the chosen one.

use super::controls::take_keys;
use super::dialogs;
use super::dialogs::part::{NAME_LENGTH, name_problem};
use super::editor::{Editor, Tab};
use super::guide::search_field;
use super::icons::{self, Icon};
use super::menu;
use super::theme::{self, font};
use super::widgets::{Button, HEIGHT, Kind, Name, line, opened, tip};
use egui::{
    Align2, CursorIcon, EventFilter, Key, Modifiers, Popup, Rect, ScrollArea, Sense, Stroke, StrokeKind,
    TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, vec2,
};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use strata_core::amount;
use strata_core::parts::{Part, fold_name, source_part, validate_parts};
use strata_core::{Area, World, coords, dims};
use strata_edit::{Mark, Outline, SKY};

const ROW: f32 = 32.0;
const INDENT: f32 = 16.0;
const GAP: f32 = 10.0;
/// More parts than this can be searched.
const FEW: usize = 8;
/// The outline of what the pointer is over in the tree.
const POINTED: &str = "parts";

/// A part, by the identity that it keeps, or one of its copies.
#[derive(Clone, Debug, PartialEq)]
struct Choice {
    uid: String,
    copy: Option<usize>,
    /// Where it was when it was chosen. A copy that moves up in the list is found by this.
    area: Area,
}
#[derive(Clone, Debug)]
struct Row {
    part: usize,
    copy: Option<usize>,
    depth: usize,
    /// Whether what is below it is shown, if there is anything.
    open: Option<bool>,
    text: String,
    /// Where a copy stands.
    place: String,
    /// At the right end.
    more: String,
    tip: String,
    area: Area,
}
#[derive(Debug)]
struct Renaming {
    uid: String,
    text: String,
    fresh: bool,
}
#[derive(Debug, Default)]
pub struct State {
    /// The project that the rows show.
    parts: Arc<Vec<Part>>,
    selection: Option<Area>,
    rows: Vec<Row>,
    /// The rows have to be made again.
    stale: bool,
    /// Parts that were opened or closed by hand.
    open: FxHashMap<String, bool>,
    find: String,
    chosen: Option<Choice>,
    /// Scroll to the chosen row.
    reveal: bool,
    /// How far the rows are scrolled, and how many points of them are in sight.
    sight: (f32, f32),
    renaming: Option<Renaming>,
    /// The copies are being compared since then.
    pub(super) comparing: Option<Instant>,
}

/// What can be done with a part, by the buttons and the menu of its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Frame,
    Stack,
    Settings,
    Review,
    Rename,
    Remove,
}
const REMOVE: &str = "Remove the link and keep the blocks";

/// For each part, the smallest other part that it lies in.
fn parents(parts: &[Part]) -> Vec<Option<usize>> {
    let volumes: Vec<f64> = parts.iter().map(|p| p.source.volume()).collect();
    let parent = |i: usize| {
        let around = |j: &usize| volumes[*j] > volumes[i] && parts[*j].source.contains(parts[i].source);
        (0..parts.len()).filter(around).min_by(|a, b| volumes[*a].total_cmp(&volumes[*b]))
    };
    (0..parts.len()).map(parent).collect()
}
/// "90° mirrored", or nothing for a copy that stands as its source.
pub fn turned(orientation: u8) -> String {
    let mirrored = if orientation & 4 == 0 { "" } else { " mirrored" };
    format!("{}°{mirrored}", 90 * i32::from(orientation & 3))
}

impl State {
    /// Follow the project and what is selected in the view.
    fn sync(&mut self, w: &World) {
        let same = Arc::ptr_eq(&self.parts, &w.parts) || self.parts == w.parts;
        self.parts = w.parts.clone();
        if same && self.selection == w.selection {
            return;
        }
        self.stale |= !same;
        self.selection = w.selection;
        // The selected region decides. Without one, only the part itself, never the row
        // that took its place, stays chosen.
        let found = w.selection.and_then(|area| self.at(area));
        match (found, &self.chosen) {
            (Some(choice), old) if old.as_ref() != Some(&choice) => self.choose(choice),
            (None, Some(old)) => self.chosen = self.again(old),
            _ => {}
        }
    }
    /// The occurrence that fills exactly this area. The chosen one comes before others.
    fn at(&self, area: Area) -> Option<Choice> {
        if let Some(chosen) = &self.chosen
            && let Some(again) = self.again(chosen).filter(|c| c.area == area)
        {
            return Some(again);
        }
        let choice = |p: &Part, copy| Some(Choice { uid: p.uid.clone(), copy, area });
        let source = self.parts.iter().find(|p| p.source == area).and_then(|p| choice(p, None));
        source.or_else(|| {
            self.parts.iter().find_map(|p| {
                let copy = (0..p.copies.len()).find(|i| p.copy_area(*i) == area)?;
                choice(p, Some(copy))
            })
        })
    }
    /// The same part or copy in the project as it is now.
    fn again(&self, old: &Choice) -> Option<Choice> {
        let part = self.parts.iter().find(|p| p.uid == old.uid)?;
        let copy = match old.copy {
            None => return Some(Choice { area: part.source, ..old.clone() }),
            Some(i) if i < part.copies.len() && part.copy_area(i) == old.area => i,
            Some(_) => (0..part.copies.len()).find(|i| part.copy_area(*i) == old.area)?,
        };
        Some(Choice { copy: Some(copy), ..old.clone() })
    }
    /// Take a row and make sure that it can be seen.
    fn choose(&mut self, choice: Choice) {
        let Some(part) = self.parts.iter().position(|p| p.uid == choice.uid) else { return };
        if choice.copy.is_some() {
            self.open.insert(choice.uid.clone(), true);
        }
        let above = parents(&self.parts);
        let mut at = above[part];
        while let Some(i) = at {
            if self.open.get(&self.parts[i].uid) == Some(&false) {
                self.open.insert(self.parts[i].uid.clone(), true);
            }
            at = above[i];
        }
        if !fold_name(&self.parts[part].name).contains(&fold_name(self.find.trim())) {
            self.find.clear();
        }
        self.chosen = Some(choice);
        (self.stale, self.reveal) = (true, true);
    }
    fn current(&self) -> Option<(usize, Option<usize>)> {
        let chosen = self.chosen.as_ref()?;
        Some((self.parts.iter().position(|p| p.uid == chosen.uid)?, chosen.copy))
    }
    fn is_chosen(&self, row: &Row) -> bool {
        let same = |c: &Choice| c.copy == row.copy && c.uid == self.parts[row.part].uid;
        self.chosen.as_ref().is_some_and(same)
    }
    /// The first row that the search is about, not one that it only lies in.
    fn first_found(&self) -> Option<&Row> {
        let find = fold_name(self.find.trim());
        self.rows.iter().find(|r| r.copy.is_none() && fold_name(&r.text).contains(&find))
    }
    fn make_rows(&mut self) {
        self.stale = false;
        let parts = &self.parts;
        let above = parents(parts);
        let mut inner = vec![Vec::new(); parts.len()];
        let mut waiting = Vec::new();
        for (i, parent) in above.iter().enumerate().rev() {
            parent.map_or(&mut waiting, |p| &mut inner[p]).push(i);
        }
        // A search shows what matches, and what that lies in.
        let find = fold_name(self.find.trim());
        let searching = !find.is_empty();
        let mut shown = vec![!searching; parts.len()];
        for i in (0..parts.len()).filter(|i| searching && fold_name(&parts[*i].name).contains(&find)) {
            let mut at = Some(i);
            while let Some(j) = at.filter(|j| !shown[*j]) {
                shown[j] = true;
                at = above[j];
            }
        }
        self.rows.clear();
        let mut waiting: Vec<_> = waiting.into_iter().map(|i| (i, 0)).collect();
        while let Some((i, depth)) = waiting.pop() {
            if !shown[i] {
                continue;
            }
            let part = &parts[i];
            let nested = inner[i].iter().any(|j| shown[*j]);
            let by_hand = self.open.get(&part.uid).copied();
            let open = by_hand.unwrap_or(nested && !searching);
            let copies = part.copies.len();
            self.rows.push(Row {
                part: i,
                copy: None,
                depth,
                open: (copies > 0 || nested).then_some(open || (searching && nested)),
                text: part.name.clone(),
                place: String::new(),
                more: if copies > 0 { format!("× {}", copies + 1) } else { String::new() },
                tip: format!("{}  ·  {}", part.name, dims(part.source.size())),
                area: part.source,
            });
            if open || searching {
                waiting.extend(inner[i].iter().map(|j| (*j, depth + 1)));
            }
            if !open {
                continue;
            }
            for (k, copy) in part.copies.iter().enumerate() {
                let area = part.copy_area(k);
                let (text, place) = (format!("Copy {}", k + 1), coords(copy.at, "  "));
                let mut tip = format!("{text}    {place}  ·  {}", dims(area.size()));
                if copy.orientation != 0 {
                    tip += &format!("  ·  {}", turned(copy.orientation));
                }
                let kept = copy.overrides.len();
                // Short, so that the coordinates have room.
                let more = if kept > 0 { format!("{kept} kept") } else { String::new() };
                if kept > 0 {
                    tip += &format!("\n{} from source updates", amount(kept as i64, "exception"));
                }
                let (copy, depth) = (Some(k), depth + 1);
                self.rows.push(Row { part: i, copy, depth, open: None, text, place, more, tip, area });
            }
        }
    }
}

/// The part of the chosen row, for the dialogs.
pub fn chosen(ed: &Editor) -> Option<&Part> {
    let uid = &ed.parts.chosen.as_ref()?.uid;
    ed.world.parts.iter().find(|p| p.uid == *uid)
}
/// Show the parts with one of them chosen and selected, and its copies below it.
pub fn choose(ed: &mut Editor, index: usize) {
    let Some(part) = ed.world.parts.get(index) else { return };
    let choice = Choice { uid: part.uid.clone(), copy: None, area: part.source };
    if !part.copies.is_empty() {
        ed.parts.open.insert(choice.uid.clone(), true);
    }
    ed.show_tab(Tab::Parts);
    ed.parts.sync(&ed.world);
    take(ed, choice, false);
}
/// Another project was opened.
pub fn loaded(ed: &mut Editor) {
    ed.parts = State::default();
}
pub fn save_selection(ed: &mut Editor) {
    let Some(area) = ed.world.selection else { return ed.toast("Select a region first  ·  V") };
    match source_part(&ed.world, area) {
        Some(index) => choose(ed, index),
        None => dialogs::part::save(ed, area),
    }
}
/// Show the linked copies of a project that was just opened.
pub fn choose_linked(ed: &mut Editor) {
    if let Some(index) = ed.world.parts.iter().position(|p| !p.copies.is_empty()) {
        choose(ed, index);
    }
}

/// Choose a row and select its region, as a click does.
fn take(ed: &mut Editor, choice: Choice, frame: bool) {
    let area = choice.area;
    ed.parts.choose(choice);
    ed.with(|tools, cx| tools.select(cx.world, Some(area)));
    if frame {
        let planes = &mut ed.tools.planes;
        planes.cut &= area.hi.y <= planes.origin.y;
        ed.tools.fit(&ed.world, false);
    }
}
fn take_row(ed: &mut Editor, row: &Row, frame: bool) {
    let uid = ed.parts.parts[row.part].uid.clone();
    take(ed, Choice { uid, copy: row.copy, area: row.area }, frame);
}

impl Act {
    fn text(self, copy: bool) -> &'static str {
        match self {
            Self::Frame => "Frame",
            Self::Stack => "Stack linked…",
            Self::Settings => "Pivot and exceptions…",
            Self::Review => "Review updates…",
            Self::Rename => "Rename…",
            Self::Remove if copy => "Detach copy",
            Self::Remove => "Forget part",
        }
    }
    fn allowed(self, ed: &Editor) -> bool {
        let Some((part, copy)) = ed.parts.current() else { return false };
        match self {
            Self::Stack | Self::Rename => copy.is_none(),
            Self::Review => !ed.parts.parts[part].copies.is_empty(),
            Self::Frame | Self::Settings | Self::Remove => true,
        }
    }
    fn run(self, ed: &mut Editor) {
        let Some((index, copy)) = ed.parts.current().filter(|_| self.allowed(ed)) else { return };
        let part = &ed.parts.parts[index];
        match self {
            Self::Frame => {
                if let Some(choice) = ed.parts.chosen.clone() {
                    take(ed, choice, true);
                }
            }
            Self::Stack => {
                let source = part.source;
                ed.with(|tools, cx| tools.select(cx.world, Some(source)));
                dialogs::stack::open(ed, true);
            }
            Self::Settings => dialogs::part::open(ed),
            Self::Review => dialogs::updates::open(ed),
            Self::Rename => {
                let (uid, text) = (part.uid.clone(), part.name.clone());
                ed.parts.renaming = Some(Renaming { uid, text, fresh: true });
                ed.parts.reveal = true;
            }
            Self::Remove => match copy {
                None => ed.apply_then(
                    "Forget part",
                    move |w| {
                        w.parts_mut().remove(index);
                        Ok(())
                    },
                    |ed| ed.toast("Part forgotten  ·  Blocks kept"),
                ),
                Some(copy) => ed.apply_then(
                    "Detach copy",
                    move |w| {
                        w.parts_mut()[index].detach(copy);
                        Ok(())
                    },
                    move |ed| {
                        choose(ed, index);
                        ed.toast("Copy detached  ·  Blocks kept");
                    },
                ),
            },
        }
    }
}

pub fn show(ed: &mut Editor, ui: &mut Ui) {
    ed.parts.sync(&ed.world);
    let page = ui.max_rect();
    let inner = Rect::from_min_max(page.min + vec2(15.0, 12.0), page.max - vec2(15.0, 17.0));
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(inner).id_salt("parts"));
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    let width = inner.width();
    let selected = ed.world.selection.is_some();
    let create = Button {
        text: "Save selection as part",
        icon: Some((Icon::New, 17.0)),
        kind: Kind::Boxed,
        enabled: selected,
        tip: if selected { "Ctrl+G" } else { "Select a region with V or set its bounds with N" },
        ..Button::default()
    };
    if create.wide(ui, width).clicked() {
        save_selection(ed);
    }
    if ed.parts.parts.is_empty() {
        super::controls::muted(
            ui,
            "Select a region with V or enter its bounds with N. Save it here to return to it later or repeat it \
             across the build.",
        );
        return point_out(ed, None);
    }

    if ed.parts.parts.len() > FEW {
        let search = search_field(ui, "partsSearch", &mut ed.parts.find, "Find a part…", width);
        if search.changed() {
            ed.parts.make_rows();
            ed.parts.reveal = true;
        }
        // Enter goes to the first match, and the arrow on into the tree.
        let enter = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let down = search.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowDown));
        if (enter || down)
            && let Some(row) = ed.parts.first_found().cloned()
        {
            take_row(ed, &row, enter);
            if down {
                ui.memory_mut(|m| m.request_focus(ui.scope_id().with("partsTree")));
            }
        }
    }
    if ed.parts.stale {
        ed.parts.make_rows();
    }
    let hint = "Edit a source in Blocks, then review updates here. Detach a copy to keep a custom version.";
    let hint = ui.painter().layout(hint.into(), font(13.0, 400), theme::MUTED, width);
    // Two lines about the row, four rows of buttons and the explanation. The tree has the rest.
    let below = 36.0 + 3.0 * HEIGHT + 34.0 + hint.size().y + 6.0 * GAP;
    let mut left = inner.max.y - ui.cursor().min.y - below;
    let explain = left >= 4.0 * ROW;
    if !explain {
        left += hint.size().y + GAP;
    }
    let (_, tree) = ui.allocate_space(vec2(width, left.max(2.0 * ROW + 8.0)));
    let pointed = show_tree(ed, ui, tree);
    point_out(ed, pointed.filter(|area| ed.world.selection != Some(*area)));

    about(ed, ui, width);
    let copy = ed.parts.current().is_some_and(|c| c.1.is_some());
    let mut act = None;
    let half = (width - GAP) / 2.0;
    let mut button = |ed: &Editor, ui: &mut Ui, which: Act, width: f32, icon: Option<Icon>, tip: &str| {
        let text = which.text(copy);
        let enabled = which.allowed(ed);
        let icon = icon.map(|i| (i, 16.0));
        let b = Button { text, icon, kind: Kind::Boxed, enabled, tip, ..Button::default() };
        let response = b.wide(ui, width);
        if response.clicked() {
            act = Some(which);
        }
        response
    };
    ui.horizontal(|ui| {
        button(ed, ui, Act::Frame, half, Some(Icon::Focus), "");
        button(ed, ui, Act::Stack, half, None, "");
    });
    button(ed, ui, Act::Settings, width, None, "").named("partSettings");
    let review = review_button(ed, ui, width);
    ui.horizontal(|ui| {
        button(ed, ui, Act::Rename, half, None, "");
        button(ed, ui, Act::Remove, half, None, REMOVE).named("forgetPart");
    });
    if explain {
        let (_, rect) = ui.allocate_space(hint.size());
        ui.painter().galley(rect.min, hint, theme::MUTED);
    }
    if let Some(act) = act.or(review.then_some(Act::Review)) {
        act.run(ed);
    }
}
fn review_button(ed: &Editor, ui: &mut Ui, width: f32) -> bool {
    // Most comparisons are over before anybody could read that they run.
    const SOON: Duration = Duration::from_millis(150);
    let since = ed.parts.comparing.map(|at| at.elapsed());
    let busy = since.is_some_and(|t| t >= SOON);
    if let Some(left) = since.and_then(|t| SOON.checked_sub(t)) {
        ui.ctx().request_repaint_after(left);
    }
    let button = Button {
        text: if busy { "Comparing copies…" } else { Act::Review.text(false) },
        kind: Kind::Primary,
        enabled: Act::Review.allowed(ed) && !busy,
        font: font(13.0, 700),
        ..Button::default()
    };
    let (_, rect) = ui.allocate_space(vec2(width, 34.0));
    button.show(ui, rect).clicked()
}
/// Size and place of the chosen row, or what is wrong with a new name.
fn about(ed: &Editor, ui: &mut Ui, width: f32) {
    let (_, rect) = ui.allocate_space(vec2(width, 36.0));
    let write = |y: f32, text: &str, color| {
        line(ui, rect.min + vec2(0.0, y), Align2::LEFT_TOP, text, font(13.0, 400), color, width);
    };
    let s = &ed.parts;
    if let Some(problem) = s.renaming.as_ref().and_then(|r| {
        let index = s.parts.iter().position(|p| p.uid == r.uid);
        name_problem(&s.parts, &r.text, index)
    }) {
        let galley = ui.painter().layout(problem.into(), font(13.0, 400), theme::PROBLEM, width);
        ui.painter().galley(rect.min, galley, theme::PROBLEM);
        return;
    }
    let Some(chosen) = &s.chosen else {
        return write(0.0, "Click a row to select its region.", theme::MUTED);
    };
    let kind = if chosen.copy.is_some() { "Copy" } else { "Source" };
    write(0.0, &format!("{kind}  ·  {}", dims(chosen.area.size())), theme::MUTED);
    write(18.0, &format!("Origin    {}", coords(chosen.area.lo, "   ")), theme::MUTED);
}
/// Outline in the view what the pointer is over in the tree.
fn point_out(ed: &mut Editor, area: Option<Area>) {
    let now = ed.marks.get(POINTED).and_then(|m| m.first()).map(|m| m.outline);
    let next = area.map(Outline::Cells);
    if now == next {
        return;
    }
    (ed.workers.wake)();
    let Some(outline) = next else { return drop(ed.marks.remove(POINTED)) };
    ed.marks.insert(POINTED, vec![Mark { outline, color: SKY, fill: 0.08, opacity: 1.0 }]);
    if now.is_none() {
        // A shortcut can put the panel away while the pointer is still over the row.
        ed.jobs.push(Box::new(|ed| {
            if ed.tab != Tab::Parts || ed.play.is_some() {
                ed.marks.remove(POINTED);
            }
            !ed.marks.contains_key(POINTED)
        }));
    }
}

/// The rows in sight. Gives the region under the pointer.
fn show_tree(ed: &mut Editor, ui: &mut Ui, rect: Rect) -> Option<Area> {
    let id = ui.scope_id().with("partsTree");
    let tree = ui.interact(rect, id, Sense::focusable_noninteractive()).named("partsTree");
    tree.widget_info(|| WidgetInfo::labeled(egui::Role::Tree, true, "Parts and linked copies"));
    ui.painter().rect_filled(rect, 6.0, theme::HEADER);
    let mut wanted = None;
    if tree.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, theme::FOCUS), StrokeKind::Inside);
        wanted = steer(ed, ui, id);
    }
    let rows = std::mem::take(&mut ed.parts.rows);
    let inner = rect.shrink(4.0);
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(inner).id_salt("rows"));
    ui.spacing_mut().item_spacing.y = 0.0;
    if rows.is_empty() {
        let at = inner.center_top() + vec2(0.0, 14.0);
        line(ui, at, Align2::CENTER_TOP, "No part has this name.", font(13.0, 400), theme::MUTED, 260.0);
    }
    let mut area = ScrollArea::vertical().id_salt("partsRows").auto_shrink(false).max_height(inner.height());
    if std::mem::take(&mut ed.parts.reveal)
        && let Some(i) = rows.iter().position(|r| ed.parts.is_chosen(r))
    {
        let (offset, height) = (ed.parts.sight.0, inner.height());
        let (top, bottom) = (i as f32 * ROW, (i + 1) as f32 * ROW);
        if top < offset || bottom > offset + height {
            // Not at the very edge, so that a neighbor on each side can be seen.
            let near = if top < offset { top - ROW } else { bottom + ROW - height };
            let most = (rows.len() as f32 * ROW - height).max(0.0);
            area = area.vertical_scroll_offset(near.clamp(0.0, most));
        }
    }
    let mut pointed = None;
    let out = area.show_rows(ui, ROW, rows.len(), |ui, seen| {
        for i in seen {
            let (_, rect) = ui.allocate_space(vec2(ui.available_width(), ROW));
            if show_row(ed, ui, id, i, &rows[i], rect, &mut wanted) {
                pointed = Some(rows[i].area);
            }
        }
    });
    ed.parts.sight = (out.state.clamped_offset().y, out.inner_rect.height());
    ed.parts.rows = rows;
    match wanted {
        Some(Wanted::Take(i, frame)) => {
            if let Some(row) = ed.parts.rows.get(i).cloned() {
                take_row(ed, &row, frame);
            }
        }
        Some(Wanted::Toggle(i)) => {
            if let Some(row) = ed.parts.rows.get(i) {
                let uid = ed.parts.parts[row.part].uid.clone();
                ed.parts.open.insert(uid, row.open != Some(true));
                ed.parts.stale = true;
            }
        }
        Some(Wanted::Act(act)) => act.run(ed),
        None => {}
    }
    if wanted.is_some() {
        (ed.workers.wake)();
    }
    pointed
}
#[derive(Clone, Copy)]
enum Wanted {
    Take(usize, bool),
    Toggle(usize),
    Act(Act),
}
/// The keys of the tree, once it was reached with Tab.
fn steer(ed: &Editor, ui: &Ui, id: egui::Id) -> Option<Wanted> {
    ui.memory_mut(|m| {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
        m.set_focus_lock_filter(id, arrows);
    });
    let s = &ed.parts;
    let last = s.rows.len().checked_sub(1)?;
    let at = s.rows.iter().position(|r| s.is_chosen(r));
    let mut wanted = None;
    ui.input_mut(|i| {
        let mut hit = |key| i.consume_key(Modifiers::NONE, key);
        let next = Some(Wanted::Take(at.map_or(0, |n| (n + 1).min(last)), false));
        let before = Some(Wanted::Take(at.map_or(0, |n| n.saturating_sub(1)), false));
        if hit(Key::ArrowDown) {
            wanted = next;
        } else if hit(Key::ArrowUp) {
            wanted = before;
        }
        let Some(at) = at else { return };
        let row = &s.rows[at];
        if hit(Key::Enter) {
            wanted = Some(Wanted::Take(at, true));
        } else if hit(Key::ArrowRight) {
            wanted = match row.open {
                Some(false) => Some(Wanted::Toggle(at)),
                Some(true) => next,
                None => None,
            };
        } else if hit(Key::ArrowLeft) {
            let above = || s.rows[..at].iter().rposition(|r| r.depth < row.depth);
            wanted = match row.open {
                Some(true) => Some(Wanted::Toggle(at)),
                _ => above().map(|i| Wanted::Take(i, false)),
            };
        }
    });
    wanted
}
/// One row. True while the pointer is over it.
fn show_row(
    ed: &mut Editor,
    ui: &mut Ui,
    tree: egui::Id,
    i: usize,
    row: &Row,
    rect: Rect,
    wanted: &mut Option<Wanted>,
) -> bool {
    let uid = &ed.parts.parts[row.part].uid;
    let id = tree.with((uid, row.copy));
    let renaming = row.copy.is_none() && ed.parts.renaming.as_ref().is_some_and(|r| r.uid == *uid);
    let on = ed.parts.is_chosen(row);
    let r = ui.interact(rect, id, Sense::CLICK);
    r.widget_info(|| WidgetInfo::selected(egui::Role::TreeItem, true, on, &row.text));
    if on {
        ui.painter().rect_filled(rect, 4.0, theme::rgb(0x25_4d_46));
    } else if r.hovered() || Popup::is_id_open(ui.ctx(), Popup::default_response_id(&r)) {
        ui.painter().rect_filled(rect, 4.0, theme::ROW_HOVER);
    }
    let color = if on { theme::rgb(0x7d_ef_ca) } else { theme::TEXT };
    let (x, y) = (rect.min.x + row.depth as f32 * INDENT, rect.center().y);
    let at = |dx: f32| egui::pos2(x + dx, y);
    let (icon, tint) =
        if row.copy.is_some() { (Icon::Paste, theme::ICON) } else { (Icon::Box, theme::ACCENT) };
    icons::paint(ui, icon, at(29.0), 16.0, tint);

    if renaming {
        rename_field(ed, ui, Rect::from_min_max(at(39.0) - vec2(0.0, 14.0), rect.max - vec2(3.0, 2.0)));
        return false;
    }
    let right = rect.max.x - 9.0;
    let mut end = right;
    if !row.more.is_empty() {
        let quiet = if on { color } else { theme::MUTED };
        let place = egui::pos2(right, y);
        end = line(ui, place, Align2::RIGHT_CENTER, &row.more, font(13.0, 400), quiet, 110.0).min.x - 10.0;
    }
    let mut start = at(44.0);
    let name = line(ui, start, Align2::LEFT_CENTER, &row.text, font(13.0, 400), color, end - start.x);
    if !row.place.is_empty() {
        // One column for all copies of a part, wide enough for the highest number.
        let digits = ed.parts.parts[row.part].copies.len().to_string().len();
        start.x = (start.x + 50.0 + 8.0 * digits as f32).max(name.max.x + 8.0);
        let quiet = if on { color } else { theme::MUTED };
        line(ui, start, Align2::LEFT_CENTER, &row.place, font(13.0, 400), quiet, end - start.x);
    }
    let arrow = row.open.map(|open| {
        let place = Rect::from_center_size(at(9.0), vec2(18.0, ROW));
        let r = ui.interact(place, id.with("open"), Sense::CLICK);
        let color = if r.hovered() { theme::BRIGHT } else { theme::rgb(0xad_ba_c9) };
        icons::paint(ui, if open { Icon::Down } else { Icon::Right }, place.center(), 12.0, color);
        r.on_hover_cursor(CursorIcon::PointingHand).named(&format!("partsTree:{i}:open"))
    });
    if arrow.is_some_and(|a| a.clicked()) {
        *wanted = Some(Wanted::Toggle(i));
    } else if opened(&r) {
        *wanted = Some(Wanted::Take(i, true));
    } else if r.clicked() || r.secondary_clicked() {
        *wanted = Some(Wanted::Take(i, false));
    }
    let copy = row.copy.is_some();
    Popup::context_menu(&r).show(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for act in [Act::Frame, Act::Stack, Act::Settings, Act::Review, Act::Rename, Act::Remove] {
            let icon = (act == Act::Frame).then_some(Icon::Focus);
            let item = menu::row(ui, act.text(copy), "", icon, false, act.allowed(ed), 200.0);
            let hint = if act == Act::Remove { REMOVE } else { "" };
            if tip(item.named(&format!("partMenu:{}", act.text(copy))), hint).clicked() {
                *wanted = Some(Wanted::Act(act));
                ui.close();
            }
        }
    });
    let over = r.contains_pointer();
    tip(r.on_hover_cursor(CursorIcon::PointingHand), &row.tip).named(&format!("partsTree:{i}"));
    over
}
/// The name of a part, in its row.
fn rename_field(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    let Some(renaming) = &mut ed.parts.renaming else { return };
    let id = ui.scope_id().with("partName");
    let index = ed.parts.parts.iter().position(|p| p.uid == renaming.uid);
    let problem = name_problem(&ed.parts.parts, &renaming.text, index);
    let edge = if problem.is_some() { theme::PROBLEM } else { theme::FIELD_FOCUS };
    let edit = TextEdit::singleline(&mut renaming.text)
        .id(id)
        .frame(
            egui::Frame::new()
                .fill(theme::FIELD)
                .stroke(Stroke::new(1.0, edge))
                .corner_radius(5)
                .inner_margin(egui::Margin::symmetric(5, 0)),
        )
        .align(Align2::LEFT_CENTER)
        .char_limit(NAME_LENGTH)
        .min_size(vec2(0.0, rect.height()))
        .desired_width(rect.width());
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("rename"));
    let response = child.add(edit).named("partName");
    if std::mem::take(&mut renaming.fresh) {
        return take_keys(&response, &renaming.text);
    }
    if !response.lost_focus() {
        return;
    }
    let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if enter && problem.is_some() {
        return response.request_focus();
    }
    let name = renaming.text.trim().to_owned();
    ed.parts.renaming = None;
    let Some(index) = index.filter(|_| !escape && problem.is_none()) else { return };
    if ed.parts.parts[index].name != name {
        ed.apply("Rename part", move |w| {
            w.parts_mut()[index].name = name;
            validate_parts(&w.parts)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::Pos;
    use strata_core::parts::Copy;

    fn area(lo: [i32; 3], hi: [i32; 3]) -> Area {
        Area::new(lo.into(), hi.into())
    }
    fn state() -> State {
        let mut bay = Part::new("Bay", area([0; 3], [1, 1, 1]));
        bay.copies = [4, 8, 12].map(|x| Copy { at: Pos::new(x, 0, 0), ..Copy::default() }).to_vec();
        let parts = vec![
            bay,
            Part::new("Row", area([0; 3], [13, 4, 1])),
            Part::new("Roof", area([0, 3, 0], [13, 4, 1])),
        ];
        let mut s = State { parts: Arc::new(parts), ..State::default() };
        s.make_rows();
        s
    }
    fn texts(s: &State) -> Vec<(usize, &str)> {
        s.rows.iter().map(|r| (r.depth, r.text.as_str())).collect()
    }

    #[test]
    fn parts_stand_below_the_part_around_them() {
        let mut s = state();
        assert_eq!(texts(&s), [(0, "Row"), (1, "Bay"), (1, "Roof")]);
        assert_eq!(s.rows[1].more, "× 4");
        s.open.insert(s.parts[0].uid.clone(), true);
        s.make_rows();
        assert_eq!(texts(&s)[1..5], [(1, "Bay"), (2, "Copy 1"), (2, "Copy 2"), (2, "Copy 3")]);
        assert_eq!(s.rows[3].tip, "Copy 2    8  0  0  ·  2 × 2 × 2");
        s.open.insert(s.parts[1].uid.clone(), false);
        s.make_rows();
        assert_eq!(texts(&s), [(0, "Row")]);
        // What is found is shown with what it lies in.
        s.find = " ROOF ".into();
        s.make_rows();
        assert_eq!(texts(&s), [(0, "Row"), (1, "Roof")]);
    }
    #[test]
    fn a_choice_never_moves_to_another_part() {
        let mut s = state();
        let mut w = World { parts: s.parts.clone(), ..World::default() };
        w.selection = Some(area([8, 0, 0], [9, 1, 1]));
        s.sync(&w);
        assert_eq!(s.current(), Some((0, Some(1))));
        // The copy before it is gone, so it has another number now.
        w.selection = None;
        w.parts_mut()[0].detach(0);
        s.sync(&w);
        assert_eq!(s.current(), Some((0, Some(0))));
        w.parts_mut()[0].detach(0);
        s.sync(&w);
        assert_eq!(s.current(), None);
        // A part keeps its row while another region is selected.
        w.selection = Some(w.parts[2].source);
        s.sync(&w);
        w.selection = Some(area([5; 3], [6; 3]));
        s.sync(&w);
        assert_eq!(s.current(), Some((2, None)));
        w.parts_mut().remove(2);
        s.sync(&w);
        assert_eq!(s.current(), None);
    }
}
