//! Dark places on the floor, where monsters appear.

use crate::gui::controls::{Number, caption, combo, note, row_of, rows, tiny};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, Kind, Name, line, opened};
use egui::{Align2, Key, Modifiers, Ui, Vec2, vec2};
use strata_core::number;
use strata_core::{Area, DIRS, Pos, Result, coords};
use strata_edit::{CORAL, GOLD, MINT, Mark, Outline};
use strata_picture::light::{LightReport, light_check};

const IDLE: &str = "Checks air above solid floors with two blocks of headroom.";
const START: &str = "Choose Analyze to find spots below the minimum light level.";
const FOOT: &str = "Double-click a result or press Enter to locate it. Shows up to 200 darkest spots. Static \
    estimate including the site. Check skylight, partial blocks, animated sources and pack effects in \
    Minecraft.";

pub struct Lighting {
    goal: i32,
    scope: usize,
    task: Task<LightReport>,
    /// The result for the goal and area that are set now.
    report: Option<Result<LightReport>>,
    chosen: Option<usize>,
}
impl Default for Lighting {
    fn default() -> Self {
        Self { goal: 8, scope: 0, task: Task::default(), report: None, chosen: None }
    }
}
impl Lighting {
    /// Forget the result. Something it was made from changed.
    pub fn forget(&mut self) {
        (self.report, self.chosen, self.task) = (None, None, Task::default());
    }
    fn spots(&self) -> &[(u8, Pos)] {
        self.report.as_ref().and_then(|r| r.as_ref().ok()).map_or(&[], |r| &r.spots)
    }
    /// The floor of every dark cell, darkest in red.
    pub fn marks(&self) -> Vec<Mark> {
        let floor = |(i, (light, p)): (usize, &(u8, Pos))| {
            let color = if *light == 0 { CORAL } else { GOLD };
            let (lo, hi) = (p.as_dvec3() + 0.02, p.as_dvec3() + 0.98);
            let outline = Outline::Face { lo, hi, normal: DIRS[3] };
            let here = self.chosen == Some(i);
            Mark { outline, color, fill: if here { 0.8 } else { 0.35 }, opacity: 1.0 }
        };
        let mut marks: Vec<_> = self.spots().iter().enumerate().map(floor).collect();
        if let Some((_, p)) = self.chosen.and_then(|i| self.spots().get(i)) {
            let outline = Outline::Cells(Area::at(*p));
            marks.push(Mark { outline, color: MINT, fill: 0.0, opacity: 1.0 });
        }
        marks
    }
    /// The tab. Gives the cell that should be shown.
    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, areas: &[(String, Area)]) -> Option<Pos> {
        if let Some(result) = self.task.poll() {
            self.report = Some(result);
        }
        ui.horizontal(|ui| {
            caption(ui, "Minimum block light", 128.0);
            let mut changed =
                Number { width: 74.0, ..Number::whole("lightGoal", 1..=15) }.show(ui, &mut self.goal);
            ui.add_space(12.0);
            caption(ui, "Area", 34.0);
            let names: Vec<_> = areas.iter().map(|(name, _)| name.as_str()).collect();
            let enabled = !self.task.running() && !areas.is_empty();
            let analyze = Button {
                text: "Analyze",
                name: "analyzeLight",
                kind: Kind::Boxed,
                enabled,
                ..Button::default()
            };
            let room = (ui.available_width() - analyze.width(ui) - 28.0).floor();
            changed |= combo(ui, "lightScope", &mut self.scope, &names, room);
            if changed {
                self.forget();
            }
            let end = ui.available_width();
            if analyze.wide(ui, end).clicked()
                && let Some((_, area)) = areas.get(self.scope)
            {
                let (look, w) = (ed.assets.look(), ed.world.snapshot());
                let (area, goal) = (*area, self.goal as u8);
                self.forget();
                self.task = ed.task(move || light_check(&look, &w, area, goal));
            }
        });
        let (summary, empty) = match &self.report {
            _ if self.task.running() => ("Checking the light…".to_owned(), ""),
            None => (IDLE.to_owned(), START),
            Some(Err(e)) => (e.0.clone(), ""),
            Some(Ok(r)) if r.checked == 0 => (
                "No solid floors with two empty blocks above them in this area.".to_owned(),
                "Try a larger area.",
            ),
            Some(Ok(r)) => (
                format!(
                    "{} of {} floor cells below {}   ·   Lowest estimated light {}",
                    number(r.below as i64),
                    number(r.checked as i64),
                    self.goal,
                    r.minimum
                ),
                if r.spots.is_empty() { "All checked cells meet the minimum." } else { "" },
            ),
        };
        let failed = matches!(self.report, Some(Err(_)));
        ed.details.said.remember("", &summary);
        note(ui, &summary, if failed { theme::PROBLEM } else { theme::TEXT }).named("lightSummary");

        let width = ui.available_width();
        let foot = ui.painter().layout(FOOT.to_owned(), font(12.0, 400), theme::TINY, width).size().y;
        let size = Vec2::new(width, (ui.available_height() - foot - 8.0).max(60.0));
        let count = self.spots().len();
        let mut show = None;
        if !ui.ctx().text_edit_focused() && count > 0 && ed.dialogs.top() == Some(super::panel::ID) {
            let (down, up, enter) = ui.input_mut(|i| {
                let down = i.count_and_consume_key(Modifiers::NONE, Key::ArrowDown);
                let up = i.count_and_consume_key(Modifiers::NONE, Key::ArrowUp);
                (down, up, self.chosen.is_some() && i.consume_key(Modifiers::NONE, Key::Enter))
            });
            if down + up > 0 {
                let from = self.chosen.map_or(0, |i| i + down);
                self.chosen = Some(from.min(count - 1).saturating_sub(up));
            }
            if enter {
                show = self.chosen;
            }
        }
        let spots = self.spots();
        let clicked = rows(ui, "lightSpots", size, 26.0, count, self.chosen, |ui, i, rect, color| {
            let (light, p) = spots[i];
            let text = format!("Light {light}     ·     {}", coords(p, "  "));
            let at = rect.left_center() + vec2(12.0, 0.0);
            line(ui, at, Align2::LEFT_CENTER, &text, font(13.0, 400), color, rect.width() - 24.0);
        });
        if count == 0 {
            // Over the empty list, so nothing moves when results arrive.
            let bottom = ui.min_rect().bottom();
            let at = egui::pos2(ui.min_rect().center().x, bottom - size.y / 2.0);
            ui.painter().text(at, Align2::CENTER_CENTER, empty, font(13.0, 400), theme::MUTED);
        }
        if let Some(row) = clicked {
            self.chosen = Some(row_of(&row));
            if opened(&row) {
                show = self.chosen;
            }
        }
        tiny(ui, FOOT);
        show.and_then(|i| self.spots().get(i)).map(|(_, p)| *p)
    }
}
/// Select a cell and look at it from nearby.
pub fn locate(ed: &mut Editor, p: Pos) {
    ed.with(|tools, cx| tools.select(cx.world, Some(Area::at(p))));
    let tools = &mut ed.tools;
    if tools.planes.hides(p) {
        tools.planes.origin.y = p.y;
    }
    tools.camera.settle();
    tools.camera.target = p.as_dvec3() + 0.5;
    tools.camera.distance = 18.0;
}
