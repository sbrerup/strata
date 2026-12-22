//! The open project as a file: open, save, export, and the copy kept against crashes.

use super::dialog::{Answer, Dialog, Footer, Message, Pressed};
use super::editor::{Editor, Tab};
use super::jobs::{Files, Task};
use super::{controls, theme};
use egui::Ui;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use strata_assets::launcher;
use strata_core::amount;
use strata_core::format::{Format, Loaded, Picture, Stamp, load_bytes, load_file, save_project, write_file};
use strata_core::intent::clear_count;
use strata_core::objects::delivery_bounds;
use strata_core::parts::selection_bounds;
use strata_core::recovery::{CHECK, Offer, Origin, Recovery};
use strata_core::{Area, Clip, Error, Result, World, fail};
use strata_edit::Tool;
use strata_edit::camera::Mode;
use strata_plan::delivery::{Delivery, Question, clear_question};

/// More than this cannot be held as a clipboard.
const MOST_INSERTED: i64 = 8_000_000;

/// Where the open project is saved, and as what.
#[derive(Debug, Default)]
pub struct Document {
    pub path: Option<PathBuf>,
    /// What the file held when it was opened or saved here.
    pub stamp: Option<Stamp>,
    /// The revision that is on the disk.
    pub saved: i64,
    /// The title or another detail outside the undo history changed.
    pub details_changed: bool,
    /// Being written now.
    pub saving: bool,
    /// Asked to save once more meanwhile, to this file and to another one.
    again: bool,
    elsewhere: bool,
}
pub struct Guard {
    pub recovery: Recovery,
    next: Instant,
}
impl Guard {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { recovery: Recovery::new(folder), next: Instant::now() + CHECK }
    }
}
pub(super) type Then = Box<dyn FnOnce(&mut Editor)>;

/// A project that comes with Strata.
pub struct Example {
    pub id: &'static str,
    pub name: &'static str,
    bytes: &'static [u8],
    view: Option<(f64, f64)>,
}
macro_rules! examples {
    ($($id:literal $name:literal $file:literal $view:expr;)*) => {
        pub const EXAMPLES: &[Example] = &[$(Example {
            id: $id,
            name: $name,
            bytes: include_bytes!(concat!("../../../../", $file)),
            view: $view,
        }),*];
    };
}
examples! {
    "exampleCottage" "Gabled Cottage  ·  Linked roof" "examples/Gabled Cottage.strata" Some((-1.0, 0.42));
    "exampleAssist" "Assist Castle  ·  Linked towers" "examples/Assist Castle.strata" Some((-2.62, 0.49));
    "exampleCourt" "Four Lanterns Court  ·  Linked arches" "examples/Four Lanterns Court.strata" Some((-2.50, 0.53));
    "exampleViaduct" "Suncrest Viaduct  ·  Repeated spans" "examples/Suncrest Viaduct.strata" Some((0.40, 0.29));
    "exampleShop" "Furnished Shop  ·  Two crews" "examples/Furnished Shop.strata" None;
    "exampleMill" "Briarwind Mill  ·  Full site" "examples/Briarwind Mill.strata" Some((0.57, 0.47));
    "exampleWaterfront" "Waterfront  ·  40 buildings" "trials/waterfront.strata" Some((-2.65, 0.50));
}
/// The project that is open when Strata starts.
pub fn sample() -> World {
    let mill = EXAMPLES.iter().find(|e| e.id == "exampleMill").expect("an example");
    load_bytes(mill.bytes).expect("an example")
}
fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}
/// A title as a file name: only what no system allows is replaced.
pub fn stem(title: &str) -> String {
    let bad = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    let name: String = title.trim().chars().take(140).map(|c| if bad(c) { '_' } else { c }).collect();
    let name = name.trim_end_matches(['.', ' ']);
    let device = |n: &str| {
        let n = n.split('.').next().unwrap_or("").to_ascii_uppercase();
        let numbered = n.len() == 4 && (n.starts_with("COM") || n.starts_with("LPT"));
        ["CON", "PRN", "AUX", "NUL"].contains(&n.as_str())
            || (numbered && n.ends_with(|c: char| c.is_ascii_digit()))
    };
    match name {
        "" => "Untitled".into(),
        n if device(n) => format!("_{n}"),
        n => n.to_owned(),
    }
}

