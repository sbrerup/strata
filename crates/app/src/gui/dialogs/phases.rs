//! Construction phases: who builds what and in which order, what each crew carries, and sheets
//! to print.

use super::materials::table::{Cell, Column, Did, Table, View, numbers, words};
use super::materials::work::{FEET, Feet, Latest, Quiet, Working, state_of};
use super::site::model::{BESIDE, Before, Model, mark};
use crate::gui::controls::{combo, muted};
use crate::gui::dialog::{Answer, Dialog, Message};
use crate::gui::editor::Editor;
use crate::gui::jobs::Files;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line};
use egui::text::{CCursor, CCursorRange};
use egui::{Align2, Key, Modifiers, PointerButton, Sense, TextEdit, Ui, Vec2, vec2};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::path::Path;
use std::rc::Rc;
use strata_core::format::save_atomic;
use strata_core::objects::delivery_bounds;
use strata_core::survey::survey;
use strata_core::{Area, Pos, amount, coords, number};
use strata_edit::{CORAL, GOLD, MINT};
use strata_plan::crew::crew_inventory;
use strata_plan::materials::{pretty_name, stack_limit};
use strata_plan::phases::{Audit, MAX_PHASES, MAX_REGIONS, Phase, Phases, Work, audit_as, revision_label};
use strata_plan::sheets::print_phases;

const NAME: &str = "Construction phases";
const NAME_COLUMN: usize = 1;
const CREW_COLUMN: usize = 2;
const COLUMNS: [Column; 6] = [
    numbers("", 30.0),
    words("Phase", 0.0),
    words("Crew", 0.0),
    numbers("Blocks", 72.0),
    numbers("Extra claims", 98.0),
    numbers("Details", 66.0),
];
const ITEMS: [Column; 3] =
    [words("Item or action", 0.0), numbers("Qty", 70.0), words("Stacks or XYZ", 110.0)];
const AXES: [&str; 3] = ["West / east", "Lower / upper", "North / south"];
/// The longest name of a phase or crew.
const LONGEST: usize = 80;
/// More boxes than this say nothing, and take time in every frame.
const MOST_BOXES: usize = 240;

type State = (u64, i64);
/// What the buttons need to know about the project.
struct Facts {
    of: State,
    area: Area,
    parts: bool,
    furnishings: bool,
    survey: bool,
}
impl Facts {
    fn of(ed: &Editor) -> Self {
        let w = &ed.world;
        Self {
            of: state_of(ed),
            area: delivery_bounds(w),
            parts: !w.parts.is_empty(),
            furnishings: Phases::has_furnishings(w),
            survey: survey(w).ok().flatten().is_some(),
        }
    }
}
/// One row of what a crew carries and does.
struct Item {
    name: String,
    hint: String,
    count: i64,
    place: Place,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Stacks(i64),
    Task,
    At(i32, i32, i32),
}
impl Place {
    fn text(self) -> String {
        match self {
            Self::Stacks(n) => number(n),
            Self::Task => "Task".into(),
            Self::At(x, y, z) => coords(Pos::new(x, y, z), ", "),
        }
    }
}
fn items(audit: &Audit, crew: &str) -> Vec<Item> {
    let Some(materials) = audit.crews.get(crew) else { return Vec::new() };
    let things = materials.inventory.iter().map(|(id, n)| Item {
        name: pretty_name(id),
        hint: id.clone(),
        count: *n,
        place: Place::Stacks((*n as u64).div_ceil(stack_limit(id).max(1) as u64) as i64),
    });
    let actions = materials.actions.iter().map(|(text, n)| Item {
        name: text.clone(),
        hint: String::new(),
        count: *n,
        place: Place::Task,
    });
    let tasks = audit.tasks.iter().filter(|t| t.crew == crew).map(|t| Item {
        name: format!("{} · {}", t.category, pretty_name(&t.item)),
        hint: format!("{}\n{}\n{}", t.phase_name, coords(t.at, ", "), t.instruction),
        count: t.quantity.into(),
        place: Place::At(t.at.x, t.at.y, t.at.z),
    });
    things.chain(actions).chain(tasks).collect()
}

