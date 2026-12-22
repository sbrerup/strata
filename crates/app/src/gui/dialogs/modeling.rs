//! "Profiles, paths and grading": a cross-section that follows a line of points, or grades the ground
//! along it. Saved paths can be opened again, and paths that are linked to them follow.

pub(in crate::gui) mod live;
mod pads;

use self::live::{Ahead, Blocks, Effect, End, Ghosts, Live, Scenery, whole};
use self::pads::{Footprint, MapPad, ProfilePad};
use crate::gui::controls::{Number, caption, check_with, combo, field, text_area, tiny};
use crate::gui::dialog::{Dialog, Pressed};
use crate::gui::editor::Editor;
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line, tip};
use egui::{Align2, CursorIcon, Popup, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use glam::DVec3;
use std::sync::Arc;
use strata_build::paths::{self, EndChoice, Joint, MAX_SIDE, Path, Plan, Preset, Route};
use strata_core::{Id, Pos};
use strata_edit::{MINT, Mark, Outline};

const LEFT: f32 = 396.0;
const GAP: f32 = 18.0;
const NAME: usize = 80;

struct Paths {
    saved: Arc<paths::Paths>,
    /// "New path", then the names of the saved ones.
    names: Vec<String>,
    /// The entry of that list, and the one that is loaded.
    chosen: usize,
    opened: usize,
    wish: Wish,
    text: String,
    /// The preset that did not work, and what was drawn at that time.
    refused: Option<(Path, String)>,
    /// Both ends stay where they are while this is on and the route has abutments.
    fixed: bool,
    brush: Id,
    brushes: Blocks,
    fills: Blocks,
    preset: usize,
    ends: Ends,
    live: Live<Wish, Swept>,
    ahead: Ahead,
    profile: ProfilePad,
    map: MapPad,
    scenery: Scenery,
    keep: bool,
}
#[derive(Clone, PartialEq)]
struct Wish {
    path: Path,
    /// Why this path cannot be planned: points that cannot be read, or a preset that did not fit.
    trouble: String,
}
/// What both ends can follow. The list is only made again when an end changes.
#[derive(Default)]
struct Ends {
    of: Option<(String, [Option<Joint>; 2])>,
    choices: [Vec<EndChoice>; 2],
}
struct Swept {
    plan: Arc<Plan>,
    ghosts: Ghosts,
    footprint: Footprint,
}
impl Effect for Swept {
    fn consent(&self) -> Option<&str> {
        self.plan.needs_consent().then(|| self.plan.consent_label())
    }
    /// A path can also be saved for its settings.
    fn any(&self) -> bool {
        true
    }
}
pub fn open(ed: &mut Editor) {
    // Saved paths list all of their blocks, so reading them takes a moment.
    let w = ed.world.snapshot();
    let read = move || paths::saved(&w);
    ed.later(read, |ed, saved| {
        let saved = match saved {
            Ok(saved) => Arc::new(saved),
            Err(e) => return ed.warn(e.0),
        };
        let brush = ed.tools.settings.selected;
        let path = Path::draft(&ed.world, ed.tools.planes.origin, brush);
        let names = saved.values().map(|p| p.name.clone());
        ed.show_dialog(Paths {
            names: std::iter::once("New path".into()).chain(names).collect(),
            saved,
            chosen: 0,
            opened: 0,
            text: paths::points_text(&path.points),
            refused: None,
            fixed: false,
            brush,
            brushes: Blocks::new(ed, brush),
            fills: Blocks::new(ed, path.fill),
            preset: path.preset() as usize,
            wish: Wish { path, trouble: String::new() },
            ends: Ends::default(),
            live: Live::default(),
            ahead: Ahead::default(),
            profile: ProfilePad::default(),
            map: MapPad::default(),
            scenery: Scenery::new(ed),
            keep: false,
        });
    });
}

impl Paths {
    /// Another entry of the list: a saved path, or a new one.
    fn load(&mut self, ed: &Editor) {
        self.opened = self.chosen;
        let saved = self.chosen.checked_sub(1).and_then(|i| self.saved.values().nth(i));
        let path =
            saved.cloned().unwrap_or_else(|| Path::draft(&ed.world, ed.tools.planes.origin, self.brush));
        self.text = paths::points_text(&path.points);
        self.fixed = path.abutments.is_some();
        self.preset = path.preset() as usize;
        self.wish = Wish { path, trouble: String::new() };
        self.refused = None;
        self.map.rest();
    }
    /// The first row: which path, its name, and what it does. True to detach it.
    fn head(&mut self, ui: &mut Ui, ed: &Editor) -> bool {
        let mut detach = false;
        ui.horizontal(|ui| {
            combo(ui, "modelSaved", &mut self.chosen, &self.names, 190.0);
            if self.chosen != self.opened {
                self.load(ed);
            }
            let path = &mut self.wish.path;
            let label = paths::detach_label(&self.saved, &path.uid);
            let button = Button {
                text: &label,
                name: "detachModel",
                kind: Kind::Boxed,
                enabled: self.opened > 0,
                tip: "Keep the blocks and remove this editable path. This can be undone.",
                ..Button::default()
            };
            let last = button.width(ui) + 24.0;
            let room = ui.available_width() - last - 140.0 - 2.0 * ui.spacing().item_spacing.x;
            field(ui, "modelName", &mut path.name, "Name this path", room);
            if let Some((end, _)) = path.name.char_indices().nth(NAME) {
                path.name.truncate(end);
            }
            detach = button.wide(ui, last).clicked();
            let mut mode = usize::from(path.grade);
            combo(ui, "modelMode", &mut mode, &["Sweep profile", "Grade terrain"], 140.0);
            path.grade = mode == 1;
        });
        detach
    }
    fn left(&mut self, ui: &mut Ui, ed: &Editor) {
        let page = ui.max_rect();
        ui.horizontal(|ui| {
            self.brushes.show(ed, ui, "modelBrush", 168.0, &mut self.brush);
            combo(ui, "modelPreset", &mut self.preset, &Preset::ALL.map(Preset::label), 122.0);
            let button = Button {
                text: "Use preset",
                name: "modelReset",
                kind: Kind::Boxed,
                tip: "Selection slice copies block states from the first vertical slice on the wider axis. \
                      Attached data stays at the source.",
                ..Button::default()
            };
            if button.wide(ui, LEFT - 168.0 - 122.0 - 16.0).clicked() {
                let used = self.wish.path.use_preset(Preset::ALL[self.preset], self.brush, &ed.world);
                self.refused = used.err().map(|e| (self.wish.path.clone(), e.0));
            }
        });
        let path = &mut self.wish.path;
        let row = HEIGHT + 8.0;
        let below = |grade: bool, route: Route| {
            let supported = !grade && matches!(route, Route::Bridge | Route::Aqueduct);
            let rows = 2 + usize::from(supported) + usize::from(supported || grade);
            let notes = 1 + usize::from(route != Route::Free) + usize::from(grade);
            rows as f32 * row + notes as f32 * 38.0 + if route == Route::Road { 28.0 } else { 0.0 }
        };
        // With enough room the pad keeps its size while other fields come and go.
        let room = page.max.y - ui.cursor().min.y;
        let steady = room - below(true, Route::Road);
        let high = if steady >= 150.0 { steady } else { room - below(path.grade, path.route) };
        self.profile.show(ui, ed, path, self.brush, vec2(LEFT, high.max(80.0)));
        tiny(
            ui,
            "Draw the cross-section with the active block. Right-click to erase. The center column follows \
             the path.",
        );
        ui.horizontal(|ui| {
            let size = |before, name| Number { before, width: 124.0, ..Number::whole(name, 1..=MAX_SIDE) };
            let (mut width, mut height) = (path.width, path.height);
            whole(ui, size("Width  ", "modelWidth"), &mut width, None);
            whole(ui, size("Height  ", "modelHeight"), &mut height, None);
            if (width, height) != (path.width, path.height) {
                path.resize(width, height);
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(5.0);
                let hint = "Rotate directional blocks to the nearest cardinal heading. The initial profile faces \
                            along +Z.";
                check_with(ui, &mut path.turn, "Turn blocks", hint).named("modelFollow");
            });
        });
        ui.horizontal(|ui| {
            let mut route = path.route as usize;
            combo(ui, "modelRoute", &mut route, &Route::ALL.map(Route::label), LEFT - 152.0);
            path.route = Route::ALL[route];
            let walked = matches!(path.route, Route::Road | Route::Railway | Route::Bridge | Route::Tunnel);
            if walked {
                let number =
                    Number { before: "Headroom  ", width: 144.0, ..Number::whole("modelClearance", 2..=12) };
                whole(ui, number, &mut path.headroom, None);
            }
        });
        if path.route != Route::Free {
            tiny(ui, path.route_note()).named("modelRouteNote");
        }
        if path.route == Route::Road {
            let label = "Stone brick stairs on rising centerline";
            check_with(ui, &mut path.stairs, label, "").named("modelSteps");
        }
        if path.supported() {
            ui.horizontal(|ui| {
                let bays = Number {
                    before: "Bays  ",
                    zero: "Piers every 8",
                    width: 144.0,
                    ..Number::whole("modelBays", 0..=4096)
                };
                whole(ui, bays, &mut path.bays, None);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.add_space(5.0);
                    let hint = "Pin both endpoints at their current coordinates while editing the deck.";
                    check_with(ui, &mut self.fixed, "Fix abutments", hint).named("modelFixed");
                });
            });
            path.fix_abutments(self.fixed);
        } else {
            path.abutments = None;
        }
        if path.grade || path.supported() {
            ui.horizontal(|ui| {
                let numbers = if path.grade { 2.0 } else { 1.0 };
                self.fills.show(ed, ui, "modelFill", LEFT - 104.0 * numbers, &mut path.fill);
                let deep = |before, name| Number { before, width: 96.0, ..Number::whole(name, 0..=64) };
                whole(ui, deep("Fill  ", "modelDepth"), &mut path.depth, None);
                if path.grade {
                    whole(ui, deep("Cut  ", "modelCut"), &mut path.cut, None);
                }
            });
        }
        if path.grade {
            tiny(
                ui,
                "Grade uses the first painted cell in each column. Fill down to solid ground and clear the \
                 chosen height above.",
            );
        }
    }
    fn right(&mut self, ui: &mut Ui, ed: &Editor) {
        let page = ui.max_rect();
        let path = &mut self.wish.path;
        ui.horizontal(|ui| {
            caption(ui, "Path  ·  X, Y, Z", ui.available_width() - 270.0);
            ui.vertical(|ui| {
                ui.set_width(122.0);
                ui.add_space(5.0);
                check_with(ui, &mut path.smooth, "Smooth bends", "").named("modelSmooth");
            });
            let raise = Number { before: "Raise  ", width: 132.0, ..Number::whole("modelLift", -512..=512) };
            whole(ui, raise, &mut path.raise, None);
        });
        let high = if page.height() > 440.0 { 92.0 } else { 80.0 };
        text_area(ui, "modelPath", &mut self.text, "0, 0, 0", vec2(page.width(), high));
        match paths::parse_points(&self.text) {
            Ok(points) => (path.points, self.wish.trouble) = (points, String::new()),
            Err(e) => self.wish.trouble = e.0,
        }
        let of = (path.uid.clone(), path.joints.clone());
        if self.ends.of.as_ref() != Some(&of) {
            self.ends.choices = [0, 1].map(|end| path.end_choices(end, &self.saved));
            self.ends.of = Some(of);
        }
        if self.ends.choices[0].len() > 1 {
            ui.horizontal(|ui| {
                let width = (page.width() - 8.0) / 2.0;
                for (end, name) in ["modelJoin", "modelJoinEnd"].into_iter().enumerate() {
                    let choices = &self.ends.choices[end];
                    if let Some(i) = end_list(ui, name, choices, width) {
                        path.choose_end(end, &choices[i]);
                        self.text = paths::points_text(&path.points);
                        self.wish.trouble.clear();
                    }
                }
            });
        }
        let map = vec2(page.width(), (page.max.y - ui.cursor().min.y - 38.0).max(80.0));
        let footprint = self.live.shown.as_ref().map(|s| &s.footprint);
        let still = ed.tools.settings.reduce_motion;
        if self.map.show(ui, &mut path.points, footprint, map, still) {
            self.text = paths::points_text(&path.points);
            self.wish.trouble.clear();
        }
        tiny(
            ui,
            "Click to add points, drag to move or right-click to remove. Set heights above. Green adds, blue \
             revises, amber replaces and red marks warnings or skipped cells.",
        );
        if let Some((_, trouble)) = self.refused.as_ref().filter(|(at, _)| at == path) {
            self.wish.trouble.clone_from(trouble);
        } else {
            self.refused = None;
        }
    }
    /// The plan moves ends that are linked or pinned, and the fields show where to.
    fn adopt(&mut self) {
        let (Some(shown), path) = (&self.live.shown, &mut self.wish.path) else { return };
        let planned = &shown.plan.path;
        if (&planned.points, &planned.joints) != (&path.points, &path.joints) {
            path.points.clone_from(&planned.points);
            path.joints.clone_from(&planned.joints);
            self.text = paths::points_text(&path.points);
            self.live.agree_on(&self.wish);
        }
    }
}
/// The line through the points, over the ground in the view.
fn way(path: &Path) -> impl Iterator<Item = Mark> + use<> {
    let on = |p: &Pos| p.as_dvec3() + DVec3::new(0.5, f64::from(path.raise) + 1.05, 0.5);
    let points: Vec<_> = path.points.iter().map(on).collect();
    let line = |i: usize| Outline::Line(points[i], points[i + 1]);
    let lines: Vec<_> = (1..points.len()).map(|i| line(i - 1)).collect();
    lines.into_iter().map(|outline| Mark { outline, color: MINT, fill: 0.0, opacity: 1.0 })
}
/// A list whose entries are longer than its field: the points of all other paths. Gives the
/// entry that was chosen.
fn end_list(ui: &mut Ui, name: &str, choices: &[EndChoice], width: f32) -> Option<usize> {
    const ROW: f32 = 28.0;
    const WIDE: f32 = 420.0;
    let at = choices.iter().position(|c| c.selected).unwrap_or(0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::click());
    let popup = Popup::default_response_id(&response);
    let open = Popup::is_id_open(ui.ctx(), popup);
    let fill = if response.hovered() || open { theme::CONTROL_HOVER } else { theme::CONTROL };
    let edge = if response.has_focus() { theme::FOCUS } else { theme::CONTROL_LINE };
    ui.painter().rect(rect, 6.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let text = |i: usize| choices.get(i).map_or("", |c| c.label.as_str());
    let place = rect.left_center() + vec2(10.0, 0.0);
    line(ui, place, Align2::LEFT_CENTER, text(at), font(13.0, 400), theme::TEXT, width - 36.0);
    icons::paint(ui, Icon::Down, rect.right_center() - vec2(14.0, 0.0), 12.0, theme::rgb(0xad_ba_c9));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let list = Popup::menu(&response).width(WIDE).show(|ui| {
        ui.set_min_width(WIDE);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut picked = None;
        let area = egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]);
        area.show_rows(ui, ROW, choices.len(), |ui, seen| {
            for i in seen {
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                if i == at || r.hovered() {
                    let fill = if i == at { theme::ROW_ON } else { theme::MENU_HOVER };
                    ui.painter().rect_filled(rect, 4.0, fill);
                }
                let color = if i == at { theme::ROW_ON_TEXT } else { theme::TEXT };
                let place = rect.left_center() + vec2(9.0, 0.0);
                line(ui, place, Align2::LEFT_CENTER, text(i), font(13.0, 400), color, rect.width() - 16.0);
                if r.on_hover_cursor(CursorIcon::PointingHand).named(text(i)).clicked() {
                    picked = Some(i);
                    ui.close();
                }
            }
        });
        picked
    });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, text(at)));
    tip(response, "Snap once copies a point. Link follows the saved path across grade edits.").named(name);
    list.and_then(|l| l.inner)
}
impl Dialog for Paths {
    fn id(&self) -> &'static str {
        "modelDialog"
    }
    fn title(&self) -> String {
        "Profiles, paths and grading".into()
    }
    fn size(&self) -> Vec2 {
        vec2(LEFT + GAP + 490.0 + 36.0, 690.0)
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
        let detach = self.head(ui, ed);
        let label = if self.opened > 0 { "Update path" } else { "Create path" };
        let lines = if ui.available_height() > 560.0 { 4 } else { 3 };
        let end = End { names: ["modelSummary", "modelReplace"], lines, left: &[], primary: label };
        let page = ui.available_rect_before_wrap();
        let page = Rect::from_min_max(page.min + vec2(0.0, 2.0), page.max - vec2(0.0, end.height()));
        let left = Rect::from_min_max(page.min, pos2(page.min.x + LEFT, page.max.y));
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt("profile"), |ui| self.left(ui, ed));
        let right = Rect::from_min_max(pos2(left.max.x + GAP, page.min.y), page.max);
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("path"), |ui| self.right(ui, ed));
        ui.advance_cursor_after_rect(page);

        let (survey, saved) = (ed.tools.survey().cloned(), self.saved.clone());
        let arrived = self.live.follow(ed, &self.wish, move |w, look, wish| {
            if !wish.trouble.is_empty() {
                strata_core::fail!("{}", wish.trouble);
            }
            let plan = paths::plan(w, survey.as_deref(), &saved, &wish.path)?;
            let ghosts = Ghosts::of(w, survey.as_deref(), look, &plan.writes).point(plan.first);
            let mut ghosts = ghosts.point(plan.caution);
            ghosts.marks.extend(way(&plan.path));
            Ok(Swept { footprint: Footprint::of(&plan.footprint), ghosts, plan: plan.into() })
        });
        if arrived && self.live.problem.is_empty() {
            if !self.live.waiting() {
                self.adopt();
            }
            if let Some(shown) = &self.live.shown {
                self.map.set(ui, &shown.footprint);
                shown.ghosts.show(ui, ed);
                self.scenery.look_at(ui, ed, shown.plan.extent);
                self.ahead.start(ed, (&shown.plan, !self.live.waiting()), paths::apply);
            }
        }
        let summary = self.live.shown.as_ref().map(|s| s.plan.summary()).unwrap_or_default();
        let pressed = end.show(ui, &mut self.live, &summary);
        if detach {
            let uid = self.wish.path.uid.clone();
            self.live.applied.apply(ed, "Detach path", false, |w| {
                paths::detach(w, &uid);
                Ok(())
            });
        }
        if self.live.pressed(pressed == Pressed::Primary)
            && let Some(shown) = &self.live.shown
        {
            self.keep = true;
            self.live.applied.apply(ed, label, true, |w| self.ahead.apply(w, &shown.plan, paths::apply));
        }
        pressed != Pressed::Cancel && !self.live.applied.yet()
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.scenery.close(ed, self.keep && self.live.applied.yet());
    }
}
