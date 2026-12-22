//! The window's side. One thread takes connections, each connection has a thread of its
//! own, and one more runs the tools in the order the requests came. The window only ever
//! waits for a few fields to change.

use super::client::{ANSWER, answers, sessions};
use super::eyes::Eyes;
use super::system::{Closer, Listener, Stream};
use super::wire::{MAX_REPLY, MAX_REQUEST, line, read_line};
use super::{BUSY, Notice, Outcome, REVIEWING, Reply, Request, Snapshot, TURNED_OFF};
use crate::Plan;
use crate::session::Session;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs::{self, File};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant, SystemTime};
use strata_core::{Error, Result, World, fail};
use uuid::Uuid;

const MAX_CONNECTIONS: usize = 8;
/// How long the next one waits for one of them to end.
const ROOM: Duration = Duration::from_secs(1);
/// How long the window has for its answer.
const WINDOW: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 10_000 });
/// How soon a waiting connection notices that the project was closed.
const GLANCE: Duration = Duration::from_millis(100);
const OUTDATED: &str =
    "The editor snapshot expired. Inspect the current project and selection before retrying.";

type Ask = Arc<dyn Fn(Request) + Send + Sync>;
type Tell = Arc<dyn Fn(Notice) + Send + Sync>;

#[derive(Default)]
struct State {
    closed: bool,
    /// An agent has read this project.
    connected: bool,
    /// The reviewed draft that the builder can open, with its id.
    offer: Option<(String, Plan)>,
    /// The id of the proposal in the review dialog.
    review: Option<String>,
    last: Option<Value>,
    /// Whether the project is still as `last` left it.
    current: bool,
    notices: VecDeque<Notice>,
    telling: bool,
}
impl State {
    fn offer_id(&self) -> Option<&str> {
        self.offer.as_ref().map(|(id, _)| id.as_str())
    }
    fn offer(&mut self, next: Option<(String, Plan)>) {
        if next.as_ref().map(|(id, _)| id.as_str()) != self.offer_id() {
            self.notices.push_back(Notice::Ready(next.is_some()));
        }
        self.offer = next;
    }
}
/// What the threads of one project share with the window.
pub(super) struct Hub {
    ask: Ask,
    tell: Tell,
    /// Rises with every change. An answer from an earlier time is about another project.
    age: Arc<AtomicU64>,
    state: Mutex<State>,
}
impl Hub {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Changes the state, then tells the window what it should know. One thread at a time
    /// does the telling, without the lock, so the window hears everything in order and may
    /// call back.
    fn update<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.lock();
        let result = change(&mut state);
        if state.telling {
            return result;
        }
        state.telling = true;
        while let Some(notice) = state.notices.pop_front() {
            drop(state);
            (self.tell)(notice);
            state = self.lock();
        }
        state.telling = false;
        result
    }
    /// Asks the window, and gives up if it does not answer. Also returns the age at which
    /// it answered.
    pub fn ask<T>(&self, question: impl FnOnce(Reply<T>) -> Request) -> Result<(u64, T)> {
        let (to, answer) = sync_channel(1);
        (self.ask)(question(Reply { to, age: self.age.clone() }));
        answer.recv_timeout(WINDOW).map_err(|_| Error(BUSY.into()))
    }
    pub fn last_review(&self) -> Option<Value> {
        let state = self.lock();
        let mut last = state.last.clone()?;
        if last["outcome"] == "applied" {
            last["current_revision"] = state.current.into();
        }
        Some(last)
    }
    fn close(&self) {
        self.update(|state| {
            state.offer(None);
            state.closed = true;
        });
    }
}