/// What to write, and for whom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// The selection instead of everything.
    pub selection: bool,
    /// Into the folder where the mod looks for files.
    pub to_mod: bool,
    /// Only what changes on the surveyed site.
    pub changes: bool,
}

impl Editor {
    pub fn title(&self) -> &str {
        let title = self.world.title.trim();
        if title.is_empty() { "Untitled" } else { title }
    }
    pub fn modified(&self) -> bool {
        self.document.details_changed || self.world.revision != self.document.saved
    }
    pub fn finish_stroke(&mut self) {
        self.with(|tools, cx| tools.finish_stroke(cx));
    }

    /// Show another project. The one before is gone.
    pub fn load(&mut self, world: World, path: Option<PathBuf>) -> Result {
        // A project with a damaged survey must not replace the one that is open.
        strata_core::survey::survey(&world)?;
        super::play::leave(self);
        self.tools.cancel(&mut self.world);
        self.world = world;
        (self.world.history, self.world.future) = Default::default();
        (self.world.active, self.world.selection) = (None, None);
        self.document = Document { path, saved: self.world.revision, ..Document::default() };
        if let Some(guard) = &mut self.guard {
            guard.recovery.clear();
        }
        (self.note, self.after) = (None, None);
        self.marks.clear();
        self.previews.clear();
        self.redraw = true;
        self.tab = Tab::Blocks;
        self.projects += 1;
        self.first_view = true;
        self.with(|tools, cx| tools.open(cx.world, cx.boxes));
        super::sidebar::loaded(self);
        Ok(())
    }
    fn load_or_warn(&mut self, world: World, path: Option<PathBuf>) -> bool {
        let result = self.load(world, path);
        if let Err(e) = &result {
            self.warn(e.0.clone());
        }
        result.is_ok()
    }
    pub fn new_project(&mut self) {
        self.confirm(|ed| {
            ed.load_or_warn(World::default(), None);
        });
    }
    pub fn open_example(&mut self, id: &str) {
        let Some(example) = EXAMPLES.iter().find(|e| e.id == id) else { return };
        self.confirm(move |ed| {
            let world = match load_bytes(example.bytes) {
                Ok(world) => world,
                Err(e) => return ed.warn(e.0),
            };
            if !ed.load_or_warn(world, None) {
                return;
            }
            match example.view {
                Some((yaw, pitch)) => {
                    ed.first_view = false;
                    ed.look_from(yaw, pitch);
                }
                None => super::dialogs::revisions::show_approved(ed),
            }
            super::parts::choose_linked(ed);
        });
    }
    /// Turn the view and frame the build.
    pub fn look_from(&mut self, yaw: f64, pitch: f64) {
        self.tools.camera.settle();
        (self.tools.camera.yaw, self.tools.camera.pitch) = (yaw, pitch);
        self.tools.fit(&self.world, false);
        self.tools.camera.settle();
    }

    /// Go on once the work is saved or may be lost.
    pub fn confirm(&mut self, then: impl FnOnce(&mut Editor) + 'static) {
        self.finish_stroke();
        if self.tools.waiting() {
            return;
        }
        if self.document.saving {
            self.after_saving = Some(Box::new(then));
            return;
        }
        if !self.modified() {
            return then(self);
        }
        let text = format!("Save changes to {}?", self.title());
        let message = Message::new("Unsaved changes", text)
            .id("unsavedDialog")
            .buttons("Save", "Cancel")
            .other("Discard");
        self.ask(message, |ed, answer| match answer {
            Answer::Yes => ed.save_then(false, Some(Box::new(then))),
            Answer::No => {}
            Answer::Other(_) => then(ed),
        });
    }

