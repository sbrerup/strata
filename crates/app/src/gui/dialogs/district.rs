//! "Waterfront district": a quay with streets, houses and courtyards that follow the settings.
//! The plan shows from above and in the view, and the table says how each house is reached.

use super::alternatives::route::show_route;
use super::modeling::live::{Ahead, Effect, End, Ghosts, Live, Map, Scenery, chart, whole};
use super::site::list::{List, says, text};
use super::site::model::mark;
use crate::gui::controls::{Number, caption, check_with, combo, note, tiny};
use crate::gui::dialog::{Dialog, Pressed};
use crate::gui::editor::Editor;

use crate::gui::theme;
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, tip};
use egui::{Color32, ColorImage, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};
use glam::DVec3;
use std::sync::Arc;
use strata_build::district::{self, District, Impact, Plan, Settings, plot_name};
use strata_build::walk::WalkOptions;
use strata_core::coords;
use strata_edit::{MINT, Mark, Outline};

const LABEL: &str = "Waterfront district";
const FORM: f32 = 304.0;
const MAP: Vec2 = vec2(216.0, 158.0);
const REACH: i32 = 30_000_000;
const DETACH: [(&str, &str); 1] =
    [("Detach", "Keep the blocks and remove district controls. You can undo this edit.")];

struct Waterfront {
    /// The saved district that is being revised.
    before: Option<Arc<District>>,
    wish: Wish,
    /// The entry of the landmark list: keep all of them, or unlock one.
    unlock: usize,
    protect: bool,
    live: Live<Wish, Planned>,
    ahead: Ahead,
    chosen: Option<usize>,
    /// The first house comes to the top of the table before it shows.
    placed: bool,
    map: Map,
    scenery: Scenery,
    /// The view stays where a route or the finished district was framed.
    keep: bool,
}
/// Everything the plan depends on.
#[derive(Clone, PartialEq)]
struct Wish {
    settings: Settings,
    /// Can be even while it is typed.
    street: i32,
    walk: [bool; 2],
}
struct Planned {
    plan: Arc<Plan>,
    ghosts: Ghosts,
    map: Arc<ColorImage>,
}
impl Effect for Planned {
    fn consent(&self) -> Option<&str> {
        self.plan.needs_consent().then(|| self.plan.consent_label())
    }
    /// Without any block to change, applying still saves the settings.
    fn any(&self) -> bool {
        true
    }
}
pub fn open(ed: &mut Editor) {
    // Reading a saved district takes a moment, because it lists all of its blocks.
    let w = ed.world.snapshot();
    let read = move || district::saved(&w);
    ed.later(read, |ed, saved| {
        let before = match saved {
            Ok(before) => before.map(Arc::new),
            Err(e) => return ed.warn(e.0),
        };
        let start = || ed.world.selection.map_or(ed.tools.planes.origin, |s| s.lo);
        let settings = before.as_ref().map_or_else(
            || Settings { origin: start(), ..Settings::default() },
            |before| before.settings.clone(),
        );
        ed.show_dialog(Waterfront {
            before,
            wish: Wish { street: settings.street(), settings, walk: [true; 2] },
            unlock: 0,
            protect: false,
            live: Live::default(),
            ahead: Ahead::default(),
            chosen: None,
            placed: false,
            map: Map::default(),
            scenery: Scenery::new(ed),
            keep: false,
        });
    });
}