struct Job {
    tool: String,
    args: Value,
    /// When the client no longer waits.
    until: Instant,
    reply: SyncSender<Vec<u8>>,
}
/// Runs the tools, one at a time. Holds the only draft.
struct Desk {
    hub: Arc<Hub>,
    session: Option<(Session, Arc<Mutex<Snapshot>>)>,
    /// When the snapshot of the session was taken.
    age: u64,
    second: Instant,
    calls: usize,
}
impl Desk {
    fn run(mut self, jobs: &Receiver<Job>) {
        for job in jobs {
            if Instant::now() >= job.until || self.hub.lock().closed {
                continue;
            }
            // A bug in one tool must not end the connection to the window.
            let answer = catch_unwind(AssertUnwindSafe(|| self.answer(&job.tool, &job.args)));
            let answer = answer.unwrap_or_else(|_| {
                self.session = None;
                self.hub.update(|state| state.offer(None));
                Err(Error("Strata could not finish this request.".into()))
            });
            // The answer may be about the next project. Why it closed is never a secret.
            let why = matches!(&answer, Err(e) if e.0 == TURNED_OFF);
            if self.hub.lock().closed && !why {
                continue;
            }
            let mut text = match &answer {
                Ok(result) => line(&json!({"result": result})),
                Err(e) => line(&json!({"error": e.0})),
            };
            if text.len() > MAX_REPLY {
                text = line(&json!({"error": "Result exceeds 16 MiB. Choose a smaller region."}));
            } else if answer.is_ok() {
                self.hub.update(|state| {
                    if !state.closed && !state.connected {
                        state.connected = true;
                        state.notices.push_front(Notice::Connected);
                    }
                });
            }
            let _ = job.reply.send(text);
        }
    }
    fn answer(&mut self, tool: &str, args: &Value) -> Result<Value> {
        if self.second.elapsed() >= Duration::from_secs(1) {
            (self.second, self.calls) = (Instant::now(), 0);
        }
        self.calls += 1;
        if self.calls > 120 {
            fail!("Too many tool calls. Retry in a second.");
        }
        self.sync()?;
        let Some((session, _)) = &mut self.session else { fail!("{BUSY}") };
        let id = |s: &Session| s.draft.as_ref().map(|d| (d.id.clone(), d.reviewed));
        let before = id(session);
        let answer = session.call(tool, args);
        // The builder may have changed the project or opened the review meanwhile.
        let drafted = id(session) != before;
        let offered = before.filter(|(_, reviewed)| *reviewed).map(|(id, _)| id);
        let (hub, age) = (self.hub.clone(), self.age);
        let late = hub.update(|state| {
            let late = match () {
                () if hub.age.load(Ordering::Acquire) != age => Some(OUTDATED),
                () if state.review.is_some() => Some(REVIEWING),
                () => None,
            };
            let taken = offered.is_some() && state.offer_id() != offered.as_deref();
            if late.is_some() || (taken && !drafted) {
                session.draft = None;
            } else if drafted && !state.closed {
                let reviewed = session.draft.as_ref().filter(|d| d.reviewed);
                state.offer(reviewed.map(|d| (d.id.clone(), d.preview.plan.clone())));
            }
            late
        });
        match late {
            Some(reason) if drafted => fail!("{reason}"),
            _ => answer,
        }
    }
    /// Takes a new snapshot if the window shows anything else than before.
    fn sync(&mut self) -> Result {
        if self.hub.lock().review.is_some() {
            fail!("{REVIEWING}");
        }
        let (age, now) = self.hub.ask(Request::Snapshot)?;
        let now = now?;
        if let Some((session, snapshot)) = &mut self.session
            && age == self.age
            && same_project(&session.world, &now.world)
        {
            // The builder had it in review since.
            let state = self.hub.lock();
            session.draft.take_if(|d| d.reviewed && state.offer_id() != Some(&d.id));
            drop(state);
            session.assets = now.assets.clone();
            *snapshot.lock().unwrap_or_else(PoisonError::into_inner) = now;
            return Ok(());
        }
        self.session = None;
        self.hub.update(expire);
        let mut session = Session::live(now.world.clone(), Uuid::new_v4().to_string(), now.assets.clone());
        let snapshot = Arc::new(Mutex::new(now));
        let mut eyes = Eyes::new(self.hub.clone(), snapshot.clone());
        session.window = Some(Box::new(move |args| eyes.answer(args)));
        self.session = Some((session, snapshot));
        self.age = age;
        Ok(())
    }
}
fn expire(state: &mut State) {
    if let Some((id, _)) = &state.offer {
        state.last = Some(json!({"proposal_id": id, "outcome": "expired"}));
        state.offer(None);
    }
}
fn same_project(a: &World, b: &World) -> bool {
    fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
        Arc::ptr_eq(a, b) || a == b
    }
    let numbers = |w: &World| (w.serial, w.revision, w.selection, w.data_version, w.count, w.chunks.len());
    let words = |w: &World| [w.title.clone(), w.author.clone(), w.description.clone()];
    numbers(a) == numbers(b)
        && words(a) == words(b)
        && same(&a.parts, &b.parts)
        && same(&a.extensions, &b.extensions)
        && same(&a.entities, &b.entities)
        && same(&a.intent.regions, &b.intent.regions)
        && a.chunks.iter().all(|(key, chunk)| b.chunks.get(key).is_some_and(|other| same(chunk, other)))
}