    pub fn choose_project(&mut self, insert: bool) {
        let folder = self.settings.folder("lastDirectory");
        let folder = folder.unwrap_or_else(|| launcher::instance_folder().join("schematics"));
        let files = Files::open(if insert { "Insert build" } else { "Open build" })
            .filter("Strata and Minecraft files", &["strata", "litematic", "bp"])
            .filter("Strata projects", &["strata"])
            .filter("Litematica", &["litematic"])
            .filter("Axiom blueprints", &["bp"]);
        let files = if insert { files } else { files.filter("Strata Assist plans", &["json"]) };
        self.choose_file(files.within(Some(folder)), move |ed, path| ed.open_path(path, insert));
    }
    /// Open a file, or take it into the clipboard.
    pub fn open_path(&mut self, path: PathBuf, insert: bool) {
        let name = file_name(&path).to_ascii_lowercase();
        if !insert && name.ends_with(".plan.json") {
            return super::assist::review_file(self, path);
        }
        if insert {
            self.read_project(path, true);
        } else {
            self.confirm(move |ed| ed.read_project(path, false));
        }
    }
    fn read_project(&mut self, path: PathBuf, insert: bool) {
        let file = path.clone();
        let name = file_name(&path);
        let state = self.state();
        self.show_dialog(Opening {
            task: self.task(move || load_file(&file)),
            since: Instant::now(),
            name,
            loaded: None,
            then: Some(Box::new(move |ed, loaded| match loaded {
                // Something that ended meanwhile may have changed the project.
                Ok(loaded) if !insert && ed.state() != state => {
                    ed.confirm(move |ed| ed.take_project(loaded, path, insert));
                }
                Ok(loaded) => ed.take_project(loaded, path, insert),
                Err(e) => ed.warn(e.0),
            })),
        });
    }
    /// Changes with everything that saving would write.
    fn state(&self) -> (u64, i64, bool) {
        (self.projects, self.world.revision, self.document.details_changed)
    }
    fn take_project(&mut self, loaded: Loaded, path: PathBuf, insert: bool) {
        let Loaded { world, stamp } = loaded;
        let scheduled =
            world.extensions.get("ImportWarnings").is_some_and(|w| w.get("ScheduledUpdates").is_some());
        let use_it = move |ed: &mut Editor| {
            if let Some(folder) = path.parent() {
                ed.settings.set("lastDirectory", folder.to_string_lossy().into_owned());
            }
            if insert {
                if let Err(e) = ed.insert(&world) {
                    ed.warn(e.0);
                }
                return;
            }
            let ours = Format::from_path(&path) == Ok(Format::Strata);
            if ed.load_or_warn(world, ours.then_some(path)) {
                ed.document.stamp = ours.then_some(stamp);
                let count = amount(ed.world.count, "block");
                ed.toast(if ours { "Project opened".into() } else { format!("Imported {count}") });
            }
        };
        if !scheduled {
            return use_it(self);
        }
        let text = "The original contains scheduled block or fluid updates. Strata edits a static copy and \
                    cannot reproduce those events. Keep the original file. Continue?";
        let message = Message::new("Scheduled updates", text).buttons("Continue", "Cancel").careful();
        self.ask(message, |ed, answer| {
            if answer == Answer::Yes {
                use_it(ed);
            }
        });
    }
    /// Take a whole project into the clipboard, ready to paste.
    fn insert(&mut self, world: &World) -> Result {
        let bounds = selection_bounds(world);
        if !bounds.valid() || world.count > MOST_INSERTED {
            fail!("Choose a nonempty build up to eight million blocks");
        }
        self.tools.clipboard = Arc::new(Clip::copy(world, bounds, true)?);
        (self.tools.settings.include_parts, self.tools.settings.include_air) = (true, false);
        self.choose_tool(Tool::Paste);
        self.toast("Click to place  ·  R rotates  ·  Esc cancels");
        Ok(())
    }
    /// A file was dropped on the window.
    pub fn drop_file(&mut self, path: PathBuf) {
        // A file that is being chosen is meant for the project that is open now.
        if self.dialogs.any() || self.choosing || self.play.is_some() {
            return;
        }
        let plan = file_name(&path).to_ascii_lowercase().ends_with(".plan.json");
        if !plan && let Err(e) = Format::from_path(&path) {
            return self.toast(e.0);
        }
        self.open_path(path, false);
    }

