//! Our header as the title bar. The system still moves, resizes, snaps and shades the
//! window. Only its own caption is gone.

use crate::Caption;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
use windows::Win32::UI::Shell::{
    ABM_GETAUTOHIDEBAR, APPBARDATA, DefSubclassProc, RemoveWindowSubclass, SHAppBarMessage, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetSystemMenu, HTCAPTION, HTCLIENT, HTMAXBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed,
    NCCALCSIZE_PARAMS, PostMessageW, SM_CXPADDEDBORDER, SM_CYFRAME, SW_MAXIMIZE, SW_RESTORE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowPos,
    ShowWindow, TPM_RETURNCMD, TrackPopupMenu, WINDOWPOS, WM_CLOSE, WM_DPICHANGED, WM_ENDSESSION,
    WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCRBUTTONUP, WM_QUERYENDSESSION, WM_SYSCOMMAND, WM_SYSKEYDOWN,
    WM_WINDOWPOSCHANGING,
};

use windows::core::HSTRING;

const ID: usize = 0x5354;

#[derive(Default)]
struct Shared {
    caption: Mutex<Caption>,
    over: AtomicBool,
    down: AtomicBool,
    /// Where the system wants the window while it changes to the scale of another screen.
    rescaled: Mutex<Option<RECT>>,
    /// The computer shuts down or the user signs out.
    ending: AtomicBool,
    /// Why that should wait.
    unsaved: Mutex<Option<HSTRING>>,
}
pub struct TitleBar {
    shared: Arc<Shared>,
    redraw: Option<isize>,
}
impl TitleBar {
    /// Take over the caption. Does nothing without a window of this system.
    pub fn new(window: &winit::window::Window) -> Self {
        let shared = Arc::new(Shared::default());
        let handle = window.window_handle().ok().map(|h| h.as_raw());
        let Some(RawWindowHandle::Win32(handle)) = handle else { return Self { shared, redraw: None } };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        let data = Arc::into_raw(shared.clone()) as usize;
        // SAFETY: `data` stays valid until the window is destroyed, where it is released.
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(handle_message), ID, data);
            let same = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, same);
        }
        Self { shared, redraw: Some(handle.hwnd.get()) }
    }
    /// Whether our header replaces the system's.
    pub fn ours(&self) -> bool {
        self.redraw.is_some()
    }
    pub fn set(&self, caption: Caption) {
        let mut now = self.shared.caption.lock().expect("caption");
        if *now != caption {
            *now = caption;
        }
    }
    /// The maximize button belongs to the system, which shows its window layouts there.
    /// So the pointer over it and a press on it are known only here.
    pub fn maximize_state(&self) -> (bool, bool) {
        (self.shared.over.load(Relaxed), self.shared.down.load(Relaxed))
    }
    /// The window is asked to close because the computer shuts down or the user signs out.
    pub fn ending(&self) -> bool {
        self.shared.ending.load(Relaxed)
    }
    /// Answer that with a reason to wait, which the system shows to the user.
    pub fn keep_running(&self, why: &str) {
        *self.shared.unsaved.lock().expect("reason") = Some(why.into());
    }
}

