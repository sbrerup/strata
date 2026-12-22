//! "Routes and interior": whether a person can walk from one place to another, and the way in
//! the model.

use crate::gui::controls::{Number, caption, check, muted, note};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use crate::gui::widgets::{Button, Kind};
use egui::{Context, Key, Modifiers, Ui};
use glam::DVec3;
use strata_core::{Area, LIMIT, Pos};
use strata_edit::{Color, MINT, Mark, Outline};
use strata_picture::light::light_check;
use strata_plan::routes::{WalkOptions, WalkRoute, trace_project};

use super::super::site::list::says;
use super::super::site::model::mark;

pub struct Route {
    area: Area,
    ends: [[i32; 3]; 2],
    doors: bool,
    ladders: bool,
    /// The project that was walked through.
    revision: i64,
    task: Task<(WalkRoute, String)>,
    found: Option<WalkRoute>,
    summary: String,
}
impl Route {
    pub fn new(area: Area) -> Self {
        let (lo, hi) = (area.lo, area.hi);
        Self {
            area,
            ends: [[lo.x, lo.y + 1, lo.z], [hi.x, lo.y + 1, hi.z]],
            doors: true,
            ladders: true,
            revision: 0,
            task: Task::default(),
            found: None,
            summary: String::new(),
        }
    }
    fn forget(&mut self) {
        (self.task, self.found, self.summary) = Default::default();
    }
    fn analyze(&mut self, ed: &Editor) {
        self.forget();
        self.revision = ed.world.revision;
        let (w, look, area) = (ed.world.snapshot(), ed.assets.look(), self.area);
        let [start, end] = self.ends.map(Pos::from_array);
        let options = WalkOptions { open_doors: self.doors, ladders: self.ladders };
        self.task = ed.task(move || {
            let route = trace_project(&w, area, start, end, options)?;
            let light = match light_check(&look, &w, area, 8) {
                Ok(light) => format!(
                    "{} of {} sampled floors have estimated block light below 8. Skylight excluded.",
                    light.below, light.checked
                ),
                Err(e) => e.0,
            };
            let summary = format!("{}\n{light}", route.summary());
            Ok((route, summary))
        });
    }
    /// False once the route is shown in the model, which the dialog would cover.
    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        match self.task.poll() {
            Some(Ok((route, summary))) => (self.found, self.summary) = (Some(route), summary),
            Some(Err(e)) => self.summary = e.0,
            None => {}
        }
        if self.found.is_some() && self.revision != ed.world.revision {
            self.forget();
        }
        muted(
            ui,
            "Enter feet coordinates. Trace the proposal and survey within this footprint. Straight stairs must \
             face uphill. Verify partial blocks, jumps, doors, water and moving parts in Minecraft. Amber marks \
             partial blocks. Red marks stops.",
        );
        ui.add_space(4.0);
        let before = (self.ends, self.doors, self.ladders);
        for (end, title) in self.ends.iter_mut().zip(["Start", "End"]) {
            ui.horizontal(|ui| {
                caption(ui, title, 56.0);
                let width = (ui.available_width() - 16.0) / 3.0;
                for (value, axis) in end.iter_mut().zip(["X", "Y", "Z"]) {
                    let (name, before) = (format!("{title}{axis}"), format!("{axis} "));
                    let n = Number { before: &before, width, ..Number::whole(&name, -LIMIT..=LIMIT) };
                    n.show(ui, value);
                }
            });
        }
        let mut stays = true;
        ui.horizontal(|ui| {
            check(ui, &mut self.doors, "Allow opening wooden doors");
            ui.add_space(12.0);
            check(ui, &mut self.ladders, "Allow ladders");
            ui.add_space(12.0);
            if (self.ends, self.doors, self.ladders) != before {
                self.forget();
            }
            let trace =
                Button { text: "Analyze", name: "analyzeRoute", kind: Kind::Boxed, ..Button::default() };
            if trace.wide(ui, 104.0).clicked() {
                self.analyze(ed);
            }
            let route = self.found.as_ref().filter(|r| r.frame().is_some());
            let show = Button {
                text: "Show in model",
                name: "showRoute",
                kind: Kind::Boxed,
                enabled: route.is_some(),
                ..Button::default()
            };
            if let (true, Some(route)) = (show.wide(ui, 128.0).clicked(), route) {
                show_route(ed, ui.ctx(), route);
                stays = false;
            }
        });
        ui.add_space(6.0);
        if self.task.running() {
            muted(ui, "Looking for a way…");
            return stays;
        }
        // Where it stops comes first, then facts about the area.
        let (way, facts) = self.summary.split_once('\n').unwrap_or((&self.summary, ""));
        let reached = self.found.as_ref().is_some_and(WalkRoute::found);
        let way = note(ui, way, if reached { theme::TEXT } else { theme::PROBLEM });
        says(way, "routeSummary", &self.summary);
        note(ui, facts.trim_start(), theme::TEXT);
        stays
    }
}

