//! "Project notes": what every plan for this project should keep to, and what items cost.

use crate::gui::controls::{caption, field, take_keys, text_area, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use egui::{Ui, Vec2, vec2};
use std::collections::BTreeMap;
use strata_assist::notes;
use strata_core::nbt::Compound;
use strata_core::{Result, Tag, World, fail};

const PRICES: &str = "UnitPrices";
const LABEL: f32 = 116.0;

struct Notes {
    style: String,
    palette: String,
    brief: String,
    decisions: String,
    prices: String,
    problem: Option<String>,
}
pub fn open(ed: &mut Editor) {
    let mut saved = notes::notes(&ed.world);
    let mut text = |key: &str| saved.remove(key).unwrap_or_default();
    let prices = notes::prices(&ed.world).into_iter().map(|(id, price)| format!("{id}={price}"));
    let dialog = Notes {
        style: text("style"),
        palette: text("palette"),
        brief: text("brief"),
        decisions: text("decisions"),
        prices: prices.collect::<Vec<_>>().join("\n"),
        problem: None,
    };
    ed.show_dialog(dialog);
}
fn read_prices(text: &str) -> Result<BTreeMap<String, f64>> {
    let mut prices = BTreeMap::new();
    for row in text.lines().map(str::trim).filter(|row| !row.is_empty()) {
        let (id, price) = row.split_once('=').unwrap_or((row, ""));
        let id = id.trim();
        let id = if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") };
        let known = id.strip_prefix("minecraft:").is_some_and(|name| !name.is_empty());
        match price.trim().parse::<f64>() {
            Ok(n) if (0.0..=1_000_000.0).contains(&n) && known && id.chars().count() <= 160 => {
                prices.insert(id, n);
            }
            _ => fail!("Use item=price, with a price between 0 and 1,000,000."),
        }
    }
    Ok(prices)
}
impl Notes {
    fn save(&self, ed: &mut Editor) -> Result {
        let prices = read_prices(&self.prices)?;
        let texts = [
            ("style", &self.style),
            ("palette", &self.palette),
            ("brief", &self.brief),
            ("decisions", &self.decisions),
        ];
        let next: BTreeMap<_, _> = texts.map(|(key, text)| (key.to_owned(), text.clone())).into();
        // Problems belong into this dialog, so it is tried on nothing first.
        notes::set_notes(&mut World::default(), &next)?;
        ed.apply("Assist project notes", |w| {
            notes::set_notes(w, &next)?;
            let extensions = w.extensions_mut();
            if prices.is_empty() {
                extensions.remove(PRICES);
            } else {
                let items: Compound = prices.into_iter().map(|(id, n)| (id, Tag::Double(n))).collect();
                extensions.insert(PRICES.into(), Tag::Map(items));
            }
            Ok(())
        });
        Ok(())
    }
}
impl Dialog for Notes {
    fn id(&self) -> &'static str {
        "assistNotes"
    }
    fn title(&self) -> String {
        "Assist · Project notes".into()
    }
    fn size(&self) -> Vec2 {
        vec2(590.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        tiny(
            ui,
            "Saved in this project. Offline commands use the style and palette. Codex and local agents also \
             use the brief and decisions.",
        );
        let width = ui.available_width() - LABEL - 8.0;
        // The smallest window has less room for the long texts.
        let tall = if ui.ctx().content_rect().height() < 720.0 { 82.0 } else { 100.0 };
        let fresh = ed.dialogs.fresh;
        ui.horizontal(|ui| {
            caption(ui, "Style", LABEL);
            let hint = "Nordic, Japanese, medieval, modern…";
            let style = field(ui, "assistStyle", &mut self.style, hint, width);
            if fresh {
                take_keys(&style, &self.style);
            }
        });
        ui.horizontal(|ui| {
            caption(ui, "Material palette", LABEL);
            field(ui, "assistPalette", &mut self.palette, "oak_planks, stone_bricks", width);
        });
        let long = [
            ("Client brief", "assistBrief", &mut self.brief, "Design goals and client requirements"),
            ("Decisions", "assistDecisions", &mut self.decisions, "Keep the west courtyard open…"),
            ("Item prices", "assistPrices", &mut self.prices, "One per line, for example spruce_stairs=3"),
        ];
        for (label, name, text, hint) in long {
            ui.horizontal_top(|ui| {
                caption(ui, label, LABEL);
                text_area(ui, name, text, hint, vec2(width, tall));
            });
        }
        let info = "Prices are shared with Compare alternatives. Unpriced items cost one unit.";
        let (message, color) = match &self.problem {
            Some(problem) => (problem.as_str(), theme::PROBLEM),
            None => (info, theme::TINY),
        };
        let text = egui::RichText::new(message).font(theme::font(12.0, 400)).color(color);
        super::says(ui.add(egui::Label::new(text).wrap()), "assistNotesMessage", message);
        match (Footer { primary: "Save", ..Footer::default() }).show(ui) {
            Pressed::Primary => match self.save(ed) {
                Ok(()) => return false,
                Err(e) => self.problem = Some(e.0),
            },
            Pressed::Cancel => return false,
            _ => {}
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::read_prices;

    #[test]
    fn prices_are_read_line_by_line() {
        let prices = read_prices(" spruce_stairs = 3 \n\nminecraft:stone=0.25\n").unwrap();
        assert_eq!(prices["minecraft:spruce_stairs"], 3.0);
        assert_eq!(prices["minecraft:stone"], 0.25);
        for wrong in ["stone", "stone=", "=3", "stone=-1", "stone=1000001", "stone=NaN", "stone=inf", "a:b=1"]
        {
            assert!(read_prices(wrong).is_err(), "{wrong}");
        }
    }
}
