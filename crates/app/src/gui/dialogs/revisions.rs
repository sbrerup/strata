//! "Review and revisions": saved states of the design, what changed since each, and comments
//! on places.

use super::site::list::{Did, List, dated, says, text};
use super::site::model::{self, BESIDE, Differences, Drawing, Model};
use super::site::problem;
use crate::gui::controls::{field, muted, note};
use crate::gui::dialog::{Answer, Dialog, Footer, Message, Pressed, entered};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, tip};
use egui::{Ui, Vec2, vec2};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use strata_assets::Look;
use strata_core::{Area, Pos, Result, World};
use strata_edit::camera::Mode;
use strata_plan::revisions::{
    CellChange, Checkpoint, Client, Pin, Revision, SavedView, adopt, approved_id, cell_line, compare_each,
    pin, pins, restore, revision_design, revision_view, revisions,
};

const NAME: &str = "Revisions";
const RESTORE: &str = "Restore revision";
const ROW: f32 = 26.0;
/// More changed cells than this are counted, but not all of them are drawn.
const MOST_DRAWN: usize = 60_000;

// ---- What a revision remembers of the window ----

fn client(ed: &Editor) -> Client {
    let pack = ed.assets.pack_path();
    let name = pack.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
    Client {
        version: ed.assets.version().to_owned(),
        pack: name.unwrap_or_default(),
        pack_hash: ed.assets.pack_hash(),
    }
}
/// The camera, planes, hotbar and light as they are now.
pub fn saved_view(ed: &Editor) -> SavedView {
    let (tools, camera) = (&ed.tools, &ed.tools.camera);
    SavedView {
        target: camera.target.to_array(),
        yaw: camera.yaw,
        pitch: camera.pitch,
        distance: camera.distance,
        ortho: camera.flat(),
        clip: tools.planes.cut,
        shadows: ed.shadows,
        grid: ed.grid,
        terrain: tools.settings.show_site,
        night: ed.night,
        plane: tools.planes.origin,
        axis: tools.planes.axis,
        palette: tools.hotbar.to_vec(),
        slot: tools.slot,
        selection: ed.world.selection,
        client: Some(client(ed)),
    }
}
/// Look at the build as a revision does. The design stays as it is.
fn recall(ed: &mut Editor, view: &SavedView) {
    ed.set_plane(view.axis);
    let mode = match ed.tools.camera.mode {
        _ if view.ortho => Mode::Orthographic,
        Mode::Orthographic => Mode::Perspective,
        mode => mode,
    };
    ed.set_mode(mode);
    let tools = &mut ed.tools;
    if let Ok(palette) = view.palette.clone().try_into() {
        tools.hotbar = palette;
    }
    tools.slot = view.slot.min(tools.hotbar.len() - 1);
    tools.settings.selected = tools.hotbar[tools.slot];
    (tools.planes.origin, tools.planes.cut) = (view.plane, view.clip);
    tools.settings.show_site = view.terrain;
    tools.camera.settle();
    tools.camera.target = view.target.into();
    (tools.camera.yaw, tools.camera.pitch) = (view.yaw, view.pitch);
    tools.camera.distance = view.distance;
    ed.world.selection = view.selection;
    (ed.grid, ed.shadows, ed.night, ed.first_view) = (view.grid, view.shadows, view.night, false);
    if let Some(warning) = view.client_warning(&client(ed)) {
        ed.toast(warning);
    }
}
/// Open a finished project as it was approved.
pub fn show_approved(ed: &mut Editor) {
    let Some(id) = approved_id(&ed.world).map(str::to_owned) else { return };
    if let Ok(view) = revision_view(&ed.world, &id) {
        recall(ed, &view);
        ed.tools.fit(&ed.world, false);
    }
}
/// What the pictures of the build cannot promise.
fn preview_notes(ed: &Editor) -> String {
    let client = client(ed);
    let source = match ed.assets.has_client() {
        true => format!("Java {}", client.version),
        false => "No client JAR · placeholder models".into(),
    };
    let pack = if client.pack.is_empty() { "Default resources" } else { &client.pack };
    let mut lines = vec![
        format!("{} · {source} · {pack}", if ed.night { "Night" } else { "Day" }),
        "Check in Minecraft before delivery. Lighting, special models, pose, glyphs, animation and pack \
         effects are approximate."
            .into(),
    ];
    if ed.night {
        lines.push("Night estimates use up to 32 nearby light sources without wall occlusion.".into());
    }
    if ed.assets.full() {
        lines.push("The block atlas filled up. Some textures are missing.".into());
    }
    lines.extend(ed.warnings.iter().map(|w| (*w).to_owned()));
    lines.join("\n")
}

