//! Uses a small real window with messages that only it receives: the pointer and the
//! keyboard of the desktop stay free. Prints what came of it.

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows_only {
    use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
    use strata::gui::{Editor, Start, Trial, run_trial};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::BOOL;

    fn window() -> HWND {
        unsafe extern "system" fn found(hwnd: HWND, out: LPARAM) -> BOOL {
            // SAFETY: `out` is the place given below. Only our own large window counts.
            unsafe {
                let mut r = RECT::default();
                if IsWindowVisible(hwnd).as_bool()
                    && GetWindowRect(hwnd, &mut r).is_ok()
                    && r.right - r.left > 300
                {
                    *(out.0 as *mut HWND) = hwnd;
                }
            }
            true.into()
        }
        let mut hwnd = HWND::default();
        // SAFETY: the place outlives the call.
        let _ = unsafe {
            EnumThreadWindows(GetCurrentThreadId(), Some(found), LPARAM(&mut hwnd as *mut _ as isize))
        };
        hwnd
    }
    fn post(message: u32, w: usize, l: isize) {
        // SAFETY: a message to our own window.
        let _ = unsafe { PostMessageW(Some(window()), message, WPARAM(w), LPARAM(l)) };
    }
    fn at(x: i32, y: i32) -> isize {
        ((y << 16) | (x & 0xffff)) as isize
    }
    /// A point of the window on the desktop, as messages about the frame give it.
    fn desktop(x: i32, y: i32) -> isize {
        let mut p = POINT { x, y };
        // SAFETY: converts a point of our own window.
        let _ = unsafe { ClientToScreen(window(), &mut p) };
        at(p.x, p.y)
    }
    fn hit(x: i32, y: i32) -> isize {
        // SAFETY: asks our own window, on its thread.
        unsafe { SendMessageW(window(), WM_NCHITTEST, None, Some(LPARAM(desktop(x, y)))).0 }
    }
    fn key(code: usize, scan: isize, down: bool) {
        let l = 1 | scan << 16 | if down { 0 } else { 3 << 30 };
        post(if down { WM_KEYDOWN } else { WM_KEYUP }, code, l);
    }
    /// The real pointer is elsewhere, so the system keeps saying that it left. Do not listen.
    fn keep_the_pointer() {
        static BEFORE: AtomicIsize = AtomicIsize::new(0);
        const LEFT: u32 = 0x02A3;
        unsafe extern "system" fn hear(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if message == LEFT {
                return LRESULT(0);
            }
            // SAFETY: the procedure that the window had before.
            unsafe {
                let before = std::mem::transmute::<isize, WNDPROC>(BEFORE.load(Relaxed));
                CallWindowProcW(before, hwnd, message, w, l)
            }
        }
        // SAFETY: our own window, on its thread.
        unsafe {
            BEFORE.store(GetWindowLongPtrW(window(), GWLP_WNDPROC), Relaxed);
            SetWindowLongPtrW(window(), GWLP_WNDPROC, hear as *const () as isize);
        }
    }
    fn press(message: u32, w: usize, x: i32, y: i32) {
        post(message, w, at(x, y));
    }
    fn width() -> i32 {
        let mut r = RECT::default();
        // SAFETY: asks our own window.
        let _ = unsafe { GetClientRect(window(), &mut r) };
        r.right
    }
    type Step = (f64, &'static str, fn(&mut Editor));

    pub fn main() {
        let (w, h) = (1000, 700);
        let steps: Vec<Step> = vec![
            (0.6, "opened", |_| {}),
            (0.1, "move to the middle", |_| post(WM_MOUSEMOVE, 0, at(420, 420))),
            // It has left again by now, and comes back at the same place.
            (0.1, "back at the same place", |_| {
                keep_the_pointer();
                post(WM_MOUSEMOVE, 0, at(420, 420));
            }),
            (0.1, "right button down", |_| press(WM_RBUTTONDOWN, 2, 420, 420)),
            (0.1, "right button up", |_| press(WM_RBUTTONUP, 0, 420, 420)),
            (0.1, "left button down", |_| press(WM_LBUTTONDOWN, 1, 420, 420)),
            (0.1, "left button up", |_| press(WM_LBUTTONUP, 0, 420, 420)),
            (0.5, "W down", |_| key(0x57, 0x11, true)),
            (0.4, "W up", |_| key(0x57, 0x11, false)),
            (0.3, "wheel", |_| {
                post(WM_MOUSEMOVE, 0, at(420, 420));
                post(WM_MOUSEWHEEL, 120 << 16, desktop(420, 420));
            }),
            (0.1, "E", |_| key(0x45, 0x12, true)),
            (0.1, "E up", |_| key(0x45, 0x12, false)),
            (0.1, "title bar, button, maximize, close, view", |_| {
                println!(
                    "    hits {:?}",
                    [(width() / 2, 8), (210, 36), (width() - 70, 20), (width() - 20, 20), (420, 420)]
                        .map(|(x, y)| hit(x, y))
                );
            }),
            (0.5, "larger", |_| {
                // SAFETY: our own window.
                let _ = unsafe {
                    SetWindowPos(window(), None, 0, 0, 1240, 800, SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER)
                };
            }),
            (0.5, "smaller than allowed", |_| {
                // SAFETY: our own window.
                let _ = unsafe {
                    SetWindowPos(window(), None, 0, 0, 500, 300, SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER)
                };
            }),
            (0.3, "close with unsaved work", |_| post(WM_CLOSE, 0, 0)),
        ];
        let (mut time, mut next, mut due) = (0.0, 0, 0.0);
        let trial = Trial {
            at: (60, 60),
            size: (w, h),
            step: Box::new(move |ed, dt| {
                time += dt;
                if time >= due {
                    if next > 0 {
                        let mut r = RECT::default();
                        // SAFETY: asks our own window.
                        let _ = unsafe { GetClientRect(window(), &mut r) };
                        println!(
                            "{:<24} blocks {} tool {:<6} eye {:.2?} dialog {:?} size {}x{}",
                            steps[next - 1].1,
                            ed.world.count,
                            ed.tools.tool().name(),
                            ed.eye().to_array(),
                            ed.dialogs.top(),
                            r.right,
                            r.bottom
                        );
                    }
                    let Some((wait, _, act)) = steps.get(next) else { return false };
                    act(ed);
                    due = time + wait;
                    next += 1;
                }
                true
            }),
        };
        if let Err(e) = run_trial(strata_assets::Assets::open(), Start::Sample, trial) {
            println!("{e}");
        }
    }
}
fn main() {
    #[cfg(windows)]
    windows_only::main();
}