    pub fn save(&mut self, elsewhere: bool) {
        self.save_then(elsewhere, None);
    }
    fn save_then(&mut self, elsewhere: bool, then: Option<Then>) {
        self.finish_stroke();
        if self.tools.waiting() {
            return;
        }
        if self.document.saving {
            let d = &mut self.document;
            (d.again, d.elsewhere) = (d.again || !elsewhere, d.elsewhere || elsewhere);
            return;
        }
        if let Some(path) = self.document.path.clone().filter(|_| !elsewhere) {
            let stamp = self.document.stamp.clone();
            return self.write_project(path, stamp, then);
        }
        self.save_as(stem(&self.world.title), then);
    }
    fn save_as(&mut self, name: String, then: Option<Then>) {
        let here = self.document.path.as_ref().and_then(|p| p.parent()).map(PathBuf::from);
        let folder = here.filter(|f| f.is_dir()).or_else(|| self.settings.folder("saveFolder"));
        let files = Files::save("Save Strata project", format!("{name}.strata"))
            .filter("Strata project", &["strata"])
            .within(folder.or_else(home));
        self.choose_file(files, move |ed, path| ed.write_project(path, None, then));
    }
    /// Save, unless the file is no longer what `known` says.
    fn write_project(&mut self, path: PathBuf, known: Option<Stamp>, then: Option<Then>) {
        self.finish_stroke();
        // An edit that still waits for an answer may be refused, so it is not saved.
        let (world, file) = (self.world.snapshot_before_edit(), path.clone());
        let (revision, project) = (self.world.revision, self.projects);
        let details = (self.world.title.clone(), self.world.author.clone(), self.world.description.clone());
        let version = self.world.data_version;
        self.document.saving = true;
        self.write(
            move || match known {
                Some(known) if !known.holds(&file) => Ok(None),
                _ => save_project(&world, &file).map(Some),
            },
            move |ed, written| {
                ed.document.saving = false;
                let again = std::mem::take(&mut ed.document.again);
                let elsewhere = std::mem::take(&mut ed.document.elsewhere);
                let then = then.or(ed.after_saving.take());
                let stamp = match written {
                    Ok(Some(stamp)) => stamp,
                    Ok(None) => return ed.ask_changed(path, then),
                    Err(e) => return ed.ask_unsaved(&path, e, then),
                };
                if let Some(folder) = path.parent() {
                    ed.settings.set("saveFolder", folder.to_string_lossy().into_owned());
                }
                ed.toast(format!("Saved {}", file_name(&path)));
                if ed.projects != project {
                    return;
                }
                // Work went on while the file was written, so only that moment is saved.
                let w = &ed.world;
                let same = (&w.title, &w.author, &w.description) == (&details.0, &details.1, &details.2);
                ed.document.details_changed &= !(same && w.data_version == version);
                (ed.document.path, ed.document.stamp) = (Some(path.clone()), Some(stamp.clone()));
                ed.document.saved = revision;
                if !ed.modified()
                    && let Some(guard) = &mut ed.guard
                {
                    guard.recovery.clear();
                }
                // A question that came up since then does not hold up what was asked before it.
                if again && ed.modified() {
                    ed.document.elsewhere = elsewhere;
                    ed.write_project(path, Some(stamp), then);
                } else if elsewhere {
                    ed.save_as(stem(&ed.world.title), then);
                } else if let Some(then) = then {
                    ed.confirm(then);
                }
            },
        );
    }

    /// Somebody else has written the file since it was opened or saved here.
    fn ask_changed(&mut self, path: PathBuf, then: Option<Then>) {
        let name = file_name(&path);
        let message = Message::new(
            "Someone else changed this file",
            format!("“{name}” is not the version you opened."),
        )
        .id("changedDialog")
        .note("Another window or program has saved it since. Save your work as a copy to keep both.")
        .buttons("Save a copy…", "Cancel")
        .other("Replace the file");
        let copy = format!("{} (copy)", path.file_stem().unwrap_or_default().to_string_lossy());
        self.ask(message, move |ed, answer| match answer {
            Answer::Yes => ed.save_as(copy, then),
            Answer::No => {}
            Answer::Other(_) => ed.write_project(path, None, then),
        });
    }
    /// The file could not be written.
    fn ask_unsaved(&mut self, path: &Path, reason: Error, then: Option<Then>) {
        let text = format!("“{}” could not be saved.", file_name(path));
        let message = Message::new("Not saved", text)
            .id("notSavedDialog")
            .note(format!("{}\n\nYour work is still open here.", reason.0))
            .buttons("Save elsewhere…", "Cancel");
        let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        self.ask(message, move |ed, answer| {
            if answer == Answer::Yes {
                ed.save_as(name, then);
            }
        });
    }

