//! Repeat the selection around a pivot, with the result in the view all the while.

use super::part::cross;
use super::updates::beside;
use crate::gui::controls::{self, Number};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::ghost;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::line;
use egui::{Align2, Ui, UiBuilder, Vec2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};
use strata_assets::Look;
use strata_core::{Area, Id, LIMIT, Pos, World, section};
use strata_edit::radial::{Options, Pivot, Plan, plan};
use strata_edit::{GOLD, Mark, Outline, SKY};
use strata_render::{Loose, LooseVertex, Mode};

const NEW: &str = "radial";
const OCCUPIED: &str = "radial occupied";
/// More blocks than this are only outlined.
const MOST_SHOWN: usize = 200_000;
/// A plan that takes longer than this is announced.
const SOON: Duration = Duration::from_millis(200);
/// The axis that each plane turns around.
const PLANES: [(&str, usize); 3] = [("XZ   ·   Top", 1), ("XY   ·   Front", 2), ("YZ   ·   Right", 0)];
const PRESETS: [(&str, Pivot); 3] = [
    ("Beside selection", Pivot::BesideSelection),
    ("Selection center", Pivot::SelectionCenter),
    ("Origin", Pivot::Origin),
];

/// What a plan was made for.
type Key = (Options, i64);
struct Shown {
    key: Key,
    plan: Result<Plan, String>,
    anchor: Pos,
    placed: Arc<Vec<LooseVertex>>,
    /// Copies of blocks where others stand.
    occupied: Arc<Vec<LooseVertex>>,
}
fn work_out(w: &World, look: &Look, key: Key) -> Shown {
    let options = key.0;
    let anchor = section(options.source.lo) * 16;
    let plan = plan(w, &options).map_err(|e| e.to_string());
    let (mut placed, mut occupied) = (Arc::default(), Arc::default());
    if let Ok(plan) = &plan
        && plan.writes.len() <= MOST_SHOWN
    {
        let vertices = |cells: Vec<(Pos, Id)>| Arc::new(ghost::vertices(look, ghost::cells(cells, anchor)));
        let (free, taken) = plan.writes.iter().partition(|(p, _)| w.get(*p).is_air());
        (placed, occupied) = (vertices(free), vertices(taken));
    }
    Shown { key, plan, anchor, placed, occupied }
}
/// Where the copies stand.
fn arms(o: &Options) -> Vec<Area> {
    let (a, b) = (usize::from(o.axis == 0), if o.axis == 2 { 1 } else { 2 });
    let turned = |p: Pos, turns: i32| {
        let mut d = 2 * p - o.pivot_twice;
        for _ in 0..turns {
            (d[a], d[b]) = (-d[b], d[a]);
        }
        (d + o.pivot_twice) / 2
    };
    let whole = (o.pivot_twice[a] ^ o.pivot_twice[b]) & 1 == 0;
    let turns: &[i32] = match o.total {
        2 => &[2],
        _ if whole => &[1, 2, 3],
        _ => &[],
    };
    turns.iter().map(|t| Area::new(turned(o.source.lo, *t), turned(o.source.hi, *t))).collect()
}

