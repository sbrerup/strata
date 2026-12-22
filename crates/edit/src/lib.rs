//! Tools without a window: picking, planes, brushes, orientation and the player.

mod aim;
pub mod brush;
pub mod camera;
mod command;
pub mod input;
pub mod mirror;
pub mod orient;
pub mod pick;
pub mod plane;
pub mod player;
pub mod radial;
mod show;
mod sketch;
pub mod stamp;
pub mod stroke;
pub mod tool;

pub use aim::Aim;
pub use command::hidden_changes;
pub use input::{Button, Event, Key, Mods, Tool};
pub use show::{AXES, CORAL, Color, Cursor, GOLD, Ghost, GhostCell, Gizmo, Label, MINT, Mark, Outline, SKY};
pub use tool::{Action, Context, Settings, ToolState, Verdict};

use strata_core::Id;

/// Whether two names mean the same block with the same properties.
fn same_state(a: Id, b: Id) -> bool {
    a == b || a.resolved() == b.resolved()
}
