//! Editing the contents of signs, chests, frames, stands and displays.
//!
//! The stored data is the truth. A form holds only what the builder can change and
//! writes only that, so everything else comes back as it was. Data that a form
//! cannot show in full is refused with a reason and left alone.

pub mod blocks;
pub mod changes;
pub mod furniture;
pub mod handoff;
pub mod inspect;
pub mod items;

pub use blocks::{BannerForm, BlockForm, SignForm, StorageForm};
pub use furniture::{DisplayForm, FrameForm, Kind, ObjectForm, PaintingForm, StandForm};
pub use inspect::{BlockEdit, ObjectEdit, Opening};
