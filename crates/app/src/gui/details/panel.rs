//! The panel "Furnishings and lighting". What is typed goes into a form first. The project
//! changes with Apply, as one undo step for each block or object.

use super::art::{Preview, Subject, Thing};
use super::fields::{Pick, column};
use super::forms;
use super::lighting::{Lighting, locate};
use crate::gui::controls::{self, choice, note};
use crate::gui::dialog::{Answer, Dialog, Footer, Message, Pressed};
use crate::gui::dialogs::modeling::live::Scenery;
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use crate::gui::widgets::{HEIGHT, Name};
use egui::{Key, Modifiers, Ui, Vec2, vec2};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use strata_core::survey::site_block;
use strata_core::{Area, Id, Pos, Result, Survey, Tag, World};
use strata_details::blocks::BlockForm;
use strata_details::furniture::{ObjectForm, Spot, create};
use strata_details::inspect::{
    BLOCK_EDIT, Choice, FITS, NO_BLOCKS, OBJECT_EDIT, Page, Target, block_label, editable_blocks,
    editable_objects, object_label, remove_object,
};
use strata_details::{BlockEdit, Kind, ObjectEdit, Opening, items};
use strata_edit::{MINT, Mark, Outline};

pub const ID: &str = "detailPanel";
const TABS: [&str; 3] = ["Block details", "Furniture", "Lighting"];
/// Up to so many sections are searched right away. More take another thread.
const AT_ONCE: usize = 48;
const PROBLEM: strata_edit::Color = [0xff, 0x79, 0x72, 255];
const SUPPORT: strata_edit::Color = [0x70, 0xaa, 0xff, 255];

/// One block or object that is open, and whether something was changed.
struct Work<E, F> {
    edit: E,
    opened: F,
    /// The form that `changes` belongs to.
    seen: F,
    changes: Result<String>,
    /// Rises with every change, for the pictures.
    version: u64,
}
trait Edit {
    type Form: Clone + PartialEq;
    fn form(&self) -> &Self::Form;
    fn changes(&self) -> Result<String>;
}
impl Edit for BlockEdit {
    type Form = BlockForm;
    fn form(&self) -> &BlockForm {
        &self.form
    }
    fn changes(&self) -> Result<String> {
        self.changes()
    }
}
impl Edit for ObjectEdit {
    type Form = ObjectForm;
    fn form(&self) -> &ObjectForm {
        &self.form
    }
    fn changes(&self) -> Result<String> {
        self.changes()
    }
}
impl<E: Edit> Work<E, E::Form> {
    fn new(edit: E) -> Self {
        let (opened, changes) = (edit.form().clone(), edit.changes());
        Self { seen: opened.clone(), opened, changes, edit, version: 0 }
    }
    fn touched(&self) -> bool {
        *self.edit.form() != self.opened
    }
    /// Look at the form again after input. True when it is different.
    fn update(&mut self) -> bool {
        if *self.edit.form() == self.seen {
            return false;
        }
        self.seen = self.edit.form().clone();
        self.changes = self.edit.changes();
        self.version += 1;
        true
    }
}

/// Where to go once the changes are applied or given up.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Go {
    Close,
    Block(usize),
    Object(Choice),
}

pub struct Panel {
    /// The project it was opened on.
    project: u64,
    revision: i64,
    survey: Option<Arc<Survey>>,
    target: Option<Target>,
    /// Lists of a large project are still being made.
    lists: Task<Opening>,
    page: usize,
    blocks: Result<Vec<Pos>>,
    block: usize,
    objects: Vec<usize>,
    object: Choice,
    /// Where a new object starts, what it faces, and what a block display shows.
    at: Pos,
    normal: Pos,
    material: Id,
    floors: Vec<(String, Area)>,

    /// Counts what was opened, for the pictures.
    opened: u64,
    block_work: Result<Work<BlockEdit, BlockForm>>,
    object_work: Result<Work<ObjectEdit, ObjectForm>>,
    spot: Option<Result<Spot>>,
    light: Lighting,
    slot: usize,
    turn: u8,
    previews: [Preview; 3],
    /// The first field of a form takes the keys in its first frame.
    fresh: bool,
    /// A number is half typed, or a name is being completed. Esc belongs to it.
    typing: bool,
    /// Said while the input is not complete yet.
    unfinished: bool,

