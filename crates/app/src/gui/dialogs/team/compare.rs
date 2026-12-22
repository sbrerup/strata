//! "Compare drafts": what a peer changed, what both changed, and which side to use there.

use super::super::revisions::{saved_view, without_connections};
use super::super::site::list::{Did, List, says, text};
use super::super::site::model::{self, BESIDE, Drawing, Model, boxes, mark};
use super::super::site::problem;
use super::{CLASH, NAME, PEER, outline};
use crate::gui::controls::{combo, muted, note};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use crate::gui::widgets::{Button, Kind};
use egui::{Rect, Ui, Vec2, vec2};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use strata_assets::Look;
use strata_core::format::load_file;
use strata_core::{Area, Pos, Result, World};
use strata_plan::team::{DraftReview, Merge};

/// More boxes than this take time in every frame and say nothing.
const MOST_BOXES: usize = 240;

struct Compare {
    file: String,
    task: Task<Reviewed>,
    now: Option<Reviewed>,
    /// The choice of each conflict, as an index into `DraftReview::USES`.
    uses: Vec<usize>,
    /// Choices were made since the last calculation began.
    changed: bool,
    conflict: Option<usize>,
    cell: Option<usize>,
    /// Which list has the arrow keys.
    active: usize,
    merging: Task<Merge>,
    merged: Rc<Cell<bool>>,
    model: Option<Model>,
    height: f32,
}
/// The state of a merge with some choices made, and everything to show about it.
struct Reviewed {
    /// Copied and dropped by the workers only: it is large.
    review: Arc<DraftReview>,
    failed: bool,
    heading: String,
    cells: Vec<(Pos, String)>,
    drawing: Option<Drawing>,
}
fn reviewed(review: DraftReview, ours: &World, problem: Result, look: &Look) -> Reviewed {
    let plan = &review.plan;
    let cells = plan.remote.iter().map(|p| (*p, review.incoming_line(*p))).collect();
    let clashes = boxes(plan.conflicts.iter().filter_map(|c| c.at));
    let peers = boxes(plan.remote.iter().copied());
    let clashes = clashes.into_iter().map(|b| mark(b, CLASH, 0.13));
    let marks = clashes.chain(peers.into_iter().map(|b| mark(b, PEER, 0.05))).take(MOST_BOXES).collect();
    let (mut placed, mut removed) = (Vec::new(), Vec::new());
    for p in &plan.remote {
        match plan.result.get(*p) {
            // What goes away is drawn as it is now.
            id if id.is_air() => removed.push((*p, ours.get(*p))),
            id => placed.push((*p, id)),
        }
    }
    let failed = problem.is_err() || plan.problem.is_some();
    let heading = problem.map_or_else(|e| e.0, |()| review.heading());
    let drawing = Some(Drawing::new(look, marks, placed, removed));
    Reviewed { review: Arc::new(review), failed, heading, cells, drawing }
}
pub fn open(ed: &mut Editor, path: PathBuf) {
    let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (w, look): (World, _) = (ed.world.snapshot(), ed.assets.look());
    let task = ed.task(move || {
        let theirs = Arc::new(load_file(&path)?.world);
        Ok(reviewed(DraftReview::new(&w, theirs)?, &w, Ok(()), &look))
    });
    let dialog = Compare {
        file,
        task,
        now: None,
        uses: Vec::new(),
        changed: false,
        conflict: None,
        cell: None,
        active: 0,
        merging: Task::default(),
        merged: Rc::default(),
        model: None,
        // In a low window the lists leave some of the model in sight.
        height: ed.viewport.rect.map_or(575.0, |view| (view.height() - 190.0).clamp(360.0, 575.0)),
    };
    ed.show_dialog(dialog);
}
impl Compare {
    /// Pick up finished work. False when the drafts cannot be compared.
    fn update(&mut self, ui: &Ui, ed: &mut Editor) -> bool {
        match self.task.poll() {
            Some(Ok(mut now)) => {
                if let Some(drawing) = now.drawing.take() {
                    drawing.show(ui, ed);
                }
                if self.now.is_none() {
                    self.uses = vec![0; now.review.rows.len()];
                    self.active = usize::from(self.uses.is_empty());
                }
                self.cell = self.cell.filter(|i| *i < now.cells.len());
                if let Some(old) = self.now.replace(now) {
                    let forget = move || {
                        drop(old);
                        Ok(())
                    };
                    ed.later(forget, |_, _| ());
                }
            }
            Some(Err(e)) => {
                problem(ed, NAME, e);
                return false;
            }
            None => {}
        }
        if self.changed
            && !self.task.running()
            && !self.merging.running()
            && let Some(now) = &self.now
        {
            self.changed = false;
            let (review, uses) = (now.review.clone(), self.uses.clone());
            let (w, look) = (ed.world.snapshot(), ed.assets.look());
            self.task = ed.task(move || {
                let mut review = DraftReview::clone(&review);
                let choices = review.rows.iter().zip(&uses).filter(|(_, used)| **used > 0);
                review.choices = choices.map(|(row, used)| (row.key.clone(), *used == 2)).collect();
                let done = review.choose([], None);
                Ok(reviewed(review, &w, done, &look))
            });
        }
        match self.merging.poll() {
            Some(Ok(merge)) => {
                let merged = self.merged.clone();
                without_connections(ed, |ed| {
                    ed.apply_then(Merge::EDIT, |w| merge.apply(w), move |_| merged.set(true));
                });
            }
            Some(Err(e)) => problem(ed, NAME, e),
            None => {}
        }
        true
    }
    fn conflicts(&mut self, ui: &mut Ui, height: f32) -> Option<Pos> {
        let (c, rows) = (DraftReview::COLUMNS, &self.now.as_ref()?.review.rows);
        let list = List {
            name: "mergeTable",
            size: vec2(ui.available_width(), height),
            row: 36.0,
            count: rows.len(),
            columns: &[(c[0], 170.0), (c[1], 0.0), (c[2], 0.0), (c[3], 164.0)],
            keys: self.active == 0,
            opens: true,
        };
        let (uses, changed) = (&mut self.uses, &mut self.changed);
        let did = list.show(ui, &mut self.conflict, |ui, i, cell, color| {
            let row = &rows[i];
            for (cell, what) in cell.iter().zip([&row.label, &row.ours, &row.theirs]) {
                text(ui, *cell, what, 400, color);
            }
            let place = Rect::from_center_size(cell[3].center(), vec2(cell[3].width() - 12.0, 30.0));
            let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt(i));
            *changed |= combo(&mut cell, &format!("use:{i}"), &mut uses[i], &DraftReview::USES, 152.0);
        });
        if did != Did::Nothing {
            self.active = 0;
        }
        (did == Did::Open).then_some(self.conflict).flatten().and_then(|i| rows[i].at)
    }
    /// One click for every row.
    fn all(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            muted(ui, "Use for every conflict");
            for (use_, name) in [(1, "useOurs"), (2, "useTheirs")] {
                let text = DraftReview::USES[use_];
                let b = Button { text, name, kind: Kind::Boxed, ..Button::default() };
                if b.add(ui).clicked() {
                    self.uses.fill(use_);
                    self.changed = true;
                }
            }
        });
    }
}
impl Dialog for Compare {
    fn id(&self) -> &'static str {
        "mergeDialog"
    }
    fn title(&self) -> String {
        "Compare drafts".into()
    }
    fn size(&self) -> Vec2 {
        vec2(890.0, self.height)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if self.model.is_none() {
            self.model = Some(Model::new(ui, ed));
            ed.team.quiet = true;
            outline(ed);
        }
        if !self.update(ui, ed) || self.merged.get() {
            return false;
        }
        let (heading, color) = match &self.now {
            None => (format!("Comparing with {}…\n ", self.file), theme::DISABLED),
            Some(now) if now.failed => (now.heading.clone(), theme::PROBLEM),
            Some(now) => (now.heading.clone(), theme::TEXT),
        };
        says(note(ui, &heading, color), "mergeHeading", &heading);
        let bottom = ui.max_rect().bottom() - 30.0 - 16.0;
        let mut go = None;
        let cells = self.now.as_ref().map_or(0, |n| n.cells.len());
        if !self.uses.is_empty() {
            self.all(ui);
            let room = bottom - ui.cursor().min.y;
            let need = 28.0 + 36.0 * self.uses.len() as f32 + 2.0;
            let most = if cells > 0 { room * 0.6 } else { room };
            go = self.conflicts(ui, need.min(most));
        }
        let (now, active) = (&self.now, &mut self.active);
        if let Some(now) = now.as_ref().filter(|n| !n.cells.is_empty()) {
            let list = List {
                name: "Incoming blocks",
                size: vec2(ui.available_width(), (bottom - ui.cursor().min.y).max(54.0)),
                row: 26.0,
                count: cells,
                columns: &[],
                keys: *active == 1,
                opens: true,
            };
            let did = list.show(ui, &mut self.cell, |ui, i, cell, color| {
                text(ui, cell[0], &now.cells[i].1, 400, color);
            });
            if did != Did::Nothing {
                *active = 1;
            }
            if did == Did::Open {
                go = self.cell.map(|i| now.cells[i].0);
            }
        }
        if let (Some(at), Some(model)) = (go, &self.model) {
            if ed.tools.planes.hides(at) {
                ed.tools.planes.cut = false;
            }
            model.frame(ui, ed, Area::at(at), 16.0);
        }
        let idle = !self.changed && !self.task.running() && !self.merging.running();
        let ready = self.now.as_ref().filter(|now| idle && !now.failed && now.review.plan.ready());
        let rest = (bottom - ui.cursor().min.y).max(0.0);
        ui.add_space(rest);
        let footer = Footer { primary: "Merge into draft", enabled: ready.is_some(), ..Footer::default() };
        match (footer.show(ui), ready) {
            (Pressed::Primary, Some(now)) => {
                let (review, view) = (now.review.clone(), saved_view(ed));
                self.merging = ed.task(move || review.merge(&view));
            }
            (Pressed::Cancel, _) => return false,
            _ => {}
        }
        true
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.model = None;
        model::hide(ed);
        ed.team.quiet = false;
        outline(ed);
    }
}
