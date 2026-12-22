//! "Inspect site changes": every cell that the design changes on its site, by operation and
//! area, and a look at each one in the view. Works while an edit waits for its answer.

use super::list::{Did, List, says, text};
use super::model::{BESIDE, Before, Model, mark};
use crate::gui::controls::combo;
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, amount, grouped, line};
use egui::{Align2, Sense, Ui, Vec2};
use std::sync::Arc;
use strata_core::survey::{Survey, survey};
use strata_core::{Area, Pos, coords};
use strata_edit::GOLD;
use strata_plan::delivery::{Changes, Operation, describe_cell, describe_proposal, section_label};

type Back = Box<dyn FnOnce(&mut Editor)>;

struct Inspect {
    site: Arc<Survey>,
    changes: Arc<Changes>,
    operations: Vec<Operation>,
    /// The entries of the first list, and the one that is chosen.
    names: Vec<String>,
    operation: usize,
    part: Part,
    area: usize,
    filter: Task<Part>,
    chosen: Option<usize>,
    before: Before,
    model: Option<Model>,
    height: f32,
    back: Option<Back>,
}
/// What passes both lists.
#[derive(Default)]
struct Part {
    sections: Vec<Pos>,
    areas: Vec<String>,
    rows: Vec<usize>,
}
fn part(changes: &Changes, operation: Option<Operation>, area: Option<Pos>) -> Part {
    let sections = changes.sections(operation);
    let areas = sections.iter().map(|(key, count)| section_label(*key, *count));
    Part {
        areas: std::iter::once("All areas".into()).chain(areas).collect(),
        rows: changes.rows(operation, area),
        sections: sections.into_iter().map(|s| s.0).collect(),
    }
}
pub fn open(ed: &mut Editor, changes: Arc<Changes>, back: Back) {
    let Ok(Some(site)) = survey(&ed.world) else { return back(ed) };
    let found = changes.operations();
    let names = found.iter().map(|(op, count)| format!("{}   ·   {}", op.label(), grouped(*count as i64)));
    let mut dialog = Inspect {
        site,
        names: std::iter::once("All operations".into()).chain(names).collect(),
        operations: found.into_iter().map(|f| f.0).collect(),
        operation: 0,
        changes,
        part: Part { areas: vec!["All areas".into()], ..Part::default() },
        area: 0,
        filter: Task::default(),
        chosen: Some(0),
        before: Before::of(ed),
        model: None,
        // In a low window the list leaves some of the model in sight.
        height: ed.viewport.rect.map_or(410.0, |view| (view.height() - 300.0).clamp(250.0, 410.0)),
        back: Some(back),
    };
    dialog.choose(ed);
    ed.show_dialog(dialog);
}
impl Inspect {
    fn choose(&mut self, ed: &Editor) {
        let changes = self.changes.clone();
        let operation = self.operation.checked_sub(1).and_then(|i| self.operations.get(i)).copied();
        let area = self.area.checked_sub(1).and_then(|i| self.part.sections.get(i)).copied();
        self.filter = ed.task(move || Ok(part(&changes, operation, area)));
    }
    fn frame(&self, ui: &Ui, ed: &mut Editor) {
        let Some(row) = self.chosen.and_then(|i| self.part.rows.get(i)) else { return };
        let at = self.changes.list[*row].at;
        ed.tools.settings.show_site = true;
        (ed.tools.planes.origin.y, ed.tools.planes.cut) = (at.y, true);
        ed.marks.insert("site", vec![mark(Area::at(at), GOLD, 0.13)]);
        if let Some(model) = &self.model {
            model.frame(ui, ed, Area::at(at), 9.0);
        }
    }
}
impl Dialog for Inspect {
    fn id(&self) -> &'static str {
        "siteLocations"
    }
    fn title(&self) -> String {
        "Inspect site changes".into()
    }
    fn size(&self) -> Vec2 {
        Vec2::new(740.0, self.height)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        if let Some(Ok(part)) = self.filter.poll() {
            self.part = part;
            self.chosen = Some(0);
        }
        ui.horizontal(|ui| {
            if combo(ui, "siteOperation", &mut self.operation, &self.names, 210.0) {
                self.area = 0;
                self.choose(ed);
            }
            if combo(ui, "siteArea", &mut self.area, &self.part.areas, 330.0) {
                self.choose(ed);
            }
            let (_, rest) = ui.allocate_space(Vec2::new(ui.available_width(), HEIGHT));
            let count = amount(self.part.rows.len() as i64, "location");
            let color = if self.filter.running() { theme::DISABLED } else { theme::MUTED };
            line(ui, rest.right_center(), Align2::RIGHT_CENTER, &count, font(13.0, 400), color, rest.width());
            says(ui.interact(rest, ui.next_auto_id(), Sense::hover()), "siteCount", &count);
        });
        let list = List {
            name: "siteLocationsTable",
            size: Vec2::new(ui.available_width(), ui.available_height() - HEIGHT - 16.0),
            row: 26.0,
            count: self.part.rows.len(),
            columns: &[("X, Y, Z", 140.0), ("Operation", 150.0), ("Survey", 0.0), ("Proposal", 0.0)],
            keys: true,
            opens: true,
        };
        let did = list.show(ui, &mut self.chosen, |ui, i, cell, color| {
            let change = self.changes.list[self.part.rows[i]];
            text(ui, cell[0], &coords(change.at, ", "), 400, color);
            text(ui, cell[1], change.operation.label(), 400, color);
            text(ui, cell[2], &describe_cell(&self.site.terrain, change.at), 400, color);
            text(ui, cell[3], &describe_proposal(&ed.world, change), 400, color);
        });
        let any = !self.part.rows.is_empty();
        let left = [("Frame on model", any)];
        let pressed = Footer { left: &left, cancel: "Close", primary: "", ..Footer::default() }.show(ui);
        if did == Did::Open || pressed == Pressed::Left(0) {
            self.frame(ui, ed);
        }
        pressed != Pressed::Cancel
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.model = None;
        ed.marks.remove("site");
        self.before.restore(ed);
        if let Some(back) = self.back.take() {
            back(ed);
        }
    }
}
