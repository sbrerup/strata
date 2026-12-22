//! Plans for a build: written by the offline planner, Codex or Claude, tried on a copy of
//! the project, checked, and shown before anything is changed.

pub mod cli;
pub mod codex;
pub mod engine;
pub mod live;
pub mod mcp;
pub mod notes;
mod ops;
pub mod picture;
pub mod plan_file;
pub mod planner;
pub mod read;
pub mod schema;
pub mod session;

pub use engine::{Plan, Preview, accept, preview};
