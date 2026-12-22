//! Material list: what a build takes, and where it goes.

pub(super) mod table;
pub(super) mod work;

use self::table::{Column, Did, Table, View, numbers, ordered, words};
use self::work::{FEET, Feet, Latest, Quiet, Scopes, state_of, total};
use super::site::model::{BESIDE, Before, Model, boxes, mark};
use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::combo;
use crate::gui::dialog::Dialog;
use crate::gui::editor::Editor;
use crate::gui::widgets::{Button, Kind};
use egui::{Ui, Vec2, vec2};
use rustc_hash::FxHashMap;
use std::cmp::Ordering;
use std::sync::Arc;
use strata_core::format::save_atomic;
use strata_core::survey::survey;
use strata_core::{Area, Id, Result, World};
use strata_edit::GOLD;
use strata_plan::delivery::change_package;
use strata_plan::materials::{MaterialRow, MaterialView, Materials, stack_limit};

const PICTURE: f32 = 26.0;
/// More boxes than this say nothing, and take time in every frame.
const MOST_BOXES: usize = 240;

struct Counted {
    materials: Materials,
    /// What was counted: the design, or only its changes when there is a survey.
    world: Arc<World>,
    lists: [Vec<MaterialRow>; 3],
}
fn count(w: World, area: Area) -> Result<Counted> {
    let world = if survey(&w)?.is_some() { change_package(&w, area)?.1 } else { w };
    let materials = Materials::of(&world, area);
    Ok(Counted { lists: MaterialView::ALL.map(|v| materials.rows(v)), materials, world: Arc::new(world) })
}
/// Where the blocks of a row are: a box around all, and boxes that they fill.
fn places(w: &World, area: Area, view: MaterialView, key: &str) -> Option<(Area, Vec<Area>)> {
    let mut known: FxHashMap<Id, bool> = FxHashMap::default();
    let mut cells = Vec::new();
    w.visit(area, |p, id| {
        let counts = |id| {
            let one = Materials::of_states([(id, 1)]);
            let list = match view {
                MaterialView::Inventory => one.inventory,
                MaterialView::Placed => one.blocks,
                MaterialView::Actions => one.actions,
            };
            list.contains_key(key)
        };
        if *known.entry(id).or_insert_with(|| counts(id)) {
            cells.push(p);
        }
    });
    let mut found = boxes(cells);
    let mut all = *found.first()?;
    found.iter().for_each(|b| all.include(*b));
    found.sort_by(|a, b| b.volume().total_cmp(&a.volume()));
    found.truncate(MOST_BOXES);
    Some((all, found))
}
fn columns(view: MaterialView) -> Vec<Column> {
    let widths: &[f32] = match view {
        MaterialView::Inventory => &[84.0, 90.0, 140.0, 58.0],
        MaterialView::Placed => &[110.0, 180.0],
        MaterialView::Actions => &[130.0],
    };
    let (first, rest) = view.columns().split_first().expect("a column");
    let rest = rest.iter().zip(widths).map(|(title, width)| numbers(title, *width));
    std::iter::once(words(first, 0.0)).chain(rest).collect()
}
fn compare(view: MaterialView, a: &MaterialRow, b: &MaterialRow, column: usize) -> Ordering {
    let size = |r: &MaterialRow| if view == MaterialView::Inventory { stack_limit(&r.key) } else { 64 };
    let full = |r: &MaterialRow| (r.count / size(r), r.count % size(r));
    match (view, column) {
        (_, 0) => a.cells[0].to_lowercase().cmp(&b.cells[0].to_lowercase()),
        (MaterialView::Inventory, 2) => size(a).cmp(&size(b)),
        (MaterialView::Inventory, 3) => full(a).cmp(&full(b)),
        (MaterialView::Inventory, 4) => {
            (a.count + size(a) - 1).div_euclid(size(a)).cmp(&(b.count + size(b) - 1).div_euclid(size(b)))
        }
        _ => a.count.cmp(&b.count),
    }
}