/// A name that is being changed in its cell.
struct Rename {
    row: usize,
    column: usize,
    text: String,
    fresh: bool,
}
enum Renamed {
    Going,
    /// Keep it, and with Tab go on to the next name.
    Kept {
        next: bool,
    },
    Dropped,
}
impl Rename {
    fn show(&mut self, cell: &mut Cell) -> Renamed {
        let id = cell.ui.scope_id().with("rename");
        if self.fresh {
            let mut state = TextEdit::load_state(cell.ui.ctx(), id).unwrap_or_default();
            let end = CCursor::new(self.text.chars().count());
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
            state.store(cell.ui.ctx(), id);
            cell.ui.memory_mut(|m| m.request_focus(id));
        }
        let rect = cell.rect.shrink2(vec2(2.0, 3.0));
        cell.ui.painter().rect_filled(rect, 4.0, theme::FIELD);
        let field = TextEdit::singleline(&mut self.text)
            .id(id)
            .char_limit(LONGEST)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)))
            .align(Align2::LEFT_CENTER)
            .min_size(rect.size())
            .desired_width(rect.width() - 16.0);
        let response = cell.ui.put(rect, field).named("phaseRename");
        let edge = egui::Stroke::new(1.0, theme::FIELD_FOCUS);
        cell.ui.painter().rect_stroke(rect, 4.0, edge, egui::StrokeKind::Inside);
        cell.say(&self.text);
        // These keys are for the name. The dialog must not close or save with them.
        let hit = |key| cell.ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (escape, enter, tab) = (hit(Key::Escape), hit(Key::Enter), hit(Key::Tab));
        if escape {
            return Renamed::Dropped;
        }
        if !std::mem::take(&mut self.fresh) && (enter || tab || !response.has_focus()) {
            return Renamed::Kept { next: tab };
        }
        Renamed::Going
    }
}

