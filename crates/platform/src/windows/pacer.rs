//! Waits for the screen on a thread of its own, so the window never does.

use crate::Pace;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, WAIT_EVENT, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Graphics::Dxgi::DXGI_FRAME_STATISTICS;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, GetCurrentProcess,
    GetCurrentThread, SetEvent, SetThreadPriority, SetWaitableTimer, THREAD_PRIORITY_HIGHEST,
    TIMER_ALL_ACCESS, WaitForMultipleObjects, WaitForSingleObject,
};

type Dx12 = wgpu::hal::api::Dx12;
/// Longer than this without a sign from the screen means it is off or covered.
const LOST: u32 = 100;
const PATIENCE: u32 = 2;

struct Owned(HANDLE);
// SAFETY: handles of events and swap chains may be used and closed from any thread.
unsafe impl Send for Owned {}
// SAFETY: as above.
unsafe impl Sync for Owned {}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: we own the handle, and nothing uses it after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
#[derive(Default)]
struct Orders {
    screen: Option<Arc<Owned>>,
    new_chain: bool,
    armed: Option<Order>,
    stop: bool,
}
#[derive(Clone, Copy)]
struct Order {
    frame: u64,
    presents: u64,
    not_before: Option<Instant>,
}
struct Shared {
    orders: Mutex<Orders>,
    event: Owned,
    begun: AtomicU64,
}
pub struct Pacer {
    shared: Arc<Shared>,
    presents: u64,
    hold: Hold,
}
impl Pacer {
    pub fn new(tell: impl Fn(Pace) + Send + 'static) -> Self {
        // SAFETY: creates an unnamed event that resets itself.
        let event = unsafe { CreateEventW(None, false, false, None) }.expect("an event");
        let shared =
            Arc::new(Shared { orders: Mutex::default(), event: Owned(event), begun: AtomicU64::new(0) });
        let ours = shared.clone();
        std::thread::Builder::new().name("pacing".into()).spawn(move || run(&ours, &tell)).expect("a thread");
        Self { shared, presents: 0, hold: Hold::default() }
    }
    fn order(&self, change: impl FnOnce(&mut Orders)) {
        change(&mut self.shared.orders.lock().expect("orders"));
        // SAFETY: the event lives as long as `shared`.
        let _ = unsafe { SetEvent(self.shared.event.0) };
    }
    /// Call after every `configure`. `fresh` when the surface itself is new.
    pub fn follow(&mut self, surface: &wgpu::Surface, fresh: bool) {
        // SAFETY: the handle is only copied while the surface is borrowed. Our own copy
        // stays valid when the next `configure` closes the original.
        let copy = unsafe {
            surface.as_hal::<Dx12>().and_then(|s| s.waitable_handle()).and_then(|handle| {
                let (us, mut copy) = (GetCurrentProcess(), HANDLE::default());
                DuplicateHandle(us, handle, us, &mut copy, 0, false, DUPLICATE_SAME_ACCESS).ok()?;
                Some(Arc::new(Owned(copy)))
            })
        };
        if fresh {
            self.presents = 0;
            self.hold = Hold::default();
        }
        self.order(|o| {
            o.screen = copy;
            o.new_chain |= fresh;
        });
    }
    /// Ask for `Pace::Ready(frame)` as soon as the screen can take another frame.
    pub fn arm(&mut self, frame: u64) {
        let order = Order { frame, presents: self.presents, not_before: self.hold.until() };
        self.order(|o| o.armed = Some(order));
    }
    pub fn begun(&self, frame: u64) {
        self.shared.begun.store(frame, SeqCst);
    }
    /// Call right after a present that took `blocked` to return.
    pub fn presented(&mut self, blocked: Duration) {
        self.presents += 1;
        self.hold.learn(Instant::now(), blocked);
    }
}
/// Graphics drivers can limit the frame rate by making every present wait. The input of
/// that frame gets old in the meantime. So we wait first and read the input after that.
#[derive(Debug, Default)]
struct Hold {
    since: Option<Instant>,
    wait: f64,
}
impl Hold {
    /// Presents should still wait for this long, as room for frames that take longer.
    const SPARE: f64 = 0.001;
    const LONGEST: f64 = 0.03;
    fn learn(&mut self, now: Instant, blocked: Duration) {
        let blocked = blocked.as_secs_f64();
        // Too late is worse than too early, so step back fast.
        self.wait = if blocked < 0.0003 {
            if self.wait < 0.0005 { 0.0 } else { self.wait - 0.0005 }
        } else {
            (self.wait + (blocked - Self::SPARE) * 0.15).clamp(0.0, Self::LONGEST)
        };
        self.since = Some(now);
    }
    fn until(&self) -> Option<Instant> {
        self.since.filter(|_| self.wait > 0.0).map(|t| t + Duration::from_secs_f64(self.wait))
    }
}
impl Drop for Pacer {
    fn drop(&mut self) {
        self.order(|o| o.stop = true);
    }
}

