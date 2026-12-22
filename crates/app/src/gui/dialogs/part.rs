//! The name of a new part, and the pivot and exceptions of an old one.

use crate::gui::controls::{self, Number, take_keys};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::parts;
use crate::gui::theme::{self, font};
use crate::gui::widgets::line;
use egui::{Align2, Ui, Vec2, vec2};
use strata_core::parts::{Part, fold_name, take_utf16, validate_parts};
use strata_core::{Area, Pos, coords, dims};
use strata_edit::{GOLD, MINT, Mark, Outline, SKY};

/// Counted as the file format does.
pub const NAME_LENGTH: usize = 80;
/// As many regions of one copy can be protected.
const MOST_EXCEPTIONS: usize = 1024;
const MARKS: &str = "part";

/// Why a part cannot have this name. `own` is the part that has it already. An empty name
/// is only not finished yet.
pub fn name_problem(parts: &[Part], name: &str, own: Option<usize>) -> Option<&'static str> {
    let name = fold_name(name.trim());
    let taken = |(i, p): (usize, &Part)| Some(i) != own && fold_name(&p.name) == name;
    let taken = !name.is_empty() && parts.iter().enumerate().any(taken);
    taken.then_some("Another part has this name. Choose a unique one.")
}
/// "Part 3", or the next number that is free.
pub fn next_name(parts: &[Part], kind: &str) -> String {
    let name = |n| format!("{kind} {n}");
    let free = |n: &usize| name_problem(parts, &name(*n), None).is_none();
    name((parts.len() + 1..).find(free).unwrap_or(1))
}

/// Ask for the name of a part around `area`.
pub fn save(ed: &mut Editor, area: Area) {
    let name = next_name(&ed.world.parts, "Part");
    // What is wrong with any name, such as too many parts.
    let mut parts = Vec::clone(&ed.world.parts);
    parts.push(Part::new(&name, area));
    match validate_parts(&parts) {
        Ok(()) => ed.show_dialog(Save { area, name }),
        Err(e) => ed.warn(e.to_string()),
    }
}
struct Save {
    area: Area,
    name: String,
}
impl Dialog for Save {
    fn id(&self) -> &'static str {
        "partNameDialog"
    }
    fn title(&self) -> String {
        "Save selection as part".into()
    }
    fn size(&self) -> Vec2 {
        vec2(372.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        controls::note(ui, "Part name", theme::TEXT);
        let width = ui.available_width();
        let field = controls::field(ui, "partName", &mut self.name, "", width);
        if ed.dialogs.fresh {
            take_keys(&field, &self.name);
        }
        self.name.truncate(take_utf16(&self.name, NAME_LENGTH).len());
        let problem = name_problem(&ed.world.parts, &self.name, None);
        let size = format!("{}  ·  Origin  {}", dims(self.area.size()), coords(self.area.lo, "  "));
        let color = if problem.is_some() { theme::PROBLEM } else { theme::MUTED };
        let (_, rect) = ui.allocate_space(vec2(width, 18.0));
        let text = problem.unwrap_or(&size);
        line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(13.0, 400), color, width);
        let name = self.name.trim();
        let enabled = !name.is_empty() && problem.is_none();
        match (Footer { primary: "Save", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let part = Part::new(name, self.area);
                let change = move |w: &mut strata_core::World| {
                    w.parts_mut().push(part);
                    validate_parts(&w.parts)
                };
                ed.apply_then("Save part", change, |ed| {
                    parts::choose(ed, ed.world.parts.len().saturating_sub(1));
                });
                false
            }
            Pressed::Cancel => false,
            _ => true,
        }
    }
}