impl Waterfront {
    fn places(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            caption(ui, "Quay origin", 82.0);
            let width = ((ui.available_width() - 4.0 * ui.spacing().item_spacing.x) / 5.0).floor();
            let s = &mut self.wish.settings;
            ui.add_enabled_ui(self.before.is_none(), |ui| {
                let names = [("X  ", "districtX"), ("Y  ", "districtY"), ("Z  ", "districtZ")];
                for (axis, (before, name)) in names.into_iter().enumerate() {
                    let field = Number { before, width, ..Number::whole(name, -REACH..=REACH) };
                    whole(ui, field, &mut s.origin[axis], None);
                }
            });
            for (before, name, value, most) in [
                ("Plots  ", "districtColumns", &mut s.columns, 12),
                ("Rows  ", "districtRows", &mut s.rows, 5),
            ] {
                whole(ui, Number { before, width, ..Number::whole(name, 1..=most) }, value, None);
            }
        });
    }
    fn form(&mut self, ui: &mut Ui, ed: &Editor) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let s = &mut self.wish.settings;
        let pair = |ui: &mut Ui, fields: [(&str, &str, &mut i32, i32, i32); 2]| {
            ui.horizontal(|ui| {
                for (before, name, value, lo, hi) in fields {
                    let step = if name == "districtWidth" { 2.0 } else { 1.0 };
                    let width = (FORM - 8.0) / 2.0;
                    let field = Number { before, width, step, ..Number::whole(name, lo..=hi) };
                    whole(ui, field, value, None);
                }
            });
        };
        pair(
            ui,
            [
                ("Quay lift  ", "districtRaise", &mut s.raise, -4, 8),
                ("Street width  ", "districtWidth", &mut self.wish.street, 3, 11),
            ],
        );
        pair(
            ui,
            [
                ("Rise per row  ", "districtRise", &mut s.rise, 0, 4),
                ("Fill depth  ", "districtDepth", &mut s.depth, 1, 16),
            ],
        );
        pair(
            ui,
            [
                ("House floors  ", "districtFloors", &mut s.floors, 1, 4),
                ("Floor limit  ", "districtLimit", &mut s.limit, 1, 4),
            ],
        );
        let field = Number { width: FORM, ..Number::whole("districtSetback", 1..=4) };
        whole(ui, Number { before: "Front setback  ", ..field }, &mut s.setback, None);
        for (title, name, items, value) in [
            ("Main street", "districtRoute", &district::ROUTES[..], &mut s.route),
            ("Courtyards", "districtPlanting", &district::PLANTINGS[..], &mut s.planting),
            ("Roof", "districtRoof", &district::ROOFS[..], &mut s.roof),
        ] {
            ui.horizontal(|ui| {
                caption(ui, title, 92.0);
                let mut chosen = *value as usize;
                combo(ui, name, &mut chosen, items, FORM - 100.0);
                *value = chosen as i32;
            });
        }
        ui.add_space(2.0);
        ui.add_enabled_ui(self.before.is_none(), |ui| {
            check_with(ui, &mut s.gate, "Fixed historic gatehouse", "").named("districtGate");
        });
        let saved = self.before.as_ref().map_or(&[][..], |before| &before.settings.landmarks);
        let room = saved.len() < district::MAX_LANDMARKS;
        ui.add_enabled_ui(ed.world.selection.is_some() && room, |ui| {
            check_with(ui, &mut self.protect, "Protect current selection", "").named("districtProtect");
        });
        if !saved.is_empty() {
            let unlock = saved.iter().map(|b| format!("Unlock {}", coords(b.lo, ", ")));
            let items: Vec<_> = std::iter::once("Preserve all landmarks".into()).chain(unlock).collect();
            combo(ui, "districtLandmarks", &mut self.unlock, &items, FORM);
        }
        let mut landmarks = saved.to_vec();
        if let Some(i) = self.unlock.checked_sub(1).filter(|i| *i < landmarks.len()) {
            landmarks.remove(i);
        }
        if let Some(area) = ed.world.selection.filter(|area| self.protect && !landmarks.contains(area)) {
            landmarks.push(area);
        }
        s.landmarks = landmarks;
        tiny(
            ui,
            "The quay runs east. Rows climb south. Uncheck a plot for a courtyard. Auto uses the House floors \
             setting.",
        );
    }
    /// The plan from above, with the way to the chosen house.
    fn picture(&mut self, ui: &mut Ui) {
        let (field, place) = self.map.show(ui, "districtMap", MAP, Sense::hover());
        // The gatehouse is always on the other side.
        let plate = Rect::from_min_size(field.rect.right_top() + vec2(-34.0, 5.0), vec2(29.0, 18.0));
        ui.painter().rect_filled(plate, 4.0, theme::FIELD.gamma_multiply(0.8));
        let font = theme::font(12.0, 550);
        ui.painter().text(plate.center(), egui::Align2::CENTER_CENTER, "↑ N", font, theme::BRIGHT);
        let Some(plan) = self.live.shown.as_ref().map(|s| &s.plan) else { return };
        let Some(impact) = self.chosen.and_then(|i| plan.impacts.get(i)) else { return };
        let zoom = place.size() / vec2(plan.map.width.max(1) as f32, plan.map.height.max(1) as f32);
        let on = |p| {
            let (x, z) = plan.pixel(p);
            place.min + vec2(x as f32 + 0.5, z as f32 + 0.5) * zoom
        };
        let painter = ui.painter_at(field.rect);
        let way: Vec<Pos2> = impact.access.path.iter().map(|p| on(*p)).collect();
        for (wide, color) in [(4.0, 0x15_5f_53), (2.0, 0x8a_ff_dc)] {
            painter.line(way.clone(), Stroke::new(wide, theme::rgb(color)));
        }
        if let Some(p) = impact.access.obstacle {
            painter.circle(on(p), 4.0, theme::rgb(0xe2_4c_42), Stroke::new(1.0, Color32::WHITE));
        }
        painter.circle_stroke(on(impact.at), 7.0, Stroke::new(3.0, theme::rgb(0x18_20_28)));
        painter.circle_stroke(on(impact.at), 7.0, Stroke::new(1.5, Color32::WHITE));
    }
    /// Beside the map: how routes are found, and the one of the chosen row. True when it is to
    /// be shown in the model.
    fn access(&mut self, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            let [doors, ladders] = &mut self.wish.walk;
            check_with(ui, doors, "Open wooden doors", "").named("districtDoors");
            ui.add_space(14.0);
            check_with(ui, ladders, "Use ladders", "").named("districtLadders");
        });
        tiny(
            ui,
            "Purple marks preserved cells. Red marks replacements and obstructions. Select a row to trace the \
             proposed access.",
        );
        let ready = self.live.problem.is_empty();
        let impact = self.impact().filter(|_| ready);
        let status = impact.map(Impact::status).unwrap_or_default();
        let blocked = impact.is_some_and(|i| i.interior() == "Blocked");
        let room = Rect::from_min_max(ui.cursor().min, ui.max_rect().max - vec2(0.0, HEIGHT + 6.0));
        let mut words = ui.new_child(UiBuilder::new().max_rect(room));
        words.set_clip_rect(room);
        // Coordinates stay on one line.
        let shown = status.replace(", ", ",\u{a0}");
        let label = note(&mut words, &shown, if blocked { theme::PROBLEM } else { theme::TEXT });
        says(label, "districtAccess", &status);
        let trace = Button {
            text: "Trace in model",
            name: "districtTrace",
            kind: Kind::Boxed,
            enabled: impact.is_some_and(|i| i.base.is_some()),
            tip: "Close this preview and show the proposed route over the current design without applying \
                  changes.",
            ..Button::default()
        };
        let corner = pos2(room.min.x, room.max.y + 6.0);
        trace.show(ui, Rect::from_min_size(corner, vec2(132.0, HEIGHT))).clicked()
    }
    fn impact(&self) -> Option<&Impact> {
        self.live.shown.as_ref()?.plan.impacts.get(self.chosen?)
    }
    fn table(&mut self, ui: &mut Ui, size: Vec2) {
        let Some(plan) = self.live.shown.as_ref().map(|s| &s.plan) else {
            let (_, rect) = ui.allocate_space(size);
            ui.painter().rect_filled(rect, 6.0, theme::LIST);
            return;
        };
        let list = List {
            name: "districtTable",
            size,
            row: 28.0,
            count: plan.impacts.len(),
            columns: &[
                ("Plot", 96.0),
                ("Floors", 82.0),
                ("Entrance / crossing", 0.0),
                ("Base edits", 84.0),
                ("Exterior", 76.0),
                ("Interior", 86.0),
            ],
            keys: true,
            opens: false,
        };
        if !std::mem::replace(&mut self.placed, true) {
            let last = self.chosen.map(|i| i + ((size.y - 30.0) / 28.0) as usize - 1);
            let same = UiBuilder::new().max_rect(ui.available_rect_before_wrap()).scope_id(ui.scope_id());
            let mut unseen = ui.new_child(same.invisible());
            list.show(&mut unseen, &mut last.clone(), |_, _, _, _| ());
            ui.allocate_space(size);
            return;
        }
        let table = ui.scope_id().with(list.name);
        ui.ctx().accesskit_node_builder(table, |node| node.set_label("Plots and crossings"));
        let settings = &mut self.wish.settings;
        list.show(ui, &mut self.chosen, |ui, i, cells, color| {
            let impact = &plan.impacts[i];
            let place = plan.place(impact, self.before.as_deref());
            let mut name = cells[0];
            if let Some((row, column)) = impact.plot {
                let mut plot = settings.plot(row, column);
                let square =
                    Rect::from_center_size(cells[0].left_center() + vec2(16.0, 1.0), Vec2::splat(20.0));
                name.min.x = square.max.x - 4.0;
                let floors = format!("districtPlot{}", Settings::plot_key(row, column));
                ui.scope_builder(UiBuilder::new().max_rect(square).id_salt(i), |ui| {
                    check_with(ui, &mut plot.build, "", "").named(&format!("build {}", impact.name));
                });
                let small = Rect::from_center_size(cells[1].center(), vec2(74.0, 24.0));
                let field = Number { zero: "Auto", ..Number::whole(&floors, 0..=4) };
                ui.scope(|ui| {
                    // Else the text takes the height of a usual field and hangs below this one.
                    ui.spacing_mut().interact_size.y = small.height() - 2.0;
                    whole(ui, field, &mut plot.floors, Some(small));
                });
                set_plot(settings, row, column, plot);
            }
            text(ui, name, &impact.name, 400, color);
            text(ui, cells[2], &place, 400, color);
            if place.chars().count() > 22 {
                // Far from the origin the coordinates do not fit.
                let cell = ui.interact(cells[2], ui.scope_id().with(("place", i)), Sense::hover());
                tip(cell, &place);
            }
            text(ui, cells[3], &impact.base_edits.to_string(), 400, color);
            let (exterior, interior) = (impact.exterior(), impact.interior());
            let warn = |bad: bool| if bad { theme::PROBLEM } else { color };
            text(ui, cells[4], &exterior, 400, warn(impact.obstructed > 0));
            text(ui, cells[5], interior, 400, warn(interior == "Blocked"));
            let reason = ui.interact(cells[5], ui.scope_id().with(("access", i)), Sense::hover());
            let whole = [&impact.name, &place, &exterior, interior];
            says(tip(reason, &impact.access.reason), &format!("row {}", impact.name), &whole.join(" | "));
        });
    }
    /// The plot of the chosen row: what it is, and how it differs.
    fn plot(&mut self, ui: &mut Ui) {
        let at = self.impact().and_then(|i| i.plot);
        let settings = &mut self.wish.settings;
        ui.add_enabled_ui(at.is_some(), |ui| {
            ui.horizontal(|ui| {
                let (row, column) = at.unwrap_or_default();
                let mut plot = if at.is_some() { settings.plot(row, column) } else { Default::default() };
                caption(ui, &at.map_or("Plot".into(), |(r, c)| plot_name(r, c)), 40.0);
                let mut usage = plot.usage();
                if combo(ui, "districtUse", &mut usage, &district::USES, 150.0) {
                    plot.set_usage(usage);
                }
                let width = (ui.available_width() - 8.0) / 2.0;
                ui.add_enabled_ui(plot.build, |ui| {
                    for (before, name, value, word) in [
                        ("Setback  ", "districtPlotSetback", &mut plot.setback, "Setback · Auto"),
                        ("Limit  ", "districtPlotLimit", &mut plot.limit, "Limit · Auto"),
                    ] {
                        let field = Number { before, width, zero: word, ..Number::whole(name, 0..=4) };
                        whole(ui, field, value, None);
                    }
                });
                // The space bar works on the chosen row, as in any list with ticks.
                let free = ui.memory(|m| m.focused()).is_none() && !ui.ctx().any_popup_open();
                if free && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                    plot.build = !plot.build;
                }
                if at.is_some() {
                    set_plot(settings, row, column, plot);
                }
            });
        });
    }
    /// The chosen row in the view: its ground, and the way to it.
    fn marks(&self) -> Vec<Mark> {
        let mut out = self.live.shown.as_ref().map_or(Vec::new(), |s| s.ghosts.marks.clone());
        let Some(impact) = self.impact() else { return out };
        out.extend(impact.base.map(|base| mark(base, MINT, 0.0)));
        let feet = |p: strata_core::Pos| p.as_dvec3() + DVec3::new(0.5, 0.15, 0.5);
        out.extend(impact.access.path.windows(2).map(|step| Mark {
            outline: Outline::Line(feet(step[0]), feet(step[1])),
            color: MINT,
            fill: 0.0,
            opacity: 1.0,
        }));
        out.extend(impact.access.obstacle.map(|p| mark(strata_core::Area::at(p), strata_edit::CORAL, 0.2)));
        out
    }
}
/// A plot like the others needs no entry of its own.
fn set_plot(settings: &mut Settings, row: i32, column: i32, plot: district::Plot) {
    let key = Settings::plot_key(row, column);
    if plot == Default::default() {
        settings.plots.remove(&key);
    } else {
        settings.plots.insert(key, plot);
    }
}
impl Dialog for Waterfront {
    fn id(&self) -> &'static str {
        "districtDialog"
    }
    fn title(&self) -> String {
        LABEL.into()
    }
    fn size(&self) -> Vec2 {
        vec2(948.0, 690.0)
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
        self.places(ui);
        let end = End {
            names: ["districtSummary", "districtReplace"],
            lines: 3,
            left: if self.before.is_some() { &DETACH } else { &[] },
            primary: if self.before.is_some() { "Update district" } else { "Create district" },
        };
        let page = ui.available_rect_before_wrap();
        let page = Rect::from_min_max(page.min + vec2(0.0, 2.0), page.max - vec2(0.0, end.height()));
        let left = Rect::from_min_max(page.min, pos2(page.min.x + FORM, page.max.y));
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("form"), |ui| self.form(ui, ed));
        let right = Rect::from_min_max(pos2(left.max.x + 16.0, page.min.y), page.max);
        let mut trace = false;
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("plan"), |ui| {
            let top = Rect::from_min_size(right.min, vec2(right.width(), MAP.y));
            ui.scope_builder(UiBuilder::new().max_rect(top).id_salt("map"), |ui| self.picture(ui));
            let beside = Rect::from_min_max(pos2(top.min.x + MAP.x + 12.0, top.min.y), top.max);
            ui.scope_builder(UiBuilder::new().max_rect(beside).id_salt("access"), |ui| {
                trace = self.access(ui);
            });
            ui.advance_cursor_after_rect(top);
            self.table(ui, vec2(right.width(), right.max.y - top.max.y - HEIGHT - 16.0));
            self.plot(ui);
        });
        ui.advance_cursor_after_rect(page);

        let (survey, before) = (ed.tools.survey().cloned(), self.before.clone());
        let arrived = self.live.follow(ed, &self.wish, move |w, look, wish| {
            let mut settings = wish.settings;
            settings.set_street(wish.street)?;
            let walk = WalkOptions { open_doors: wish.walk[0], ladders: wish.walk[1] };
            let plan = district::plan(w, survey.as_deref(), &settings, before.as_deref(), walk)?;
            let ghosts = Ghosts::of(w, survey.as_deref(), look, &plan.writes).point(plan.first);
            Ok(Planned { map: chart(&plan.map), plan: plan.into(), ghosts })
        });
        if let Some(shown) = self.live.shown.as_ref().filter(|_| arrived) {
            self.map.set(ui, &shown.map);
            // The first house, unless a row was chosen before.
            let chosen = self.chosen.filter(|i| *i < shown.plan.impacts.len());
            self.chosen = chosen.or_else(|| shown.plan.impacts.iter().position(|i| i.plot.is_some()));
            shown.ghosts.show(ui, ed);
            self.scenery.look_at(ui, ed, shown.plan.extent);
            self.ahead.start(ed, (&shown.plan, !self.live.waiting()), district::apply);
        }
        ed.marks.insert("plan", self.marks());

        let summary = self.live.shown.as_ref().map(|s| s.plan.summary()).unwrap_or_default();
        let pressed = end.show(ui, &mut self.live, &summary);
        if trace && let Some(way) = self.impact().map(|i| i.access.clone()) {
            self.scenery.close(ed, false);
            show_route(ed, ui.ctx(), &way);
            return false;
        }
        if pressed == Pressed::Left(0) {
            self.live.applied.apply(ed, "Detach district", false, |w| {
                district::detach(w);
                Ok(())
            });
        }
        if self.live.pressed(pressed == Pressed::Primary)
            && let Some(shown) = &self.live.shown
        {
            self.keep = true;
            self.live.applied.apply(ed, LABEL, true, |w| self.ahead.apply(w, &shown.plan, district::apply));
        }
        pressed != Pressed::Cancel && !self.live.applied.yet()
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.scenery.close(ed, self.keep && self.live.applied.yet());
    }
}
