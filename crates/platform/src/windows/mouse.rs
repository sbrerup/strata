//! The mouse as it moves on the desk: no pointer acceleration, no rounding to pixels,
//! no edge of the screen. A thread of its own collects it, so even a mouse with 8,000
//! reports a second never slows the window down.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, mpsc};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTDEVICE_FLAGS, RAWINPUTHEADER, RID_INPUT, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetMessageW, GetSystemMetrics,
    GetWindowLongPtrW, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SM_CXSCREEN,
    SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SPI_GETWHEELSCROLLLINES,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowLongPtrW, SystemParametersInfoW, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_INPUT, WNDCLASSW,
};
use windows::core::w;

const LISTEN: u32 = WM_APP + 1;
const REST: u32 = WM_APP + 2;
const QUIT: u32 = WM_APP + 3;

struct Shared {
    x: AtomicI64,
    y: AtomicI64,
    /// Movement was reported and not taken yet.
    told: AtomicBool,
    tell: Box<dyn Fn() + Send + Sync>,
    /// The last position of a device that only knows positions, such as a remote desktop.
    last: AtomicI64,
}
pub struct Mouse {
    shared: Arc<Shared>,
    window: isize,
    listening: bool,
}
impl Mouse {
    /// `tell` is called from another thread when there is new movement to take.
    pub fn new(tell: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared {
            x: AtomicI64::new(0),
            y: AtomicI64::new(0),
            told: AtomicBool::new(false),
            tell: Box::new(tell),
            last: AtomicI64::new(i64::MIN),
        });
        let (send, receive) = mpsc::channel();
        let ours = shared.clone();
        let _ = std::thread::Builder::new().name("mouse".into()).spawn(move || run(&ours, &send));
        Self { shared, window: receive.recv().unwrap_or(0), listening: false }
    }
    fn post(&self, message: u32) {
        if self.window != 0 {
            let window = HWND(self.window as *mut _);
            // SAFETY: a message without pointers, to a window of our own thread.
            let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
        }
    }
    pub fn listen(&mut self, on: bool) {
        if self.listening != on {
            self.listening = on;
            self.take();
            self.shared.last.store(i64::MIN, SeqCst);
            self.post(if on { LISTEN } else { REST });
        }
    }
    /// Movement since the last call, in counts of the mouse. Right and down are positive.
    pub fn take(&self) -> (f64, f64) {
        self.shared.told.store(false, SeqCst);
        (self.shared.x.swap(0, SeqCst) as f64, self.shared.y.swap(0, SeqCst) as f64)
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        self.post(QUIT);
    }
}

/// How many lines of a list a notch of the wheel moves, as the user chose. None is a page.
pub fn wheel_lines() -> Option<u32> {
    let mut lines = 3u32;
    // SAFETY: writes one number.
    let _ = unsafe {
        let flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
        SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some((&raw mut lines).cast()), flags)
    };
    Some(lines).filter(|n| *n != u32::MAX)
}

fn run(shared: &Arc<Shared>, ready: &mpsc::Sender<isize>) {
    let name = w!("Strata mouse");
    // SAFETY: a plain window class and a window that is never shown. The pointer stored in
    // it stays valid because `shared` outlives the message loop below.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let module = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: module,
            lpszClassName: name,
            ..Default::default()
        });
        let made = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            name,
            name,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(module),
            None,
        );
        let Ok(window) = made else {
            let _ = ready.send(0);
            return;
        };
        SetWindowLongPtrW(window, GWLP_USERDATA, Arc::as_ptr(shared) as isize);
        let _ = ready.send(window.0 as isize);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}
fn register(window: HWND, on: bool) {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: if on { RAWINPUTDEVICE_FLAGS(0) } else { RIDEV_REMOVE },
        hwndTarget: if on { window } else { HWND::default() },
    };
    // SAFETY: a complete description of one device class.
    let _ = unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32) };
}
unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        LISTEN | REST => register(window, message == LISTEN),
        // SAFETY: ends the loop of this thread.
        QUIT => unsafe { PostQuitMessage(0) },
        WM_INPUT => {
            // SAFETY: set in `run` before any message arrives, and alive until the loop ends.
            let shared = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Shared).as_ref() };
            if let Some(shared) = shared {
                read(shared, HRAWINPUT(l.0 as *mut _));
            }
        }
        _ => {}
    }
    // SAFETY: passes on what we were given. Raw input needs this to be freed.
    unsafe { DefWindowProcW(window, message, w, l) }
}
fn read(shared: &Shared, input: HRAWINPUT) {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: the buffer has the size we give. Mouse reports always fit into it.
    let got = unsafe {
        GetRawInputData(
            input,
            RID_INPUT,
            Some((&raw mut raw).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if got == u32::MAX || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return;
    }
    // SAFETY: the type says this part of the union is the one filled in.
    let mouse = unsafe { raw.data.mouse };
    let (mut x, mut y) = (i64::from(mouse.lLastX), i64::from(mouse.lLastY));
    if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 != 0 {
        let (w, h) = if mouse.usFlags.0 & MOUSE_VIRTUAL_DESKTOP.0 != 0 {
            (SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN)
        } else {
            (SM_CXSCREEN, SM_CYSCREEN)
        };
        // SAFETY: reads two numbers.
        let (w, h) = unsafe { (GetSystemMetrics(w), GetSystemMetrics(h)) };
        let now = (x * i64::from(w) / 65535) << 32 | (y * i64::from(h) / 65535);
        let last = shared.last.swap(now, SeqCst);
        if last == i64::MIN {
            return;
        }
        (x, y) = ((now >> 32) - (last >> 32), (now & 0xffff_ffff) - (last & 0xffff_ffff));
    }
    if (x, y) != (0, 0) {
        shared.x.fetch_add(x, SeqCst);
        shared.y.fetch_add(y, SeqCst);
        if !shared.told.swap(true, SeqCst) {
            (shared.tell)();
        }
    }
}