    going: Option<Go>,
    answer: Rc<Cell<Option<Answer>>>,
    kept: Rc<Cell<bool>>,
    side: f32,
    scenery: Scenery,
    /// The page and the block or object that was brought into sight beside the panel.
    looked: (usize, u64),
}

pub fn open(ed: &mut Editor, target: Option<Target>) {
    if ed.dialogs.has(ID) || ed.play.is_some() {
        return;
    }
    let survey = ed.tools.survey().filter(|_| ed.tools.settings.show_site).cloned();
    let everything = ed.tools.shown_bounds(&ed.world);
    let aim = ed.tools.aim();
    let rest = if aim.hit.is_some() { aim.focus } else { ed.tools.camera.target.floor().as_ivec3() };
    let sections = |w: &World| w.chunks.len();
    let many = sections(&ed.world) + survey.as_ref().map_or(0, |s| sections(&s.terrain)) > AT_ONCE;
    // What was clicked opens at once. Everything else that is listed can follow.
    let first = match target {
        Some(t) if many => Area::at(t.cell),
        _ => everything,
    };
    let look = !many || target.is_some();
    let opening = look.then(|| Opening::new(&ed.world, survey.as_deref(), first, target, rest));
    let mut panel = Panel {
        project: ed.projects,
        revision: ed.world.revision,
        survey: survey.clone(),
        target,
        lists: Task::default(),
        page: 0,
        blocks: Ok(Vec::new()),
        block: 0,
        objects: Vec::new(),
        object: Choice::Add(Kind::ArmorStand),
        at: rest,
        normal: Pos::Y,
        material: ed.tools.settings.selected,
        floors: Vec::new(),
        opened: 0,
        block_work: Err(strata_core::Error::new(NO_BLOCKS)),
        object_work: Err(strata_core::Error::new("")),
        spot: None,
        light: Lighting::default(),
        slot: 0,
        turn: 0,
        previews: Default::default(),
        fresh: true,
        typing: false,
        unfinished: false,
        going: None,
        answer: Rc::default(),
        kept: Rc::default(),
        // Away from what was clicked.
        scenery: Scenery::new(ed),
        looked: (0, 0),
        side: ed.tools.pointer().map_or(0.5, |p| if p.x > ed.tools.camera.size.x / 2.0 { 0.0 } else { 1.0 }),
    };
    if let Some(opening) = opening {
        panel.floors = opening.floors.clone();
        panel.start(ed, opening);
    }
    let look = ed.assets.look();
    let mut w = ed.world.snapshot();
    w.selection = ed.world.selection;
    panel.lists = ed.task(move || {
        // A newer client may know more items than Strata.
        let files = look.list("minecraft/items");
        items::learn(files.iter().filter_map(|f| f.strip_suffix(".json")));
        Ok(Opening::new(&w, survey.as_deref(), everything, target, rest))
    });
    ed.show_dialog(panel);
}

