//! Replace a material by a random mix of the hotbar.

use crate::gui::blocks::picker::{Entry, Picker};
use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::{Number, caption, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line, tip};
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2};
use std::hash::{BuildHasher, RandomState};
use strata_core::mix::{Mix, Outcome, apply_mix, mix_sources, paired, preview_mix};
use strata_core::{Area, Id, Result, block};
use strata_core::{amount, number};

const SEEDS: i32 = 99_999_999;

struct Materials {
    area: Area,
    mix: Mix,
    source: Picker,
    sources: Vec<Id>,
    work: Task<Outcome>,
    /// What the preview is about, and what came out.
    asked: Option<Mix>,
    outcome: Result<Outcome>,
    pictures: Pictures,
}
pub fn open(ed: &mut Editor) {
    let Some(area) = ed.world.selection else { return ed.toast("Select a region first  ·  V") };
    let w = ed.world.snapshot();
    ed.later(
        move || Ok(mix_sources(&w, area)),
        move |ed, names| {
            let names = names.unwrap_or_default();
            if names.is_empty() {
                return ed.toast("No blocks in this selection");
            }
            let mut mix = Mix { items: ed.tools.hotbar, seed: 1, ..Mix::default() };
            let slot = ed.tools.slot;
            mix.weights[slot] = i32::from(!paired(mix.items[slot]));
            let sources: Vec<_> = std::iter::once(Id::AIR).chain(names.into_iter().map(block)).collect();
            let entry = |id: &Id| {
                let text = if id.is_air() { "All occupied blocks" } else { id.name() };
                Entry { text: text.into(), icon: *id }
            };
            let source = Picker::new(sources.iter().map(entry).collect());
            ed.show_dialog(Materials {
                area,
                mix,
                source,
                sources,
                work: Task::default(),
                asked: None,
                outcome: Ok(Outcome::default()),
                pictures: Pictures::default(),
            });
        },
    );
}
impl Materials {
    /// Count what this mix would do, on another thread. The last numbers stay until then.
    fn preview(&mut self, ed: &Editor) {
        if let Some(outcome) = self.work.poll() {
            self.outcome = outcome;
        }
        if self.asked != Some(self.mix) && !self.work.running() {
            self.asked = Some(self.mix);
            let (w, area, mix) = (ed.world.snapshot(), self.area, self.mix);
            self.work = ed.task(move || preview_mix(&w, area, &mix));
        }
    }
    fn slot(&mut self, ui: &mut Ui, row: Rect, slot: usize) {
        let id = self.mix.items[slot];
        let y = row.center().y;
        let at = |x: f32| egui::pos2(row.min.x + x, y);
        let text = font(13.0, 400);
        line(ui, at(0.0), Align2::LEFT_CENTER, &(slot + 1).to_string(), text.clone(), theme::TEXT, 20.0);
        self.pictures.paint(ui, id, at(36.0));
        let room = row.width() - 62.0 - 190.0;
        let name = line(ui, at(62.0), Align2::LEFT_CENTER, &id.title(), text.clone(), theme::TEXT, room);
        tip(ui.interact(name, ui.scope_id().with(("mix", slot)), Sense::hover()), id.name());

        let usable = !paired(id);
        let place = Rect::from_center_size(egui::pos2(row.max.x - 131.0, y), vec2(76.0, HEIGHT));
        let field_name = format!("mixWeight{}", slot + 1);
        let weight = &mut self.mix.weights[slot];
        if usable {
            let number =
                Number { live: true, centered: true, zero: "Off", ..Number::whole(&field_name, 0..=999) };
            number.show_in(ui, weight, Some(place));
        } else {
            *weight = 0;
            let edge = Stroke::new(1.0, theme::CONTROL_LINE);
            ui.painter().rect(place, 6.0, theme::CONTROL_OFF, edge, StrokeKind::Inside);
            line(ui, place.center(), Align2::CENTER_CENTER, "Paired", text.clone(), theme::DISABLED, 70.0);
            let off = ui.new_child(UiBuilder::new().max_rect(place).disabled().id_salt(&field_name));
            let r = off.interact(place, off.scope_id().with("paired"), Sense::hover());
            tip(r, "Material mix cannot place paired blocks.").named(&field_name);
        }
        if let Ok(outcome) = &self.outcome {
            let count = if self.mix.weights[slot] > 0 { number(outcome.counts[slot]) } else { "—".into() };
            line(ui, row.right_center(), Align2::RIGHT_CENTER, &count, text, theme::TEXT, 88.0);
        }
    }
}
impl Dialog for Materials {
    fn id(&self) -> &'static str {
        "mixDialog"
    }
    fn title(&self) -> String {
        "Material mix".into()
    }
    fn size(&self) -> Vec2 {
        vec2(540.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        ui.horizontal(|ui| {
            caption(ui, "Source", 46.0);
            let shuffle = Button { text: "Shuffle", kind: Kind::Boxed, ..Button::default() };
            let last = (shuffle.width(ui) + 20.0).ceil();
            let width = ui.available_width() - 34.0 - 100.0 - last - 3.0 * ui.spacing().item_spacing.x;
            self.source.show(ed, ui, "mixSource", width);
            caption(ui, "Seed", 34.0);
            let mut seed = self.mix.seed as i32;
            Number { width: 100.0, live: true, ..Number::whole("mixSeed", 0..=SEEDS) }.show(ui, &mut seed);
            if shuffle.wide(ui, last).clicked() {
                // The standard library seeds its hash maps by chance.
                seed = (RandomState::new().hash_one(0) % (SEEDS as u64 + 1)) as i32;
            }
            self.mix.seed = seed as u32;
        });
        if let Some(i) = self.source.chosen() {
            self.mix.source = self.sources[i];
        }
        let side = (28.0 * ui.ctx().pixels_per_point()).round() as u32;
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, self.mix.items, &[]);
        let width = ui.available_width();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let (_, head) = ui.allocate_space(vec2(width, 22.0));
            let small = || font(13.0, 550);
            line(ui, head.left_center(), Align2::LEFT_CENTER, "Hotbar", small(), theme::TEXT, 100.0);
            let middle = egui::pos2(head.max.x - 131.0, head.center().y);
            line(ui, middle, Align2::CENTER_CENTER, "Weight", small(), theme::TEXT, 76.0);
            line(ui, head.right_center(), Align2::RIGHT_CENTER, "Blocks", small(), theme::TEXT, 78.0);
            for slot in 0..9 {
                let (_, row) = ui.allocate_space(vec2(width, 32.0));
                self.slot(ui, row, slot);
            }
        });
        tiny(
            ui,
            "Weights of 3 and 1 give about 75% and 25%. A seed repeats the pattern at the same coordinates. \
             Mix preserves compatible states and skips air, block entities and paired blocks. Doors, beds, \
             tall plants and double chests cannot be targets.",
        );
        self.preview(ed);

        let known = self.source.chosen().is_some();
        let (text, color, changed) = match &self.outcome {
            _ if !known => ("Choose a block from the list.".to_owned(), theme::MUTED, 0),
            Ok(o) => {
                let mut text = format!("{} in selection", amount(o.changed, "change"));
                if o.protected > 0 {
                    text += &format!("  ·  {} protected", number(o.protected));
                }
                (text, theme::TEXT, o.changed)
            }
            Err(e) => (e.0.clone(), theme::PROBLEM, 0),
        };
        // The first numbers may still be on their way. Applying them does no harm.
        let waiting = known && (self.work.running() || self.asked != Some(self.mix));
        let top = ui.cursor().min.y;
        let footer = Footer { primary: "Apply mix", enabled: changed > 0 || waiting, ..Footer::default() };
        let pressed = footer.show(ui);
        let row = Rect::from_min_max(egui::pos2(ui.min_rect().min.x, top + 6.0), ui.min_rect().max);
        let place = row.with_max_x(row.max.x - 210.0);
        let mut words = ui.new_child(UiBuilder::new().max_rect(place).id_salt("summary"));
        words.set_clip_rect(place);
        let label = egui::Label::new(egui::RichText::new(text).color(color)).wrap();
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        words.with_layout(layout, |ui| ui.add(label)).inner.named("mixSummary");
        match pressed {
            Pressed::Primary => {
                let (area, mix) = (self.area, self.mix);
                ed.apply("Material mix", |w| apply_mix(w, area, &mix).map(drop));
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
}