    /// Write the build for a mod. Checks first, then the questions, then the file dialog.
    pub fn export(&mut self, format: Format, how: Export) {
        self.finish_stroke();
        if how.selection && self.world.selection.is_none() {
            return self.toast("Select a region first  ·  V");
        }
        if self.tools.waiting() {
            return;
        }
        let selection = self.world.selection.filter(|_| how.selection);
        let world = self.world.snapshot();
        if how.changes {
            return self.later(
                move || Delivery::prepare(&world, selection),
                move |ed, ready| match ready {
                    Ok(d) => {
                        let questions = d.questions();
                        ed.ask_each(questions, move |ed| ed.export_to(d.package, d.area, format, how));
                    }
                    Err(e) => ed.warn(e.0),
                },
            );
        }
        self.later(
            move || {
                let area = selection.unwrap_or_else(|| delivery_bounds(&world));
                let report = strata_plan::checks::review_export(&world, area);
                Ok((report, clear_count(&world, area)?, world, area))
            },
            move |ed, ready| {
                let (report, cleared, world, area) = match ready {
                    Ok(ready) => ready,
                    Err(e) => return ed.warn(e.0),
                };
                let checked = ed.world.revision;
                let go_on = move |ed: &mut Editor| {
                    // Repairs from the review go along.
                    let world = if ed.world.revision == checked { world } else { ed.world.snapshot() };
                    let question = clear_question(cleared).into_iter().collect();
                    ed.ask_each(question, move |ed| ed.export_to(world, area, format, how));
                };
                match report {
                    Some(report) => super::dialogs::checks::before_export(ed, area, report, go_on),
                    None => go_on(ed),
                }
            },
        );
    }
    /// Go on once every question is answered with yes.
    pub fn ask_each(&mut self, mut questions: Vec<Question>, then: impl FnOnce(&mut Editor) + 'static) {
        if questions.is_empty() {
            return then(self);
        }
        let q = questions.remove(0);
        let message = Message::new(q.title, q.text).note(q.details).buttons(q.confirm, "Cancel").careful();
        self.ask(message, move |ed, answer| {
            if answer == Answer::Yes {
                ed.ask_each(questions, then);
            }
        });
    }
    fn export_to(&mut self, world: World, area: Area, format: Format, how: Export) {
        let folder = if how.to_mod {
            match launcher::mod_folder(format) {
                Ok(folder) => Some(folder),
                Err(e) => return self.warn(e.0),
            }
        } else {
            self.settings.folder("exportFolder").or_else(home)
        };
        let (extension, kind) = match format {
            Format::Axiom => ("bp", "Axiom blueprint"),
            Format::Litematica => ("litematic", "Litematica schematic"),
            Format::Strata => ("strata", "Strata project"),
        };
        let files =
            Files::save(&format!("Export {extension}"), format!("{}.{extension}", stem(&world.title)))
                .filter(kind, &[extension])
                .within(folder);
        self.choose_file(files, move |ed, path| {
            ed.take_picture(move |ed, picture| {
                let file = path.clone();
                let write = move || write_file(&world, &file, area, picture.as_ref());
                ed.write(write, move |ed, written| ed.exported(&path, !how.to_mod, written));
            });
        });
    }
    /// Say how writing an exported file went, and remember its folder.
    pub fn exported(&mut self, path: &Path, remember: bool, written: Result) {
        match written {
            Ok(()) => {
                if let Some(folder) = path.parent().filter(|_| remember) {
                    self.settings.set("exportFolder", folder.to_string_lossy().into_owned());
                }
                self.toast(format!("Exported {}", file_name(path)));
            }
            Err(e) => self.warn(e.0),
        }
    }
    /// Choose where to export something else than a build, such as a picture or a list.
    pub fn export_file(
        &mut self,
        name: String,
        kind: &str,
        extension: &'static str,
        write: impl FnOnce(&Path) -> Result + Send + 'static,
    ) {
        let files = Files::save(&format!("Export {extension}"), format!("{name}.{extension}"))
            .filter(kind, &[extension])
            .within(self.settings.folder("exportFolder").or_else(home));
        self.choose_file(files, move |ed, path| {
            let file = path.clone();
            ed.write(move || write(&file), move |ed, written| ed.exported(&path, true, written));
        });
    }
    pub fn export_picture(&mut self) {
        self.finish_stroke();
        self.take_picture(|ed, picture| {
            let Some(picture) = picture else { return ed.warn("The picture could not be drawn.") };
            let name = stem(&ed.world.title);
            ed.export_file(name, "PNG picture", "png", move |path| write_png(&picture, path));
        });
    }
    /// The view without tools and marks, as the next frame draws it.
    pub fn take_picture(&mut self, then: impl FnOnce(&mut Editor, Option<Picture>) + 'static) {
        self.pictures.push(Box::new(then));
        (self.workers.wake)();
    }