impl Panel {
    /// Show what a complete or a first quick look found.
    fn start(&mut self, ed: &Editor, opening: Opening) {
        self.page = if opening.page == Page::Blocks { 0 } else { 1 };
        (self.at, self.normal) = (opening.at, opening.normal);
        (self.blocks, self.block) = (opening.blocks, opening.block);
        (self.objects, self.object) = (opening.objects, opening.object);
        self.open_block(ed);
        self.open_object(ed);
    }
    /// The lists of a large project are ready. What is open stays open.
    fn complete(&mut self, ed: &Editor, opening: Opening) {
        let started = !self.floors.is_empty();
        self.floors = opening.floors.clone();
        if !started {
            return self.start(ed, opening);
        }
        let here = self.cell();
        self.objects = opening.objects;
        match opening.blocks {
            Ok(blocks) => {
                match here.map(|p| blocks.iter().position(|b| *b == p)) {
                    Some(Some(i)) => self.block = i,
                    // It is not in a list of what is visible, so it stays alone.
                    Some(None) => return,
                    None => self.block = opening.block,
                }
                self.blocks = Ok(blocks);
                if here.is_none() {
                    self.open_block(ed);
                }
            }
            Err(e) if here.is_none() => self.blocks = Err(e),
            Err(_) => {}
        }
    }
    fn cell(&self) -> Option<Pos> {
        self.blocks.as_ref().ok()?.get(self.block).copied()
    }
    fn open_block(&mut self, ed: &Editor) {
        self.opened += 1;
        self.fresh = true;
        self.block_work = match (&self.blocks, self.cell()) {
            (Err(e), _) => Err(e.clone()),
            (_, None) => Err(strata_core::Error::new(NO_BLOCKS)),
            (_, Some(p)) => BlockEdit::open(&ed.world, self.survey.as_deref(), p).map(Work::new),
        };
        if let Ok(Work { edit: BlockEdit { form: BlockForm::Storage(form), .. }, .. }) = &self.block_work {
            // The first thing in a chest is where most people want to go.
            self.slot = form.slots.iter().position(|s| !s.item.is_empty()).unwrap_or(0);
        }
    }
    fn open_object(&mut self, ed: &Editor) {
        self.opened += 1;
        self.fresh = true;
        self.turn = 0;
        self.object_work = match self.object {
            Choice::Existing(i) => ObjectEdit::open(&ed.world, i),
            Choice::Add(kind) => ObjectEdit::new(kind, self.at, self.normal, self.material),
        }
        .map(Work::new);
        self.look_around(ed);
    }
    /// Check the cells that the object would use.
    fn look_around(&mut self, ed: &Editor) {
        let planes = &ed.tools.planes;
        let clip = planes.cut.then_some(planes.origin.y);
        let work = self.object_work.as_ref().ok();
        self.spot = work.map(|work| work.edit.spot(&ed.world, self.survey.as_deref(), clip));
    }
    /// What the view shows for this page.
    fn marks(&self) -> Vec<Mark> {
        let cells = |area, color, fill| Mark { outline: Outline::Cells(area), color, fill, opacity: 1.0 };
        match self.page {
            0 => self.cell().map(|p| cells(Area::at(p), MINT, 0.0)).into_iter().collect(),
            1 => {
                let Some(Ok(spot)) = &self.spot else { return Vec::new() };
                if !spot.footprint.valid() {
                    return Vec::new();
                }
                let color = if spot.problem.is_none() { MINT } else { PROBLEM };
                let support = spot.support.map(|p| cells(Area::at(p), SUPPORT, 0.0));
                support.into_iter().chain([cells(spot.footprint, color, 0.125)]).collect()
            }
            _ => self.light.marks(),
        }
    }

    /// The block or object that is edited.
    fn place(&self) -> Option<Area> {
        match self.page {
            0 => self.cell().map(Area::at),
            1 => self.spot.as_ref()?.as_ref().ok().map(|s| s.footprint).filter(|a| a.valid()),
            _ => None,
        }
    }
    fn block_touched(&self) -> bool {
        self.block_work.as_ref().is_ok_and(Work::touched)
    }
    fn object_touched(&self) -> bool {
        self.object_work.as_ref().is_ok_and(Work::touched)
    }
    /// Why the open page cannot be applied, or None when it can.
    fn problem(&self) -> Option<String> {
        let failed = match self.page {
            0 => self.block_work.as_ref().map(|w| &w.changes),
            _ => self.object_work.as_ref().map(|w| &w.changes),
        };
        let changes = failed.map_or_else(|e| Err(e.0.clone()), |c| c.as_ref().map_err(|e| e.0.clone()));
        if let Err(e) = changes {
            return Some(e);
        }
        match (self.page, &self.spot) {
            (1, Some(Err(e))) => Some(e.0.clone()),
            (1, Some(Ok(spot))) => spot.problem.clone(),
            _ => None,
        }
    }
    fn block_name(&self, ed: &Editor, i: usize) -> String {
        let Some(p) = self.blocks.as_ref().ok().and_then(|b| b.get(i)) else { return String::new() };
        block_label(site_block(&ed.world, self.survey.as_deref(), *p), *p)
    }
    fn object_name(&self, ed: &Editor, choice: Choice) -> String {
        match choice {
            Choice::Existing(i) => ed.world.entities.get(i).map_or_else(String::new, object_label),
            Choice::Add(kind) => format!("Add {}", kind.label()),
        }
    }

