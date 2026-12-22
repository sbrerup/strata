//! "Compare alternatives": three generated roofs or floors next to the current design, with
//! what they need and cost, and walking routes through the area.

mod draft;
pub mod route;

use self::draft::Draft;
use self::route::Route;
use super::site::list::{List, says, text};
use super::site::model::{self, BESIDE, Model, blocks};
use crate::gui::controls::{Number, caption, combo, muted, note, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::second::Second;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, Name, line, tip};
use egui::{Align2, EventFilter, Key, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use glam::DVec2;
use std::cell::Cell;
use std::rc::Rc;
use strata_assets::Look;
use strata_core::pattern::{Pattern, Stamp};
use strata_core::{Area, Pos, Result, World};
use strata_plan::alternatives::{Comparison, Estimate, MAX_PRICE, Mode, Prices, Proposal, materials};
use strata_render::Loose;

const TABS: [&str; 4] = ["Alternatives", "Item prices", "Routes and interior", "Local proposal"];
const DRAWINGS: [&str; 2] = ["alternative", "alternative removed"];
const PICTURE: Vec2 = vec2(270.0, 214.0);

struct Alternatives {
    /// The selection, or everything, which can only be looked at.
    area: Area,
    tab: usize,
    mode: usize,
    /// 0 is the current design.
    row: Option<usize>,
    proposals: [[Proposal; 3]; 2],
    prices: Prices,
    asked: Option<Asked>,
    task: Task<Shown>,
    shown: Option<Shown>,
    failed: String,
    /// What the pictures show now: which result, and which of its rows.
    pictured: Option<(u64, usize)>,
    number: u64,
    route: Route,
    draft: Draft,
    model: Option<Model>,
    applied: Rc<Cell<bool>>,
}
/// What a comparison was made from.
#[derive(Clone, PartialEq)]
struct Asked {
    mode: Mode,
    proposals: [Proposal; 3],
    revision: i64,
}
/// A comparison with all that takes time to find out.
struct Shown {
    comparison: Comparison,
    items: Vec<(String, [i64; 4])>,
    notes: [std::result::Result<String, String>; 4],
    changes: [bool; 4],
    pictures: [World; 4],
    drawings: [[Option<Loose>; 2]; 4],
}
pub fn open(ed: &mut Editor) {
    let w = &ed.world;
    let everything = || Some(w.bounds()).filter(Area::valid).unwrap_or_else(|| ed.tools.shown_bounds(w));
    let area = w.selection.unwrap_or_else(everything);
    if !area.valid() {
        return ed.toast("Select a footprint or room to compare.");
    }
    let proposals = Mode::ALL.map(Proposal::defaults);
    let mode = Mode::suggested(area) as usize;
    let dialog = Alternatives {
        area,
        tab: 0,
        mode,
        row: Some(1),
        prices: Prices::read(w),
        asked: None,
        task: Task::default(),
        shown: None,
        failed: String::new(),
        pictured: None,
        number: 0,
        route: Route::new(w.selection.unwrap_or_else(|| ed.tools.shown_bounds(w))),
        draft: Draft::new(proposals[mode][0].json()),
        proposals,
        model: None,
        applied: Rc::default(),
    };
    ed.show_dialog(dialog);
}
/// A pattern as a small build of its own, for a picture.
fn alone(pattern: &Pattern) -> Result<World> {
    let mut w = World::default();
    let blocks = Pattern { size: pattern.size, blocks: pattern.blocks.clone(), ..Pattern::default() };
    blocks.stamp(&mut w, Pos::ZERO, Stamp::default())?;
    Ok(w)
}
fn compare(w: &World, look: &Look, area: Area, asked: Asked) -> Result<Shown> {
    let c = Comparison::new(w, area, asked.mode, asked.proposals)?;
    let mut pictures = Vec::with_capacity(4);
    for row in 0..4 {
        pictures.push(alone(c.pattern(row))?);
    }
    let drawings = std::array::from_fn(|row| {
        let (old, new) = (&c.original.blocks, &c.pattern(row).blocks);
        let differ = new.iter().filter(|(p, id)| old.get(*p) != Some(id));
        let gone = old.iter().filter(|(p, _)| !new.contains_key(*p));
        let at = |(p, id): (&Pos, &strata_core::Id)| (c.area.lo + *p, *id);
        [blocks(look, differ.map(at).collect(), false), blocks(look, gone.map(at).collect(), true)]
    });
    Ok(Shown {
        items: c.items(),
        notes: std::array::from_fn(|row| c.describe(w, row).map_err(|e| e.0)),
        changes: std::array::from_fn(|row| c.change(row).any()),
        pictures: pictures.try_into().unwrap_or_default(),
        drawings,
        comparison: c,
    })
}

impl Alternatives {
    fn mode(&self) -> Mode {
        Mode::ALL[self.mode]
    }
    /// Compare again when something changed. The last result stays until then.
    fn update(&mut self, ed: &Editor) {
        let revision = ed.world.revision;
        let now = Asked { mode: self.mode(), proposals: self.proposals[self.mode].clone(), revision };
        if self.asked.as_ref() != Some(&now) && ed.world.active.is_none() {
            self.asked = Some(now.clone());
            let (w, look, area) = (ed.world.snapshot(), ed.assets.look(), self.area);
            self.task = ed.task(move || compare(&w, &look, area, now));
        }
        match self.task.poll() {
            Some(Ok(shown)) => {
                let same = self.shown.as_ref().is_some_and(|s| s.comparison.mode == shown.comparison.mode);
                if !same {
                    // Another shape is seen from the start again.
                    self.pictured = None;
                }
                self.number += 1;
                (self.shown, self.failed) = (Some(shown), String::new());
            }
            Some(Err(e)) => (self.shown, self.failed, self.pictured) = (None, e.0, None),
            None => {}
        }
    }
    /// Bring the picture and the blocks in the view up to date.
    fn picture(&mut self, ui: &Ui, ed: &mut Editor) {
        let (Some(shown), Some(row)) = (&self.shown, self.row.filter(|_| self.tab == 0)) else {
            DRAWINGS.iter().for_each(|name| drop(ed.previews.remove(name)));
            if self.shown.is_none() {
                ed.second = None;
            }
            self.pictured = None;
            return;
        };
        let now = Some((self.number, row));
        if self.pictured == now {
            return;
        }
        for (name, loose) in DRAWINGS.into_iter().zip(&shown.drawings[row]) {
            match loose {
                Some(loose) => drop(ed.previews.insert(name, loose.clone())),
                None => drop(ed.previews.remove(name)),
            }
        }
        let world = shown.pictures[row].snapshot();
        match &mut ed.second {
            Some(second) if self.pictured.is_some() => second.replace(world),
            _ => {
                let mut second = Second::new(world);
                let mut all = Area::EMPTY;
                shown.pictures.iter().for_each(|w| all.include(w.bounds()));
                let scale = f64::from(ui.ctx().pixels_per_point());
                let c = &mut second.camera;
                (c.size, c.scale) = (DVec2::new(270.0, 214.0) * scale, scale);
                c.fit(all, None, &second.planes, true);
                // There are no toolbars around this picture to leave room for.
                (c.target, c.distance) = (all.center(), c.distance * 0.82);
                second.fresh = false;
                ed.second = Some(second);
            }
        }
        self.pictured = now;
        // The view was drawn before the dialog.
        ui.ctx().request_repaint();
    }
    fn compare_tab(&mut self, ui: &mut Ui, ed: &mut Editor) {
        ui.horizontal(|ui| {
            combo(ui, "alternativeMode", &mut self.mode, &Mode::ALL.map(Mode::label), 130.0);
            let heading = self.shown.as_ref().map_or(String::new(), |s| s.comparison.heading(&self.prices));
            let (_, rest) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
            let at = rest.left_center() + vec2(6.0, 0.0);
            let color = theme::TEXT;
            line(ui, at, Align2::LEFT_CENTER, &heading, font(13.0, 550), color, rest.width() - 6.0);
            says(ui.interact(rest, ui.next_auto_id(), Sense::hover()), "targetCost", &heading);
        });
        let rows = self.shown.as_ref().map(|s| s.comparison.rows(&self.prices));
        let mut columns = Comparison::COLUMNS.map(|c| (c, 104.0));
        columns[0].1 = 0.0;
        let list = List {
            name: "alternativeRows",
            size: vec2(ui.available_width(), 28.0 + 4.0 * 26.0 + 2.0),
            row: 26.0,
            count: 4,
            columns: &columns,
            keys: true,
            opens: false,
        };
        list.show(ui, &mut self.row, |ui, i, cells, color| {
            let Some(rows) = &rows else { return };
            let row = &rows[i];
            for (j, (cell, what)) in cells.iter().zip(&row.cells).enumerate() {
                let good = j == 5 && row.saves;
                text(ui, *cell, what, 400, if good { theme::rgb(0x42_b9_8d) } else { color });
            }
            let whole = cells[0].union(cells[5]);
            let id = ui.scope_id().with(("effort", i));
            let whole = says(ui.interact(whole, id, Sense::hover()), row_name(i), &row.cells.join(" "));
            tip(whole, &row.tooltip);
        });
        self.picture(ui, ed);
        ui.horizontal_top(|ui| {
            if ed.second.is_some() {
                ed.show_second(ui, PICTURE).named("alternativePicture");
            } else {
                let (_, rect) = ui.allocate_space(PICTURE);
                ui.painter().rect_filled(rect, 6.0, theme::LIST);
            }
            ui.add_space(6.0);
            ui.vertical(|ui| self.materials(ui));
        });
    }
    /// What the chosen option is made of, and what it does.
    fn materials(&mut self, ui: &mut Ui) {
        let option = self.row.and_then(|row| row.checked_sub(1));
        let width = ui.available_width() - 78.0;
        for (name, title) in [("alternativeMaterial", "Material"), ("alternativeTrim", "Trim")] {
            let main = title == "Material";
            ui.horizontal(|ui| {
                caption(ui, title, 70.0);
                let proposal = option.map(|i| &mut self.proposals[self.mode][i]);
                let Some(proposal) = proposal.filter(|p| main || p.has_trim()) else {
                    ui.add_enabled_ui(false, |ui| combo::<&str>(ui, name, &mut 0, &[], width));
                    return;
                };
                let names = materials(main && proposal.uses_stairs());
                let what = if main { &mut proposal.material } else { &mut proposal.trim };
                let mut chosen = names.iter().position(|n| n == what).unwrap_or(0);
                if combo(ui, name, &mut chosen, names, width) {
                    what.clone_from(&names[chosen]);
                }
            });
        }
        let (Some(shown), Some(row)) = (&self.shown, self.row) else { return };
        let (what, color) = match &shown.notes[row] {
            Ok(what) => (what, theme::TEXT),
            Err(what) => (what, theme::PROBLEM),
        };
        says(note(ui, what, color), "alternativeScope", what);
        profile(ui, &shown.comparison.current, shown.comparison.estimate(row));
        tiny(
            ui,
            "¹ Blocks requiring orientation or placed four or more levels above the base. Counts and prices \
             estimate construction from scratch.",
        );
    }
    fn prices_tab(&mut self, ui: &mut Ui, height: f32) {
        muted(
            ui,
            "Set relative prices per item. Unpriced items cost one unit each. Prices are saved in this project \
             when you apply an option.",
        );
        let Some(shown) = &self.shown else { return };
        let shapes = [0, 1, 2].map(|i| shown.comparison.options[i].proposal.label());
        let mut columns = vec![("Item", 0.0), ("Unit price", 136.0), ("Current", 84.0)];
        columns.extend(shapes.iter().map(|s| (s.as_str(), 84.0)));
        let list = List {
            name: "priceRows",
            size: vec2(ui.available_width(), height - 50.0),
            row: 38.0,
            count: shown.items.len(),
            columns: &columns,
            keys: false,
            opens: false,
        };
        list.show(ui, &mut None, |ui, i, cells, color| {
            let (item, counts) = &shown.items[i];
            text(ui, cells[0], item, 400, color);
            let price = Number {
                name: item,
                range: 0.0..=MAX_PRICE,
                decimals: 2,
                tip: "Price of one item",
                ..Number::default()
            };
            let mut value = self.prices.get(item);
            let place = Rect::from_center_size(cells[1].center(), vec2(cells[1].width() - 16.0, HEIGHT));
            if price.show_at(ui, &mut value, Some(place)).changed() {
                self.prices.set(item, value);
            }
            for (cell, count) in cells[2..].iter().zip(counts) {
                text(ui, *cell, &count.to_string(), 400, color);
            }
        });
    }
    /// A proposal from the draft takes the place of an option, to look at before it is applied.
    fn review(&mut self, proposal: Proposal) {
        let (mode, shape) = (proposal.mode as usize, proposal.shape);
        self.proposals[mode][shape] = proposal;
        (self.mode, self.row, self.tab) = (mode, Some(shape + 1), 0);
    }
    fn apply(&self, ed: &mut Editor) {
        let (Some(shown), Some(row)) = (&self.shown, self.row) else { return };
        let (comparison, prices, applied) = (&shown.comparison, &self.prices, self.applied.clone());
        let change = |w: &mut World| comparison.apply(w, row, prices);
        ed.apply_then("Apply design option", change, move |_| applied.set(true));
    }
}
impl Dialog for Alternatives {
    fn id(&self) -> &'static str {
        "alternativesDialog"
    }
    fn title(&self) -> String {
        "Compare alternatives".into()
    }
    fn size(&self) -> Vec2 {
        vec2(790.0, 562.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if self.applied.get() {
            return false;
        }
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        self.update(ed);
        tabs(ui, &TABS, &mut self.tab);
        ui.add_space(2.0);
        let page = ui.available_rect_before_wrap();
        let height = page.height() - 74.0;
        let mut stays = true;
        let page = Rect::from_min_size(page.min, vec2(page.width(), height));
        ui.scope_builder(egui::UiBuilder::new().max_rect(page).id_salt(self.tab), |ui| match self.tab {
            0 => self.compare_tab(ui, ed),
            1 => self.prices_tab(ui, height),
            2 => stays = self.route.show(ui, ed),
            _ => {
                let context = self.shown.as_ref().map(|s| (&s.comparison, &self.prices));
                let example = &self.proposals[self.mode][self.row.unwrap_or(1).max(1) - 1];
                if let Some(proposal) = self.draft.show(ui, ed, context, example, height) {
                    self.review(proposal);
                }
            }
        });
        if self.tab != 0 {
            self.picture(ui, ed);
        }
        ui.advance_cursor_after_rect(page);
        let status = Rect::from_min_size(page.left_bottom() + vec2(0.0, 6.0), vec2(page.width(), 22.0));
        ui.advance_cursor_after_rect(status);
        if self.tab < 2 {
            let selected = ed.world.selection.is_some();
            let (what, color) = match self.failed.as_str() {
                "" => (self.mode().note(selected), theme::MUTED),
                failed => (failed, theme::PROBLEM),
            };
            let at = status.left_center();
            line(ui, at, Align2::LEFT_CENTER, what, font(13.0, 400), color, status.width());
            says(ui.interact(status, ui.next_auto_id(), Sense::hover()), "alternativeStatus", what);
        }
        let ready = self.shown.as_ref().zip(self.row).is_some_and(|(shown, row)| {
            row > 0 && shown.notes[row].is_ok() && shown.changes[row] && !self.task.running()
        });
        let footer = Footer {
            cancel: "Close",
            primary: if self.tab == 0 { "Apply selected option" } else { "" },
            enabled: ready && ed.world.selection.is_some(),
            ..Footer::default()
        };
        match footer.show(ui) {
            Pressed::Primary => self.apply(ed),
            Pressed::Cancel => return false,
            _ => {}
        }
        stays && !self.applied.get()
    }
    fn closed(&mut self, ed: &mut Editor) {
        DRAWINGS.iter().for_each(|name| drop(ed.previews.remove(name)));
        model::hide(ed);
        ed.second = None;
    }
}

fn row_name(i: usize) -> &'static str {
    ["current", "option1", "option2", "option3"][i]
}
/// The heads of pages, one of which is open.
fn tabs(ui: &mut Ui, names: &[&str], chosen: &mut usize) {
    let (_, bar) = ui.allocate_space(vec2(ui.available_width(), 34.0));
    let id = ui.scope_id().with("analysisTabs");
    ui.interact(bar, id, Sense::hover()).named("analysisTabs");
    ui.painter().rect_filled(Rect::from_min_max(pos2(bar.min.x, bar.max.y - 2.0), bar.max), 0.0, theme::LINE);
    let mut x = bar.min.x;
    for (i, name) in names.iter().enumerate() {
        let galley = ui.painter().layout_no_wrap((*name).to_owned(), font(13.0, 550), theme::MUTED);
        let place = Rect::from_min_size(pos2(x, bar.min.y), vec2(galley.size().x + 30.0, bar.height()));
        let r = ui.interact(place, id.with(i), Sense::click()).named(name);
        let on = *chosen == i;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *name));
        if r.has_focus() {
            let sideways = EventFilter { horizontal_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, sideways));
            let step = ui.input_mut(|i| {
                i.count_and_consume_key(Modifiers::NONE, Key::ArrowRight) as i32
                    - i.count_and_consume_key(Modifiers::NONE, Key::ArrowLeft) as i32
            });
            let to = (i as i32 + step).clamp(0, names.len() as i32 - 1) as usize;
            if to != i {
                *chosen = to;
                ui.memory_mut(|m| m.request_focus(id.with(to)));
            }
        }
        if r.clicked() {
            *chosen = i;
        }
        let (fill, under, color) = match (on, r.hovered()) {
            (true, _) => (theme::rgb(0x0021_3332), theme::CHECK, theme::rgb(0x82_eb_cd)),
            (_, true) => (theme::rgb(0x2a_30_38), theme::LINE, theme::TEXT),
            _ => (theme::WINDOW, theme::LINE, theme::rgb(0xbd_c7_d4)),
        };
        ui.painter().rect_filled(place, egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, fill);
        let base = Rect::from_min_max(pos2(place.min.x, place.max.y - 2.0), place.max);
        ui.painter().rect_filled(base, 0.0, under);
        if r.has_focus() {
            let edge = Stroke::new(1.0, theme::FOCUS);
            ui.painter().rect_stroke(place.shrink(1.0), 5.0, edge, StrokeKind::Inside);
        }
        ui.painter().galley_with_override_text_color(place.center() - galley.size() / 2.0, galley, color);
        x = place.max.x + 2.0;
    }
}

