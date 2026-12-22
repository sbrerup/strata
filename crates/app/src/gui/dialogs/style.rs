//! "Style library": palettes with an optional wall panel, the buildings made from them, and
//! later changes to both. A sample is shown in the dialog and the outcome in the view.

mod material;

use self::material::Materials;
use super::modeling::live::{Effect, End, Ghosts, Live, Scenery, changes, hide, small, whole};
use super::site::list::says;
use super::site::model::mark;
use crate::gui::controls::{Number, caption, check_with, combo, field, note, tiny};
use crate::gui::dialog::{Dialog, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use crate::gui::widgets::Name;
use egui::{Rect, Ui, UiBuilder, Vec2, pos2, vec2};
use strata_assets::Look;
use strata_build::style::{self, Action, Batch, Findings, Review, Settings, Shape};
use strata_core::number;
use strata_core::pattern::Stamp;
use strata_core::{Area, Pattern, Pos, Result, World};
use strata_edit::{CORAL, GOLD, MINT};
use strata_plan::checks::{Around, check_build};

const FORM: f32 = 452.0;
const SIDE: f32 = 270.0;
const CAPTION: f32 = 104.0;
const WIDE: f32 = FORM - CAPTION - 8.0;
/// The actions by their place in the list.
const ACTIONS: [&str; 4] = [style::SAVE, style::BUILD, style::REVISE, style::DETACH];
const SAVE: usize = 0;
const BUILD: usize = 1;
const REVISE: usize = 2;
const DETACH: usize = 3;

struct Style {
    action: usize,
    kit: usize,
    names: Vec<String>,
    /// The action and kit that the fields were filled for.
    filled: (usize, usize),
    settings: Settings,
    capture: bool,
    batch: Batch,
    materials: Materials,
    live: Live<Wish, Made>,
    scenery: Scenery,
    keep: bool,
}
#[derive(Clone, PartialEq)]
struct Wish {
    action: Action,
    /// Join fences, panes and walls, as the option in the editor says.
    join: bool,
}
struct Made {
    /// The whole project afterwards.
    world: World,
    review: Review,
    /// A build of its own for the picture.
    sample: World,
    ghosts: Ghosts,
    /// Where something happens.
    area: Area,
    changes: bool,
    /// Why it cannot stand there. The picture shows it all the same.
    trouble: String,
}
impl Effect for Made {
    fn consent(&self) -> Option<&str> {
        None
    }
    fn any(&self) -> bool {
        self.changes
    }
}
pub fn open(ed: &mut Editor) {
    let names: Vec<_> = style::kits(&ed.world).iter().map(|k| k.text("Name").to_owned()).collect();
    let action = if names.is_empty() { SAVE } else { BUILD };
    let mut dialog = Style {
        action,
        kit: 0,
        filled: (action, 0),
        settings: Settings::fresh(names.len()),
        names,
        capture: false,
        batch: Batch::opening(None, None, Pos::ZERO),
        materials: Materials::default(),
        live: Live::default(),
        scenery: Scenery::new(ed),
        keep: false,
    };
    dialog.fill(ed);
    ed.show_dialog(dialog);
}
/// What a building would have wrong if it stood alone.
fn standalone(w: &World, area: Area) -> Findings {
    let report = check_build(w, area, Around::Nothing, 0);
    let list = report.issues.into_iter().map(|i| style::Finding { at: i.at, id: i.id, reason: i.reason });
    Findings { total: report.count, list: list.collect() }
}
fn make(w: &World, look: &Look, wish: &Wish) -> Result<Made> {
    let ((world, review), trouble) =
        match (style::preview(w, &wish.action, wish.join, &standalone), &wish.action) {
            (Ok(made), _) => (made, String::new()),
            (Err(e), Action::Build { .. }) => {
                let free = World { extensions: w.extensions.clone(), ..World::default() };
                let Ok((_, review)) = style::preview(&free, &wish.action, wish.join, &standalone) else {
                    return Err(e);
                };
                ((w.snapshot(), review), e.0)
            }
            (Err(e), _) => return Err(e),
        };
    let writes = changes(w, &world);
    let mut area = Area::EMPTY;
    writes.keys().for_each(|p| area.add(*p));
    let mut ghosts = Ghosts::of(w, None, look, &writes);
    let mut pattern =
        Pattern { size: review.sample.size, blocks: review.sample.blocks.clone(), ..Pattern::default() };
    match (&wish.action, w.selection) {
        // What stands in the way is easier to see than to read.
        (Action::Build { batch, .. }, _) if !trouble.is_empty() => {
            area = Area::sized(batch.origin, batch.size);
            ghosts.marks.push(mark(area, CORAL, 0.0));
        }
        (Action::Build { .. }, _) => ghosts.marks.push(mark(area, MINT, 0.0)),
        (Action::Detach { .. }, Some(part)) => {
            area = part;
            pattern = Pattern::copy(w, part, false)?;
            ghosts.marks.push(mark(part, GOLD, 0.06));
        }
        (Action::Save { capture: true, .. } | Action::Revise { capture: true, .. }, Some(panel)) => {
            area.include(panel);
            ghosts.marks.push(mark(panel, GOLD, 0.06));
        }
        _ => {}
    }
    let mut sample = World::default();
    pattern.stamp(&mut sample, Pos::ZERO, Stamp::default())?;
    let changes = !writes.is_empty() || world.extensions != w.extensions;
    Ok(Made { review, sample, ghosts, area, changes, world, trouble })
}

impl Style {
    /// Fill the fields for another action or kit.
    fn fill(&mut self, ed: &Editor) {
        self.filled = (self.action, self.kit);
        let w = &ed.world;
        let kit = style::kits(w).get(self.kit).filter(|_| self.action != SAVE);
        self.settings = kit.map_or_else(|| Settings::fresh(self.names.len()), Settings::read);
        self.capture = self.action == SAVE && style::selection_is_panel(w);
        // Where something stands already, like the wall that was just captured or the last batch,
        // the next one starts beside it.
        let mut taken = false;
        w.selection.into_iter().for_each(|area| w.visit(area, |_, _| taken = true));
        let target = ed.tools.camera.target.floor().as_ivec3();
        self.batch = match w.selection.filter(|_| taken) {
            Some(area) => {
                let mut batch = Batch::opening(kit, None, area.lo);
                batch.origin.x = area.hi.x + 1 + batch.gap.max(1);
                batch
            }
            None => Batch::opening(kit, w.selection, target),
        };
        // The text of another action would be misleading below these fields.
        self.live.shown = None;
    }
    fn wish(&self, ed: &Editor) -> Wish {
        let (kit, settings, capture) = (self.kit, self.settings.clone(), self.capture);
        let action = match self.action {
            SAVE => Action::Save { settings, capture },
            BUILD => Action::Build { kit, batch: self.batch.clone() },
            REVISE => Action::Revise { kit, settings, capture },
            _ => Action::Detach { kit },
        };
        Wish { action, join: ed.tools.settings.connect }
    }
    fn palette(&mut self, ui: &mut Ui, ed: &Editor) {
        let row = |ui: &mut Ui, title: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                caption(ui, title, CAPTION);
                add(ui);
            });
        };
        let s = &mut self.settings;
        row(ui, "Name", &mut |ui| drop(field(ui, "styleName", &mut s.name, "", WIDE)));
        ui.horizontal(|ui| {
            ui.add_space(CAPTION + 8.0);
            let label = "Capture selection as a repeating wall panel";
            check_with(ui, &mut self.capture, label, "").named("captureBay");
        });
        for (role, text) in style::ROLES.into_iter().zip(&mut s.materials) {
            row(ui, role, &mut |ui| self.materials.show(ui, ed, role, text, WIDE));
        }
        row(ui, "Weathering", &mut |ui| {
            let amount = Number { after: "%", width: 72.0, ..Number::whole("styleAmount", 0..=100) };
            whole(ui, amount, &mut s.amount, None);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(5.0);
                check_with(ui, &mut s.weighted, "Favor low, exposed walls", "").named("styleWeighted");
            });
        });
        row(ui, "Local Y", &mut |ui| {
            let y = |name| Number { width: 68.0, ..Number::whole(name, 0..=127) };
            whole(ui, y("styleMinY"), &mut s.min_y, None);
            caption(ui, "to", 12.0);
            whole(ui, y("styleMaxY"), &mut s.max_y, None);
            caption(ui, "Min open faces", WIDE - 2.0 * 68.0 - 12.0 - 66.0 - 5.0 * 8.0 + 8.0);
            let faces = Number { zero: "Any", width: 66.0, ..Number::whole("styleMinFaces", 0..=6) };
            whole(ui, faces, &mut s.min_faces, None);
        });
        row(ui, "Next to", &mut |ui| {
            self.materials.optional(ui, ed, "styleAdjacent", &mut s.adjacent, WIDE, "Any material");
        });
    }
    fn layout(&mut self, ui: &mut Ui) {
        let b = &mut self.batch;
        let row = |ui: &mut Ui, title: &str, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                caption(ui, title, CAPTION);
                add(ui);
            });
        };
        row(ui, "Generator", &mut |ui| {
            let mut shape = b.shape as usize;
            combo(ui, "generator", &mut shape, &Shape::ALL.map(Shape::label), WIDE);
            b.shape = Shape::ALL[shape];
        });
        let third = (WIDE - 16.0) / 3.0;
        let axes =
            [("X ", "styleX", "styleSizeX"), ("Y ", "styleY", "styleSizeY"), ("Z ", "styleZ", "styleSizeZ")];
        row(ui, "Origin", &mut |ui| {
            for (i, (before, name, _)) in axes.into_iter().enumerate() {
                let range = -strata_core::LIMIT..=strata_core::LIMIT;
                let number = Number { before, width: third, ..Number::whole(name, range) };
                whole(ui, number, &mut b.origin[i], None);
            }
        });
        row(ui, "Dimensions", &mut |ui| {
            for (i, (before, _, name)) in axes.into_iter().enumerate() {
                let range = Batch::MIN_SIZE[i]..=Batch::MAX_SIZE[i];
                let number = Number { before, width: third, ..Number::whole(name, range) };
                whole(ui, number, &mut b.size[i], None);
            }
        });
        for (title, name, range, value) in [
            ("Quantity", "styleCount", 1..=Batch::MAX_COUNT, &mut b.count),
            ("Columns", "styleColumns", 1..=Batch::MAX_COUNT, &mut b.columns),
            ("Gap", "styleGap", 0..=Batch::MAX_GAP, &mut b.gap),
            ("Seed", "styleSeed", 0..=Batch::MAX_SEED, &mut b.seed),
        ] {
            row(ui, title, &mut |ui| {
                whole(ui, Number { width: WIDE, ..Number::whole(name, range.clone()) }, value, None);
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(CAPTION + 8.0);
            let label = "Vary footprint and roof across the batch";
            check_with(ui, &mut b.vary, label, "").named("styleVary");
        });
    }
    fn sample(&mut self, ui: &mut Ui, ed: &mut Editor, size: Vec2) {
        let place = Rect::from_min_size(ui.cursor().min, size);
        ui.painter().rect_filled(place, 6.0, theme::rgb(0x20_29_32));
        if self.live.shown.as_ref().is_some_and(|made| made.sample.count > 0) {
            ed.show_second(ui, size).named("styleSample");
        } else {
            ui.allocate_space(size);
        }
        let weathered = self.live.shown.as_ref().filter(|m| !m.review.sample.is_empty());
        let count = weathered.map_or(String::new(), |made| {
            format!("Weathered wall blocks in preview   {}", number(made.review.weathered as i64))
        });
        says(
            note(ui, if count.is_empty() { " " } else { &count }, theme::MUTED),
            "styleWeatherPreview",
            &count,
        );
        tiny(ui, if self.action == BUILD { style::BUILD_HELP } else { style::KIT_HELP });
    }
}
impl Dialog for Style {
    fn id(&self) -> &'static str {
        "styleDialog"
    }
    fn title(&self) -> String {
        "Style library".into()
    }
    fn size(&self) -> Vec2 {
        vec2(FORM + 20.0 + SIDE + 36.0, 600.0)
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
        ui.horizontal(|ui| {
            combo(ui, "styleAction", &mut self.action, &ACTIONS, 190.0);
            let rest = ui.available_width();
            ui.add_enabled_ui(self.action != SAVE && !self.names.is_empty(), |ui| {
                combo(ui, "styleKit", &mut self.kit, &self.names, rest);
            });
        });
        if self.filled != (self.action, self.kit) {
            self.fill(ed);
        }
        let end = End { names: ["styleStatus", ""], lines: 2, left: &[], primary: ACTIONS[self.action] };
        let page = ui.available_rect_before_wrap();
        let page = Rect::from_min_max(page.min + vec2(0.0, 2.0), page.max - vec2(0.0, end.height()));
        let left = Rect::from_min_max(page.min, pos2(page.min.x + FORM, page.max.y));
        ui.scope_builder(UiBuilder::new().max_rect(left).id_salt(self.filled), |ui| {
            if self.action == BUILD {
                return self.layout(ui);
            }
            if self.action == DETACH {
                ui.disable();
            }
            self.palette(ui, ed);
        });
        let right = Rect::from_min_max(pos2(page.max.x - SIDE, page.min.y), page.max);
        let picture = vec2(SIDE, (right.height() - 150.0).clamp(140.0, 270.0));
        ui.scope_builder(UiBuilder::new().max_rect(right).id_salt("sample"), |ui| {
            self.sample(ui, ed, picture);
        });
        ui.advance_cursor_after_rect(page);

        let wish = self.wish(ed);
        let arrived = self.live.follow(ed, &wish, |w, look, wish| make(w, look, &wish));
        if let Some(made) = self.live.shown.as_ref().filter(|_| arrived && self.live.problem.is_empty()) {
            let sample = made.sample.snapshot();
            match &mut ed.second {
                Some(second) if second.world.bounds() == sample.bounds() => second.replace(sample),
                _ => ed.second = Some(small(ui, sample, picture)),
            }
            made.ghosts.show(ui, ed);
            self.scenery.look_at(ui, ed, made.area);
            self.live.problem.clone_from(&made.trouble);
        } else if arrived && self.live.shown.is_none() {
            hide(ed);
        }
        let summary = self.live.shown.as_ref().map(|m| m.review.summary.clone()).unwrap_or_default();
        let pressed = end.show(ui, &mut self.live, &summary);
        if self.live.pressed(pressed == Pressed::Primary)
            && let Some(made) = &self.live.shown
        {
            self.keep = self.action == BUILD;
            self.live.applied.apply(ed, ACTIONS[self.action], self.keep, |w| {
                w.adopt(&made.world)?;
                w.selection = made.world.selection;
                Ok(())
            });
        }
        pressed != Pressed::Cancel && !self.live.applied.yet()
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.second = None;
        self.scenery.close(ed, self.keep && self.live.applied.yet());
    }
}
