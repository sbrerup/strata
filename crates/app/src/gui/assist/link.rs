//! The open project as agents see it. The library talks to them on its own threads. Here the
//! window answers its questions, and tells the user what agents do.

use crate::gui::editor::{Editor, Tab};
use glam::DVec2;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use strata_assist::live::{
    self, BUSY, Notice, Outcome, Reply, Request, Server, Snapshot, TURNED_OFF, Viewport,
};
use strata_core::format::Picture;
use strata_core::{Area, Error, Result, fail};
use strata_edit::Tool;
use strata_edit::camera::Camera;

const SETTING: &str = "agents";
const NO_VIEW: &str = "The 3D viewport is unavailable. Use render_view without viewport for a model view.";
const JOINED: &str = "Agent connected   ·   You review every change";
const READY: &str = "Agent proposal ready   ·   Ctrl+K to review";
/// After this long without one, nobody is in the middle of something here.
const AWAY: Duration = Duration::from_secs(4);

enum Event {
    Ask(Request),
    Tell(Notice),
}
/// The parts of the project that an agent can tell apart.
struct Seen {
    project: u64,
    revision: i64,
    serial: i64,
    selection: Option<Area>,
    version: i32,
    texts: [String; 3],
}
#[derive(Default)]
pub struct Link {
    /// Where this window announces itself. None for tests and pictures.
    folder: Option<PathBuf>,
    decided: bool,
    server: Option<Server>,
    inbox: Option<Receiver<Event>>,
    /// Why nobody can connect. Tried again with the next project, or from the dialog.
    problem: Option<String>,
    renew: bool,
    seen: Option<Seen>,
    /// Counts what `seen` noticed.
    changes: u64,
    pub connected: bool,
    pub ready: bool,
    /// A toast that waits until no dialog covers it.
    say: Option<&'static str>,
    /// The builder looks at a proposal, and the agent waits to hear what comes of it.
    reviewing: bool,
    /// The revision that the last applied proposal made.
    applied: Option<i64>,
    /// What the user last did here, and when.
    hand: Option<(Camera, Option<DVec2>, Tool)>,
    moved: Option<Instant>,
}
impl Link {
    fn stop(&mut self) {
        (self.server, self.inbox) = (None, None);
        (self.connected, self.ready, self.reviewing) = (false, false, false);
        (self.say, self.applied, self.problem) = (None, None, None);
    }
    fn idle(&self) -> Duration {
        self.moved.map_or(Duration::MAX, |at| at.elapsed())
    }
    /// The plan that waits. Until `applied` or the end of the review, agents hear "busy".
    pub fn take(&mut self) -> Result<strata_assist::Plan> {
        self.ready = false;
        let Some(server) = &self.server else {
            fail!("This proposal expired. Ask the agent to preview the current project again.")
        };
        let plan = server.take_proposal()?;
        self.reviewing = true;
        Ok(plan)
    }
}

/// Let agents find this window through a folder, as the program itself does.
pub fn share(ed: &mut Editor, folder: impl Into<PathBuf>) {
    let link = &mut ed.assist.link;
    link.stop();
    (link.folder, link.decided) = (Some(folder.into()), true);
}
/// The user's choice, which counts for every window.
pub fn allowed(ed: &Editor) -> bool {
    ed.settings.flag(SETTING, true)
}
/// Let agents connect, or keep them out. Counts at once.
pub fn allow(ed: &mut Editor, on: bool) -> Result {
    let before = allowed(ed);
    ed.settings.set(SETTING, on);
    if ed.settings.write().is_err() {
        ed.settings.set(SETTING, before);
        fail!("Could not save this setting.")
    }
    ed.assist.link.stop();
    connect(ed)
}
/// Try once more to be found, and say what is wrong.
pub fn retry(ed: &mut Editor) -> Result {
    ed.settings.refresh(SETTING);
    ed.assist.link.problem = None;
    connect(ed)
}
/// Another project gets another name, so that no agent mistakes one for the other.
pub fn renew(ed: &mut Editor) {
    let link = &mut ed.assist.link;
    link.renew = link.server.is_some();
    (link.connected, link.ready, link.reviewing) = (false, false, false);
    (link.say, link.applied, link.problem) = (None, None, None);
}

