//! The Strata project model, without any window, graphics card or network.

pub mod block;
mod chunk;
pub mod clip;
pub mod collision;
mod compound;
pub mod connect;
mod error;
pub mod fonts;
pub mod format;
pub mod intent;
pub mod meta;
pub mod mix;
pub mod nbt;
pub mod objects;
pub mod parts;
pub mod pattern;
mod pos;
pub mod recovery;
pub mod site;
mod spread;
pub mod support;
pub mod survey;
pub mod world;

pub use block::{Id, Props, Transform, block, try_block};
pub use clip::Clip;
pub use error::{Error, Result};
pub use intent::Intent;
pub use nbt::Tag;
pub use parts::Part;
pub use pattern::Pattern;
pub use pos::*;
pub use survey::Survey;
pub use world::World;
