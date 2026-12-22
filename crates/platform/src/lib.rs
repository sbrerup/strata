//! The few things a window needs from the system that no library offers: a frame for
//! every refresh, the raw movement of the mouse, and a title bar of our own.

#[cfg(windows)]
#[path = "windows/mod.rs"]
mod system;
#[cfg(not(windows))]
#[path = "other.rs"]
mod system;

pub use system::{
    Mouse, Pacer, Shown, TitleBar, last_words, leave_own_console, local_time, old_settings, wheel_lines,
};

/// What the pacing thread tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// The screen can take this frame. Draw it once all waiting input is handled.
    Ready(u64),
    /// The frame is still not begun. Draw it now, even if input keeps coming.
    Overdue(u64),
}

/// The parts of our own title bar, in physical pixels of the window's content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caption {
    pub height: i32,
    /// Buttons and fields in the bar, which do not drag the window. Each is x, y, width, height.
    pub controls: Vec<[i32; 4]>,
    pub maximize: [i32; 4],
}