/// Listen while agents are let in, and only then.
fn connect(ed: &mut Editor) -> Result {
    let on = allowed(ed);
    let link = &mut ed.assist.link;
    if !on {
        link.stop();
        return Ok(());
    }
    if let (true, Some(server)) = (std::mem::take(&mut link.renew), &mut link.server) {
        return server.renew().inspect_err(|_| link.stop());
    }
    let (None, Some(folder)) = (&link.server, &link.folder) else { return Ok(()) };
    let (send, inbox) = channel();
    let tell = send.clone();
    let (wake, also) = (ed.workers.wake.clone(), ed.workers.wake.clone());
    let ask = move |request| {
        let _ = send.send(Event::Ask(request));
        wake();
    };
    let tell = move |notice| {
        let _ = tell.send(Event::Tell(notice));
        also();
    };
    link.server = Some(Server::start(folder.clone(), ask, tell)?);
    link.inbox = Some(inbox);
    Ok(())
}

/// At the start of every frame, and while the window is minimized.
pub fn tick(ed: &mut Editor) {
    let link = &mut ed.assist.link;
    if !std::mem::replace(&mut link.decided, true) {
        // Only the user's own window keeps copies of unsaved work.
        let named = std::env::var_os("STRATA_SHARING_DIR").is_some_and(|f| !f.is_empty());
        link.folder = (named || ed.guard.is_some()).then(live::folder);
    }
    if link.folder.is_none() {
        return;
    }
    watch_hand(ed);
    if ed.assist.link.problem.is_none()
        && let Err(e) = connect(ed)
    {
        ed.toast(format!("Agents cannot connect    ·    {e}"));
        ed.assist.link.problem = Some(e.0);
    }
    watch_project(ed);
    let events: Vec<_> = ed.assist.link.inbox.iter().flat_map(Receiver::try_iter).collect();
    for event in events {
        match event {
            Event::Tell(notice) => hear(ed, notice),
            Event::Ask(Request::Snapshot(reply)) => {
                // Another window may have changed it.
                ed.settings.refresh(SETTING);
                let seen = snapshot(ed);
                reply.send(seen);
            }
            Event::Ask(Request::Viewport(reply)) => show_view(ed, reply),
        }
    }
    // Discarded, closed, or given up at a question about protected details.
    let open = ed.dialogs.has(super::review::ID) || ed.tools.waiting();
    if ed.assist.link.reviewing && !open {
        finish(ed, Outcome::NotApplied);
    }
    if !ed.dialogs.any()
        && let Some(text) = ed.assist.link.say.take()
    {
        ed.toast(text);
    }
}
/// The user came to this window. Agents talk to the one that was used last.
pub fn activated(ed: &mut Editor) {
    ed.settings.refresh(SETTING);
    if let Some(server) = &ed.assist.link.server {
        server.used();
    }
}
/// Notice when somebody works here.
fn watch_hand(ed: &mut Editor) {
    let now = (ed.tools.camera, ed.tools.pointer(), ed.tools.tool());
    let link = &mut ed.assist.link;
    if link.hand.replace(now) == Some(now) {
        return;
    }
    link.moved = Some(Instant::now());
}
/// A proposal is about one state of the project, and expires with it.
fn watch_project(ed: &mut Editor) {
    let w = &ed.world;
    let texts = [&w.title, &w.author, &w.description];
    let link = &mut ed.assist.link;
    let same = link.seen.as_ref().is_some_and(|s| {
        (s.project, s.revision, s.serial, s.selection, s.version)
            == (ed.projects, w.revision, w.serial, w.selection, w.data_version)
            && s.texts.iter().eq(texts)
    });
    if same {
        return;
    }
    link.seen = Some(Seen {
        project: ed.projects,
        revision: w.revision,
        serial: w.serial,
        selection: w.selection,
        version: w.data_version,
        texts: texts.map(Clone::clone),
    });
    link.changes += 1;
    if let Some(server) = &link.server {
        server.changed();
        server.still_current(link.applied == Some(w.revision));
    }
}
fn hear(ed: &mut Editor, notice: Notice) {
    let link = &mut ed.assist.link;
    match notice {
        Notice::Connected => (link.connected, link.say) = (true, Some(JOINED)),
        Notice::Ready(ready) => {
            // A later change may have made it out of date already.
            link.ready = ready && link.server.as_ref().is_some_and(Server::ready);
            link.say = if link.ready { Some(READY) } else { link.say.filter(|t| *t != READY) };
            // Whoever comes back from the agent finds the proposal in front of them.
            if link.ready && link.idle() > AWAY && !ed.dialogs.any() && ed.play.is_none() {
                ed.show_tab(Tab::Assist);
            } else if !link.ready {
                hush(ed);
            }
        }
    }
}
/// The invitation to a proposal goes away with it.
pub fn hush(ed: &mut Editor) {
    if ed.toast_text() == Some(READY) {
        ed.note = None;
    }
}
/// The user applied this much of the proposal.
pub fn applied(ed: &mut Editor, revised: bool, steps: usize, report: Value) {
    if !ed.assist.link.reviewing {
        return;
    }
    // The agent asks next. The project it hears of must be the new one.
    ed.assist.link.applied = Some(ed.world.revision);
    watch_project(ed);
    finish(ed, Outcome::Applied { revised, steps, report });
}
fn finish(ed: &mut Editor, outcome: Outcome) {
    let link = &mut ed.assist.link;
    link.reviewing = false;
    if let Some(server) = &link.server {
        server.finish_review(outcome);
    }
}

