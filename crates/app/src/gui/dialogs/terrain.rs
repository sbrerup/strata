//! "Sculpt terrain": hills, valleys, water, layers and plants in the selected volume. The result
//! follows every setting, on the map and in the view.

use super::modeling::live::{Ahead, Effect, End, Ghosts, Live, Map, Scenery, chart, whole};
use crate::gui::controls::{Number, caption, combo, muted, tiny};
use crate::gui::dialog::{Dialog, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use crate::gui::widgets::Name;
use egui::{ColorImage, CursorIcon, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2};
use std::sync::Arc;
use strata_build::terrain::{self, Biome, Operation, Plan, Settings};
use strata_core::Area;

const FORM: f32 = 250.0;
const CAPTION: f32 = 104.0;
const LABEL: &str = "Sculpt terrain";

struct Terrain {
    area: Area,
    settings: Settings,
    live: Live<Settings, Shaped>,
    ahead: Ahead,
    map: Map,
    scenery: Scenery,
}
struct Shaped {
    plan: Arc<Plan>,
    ghosts: Ghosts,
    map: Arc<ColorImage>,
}
impl Effect for Shaped {
    fn consent(&self) -> Option<&str> {
        self.plan.needs_consent().then(|| self.plan.consent_label())
    }
    fn any(&self) -> bool {
        !self.plan.writes.is_empty()
    }
}
pub fn open(ed: &mut Editor) {
    let Some(area) = ed.world.selection else {
        return ed.toast("Select a terrain volume first, including space for hills or trees.");
    };
    ed.show_dialog(Terrain {
        area,
        settings: Settings::new(area, ed.tools.planes.origin.y),
        live: Live::default(),
        ahead: Ahead::default(),
        map: Map::default(),
        scenery: Scenery::new(ed),
    });
}
impl Terrain {
    fn form(&mut self, ui: &mut Ui) {
        let (s, area) = (&mut self.settings, self.area);
        let list = |ui: &mut Ui, title: &str, name: &str, chosen: &mut usize, items: &[&str]| {
            let line = |ui: &mut Ui| {
                caption(ui, title, CAPTION);
                combo(ui, name, chosen, items, FORM - CAPTION - 8.0)
            };
            ui.horizontal(line).inner
        };
        let mut operation = s.operation as usize;
        if list(ui, "Operation", "terrainMode", &mut operation, &Operation::ALL.map(Operation::label)) {
            s.operate(Operation::ALL[operation]);
        }
        let mut biome = s.biome as usize;
        if list(ui, "Biome", "terrainBiome", &mut biome, &Biome::ALL.map(Biome::label)) {
            s.biome = Biome::ALL[biome];
        }
        let shown = s.shown();
        let number = |ui: &mut Ui, title: &str, name: &str, value: &mut i32, lo: i32, hi: i32| {
            ui.horizontal(|ui| {
                caption(ui, title, CAPTION);
                let field = Number { width: FORM - CAPTION - 8.0, ..Number::whole(name, lo..=hi) };
                whole(ui, field, value, None);
            });
        };
        if shown.level {
            number(ui, "Level Y", "terrainLevel", &mut s.level, area.lo.y, area.hi.y);
        }
        if shown.amount {
            number(ui, "Height / depth", "terrainAmount", &mut s.amount, 1, 128);
        }
        if shown.x {
            number(ui, "Center X", "terrainX", &mut s.x, area.lo.x, area.hi.x);
        }
        if shown.z {
            number(ui, "Center Z", "terrainZ", &mut s.z, area.lo.z, area.hi.z);
        }
        if shown.width {
            number(ui, "Width %", "terrainRadius", &mut s.width, 5, 200);
        }
        if shown.east {
            let mut axis = usize::from(s.east);
            list(ui, "Water axis", "terrainAxis", &mut axis, &["North to south", "West to east"]);
            s.east = axis == 1;
        }
        if shown.soil {
            number(ui, "Subsoil depth", "terrainSoil", &mut s.soil, 0, 32);
        }
        number(ui, "Planting %", "terrainDensity", &mut s.planting, 0, 100);
        if shown.seed {
            number(ui, "Seed", "terrainSeed", &mut s.seed, 1, 99_999);
        }
    }
    /// The volume from above. Pressing or dragging on it moves the center.
    fn picture(&mut self, ui: &mut Ui, size: Vec2) {
        let picks = self.settings.picks();
        let sense = if picks { Sense::CLICK | Sense::DRAG } else { Sense::hover() };
        let (response, place) = self.map.show(ui, "terrainMap", size, sense);
        let area = self.area;
        let columns = vec2(area.size().x as f32, area.size().z as f32);
        if !picks || place.area() == 0.0 {
            return;
        }
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let pressed = response.is_pointer_button_down_on() || response.clicked();
        if let Some(at) = response.interact_pointer_pos().filter(|_| pressed) {
            let at = (at - place.min) / place.size() * columns;
            self.settings.pick(area, at.x.max(0.0) as u32, at.y.max(0.0) as u32);
        }
        // Thin lines through the center, without hiding what is there.
        let shown = self.settings.shown();
        let cell = place.size() / columns;
        let at = place.min
            + vec2(
                ((self.settings.x - area.lo.x) as f32 + 0.5) * cell.x,
                ((self.settings.z - area.lo.z) as f32 + 0.5) * cell.y,
            );
        for (color, wide) in [(theme::rgb(0x14_1a_20), 3.0), (theme::BRIGHT, 1.2)] {
            let stroke = Stroke::new(wide, color.gamma_multiply(0.8));
            let painter = ui.painter_at(place);
            if shown.x && shown.z {
                painter.circle_stroke(at, 6.0, stroke);
            } else if shown.x {
                painter.vline(at.x, place.y_range(), stroke);
            } else {
                painter.hline(place.x_range(), at.y, stroke);
            }
        }
    }
}
impl Dialog for Terrain {
    fn id(&self) -> &'static str {
        "terrainDialog"
    }
    fn title(&self) -> String {
        LABEL.into()
    }
    fn size(&self) -> Vec2 {
        vec2(720.0, 606.0 - 38.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        1.0
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if self.live.applied.yet() {
            return false;
        }
        self.scenery.open(ui, ed);
        muted(ui, &terrain::introduction(self.area));
        let end = End {
            names: ["terrainSummary", "terrainReplace"],
            lines: 2,
            left: &[],
            primary: "Apply terrain",
        };
        let page = ui.available_rect_before_wrap();
        let page = Rect::from_min_max(page.min + vec2(0.0, 5.0), page.max - vec2(0.0, end.height()));
        let left = Rect::from_min_max(page.min, pos2(page.min.x + FORM, page.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| self.form(ui));
        let right = Rect::from_min_max(pos2(left.max.x + 16.0, page.min.y), page.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(right).id_salt("map"), |ui| {
            self.picture(ui, vec2(right.width(), right.height() - 84.0));
            tiny(
                ui,
                "Top view  ·  Brighter land is higher. Red columns stay intact. Amber marks open water edges.",
            );
            muted(ui, &self.settings.description()).named("terrainHint");
        });
        ui.advance_cursor_after_rect(page);

        let (survey, area) = (ed.tools.survey().cloned(), self.area);
        let arrived = self.live.follow(ed, &self.settings, move |w, look, settings| {
            let plan = terrain::plan(w, survey.as_deref(), area, &settings)?;
            let ghosts = Ghosts::of(w, survey.as_deref(), look, &plan.writes).point(plan.first);
            Ok(Shaped { map: chart(&plan.map), plan: plan.into(), ghosts })
        });
        if let Some(shown) = self.live.shown.as_ref().filter(|_| arrived) {
            self.map.set(ui, &shown.map);
            shown.ghosts.show(ui, ed);
            self.scenery.look_at(ui, ed, self.area);
            self.ahead.start(ed, (&shown.plan, !self.live.waiting()), terrain::apply);
        }
        let summary = self.live.shown.as_ref().map(|s| s.plan.summary()).unwrap_or_default();
        let pressed = end.show(ui, &mut self.live, &summary);
        if self.live.pressed(pressed == Pressed::Primary)
            && let Some(shown) = &self.live.shown
        {
            self.live.applied.apply(ed, LABEL, false, |w| self.ahead.apply(w, &shown.plan, terrain::apply));
        }
        pressed != Pressed::Cancel && !self.live.applied.yet()
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.scenery.close(ed, false);
    }
}
