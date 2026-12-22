//! Put the clipboard at exact coordinates, and say first what that would change.

use super::bounds::{coordinates, mark};
use crate::gui::controls::{heading, note};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use crate::gui::widgets::Name;
use egui::{Ui, Vec2, vec2};
use std::sync::Arc;
use strata_core::pattern::Stamp;
use strata_core::survey::{Survey, site_block};
use strata_core::{Area, Clip, Id, LIMIT, Pos, World, dims};
use strata_core::{amount, number};
use strata_edit::{CORAL, MINT, Tool};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Impact {
    overwrites: i64,
    excavations: i64,
    protected: i64,
}
struct PasteAt {
    clip: Arc<Clip>,
    how: Stamp,
    to: Pos,
    work: Task<Impact>,
    /// The place that the numbers are for.
    asked: Option<Pos>,
    impact: Option<Impact>,
    /// Place it as soon as the numbers for this place allow it.
    go: bool,
}
pub fn open(ed: &mut Editor) {
    let clip = ed.tools.clipboard.clone();
    if clip.is_empty() {
        return ed.toast("Copy or insert a build first");
    }
    let s = &ed.tools.settings;
    let how = Stamp { include_air: s.include_air, duplicate: true, include_parts: s.include_parts };
    let to = ed.place().clamp(Pos::splat(-LIMIT), Pos::splat(LIMIT + 1) - clip.size);
    ed.show_dialog(PasteAt { clip, how, to, work: Task::default(), asked: None, impact: None, go: false });
}
fn impact(w: &World, survey: Option<&Survey>, clip: &Clip, to: Pos, include_air: bool) -> Impact {
    let mut out = Impact::default();
    clip.visit(|p, id| {
        let at = p + to;
        if let Some(s) = survey.filter(|s| s.protects(at)) {
            out.protected += i64::from(s.terrain.get(at).resolved() != id.resolved());
        }
        let old = site_block(w, survey, at);
        out.overwrites += i64::from(!old.is_air() && old != id);
    });
    if include_air || !clip.world.intent.is_empty() {
        let mut clear = |at: Pos| {
            let p = at - to;
            if clip.world.get(p).is_air() && (include_air || clip.world.intent.clears(p)) {
                out.excavations += 1;
                out.protected += i64::from(survey.is_some_and(|s| s.protects(at)));
            }
        };
        let area = Area::sized(to, clip.size);
        w.visit(area, |at, _| clear(at));
        if let Some(s) = survey {
            s.terrain.visit(area, |at, _| {
                if w.get(at) == Id::AIR && !w.intent.clears(at) {
                    clear(at);
                }
            });
        }
    }
    out
}
impl PasteAt {
    fn work_out(&mut self, ed: &Editor) {
        if let Some(impact) = self.work.poll() {
            self.impact = impact.ok();
        }
        if self.asked != Some(self.to) && !self.work.running() {
            self.asked = Some(self.to);
            let (w, survey) = (ed.world.snapshot(), ed.tools.survey().cloned());
            let (clip, to, air) = (self.clip.clone(), self.to, self.how.include_air);
            self.work = ed.task(move || Ok(impact(&w, survey.as_deref(), &clip, to, air)));
        }
    }
    fn place(&self, ed: &mut Editor) {
        let (clip, to, how) = (self.clip.clone(), self.to, self.how);
        let change = move |w: &mut World| {
            clip.stamp(w, to, how)?;
            w.selection = Some(Area::sized(to, clip.size));
            Ok(())
        };
        ed.apply_then("Place by coordinates", change, |ed| {
            ed.choose_tool(Tool::Select);
            ed.tools.fit(&ed.world, false);
        });
    }
}
impl Dialog for PasteAt {
    fn id(&self) -> &'static str {
        "pasteAtDialog"
    }
    fn title(&self) -> String {
        "Place by coordinates".into()
    }
    fn size(&self) -> Vec2 {
        vec2(450.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let size = self.clip.size;
        heading(ui, &format!("Minimum corner    ·    {}", dims(size)));
        let range = |axis: usize| -LIMIT..=LIMIT + 1 - size[axis];
        coordinates(ui, ed.dialogs.fresh, ["pasteX", "pasteY", "pasteZ"], &mut self.to, range);
        self.work_out(ed);

        let area = Area::sized(self.to, size);
        let clipped = area.hi.y > ed.tools.planes.ceiling();
        let known = self.asked == Some(self.to) && !self.work.running();
        let protected = self.impact.is_some_and(|i| i.protected > 0);
        let blocked = clipped || (known && protected);
        let parts = if self.how.include_parts { self.clip.world.parts.len() } else { 0 };
        let Impact { overwrites, excavations, protected } = self.impact.unwrap_or_default();
        let text = if clipped {
            "Raise the clip plane to place this build.".to_owned()
        } else {
            format!(
                "{}     ·     {}     ·     {}\n{}     ·     {}     ·     {} protected",
                amount(self.clip.world.count, "block"),
                amount(parts as i64, "part"),
                amount(self.clip.world.entities.len() as i64, "object"),
                amount(overwrites, "overwrite"),
                amount(excavations, "excavation"),
                number(protected),
            )
        };
        ui.allocate_ui(vec2(ui.available_width(), 36.0), |ui| {
            ui.set_min_height(36.0);
            let color = if blocked { theme::PROBLEM } else { theme::MUTED };
            note(ui, &text, color).named("pasteImpact");
        });
        mark(ed, "pasteAt", [area], if blocked { CORAL } else { MINT });

        let footer = Footer { primary: "Place", enabled: !blocked, ..Footer::default() };
        match footer.show(ui) {
            Pressed::Primary => self.go = true,
            Pressed::Cancel => return false,
            _ => {}
        }
        // Numbers for the last place say nothing about this one.
        if self.go && known {
            self.go = false;
            if !blocked {
                self.place(ed);
                return false;
            }
        }
        true
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove("pasteAt");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::survey::{attach_survey, protect_area, survey};
    use strata_core::{block, format};

    /// The viaduct of the examples over a line of dirt.
    #[test]
    fn what_a_viaduct_would_change() {
        let file = include_bytes!("../../../../../examples/Suncrest Viaduct.strata");
        let viaduct = format::load_bytes(file).unwrap();
        let area = viaduct.selection.unwrap_or_else(|| viaduct.bounds());
        let clip = Clip::copy(&viaduct, area, true).unwrap();
        assert_eq!((clip.world.count, clip.world.parts.len()), (13344, 4));
        let mut dirt = World::default();
        dirt.begin("Site");
        let line = Area::new(Pos::new(25, 61, 6), Pos::new(35, 61, 6));
        line.cells().for_each(|p| dirt.put(p, block("minecraft:dirt")).unwrap());
        dirt.commit();
        let mut w = World::default();
        attach_survey(&mut w, &dirt, line.lo, 0).unwrap();
        let site = survey(&w).unwrap();
        let to = Pos::new(0, 61, 0);
        let look = |w: &World, site: Option<&Survey>, air| impact(w, site, &clip, to, air);
        let plain = Impact { overwrites: 2, ..Impact::default() };
        assert_eq!(look(&w, site.as_deref(), false), plain);
        // The gaps of the clipboard dig up the other nine.
        assert_eq!(look(&w, site.as_deref(), true), Impact { excavations: 9, ..plain });
        protect_area(&mut w, line, true).unwrap();
        let site = survey(&w).unwrap();
        assert_eq!(look(&w, site.as_deref(), false).protected, 2);
        assert_eq!(look(&w, site.as_deref(), true).protected, 11);
        assert_eq!(look(&World::default(), None, true), Impact::default());
    }
}