fn snapshot(ed: &Editor) -> Result<Snapshot> {
    if !allowed(ed) {
        fail!("{TURNED_OFF}")
    }
    let edits = ed.world.active.is_some() || ed.tools.busy() || ed.tools.waiting();
    if edits || ed.play.is_some() {
        fail!("{BUSY}")
    }
    let view = visible(ed).then(|| ed.tools.camera.view(&ed.tools.planes));
    Ok(Snapshot::new(&ed.world, ed.assets.clone(), about(ed), view))
}
/// The view holds still, so a picture of it means something.
fn visible(ed: &Editor) -> bool {
    ed.viewport.rect.is_some() && ed.play.is_none() && !ed.tools.steering() && !ed.tools.busy()
}
/// What the user works with right now.
fn about(ed: &Editor) -> Value {
    let (planes, settings) = (&ed.tools.planes, &ed.tools.settings);
    let axis = ["x", "y", "z"][planes.axis];
    let mut about = json!({
        "tool": ed.tools.tool().name(),
        "block": settings.selected.name(),
        "hotbar": ed.tools.hotbar.map(|b| b.name()),
        "plane": {"axis": axis, "level": planes.depth()},
        "night": ed.night,
        "terrain_visible": settings.show_site,
    });
    if planes.cut {
        about["cut_y"] = planes.origin.y.into();
    }
    about
}
fn show_view(ed: &mut Editor, reply: Reply<Result<Viewport>>) {
    if !visible(ed) {
        return reply.send(Err(Error::new(NO_VIEW)));
    }
    let changes = ed.assist.link.changes;
    ed.take_picture(move |ed, picture| {
        let Some(picture) = picture else { return reply.send(Err(Error::new(NO_VIEW))) };
        let Picture { width, height, .. } = picture;
        let planes = &ed.tools.planes;
        let (view, ceiling, plane) =
            (ed.tools.camera.view(planes), planes.ceiling(), (planes.axis, planes.depth()));
        let show_site = ed.tools.settings.show_site;
        ed.later(
            move || picture.png(),
            move |ed, png| {
                // The answer counts as one about the project of this moment.
                if ed.assist.link.changes != changes {
                    return reply.send(Err(Error::new(BUSY)));
                }
                reply.send(png.map(|png| Viewport { width, height, png, view, ceiling, plane, show_site }));
            },
        );
    });
}