    /// Leave what is open. Changes are applied or given up first. False closes the panel.
    fn leave(&mut self, ed: &mut Editor, to: Go) -> bool {
        self.going = None;
        let touched = match to {
            Go::Block(_) => self.block_touched().then_some(0),
            Go::Object(_) => self.object_touched().then_some(1),
            Go::Close if self.page == 1 && self.object_touched() => Some(1),
            Go::Close if self.block_touched() => Some(0),
            Go::Close => self.object_touched().then_some(1),
        };
        let Some(page) = touched else { return self.go(ed, to) };
        self.page = page;
        self.going = Some(to);
        let name = match page {
            0 => self.block_name(ed, self.block),
            _ => match self.object {
                Choice::Add(kind) => format!("the new {}", kind.label()),
                existing => self.object_name(ed, existing),
            },
        };
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let message = match self.problem() {
            None => Message::new("Unsaved changes", format!("Apply the changes to {name}?"))
                .buttons("Apply", "Cancel")
                .other("Discard"),
            Some(problem) => {
                Message::new("Unsaved changes", format!("The changes to {name} cannot be applied yet."))
                    .note(problem)
                    .buttons("Discard", "Cancel")
                    .careful()
            }
        };
        let answer = self.answer.clone();
        ed.ask(message.id("detailChangesDialog"), move |_, given| answer.set(Some(given)));
        true
    }
    /// The question of `leave` was answered.
    fn answered(&mut self, ed: &mut Editor, answer: Answer) -> bool {
        let Some(to) = self.going else { return true };
        match answer {
            Answer::Yes if self.problem().is_none() => return self.apply(ed, to),
            Answer::No => self.going = None,
            _ => {
                match self.page {
                    0 => self.open_block(ed),
                    _ => self.open_object(ed),
                }
                return self.leave(ed, to);
            }
        }
        true
    }
    /// Nothing holds it back any more.
    fn go(&mut self, ed: &Editor, to: Go) -> bool {
        match to {
            Go::Close => return false,
            Go::Block(i) => {
                self.block = i;
                self.open_block(ed);
            }
            Go::Object(choice) => {
                self.object = choice;
                self.open_object(ed);
            }
        }
        true
    }
    /// Store the open page as one undo step, then go on. A question about the site may come
    /// first, and the panel stays when the answer is no.
    fn apply(&mut self, ed: &mut Editor, to: Go) -> bool {
        self.going = Some(to);
        self.kept.set(false);
        let (survey, kept) = (self.survey.clone(), self.kept.clone());
        let after = move |_: &mut Editor| kept.set(true);
        match self.page {
            0 => {
                let Ok(work) = &self.block_work else { return true };
                if !work.touched() {
                    return self.stored(ed);
                }
                let edit = work.edit.clone();
                ed.apply_then(BLOCK_EDIT, move |w| edit.save(w, survey.as_deref()).map(drop), after);
            }
            _ => {
                let Ok(work) = &self.object_work else { return true };
                if work.edit.index.is_some() && !work.touched() {
                    return self.stored(ed);
                }
                let planes = &ed.tools.planes;
                let clip = planes.cut.then_some(planes.origin.y);
                let edit = work.edit.clone();
                let save = move |w: &mut World| edit.save(w, survey.as_deref(), clip).map(drop);
                ed.apply_then(OBJECT_EDIT, save, after);
            }
        }
        if self.kept.take() { self.stored(ed) } else { true }
    }
    /// The edit was kept.
    fn stored(&mut self, ed: &mut Editor) -> bool {
        self.revision = ed.world.revision;
        let to = self.going.take().unwrap_or(Go::Close);
        match self.page {
            0 => {
                if let Ok(work) = &mut self.block_work {
                    work.opened = work.edit.form.clone();
                }
            }
            _ => {
                if let Ok(work) = &mut self.object_work {
                    work.opened = work.edit.form.clone();
                }
                self.objects = editable_objects(&ed.world, self.within(ed));
            }
        }
        self.light.forget();
        self.leave(ed, to)
    }
    fn within(&self, ed: &Editor) -> Option<Area> {
        ed.world.selection.filter(|_| self.target.is_none())
    }
    /// Somebody else changed the project, such as Assist.
    fn catch_up(&mut self, ed: &Editor) {
        self.revision = ed.world.revision;
        self.light.forget();
        self.objects = editable_objects(&ed.world, self.within(ed));
        let lost = |i: usize| !self.objects.contains(&i);
        if !self.object_touched() && matches!(self.object, Choice::Existing(i) if lost(i)) {
            self.object = Choice::Add(Kind::ArmorStand);
        }
        if !self.object_touched() {
            self.open_object(ed);
        }
        if let Some(p) = self.cell().filter(|_| !self.block_touched()) {
            let there = editable_blocks(&ed.world, self.survey.as_deref(), Area::at(p));
            if there.is_ok_and(|b| b.is_empty())
                && let Ok(blocks) = &mut self.blocks
            {
                blocks.retain(|b| *b != p);
                self.block = self.block.min(blocks.len().saturating_sub(1));
            }
            self.open_block(ed);
        }
    }
    fn delete(&mut self, ed: &mut Editor) {
        let Choice::Existing(i) = self.object else { return };
        let Some(object) = ed.world.entities.get(i).cloned() else { return };
        let name = Kind::of(&object).map_or_else(String::new, Kind::label);
        let (kept, toast) = (self.kept.clone(), format!("Deleted the {name}   ·   Ctrl+Z brings it back"));
        self.going = Some(Go::Close);
        let remove = move |w: &mut World| {
            if w.entities.get(i) != Some(&object) {
                strata_core::fail!("This object changed in the meantime. Open it again to edit it.");
            }
            remove_object(w, i);
            Ok(())
        };
        self.kept.set(false);
        ed.apply_then(OBJECT_EDIT, remove, move |ed| {
            kept.set(true);
            ed.toast(toast);
        });
        if let Ok(work) = &mut self.object_work {
            // There is nothing left to ask about.
            work.edit.form = work.opened.clone();
        }
    }

