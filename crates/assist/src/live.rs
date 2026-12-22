//! Agents and the open window: they find each other by a name in a folder, and talk over
//! a pipe that only this user can open.

mod client;
mod eyes;
mod server;
mod setup;
#[cfg(windows)]
#[path = "live/pipe.rs"]
mod system;
#[cfg(unix)]
#[path = "live/socket.rs"]
mod system;
mod wire;

pub use client::{call, call_session, folder, open_session};
pub use eyes::block_at;
use serde_json::Value;
pub use server::Server;
pub use setup::{claude_setup, codex_setup, mcp_config};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use strata_assets::Assets;
use strata_core::{Result, World};
use strata_edit::camera::View;

/// What the window answers during a stroke, a dialog or Play.
pub const BUSY: &str =
    "Strata is busy with a stroke, a dialog or Play. Ask the builder to finish it, then retry.";
/// What an agent hears while the builder looks at its proposal.
pub const REVIEWING: &str = "Strata is busy: the builder is reviewing your proposal. Wait for the decision, \
     then read editor.last_review with inspect_project.";
/// What the window answers once the setting is off, until it drops its `Server`.
pub const TURNED_OFF: &str = "The builder turned off Let agents connect under Plan → Local agent in Strata.";

/// What an agent may see of the window. Made on the window's thread, and cheap: the world
/// is a snapshot that shares its blocks.
pub struct Snapshot {
    /// With its selection, serial and revision, see `Snapshot::new`.
    pub world: World,
    pub assets: Arc<Assets>,
    /// The `editor` answer of `inspect_project`, without `last_review`.
    pub editor: Value,
    /// What the 3D view shows now, so that nobody picks blocks in an outdated picture.
    /// None while the view is hidden or a drag is under way.
    pub view: Option<View>,
}
impl Snapshot {
    pub fn new(world: &World, assets: Arc<Assets>, editor: Value, view: Option<View>) -> Self {
        let (selection, serial, revision) = (world.selection, world.serial, world.revision);
        Self { world: World { selection, serial, revision, ..world.snapshot() }, assets, editor, view }
    }
}
/// The current 3D picture without anything drawn over it, and what is needed to say which
/// block is at one of its pixels. A picture of any size will do, agents get at most
/// 1280 × 900.
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    pub view: View,
    pub ceiling: i32,
    pub plane: (usize, i32),
    pub show_site: bool,
}
/// What the server asks of the window. Every answer comes through `Reply`, soon and from
/// the window's own thread.
pub enum Request {
    /// The project as it is now, or why not now: a stroke, a dialog, or Play.
    Snapshot(Reply<Result<Snapshot>>),
    Viewport(Reply<Result<Viewport>>),
}
/// Dropping it without an answer means "busy".
pub struct Reply<T> {
    to: SyncSender<(u64, T)>,
    age: Arc<AtomicU64>,
}
impl<T> Reply<T> {
    /// From the thread that calls `Server::changed`, so that it is clear which came first.
    pub fn send(self, answer: T) {
        let _ = self.to.try_send((self.age.load(Ordering::Acquire), answer));
    }
}
/// What the server tells the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// An agent has read this project for the first time.
    Connected,
    /// A reviewed proposal is ready, or no longer. A new proposal in place of another one
    /// is told again.
    Ready(bool),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    NotApplied,
    /// `revised` when the builder changed the plan before applying it.
    Applied {
        revised: bool,
        steps: usize,
        report: Value,
    },
}
