//! Inter in the weights that Strata uses, and the fonts of the system for letters it lacks.

use super::editor::Editor;
use super::jobs::Task;
use super::theme::{WEIGHTS, family, font};
use egui::epaint::text::VariationCoords;
use egui::epaint::{ClippedShape, Shape};
use egui::{FontData, FontDefinitions, FontFamily, FontTweak};
use rustc_hash::FxHashSet;
use std::sync::Arc;
use strata_core::fonts::Face;
use strata_picture::face_with;

/// Inter, and after it these others.
pub fn definitions(others: &[Face]) -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let mut names = Vec::new();
    for (i, face) in others.iter().enumerate() {
        names.push(format!("system {i}"));
        let data = FontData { index: face.index, ..FontData::from_static(face.data) };
        fonts.font_data.insert(names[i].clone(), Arc::new(data));
    }
    for weight in WEIGHTS {
        let name = format!("Inter {weight}");
        // Inter with a plain l that has a tail is Adwaita Sans, the face Strata was drawn with.
        let data = FontData::from_static(damascene_fonts_inter::INTER_VARIABLE).tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", f32::from(weight)), (b"opsz", 14.0)]),
            hinting: Some(false),
            ..FontTweak::default()
        });
        fonts.font_data.insert(name.clone(), Arc::new(data));
        let names: Vec<_> = std::iter::once(name).chain(names.iter().cloned()).collect();
        if weight == 400 {
            fonts.families.insert(FontFamily::Proportional, names.clone());
            fonts.families.insert(FontFamily::Monospace, names.clone());
        }
        fonts.families.insert(family(weight), names);
    }
    fonts
}

/// Watches for letters that Inter lacks, such as Japanese on a sign. Only then are fonts of the
/// system read, and only those that have them.
#[derive(Default)]
pub struct Letters {
    known: FxHashSet<char>,
    others: Vec<Face>,
    search: Option<Task<Vec<Face>>>,
}
impl Letters {
    pub fn watch(&mut self, ed: &mut Editor, egui: &egui::Context, shapes: &[ClippedShape]) {
        if let Some(search) = &mut self.search {
            let found = search.poll();
            if found.is_none() && search.running() {
                return;
            }
            self.search = None;
            let before = self.others.len();
            for face in found.into_iter().flatten().flatten() {
                if !self.others.iter().any(|f| std::ptr::eq(f.data, face.data)) {
                    self.others.push(face);
                }
            }
            if self.others.len() > before {
                egui.set_fonts(definitions(&self.others));
                egui.request_repaint();
            }
        }
        let mut new = Vec::new();
        shapes.iter().for_each(|s| self.collect(&s.shape, &mut new));
        if new.is_empty() {
            return;
        }
        self.known.extend(&new);
        let id = font(13.0, 400);
        egui.fonts_mut(|f| new.retain(|c| !f.has_glyph(&id, *c)));
        if !new.is_empty() {
            self.search = Some(ed.task(move || Ok(new.into_iter().filter_map(face_with).collect())));
        }
    }
    fn collect(&self, shape: &Shape, new: &mut Vec<char>) {
        match shape {
            Shape::Vec(all) => all.iter().for_each(|s| self.collect(s, new)),
            Shape::Text(text) if !text.galley.text().is_ascii() => {
                let foreign = |c: &char| !c.is_ascii() && !c.is_control() && !self.known.contains(c);
                new.extend(text.galley.text().chars().filter(foreign));
            }
            _ => {}
        }
    }
}