pub fn open(ed: &mut Editor) {
    let Some(source) = ed.world.selection else { return ed.toast("Select a region first  ·  V") };
    let mut options = Options::new(source, ed.tools.planes.axis);
    options.ceiling = ed.tools.planes.ceiling();
    ed.show_dialog(Radial {
        options,
        link: false,
        replace: false,
        task: Task::default(),
        since: Instant::now(),
        shown: None,
    });
}
struct Radial {
    options: Options,
    /// Kept while a plane is chosen that cannot link.
    link: bool,
    replace: bool,
    task: Task<Shown>,
    /// When the plan in work was started.
    since: Instant,
    /// The last plan, which may be one behind.
    shown: Option<Shown>,
}
impl Radial {
    fn key(&self, ed: &Editor) -> Key {
        (self.options, ed.world.revision)
    }
    fn plan(&self, ed: &Editor) -> Option<&Plan> {
        self.shown.as_ref().filter(|s| s.key == self.key(ed)).and_then(|s| s.plan.as_ref().ok())
    }
    /// Take a finished plan, and start the next one when something changed since.
    fn keep_up(&mut self, ed: &mut Editor) {
        if let Some(Ok(shown)) = self.task.poll() {
            self.show_in_view(ed, &shown);
            self.shown = Some(shown);
        }
        let key = self.key(ed);
        if self.task.running() || self.shown.as_ref().is_some_and(|s| s.key == key) {
            return;
        }
        let (w, look) = (ed.world.snapshot(), ed.assets.look());
        (self.since, self.replace) = (Instant::now(), false);
        self.task = ed.task(move || Ok(work_out(&w, &look, key)));
    }
    fn show_in_view(&self, ed: &mut Editor, shown: &Shown) {
        let modes = [(NEW, &shown.placed, Mode::Placing), (OCCUPIED, &shown.occupied, Mode::Removing)];
        for (name, vertices, mode) in modes {
            let (vertices, reticle) = (vertices.clone(), glam::Vec2::ZERO);
            let loose = Loose {
                anchor: shown.anchor,
                vertices,
                mode,
                opacity: 1.0,
                reticle,
                through: false,
                held: None,
            };
            ed.previews.insert(name, loose);
        }
    }
    /// The places of the copies and the pivot, at once.
    fn mark(&self, ed: &mut Editor) {
        let o = &self.options;
        let edges = |area| Mark { outline: Outline::Cells(area), color: SKY, fill: 0.0, opacity: 0.8 };
        let mut marks: Vec<_> = arms(o).into_iter().map(edges).collect();
        let mut extent = o.source;
        arms(o).into_iter().for_each(|a| extent.include(a));
        let mut pivot = o.pivot_twice.as_dvec3() / 2.0 + 0.5;
        pivot[o.axis] = o.source.center()[o.axis];
        // The axis through everything, and a small cross in the plane.
        let near = Area::at(pivot.floor().as_ivec3());
        marks.extend(cross(pivot, near, GOLD));
        let last = marks.len() - 3 + o.axis;
        marks[last] = cross(pivot, extent, GOLD)[o.axis];
        if ed.marks.get(NEW) != Some(&marks) {
            ed.marks.insert(NEW, marks);
            (ed.workers.wake)();
        }
    }
    fn result(&self, ui: &mut Ui, ed: &Editor, width: f32) {
        let (_, rect) = ui.allocate_space(vec2(width, 92.0));
        ui.painter().rect_filled(rect, 6.0, theme::HEADER);
        let inner = rect.shrink2(vec2(12.0, 10.0));
        let current = self.shown.as_ref().is_some_and(|s| s.key == self.key(ed));
        let late = !current && self.since.elapsed() >= SOON;
        if !current && !late {
            ui.ctx().request_repaint_after(SOON.saturating_sub(self.since.elapsed()));
        }
        let Some(shown) = self.shown.as_ref().filter(|_| !late) else {
            if late {
                let at = inner.left_top();
                line(
                    ui,
                    at,
                    Align2::LEFT_TOP,
                    "Working out the copies…",
                    font(13.0, 400),
                    theme::MUTED,
                    300.0,
                );
            }
            return;
        };
        let (text, color) = match &shown.plan {
            Ok(plan) => (plan.summary(), theme::TEXT),
            Err(problem) => (problem.clone(), theme::PROBLEM),
        };
        let mut job = egui::text::LayoutJob::simple(text, font(13.0, 400), color, inner.width());
        job.sections.iter_mut().for_each(|s| s.format.line_height = Some(18.0));
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(inner.min, galley, color);
    }
    fn show_checks(&mut self, ui: &mut Ui, ed: &mut Editor, width: f32) {
        let flat = self.options.axis == 1;
        let (_, rect) = ui.allocate_space(vec2(width, 22.0));
        let (left, right) = rect.split_left_right_at_fraction(0.5);
        let mut child = ui.new_child(UiBuilder::new().max_rect(left).id_salt("link"));
        child.add_enabled_ui(flat, |ui| {
            let mut link = self.link && flat;
            let hint = "The copies follow the source when you review updates in Parts.";
            let hint = if flat { hint } else { "Only copies in the XZ plane can be linked." };
            if controls::check_with(ui, &mut link, "Link wings to source", hint).clicked() && flat {
                self.link = link;
            }
        });
        let occupied = |p: &Plan| p.collisions > 0;
        if !self.shown.as_ref().is_some_and(|s| s.plan.as_ref().is_ok_and(occupied)) {
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(right).id_salt("occupied"));
        if controls::check(&mut child, &mut self.replace, "Replace occupied blocks")
            && let Some(loose) = ed.previews.get_mut(OCCUPIED)
        {
            loose.mode = if self.replace { Mode::Placing } else { Mode::Removing };
            (ed.workers.wake)();
        }
    }
}
fn labelled(ui: &mut Ui, text: &str, content: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        controls::caption(ui, text, 116.0);
        content(ui);
    });
}
impl Dialog for Radial {
    fn id(&self) -> &'static str {
        "radialDialog"
    }
    fn title(&self) -> String {
        "Radial copies".into()
    }
    fn size(&self) -> Vec2 {
        vec2(520.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    /// Beside what it shows in the view.
    fn side(&self) -> f32 {
        1.0
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove(NEW);
        ed.previews.remove(NEW);
        ed.previews.remove(OCCUPIED);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let width = ui.available_width();

        let o = &mut self.options;
        ui.spacing_mut().item_spacing.y = 10.0;
        labelled(ui, "Plane", |ui| {
            let mut plane = PLANES.iter().position(|(_, axis)| *axis == o.axis).unwrap_or(0);
            if controls::choice(ui, &mut plane, &PLANES.map(|(text, _)| (text, None))) {
                o.axis = PLANES[plane].1;
                o.set_pivot(Pivot::BesideSelection);
            }
        });
        labelled(ui, "Including original", |ui| {
            let texts = [("4 positions   ·   90° steps", None), ("2 positions   ·   180° apart", None)];
            let mut two = usize::from(o.total == 2);
            if controls::choice(ui, &mut two, &texts) {
                o.total = if two == 1 { 2 } else { 4 };
            }
        });
        labelled(ui, "Pivot", |ui| {
            let width = (ui.available_width() - 8.0) / 2.0;
            for axis in (0..3).filter(|a| *a != o.axis) {
                let mut value = f64::from(o.pivot_twice[axis]) / 2.0;
                let number = Number {
                    name: ["pivotX", "pivotY", "pivotZ"][axis],
                    before: ["X   ", "Y   ", "Z   "][axis],
                    range: -f64::from(LIMIT)..=f64::from(LIMIT),
                    step: 0.5,
                    decimals: 1,
                    width,
                    ..Number::default()
                };
                number.show_float(ui, &mut value);
                o.pivot_twice[axis] = (value * 2.0).round() as i32;
            }
        });
        labelled(ui, "", |ui| {
            let same = |pivot| {
                let mut other = *o;
                other.set_pivot(pivot);
                (0..3).all(|a| a == o.axis || other.pivot_twice[a] == o.pivot_twice[a])
            };
            // A button is down while the pivot is where it would put it.
            let mut chosen = PRESETS.iter().position(|(_, p)| same(*p)).unwrap_or(PRESETS.len());
            if controls::choice(ui, &mut chosen, &PRESETS.map(|(text, _)| (text, None))) {
                o.set_pivot(PRESETS[chosen].1);
            }
        });
        ui.add_space(2.0);
        self.result(ui, ed, width);
        self.show_checks(ui, ed, width);
        self.options.linked = self.link && self.options.axis == 1;
        self.keep_up(ed);
        self.mark(ed);

        let ready = |p: &Plan| !p.writes.is_empty() && (p.collisions == 0 || self.replace);
        let enabled = self.plan(ed).is_some_and(ready);
        let left = &[("Frame copies", true)];
        match (Footer { left, primary: "Create copies", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let replace = self.replace;
                if let Some(Ok(plan)) = self.shown.take().map(|s| s.plan) {
                    ed.apply("Radial copies", move |w| plan.stamp(w, replace));
                }
                false
            }
            Pressed::Left(_) => {
                let mut extent = self.options.source;
                arms(&self.options).into_iter().for_each(|a| extent.include(a));
                beside(ed, ui, extent);
                true
            }
            Pressed::Cancel => false,
            Pressed::None => true,
        }
    }
}
