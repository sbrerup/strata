//! Exchange one block for the block in hand, in the selection or everywhere.

use super::site::list::says;
use crate::gui::blocks::picker::{Entry, Picker};
use crate::gui::controls::{caption, check, heading, note};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::float::block_icon;
use crate::gui::theme;
use egui::{Color32, Ui, Vec2, vec2};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use strata_core::amount;
use strata_core::block::replace_state;
use strata_core::objects::compatible_tile;
use strata_core::{Area, Id, Result, World};

struct Replace {
    area: Area,
    selection: bool,
    /// Every state in the area by name, and how often it is there.
    states: Vec<(Id, i64)>,
    from: Picker,
    all_states: bool,
    preserve: bool,
    effect: Effect,
    /// What the effect was worked out from.
    asked: Option<(Option<usize>, bool, bool)>,
}
#[derive(Default)]
struct Effect {
    changes: FxHashMap<Id, Id>,
    count: i64,
    results: usize,
}
pub fn open(ed: &mut Editor) {
    let selection = ed.world.selection;
    let area = selection.unwrap_or_else(|| ed.world.bounds());
    let w = ed.world.snapshot();
    ed.later(
        move || Ok(states(&w, area)),
        move |ed, states| {
            let states: Vec<_> = states.unwrap_or_default();
            if states.is_empty() {
                return ed.toast("No blocks to replace");
            }
            let entry = |(id, _): &(Id, i64)| Entry { text: id.name().into(), icon: *id };
            ed.show_dialog(Replace {
                area,
                selection: selection.is_some(),
                from: Picker::new(states.iter().map(entry).collect()),
                states,
                all_states: false,
                preserve: true,
                effect: Effect::default(),
                asked: None,
            });
        },
    );
}
fn states(w: &World, area: Area) -> Vec<(Id, i64)> {
    let mut counts: FxHashMap<Id, i64> = FxHashMap::default();
    w.visit(area, |_, id| *counts.entry(id).or_default() += 1);
    let mut states: Vec<_> = counts.into_iter().collect();
    states.sort_unstable_by_key(|(id, _)| id.name());
    states
}
/// Exchange states, and keep the data of blocks where the new one can hold it.
fn exchange(w: &mut World, area: Area, changes: &FxHashMap<Id, Id>) -> Result {
    let mut cells = Vec::new();
    w.visit(area, |p, id| cells.extend(changes.get(&id).map(|to| (p, id, *to))));
    for (p, from, to) in cells {
        let tile = compatible_tile(from, to, w.tile(p).map(|t| &**t));
        w.put_with(p, to, tile.map(Arc::new))?;
    }
    Ok(())
}
impl Replace {
    fn work_out(&mut self, to: Id) {
        let now = (self.from.chosen(), self.all_states, self.preserve);
        if self.asked.replace(now) == Some(now) {
            return;
        }
        self.effect = Effect::default();
        let Some((from, _)) = self.from.chosen().map(|i| self.states[i]) else { return };
        let mut results = FxHashSet::default();
        for (id, count) in &self.states {
            if *id != from && !(self.all_states && id.base() == from.base()) {
                continue;
            }
            let next = if self.preserve { replace_state(*id, to) } else { to };
            results.insert(next);
            if next != *id {
                self.effect.count += count;
                self.effect.changes.insert(*id, next);
            }
        }
        self.effect.results = results.len();
    }
}
impl Dialog for Replace {
    fn id(&self) -> &'static str {
        "replaceDialog"
    }
    fn title(&self) -> String {
        "Replace material".into()
    }
    fn size(&self) -> Vec2 {
        vec2(540.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        heading(ui, if self.selection { "Within selection" } else { "Across entire project" });
        let width = ui.available_width();
        let field = self.from.show(ed, ui, "replaceFrom", width);
        if ed.dialogs.fresh {
            self.from.take_keys(&field);
        }
        check(ui, &mut self.all_states, "Match all states of this block");
        let to = ed.tools.settings.selected;
        ui.horizontal(|ui| {
            let (_, place) = ui.allocate_space(vec2(32.0, 34.0));
            block_icon(ed, ui, to, place.center(), 32.0, Color32::WHITE);
            caption(ui, &format!("Replace with {}", to.title()), width - 40.0).on_hover_text(to.name());
        });
        let from = self.from.chosen().map(|i| self.states[i].0);
        let same = from.is_some_and(|from| from.base() == to.base());
        ui.add_enabled_ui(!same, |ui| {
            check(ui, &mut self.preserve, "Preserve compatible states across materials");
        });
        self.work_out(to);

        let (count, results) = (self.effect.count, self.effect.results);
        let text = if from.is_none() {
            "Choose a block from the list.".to_owned()
        } else {
            let same = if same { "\nSame material uses the exact selected state." } else { "" };
            let states = amount(results as i64, "resulting state");
            format!("{} will change  ·  {states}{same}", amount(count, "block"))
        };
        // Two lines in any case, so the buttons stay where they are.
        ui.allocate_ui(vec2(width, 36.0), |ui| {
            ui.set_min_height(36.0);
            says(note(ui, &text, theme::MUTED), "replaceSummary", &text);
        });
        let enabled = !self.effect.changes.is_empty();
        match (Footer { primary: "Replace", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let (area, changes) = (self.area, std::mem::take(&mut self.effect.changes));
                ed.apply("Replace", |w| exchange(w, area, &changes));
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
}