struct List {
    scopes: Scopes,
    view: usize,
    counting: Latest<((u64, i64), Area), Counted>,
    counted: Option<Counted>,
    area: Area,
    problem: String,
    /// One for each view, so each keeps its order and its row.
    tables: [Table; 3],
    pictures: Pictures,
    finding: Latest<(i64, usize, String), Option<(Area, Vec<Area>)>>,
    /// The row that is marked in the view.
    shown: Option<(usize, String)>,
    model: Option<Model>,
    before: Before,
}
pub fn open(ed: &mut Editor) {
    ed.finish_stroke();
    let dialog = List {
        scopes: Scopes::new(ed),
        view: 0,
        counting: Latest::default(),
        counted: None,
        area: Area::EMPTY,
        problem: String::new(),
        tables: MaterialView::ALL.map(|v| Table::new("materialsTable", &columns(v))),
        pictures: Pictures::default(),
        finding: Latest::default(),
        shown: None,
        model: None,
        before: Before::of(ed),
    };
    ed.show_dialog(dialog);
}
impl List {
    fn count(&mut self, ed: &Editor) {
        let area = self.scopes.area();
        let done = self.counting.want(ed, (state_of(ed), area), || {
            let w = ed.world.snapshot();
            move || count(w, area)
        });
        match done {
            Some(Ok(counted)) => {
                // The same item stays chosen, wherever it stands now.
                let keys: Vec<_> = (0..3).map(|v| self.key(v)).collect();
                (self.area, self.problem) = (area, String::new());
                self.counted = Some(counted);
                for (v, key) in keys.into_iter().enumerate() {
                    self.arrange(v);
                    let lists = &self.counted.as_ref().expect("a count").lists;
                    let row = key.and_then(|key| lists[v].iter().position(|r| r.key == key));
                    self.tables[v].choose(row);
                }
                (self.shown, self.finding) = (None, Latest::default());
            }
            Some(Err(e)) => (self.counted, self.problem) = (None, e.0),
            None => {}
        }
    }
    fn rows(&self, view: usize) -> &[MaterialRow] {
        self.counted.as_ref().map_or(&[], |c| &c.lists[view])
    }
    fn key(&self, view: usize) -> Option<String> {
        Some(self.rows(view).get(self.tables[view].chosen()?)?.key.clone())
    }
    fn arrange(&mut self, view: usize) {
        let Some(counted) = &self.counted else { return };
        let (rows, kind) = (&counted.lists[view], MaterialView::ALL[view]);
        self.tables[view].arrange(0..rows.len(), |a, b, column| compare(kind, &rows[a], &rows[b], column));
    }
    /// Mark the blocks of the chosen row and bring them into sight.
    fn find(&mut self, ui: &Ui, ed: &mut Editor) {
        let Some(key) = self.key(self.view) else {
            self.shown = None;
            ed.marks.remove("materials");
            return;
        };
        let now = (self.view, key.clone());
        if self.shown.as_ref() == Some(&now) {
            return;
        }
        let Some(counted) = &self.counted else { return };
        let (view, area) = (MaterialView::ALL[self.view], self.area);
        let world = counted.world.clone();
        let wanted = (ed.world.revision, self.view, key.clone());
        let found = self.finding.want(ed, wanted, || move || Ok(places(&world, area, view, &key)));
        let Some(Ok(found)) = found else { return };
        self.shown = Some(now);
        let Some((all, boxes)) = found else { return drop(ed.marks.remove("materials")) };
        ed.marks.insert("materials", boxes.into_iter().map(|b| mark(b, GOLD, 0.16)).collect());
        if let Some(model) = &self.model {
            model.frame(ui, ed, all, 9.0);
        }
    }
    /// The list in the order of the table.
    fn csv(&self) -> Option<String> {
        let csv = self.counted.as_ref()?.materials.csv(MaterialView::ALL[self.view]);
        let mut lines = csv.lines();
        let head = lines.next()?.to_owned();
        let lines: Vec<&str> = lines.collect();
        let (rows, view) = (self.rows(self.view), MaterialView::ALL[self.view]);
        let all = (0..rows.len() as u32).collect();
        let sort = self.tables[self.view].sort();
        let order = ordered(all, sort, |a, b, column| compare(view, &rows[a], &rows[b], column));
        let lines = order.iter().filter_map(|i| lines.get(*i as usize).copied());
        Some(std::iter::once(head.as_str()).chain(lines).map(|l| format!("{l}\n")).collect())
    }
    fn export(&self, ed: &mut Editor) {
        let Some(csv) = self.csv() else { return };
        let name = MaterialView::ALL[self.view].file_name().trim_end_matches(".csv").to_owned();
        ed.export_file(name, "CSV", "csv", move |path| save_atomic(path, csv.as_bytes()));
    }
}
impl Dialog for List {
    fn id(&self) -> &'static str {
        "materialsDialog"
    }
    fn title(&self) -> String {
        "Material list".into()
    }
    fn size(&self) -> Vec2 {
        vec2(690.0, 570.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove("materials");
        self.before.restore(ed);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        self.count(ed);
        let slow = self.counting.slow(ui);
        ui.horizontal(|ui| {
            let names = MaterialView::ALL.map(MaterialView::label);
            combo(ui, "materialsMode", &mut self.view, &names, 170.0);
            self.scopes.show(ui, ed, "materialsScope", 210.0);
            let summary = match &self.counted {
                _ if slow => "Counting…".into(),
                Some(counted) => counted.materials.summary(MaterialView::ALL[self.view]),
                None => String::new(),
            };
            total(ui, "materialsSummary", &summary);
        });
        let view = MaterialView::ALL[self.view];
        let note = Quiet::new(ui, view.note(), 2);
        let empty = match &self.counted {
            Some(_) => view.empty_text(),
            None => &self.problem,
        };
        let shape = View {
            size: vec2(ui.available_width(), ui.available_height() - note.height - 8.0 - FEET),
            opens: view != MaterialView::Actions,
            empty,
            ..View::default()
        };
        let rows = self.counted.as_ref().map_or(&[][..], |c| &c.lists[self.view]);
        let mut seen = Vec::new();
        let pictures = &self.pictures;
        let did = self.tables[self.view].show(ui, shape, |cell| {
            let row = &rows[cell.row];
            match (cell.column, row.source) {
                (0, Some(id)) => {
                    seen.push(id);
                    pictures.paint(cell.ui, id, cell.picture(PICTURE));
                    cell.write(&row.cells[0], &row.key, PICTURE + 4.0);
                }
                (0, None) if view != MaterialView::Actions => {
                    cell.write(&row.cells[0], &row.key, PICTURE + 4.0);
                }
                (i, _) => cell.text(&row.cells[i]),
            }
        });
        let rest: Vec<Id> = rows.iter().filter_map(|r| r.source).collect();
        let side = (PICTURE * ui.ctx().pixels_per_point()).round() as u32;
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, seen, &rest);
        if did == Did::Sort {
            self.arrange(self.view);
        }
        self.find(ui, ed);
        note.show(ui, "materialsNote");

        let chosen = self.tables[self.view].chosen().and_then(|i| self.rows(self.view)[i].source);
        let able = !self.rows(self.view).is_empty();
        let mut feet = Feet::new(ui);
        let mut used = did == Did::Open;
        if view != MaterialView::Actions {
            used |=
                feet.left(ui, Button { text: "Use block", enabled: chosen.is_some(), ..Button::default() });
        }
        let export =
            Button { text: "Export CSV…", kind: Kind::Primary, enabled: able, ..Button::default() };
        if feet.right(ui, export) {
            self.export(ed);
        }
        if let Some(id) = chosen.filter(|_| used) {
            ed.equip(id);
            return false;
        }
        !feet.right(ui, Button { text: "Close", ..Button::default() })
    }
}
