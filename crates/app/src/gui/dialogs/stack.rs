//! Repeat the selection in a line, as plain blocks or as linked copies.

use super::bounds::mark;
use crate::gui::controls::{Number, caption, check, combo, field, heading, note, take_keys};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::parts;
use crate::gui::theme;
use egui::{Ui, Vec2, vec2};
use strata_core::parts::{source_part, stack_copies, stack_layout};
use strata_core::{Area, dims};
use strata_edit::MINT;

/// In the order of `DIRS`.
const DIRECTIONS: [&str; 6] = ["+X", "−X", "+Y", "−Y", "+Z", "−Z"];
/// More outlines than this only hide the build.
const OUTLINES: usize = 64;

struct Stack {
    source: Area,
    direction: usize,
    count: i32,
    gap: i32,
    linked: bool,
    name: String,
    /// The selection already is a source, so its name stays.
    known: bool,
}
/// `linked` when the copies should follow their source from the start.
pub fn open(ed: &mut Editor, linked: bool) {
    let Some(source) = ed.world.selection else { return ed.toast("Select a region first  ·  V") };
    let part = source_part(&ed.world, source).map(|i| ed.world.parts[i].name.clone());
    let known = part.is_some();
    let name = part.unwrap_or_else(|| format!("Part {}", ed.world.parts.len() + 1));
    ed.show_dialog(Stack { source, direction: 0, count: 3, gap: 0, linked, name, known });
}
impl Stack {
    fn apply(&self, ed: &mut Editor) {
        let (source, linked) = (self.source, self.linked);
        let name = linked.then(|| self.name.trim().to_owned());
        let (direction, count, gap) = (self.direction, self.count as usize, self.gap);
        let change = move |w: &mut _| stack_copies(w, source, direction, count, gap, name.as_deref());
        ed.apply_then("Stack", change, move |ed| {
            if linked {
                if let Some(index) = source_part(&ed.world, source) {
                    parts::choose(ed, index);
                }
                ed.toast("Source selected  ·  Review changes in Parts");
            }
        });
    }
}
impl Dialog for Stack {
    fn id(&self) -> &'static str {
        "stackDialog"
    }
    fn title(&self) -> String {
        "Stack copies".into()
    }
    fn size(&self) -> Vec2 {
        vec2(450.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        const CAPTION: f32 = 92.0;
        heading(ui, &format!("Repeat  {}", dims(self.source.size())));
        ui.add_space(2.0);
        let width = ui.available_width() - CAPTION - ui.spacing().item_spacing.x;
        ui.horizontal(|ui| {
            caption(ui, "Direction", CAPTION);
            combo(ui, "stackDirection", &mut self.direction, &DIRECTIONS, width);
        });
        for (text, name, range, value) in [
            ("Copies", "stackCount", 1..=1024, &mut self.count),
            ("Gap in blocks", "stackGap", 0..=10_000, &mut self.gap),
        ] {
            ui.horizontal(|ui| {
                caption(ui, text, CAPTION);
                let number = Number { width, live: true, centered: true, ..Number::whole(name, range) };
                let r = number.show_in(ui, value, None);
                if ed.dialogs.fresh && name == "stackCount" {
                    take_keys(&r, &value.to_string());
                }
            });
        }
        check(ui, &mut self.linked, "Link copies to a named source");
        if self.linked {
            let width = ui.available_width();
            ui.add_enabled_ui(!self.known, |ui| {
                field(ui, "sourceName", &mut self.name, "Source name", width);
            });
            if let Some((end, _)) = self.name.char_indices().nth(80) {
                self.name.truncate(end);
            }
        }

        let layout = stack_layout(self.source, self.direction, self.count as usize, self.gap);
        let mut enabled = !self.linked || !self.name.trim().is_empty();
        // Two lines in any case, so the buttons stay where they are.
        ui.allocate_ui(vec2(ui.available_width(), 36.0), |ui| {
            ui.set_min_height(36.0);
            match &layout {
                Ok(layout) => {
                    let last = if self.linked {
                        "Copies need empty space. Review and apply changes from Parts."
                    } else {
                        "Existing blocks at occupied destinations will be replaced."
                    };
                    let size = dims(layout.extent.size());
                    let text = format!("{} sections  ·  {size} blocks overall\n{last}", self.count + 1);
                    note(ui, &text, theme::MUTED);
                }
                Err(e) => {
                    enabled = false;
                    note(ui, &e.0, theme::PROBLEM);
                }
            }
        });
        let shown = layout.ok().map(|l| {
            let copies = l.copies.iter().map(|at| Area::sized(*at, self.source.size()));
            if l.copies.len() <= OUTLINES { copies.collect() } else { vec![l.extent] }
        });
        mark(ed, "stack", shown.unwrap_or_default(), MINT);

        match (Footer { primary: "Stack", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                self.apply(ed);
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove("stack");
    }
}