    fn blocks_page(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let mut to = self.block;
        let count = self.blocks.as_ref().map_or(0, Vec::len);
        let block = |i: usize| {
            let p = self.blocks.as_ref().ok()?.get(i)?;
            Some(site_block(&ed.world, self.survey.as_deref(), *p))
        };
        let pick = Pick {
            name: "detailBlock",
            count,
            width: ui.available_width(),
            list: 0.0,
            text: &|i| self.block_name(ed, i),
            before: Some((20.0, &|painter, i, at| {
                if let Some(id) = block(i) {
                    ed.details.art.paint(painter, Thing::Block(id), at, 20.0);
                }
            })),
            small: false,
            tip: "Block to edit",
        };
        if pick.show(ui, &mut to) && to != self.block {
            return self.leave(ed, Go::Block(to));
        }
        ui.add_space(2.0);
        let fresh = std::mem::take(&mut self.fresh);
        let versions = |version| (self.opened, version);
        let work = match &mut self.block_work {
            Ok(work) => work,
            Err(e) => {
                let color = if count == 0 { theme::MUTED } else { theme::PROBLEM };
                note(ui, &e.0, color).named("detailRefusal");
                self.protected(ui, ed);
                return true;
            }
        };
        let picture = (work.edit.id, versions(work.version));
        let [first, second, third] = &mut self.previews;
        match (&mut work.edit.form, &work.opened) {
            (BlockForm::Sign(form), BlockForm::Sign(opened)) => {
                forms::sign(ui, ed, form, opened, [first, second], picture, fresh);
            }
            (BlockForm::Banner(form), _) => forms::banner(ui, ed, form, third, picture),
            (BlockForm::Storage(form), _) => {
                self.unfinished = forms::storage(ui, ed, form, &mut self.slot);
            }
            _ => {}
        }
        work.update();
        true
    }
    /// What cannot be edited can still be looked at.
    fn protected(&mut self, ui: &mut Ui, ed: &Editor) {
        let Some(p) = self.cell() else { return };
        let survey = self.survey.as_deref();
        let id = site_block(&ed.world, survey, p);
        let data = || {
            let below = survey.filter(|_| ed.world.get(p).is_air()).and_then(|s| s.terrain.tile(p));
            below.or(ed.world.tile(p)).map(|d| d.as_ref().clone()).unwrap_or_default()
        };
        let size = ui.available_size();
        let [first, second, third] = &mut self.previews;
        if id.base().ends_with("_sign") {
            let half = vec2((size.x - 24.0) / 2.0, size.y.min(200.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                for (preview, back) in [(first, false), (second, true)] {
                    let name = if back { "back_textPreview" } else { "front_textPreview" };
                    let make = || Some(Subject::Board { id, data: data(), back });
                    preview.show(ui, ed, name, half, (self.opened, 0), make);
                }
            });
        } else if id.base().ends_with("_banner") {
            let make = || Some(Subject::Cloth { id, data: data() });
            third.show(ui, ed, "bannerPreview", size, (self.opened, 0), make);
        }
    }

