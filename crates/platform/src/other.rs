//! Systems whose window library already gives raw movement and paces frames.

use crate::{Caption, Pace};

pub struct Pacer {
    tell: Box<dyn Fn(Pace) + Send>,
}
impl Pacer {
    pub fn new(tell: impl Fn(Pace) + Send + 'static) -> Self {
        Self { tell: Box::new(tell) }
    }
    pub fn follow(&mut self, _: &wgpu::Surface, _: bool) {}
    /// Drawing waits for the screen itself here, so a frame may start at once.
    pub fn arm(&mut self, frame: u64) {
        (self.tell)(Pace::Ready(frame));
    }
    pub fn begun(&self, _: u64) {}
    pub fn presented(&mut self, _: std::time::Duration) {}
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    pub frames: u32,
    pub refreshes: u32,
    pub seconds: f64,
}
impl Shown {
    pub fn read(_: &wgpu::Surface) -> Option<Self> {
        None
    }
}
/// Movement comes from the window's own events. The window adds it with `add`.
pub struct Mouse {
    moved: std::cell::Cell<(f64, f64)>,
    listening: bool,
}
impl Mouse {
    pub fn new(_: impl Fn() + Send + Sync + 'static) -> Self {
        Self { moved: Default::default(), listening: false }
    }
    pub fn listen(&mut self, on: bool) {
        if self.listening != on {
            self.listening = on;
            self.moved.take();
        }
    }
    pub fn add(&self, x: f64, y: f64) {
        if self.listening {
            let (a, b) = self.moved.get();
            self.moved.set((a + x, b + y));
        }
    }
    pub fn take(&self) -> (f64, f64) {
        self.moved.take()
    }
}
/// The window library has applied the user's choice already.
pub fn wheel_lines() -> Option<u32> {
    Some(3)
}
pub struct TitleBar;
impl TitleBar {
    pub fn new(_: &winit::window::Window) -> Self {
        Self
    }
    pub fn ours(&self) -> bool {
        false
    }
    pub fn set(&self, _: Caption) {}
    pub fn maximize_state(&self) -> (bool, bool) {
        (false, false)
    }
    pub fn ending(&self) -> bool {
        false
    }
    pub fn keep_running(&self, _: &str) {}
}
/// Only the versions for Windows kept settings where we cannot read them as a file.
pub fn old_settings() -> Vec<(String, serde_json::Value)> {
    Vec::new()
}
/// Date and time in the time zone and the format of this computer.
#[allow(unsafe_code)]
pub fn local_time(at: std::time::SystemTime) -> String {
    let since = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs() as libc::time_t;
    let mut out = [0u8; 80];
    // SAFETY: every pointer is to a value on this stack that outlives its call, and strftime
    // writes no more than the length it is given.
    let written = unsafe {
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut parts);
        libc::strftime(out.as_mut_ptr().cast(), out.len(), c"%x %H:%M".as_ptr(), &parts)
    };
    String::from_utf8_lossy(&out[..written]).into_owned()
}
/// Only Windows opens a console of its own.
pub fn leave_own_console() {}
/// Say why the program cannot go on.
pub fn last_words(text: &str) {
    eprintln!("{text}");
}
