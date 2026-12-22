//! The survey of a real place under the design, and what the design changes there.

mod inspect;
pub(super) mod list;
pub(super) mod model;

use self::list::{Did, List, middle, says, text};
use self::model::{BESIDE, Before, Model, mark};
use crate::gui::controls::{Number, button_row, caption, combo, muted, note, separator};
use crate::gui::dialog::{Dialog, Footer, Message, Pressed};
use crate::gui::document::Export;
use crate::gui::editor::Editor;
use crate::gui::jobs::{Files, Task};
use crate::gui::theme;
use crate::gui::widgets::{Button, Kind};
use egui::{Ui, Vec2};
use std::sync::Arc;
use strata_core::format::Format;
use strata_core::objects::delivery_bounds;
use strata_core::survey::{SURVEY, Survey, attach_survey, detach_survey, load_terrain, protect_area, survey};
use strata_core::{Area, Error, LIMIT, Pos, Result, Tag, World, coords};
use strata_edit::GOLD;
use strata_plan::delivery::{Changes, has_installed_objects, site_changes, survey_title};

const NAME: &str = "Survey";

pub fn open(ed: &mut Editor) {
    match survey(&ed.world) {
        Ok(None) => choose(ed),
        Ok(Some(site)) => show(ed, site, None),
        Err(e) => problem(ed, NAME, e),
    }
}
/// Look at the changed places, then go on with `back`.
pub fn inspect(ed: &mut Editor, changes: Changes, back: impl FnOnce(&mut Editor) + 'static) {
    inspect::open(ed, Arc::new(changes), Box::new(back));
}
/// Something of a dialog did not work.
pub(super) fn problem(ed: &mut Editor, title: &str, e: Error) {
    ed.ask(Message::new(title, e.0), |_, _| ());
}

// ---- Survey and proposal ----