    fn furniture_page(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let listed = self.objects.len();
        let choice = |i: usize| match self.objects.get(i) {
            Some(object) => Choice::Existing(*object),
            None => Choice::Add(Kind::ALL[(i - listed).min(Kind::ALL.len() - 1)]),
        };
        let count = listed + Kind::ALL.len();
        let mut to = (0..count).find(|i| choice(*i) == self.object).unwrap_or(listed);
        let pick = Pick {
            name: "detailObject",
            count,
            width: ui.available_width(),
            list: 0.0,
            text: &|i| self.object_name(ed, choice(i)),
            before: None,
            small: false,
            tip: "Furniture to edit or add",
        };
        if pick.show(ui, &mut to) && choice(to) != self.object {
            return self.leave(ed, Go::Object(choice(to)));
        }
        ui.add_space(2.0);
        let fresh = std::mem::take(&mut self.fresh);
        let [preview, ..] = &mut self.previews;
        let turn = self.turn;
        let stored = self.object;
        let around = (&ed.world, self.survey.as_deref());
        let mut turned = false;
        let mut picture = |ui: &mut Ui, size: Vec2, version: u64, object: &dyn Fn() -> Option<Tag>| {
            let make = || {
                let object = object()?;
                let support = strata_core::objects::entity_support(&object);
                let hangs = Kind::of(&object).is_some_and(Kind::hangs);
                let wall = support.filter(|_| hangs).map(|p| site_block(around.0, around.1, p));
                Some(Subject::Object { object, wall: wall.unwrap_or_default(), turn })
            };
            let seen = version * 4 + u64::from(turn);
            let response = preview.show(ui, ed, "objectPreview", size, (self.opened, seen), make);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            turned = response.clicked();
            crate::gui::widgets::tip(response, "Click to look from the next side");
        };
        let existing = || match stored {
            Choice::Existing(i) => ed.world.entities.get(i).cloned(),
            Choice::Add(kind) => Some(create(kind, self.at, self.normal, self.material)),
        };
        let changed = match &mut self.object_work {
            Err(e) => {
                ui.horizontal_top(|ui| {
                    column(ui, vec2(504.0, ui.available_height()), |ui| {
                        note(ui, &e.0, theme::PROBLEM).named("detailRefusal");
                    });
                    picture(ui, ui.available_size(), 0, &existing);
                });
                false
            }
            Ok(work) => {
                let (edit, now) = (work.edit.clone(), work.version);
                let shown = || match edit.result() {
                    Ok(Some(object)) => Some(object),
                    Ok(None) => existing(),
                    Err(_) => None,
                };
                let told = forms::object(ui, ed, &mut work.edit.form, fresh, |ui, size| {
                    picture(ui, size, now, &shown);
                });
                self.unfinished = told.typing;
                work.update()
            }
        };
        if turned {
            self.turn = (self.turn + 1) % 4;
        }
        if changed {
            self.look_around(ed);
        }
        true
    }
    /// The change list, a line of text, and the buttons. They are always in the same place.
    fn bottom(&mut self, ui: &mut Ui, ed: &mut Editor, next: bool) -> bool {
        if self.page == 2 {
            let footer = Footer { cancel: "Close", primary: "", ..Footer::default() };
            return if footer.show(ui) == Pressed::Cancel { self.leave(ed, Go::Close) } else { true };
        }
        let changes = match self.page {
            0 => self.block_work.as_ref().ok().and_then(|w| w.changes.as_ref().ok()),
            _ => self.object_work.as_ref().ok().and_then(|w| w.changes.as_ref().ok()),
        };
        let changes = changes.map_or("", |c| c.as_str());
        let width = ui.available_width();
        change_box(ui, changes, vec2(width, 58.0));
        let problem = self.problem();
        let refused = match self.page {
            0 => self.block_work.is_err(),
            _ => self.object_work.is_err(),
        };
        let (text, color) = match &problem {
            _ if refused => ("", theme::MUTED),
            Some(problem) if self.unfinished => (problem.as_str(), theme::MUTED),
            Some(problem) => (problem.as_str(), theme::PROBLEM),
            None if self.page == 1 => (FITS, theme::MUTED),
            None => ("", theme::MUTED),
        };
        // A refusal is written where the form would be.
        ed.details.said.remember(changes, problem.as_deref().filter(|_| refused).unwrap_or(text));
        let (_, row) = ui.allocate_space(vec2(width, 18.0));
        let font = theme::font(13.0, 400);
        let shown = crate::gui::widgets::line(
            ui,
            row.left_center(),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            color,
            width,
        );
        if !text.is_empty() {
            let id = ui.scope_id().with("detailMessage");
            let message = ui.interact(shown, id, egui::Sense::hover()).named("detailMessage");
            if shown.width() > width - 14.0 {
                crate::gui::widgets::tip(message, text);
            }
        }
        let several = self.blocks.as_ref().is_ok_and(|b| b.len() > 1);
        let ready = problem.is_none();
        let block = [("Apply and next", ready)];
        // Like every other change, not above the layers that show. The message tells why.
        let planes = &ed.tools.planes;
        let cell = |i: usize| ed.world.entities.get(i).and_then(strata_core::objects::entity_cell);
        let above = |p: Pos| planes.cut && p.y > planes.origin.y;
        let seen = !matches!(self.object, Choice::Existing(i) if cell(i).is_some_and(above));
        let object = [("Delete object", seen)];
        let left: &[_] = match (self.page, self.object) {
            (0, _) if several => &block,
            (1, Choice::Existing(_)) => &object,
            _ => &[],
        };
        let mut pressed = Footer { left, enabled: ready, ..Footer::default() }.show(ui);
        if next && ready {
            pressed = if self.page == 0 && several { Pressed::Left(0) } else { Pressed::Primary };
        }
        // Enter is for the question over this panel, or for the panel, and never for both.
        if ed.dialogs.top() != Some(ID) {
            return true;
        }
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        match pressed {
            Pressed::None => true,
            Pressed::Cancel => self.leave(ed, Go::Close),
            Pressed::Primary => self.apply(ed, Go::Close),
            Pressed::Left(_) if self.page == 0 => {
                let count = self.blocks.as_ref().map_or(1, Vec::len);
                self.apply(ed, Go::Block((self.block + 1) % count.max(1)))
            }
            Pressed::Left(_) => {
                self.delete(ed);
                if self.kept.take() { self.stored(ed) } else { true }
            }
        }
    }
}

