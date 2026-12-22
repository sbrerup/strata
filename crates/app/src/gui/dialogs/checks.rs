//! Check build: what Minecraft would break or not know, for a look before building and before
//! an export.

use super::materials::table::{Column, Did, Table, View, words};
use super::materials::work::{FEET, Feet, Latest, Quiet, Scopes, state_of, total};
use super::site::model::{BESIDE, Before, Model, mark};
use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::check_with;
use crate::gui::dialog::Dialog;
use crate::gui::editor::Editor;
use crate::gui::icons::Icon;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line};
use egui::{Align2, Sense, Ui, Vec2, vec2};
use std::cmp::Ordering;
use strata_core::{Area, Id, coords};
use strata_edit::plane::Planes;
use strata_edit::{CORAL, GOLD};
use strata_plan::checks::{Issue, PAGE, Report, check_project, export_heading};
use strata_plan::materials::pretty_name;

const PICTURE: f32 = 26.0;
const COLUMNS: [Column; 3] = [words("Block", 210.0), words("X, Y, Z", 150.0), words("Issue", 0.0)];

/// The project, the area, whether nothing around it counts, and the page.
type Wanted = ((u64, i64), Area, bool, usize);
struct Checks {
    /// None before an export, which has its area.
    scopes: Option<Scopes>,
    area: Area,
    standalone: bool,
    skip: usize,
    checking: Latest<Wanted, Report>,
    report: Option<Report>,
    /// What the report is about.
    of: Option<(Area, bool, usize)>,
    problem: String,
    table: Table,
    pictures: Pictures,
    /// The row that is marked in the view.
    shown: Option<Issue>,
    model: Option<Model>,
    before: Option<Before>,
    planes: Planes,
    then: Option<Box<dyn FnOnce(&mut Editor)>>,
}
pub fn open(ed: &mut Editor) {
    ed.finish_stroke();
    let scopes = Scopes::new(ed);
    let dialog = Checks::new(ed, scopes.area(), Some(scopes));
    ed.show_dialog(dialog);
}
/// Show what was found before an export, then go on with `then` if the user agrees.
pub fn before_export(ed: &mut Editor, area: Area, report: Report, then: impl FnOnce(&mut Editor) + 'static) {
    let mut dialog = Checks::new(ed, area, None);
    dialog.standalone = true;
    dialog.checking.known((state_of(ed), area, true, 0));
    dialog.take(report);
    dialog.then = Some(Box::new(then));
    ed.show_dialog(dialog);
}
impl Checks {
    fn new(ed: &Editor, area: Area, scopes: Option<Scopes>) -> Self {
        Self {
            table: Table::new(if scopes.is_some() { "checksTable" } else { "exportChecksTable" }, &COLUMNS),
            scopes,
            area,
            standalone: false,
            skip: 0,
            checking: Latest::default(),
            report: None,
            of: None,
            problem: String::new(),
            pictures: Pictures::default(),
            shown: None,
            model: None,
            before: Some(Before::of(ed)),
            planes: ed.tools.planes,
            then: None,
        }
    }
    fn exports(&self) -> bool {
        self.scopes.is_none()
    }
    fn check(&mut self, ed: &Editor) {
        if let Some(area) = self.scopes.as_ref().map(Scopes::area).filter(|a| *a != self.area) {
            (self.area, self.skip) = (area, 0);
        }
        let (area, standalone, skip) = (self.area, self.standalone, self.skip);
        let done = self.checking.want(ed, (state_of(ed), area, standalone, skip), || {
            let w = ed.world.snapshot();
            move || check_project(&w, area, standalone, skip)
        });
        match done {
            // Repairs can leave this page empty.
            Some(Ok(report)) if report.issues.is_empty() && report.count > 0 && skip > 0 => {
                self.skip = (report.count - 1) / PAGE * PAGE;
            }
            Some(Ok(report)) => self.take(report),
            Some(Err(e)) => (self.report, self.problem) = (None, e.0),
            None => {}
        }
    }
    fn take(&mut self, report: Report) {
        let of = Some((self.area, self.standalone, self.skip));
        let before = self.issue().filter(|_| self.of == of).map(|i| i.at);
        self.of = of;
        self.report = Some(report);
        self.arrange();
        let row = before.and_then(|at| self.issues().iter().position(|i| i.at == at));
        if row.is_some() { self.table.choose(row) } else { self.table.choose_first() }
    }
    fn issues(&self) -> &[Issue] {
        self.report.as_ref().map_or(&[], |r| &r.issues)
    }
    fn issue(&self) -> Option<&Issue> {
        self.issues().get(self.table.chosen()?)
    }
    fn arrange(&mut self) {
        let Some(report) = &self.report else { return };
        let name = |i: usize| pretty_name(report.issues[i].id.base()).to_lowercase();
        let at = |i: usize| report.issues[i].at;
        self.table.arrange(0..report.issues.len(), |a, b, column| match column {
            0 => name(a).cmp(&name(b)),
            1 => (at(a).x, at(a).y, at(a).z).cmp(&(at(b).x, at(b).y, at(b).z)),
            2 => report.issues[a].reason.cmp(&report.issues[b].reason),
            _ => Ordering::Equal,
        });
    }
    /// Mark the chosen block, and what it misses, and bring it into sight.
    fn look(&mut self, ui: &Ui, ed: &mut Editor) {
        let issue = self.issue().cloned();
        if self.shown == issue {
            return;
        }
        self.shown = issue;
        ed.marks.remove("checks");
        let Some(issue) = &self.shown else { return };
        let mut marks = vec![mark(Area::at(issue.at), GOLD, 0.2)];
        marks.extend(issue.excluded.map(|p| mark(Area::at(p), CORAL, 0.2)));
        ed.marks.insert("checks", marks);
        ed.tools.planes = uncovered(self.planes, issue);
        if let Some(model) = &self.model {
            model.frame(ui, ed, Area::at(issue.at), 9.0);
        }
    }
    /// Give the view back as it was.
    fn leave(&mut self, ed: &mut Editor) {
        ed.marks.remove("checks");
        if let Some(before) = self.before.take() {
            before.restore(ed);
        }
    }
    /// Close, choose an area and bring it into sight.
    fn go(&mut self, ed: &mut Editor, area: Area) {
        self.leave(ed);
        if let Some(issue) = self.issue() {
            ed.tools.planes = uncovered(ed.tools.planes, issue);
        }
        ed.with(|tools, cx| tools.select(cx.world, Some(area)));
        ed.tools.fit(&ed.world, false);
    }
}
/// The clip plane, raised to a block that it would hide.
fn uncovered(mut planes: Planes, issue: &Issue) -> Planes {
    if planes.cut && planes.origin.y < issue.at.y {
        planes.origin.y = issue.at.y;
    }
    planes
}
impl Dialog for Checks {
    fn id(&self) -> &'static str {
        if self.exports() { "exportChecksDialog" } else { "checksDialog" }
    }
    fn title(&self) -> String {
        if self.exports() { "Review export".into() } else { "Build checks".into() }
    }
    fn size(&self) -> Vec2 {
        vec2(860.0, 560.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.leave(ed);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        ui.horizontal(|ui| {
            if let Some(scopes) = &mut self.scopes {
                scopes.show(ui, ed, "checksScope", 210.0);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    let hint = "Treat blocks outside this area as air, as in a standalone export.";
                    if check_with(ui, &mut self.standalone, "Standalone", hint).clicked() {
                        self.skip = 0;
                    }
                });
            } else {
                let (_, rect) = ui.allocate_space(vec2(ui.available_width() * 0.6, HEIGHT));
                let heading = export_heading(self.area);
                let at = rect.left_center();
                line(ui, at, Align2::LEFT_CENTER, &heading, font(13.0, 600), theme::BRIGHT, rect.width());
                ui.interact(rect, ui.scope_id().with("region"), Sense::hover()).named(&heading);
            }
            // The answer to a changed choice, before anything is drawn.
            self.check(ed);
            let summary = match &self.report {
                _ if self.checking.slow(ui) => "Checking…".into(),
                Some(report) => report.summary(),
                None => String::new(),
            };
            total(ui, "checksSummary", &summary);
        });

        let flagged = self.report.as_ref().map_or(0, |r| r.count);
        let words = match &self.report {
            Some(report) => report.note(self.issue(), self.standalone, self.exports()),
            None => self.problem.clone(),
        };
        let note = Quiet::new(ui, &words, 3);
        let shape = View {
            size: vec2(ui.available_width(), ui.available_height() - note.height - 8.0 - FEET),
            opens: true,
            empty: self.report.as_ref().map_or("", |r| r.empty_text()),
            ..View::default()
        };
        let issues = self.report.as_ref().map_or(&[][..], |r| &r.issues);
        let mut seen: Vec<Id> = Vec::new();
        let pictures = &self.pictures;
        let did = self.table.show(ui, shape, |cell| {
            let issue = &issues[cell.row];
            match cell.column {
                0 => {
                    seen.push(issue.id);
                    pictures.paint(cell.ui, issue.id, cell.picture(PICTURE));
                    cell.write(&pretty_name(issue.id.base()), issue.id.name(), PICTURE + 4.0);
                }
                1 => cell.text(&coords(issue.at, ", ")),
                _ => cell.text(&issue.reason),
            }
        });
        let side = (PICTURE * ui.ctx().pixels_per_point()).round() as u32;
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, seen, &[]);
        if did == Did::Sort {
            self.arrange();
        }
        self.look(ui, ed);
        note.show(ui, "checksNote");

        let issue = self.issue().cloned();
        let selected = ed.world.selection == Some(self.area);
        let missing = issue.as_ref().and_then(|i| i.excluded).filter(|_| selected);
        let mut feet = Feet::new(ui);
        let go = Button {
            text: "Go to block",
            name: "jumpToIssue",
            icon: Some((Icon::Focus, 16.0)),
            enabled: issue.is_some(),
            ..Button::default()
        };
        if (feet.left(ui, go) || did == Did::Open)
            && let Some(issue) = &issue
        {
            self.go(ed, Area::at(issue.at));
            return false;
        }
        if let Some(p) = missing {
            let extend = Button {
                text: "Extend selection",
                name: "extendCheckedSelection",
                tip: "Close this review and extend the selection to include the missing neighbor.",
                ..Button::default()
            };
            if feet.left(ui, extend) {
                let mut area = self.area;
                area.add(p);
                self.go(ed, area);
                ed.toast("Selection extended. Review the new area before export.");
                return false;
            }
        }
        let page = self.report.clone();
        if let Some(text) = page.as_ref().and_then(Report::leaves_label) {
            let keep = Button {
                text: &text,
                name: "persistLeaves",
                tip: "Set persistent=true on all leaves flagged on this page. You can undo this edit.",
                ..Button::default()
            };
            if feet.left(ui, keep)
                && let Some(report) = page.clone()
            {
                ed.apply("Make leaves persistent", move |w| report.keep_leaves(w));
            }
        }
        if let Some(report) = page.filter(Report::paged) {
            let turns =
                [("Previous", "previousIssues", report.previous()), ("Next", "nextIssues", report.next())];
            for (text, name, to) in turns {
                let turn = Button { text, name, enabled: to.is_some(), ..Button::default() };
                if feet.left(ui, turn)
                    && let Some(skip) = to
                {
                    self.skip = skip;
                }
            }
        }
        if !self.exports() {
            return !feet.right(ui, Button { text: "Close", ..Button::default() });
        }
        // Enter goes to a block as long as one is flagged.
        let (text, kind) =
            if flagged == 0 { ("Export", Kind::Primary) } else { ("Export anyway", Kind::Boxed) };
        let enabled = !self.checking.running();
        if feet.right(ui, Button { text, kind, enabled, name: "exportAnyway", ..Button::default() }) {
            self.leave(ed);
            if let Some(then) = self.then.take() {
                then(ed);
            }
            return false;
        }
        !feet.right(ui, Button { text: "Cancel", ..Button::default() })
    }
}