    /// Keep the copy for a crash up to date. Called in every frame, and by the clock.
    pub(super) fn guard_work(&mut self) {
        if self.guard.as_ref().is_none_or(|g| Instant::now() < g.next) {
            return;
        }
        let (origin, modified) = (self.origin(), self.modified());
        let Some(guard) = &mut self.guard else { return };
        guard.next = Instant::now() + CHECK;
        if let Some(message) = guard.recovery.tick(&self.world, &origin, modified) {
            self.toast(message);
        }
    }
    /// Bring the copy up to date and wait for it, because the program may end at any moment.
    /// False when there are changes that could not be kept.
    pub fn keep_work(&mut self) -> bool {
        let _ = self.settings.write();
        let (origin, modified) = (self.origin(), self.modified());
        let Some(guard) = &mut self.guard else { return !modified };
        guard.recovery.wait();
        guard.recovery.update(&self.world, &origin, modified);
        guard.recovery.wait();
        !modified || guard.recovery.kept()
    }
    /// The program met a mistake of its own and has to stop. Keeps the work, and says what
    /// became of it.
    pub fn rescue(&mut self) -> &'static str {
        let kept = catch_unwind(AssertUnwindSafe(|| (self.modified(), self.keep_work())));
        match kept {
            Ok((false, _)) => "All your work was saved.",
            Ok((_, true)) => "Your work was kept. Start Strata again to get it back.",
            _ => "Your last changes could not be kept.",
        }
    }
    fn origin(&self) -> Origin {
        let path = self.document.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let digest = self.document.stamp.as_ref().map(|s| s.digest);
        Origin { path: path.unwrap_or_default(), digest }
    }
    /// When the copy has to be looked at again, or None while there is nothing to lose.
    pub(super) fn guard_due(&self) -> Option<Duration> {
        let guard = self.guard.as_ref()?;
        let needed = self.modified() || guard.recovery.busy();
        needed.then(|| guard.next.saturating_duration_since(Instant::now()))
    }
    /// Offer the work that another run left behind.
    pub fn offer_recovery(&mut self) {
        let Some(guard) = &self.guard else { return };
        let (offer, message) = guard.recovery.offer();
        if let Some(message) = message {
            self.toast(message);
        }
        let Some(Offer { world, origin, written, copy }) = offer else { return };
        let title = if world.title.trim().is_empty() { "Untitled" } else { world.title.trim() };
        let mut note = format!("Recover the copy from {}?", strata_platform::local_time(written));
        let path = (!origin.path.is_empty()).then(|| PathBuf::from(&origin.path));
        let newer = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).is_ok_and(|m| m > written);
        let newer = path.as_ref().is_some_and(newer);
        if path.is_some() {
            let also = if newer { "is newer than this copy. It " } else { "" };
            note.push_str(&format!(
                "\n\nYour saved file {also}stays as it is until you save:\n{}",
                origin.path
            ));
        }
        let message =
            Message::new("Recover unsaved work", format!("Strata closed before “{title}” was saved."))
                .id("recovery")
                .note(note)
                .buttons("Recover", "Not now")
                .other("Delete copy");
        self.ask(message, move |ed, answer| match answer {
            Answer::Yes => ed.confirm(move |ed| {
                if !ed.load_or_warn(world, path) {
                    return;
                }
                ed.document.details_changed = true;
                // Saving asks when the file is not the one that this work began with. Older
                // copies do not say, so then its age decides.
                ed.document.stamp = origin.digest.or(newer.then_some([0; 32])).map(Stamp::of);
                if let Some(guard) = &mut ed.guard {
                    guard.recovery.adopt(copy, &ed.world, &origin);
                }
                ed.toast("Recovered unsaved work    ·    Save to keep it");
            }),
            Answer::No => {}
            Answer::Other(_) => {
                copy.delete();
                ed.offer_recovery();
            }
        });
    }
    /// The window should close: ask about unsaved work first.
    pub fn quit(&mut self) {
        if self.dialogs.any() {
            // Like Alt+F4 in a window of its own.
            return self.dialogs.dismiss();
        }
        super::play::leave(self);
        self.confirm(|ed| {
            if let Some(guard) = &mut ed.guard {
                guard.recovery.clear();
            }
            let _ = ed.settings.write();
            ed.actions.push(super::editor::WindowAction::Close);
        });
    }
    /// The same while the window is minimized. True when a dialog is open there, which has to
    /// be seen before it is answered.
    pub fn quit_unseen(&mut self) -> bool {
        if !self.dialogs.any() {
            self.quit();
        }
        self.dialogs.any()
    }

    pub fn stored_mode(&self) -> Mode {
        match self.settings.text("camera/mode") {
            Some("perspective") => Mode::Perspective,
            Some("orthographic") => Mode::Orthographic,
            _ => Mode::Free,
        }
    }
}
/// A file is being read. The project waits, so that nothing is done to it that would be lost.
struct Opening {
    name: String,
    since: Instant,
    task: Task<Loaded>,
    loaded: Option<Result<Loaded>>,
    then: Option<Box<dyn FnOnce(&mut Editor, Result<Loaded>)>>,
}
impl Opening {
    /// Most files are there before anybody could read a message.
    const QUIET: Duration = Duration::from_millis(250);
}
impl Dialog for Opening {
    fn id(&self) -> &'static str {
        "openingDialog"
    }
    fn title(&self) -> String {
        "Open build".into()
    }
    fn unseen(&self) -> bool {
        self.since.elapsed() < Self::QUIET
    }
    fn show(&mut self, ui: &mut Ui, _: &mut Editor) -> bool {
        self.loaded = self.task.poll();
        if self.loaded.is_none() && !self.task.running() {
            self.loaded = Some(Err(Error("The computer is too busy. Try again.".into())));
        }
        controls::note(ui, &format!("Opening {}…", self.name), theme::TEXT);
        ui.ctx().request_repaint_after(Self::QUIET.saturating_sub(self.since.elapsed()));
        let pressed = Footer { primary: "", ..Footer::default() }.show(ui);
        self.loaded.is_none() && pressed == Pressed::None
    }
    fn closed(&mut self, ed: &mut Editor) {
        if let (Some(loaded), Some(then)) = (self.loaded.take(), self.then.take()) {
            then(ed, loaded);
        }
    }
}
pub fn write_png(picture: &Picture, path: &Path) -> Result {
    strata_core::format::save_atomic(path, &strata_picture::png(picture)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        let names = ["Mühle am Bach", " a/b:c? ", "...", "con", "COM1.x", "Console", "東屋"].map(stem);
        assert_eq!(names, ["Mühle am Bach", "a_b_c_", "Untitled", "_con", "_COM1.x", "Console", "東屋"]);
    }
    #[test]
    fn examples_open() {
        for example in EXAMPLES {
            let world = load_bytes(example.bytes).unwrap();
            assert!(world.count > 0, "{}", example.id);
        }
        assert_eq!(sample().title, "Briarwind Mill");
    }
}
