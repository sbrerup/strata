//! The program is a command for terminals and an app for the desktop at once.

use windows::Win32::System::Console::{FreeConsole, GetConsoleProcessList, GetConsoleWindow};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

/// Windows 11 opens no console for the app, because the manifest says so. Older versions do.
/// Close it again when nobody else uses it.
pub fn leave_own_console() {
    let mut users = [0; 2];
    // SAFETY: the list is on this stack and its length goes along with it.
    unsafe {
        if GetConsoleProcessList(&mut users) == 1 {
            let _ = FreeConsole();
        }
    }
}
/// Say why the program cannot go on: in the terminal, or else in a box on the desktop.
pub fn last_words(text: &str) {
    eprintln!("{text}");
    // SAFETY: both texts live until the box is closed.
    unsafe {
        if GetConsoleWindow().is_invalid() {
            MessageBoxW(None, &HSTRING::from(text), w!("Strata"), MB_OK | MB_ICONERROR);
        }
    }
}