fn inside(r: &[i32; 4], p: POINT) -> bool {
    p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3]
}
fn frame(hwnd: HWND) -> i32 {
    // SAFETY: reads numbers about a living window.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}
fn screen_point(l: LPARAM) -> POINT {
    POINT { x: i32::from(l.0 as i16), y: i32::from((l.0 >> 16) as i16) }
}
unsafe extern "system" fn handle_message(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the pointer comes from `TitleBar::new` and is released only at the end.
    let shared = unsafe { &*(data as *const Shared) };
    // SAFETY: hands the message on unchanged.
    let next = || unsafe { DefSubclassProc(hwnd, message, w, l) };
    match message {
        WM_NCCALCSIZE if w.0 != 0 => {
            // SAFETY: with a true `w` the system passes this structure and reads it back.
            let area = unsafe { &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] };
            let top = area.top;
            let result = next();
            if result.0 != 0 {
                return result;
            }
            area.top = top;
            // SAFETY: asks about a living window.
            if unsafe { IsZoomed(hwnd) }.as_bool() {
                // A maximized window hangs over the screen by the width of its frame.
                area.top += frame(hwnd);
                leave_taskbar(area);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // SAFETY: the system passes a rectangle.
            *shared.rescaled.lock().expect("place") = Some(unsafe { *(l.0 as *const RECT) });
            let result = next();
            *shared.rescaled.lock().expect("place") = None;
            result
        }
        WM_WINDOWPOSCHANGING => {
            // The window library adds the height of the caption that we took away, so the
            // window would grow with every move between two screens.
            if let Some(r) = *shared.rescaled.lock().expect("place") {
                // SAFETY: the system passes this structure and reads it back.
                let to = unsafe { &mut *(l.0 as *mut WINDOWPOS) };
                (to.x, to.y, to.cx, to.cy) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
            }
            next()
        }
        WM_QUERYENDSESSION => {
            shared.ending.store(true, Relaxed);
            // SAFETY: a message to this window, on its own thread. It is answered before this returns.
            unsafe { SendMessageW(hwnd, WM_CLOSE, None, None) };
            shared.ending.store(false, Relaxed);
            let why = shared.unsaved.lock().expect("reason").take();
            if let Some(why) = &why {
                // SAFETY: names a living window, and the system copies the text.
                let _ = unsafe { ShutdownBlockReasonCreate(hwnd, why) };
            }
            LRESULT(why.is_none().into())
        }
        WM_ENDSESSION => {
            // SAFETY: names a living window. Without a reason this does nothing.
            let _ = unsafe { ShutdownBlockReasonDestroy(hwnd) };
            next()
        }
        WM_NCHITTEST => {
            let result = next();
            if result.0 != HTCLIENT as isize {
                return result;
            }
            let mut p = screen_point(l);
            // SAFETY: converts a point for a living window.
            let zoomed = unsafe {
                let _ = ScreenToClient(hwnd, &mut p);
                IsZoomed(hwnd).as_bool()
            };
            let caption = shared.caption.lock().expect("caption");
            let edge = frame(hwnd);
            let hit = if !zoomed && p.y < edge / 2 {
                let mut area = RECT::default();
                // SAFETY: fills in a rectangle.
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut area) };
                match p.x {
                    x if x < edge => HTTOPLEFT,
                    x if x >= area.right - edge => HTTOPRIGHT,
                    _ => HTTOP,
                }
            } else if inside(&caption.maximize, p) {
                HTMAXBUTTON
            } else if p.y >= caption.height || caption.controls.iter().any(|r| inside(r, p)) {
                HTCLIENT
            } else {
                HTCAPTION
            };
            LRESULT(hit as isize)
        }
        WM_NCMOUSEMOVE | WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            let over = message == WM_NCMOUSEMOVE && w.0 == HTMAXBUTTON as usize;
            if shared.over.swap(over, Relaxed) != over {
                if !over {
                    shared.down.store(false, Relaxed);
                }
                repaint(hwnd);
            }
            next()
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w.0 == HTMAXBUTTON as usize => {
            shared.down.store(true, Relaxed);
            repaint(hwnd);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if w.0 == HTMAXBUTTON as usize => {
            if shared.down.swap(false, Relaxed) {
                // SAFETY: changes the state of a living window.
                unsafe {
                    let to = if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                    let _ = ShowWindow(hwnd, to);
                }
            }
            LRESULT(0)
        }
        WM_NCRBUTTONUP if w.0 == HTCAPTION as usize => {
            let p = screen_point(l);
            // SAFETY: shows the window's own menu and passes the choice on.
            unsafe {
                let menu = GetSystemMenu(hwnd, false);
                let chosen = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, None, hwnd, None);
                if chosen.0 != 0 {
                    let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen.0 as usize), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        // Alt+Space opens the menu of the window. That menu never tells when Space is let go,
        // so the camera would rise for ever if it knew that Space went down.
        WM_SYSKEYDOWN if w.0 == VK_SPACE.0 as usize => {
            // SAFETY: hands the message on unchanged.
            unsafe { DefWindowProcW(hwnd, message, w, l) }
        }
        WM_NCDESTROY => {
            // SAFETY: the last message. Releases what `TitleBar::new` handed over.
            unsafe {
                let _ = RemoveWindowSubclass(hwnd, Some(handle_message), ID);
                drop(Arc::from_raw(data as *const Shared));
                DefSubclassProc(hwnd, message, w, l)
            }
        }
        _ => next(),
    }
}
fn repaint(hwnd: HWND) {
    // SAFETY: marks the window as needing a new picture.
    let _ = unsafe { windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), None, false) };
}
/// Keep a row of pixels free for a taskbar that hides itself, or it could never return.
fn leave_taskbar(area: &mut RECT) {
    for edge in 0..4 {
        let mut data =
            APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: edge, ..Default::default() };
        // SAFETY: a complete request about one edge of the screen.
        if unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAR, &mut data) } != 0 {
            match edge {
                0 => area.left += 2,
                1 => area.top += 2,
                2 => area.right -= 2,
                _ => area.bottom -= 2,
            }
        }
    }
}