/// The pivot and the exceptions of the chosen part.
pub fn open(ed: &mut Editor) {
    let Some(part) = parts::chosen(ed).cloned() else { return };
    let area = |i: usize| part.copy_area(i);
    let selected = ed.world.selection.and_then(|s| {
        let copy = (0..part.copies.len()).find(|i| area(*i).contains(s))?;
        Some((copy, s.moved(-area(copy).lo)))
    });
    let pivot = part.pivot();
    let settings = Settings {
        anchored: part.pivot_twice.is_some(),
        pivot: [0, 1, 2].map(|a| f64::from(pivot[a]) / 2.0),
        selected,
        chosen: None,
        old: part.clone(),
        part,
    };
    settings.mark(ed);
    ed.show_dialog(settings);
}
struct Settings {
    old: Part,
    /// As it will be saved, except for the pivot.
    part: Part,
    anchored: bool,
    /// From the center of the block in the lowest corner.
    pivot: [f64; 3],
    /// The copy that the selection lies in, and where in it.
    selected: Option<(usize, Area)>,
    /// The chosen exception, as a copy and a number in it.
    chosen: Option<(usize, usize)>,
}
impl Settings {
    fn exceptions(&self) -> Vec<(usize, usize, Area)> {
        let copies = self.part.copies.iter().enumerate();
        let areas = |(i, c): (usize, &strata_core::parts::Copy)| {
            let at = c.at;
            c.overrides.iter().enumerate().map(move |(k, b)| (i, k, b.moved(at))).collect::<Vec<_>>()
        };
        copies.flat_map(areas).collect()
    }
    /// Show the source, the pivot and what is protected in the view.
    fn mark(&self, ed: &mut Editor) {
        let source = self.part.source;
        let edges = |area, color, fill| Mark { outline: Outline::Cells(area), color, fill, opacity: 1.0 };
        let mut marks = vec![edges(source, SKY, 0.0)];
        for (i, k, area) in self.exceptions() {
            let fill = if self.chosen == Some((i, k)) { 0.4 } else { 0.14 };
            marks.push(edges(area, GOLD, fill));
        }
        if self.anchored {
            let center = source.lo.as_dvec3() + glam::DVec3::from_array(self.pivot) + 0.5;
            marks.extend(cross(center, source, MINT));
        }
        if ed.marks.get(MARKS) != Some(&marks) {
            ed.marks.insert(MARKS, marks);
            (ed.workers.wake)();
        }
    }
}
/// Lines through a point that end a little outside of a region around it.
pub fn cross(center: glam::DVec3, area: Area, color: strata_edit::Color) -> [Mark; 3] {
    let (lo, hi) = (area.lo.as_dvec3() - 0.75, area.hi.as_dvec3() + 1.75);
    [0, 1, 2].map(|axis| {
        let (mut from, mut to) = (center, center);
        (from[axis], to[axis]) = (lo[axis].min(center[axis] - 1.0), hi[axis].max(center[axis] + 1.0));
        Mark { outline: Outline::Line(from, to), color, fill: 0.0, opacity: 1.0 }
    })
}
impl Dialog for Settings {
    fn id(&self) -> &'static str {
        "partSettingsDialog"
    }
    fn title(&self) -> String {
        self.part.name.clone()
    }
    fn size(&self) -> Vec2 {
        vec2(440.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    /// Beside what it shows in the view.
    fn side(&self) -> f32 {
        1.0
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove(MARKS);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let width = ui.available_width();
        controls::check(ui, &mut self.anchored, "Anchor source rotations and reflections at this pivot");
        ui.add_enabled_ui(self.anchored, |ui| {
            ui.horizontal(|ui| {
                let size = self.part.source.size();
                for (a, name) in ["pivotX", "pivotY", "pivotZ"].into_iter().enumerate() {
                    let before = ["X   ", "Y   ", "Z   "][a];
                    let range = 0.0..=f64::from(size[a] - 1);
                    let width = (width - 16.0) / 3.0;
                    let number =
                        Number { name, before, range, step: 0.5, decimals: 1, width, ..Number::default() };
                    number.show_float(ui, &mut self.pivot[a]);
                    self.pivot[a] = (self.pivot[a] * 2.0).round() / 2.0;
                }
            });
        });
        controls::muted(ui, "Local block centers from the minimum corner. Half steps sit between blocks.");
        if !self.part.copies.is_empty() {
            ui.add_space(4.0);
            controls::separator(ui);
            ui.add_space(4.0);
            self.show_exceptions(ui, width);
        }
        self.mark(ed);
        match (Footer { primary: "Save", ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let mut part = self.part.clone();
                part.pivot_twice = None;
                if self.anchored {
                    let [x, y, z] = self.pivot.map(|n| (n * 2.0).round() as i32);
                    part.pivot_twice = Some(Pos::new(x, y, z));
                }
                if part != self.old {
                    ed.apply("Part settings", move |w| {
                        if let Some(old) = w.parts_mut().iter_mut().find(|p| p.uid == part.uid) {
                            *old = part;
                        }
                        validate_parts(&w.parts)
                    });
                }
                false
            }
            Pressed::Cancel => false,
            _ => true,
        }
    }
}
impl Settings {
    fn show_exceptions(&mut self, ui: &mut Ui, width: f32) {
        let mut can_protect = false;
        let text = match self.selected {
            None => "Select a region inside a linked copy to protect it from source updates.".to_owned(),
            Some((copy, area)) => {
                let kept = &self.part.copies[copy].overrides;
                can_protect = kept.len() < MOST_EXCEPTIONS && !kept.iter().any(|b| b.contains(area));
                match (can_protect, kept.len() < MOST_EXCEPTIONS) {
                    (true, _) => {
                        format!("Protect the selected region in copy {} from source updates.", copy + 1)
                    }
                    (_, true) => "The selected region is protected from source updates.".to_owned(),
                    _ => format!("Copy {} has as many exceptions as it can have.", copy + 1),
                }
            }
        };
        controls::muted(ui, &text);
        let list = self.exceptions();
        let row = list.iter().position(|(i, k, _)| self.chosen == Some((*i, *k)));
        // Always as high, so that nothing moves while exceptions come and go.
        let size = vec2(width, 4.0 * 28.0 + 2.0);
        let corner = ui.cursor().min;
        let hit = controls::rows(ui, "partExceptions", size, 28.0, list.len(), row, |ui, i, rect, color| {
            let (copy, _, area) = &list[i];
            let place = rect.left_center() + vec2(8.0, 0.0);
            let text =
                format!("Copy {}    ·    {}    ·    {}", copy + 1, coords(area.lo, "  "), dims(area.size()));
            let width = rect.width() - 16.0;
            line(ui, place, Align2::LEFT_CENTER, &text, font(13.0, 400), color, width);
        });
        if let Some((i, k, _)) = hit.and_then(|r| list.get(controls::row_of(&r))) {
            self.chosen = Some((*i, *k));
        }
        if list.is_empty() {
            let middle = corner + size / 2.0;
            let text = "No protected regions";
            line(ui, middle, Align2::CENTER_CENTER, text, font(13.0, 400), theme::MUTED, width);
        }
        let buttons =
            [("Protect current selection", can_protect), ("Remove exception", self.chosen.is_some())];
        match (controls::button_row(ui, &buttons), self.selected, self.chosen) {
            (Some(0), Some((copy, area)), _) => {
                self.part.copies[copy].overrides.push(area);
            }
            (Some(1), _, Some((copy, k))) => {
                self.part.copies[copy].overrides.remove(k);
                self.chosen = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_part_gets_a_free_name() {
        let area = Area::at(Pos::ZERO);
        let parts = ["Bay", "part 3", "Part 4"].map(|n| Part::new(n, area)).to_vec();
        assert_eq!(next_name(&parts, "Part"), "Part 5");
        assert_eq!(next_name(&parts[..1], "Part"), "Part 2");
        assert!(name_problem(&parts, " BAY ", None).is_some());
        assert!(name_problem(&parts, " BAY ", Some(0)).is_none());
        assert!(name_problem(&parts, "  ", None).is_none());
    }
}
