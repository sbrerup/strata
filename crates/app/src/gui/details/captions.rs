//! Dots and captions over the build: what objects show, what signs say and how much is in
//! chests, comments of a review, and the objects of a pattern that is being pasted.

use super::art::Thing;
use crate::gui::editor::Editor;
use crate::gui::outline::Eye;
use crate::gui::theme::{self, font};
use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};
use glam::DVec3;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use strata_core::objects::{entity_cell, entity_position, kind};
use strata_core::{Clip, Part, Pos, Survey, Tag, World, local};
use strata_edit::Tool;
use strata_picture::label::{object_label, tile_label};
use strata_plan::revisions::pins;

/// More would hide the build.
const MOST: usize = 121;
const MOST_DOTS: usize = 2000;

struct Caption {
    at: DVec3,
    /// The layer it belongs to, for Clip Y.
    y: i32,
    text: String,
    picture: Option<Thing>,
    /// How tall an armor stand is.
    tall: Option<f64>,
}
/// What the captions say. It is worked out again only when the project changed. The weak
/// references tell that without keeping an old list alive.
#[derive(Default)]
struct Known {
    site: (Weak<Survey>, Vec<Caption>),
    design: (Weak<Vec<Tag>>, Vec<Caption>),
    held: (Weak<Clip>, Vec<Caption>),
    notes: ((Weak<BTreeMap<String, Tag>>, Weak<Vec<Part>>), Vec<Caption>),
    contents: (Option<(u64, i64)>, Vec<Caption>),
}
#[derive(Default)]
pub struct Captions(RefCell<Known>);

fn same<T>(old: &Weak<T>, now: &Arc<T>) -> bool {
    std::ptr::eq(old.as_ptr(), Arc::as_ptr(now))
}
fn objects(all: &[Tag]) -> Vec<Caption> {
    let caption = |object: &Tag| {
        let cell = entity_cell(object)?;
        let (text, block) = object_label(object);
        let tall = if object.int("Small", 0) != 0 { 1.0 } else { 1.9 };
        Some(Caption {
            at: entity_position(object).unwrap_or(cell.as_dvec3() + 0.5),
            y: cell.y,
            text,
            picture: block.map(Thing::Block),
            tall: (kind(object) == "armor_stand").then_some(tall),
        })
    };
    all.iter().filter_map(caption).collect()
}
fn notes(w: &World) -> Vec<Caption> {
    let caption = |pin: strata_plan::revisions::Pin| Caption {
        at: pin.area.lo.as_dvec3() + 0.5,
        y: pin.area.lo.y,
        text: pin.caption(),
        picture: None,
        tall: None,
    };
    pins(w).into_iter().map(caption).collect()
}
fn contents(w: &World) -> Vec<Caption> {
    let mut out = Vec::new();
    for key in w.sorted_sections() {
        let Some(chunk) = w.chunks.get(&key).filter(|c| !c.tiles.is_empty()) else { continue };
        for (i, data) in &chunk.tiles {
            let text = tile_label(data);
            if text.is_empty() {
                continue;
            }
            let cell = key * 16 + local((*i).into());
            let patterns = data.list_of("patterns");
            let layer = |l: &Tag| (l.text("pattern").to_owned(), l.text("color").to_owned());
            let picture = data
                .has("patterns")
                .then(|| Thing::Cloth(chunk.at((*i).into()), patterns.iter().take(6).map(layer).collect()));
            out.push(Caption { at: cell.as_dvec3() + 0.5, y: cell.y, text, picture, tall: None });
        }
    }
    out
}