struct Planner {
    plan: Phases,
    /// The plan in the project.
    saved: Phases,
    /// Another number after every change of the plan.
    turn: u64,
    facts: Facts,
    axis: usize,
    auditing: Latest<(State, u64), Audit>,
    audit: Option<Audit>,
    /// What each phase got when it was last counted: blocks, extra claims and tasks.
    counts: Vec<Option<[i64; 3]>>,
    /// Reading the approved design takes long, so its label is kept.
    label: Option<(State, String)>,
    table: Table,
    crew: String,
    items: Vec<Item>,
    inventory: Table,
    rename: Option<Rename>,
    /// Another list of phases, and the row to choose, once the user agreed.
    agreed: Rc<RefCell<Option<(Phases, usize)>>>,
    /// The answer to whether changes should be kept before the dialog closes.
    leaving: Rc<RefCell<Option<bool>>>,
    working: Working,
    said: &'static str,
    /// The row or the task that is marked in the view.
    shown: Option<(Option<usize>, Option<usize>, u64)>,
    model: Option<Model>,
    before: Before,
}
pub fn open(ed: &mut Editor) {
    ed.finish_stroke();
    let plan = match Phases::read(&ed.world) {
        Ok(plan) => plan,
        Err(e) => return ed.ask(Message::new(NAME, e.0), |_, _| ()),
    };
    let facts = Facts::of(ed);
    let mut dialog = Planner {
        saved: plan.clone(),
        counts: vec![None; plan.rows.len()],
        plan,
        turn: 0,
        axis: Phases::split_axis(facts.area),
        facts,
        auditing: Latest::default(),
        audit: None,
        label: None,
        table: Table::new("phaseTable", &COLUMNS),
        crew: String::new(),
        items: Vec::new(),
        inventory: Table::new("phaseInventory", &ITEMS),
        rename: None,
        agreed: Rc::default(),
        leaving: Rc::default(),
        working: Working::default(),
        said: "",
        shown: None,
        model: None,
        before: Before::of(ed),
    };
    dialog.changed(0);
    ed.show_dialog(dialog);
}
impl Planner {
    /// The plan is another one now.
    fn changed(&mut self, row: usize) {
        self.turn += 1;
        self.said = "";
        self.working.clear();
        let count = self.plan.rows.len();
        self.counts.resize(count, None);
        self.table.set((0..count as u32).collect());
        self.table.choose(count.checked_sub(1).map(|last| row.min(last)));
    }
    fn count(&mut self, ed: &Editor) {
        let state = state_of(ed);
        if self.facts.of != state && ed.world.active.is_none() {
            self.facts = Facts::of(ed);
        }
        let done = self.auditing.want(ed, (state, self.turn), || {
            let (w, plan) = (ed.world.snapshot(), self.plan.clone());
            let label = self.label.clone().filter(|l| l.0 == state).map(|l| l.1);
            move || {
                let label = label.map_or_else(|| revision_label(&w), Ok)?;
                audit_as(&w, &plan, label)
            }
        });
        match done {
            Some(Ok(audit)) => {
                self.label = Some((state, audit.revision.clone()));
                if audit.assigned.len() == self.plan.rows.len() {
                    let rows = audit.assigned.iter().zip(&audit.overlaps).zip(&audit.assigned_tasks);
                    self.counts = rows.map(|((a, b), c)| Some([*a, *b, *c])).collect();
                }
                self.audit = Some(audit);
                self.list_items();
            }
            Some(Err(e)) => {
                self.audit = None;
                self.working.say(e.0);
            }
            None => {}
        }
    }
    fn list_items(&mut self) {
        let Some(audit) = &self.audit else { return };
        if !audit.crews.contains_key(&self.crew) {
            self.crew = audit.crews.keys().next().cloned().unwrap_or_default();
        }
        // The same thing stays chosen.
        let before = self.inventory.chosen().and_then(|i| self.items.get(i));
        let before = before.map(|i| (i.name.clone(), i.place));
        self.items = items(audit, &self.crew);
        self.arrange();
        let row = before.and_then(|b| self.items.iter().position(|i| i.name == b.0 && i.place == b.1));
        self.inventory.choose(row);
    }
    fn arrange(&mut self) {
        let items = &self.items;
        self.inventory.arrange(0..items.len(), |a, b, column| match column {
            0 => items[a].name.cmp(&items[b].name),
            1 => items[a].count.cmp(&items[b].count),
            2 => items[a].place.cmp(&items[b].place),
            _ => Ordering::Equal,
        });
    }
    /// Put another list in the place of this one. Asks before phases are lost.
    fn replace(&mut self, ed: &mut Editor, plan: Phases, row: usize) {
        if self.plan.rows.is_empty() {
            return *self.agreed.borrow_mut() = Some((plan, row));
        }
        let question = "Replace the current phase list? The model and parts stay unchanged.";
        let agreed = Rc::downgrade(&self.agreed);
        let message = Message::new("Replace phases", question).buttons("Replace", "Cancel");
        ed.ask(message, move |_, answer| {
            if let Some(place) = agreed.upgrade().filter(|_| answer == Answer::Yes) {
                *place.borrow_mut() = Some((plan, row));
            }
        });
    }
    fn renamed(&mut self, end: Renamed) {
        let next = match end {
            Renamed::Going => return,
            Renamed::Dropped => return self.rename = None,
            Renamed::Kept { next } => next,
        };
        let Some(Rename { row, column, text, .. }) = self.rename.take() else { return };
        let Some(phase) = self.plan.rows.get_mut(row) else { return };
        let target = if column == NAME_COLUMN { &mut phase.name } else { &mut phase.crew };
        let text = short(text.trim());
        if !text.is_empty() && *target != text {
            *target = text;
            self.changed(row);
        }
        if next && column == NAME_COLUMN {
            self.begin(row, CREW_COLUMN);
        }
    }
    fn begin(&mut self, row: usize, column: usize) {
        let Some(phase) = self.plan.rows.get(row) else { return };
        let text = if column == NAME_COLUMN { &phase.name } else { &phase.crew };
        self.rename = Some(Rename { row, column, text: text.clone(), fresh: true });
    }
    /// Keep the plan in the project, then go on. False when it cannot be kept.
    fn keep(&self, ed: &mut Editor, then: impl FnOnce(&mut Editor) + 'static) -> bool {
        if let Err(e) = self.plan.validate() {
            ed.ask(Message::new(NAME, e.0), |_, _| ());
            return false;
        }
        if self.plan == self.saved {
            then(ed);
        } else {
            let plan = self.plan.clone();
            ed.apply_then(NAME, move |w| plan.save(w), then);
        }
        true
    }
    fn output(&self, ed: &mut Editor, sheets: bool) {
        let (w, plan) = (ed.world.snapshot(), self.plan.clone());
        let label = self.label.clone().filter(|l| l.0 == state_of(ed)).map(|l| l.1);
        let files = if sheets {
            Files::save("Save construction sheets", "sheets.pdf".into()).filter("PDF", &["pdf"])
        } else {
            Files::save("Save crew inventory", "crews.csv".into()).filter("CSV", &["csv"])
        };
        let write = move |path: &Path| {
            if sheets {
                let sheets = print_phases(&w, &plan)?;
                save_atomic(path, &sheets.bytes).map(|()| sheets.pages)
            } else {
                let label = label.map_or_else(|| revision_label(&w), Ok)?;
                let text = crew_inventory(&audit_as(&w, &plan, label)?)?;
                save_atomic(path, text.as_bytes()).map(|()| 0)
            }
        };
        let said = move |_: &mut Editor, pages, path: &Path| match sheets {
            true => format!("Saved {} in {}", amount(pages as i64, "sheet"), path.display()),
            false => format!("Saved inventory in {}", path.display()),
        };
        self.working.save(ed, files, "Export plan", write, said);
    }
    /// Outline the regions of the chosen phase, or the place of the chosen task.
    fn look(&mut self, ui: &Ui, ed: &mut Editor, follow: bool) {
        let now = Some((self.table.chosen(), self.inventory.chosen(), self.turn));
        if self.shown == now && !follow {
            return;
        }
        self.shown = now;
        let areas = self.table.chosen().and_then(|i| self.plan.rows.get(i)).map_or(&[][..], |p| &p.areas);
        let mut marks: Vec<_> = areas.iter().take(MOST_BOXES).map(|a| mark(*a, GOLD, 0.1)).collect();
        let mut all = Area::EMPTY;
        areas.iter().for_each(|a| all.include(*a));
        if let Some(Item { place: Place::At(x, y, z), .. }) =
            self.inventory.chosen().and_then(|i| self.items.get(i))
        {
            all = Area::at(Pos::new(*x, *y, *z));
            marks.push(mark(all, MINT, 0.25));
        }
        if let Some(p) = self.audit.as_ref().and_then(|a| a.gap.or(a.conflict)) {
            marks.push(mark(Area::at(p), CORAL, 0.25));
        }
        ed.marks.insert("phases", marks);
        if follow
            && all.valid()
            && let Some(model) = &self.model
        {
            model.frame(ui, ed, all, 9.0);
        }
    }