/// What will change. Its room is kept while there is nothing to say.
fn change_box(ui: &mut Ui, text: &str, size: Vec2) {
    let (_, rect) = ui.allocate_space(size);
    if text.is_empty() {
        return;
    }
    let line = egui::Stroke::new(1.0, theme::CONTROL_LINE);
    ui.painter().rect(rect, 6, theme::TEXT_AREA, line, egui::StrokeKind::Inside);
    ui.interact(rect, ui.scope_id().with("detailChanges"), egui::Sense::hover()).named("detailChanges");
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(9.0, 5.0))));
    egui::ScrollArea::vertical().id_salt("detailChanges").auto_shrink(false).show(&mut inner, |ui| {
        let text = egui::RichText::new(text).font(theme::font(13.0, 400)).color(theme::TEXT);
        ui.add(egui::Label::new(text).wrap().selectable(true));
    });
}

impl Dialog for Panel {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Furnishings and lighting".into()
    }
    fn size(&self) -> Vec2 {
        Vec2::new(800.0, 572.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        self.side
    }
    fn dismiss(&mut self, ed: &mut Editor) -> bool {
        !self.leave(ed, Go::Close)
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.marks.remove(ID);
        self.scenery.close(ed, false);
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if ed.projects != self.project {
            return false;
        }
        if let Some(Ok(opening)) = self.lists.poll() {
            self.complete(ed, opening);
        }
        if self.kept.take() && !self.stored(ed) {
            return false;
        }
        if let Some(answer) = self.answer.take()
            && !self.answered(ed, answer)
        {
            return false;
        }
        if ed.world.revision != self.revision {
            self.catch_up(ed);
        }
        // A number that is half typed counts before it is applied.
        let top = ed.dialogs.top() == Some(ID);
        let next = top && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        if next {
            ui.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
        }
        if top && std::mem::take(&mut self.typing) {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        self.unfinished = false;

        let mut page = self.page;
        let bar = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), HEIGHT));
        let tabs = TABS.map(|text| (text, None));
        if choice(ui, &mut page, &tabs) {
            // Each page keeps its own changes.
            (self.page, self.fresh) = (page, false);
        }
        // A dot in the corner of each page with changes.
        for (i, on) in [self.block_touched(), self.object_touched()].into_iter().enumerate() {
            let edge = bar.min.x + bar.width() * (i + 1) as f32 / 3.0;
            if on {
                ui.painter().circle_filled(egui::pos2(edge - 16.0, bar.center().y), 3.0, theme::ACCENT);
            }
        }
        let bottom = if self.page == 2 { 46.0 } else { 46.0 + 58.0 + 18.0 + 16.0 };
        let size = ui.available_size() - vec2(0.0, bottom);
        let mut stays = true;
        let area = egui::Rect::from_min_size(ui.cursor().min, size);
        ui.allocate_rect(area, egui::Sense::hover());
        let body = egui::UiBuilder::new().max_rect(area).id_salt(("page", self.page));
        {
            let ui = &mut ui.new_child(body);
            ui.set_clip_rect(area.expand(4.0));
            if self.floors.is_empty() {
                note(ui, "Looking for signs, chests and furniture…", theme::MUTED);
            } else {
                match self.page {
                    0 => stays = self.blocks_page(ui, ed),
                    1 => stays = self.furniture_page(ui, ed),
                    _ => {
                        if let Some(p) = self.light.show(ui, ed, &self.floors)
                            && !self.leave(ed, Go::Close)
                        {
                            self.scenery.close(ed, false);
                            locate(ed, p);
                            stays = false;
                        }
                    }
                }
            }
        }
        stays = stays && self.bottom(ui, ed, next);
        self.typing = controls::typing(ui);
        let marks = self.marks();
        if ed.marks.get(ID).is_none_or(|m| *m != marks) {
            ed.marks.insert(ID, marks);
            ui.ctx().request_repaint();
        }
        self.scenery.open(ui, ed);
        // The panel has its place from its second frame on.
        let now = (self.page, self.opened);
        if let Some(place) = self.place().filter(|_| now != self.looked && !ed.dialogs.fresh) {
            self.looked = now;
            self.scenery.uncover(ui, ed, place);
        }
        ed.details.art.work(ed, ui.ctx());
        stays
    }
}