fn run(shared: &Shared, tell: &dyn Fn(Pace)) {
    // SAFETY: changes only this thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut waits = 0;
    let mut lost = 0;
    let mut frame: Option<Order> = None;
    let timer = Timer::new();
    loop {
        let screen = {
            let mut o = shared.orders.lock().expect("orders");
            if o.stop {
                return;
            }
            if std::mem::take(&mut o.new_chain) {
                (waits, lost) = (0, 0);
            }
            frame = o.armed.take().or(frame);
            o.screen.clone()
        };
        let Some(Order { frame: number, presents, not_before }) = frame else {
            wait(&[shared.event.0], u32::MAX);
            continue;
        };
        // The screen signs once for each frame it has shown, plus once at the start. A
        // frame may begin when we have taken one sign more than the frames sent, so there
        // is never a second one waiting in line.
        if let Some(screen) = &screen {
            let mut again = false;
            while waits <= presents {
                match wait(&[screen.0, shared.event.0], LOST) {
                    WAIT_OBJECT_0 => {
                        waits += 1;
                        lost = 0;
                    }
                    WAIT_EVENT(1) => {
                        again = true;
                        break;
                    }
                    failed => {
                        if failed != WAIT_TIMEOUT {
                            // Never at full speed on a handle that broke.
                            wait(&[], 1);
                        }
                        lost += 1;
                        if lost > 1 {
                            // This sign never came. Count on without it.
                            waits = presents;
                        }
                        break;
                    }
                }
            }
            if again {
                continue;
            }
            if waits > presents {
                // Signs given up as lost may still arrive.
                while wait(&[screen.0], 0) == WAIT_OBJECT_0 {}
            }
        }
        frame = None;
        if let Some(rest) = not_before.and_then(|t| t.checked_duration_since(Instant::now())) {
            timer.sleep(rest);
        }
        tell(Pace::Ready(number));
        let mut left = PATIENCE;
        while shared.begun.load(SeqCst) < number {
            wait(&[], 1);
            left -= 1;
            if left == 0 {
                tell(Pace::Overdue(number));
                break;
            }
        }
    }
}
/// Sleeps to within a fraction of a millisecond, which ordinary waits do not.
struct Timer(Option<Owned>);
impl Timer {
    fn new() -> Self {
        // SAFETY: creates an unnamed timer.
        let timer = unsafe {
            CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0)
        };
        Self(timer.ok().map(Owned))
    }
    fn sleep(&self, time: Duration) {
        let ticks = (time.as_nanos() / 100) as i64;
        let Some(timer) = self.0.as_ref().filter(|_| ticks > 0) else { return };
        // SAFETY: we own the timer, and the due time is read before the call returns.
        if unsafe { SetWaitableTimer(timer.0, &-ticks, 0, None, None, false) }.is_ok() {
            wait(&[timer.0], LOST);
        }
    }
}
fn wait(handles: &[HANDLE], milliseconds: u32) -> WAIT_EVENT {
    match handles {
        [] => {
            std::thread::sleep(std::time::Duration::from_millis(milliseconds.into()));
            WAIT_TIMEOUT
        }
        // SAFETY: the callers own these handles for the length of the call.
        [one] => unsafe { WaitForSingleObject(*one, milliseconds) },
        // SAFETY: as above.
        many => unsafe { WaitForMultipleObjects(many, false, milliseconds) },
    }
}

/// When frames really reached the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// Frames shown so far.
    pub frames: u32,
    /// Refreshes of the screen so far.
    pub refreshes: u32,
    /// Seconds, on the clock of the last refresh.
    pub seconds: f64,
}
impl Shown {
    pub fn read(surface: &wgpu::Surface) -> Option<Self> {
        let mut s = DXGI_FRAME_STATISTICS::default();
        let mut frequency = 0;
        // SAFETY: the swap chain is alive while the surface is borrowed.
        unsafe {
            surface.as_hal::<Dx12>()?.swap_chain()?.GetFrameStatistics(&mut s).ok()?;
            QueryPerformanceFrequency(&mut frequency).ok()?;
        }
        (frequency > 0 && s.SyncQPCTime > 0).then(|| Self {
            frames: s.PresentCount,
            refreshes: s.SyncRefreshCount,
            seconds: s.SyncQPCTime as f64 / frequency as f64,
        })
    }
}
