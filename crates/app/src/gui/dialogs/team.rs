//! "Team review": drafts of one approved project that several people share through a folder.
//! The outlines of what others changed come by themselves; merging is always a choice.

mod compare;

use super::revisions::wide_field;
use super::site::list::{Did, List, middle, text};
use super::site::model::{BESIDE, boxes, mark};
use super::site::problem;
use crate::gui::controls::{button_row, muted, note, separator};
use crate::gui::dialog::{Answer, Dialog, Footer, Message, Pressed, entered};
use crate::gui::editor::Editor;
use crate::gui::jobs::{Files, Task};
use crate::gui::theme;
use crate::gui::widgets::Name;
use egui::{Ui, Vec2, vec2};
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::time::Duration;
use strata_core::{Error, World};
use strata_edit::Color;
use strata_plan::revisions::approved_id;
use strata_plan::team::{News, PeerFile, PeerView, Sharing, component_path, save_component};

pub(super) const NAME: &str = "Team review";
/// What a peer changed, and what both changed.
const PEER: Color = [0x75, 0xba, 0xff, 255];
const CLASH: Color = [0xff, 0x64, 0x64, 255];
const MARKS: &str = "team";

/// Sharing while a project is open.
#[derive(Default)]
pub struct State {
    sharing: Option<Sharing>,
    view: PeerView,
    /// A comparison draws outlines of its own.
    quiet: bool,
}
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "State({:?}, {:?})", self.file(), self.view)
    }
}
impl Drop for State {
    fn drop(&mut self) {
        // The program closes. A draft that is being written gets a moment, but a folder on a
        // network that went away must not hold up the end.
        if let Some(sharing) = self.sharing.take() {
            let (done, wait) = channel();
            std::thread::spawn(move || {
                sharing.finish();
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(Duration::from_secs(3));
        }
    }
}
impl State {
    /// Our draft in the shared folder.
    pub fn file(&self) -> Option<&Path> {
        self.sharing.as_ref().map(|s| s.file.as_path())
    }
    pub fn peers(&self) -> &[PeerFile] {
        &self.view.peers
    }
}
/// Stop sharing drafts.
pub fn leave(ed: &mut Editor) {
    ed.team.sharing = None;
    ed.team.view = PeerView::default();
    ed.marks.remove(MARKS);
}
fn begin(ed: &mut Editor, sharing: Sharing, first: Vec<News>) {
    leave(ed);
    let file = sharing.file.clone();
    ed.team.sharing = Some(sharing);
    receive(ed, first);
    ed.jobs.push(Box::new(move |ed| {
        // Sharing ended, or began again with another file.
        if ed.team.file() != Some(&file) {
            return true;
        }
        let Some(sharing) = &mut ed.team.sharing else { return true };
        sharing.update(&ed.world);
        let news = sharing.news();
        receive(ed, news);
        false
    }));
}
fn receive(ed: &mut Editor, news: Vec<News>) {
    for news in news {
        match news {
            News::Peers(view, toast) => {
                ed.team.view = view;
                outline(ed);
                if toast {
                    ed.toast(PeerView::TOAST);
                }
            }
            News::Ended(why) => {
                leave(ed);
                ed.toast(why);
            }
        }
    }
}
fn outline(ed: &mut Editor) {
    let view = &ed.team.view;
    let draw = |cells: &[_], color, fill| {
        boxes(cells.iter().copied()).into_iter().map(move |b| mark(b, color, fill)).collect::<Vec<_>>()
    };
    let mut marks = draw(&view.changed, PEER, 0.04);
    marks.extend(draw(&view.clashes, CLASH, 0.13));
    if marks.is_empty() || ed.team.quiet {
        ed.marks.remove(MARKS);
    } else {
        ed.marks.insert(MARKS, marks);
    }
}

// ---- Team review ----

struct Team {
    chosen: Option<PathBuf>,
}
pub fn open(ed: &mut Editor) {
    ed.show_dialog(Team { chosen: None });
}
const COMPONENT: (&str, &[&str]) = ("Strata component", &["strata"]);
/// Files are looked for in the shared folder first.
fn shelf(ed: &Editor) -> Option<PathBuf> {
    let shared = ed.team.sharing.as_ref().map(|s| s.folder.clone());
    shared.or_else(|| ed.settings.folder("lastDirectory"))
}
fn share(ed: &mut Editor) {
    if approved_id(&ed.world).is_none() {
        return ed.ask(Message::new(NAME, "Approve a common revision before sharing."), |_, _| ());
    }
    let files = Files::folder("Shared project folder").within(shelf(ed));
    ed.choose_file(files, |ed, folder| {
        let project = ed.projects;
        let start = Share { folder, project, name: String::new(), task: Task::default(), trial: None };
        ed.show_dialog(start);
    });
}
fn save(ed: &mut Editor) {
    let Some(area) = ed.world.selection else { return };
    let files = Files::save("Shared component", String::new()).filter(COMPONENT.0, COMPONENT.1);
    ed.choose_file(files.within(shelf(ed)), move |ed, chosen| {
        let (path, ask) = component_path(&chosen);
        let write = move |ed: &mut Editor, path: PathBuf| {
            let w = ed.world.snapshot();
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            ed.write(
                move || save_component(&w, area, &path),
                move |ed, saved| match saved {
                    Ok(()) => ed.toast(format!("Saved {name}")),
                    Err(e) => problem(ed, NAME, e),
                },
            );
        };
        if !ask {
            return write(ed, path);
        }
        let question = Message::new("Replace component?", path.display().to_string());
        ed.ask(question.buttons("Replace", "Cancel").careful(), move |ed, answer| {
            if answer == Answer::Yes {
                write(ed, path);
            }
        });
    });
}
impl Dialog for Team {
    fn id(&self) -> &'static str {
        "teamDialog"
    }
    fn title(&self) -> String {
        NAME.into()
    }
    fn size(&self) -> Vec2 {
        vec2(640.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn side(&self) -> f32 {
        BESIDE
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let sharing = ed.team.file().map(|f| f.display().to_string());
        let intro = match &sharing {
            None => {
                "Start from a copy of the same approved project. A shared folder can show peer changes in real \
                 time. You decide which changes to merge."
            }
            Some(_) => {
                "Sharing this draft every time it changes. Blue outlines show peer changes. Red outlines mark \
                 conflicts."
            }
        };
        note(ui, intro, theme::TEXT);
        if let Some(file) = &sharing {
            middle(ui, file, 400, ui.available_width());
        }
        let peers = &ed.team.view.peers;
        let mut chosen = self.chosen.as_ref().and_then(|c| peers.iter().position(|p| p.path == *c));
        let mut open = false;
        if peers.is_empty() {
            muted(ui, "No peer branches yet. You can compare a project file at any time.");
        } else {
            chosen = chosen.or(Some(0));
            let list = List {
                name: "Shared branches",
                size: vec2(ui.available_width(), 26.0 * peers.len().clamp(3, 6) as f32 + 2.0),
                row: 26.0,
                count: peers.len(),
                columns: &[],
                keys: true,
                opens: true,
            };
            let did = list.show(ui, &mut chosen, |ui, i, cell, color| {
                let color = if peers[i].problem.is_empty() { color } else { theme::PROBLEM };
                text(ui, cell[0], &peers[i].label(), 400, color);
            });
            open = did == Did::Open;
        }
        self.chosen = chosen.map(|i| peers[i].path.clone());
        let live = if sharing.is_some() { "Stop sharing" } else { "Share a live branch…" };
        let review = [(live, true), ("Review selected branch…", chosen.is_some())];
        let first = button_row(ui, &review);
        if let (true, Some(path)) = (open || first == Some(1), &self.chosen) {
            compare::open(ed, path.clone());
            return false;
        }
        if first == Some(0) {
            if sharing.is_some() {
                leave(ed)
            } else {
                share(ed)
            }
            return false;
        }
        if button_row(ui, &[("Compare another project…", true)]).is_some() {
            let files = Files::open("Compare draft").filter("Strata project", &["strata"]);
            ed.choose_file(files.within(shelf(ed)), compare::open);
            return false;
        }
        separator(ui);
        let library = [
            ("Save selection to component library…", ed.world.selection.is_some()),
            ("Insert library component…", true),
        ];
        match button_row(ui, &library) {
            Some(0) => {
                save(ed);
                return false;
            }
            Some(_) => {
                let files = Files::open("Insert component").filter(COMPONENT.0, COMPONENT.1);
                ed.choose_file(files.within(shelf(ed)), |ed, path| ed.open_path(path, true));
                return false;
            }
            None => {}
        }
        Footer { cancel: "Close", primary: "", ..Footer::default() }.show(ui) == Pressed::None
    }
}

// ---- Share project ----

struct Share {
    folder: PathBuf,
    /// The project that is shared, as counted by the editor.
    project: u64,
    name: String,
    task: Task<Sharing>,
    /// Sharing begins once the folder took the first draft.
    trial: Option<Sharing>,
}
impl Share {
    fn start(&mut self, ed: &Editor) {
        let (w, folder, name): (World, _, _) = (ed.world.snapshot(), self.folder.clone(), self.name.clone());
        let wake = ed.workers.wake.clone();
        self.task = ed.task(move || Sharing::start(&w, &folder, &name, move || wake()));
    }
}
impl Dialog for Share {
    fn id(&self) -> &'static str {
        "shareDialog"
    }
    fn title(&self) -> String {
        "Share project".into()
    }
    fn size(&self) -> Vec2 {
        vec2(460.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if ed.projects != self.project {
            return false;
        }
        match self.task.poll() {
            Some(Ok(sharing)) => self.trial = Some(sharing),
            Some(Err(e)) => problem(ed, NAME, e),
            None => {}
        }
        let news = self.trial.as_mut().map(Sharing::news).unwrap_or_default();
        match (news.first(), self.trial.take_if(|_| !news.is_empty())) {
            (Some(News::Ended(why)), _) => problem(ed, NAME, Error(why.clone())),
            (Some(_), Some(sharing)) => {
                ed.toast("Sharing this draft every time it changes.");
                begin(ed, sharing, news);
                return false;
            }
            _ => {}
        }
        let notice = Sharing::NOTICE.trim_end_matches("Branch name").trim_end();
        note(ui, notice, theme::TEXT);
        middle(ui, &self.folder.display().to_string(), 400, ui.available_width());
        muted(ui, "Branch name");
        let writing = self.task.running() || self.trial.is_some();
        let name = wide_field(ui, "branchName", &mut self.name, "", 0.0, !writing);
        if ed.dialogs.fresh {
            name.request_focus();
        }
        let status = if writing { "Writing the first draft…" } else { "" };
        muted(ui, status).named("shareStatus");
        let enabled = !writing && !self.name.trim().is_empty();
        let pressed = Footer { primary: "Share", enabled, ..Footer::default() }.show(ui);
        if pressed == Pressed::Primary || (enabled && name.lost_focus() && entered(ui)) {
            self.start(ed);
        }
        pressed != Pressed::Cancel
    }
}