/// Draws captions as long as there is room.
struct Pen<'a> {
    ed: &'a Editor,
    painter: &'a Painter,
    eye: &'a Eye<'a>,
    /// What is in sight.
    view: Rect,
    taken: Vec<Rect>,
    dots: usize,
}
impl Pen<'_> {
    fn hidden(&self, y: i32) -> bool {
        self.ed.tools.planes.cut && y > self.ed.tools.planes.origin.y
    }
    fn caption(&mut self, at: Pos2, text: &str, color: Color32, picture: Option<&Thing>) {
        if text.is_empty() || self.taken.len() >= MOST {
            return;
        }
        let beside = if picture.is_some() { 26.0 } else { 0.0 };
        let place = |width: f32| {
            Rect::from_min_size(
                at + vec2(-(width + 16.0 + beside) / 2.0, -29.0),
                vec2(width + 16.0 + beside, 23.0),
            )
        };
        // Laying out text is the expensive part, so rule out what cannot fit first.
        if self.taken.iter().any(|t| t.intersects(place(4.0))) {
            return;
        }
        let mut job =
            egui::text::LayoutJob::simple_singleline(text.to_owned(), font(12.0, 400), Color32::WHITE);
        job.wrap = egui::text::TextWrapping::truncate_at_width(132.0);
        let galley = self.painter.layout_job(job);
        let rect = place(galley.size().x);
        if !self.view.intersects(rect) || self.taken.iter().any(|t| t.intersects(rect)) {
            return;
        }
        self.taken.push(rect);
        let fill = Color32::from_rgba_unmultiplied(21, 27, 34, 218);
        self.painter.rect(rect, 5.0, fill, Stroke::new(1.0, color), StrokeKind::Middle);
        if let Some(thing) = picture {
            let center = rect.left_center() + vec2(15.5, 0.0);
            self.ed.details.art.paint(self.painter, thing.clone(), center, 21.0);
        }
        let start = Pos2::new(rect.min.x + 8.0 + beside, rect.center().y - galley.size().y / 2.0);
        self.painter.galley(start, galley, Color32::WHITE);
    }
    fn dot(&mut self, at: Pos2, color: Color32) {
        self.dots += 1;
        let fill = Color32::from_rgba_unmultiplied(19, 31, 37, 180);
        self.painter.circle(at, 4.0, fill, Stroke::new(2.0, color));
    }
    fn objects(&mut self, all: &[Caption], by: Pos, color: Color32) {
        let around = self.view.expand(100.0);
        for c in all {
            if self.hidden(c.y + by.y) {
                continue;
            }
            let base = c.at + by.as_dvec3();
            let Some(mut at) = self.eye.at(base).filter(|p| around.contains(*p)) else { continue };
            if self.dots >= MOST_DOTS {
                return;
            }
            self.dot(at, color);
            if let Some(top) = c.tall.and_then(|tall| self.eye.at(base + DVec3::Y * tall))
                && at.distance(top) > 24.0
            {
                let stroke = Stroke::new(2.0, color);
                let arms = at + (top - at) * 0.68;
                self.painter.line_segment([at, top], stroke);
                self.painter.line_segment([arms - vec2(8.0, 0.0), arms + vec2(8.0, 0.0)], stroke);
                let fill = Color32::from_rgba_unmultiplied(19, 31, 37, 180);
                self.painter.circle(top, 5.0, fill, stroke);
                at = top;
            }
            self.caption(at, &c.text, color, c.picture.as_ref());
        }
    }
}

impl Captions {
    pub fn draw(&self, ed: &Editor, painter: &Painter, eye: &Eye, labels: bool) {
        let known = &mut *self.0.borrow_mut();
        let w = &ed.world;
        let view = painter.clip_rect();
        let mut pen = Pen { ed, painter, eye, view, taken: Vec::new(), dots: 0 };
        // The first ones win the room.
        let site = ed.tools.survey().filter(|_| labels && ed.tools.settings.show_site);
        if let Some(survey) = site {
            if !same(&known.site.0, survey) {
                known.site = (Arc::downgrade(survey), objects(&survey.terrain.entities));
            }
            pen.objects(&known.site.1, Pos::ZERO, theme::rgb(0xb7_bd_c7));
        }
        if w.extensions.contains_key("Notes") {
            let (extensions, parts) = &known.notes.0;
            if !same(extensions, &w.extensions) || !same(parts, &w.parts) {
                known.notes = ((Arc::downgrade(&w.extensions), Arc::downgrade(&w.parts)), notes(w));
            }
            let color = theme::rgb(0xff_dc_8d);
            for c in &known.notes.1 {
                let at = eye.at(c.at).filter(|p| view.contains(*p) && !pen.hidden(c.y));
                if let Some(at) = at {
                    pen.dot(at, color);
                    pen.caption(at, &c.text, color, None);
                }
            }
        }
        if labels && !w.entities.is_empty() {
            if !same(&known.design.0, &w.entities) {
                known.design = (Arc::downgrade(&w.entities), objects(&w.entities));
            }
            pen.objects(&known.design.1, Pos::ZERO, theme::ACCENT);
        }
        let held = &ed.tools.clipboard;
        let aim = ed.tools.aim();
        if ed.tools.tool() == Tool::Paste && aim.hit.is_some() && !held.world.entities.is_empty() {
            if !same(&known.held.0, held) {
                known.held = (Arc::downgrade(held), objects(&held.world.entities));
            }
            pen.objects(&known.held.1, aim.focus, theme::rgb(0xff_c0_67));
        }
        if labels {
            let now = Some((ed.projects, w.revision));
            if known.contents.0 != now {
                known.contents = (now, contents(w));
            }
            let up = eye.view.up;
            for c in &known.contents.1 {
                if pen.taken.len() >= MOST {
                    break;
                }
                let Some(at) = eye.at(c.at).filter(|p| view.contains(*p) && !pen.hidden(c.y)) else {
                    continue;
                };
                if eye.at(c.at + up).is_some_and(|top| at.distance(top) >= 20.0) {
                    pen.caption(at, &c.text, theme::rgb(0xdf_bd_83), c.picture.as_ref());
                }
            }
        }
        ed.details.art.work(ed, painter.ctx());
    }
}