struct Site {
    site: Arc<Survey>,
    changes: Option<Arc<Changes>>,
    failed: String,
    task: Task<Changes>,
    /// The state of the project that was counted.
    revision: i64,
    chosen: Option<usize>,
}
fn show(ed: &mut Editor, site: Arc<Survey>, changes: Option<Arc<Changes>>) {
    let dialog = Site {
        site,
        revision: if changes.is_some() { ed.world.revision } else { i64::MIN },
        changes,
        failed: String::new(),
        task: Task::default(),
        chosen: None,
    };
    ed.show_dialog(dialog);
}
/// "0, 60, 0    to    5, 60, 2"
fn box_line(area: Area) -> String {
    format!("{}    to    {}", coords(area.lo, ", "), coords(area.hi, ", "))
}
impl Site {
    fn count(&mut self, ed: &Editor) {
        if self.revision != ed.world.revision && ed.world.active.is_none() {
            self.revision = ed.world.revision;
            let w = ed.world.snapshot();
            self.task = ed.task(move || site_changes(&w, delivery_bounds(&w)));
        }
        match self.task.poll() {
            Some(Ok(changes)) => (self.changes, self.failed) = (Some(Arc::new(changes)), String::new()),
            Some(Err(e)) => (self.changes, self.failed) = (None, e.0),
            None => {}
        }
    }
    fn protected(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let areas = &self.site.protected;
        let mut stays = true;
        muted(
            ui,
            if areas.is_empty() {
                "No protected areas. Select a region in the editor to protect it."
            } else {
                "Protected areas    ·    Double-click or press Enter to frame"
            },
        );
        if !areas.is_empty() {
            let list = List {
                name: "Protected areas",
                size: Vec2::new(ui.available_width(), 26.0 * areas.len().min(4) as f32 + 2.0),
                row: 26.0,
                count: areas.len(),
                columns: &[],
                keys: true,
                opens: true,
            };
            let did = list.show(ui, &mut self.chosen, |ui, i, cell, color| {
                text(ui, cell[0], &box_line(areas[i]), 400, color);
            });
            if let (Did::Open, Some(area)) = (did, self.chosen.and_then(|i| areas.get(i)).copied()) {
                ed.with(|tools, cx| tools.select(cx.world, Some(area)));
                ed.tools.fit(&ed.world, false);
                stays = false;
            }
        }
        let selection = ed.world.selection;
        let rows = [
            ("Protect current selection", selection.is_some()),
            ("Remove selected protection", self.chosen.is_some()),
        ];
        match (button_row(ui, &rows), selection, self.chosen.map(|i| areas[i])) {
            (Some(0), Some(area), _) => ed.apply("Protect area", |w| protect_area(w, area, true)),
            (Some(1), _, Some(area)) => ed.apply("Remove protection", |w| protect_area(w, area, false)),
            _ => return stays,
        }
        false
    }
}
impl Dialog for Site {
    fn id(&self) -> &'static str {
        "siteDialog"
    }
    fn title(&self) -> String {
        "Survey and proposal".into()
    }
    fn size(&self) -> Vec2 {
        Vec2::new(640.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.count(ed);
        middle(ui, &survey_title(&self.site), 600, ui.available_width());
        let counting = self.task.running();
        let summary = match &self.changes {
            Some(changes) => changes.summary(),
            None if counting => "Comparing the design with the survey…\n ".into(),
            None => self.failed.clone(),
        };
        says(
            note(ui, &summary, if counting { theme::DISABLED } else { theme::TEXT }),
            "siteSummary",
            &summary,
        );
        let any = self.changes.clone().filter(|c| !c.list.is_empty());
        let look = Button {
            text: "Inspect changes by operation and area…",
            kind: Kind::Boxed,
            enabled: any.is_some(),
            ..Button::default()
        };
        if look.wide(ui, ui.available_width()).clicked()
            && let Some(changes) = any
        {
            let (site, again) = (self.site.clone(), changes.clone());
            inspect::open(ed, changes, Box::new(move |ed| show(ed, site, Some(again))));
            return false;
        }
        separator(ui);
        if !self.protected(ui, ed) {
            return false;
        }
        separator(ui);
        let shown = ed.tools.settings.show_site;
        let visible = if shown { "Hide survey in viewport" } else { "Show survey in viewport" };
        match button_row(ui, &[(visible, true), ("Review change materials…", true)]) {
            Some(0) => {
                ed.tools.settings.show_site = !shown;
                return false;
            }
            Some(_) => {
                super::materials::open(ed);
                return false;
            }
            None => {}
        }
        let files = [("Export changes   ·   .litematic", true), ("Export changes   ·   .bp", true)];
        if let Some(i) = button_row(ui, &files) {
            if has_installed_objects(&ed.world) {
                super::progress::open(ed);
            } else {
                let changes = Export { changes: true, ..Export::default() };
                ed.export([Format::Litematica, Format::Axiom][i], changes);
            }
            return false;
        }
        match button_row(ui, &[("Replace survey…", true), ("Detach survey", true)]) {
            Some(0) => {
                choose(ed);
                return false;
            }
            Some(_) => {
                ed.apply("Detach survey", |w| {
                    detach_survey(w);
                    Ok(())
                });
                return false;
            }
            None => {}
        }
        Footer { cancel: "Close", primary: "", ..Footer::default() }.show(ui) == Pressed::None
    }
}

// ---- Align site survey ----