const SHADE: Color = [0x16, 0x2a, 0x2e, 255];
const PARTIAL: Color = [0xf5, 0xb4, 0x55, 255];
const STOP: Color = [0xff, 0x68, 0x69, 255];
const FILL: f32 = 32.0 / 255.0;
const NAME: &str = "route";

/// The way through the model: a line along the floor, both ends, blocks to look at and where
/// it stops.
pub fn marks(route: &WalkRoute) -> Vec<Mark> {
    let line = |a: Pos, b: Pos, off: f64, color| {
        // Beside a climb, above and below everything else.
        let off = if a.y == b.y { DVec3::Y * off } else { DVec3::new(off, 0.0, -off) };
        let feet = |p: Pos| p.as_dvec3() + DVec3::new(0.5, 0.12, 0.5) + off;
        Mark { outline: Outline::Line(feet(a), feet(b)), color, fill: 0.0, opacity: 1.0 }
    };
    // Straight stretches are one line, so a long way stays cheap to draw.
    let mut legs: Vec<(Pos, Pos)> = Vec::new();
    for step in route.path.windows(2) {
        match legs.last_mut() {
            Some((from, to)) if straight(*from, *to, step[1]) => *to = step[1],
            _ => legs.push((step[0], step[1])),
        }
    }
    let mut out = Vec::new();
    // Dark beside light, so the line shows on every floor.
    for (off, color) in [(-0.035, SHADE), (0.035, SHADE), (0.0, MINT)] {
        out.extend(legs.iter().map(|(a, b)| line(*a, *b, off, color)));
    }
    let ends = route.path.first().into_iter().chain(route.path.last());
    out.extend(ends.map(|p| mark(Area::at(*p), MINT, FILL)));
    out.extend(route.uncertain.iter().map(|p| mark(Area::at(*p), PARTIAL, FILL)));
    out.extend(route.obstacle.map(|p| mark(Area::at(p), STOP, FILL)));
    out
}
fn straight(a: Pos, b: Pos, c: Pos) -> bool {
    let (u, v) = ((b - a).as_i64vec3(), (c - b).as_i64vec3());
    u.cross(v) == glam::I64Vec3::ZERO && u.dot(v) > 0
}
/// Show a route in the view, until the project changes or Esc is pressed.
pub fn show_route(ed: &mut Editor, ctx: &Context, route: &WalkRoute) {
    let Some(frame) = route.frame() else { return };
    if ed.tools.planes.hides(frame.hi) {
        ed.tools.planes.cut = false;
    }
    ed.tools.camera.fit(frame, None, &ed.tools.planes, false);
    let marks = marks(route);
    let (mine, ctx) = (marks.as_ptr(), ctx.clone());
    let (project, revision) = (ed.projects, ed.world.revision);
    ed.marks.insert(NAME, marks);
    ed.jobs.push(Box::new(move |ed| {
        // Another route may have taken its place.
        if ed.marks.get(NAME).map(Vec::as_ptr) != Some(mine) {
            return true;
        }
        let free = !ed.dialogs.any() && !ed.popup_was_open && !ed.tools.busy() && !ctx.text_edit_focused();
        let done = (ed.projects, ed.world.revision) != (project, revision)
            || (free && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)));
        if done {
            ed.marks.remove(NAME);
        }
        done
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_straight_way_is_one_line() {
        let path = (0..6).map(|x| Pos::new(x, 1, 0)).chain([Pos::new(5, 1, 1), Pos::new(5, 2, 2)]).collect();
        let route = WalkRoute { path, obstacle: Some(Pos::new(5, 2, 3)), ..WalkRoute::default() };
        let drawn = marks(&route);
        let lines = drawn.iter().filter(|m| matches!(m.outline, Outline::Line(..))).count();
        assert_eq!((lines, drawn.len()), (3 * 3, 3 * 3 + 3));
    }
}