/// Reads one request and writes its answer.
fn serve(hub: &Hub, mut client: Stream, jobs: &Sender<Job>) -> std::io::Result<()> {
    let until = Instant::now() + ANSWER;
    let Some(request) = read_line(&mut client, MAX_REQUEST, until)? else { return Ok(()) };
    let mut request: Value = serde_json::from_slice(&request).unwrap_or_default();
    if !request["arguments"].is_object() {
        return client.write_all(&line(&json!({"error": "Invalid local session request."})), until);
    }
    let (reply, answer) = sync_channel(1);
    let tool = request["name"].as_str().unwrap_or_default().to_owned();
    if jobs.send(Job { tool, args: request["arguments"].take(), until, reply }).is_err() {
        return Ok(());
    }
    loop {
        match answer.recv_timeout(GLANCE) {
            Ok(text) => return client.write_all(&text, until),
            Err(RecvTimeoutError::Timeout) if Instant::now() < until && !hub.lock().closed => {}
            // The last answer may be on its way.
            Err(RecvTimeoutError::Timeout) => match answer.recv_timeout(GLANCE) {
                Ok(text) => return client.write_all(&text, until),
                Err(_) => return Ok(()),
            },
            Err(_) => return Ok(()),
        }
    }
}
/// Counts a connection for as long as it is open.
struct Seat(Arc<AtomicUsize>);
impl Seat {
    fn take(taken: &Arc<AtomicUsize>) -> Option<Self> {
        let seat = Self(taken.clone());
        (taken.fetch_add(1, Ordering::AcqRel) < MAX_CONNECTIONS).then_some(seat)
    }
    /// A connection that has its answer may need a moment to leave. Without this wait, the
    /// next request of the same agent could find no room on a busy computer.
    fn wait(taken: &Arc<AtomicUsize>, hub: &Hub) -> Option<Self> {
        let until = Instant::now() + ROOM;
        loop {
            match Self::take(taken) {
                None if Instant::now() < until && !hub.lock().closed => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                seat => return seat,
            }
        }
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
fn listen(hub: &Arc<Hub>, mut listener: Listener, jobs: &Sender<Job>) {
    let taken = Arc::new(AtomicUsize::new(0));
    loop {
        match listener.accept() {
            Ok(Some(client)) => {
                let Some(seat) = Seat::wait(&taken, hub) else { continue };
                let (hub, jobs) = (hub.clone(), jobs.clone());
                let talk = move || {
                    let _seat = seat;
                    // A client that went away needs no answer.
                    let _ = serve(&hub, client, &jobs);
                };
                let _ = Builder::new().name("agent connection".into()).spawn(talk);
            }
            Ok(None) => return,
            Err(_) if hub.lock().closed => return,
            // Out of memory or handles. That may pass.
            Err(_) => std::thread::sleep(GLANCE),
        }
    }
}

/// One project that agents can find.
struct Open {
    hub: Arc<Hub>,
    /// The file that announces it.
    file: PathBuf,
    closer: Closer,
    listening: Option<JoinHandle<()>>,
}
impl Open {
    fn new(folder: &Path, ask: Ask, tell: Tell) -> Result<Self> {
        let refused = |e| Error(format!("Could not open a local connection. {e}"));
        // Only this user can open the connection. A random name keeps another user from
        // taking its place.
        let name = format!("strata-{}", Uuid::new_v4().simple());
        let listener = Listener::bind(&name).map_err(refused)?;
        let file = folder.join(&name);
        let closer = listener.closer();
        let hub = Arc::new(Hub { ask, tell, age: Arc::default(), state: Mutex::default() });
        let (jobs, waiting) = channel();
        let desk = Desk { hub: hub.clone(), session: None, age: 0, second: Instant::now(), calls: 0 };
        let start = |name: &str, work: Box<dyn FnOnce() + Send>| {
            Builder::new().name(name.into()).spawn(work).map_err(refused)
        };
        start("agent tools", Box::new(move || desk.run(&waiting)))?;
        let for_clients = hub.clone();
        let listening = start("agent sharing", Box::new(move || listen(&for_clients, listener, &jobs)))?;
        let open = Self { hub, file, closer, listening: Some(listening) };
        if let Err(e) = fs::create_dir_all(folder).and_then(|()| File::create(&open.file)) {
            fail!("Cannot write to {}. {e}", folder.display());
        }
        // Nothing answers the names that a crash leaves behind.
        let folder = folder.to_owned();
        let sweep = move || {
            for old in sessions(&folder).into_iter().filter(|s| *s != name && !answers(s)) {
                let _ = fs::remove_file(folder.join(&old));
                super::system::forget(&old);
            }
        };
        let _ = start("agent sharing cleanup", Box::new(sweep));
        Ok(open)
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        self.hub.close();
        self.closer.close();
        // It only ever waits for clients, so this takes no time.
        if let Some(thread) = self.listening.take() {
            let _ = thread.join();
        }
    }
}

/// The window's side. Sockets, previews and pictures run on other threads. Dropping it
/// ends sharing.
pub struct Server {
    folder: PathBuf,
    ask: Ask,
    tell: Tell,
    /// None after `renew` failed.
    open: Option<Open>,
}
impl Server {
    /// `folder` is where windows announce themselves, see `folder()`. Both functions are
    /// called from other threads, `tell` also from within the functions here. They should
    /// pass on what they get and return.
    pub fn start(
        folder: PathBuf,
        ask: impl Fn(Request) + Send + Sync + 'static,
        tell: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Result<Self> {
        let (ask, tell): (Ask, Tell) = (Arc::new(ask), Arc::new(tell));
        let open = Some(Open::new(&folder, ask.clone(), tell.clone())?);
        Ok(Self { folder, ask, tell, open })
    }
    fn update<T: Default>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        self.open.as_ref().map(|open| open.hub.update(change)).unwrap_or_default()
    }
    /// The window came to the front, so agents choose it.
    pub fn used(&self) {
        let Some(open) = &self.open else { return };
        let file = File::options().write(true).create(true).truncate(false).open(&open.file);
        let _ = file.and_then(|f| f.set_modified(SystemTime::now()));
    }
    /// The project or the selection changed. An open draft expires at once.
    pub fn changed(&self) {
        let Some(Open { hub, .. }) = &self.open else { return };
        hub.update(|state| {
            hub.age.fetch_add(1, Ordering::AcqRel);
            expire(state);
        });
    }
    /// Another project. Agents start again under a new name. After an error nobody can
    /// connect until this works.
    pub fn renew(&mut self) -> Result {
        self.open = None;
        self.open = Some(Open::new(&self.folder, self.ask.clone(), self.tell.clone())?);
        Ok(())
    }
    /// Whether a proposal waits for the builder, as told by `Notice::Ready`.
    pub fn ready(&self) -> bool {
        self.update(|state| state.offer.is_some())
    }
    /// Whether an agent has read this project.
    pub fn connected(&self) -> bool {
        self.update(|state| state.connected)
    }
    /// The plan that waits for the builder. Agents hear "busy" until `finish_review`.
    pub fn take_proposal(&self) -> Result<Plan> {
        let taken = self.update(|state| {
            let (id, plan) = state.offer.clone()?;
            state.offer(None);
            state.review = Some(id);
            Some(plan)
        });
        let Some(plan) = taken else {
            fail!("This proposal expired. Ask the agent to preview the current project again.")
        };
        Ok(plan)
    }
    /// Tells the agent what the builder accepted, but never the plan as the builder left it.
    pub fn finish_review(&self, outcome: Outcome) {
        self.update(|state| {
            let Some(id) = state.review.take() else { return };
            let mut last = json!({"proposal_id": id, "outcome": "not_applied"});
            if let Outcome::Applied { revised, steps, report } = outcome {
                last["outcome"] = "applied".into();
                last["revised"] = revised.into();
                last["steps"] = steps.into();
                for key in ["added", "removed", "replaced", "blocks", "data_only"] {
                    if let Some(n) = report.get(key) {
                        last[key] = n.clone();
                    }
                }
                state.current = true;
            }
            state.last = Some(last);
        });
    }
    /// The project is still as the applied proposal left it, or not any more.
    pub fn still_current(&self, current: bool) {
        self.update(|state| state.current = current);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{call, client::call_session, open_session};
    use super::*;
    use strata_assets::Assets;

    /// A server with a window that leaves its questions here.
    fn quiet() -> (tempfile::TempDir, Server, Receiver<Request>, Receiver<Notice>) {
        let folder = tempfile::tempdir().unwrap();
        let ((ask, questions), (tell, told)) = (channel(), channel());
        let (ask, tell) = (Mutex::new(ask), Mutex::new(tell));
        let server = Server::start(
            folder.path().to_owned(),
            move |request| drop(ask.lock().unwrap().send(request)),
            move |notice| drop(tell.lock().unwrap().send(notice)),
        );
        (folder, server.unwrap(), questions, told)
    }
    fn answer(request: Request) {
        let Request::Snapshot(reply) = request else { panic!("it asked for a picture") };
        reply.send(Ok(Snapshot::new(&World::default(), Assets::without_client(), json!({}), None)));
    }
    #[test]
    fn a_window_that_does_not_answer() {
        let (folder, server, questions, told) = quiet();
        let ask = || call(folder.path(), "inspect_project", &json!({}));
        let started = Instant::now();
        assert_eq!(ask().unwrap_err().0, BUSY);
        assert!(started.elapsed() >= WINDOW);
        // Its answer comes too late for anybody.
        answer(questions.recv().unwrap());
        std::thread::scope(|scope| {
            let asked = scope.spawn(ask);
            drop(questions.recv().unwrap());
            assert_eq!(asked.join().unwrap().unwrap_err().0, BUSY, "it need not say so");
            assert!(!server.connected() && told.try_recv().is_err());
            let asked = scope.spawn(ask);
            answer(questions.recv().unwrap());
            assert!(asked.join().unwrap().is_ok());
        });
        assert_eq!(told.recv(), Ok(Notice::Connected));
        assert!(server.connected());
    }
    #[test]
    fn requests_wait_in_line() {
        let (folder, server, questions, _told) = quiet();
        let session = open_session(folder.path()).unwrap();
        let done = Mutex::new(Vec::new());
        let in_time = std::thread::scope(|scope| {
            let mut since = Instant::now();
            for i in 0..4 {
                let (session, done) = (&session, &done);
                scope.spawn(move || {
                    let refused = call_session(session, "read_region", &json!({"limit": i.to_string()}));
                    done.lock().unwrap().push((i, refused.is_err()));
                });
                std::thread::sleep(Duration::from_millis(15));
            }
            for n in 0..4 {
                let question = questions.recv().unwrap();
                let second = questions.recv_timeout(Duration::from_millis(15)).is_ok();
                let early = done.lock().unwrap().len() > n;
                if (second || early) && since.elapsed() >= WINDOW {
                    return false; // The desk gave this question up, and rightly so.
                }
                assert!(!second, "one at a time");
                assert!(!early, "nobody is answered early");
                since = Instant::now();
                answer(question);
            }
            true
        });
        if !in_time {
            return eprintln!("Skipped: this computer is too busy to answer in time.");
        }
        // Threads may note their answers in another order than they got them.
        let mut done = done.into_inner().unwrap();
        done.sort_unstable();
        assert_eq!(done, [0, 1, 2, 3].map(|i| (i, true)));
        drop(server);
        assert!(call_session(&session, "inspect_project", &json!({})).is_err());
    }
    #[test]
    fn what_a_review_tells() {
        let (_folder, server, _questions, told) = quiet();
        assert!(!server.ready() && server.take_proposal().is_err());
        server.finish_review(Outcome::NotApplied);
        let hub = &server.open.as_ref().unwrap().hub;
        assert!(hub.last_review().is_none(), "there was no review");
        let offer = |id: &str| {
            hub.update(|state| state.offer(Some((id.into(), Plan::default()))));
        };
        offer("a");
        offer("a");
        offer("b");
        assert_eq!(told.try_iter().collect::<Vec<_>>(), [Notice::Ready(true), Notice::Ready(true)]);
        server.changed();
        server.changed();
        assert_eq!(told.try_iter().collect::<Vec<_>>(), [Notice::Ready(false)]);
        assert_eq!(hub.last_review(), Some(json!({"proposal_id": "b", "outcome": "expired"})));
        offer("c");
        server.take_proposal().unwrap();
        server.changed();
        server.still_current(false);
        let report = json!({"replaced": 5, "data_only": 1, "findings": []});
        server.finish_review(Outcome::Applied { revised: false, steps: 1, report });
        let applied = json!({
            "proposal_id": "c", "outcome": "applied", "current_revision": true, "revised": false, "steps": 1,
            "replaced": 5, "data_only": 1,
        });
        assert_eq!(hub.last_review(), Some(applied));
        server.still_current(false);
        assert_eq!(hub.last_review().unwrap()["current_revision"], false);
        server.still_current(true);
        assert_eq!(hub.last_review().unwrap()["current_revision"], true, "undo and redo");
    }
}