struct Align {
    reading: Task<World>,
    terrain: Option<Arc<World>>,
    size: Pos,
    corner: [i32; 3],
    turn: usize,
    /// Turning and packing a large survey takes a while.
    attaching: Task<Tag>,
    revision: i64,
    model: Option<Model>,
    /// How to look at the build again, unless the survey is attached.
    before: Option<Before>,
}
/// "Mirror X then 90°"
fn turns() -> [String; 8] {
    std::array::from_fn(|i| format!("{}{}°", if i & 4 != 0 { "Mirror X then " } else { "" }, 90 * (i & 3)))
}
fn choose(ed: &mut Editor) {
    let files = Files::open("Choose read-only site survey")
        .filter("Build files", &["strata", "bp", "litematic"])
        .within(ed.settings.folder("lastDirectory"));
    ed.choose_file(files, |ed, path| {
        let reading = ed.task(move || load_terrain(&path));
        ed.show_dialog(Align {
            reading,
            terrain: None,
            size: Pos::ONE,
            corner: [0; 3],
            turn: 0,
            attaching: Task::default(),
            revision: 0,
            model: None,
            before: Some(Before::of(ed)),
        });
    });
}
fn packed(w: &World, terrain: &World, corner: Pos, turn: u8) -> Result<Tag> {
    let mut w = w.snapshot();
    attach_survey(&mut w, terrain, corner, turn)?;
    // Reading it once here keeps it at hand for the window.
    survey(&w)?;
    Ok(w.extensions[SURVEY].clone())
}
impl Align {
    /// Where the survey would be.
    fn area(&self) -> Area {
        let s = self.size;
        let size = if self.turn & 1 == 1 { Pos::new(s.z, s.y, s.x) } else { s };
        Area::sized(Pos::from_array(self.corner), size)
    }
    fn attach(&mut self, ed: &Editor) {
        let Some(terrain) = self.terrain.clone() else { return };
        let (w, corner, turn) = (ed.world.snapshot(), Pos::from_array(self.corner), self.turn as u8);
        self.revision = ed.world.revision;
        self.attaching = ed.task(move || packed(&w, &terrain, corner, turn));
    }
}
impl Dialog for Align {
    fn id(&self) -> &'static str {
        "alignDialog"
    }
    fn title(&self) -> String {
        "Align site survey".into()
    }
    fn size(&self) -> Vec2 {
        Vec2::new(380.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let model = self.model.get_or_insert_with(|| Model::new(ui, ed));
        match self.reading.poll() {
            Some(Ok(terrain)) => {
                let mut area = delivery_bounds(&terrain);
                (self.size, self.corner) = (area.size(), area.lo.to_array());
                self.terrain = Some(Arc::new(terrain));
                // Beside the dialog, the design and the whole survey.
                area.include(ed.world.bounds());
                model.frame(ui, ed, area, 9.0);
            }
            Some(Err(e)) => {
                problem(ed, NAME, e);
                return false;
            }
            None => {}
        }
        match self.attaching.poll() {
            // Work went on elsewhere, so protected areas may be others now.
            Some(Ok(_)) if self.revision != ed.world.revision => self.attach(ed),
            Some(Ok(tag)) => {
                self.before = None;
                ed.apply_then(
                    "Attach site",
                    |w| {
                        w.extensions_mut().insert(SURVEY.into(), tag);
                        Ok(())
                    },
                    |ed| ed.tools.fit(&ed.world, false),
                );
                return false;
            }
            Some(Err(e)) => problem(ed, NAME, e),
            None => {}
        }
        let ready = self.terrain.is_some() && !self.attaching.running();
        muted(ui, "World coordinates of the rotated minimum corner");
        ui.add_enabled_ui(ready, |ui| {
            const NAMES: f32 = 84.0;
            let width = ui.available_width() - NAMES - 8.0;
            for (value, name) in self.corner.iter_mut().zip(["X", "Y", "Z"]) {
                ui.horizontal(|ui| {
                    caption(ui, name, NAMES);
                    let n = Number { width, ..Number::whole(name, -LIMIT..=LIMIT) };
                    n.show(ui, value);
                });
            }
            ui.horizontal(|ui| {
                caption(ui, "Orientation", NAMES);
                combo(ui, "Orientation", &mut self.turn, &turns(), width);
            });
        });
        let state = match () {
            () if self.terrain.is_none() => "Reading the survey…",
            () if self.attaching.running() => "Attaching the survey…",
            () => "The outline in the view shows where it goes.",
        };
        muted(ui, state);
        if ready {
            let outline = vec![mark(self.area(), GOLD, 0.06)];
            if ed.marks.get("site") != Some(&outline) {
                ed.marks.insert("site", outline);
                ui.ctx().request_repaint();
            }
        }
        let footer = Footer { primary: "Attach survey", enabled: ready, ..Footer::default() };
        match footer.show(ui) {
            Pressed::Primary => self.attach(ed),
            Pressed::Cancel => return false,
            _ => {}
        }
        true
    }
    fn closed(&mut self, ed: &mut Editor) {
        self.model = None;
        ed.marks.remove("site");
        if let Some(before) = self.before.take() {
            before.restore(ed);
        }
    }
}
