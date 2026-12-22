//! Plans from the user's own Codex, which signs in with ChatGPT by itself. No API key, and
//! no session with one, is ever used. Every connection and every request runs one Codex
//! process, and nothing is kept running in between.

mod account;
mod brief;
mod call;
mod guide;
#[cfg(windows)]
mod job;
mod process;
pub mod reference;
mod tools;

pub use account::Account;
pub use brief::Brief;

use crate::Plan;
use call::{Event, Worker};
use serde_json::Value;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use strata_core::World;

/// What the panel shows while Codex works. Every `sign_in` ends with an account or with
/// `Failed`, every `ask` with `Plans` or `Failed`.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Status(String),
    /// Open this page in the browser, or call `browser_failed`.
    SignIn {
        url: String,
    },
    /// "ChatGPT Plus", or an empty name when Strata has forgotten the account.
    Account {
        name: String,
        signed_in: bool,
    },
    Plans(Vec<Plan>),
    Failed(String),
}
/// One request, as the user approved it. `Brief::new` says what leaves this computer.
#[derive(Default)]
pub struct Request {
    /// A copy of the project with its selection.
    pub world: World,
    pub prompt: String,
    /// The plan to improve, and the report of its preview. When it could not be previewed,
    /// `{"validationError": reason}`.
    pub current: Option<Plan>,
    pub report: Option<Value>,
    /// A PNG, JPEG or WebP that shows what is wanted, and what it shows if that is not plain.
    pub image: Option<Vec<u8>>,
    pub image_about: Option<String>,
    /// The main materials of a reference picture, as `reference::palette` finds them.
    pub palette: Vec<String>,
    /// Let Codex read the project with the planning tools for this one request.
    pub tools: bool,
}

/// How long Codex may take.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// To start and to say who is signed in.
    pub connect: Duration,
    /// For the user to sign in with the browser.
    pub sign_in: Duration,
    /// For the plans.
    pub answer: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        let [connect, sign_in, answer] = [30, 300, 180].map(Duration::from_secs);
        Self { connect, sign_in, answer }
    }
}

/// Runs `codex app-server` when it is needed. Dropping it ends the process, which can
/// take a third of a second.
pub struct Codex {
    events: Sender<Event>,
    account: Arc<Mutex<Option<Account>>>,
    worker: Option<JoinHandle<()>>,
}
impl Codex {
    /// Starts no process yet. `tell` runs on another thread.
    pub fn start(tell: impl Fn(Notice) + Send + Sync + 'static) -> Self {
        Self::start_with(Limits::default(), tell)
    }
    pub fn start_with(limits: Limits, tell: impl Fn(Notice) + Send + Sync + 'static) -> Self {
        let (events, inbox) = channel();
        let account = Arc::new(Mutex::new(None));
        let worker = Worker::new(events.clone(), account.clone(), Arc::new(tell), limits);
        let worker = std::thread::Builder::new().name("codex".into()).spawn(move || worker.run(&inbox)).ok();
        Self { events, account, worker }
    }
    fn send(&self, event: Event) {
        // Only a program that is out of memory has no worker.
        let _ = self.events.send(event);
    }
    /// Finds out which account Codex uses, and lets the user sign in if there is none.
    pub fn sign_in(&self) {
        self.send(Event::SignIn);
    }
    /// Sends a request with the account of the last `sign_in`. Show its `Brief` first. A new
    /// request ends the one before, which then gets no answer.
    pub fn ask(&self, request: Request) {
        self.send(Event::Ask(Box::new(request)));
    }
    pub fn cancel(&self) {
        self.send(Event::Cancel);
    }
    /// The page of `Notice::SignIn` could not be opened.
    pub fn browser_failed(&self) {
        self.send(Event::NoBrowser);
    }
    /// Forgets the account in Strata. Codex stays signed in on this computer.
    pub fn sign_out(&self) {
        self.send(Event::SignOut);
    }
    pub fn account(&self) -> Option<Account> {
        self.account.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}
impl Drop for Codex {
    fn drop(&mut self) {
        self.send(Event::Stop);
        // Dropped by `tell`, it cannot wait for itself.
        if let Some(worker) = self.worker.take().filter(|w| w.thread().id() != std::thread::current().id()) {
            let _ = worker.join();
        }
    }
}