// ---- The dialog ----

struct Revisions {
    notes: String,
    /// The state of the project that the lists show.
    revision: i64,
    all: Vec<Revision>,
    labels: Vec<String>,
    chosen: Option<usize>,
    pins: Vec<Pin>,
    pinned: Option<usize>,
    /// The revision that is compared, or was last.
    asked: Option<(String, i64)>,
    task: Task<Compared>,
    compared: Option<Compared>,
    failed: String,
    cell: Option<usize>,
    /// Which list has the arrow keys.
    active: usize,
    name: String,
    comment: String,
    /// A checkpoint is being written.
    saving: Rc<Cell<bool>>,
    /// The id of one that was added, to choose it.
    added: Rc<RefCell<Option<String>>>,
    done: Rc<Cell<bool>>,
    /// Rows of all lists together that fit into the window.
    room: usize,
    /// What the chosen revision says about its view, and the exact resource pack.
    view: Option<(String, String)>,
    model: Option<Model>,
}
struct Compared {
    summary: String,
    cells: Vec<(Pos, String)>,
    drawing: Option<Drawing>,
}
pub fn open(ed: &mut Editor) {
    let mut dialog = Revisions {
        notes: preview_notes(ed),
        revision: i64::MIN,
        all: Vec::new(),
        labels: Vec::new(),
        chosen: None,
        pins: Vec::new(),
        pinned: None,
        asked: None,
        task: Task::default(),
        compared: None,
        failed: String::new(),
        cell: None,
        active: 0,
        name: String::new(),
        comment: String::new(),
        saving: Rc::default(),
        added: Rc::default(),
        done: Rc::default(),
        room: ed.viewport.rect.map_or(16, |v| ((v.height() - 310.0) / ROW) as usize).clamp(6, 12),
        view: None,
        model: None,
    };
    dialog.list(ed);
    dialog.chosen = dialog.all.iter().position(|r| r.approved).or(dialog.chosen);
    ed.show_dialog(dialog);
}
fn compare(w: &World, id: &str, look: &Look) -> Result<Compared> {
    let Some(old) = revision_design(w, id)? else {
        strata_core::fail!("Unable to find the chosen revision.");
    };
    let mut seen = Differences::default();
    let found = compare_each(&old, w, |p, change| {
        let (cells, id) = match change {
            CellChange::Added => (&mut seen.added, w.get(p)),
            CellChange::Updated => (&mut seen.changed, w.get(p)),
            CellChange::Removed => (&mut seen.removed, old.get(p)),
            CellChange::Clear => return,
        };
        if cells.len() < MOST_DRAWN {
            cells.push((p, id));
        }
    })?;
    let cells = found.samples.iter().map(|p| (*p, cell_line(&old, w, *p))).collect();
    Ok(Compared { summary: found.summary(), cells, drawing: Some(seen.draw(look)) })
}
impl Revisions {
    /// Read the lists again when the project changed. The chosen revision stays chosen.
    fn list(&mut self, ed: &Editor) {
        let added = self.added.take();
        if self.revision == ed.world.revision && added.is_none() {
            return;
        }
        let before = added.or_else(|| self.id());
        self.revision = ed.world.revision;
        self.all = revisions(&ed.world);
        self.labels = self.all.iter().map(|r| dated(&r.label())).collect();
        let same = |id: String| self.all.iter().position(|r| r.id == id);
        self.chosen = before.and_then(same).or((!self.all.is_empty()).then_some(0));
        self.pins = pins(&ed.world);
        self.pinned = self.pinned.filter(|i| *i < self.pins.len());
    }
    fn id(&self) -> Option<String> {
        self.chosen.and_then(|i| self.all.get(i)).map(|r| r.id.clone())
    }
    fn compare(&mut self, ui: &Ui, ed: &mut Editor) {
        let now = self.id().map(|id| (id, self.revision));
        if self.asked != now {
            self.asked.clone_from(&now);
            self.task = Task::default();
            let view = now.as_ref().and_then(|(id, _)| revision_view(&ed.world, id).ok());
            self.view = view.and_then(|view| {
                let line = view.summary(&client(ed))?;
                Some((line, view.client.map(|c| c.pack_hash).unwrap_or_default()))
            });
            match now {
                Some((id, _)) => {
                    let (w, look) = (ed.world.snapshot(), ed.assets.look());
                    self.task = ed.task(move || compare(&w, &id, &look));
                }
                None => self.compared = None,
            }
        }
        match self.task.poll() {
            Some(Ok(mut compared)) => {
                if let Some(drawing) = compared.drawing.take() {
                    drawing.show(ui, ed);
                }
                self.cell = None;
                (self.compared, self.failed) = (Some(compared), String::new());
            }
            Some(Err(e)) => {
                model::hide(ed);
                (self.compared, self.failed) = (None, e.0);
            }
            None => {}
        }
    }
    fn save(&mut self, ed: &mut Editor, approve: bool) {
        let (w, view) = (ed.world.snapshot(), saved_view(ed));
        let (name, project) = (std::mem::take(&mut self.name), ed.projects);
        let (saving, added, typed) = (self.saving.clone(), self.added.clone(), name.clone());
        saving.set(true);
        let work = move || Checkpoint::new(&w, &typed, approve, &view);
        ed.later(work, move |ed, made| {
            saving.set(false);
            match made {
                Ok(checkpoint) if ed.projects == project => {
                    let id = checkpoint.id.clone();
                    let edit = if approve { "Approve revision" } else { "Checkpoint" };
                    let add = |w: &mut World| {
                        checkpoint.add(w);
                        Ok(())
                    };
                    ed.apply_then(edit, add, move |_| *added.borrow_mut() = Some(id));
                }
                Ok(_) => {}
                Err(e) => problem(ed, NAME, e),
            }
        });
    }
    /// Unpacked on a worker, and then one edit.
    fn restore(ed: &mut Editor, id: String) {
        let (mut w, revision) = (ed.world.snapshot(), (ed.projects, ed.world.revision));
        let work = move || {
            w.begin(RESTORE);
            restore(&mut w, &id)?;
            w.commit();
            Ok(w)
        };
        ed.later(work, move |ed, restored| match restored {
            Ok(old) if (ed.projects, ed.world.revision) == revision => without_connections(ed, |ed| {
                ed.apply(RESTORE, |w| {
                    if let Some(edit) = &mut w.active {
                        edit.allow_detail_change = true;
                    }
                    adopt(w, &old)
                });
            }),
            Ok(_) => ed.toast("The design changed. Restore the revision again."),
            Err(e) => problem(ed, NAME, e),
        });
    }
    fn ask_restore(&self, ed: &mut Editor) {
        let Some(id) = self.id() else { return };
        let text = "Replace the current design with this revision? The review archive is preserved. You can \
                    undo the restore.";
        let message = Message::new(RESTORE, text).id("restoreDialog").buttons("Restore design", "Cancel");
        let done = self.done.clone();
        ed.ask(message.careful(), move |ed, answer| {
            if answer == Answer::Yes {
                done.set(true);
                Self::restore(ed, id);
            }
        });
    }
    /// Select a place and glide there. False when the dialog covers the whole view and has to
    /// make room.
    fn go(&self, ui: &Ui, ed: &mut Editor, area: Area) -> bool {
        ed.with(|tools, cx| tools.select(cx.world, Some(area)));
        if ed.tools.planes.hides(area.lo) {
            ed.tools.planes.cut = false;
        }
        let beside = self.model.as_ref().is_some_and(|m| m.frame(ui, ed, area, 9.0));
        if !beside {
            ed.tools.fit(&ed.world, false);
        }
        beside
    }
    /// The name for a new revision and the buttons that save it.
    fn name_row(&mut self, ui: &mut Ui, ed: &mut Editor) {
        ui.horizontal(|ui| {
            let room = !self.saving.get();
            let enabled = room && !self.name.trim().is_empty();
            let make = |text, tip| Button { text, tip, kind: Kind::Boxed, enabled, ..Button::default() };
            let save = make("Checkpoint", "");
            let approve = make("Approve current", "Save the current design as the approved revision");
            let taken = save.width(ui).ceil() + approve.width(ui).ceil() + 2.0 * (20.0 + 8.0);
            let hint = if room { "Name this revision" } else { "Saving the revision…" };
            let name = wide_field(ui, "revisionName", &mut self.name, hint, taken, room);
            if ed.dialogs.fresh {
                name.request_focus();
            }
            let enter = name.lost_focus() && entered(ui);
            if enter && !enabled {
                // A name is still to come.
                name.request_focus();
            }
            let (save, approve) = (save.add(ui).clicked() || (enter && enabled), approve.add(ui).clicked());
            if save || approve {
                self.save(ed, approve);
            }
        });
    }
    /// What changed since the chosen revision, in words.
    fn summary(&self, ui: &mut Ui) {
        if self.chosen.is_none() {
            muted(
                ui,
                "Name a checkpoint to save this view, palette and design. You can compare or restore it here \
                 later.",
            );
            return;
        }
        // Every revision takes the same three lines, so the lists stay where they are.
        if !self.failed.is_empty() {
            note(ui, &self.failed, theme::PROBLEM);
        } else {
            let quiet = if self.task.running() { theme::DISABLED } else { theme::TEXT };
            let text = self.compared.as_ref().map_or("Comparing with the current design…", |c| &c.summary);
            says(note(ui, text, quiet), "revisionSummary", text);
        }
        let cells = self.compared.as_ref().map(|c| c.cells.len());
        muted(
            ui,
            match cells {
                Some(0) => "No changed blocks.",
                Some(_) => "Double-click a changed cell or press Enter to frame it.",
                None => "",
            },
        );
        let (line, hash) = self.view.as_ref().map_or(("", ""), |v| (&v.0, &v.1));
        tip(muted(ui, line), hash);
    }
}
/// A field that leaves `taken` for the buttons after it.
pub(super) fn wide_field(
    ui: &mut Ui,
    name: &str,
    text: &mut String,
    hint: &str,
    taken: f32,
    enabled: bool,
) -> egui::Response {
    let place = ui.allocate_space(vec2(ui.available_width() - taken, HEIGHT)).1;
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt(name));
    if !enabled {
        inner.disable();
    }
    field(&mut inner, name, text, hint, place.width())
}
/// Fences, panes and walls stay exactly as another design has them.
pub(super) fn without_connections(ed: &mut Editor, act: impl FnOnce(&mut Editor)) {
    let before = std::mem::replace(&mut ed.tools.settings.connect, false);
    act(ed);
    ed.tools.settings.connect = before;
}
impl Dialog for Revisions {
    fn id(&self) -> &'static str {
        "revisionsDialog"
    }
    fn title(&self) -> String {
        "Review and revisions".into()
    }
    fn size(&self) -> Vec2 {
        vec2(710.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.model.get_or_insert_with(|| Model::new(ui, ed));
        self.list(ed);
        self.compare(ui, ed);
        // Rows for each list. They depend on what the project has and not on what is chosen,
        // so nothing moves while going through the revisions.
        let high = |rows: usize| rows as f32 * ROW + 2.0;
        let pin_rows = self.pins.len().min(3);
        let rest = self.room - pin_rows;
        let rows = self.all.len().min((rest / 2).clamp(2, 6));
        let cell_rows = (rest - rows).min(8);
        let mut stays = true;

        muted(ui, &self.notes).named("previewNotes");
        self.name_row(ui, ed);
        let width = ui.available_width();
        if !self.all.is_empty() {
            let list = List {
                name: "revisionList",
                size: vec2(width, high(rows)),
                row: ROW,
                count: self.all.len(),
                columns: &[],
                keys: self.active == 0,
                opens: true,
            };
            let did = list.show(ui, &mut self.chosen, |ui, i, cell, color| {
                text(ui, cell[0], &self.labels[i], 400, color);
            });
            if did != Did::Nothing {
                self.active = 0;
            }
        }
        self.summary(ui);
        let lists_end = ui.cursor().min.y + if self.all.is_empty() { 0.0 } else { high(cell_rows) + 8.0 };
        if let Some(compared) = self.compared.as_ref().filter(|c| !c.cells.is_empty()) {
            let list = List {
                name: "Changed blocks",
                size: vec2(width, high(cell_rows).min(high(compared.cells.len()))),
                row: ROW,
                count: compared.cells.len(),
                columns: &[],
                keys: self.active == 1,
                opens: true,
            };
            let did = list.show(ui, &mut self.cell, |ui, i, cell, color| {
                text(ui, cell[0], &compared.cells[i].1, 400, color);
            });
            if did != Did::Nothing {
                self.active = 1;
            }
            if let (Did::Open, Some(at)) = (did, self.cell.map(|i| compared.cells[i].0)) {
                stays &= self.go(ui, ed, Area::at(at));
            }
        }
        ui.add_space((lists_end - ui.cursor().min.y).max(0.0));
        let chosen = self.id();
        ui.horizontal(|ui| {
            let mut clicked = |text| {
                let b = Button { text, kind: Kind::Boxed, enabled: chosen.is_some(), ..Button::default() };
                b.add(ui).clicked()
            };
            let (view, design) = (clicked("Recall view and palette"), clicked("Restore design…"));
            if let Some(id) = chosen.as_ref().filter(|_| view) {
                match revision_view(&ed.world, id) {
                    Ok(view) => {
                        recall(ed, &view);
                        stays = false;
                    }
                    Err(e) => problem(ed, "View", e),
                }
            }
            if design {
                self.ask_restore(ed);
            }
        });
        if !self.pins.is_empty() {
            let list = List {
                name: "Pinned comments",
                size: vec2(width, high(pin_rows)),
                row: ROW,
                count: self.pins.len(),
                columns: &[],
                keys: self.active == 2,
                opens: true,
            };
            let did = list.show(ui, &mut self.pinned, |ui, i, cell, color| {
                text(ui, cell[0], &self.pins[i].label(), 400, color);
            });
            if did != Did::Nothing {
                self.active = 2;
            }
            if let (Did::Open, Some(area)) = (did, self.pinned.map(|i| self.pins[i].area)) {
                stays &= self.go(ui, ed, area);
            }
        }
        let selection = ed.world.selection;
        ui.horizontal(|ui| {
            let ready = selection.is_some() && !self.comment.trim().is_empty();
            let pin_it =
                Button { text: "Pin comment", kind: Kind::Boxed, enabled: ready, ..Button::default() };
            let taken = pin_it.width(ui).ceil() + 28.0;
            let hint = match selection {
                Some(_) => "Comment on the current selection",
                None => "Select a region in the editor to pin a comment",
            };
            let some = selection.is_some();
            let comment = wide_field(ui, "Comment on selection", &mut self.comment, hint, taken, some);
            let enter = comment.lost_focus() && entered(ui) && ready;
            if pin_it.add(ui).clicked() || enter {
                ed.apply("Pin comment", |w| pin(w, selection, &self.comment));
                stays = false;
            }
        });
        let pressed = Footer { cancel: "Close", primary: "", ..Footer::default() }.show(ui);
        stays && pressed == Pressed::None && !self.done.get()
    }
    fn closed(&mut self, ed: &mut Editor) {
        model::hide(ed);
    }
}
