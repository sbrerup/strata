//! Draws a build with the graphics card, into a window or a picture.

pub mod faces;
mod gpu;
pub mod mesh;
mod scene;
mod textures;
mod view;

pub use gpu::Gpu;
pub use mesh::{Backdrop, shown_bounds};
pub use scene::{FORMAT, Loose, LooseVertex, Mode, Scene, Stats};
pub use view::View;
