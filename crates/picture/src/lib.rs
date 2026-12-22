//! Furnishings as geometry, lighting, and pictures drawn without a graphics card.

mod draw;
pub mod furnish;
mod geometry;
pub mod label;
pub mod light;
pub mod render;
pub mod sheet;
mod text;

pub use draw::{face_with, png};
pub use furnish::{Decal, Furnisher, Piece, Placed, Scene, Source, Surface};