    fn sources(&mut self, ui: &mut Ui, ed: &mut Editor) {
        let mut row = Feet::line(ui);
        let button = |text, name, enabled| Button { text, name, enabled, ..Button::default() };
        if row.left(ui, button("Use parts", "phaseParts", self.facts.parts)) {
            self.replace(ed, Phases::from_parts(&ed.world.snapshot()), 0);
        }
        if row.left(ui, button("Split into two crews", "phaseSplit", true)) {
            match Phases::split(self.facts.area, self.axis) {
                Ok(plan) => self.replace(ed, plan, 0),
                Err(_) => self.said = "Choose a longer axis to split.",
            }
        }
        row.place(ui, 122.0, |ui| {
            combo(ui, "phaseAxis", &mut self.axis, &AXES, 122.0);
        });
        if self.facts.furnishings && row.right(ui, button("Separate furnishings", "phaseFurnish", true)) {
            self.replace(ed, Phases::separate_furnishings(&ed.world.snapshot()), 1);
        }
        let count = self.plan.rows.len();
        let left = self.audit.as_ref().is_some_and(|a| a.gaps > 0 || a.missing_tasks > 0);
        let rest = left && count < MAX_PHASES && self.plan.remainder().is_none();
        if row.right(ui, button("Assign remaining", "phaseRest", rest)) {
            let row = self.plan.assign_remaining();
            self.changed(row);
        }
        let regions: usize = self.plan.rows.iter().map(|p| p.areas.len()).sum();
        let area = ed.world.selection.filter(|_| count < MAX_PHASES && regions < MAX_REGIONS);
        if row.right(ui, button("Add selection", "phaseAdd", area.is_some()))
            && let Some(area) = area
        {
            let row = self.plan.add_region(area);
            self.counts.insert(row.min(self.counts.len()), None);
            self.changed(row);
        }
    }
    fn phases(&mut self, ui: &mut Ui, size: Vec2) -> bool {
        let shape = View {
            size,
            sorts: false,
            empty: "No phases yet. Use the parts, split the build or add a selection.",
            ..View::default()
        };
        let (plan, counts, rename) = (&self.plan, &self.counts, &mut self.rename);
        let (mut end, mut begin) = (Renamed::Kept { next: false }, None);
        let did = self.table.show(ui, shape, |cell| {
            let phase = &plan.rows[cell.row];
            let place = (cell.row, cell.column);
            match cell.column {
                0 => cell.text(&(cell.row + 1).to_string()),
                NAME_COLUMN | CREW_COLUMN => {
                    if let Some(rename) = rename.as_mut().filter(|r| (r.row, r.column) == place) {
                        end = rename.show(cell);
                        return;
                    }
                    let twice = cell.ui.input(|i| {
                        let first = PointerButton::Primary;
                        i.pointer.button_double_clicked(first) || i.pointer.button_triple_clicked(first)
                    });
                    if twice && cell.ui.rect_contains_pointer(cell.rect) {
                        begin = Some(place);
                    }
                    let name = cell.column == NAME_COLUMN;
                    let hint = if name { regions(phase) } else { String::new() };
                    cell.hinted(if name { &phase.name } else { &phase.crew }, &hint);
                }
                column => {
                    let count = counts[cell.row].map(|c| c[column - 3]);
                    if column == 4 && !plan.prioritize && count.unwrap_or(0) > 0 {
                        cell.color = theme::rgb(0xff_d5_8c);
                    }
                    cell.text(&count.map(number).unwrap_or_default());
                }
            }
        });
        // Also when its row was scrolled away.
        if self.rename.is_some() {
            self.renamed(end);
        }
        let free = self.rename.is_none() && ui.memory(|m| m.focused()).is_none();
        if free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2)) {
            begin = self.table.chosen().map(|row| (row, NAME_COLUMN));
        }
        if let Some((row, column)) = begin {
            self.begin(row, column);
        }
        did == Did::Choose
    }
    /// Buttons for the chosen phase. True when the plan is to be saved to look at a problem.
    fn order(&mut self, ui: &mut Ui) -> bool {
        let chosen = self.table.chosen();
        let fixed = |row: usize| self.plan.rows.get(row).is_some_and(|p| !p.takes_the_rest());
        let moves = |down: bool| {
            chosen.is_some_and(|row| {
                fixed(row) && (down || row > 0) && fixed(if down { row + 1 } else { row - 1 })
            })
        };
        let (up, down) = (moves(false), moves(true));
        let mut row = Feet::line(ui);
        let button = |text, name, enabled| Button { text, name, enabled, ..Button::default() };
        for (text, name, enabled, below) in
            [("Move up", "phaseUp", up, false), ("Move down", "phaseDown", down, true)]
        {
            if row.left(ui, button(text, name, enabled))
                && let Some(from) = chosen
                && let Some(to) = self.plan.shift(from, below)
            {
                self.counts.swap(from, to);
                self.changed(to);
            }
        }
        if row.left(ui, button("Remove", "phaseRemove", chosen.is_some()))
            && let Some(at) = chosen
        {
            self.plan.rows.remove(at);
            self.counts.remove(at);
            self.changed(at);
        }
        let problem = self.audit.as_ref().and_then(|a| a.gap.or(a.conflict));
        let gap = self.audit.as_ref().is_some_and(|a| a.gap.is_some());
        row.right(
            ui,
            Button {
                text: if gap { "Locate gap" } else { "Locate overlap" },
                name: "phaseLocate",
                tip: "Save the plan and select a problem cell in the editor.",
                enabled: problem.is_some(),
                ..Button::default()
            },
        )
    }
    fn settings(&mut self, ui: &mut Ui) {
        let mut row = Feet::line(ui);
        let chosen = self.table.chosen().filter(|i| *i < self.plan.rows.len());
        row.place(ui, 186.0, |ui| {
            if chosen.is_none() {
                ui.disable();
            }
            let mut scope = chosen.map_or(usize::MAX, |i| self.plan.rows[i].scope as usize);
            let changed = combo(ui, "phaseScope", &mut scope, &Work::ALL.map(Work::label), 186.0);
            if let (true, Some(i)) = (changed, chosen) {
                self.plan.rows[i].scope = Work::ALL[scope];
                self.changed(i);
            }
        });
        let mut earliest = self.plan.prioritize;
        if row.check(ui, &mut earliest, "Give overlapping work to the earliest phase", "", true) {
            self.plan.prioritize = earliest;
            self.changed(chosen.unwrap_or(0));
        }
    }
    fn carried(&mut self, ui: &mut Ui, size: Vec2) -> bool {
        let crews: Vec<&String> = self.audit.iter().flat_map(|a| a.crews.keys()).collect();
        let names: Vec<String> = crews.iter().map(|c| format!("Inventory   ·   {c}")).collect();
        let mut at = crews.iter().position(|c| **c == self.crew).unwrap_or(0);
        let chosen = ui.add_enabled_ui(!names.is_empty(), |ui| {
            combo(ui, "phaseCrew", &mut at, &names, size.x).then(|| crews[at].clone())
        });
        if let Some(crew) = chosen.inner {
            self.crew = crew;
            self.list_items();
        }
        let empty = if names.is_empty() { "" } else { "Nothing to carry" };
        let shape = View { size: size - vec2(0.0, HEIGHT + 8.0), keys: false, empty, ..View::default() };
        let items = &self.items;
        let did = self.inventory.show(ui, shape, |cell| {
            let item = &items[cell.row];
            match cell.column {
                0 => cell.hinted(&item.name, &item.hint),
                1 => cell.text(&number(item.count)),
                _ => cell.text(&item.place.text()),
            }
        });
        if did == Did::Sort {
            self.arrange();
        }
        did == Did::Choose
    }
}
/// At most as long as a saved name can be.
fn short(text: &str) -> String {
    let mut left = LONGEST;
    let fits = |c: &char| {
        let fits = c.len_utf16() <= left;
        left = left.saturating_sub(c.len_utf16());
        fits
    };
    text.chars().take_while(fits).collect::<String>().trim_end().to_owned()
}
fn regions(phase: &Phase) -> String {
    let Some(first) = phase.areas.first() else { return "All remaining work".into() };
    let count = amount(phase.areas.len() as i64, "region");
    format!("{count}\n{}  to  {}", coords(first.lo, ", "), coords(first.hi, ", "))
}
impl Dialog for Planner {
    fn id(&self) -> &'static str {
        "phaseDialog"
    }
    fn title(&self) -> String {
        NAME.into()
    }
    fn size(&self) -> Vec2 {
        vec2(948.0, 600.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn closed(&mut self, ed: &mut Editor) {
        if ed.marks.remove("phases").is_some() {
            self.before.restore(ed);
        }
    }
    /// A key pressed by mistake must not cost a long plan. "Cancel" means it.
    fn dismiss(&mut self, ed: &mut Editor) -> bool {
        if self.plan == self.saved {
            return true;
        }
        let message = Message::new("Unsaved phases", "Save the changed phases?")
            .id("phaseChangesDialog")
            .buttons("Save", "Cancel")
            .other("Discard");
        let leaving = self.leaving.clone();
        ed.ask(message, move |_, answer| {
            *leaving.borrow_mut() = match answer {
                Answer::Yes => Some(true),
                Answer::No => None,
                Answer::Other(_) => Some(false),
            };
        });
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let leaving = self.leaving.take();
        match leaving {
            Some(true) if self.keep(ed, |_| ()) => return false,
            Some(false) => return false,
            _ => {}
        }
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        let agreed = self.agreed.take();
        if let Some((plan, row)) = agreed {
            (self.plan, self.counts) = (plan, Vec::new());
            self.changed(row);
        }
        self.count(ed);
        let blocks = ed.world.count;
        let summary = match &self.audit {
            _ if self.auditing.slow(ui) => "Counting…".into(),
            Some(audit) => audit.summary(blocks),
            None => String::new(),
        };
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 20.0));
        line(
            ui,
            rect.left_center(),
            Align2::LEFT_CENTER,
            &summary,
            font(15.0, 600),
            theme::BRIGHT,
            rect.width(),
        );
        let said = ui.interact(rect, ui.scope_id().with("summary"), Sense::hover());
        said.named(&format!("phaseSummary: {summary}")).named("phaseSummary");
        muted(
            ui,
            if self.facts.survey {
                "Phases cover all occupied design cells, including unchanged site placements. For remaining \
                 work and materials, use Construction progress."
            } else {
                "Double-click a phase or crew name to edit it. Regions use fixed project coordinates, \
                 independent of parts."
            },
        );
        self.sources(ui, ed);

        let advice = match (self.working.text(), &self.audit) {
            _ if !self.said.is_empty() => self.said.to_owned(),
            (Some(text), _) => text,
            (None, Some(audit)) => audit.advice(blocks).to_owned(),
            (None, None) => String::new(),
        };
        let note = Quiet::new(ui, &advice, 1);
        let height = ui.available_height() - note.height - 8.0 - FEET;
        let left = ((ui.available_width() - 12.0) * 0.58).round();
        let (mut follow, mut locate) = (false, false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(left);
                follow = self.phases(ui, vec2(left, height - 2.0 * (HEIGHT + 8.0)));
                locate = self.order(ui);
                self.settings(ui);
            });
            ui.vertical(|ui| {
                let size = vec2(ui.available_width(), height);
                follow |= self.carried(ui, size);
            });
        });
        self.look(ui, ed, follow);
        note.show(ui, "phaseNote");

        if locate && let Some(p) = self.audit.as_ref().and_then(|a| a.gap.or(a.conflict)) {
            ed.marks.remove("phases");
            self.before.restore(ed);
            let kept = self.keep(ed, move |ed| {
                ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(p))));
                ed.tools.fit(&ed.world, false);
            });
            return !kept;
        }
        let ready = self.audit.as_ref().is_some_and(|a| a.ready() && (blocks > 0 || !a.tasks.is_empty()));
        let ready = ready && !self.auditing.running() && !self.working.busy();
        let mut feet = Feet::new(ui);
        for (text, name, sheets) in
            [("Crew inventory CSV…", "phaseCSV", false), ("Print sheets to PDF…", "phasePDF", true)]
        {
            if feet.left(ui, Button { text, name, enabled: ready, ..Button::default() }) {
                self.output(ed, sheets);
            }
        }
        let save =
            Button { text: "Save phases", name: "phaseSave", kind: Kind::Primary, ..Button::default() };
        if feet.right(ui, save) {
            return !self.keep(ed, |_| ());
        }
        !feet.right(ui, Button { text: "Cancel", name: "phaseCancel", ..Button::default() })
    }
}