/// The outlines from the front and from the side: gray for the current design, mint for the
/// proposal.
fn profile(ui: &mut Ui, before: &Estimate, after: &Estimate) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, theme::LIST);
    let peak = before.peak.max(after.peak).max(1) as f32;
    let half = (rect.width() - 34.0) / 2.0;
    for (i, name) in ["Front", "Side"].into_iter().enumerate() {
        let left = rect.min.x + 10.0 + (half + 14.0) * i as f32;
        let at = pos2(left, rect.min.y + 11.0);
        line(ui, at, Align2::LEFT_CENTER, name, font(12.0, 400), theme::MUTED, half);
        for (e, color) in [(before, theme::rgb(0x9a_a2_ac)), (after, theme::ACCENT)] {
            let heights = if i == 0 { &e.front } else { &e.side };
            let step = half / heights.len().max(1) as f32;
            let points = heights.iter().enumerate().flat_map(|(j, h)| {
                let y = rect.max.y - 6.0 - 32.0 * *h as f32 / peak;
                [pos2(left + step * j as f32, y), pos2(left + step * (j + 1) as f32, y)]
            });
            ui.painter().line(points.collect(), Stroke::new(2.0, color));
        }
    }
    tip(r, "Front and side outlines. Gray shows the current design. Mint shows the proposal.")
        .named("optionProfile");
}
