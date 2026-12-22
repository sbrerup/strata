//! "Resize architecture": repeat or stretch the middle of a wall, a building or a roof. The
//! proposal stands in a view of its own, where the end can be dragged and the middle marked.

mod stage;

use self::stage::Stage;
use super::modeling::live::{Effect, Live, whole};
use super::site::list::says;
use crate::gui::controls::{Number, caption, check_with, combo, note, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use crate::gui::widgets::Name;
use egui::{Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use std::collections::BTreeMap;
use strata_build::resize::{self, LABEL, LONGEST, Mode, Resize, Resized};
use strata_core::site::validate_site;
use strata_core::{Area, Error, Result, World};
use strata_plan::checks::check_project;
use strata_plan::materials::{Materials, count_states};

const SIDE: f32 = 285.0;
const CAPTION: f32 = 92.0;
/// Of a line of the text below the fields, which has up to five.
const LINE: f32 = 17.0;

struct Architecture {
    spec: Resize,
    /// Only a section of a linked part is selected, which can grow to both sides.
    section: bool,
    live: Live<Resize, Proposal>,
    stage: Stage,
}
struct Proposal {
    spec: Resize,
    resized: Resized,
    info: String,
    /// What happens to links, and then the blocks to add and to remove.
    items: String,
}
impl Effect for Proposal {
    fn consent(&self) -> Option<&str> {
        None
    }
    fn any(&self) -> bool {
        self.spec.changes()
    }
}
pub fn open(ed: &mut Editor) {
    let Some(area) = ed.world.selection else {
        return ed.toast("Select a wall, building or roof first");
    };
    ed.show_dialog(Architecture {
        spec: resize::opening(&ed.world, area),
        section: resize::is_linked_section(&ed.world, area),
        live: Live::default(),
        stage: Stage::default(),
    });
}
/// Runs on another thread.
fn propose(w: &World, spec: Resize) -> Result<Proposal> {
    let site = |w: &World| validate_site(w).map_err(|refusal| Error(refusal.message));
    let resized = resize::resize(w, &spec, &site)?;
    let mut findings = 0;
    for area in resized.checked() {
        findings += check_project(&resized.world, area, false, 0)?.count;
    }
    let counted = resized.counted(&spec);
    let inventory = |w: &World| {
        let mut states = BTreeMap::new();
        for (id, n) in counted.iter().flat_map(|area| count_states(w, *area)) {
            *states.entry(id).or_insert(0) += n;
        }
        Materials::of_states(states).inventory
    };
    let mut change = inventory(&resized.world);
    for (item, n) in inventory(w) {
        *change.entry(item).or_insert(0) -= n;
    }
    let blocks = change.iter().filter(|(_, n)| **n != 0).map(|(item, n)| {
        let name = item.rsplit(':').next().unwrap_or(item);
        format!("{n:+}   {name}")
    });
    let items: Vec<_> = resized.links.iter().cloned().chain(blocks).collect();
    Ok(Proposal { info: resized.summary(w, &spec, findings), items: items.join("\n"), resized, spec })
}
impl Architecture {
    fn form(&mut self, ui: &mut Ui, ed: &Editor) {
        let spec = &mut self.spec;
        let wide = SIDE - CAPTION - 8.0;
        let roof = spec.mode == Mode::Roof;
        let row = |ui: &mut Ui, title: &str, enabled: bool, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                caption(ui, title, CAPTION);
                ui.add_enabled_ui(enabled, |ui| add(ui));
            });
        };
        let (mut axis, mut mode) = (spec.axis, spec.mode as usize);
        row(ui, "Axis", !roof, &mut |ui| {
            let axes = ["X  ·  Width", "Y  ·  Height", "Z  ·  Depth"];
            combo(ui, "resizeAxis", &mut axis, &axes, wide);
        });
        row(ui, "Method", true, &mut |ui| {
            combo(ui, "resizeMode", &mut mode, &Mode::ALL.map(Mode::label), wide);
        });
        if axis != spec.axis {
            spec.choose_axis(&ed.world, axis);
        } else if mode != spec.mode as usize {
            spec.choose_mode(&ed.world, Mode::ALL[mode]);
        }
        let repeats = spec.mode == Mode::Repeat;
        for (title, name, least, value, enabled) in [
            ("Keep first", "fixedStart", 0, &mut spec.start, !roof),
            ("Keep last", "fixedEnd", 0, &mut spec.end, !roof),
            ("Bay width", "bayWidth", 1, &mut spec.bay, repeats),
            ("New length", "spanLength", 1, &mut spec.length, true),
        ] {
            row(ui, title, enabled, &mut |ui| {
                let field = Number { width: wide, ..Number::whole(name, least..=LONGEST) };
                whole(ui, field, value, None);
            });
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        if self.section {
            ui.add_enabled_ui(!spec.detach && spec.axis != 1, |ui| {
                let label = "Center linked section on resize";
                check_with(ui, &mut spec.center_linked, label, "").named("centerLinked");
            });
        }
        check_with(ui, &mut spec.detach, "Detach affected copy links", "").named("detachCopies");
        tiny(
            ui,
            "Shift-drag across the model to mark the editable span. Gold ends stay fixed. Drag the green handle \
             to resize. Orbit to adjust the view.",
        );
    }
    fn outcome(&self, ui: &mut Ui) {
        let shown = self.live.shown.as_ref();
        let (_, place) = ui.allocate_space(vec2(SIDE, 5.0 * LINE));
        let (info, color) = match (self.live.problem.as_str(), shown) {
            ("", shown) => (shown.map_or("", |p| p.info.as_str()), theme::TEXT),
            (problem, _) => (problem, theme::PROBLEM),
        };
        let mut words = ui.new_child(UiBuilder::new().max_rect(place).id_salt("info"));
        let area = egui::ScrollArea::vertical().max_height(place.height()).auto_shrink(false);
        area.show(&mut words, |ui| says(note(ui, info, color), "dimensionInfo", info));

        let (_, list) = ui.allocate_space(vec2(SIDE, ui.available_height()));
        ui.painter().rect_filled(list, 6.0, theme::FIELD);
        let items = shown.filter(|_| self.live.problem.is_empty()).map_or("", |p| p.items.as_str());
        let mut inside =
            ui.new_child(UiBuilder::new().max_rect(list.shrink2(vec2(10.0, 7.0))).id_salt("items"));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut inside, |ui| {
            says(note(ui, items, theme::MUTED), "dimensionItems", items);
        });
    }
}
impl Dialog for Architecture {
    fn id(&self) -> &'static str {
        "dimensionDialog"
    }
    fn title(&self) -> String {
        LABEL.into()
    }
    fn size(&self) -> Vec2 {
        vec2(948.0, 640.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if self.live.applied.yet() {
            return false;
        }
        let page = ui.available_rect_before_wrap();
        let left = Rect::from_min_max(page.min, pos2(page.max.x - SIDE - 16.0, page.max.y));
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("picture"), |ui| {
            self.stage.show(ui, ed, &mut self.spec, self.live.shown.as_ref());
        });
        let right = Rect::from_min_max(pos2(page.max.x - SIDE, page.min.y), page.max);
        let mut pressed = Pressed::None;
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("form"), |ui| {
            self.form(ui, ed);
            let room = Rect::from_min_max(ui.cursor().min, pos2(right.max.x, right.max.y - 46.0));
            ui.scope_builder(UiBuilder::new().max_rect(room).id_salt("outcome"), |ui| self.outcome(ui));
            pressed = Footer { primary: "Apply", enabled: self.live.allowed(), ..Footer::default() }.show(ui);
        });
        ui.advance_cursor_after_rect(page);

        if self.live.follow(ed, &self.spec, |w, _, spec| propose(w, spec)) && self.live.problem.is_empty() {
            self.stage.take(ed, self.live.shown.as_ref());
            // The picture was drawn before the fields.
            ui.ctx().request_repaint();
        }
        if self.live.pressed(pressed == Pressed::Primary)
            && let Some(shown) = &self.live.shown
        {
            let (resized, from): (_, Area) = (shown.resized.clone(), self.spec.area);
            self.live.applied.apply(ed, LABEL, true, |w| resized.adopt(w, from));
        }
        pressed != Pressed::Cancel && !self.live.applied.yet()
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.second = None;
    }
}
