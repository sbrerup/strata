//! The window and its frames. Every frame runs in one order: wait until the screen can
//! take it, read all input, move, draw, show. Nothing is drawn while nothing changes.

use super::clock::Clock;
use super::document::sample;
use super::editor::{Editor, Frame, SMALLEST, WindowAction, roomy};
use super::jobs::{Waker, system_picker};
use super::keys::Held;
use super::settings::Store;
use super::stage::{Sheets, Stage};
use super::{log::FrameLog, theme};
use egui::{CursorIcon, ViewportId};
use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use strata_assets::Assets;
use strata_core::{Error, Result, World, fail};
use strata_platform::{Mouse, Pace, Pacer, Shown, TitleBar};
use strata_render::Gpu;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{StartCause, Touch, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, DeviceEvents, EventLoop, EventLoopProxy};
use winit::window::{CursorGrabMode, CustomCursor, Fullscreen, Window, WindowId};

#[derive(Clone, Copy, Debug)]
pub enum Wake {
    Pace(Pace),
    /// Something finished on another thread, or the mouse moved while it steers.
    Draw,
}

/// A card that fails more often than this within a minute will not get better.
const MOST_CARDS: usize = 3;
/// The system may need a while to start a card again.
const PATIENCE: Duration = Duration::from_secs(15);

/// The graphics card and all that is on it.
struct Card {
    surface: wgpu::Surface<'static>,
    stage: Stage,
    /// Not configured yet.
    fresh: bool,
    /// Frames in a row that the window would not take.
    refused: u32,
}
impl Card {
    /// With `real`, the slow one that Windows draws with in place of a card will not do.
    fn new(
        window: &Arc<Window>,
        assets: &Arc<Assets>,
        wake: Waker,
        sheets: &mut Sheets,
        real: bool,
    ) -> Result<Self> {
        let instance = Gpu::instance();
        let surface = instance.create_surface(window.clone());
        let surface = surface.map_err(|e| Error(format!("Cannot open a window. {e}")))?;
        let gpu = Gpu::new(&instance, Some(&surface))?;
        if real && gpu.software() {
            fail!("The graphics card is gone.");
        }
        let stage = Stage::new(gpu, assets, wake, std::mem::take(sheets));
        Ok(Self { stage, surface, fresh: true, refused: 0 })
    }
    fn failed(&self) -> bool {
        self.stage.gpu.lost() || self.refused > 20
    }
}
/// A pen or a finger. They send no raw movement, so a turn follows the place.
#[derive(Default)]
struct Finger {
    at: Option<(u64, PhysicalPosition<f64>)>,
    moved: glam::DVec2,
}
impl Finger {
    fn follow(&mut self, touch: &Touch) {
        let (id, to) = (touch.id, touch.location);
        match (touch.phase, self.at) {
            (TouchPhase::Started, None) => self.at = Some((id, to)),
            (TouchPhase::Moved, Some((same, from))) if same == id => {
                self.moved += glam::DVec2::new(to.x - from.x, to.y - from.y);
                self.at = Some((id, to));
            }
            (TouchPhase::Ended | TouchPhase::Cancelled, Some((same, _))) if same == id => self.at = None,
            _ => {}
        }
    }
}
struct Shell {
    window: Arc<Window>,
    /// None while a new one is being looked for.
    card: Option<Card>,
    wake: Waker,
    /// What the last card showed of the panels.
    sheets: Sheets,
    /// When cards failed.
    failures: Vec<Instant>,
    /// The last of them was a real one.
    real: bool,
    config: wgpu::SurfaceConfiguration,
    pacer: Pacer,
    mouse: Mouse,
    finger: Finger,
    title: TitleBar,
    input: egui_winit::State,
    down: Held,
    /// When each waiting event arrived.
    times: Vec<Instant>,
    /// The pointer is locked, and goes back here afterwards.
    held: Option<PhysicalPosition<f64>>,
    steers: bool,
    pointer: PhysicalPosition<f64>,
    /// Where a button went down since the last frame.
    pressed: Option<PhysicalPosition<f64>>,
    keys_for_text: bool,
    cross: Option<(f64, CustomCursor)>,
    cursor: Option<CursorIcon>,
    shown: bool,
    name: String,
}
pub struct App {
    proxy: EventLoopProxy<Wake>,
    editor: Editor,
    egui: egui::Context,
    first: Start,
    shell: Option<Shell>,
    clock: Clock,
    log: FrameLog,
    frame: u64,
    /// A frame was asked for, and the screen has not taken it yet.
    armed: bool,
    due: bool,
    wake_at: Option<Instant>,
    failed: Option<Error>,
    trial: Option<Trial>,
}

/// A small window without focus that a script steers, to measure real frames.
pub struct Trial {
    /// In physical pixels from the corner of the second screen, if there is one: somebody may be busy on the first.
    pub at: (i32, i32),
    pub size: (u32, u32),
    /// Moves one frame of so many seconds. The window closes on false.
    pub step: Box<dyn FnMut(&mut Editor, f64) -> bool>,
}
/// What the window shows first.
#[derive(Default)]
pub enum Start {
    #[default]
    Sample,
    File(PathBuf),
    /// A copy without a file of its own, and a plan to look at.
    Review(Box<World>, PathBuf),
}
/// Show the window until it is closed.
pub fn run(assets: Arc<Assets>, first: Start) -> Result {
    start(assets, first, None)
}
pub fn run_trial(assets: Arc<Assets>, first: Start, trial: Trial) -> Result {
    start(assets, first, Some(trial))
}
fn start(assets: Arc<Assets>, first: Start, trial: Option<Trial>) -> Result {
    let events = EventLoop::<Wake>::with_user_event().build().map_err(|e| Error(e.to_string()))?;
    // We read raw movement ourselves, on another thread.
    if cfg!(windows) {
        events.listen_device_events(DeviceEvents::Never);
    }
    let egui = egui::Context::default();
    theme::install(&egui);
    theme::scroll_like_the_system(&egui);
    let mut app = App {
        proxy: events.create_proxy(),
        editor: Editor::new(assets, if trial.is_some() { Store::default() } else { Store::open() }),
        egui,
        first,
        shell: None,
        clock: Clock::default(),
        log: FrameLog::from_environment(),
        frame: 0,
        armed: false,
        due: false,
        wake_at: None,
        failed: None,
        trial,
    };
    thread_local! {
        /// The last mistake of the program itself on this thread.
        static FAULT: RefCell<String> = const { RefCell::new(String::new()) };
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        FAULT.set(info.to_string().chars().take(400).collect());
        before(info);
    }));
    let ended = catch_unwind(AssertUnwindSafe(|| events.run_app(&mut app)));
    let fault = ended.is_err().then(|| (app.editor.rescue(), FAULT.take()));
    // Nobody has to look at a window that only waits for the disk.
    let _ = catch_unwind(AssertUnwindSafe(|| app.shell = None));
    app.editor.finish_files();
    if let Some((kept, fault)) = fault {
        fail!("Strata had to stop because of a mistake in the program.\n{kept}\n\n{fault}");
    }
    if let Ok(Err(e)) = ended {
        fail!("{e}");
    }
    app.failed.take().map_or(Ok(()), Err)
}

/// Four ticks around a dot, dark under light, so it shows on every color.
fn precision_cursor(events: &ActiveEventLoop, scale: f64) -> Option<CustomCursor> {
    let side = ((25.0 * scale).round() as u32) | 1;
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 25 25" fill="none" stroke-linecap="round">
        <g stroke="#0a141c" stroke-opacity=".9" stroke-width="3.5"><path id="a" d="M12.5 3.5v5M12.5 16.5v5M3.5 12.5h5M16.5 12.5h5M12.5 12.5v.01"/></g>
        <path stroke="#f6ffff" stroke-width="1.5" d="M12.5 3.5v5M12.5 16.5v5M3.5 12.5h5M16.5 12.5h5M12.5 12.5v.01"/></svg>"##;
    let image = super::icons::render(svg, side, 25.0)?;
    let middle = (side / 2) as u16;
    let source = CustomCursor::from_rgba(image, side as u16, side as u16, middle, middle).ok()?;
    Some(events.create_custom_cursor(source))
}

impl Shell {
    /// Lock and hide the pointer while the mouse turns the view. Afterwards it is back where
    /// it was.
    fn steer(&mut self, on: bool) {
        self.mouse.listen(on);
        let pressed = self.pressed.take();
        if on == self.steers {
            return;
        }
        self.steers = on;
        if on {
            self.held = Some(pressed.unwrap_or(self.pointer));
            if self.window.set_cursor_grab(CursorGrabMode::Locked).is_err() {
                let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
            }
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            if let Some(at) = self.held.take().filter(|_| self.window.has_focus()) {
                let _ = self.window.set_cursor_position(at);
                self.pointer = at;
            }
        }
    }
}
impl App {
    fn open(&mut self, events: &ActiveEventLoop) -> Result {
        let error = |e: &dyn std::fmt::Display| Error(format!("Cannot open a window. {e}"));
        let mut attributes = Window::default_attributes()
            .with_title("Strata")
            .with_visible(false)
            .with_inner_size(LogicalSize::new(1520.0, 970.0))
            .with_min_inner_size(LogicalSize::new(SMALLEST.x, SMALLEST.y))
            .with_window_icon(super::icons::window_icon());
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes = attributes.with_no_redirection_bitmap(true);
        }
        #[cfg(target_os = "linux")]
        {
            // The same name as the entry in the application menu, so that both share an icon.
            use winit::platform::{wayland::WindowAttributesExtWayland, x11::WindowAttributesExtX11};
            attributes = WindowAttributesExtWayland::with_name(attributes, "strata", "strata");
            attributes = WindowAttributesExtX11::with_name(attributes, "strata", "strata");
        }
        attributes = attributes.with_theme(Some(winit::window::Theme::Dark));
        if let Some(t) = &self.trial {
            let first = events.primary_monitor();
            let second = events.available_monitors().find(|m| Some(m) != first.as_ref());
            let corner = second.or(first).map(|m| m.position()).unwrap_or_default();
            attributes = attributes
                .with_active(false)
                .with_window_level(winit::window::WindowLevel::AlwaysOnTop)
                .with_position(winit::dpi::PhysicalPosition::new(corner.x + t.at.0, corner.y + t.at.1))
                .with_inner_size(PhysicalSize::new(t.size.0, t.size.1));
        }
        let window = Arc::new(events.create_window(attributes).map_err(|e| error(&e))?);
        let title = TitleBar::new(&window);
        self.editor.header.ours = title.ours();
        let wake = |proxy: &EventLoopProxy<Wake>| {
            let proxy = proxy.clone();
            move || {
                let _ = proxy.send_event(Wake::Draw);
            }
        };
        let waker: Waker = Arc::new(wake(&self.proxy));
        let card = Card::new(&window, &self.editor.assets, waker.clone(), &mut Sheets::default(), false)?;
        let PhysicalSize { width, height } = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: strata_render::FORMAT,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Opaque,
            view_formats: Vec::new(),
        };
        let input = egui_winit::State::new(
            self.egui.clone(),
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(card.stage.gpu.device.limits().max_texture_dimension_2d as usize),
        );
        if self.trial.is_none() {
            self.editor.connect(system_picker(window.clone()), waker.clone());
            if let Some(folder) = strata_core::recovery::recovery_folder() {
                self.editor.keep_copies(folder);
            }
        }
        match std::mem::take(&mut self.first) {
            Start::Review(world, plan) => {
                self.editor.load(*world, None)?;
                super::assist::review_file(&mut self.editor, plan);
            }
            first => {
                self.editor.load(sample(), None)?;
                if let Start::File(path) = first {
                    self.editor.open_path(path, false);
                }
                self.editor.recover = true;
            }
        }
        let pace = self.proxy.clone();
        self.shell = Some(Shell {
            pacer: Pacer::new(move |p| {
                let _ = pace.send_event(Wake::Pace(p));
            }),
            mouse: Mouse::new(wake(&self.proxy)),
            finger: Finger::default(),
            window,
            card: Some(card),
            wake: waker,
            sheets: Sheets::default(),
            failures: Vec::new(),
            real: false,
            config,
            title,
            input,
            down: Held::default(),
            times: Vec::new(),
            held: None,
            steers: false,
            pointer: PhysicalPosition::default(),
            pressed: None,
            keys_for_text: true,
            cross: None,
            cursor: None,
            shown: false,
            name: String::new(),
        });
        self.configure();
        self.draw(events);
        Ok(())
    }
    /// Start again with another card after one failed. False when there is none now.
    fn renew(&mut self, events: &ActiveEventLoop) -> bool {
        let Some(s) = &mut self.shell else { return false };
        let now = Instant::now();
        if let Some(Card { surface, stage, .. }) = s.card.take() {
            // The old one has to let go of the window first.
            drop(surface);
            s.real = !stage.gpu.software();
            s.sheets = stage.into_sheets();
            s.failures.retain(|t| now - *t < Duration::from_secs(60));
            s.failures.push(now);
        }
        let hopeless = s.failures.len() > MOST_CARDS;
        let patient = s.failures.last().is_some_and(|t| now - *t < PATIENCE);
        let made = if hopeless {
            Err(Error("The graphics card fails again and again.".into()))
        } else {
            // While its driver is replaced, only the renderer of Windows is there.
            Card::new(&s.window, &self.editor.assets, s.wake.clone(), &mut s.sheets, patient && s.real)
        };
        match made {
            Ok(card) => {
                if s.real && card.stage.gpu.software() {
                    self.editor.toast(
                        "The graphics card is gone, so the view is slow. Start Strata again once it is back.",
                    );
                }
                s.card = Some(card);
                self.configure();
                true
            }
            Err(_) if !hopeless && patient => {
                self.editor.unseen();
                self.wake_at = now.checked_add(Duration::from_millis(500));
                false
            }
            Err(e) => {
                let kept = self.editor.rescue();
                self.failed = Some(Error(format!("{e}\nStrata had to close. {kept}")));
                events.exit();
                false
            }
        }
    }
    fn configure(&mut self) {
        let Some(s) = &mut self.shell else { return };
        let Some(card) = &mut s.card else { return };
        let size = s.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        (s.config.width, s.config.height) = (size.width, size.height);
        card.surface.configure(&card.stage.gpu.device, &s.config);
        s.pacer.follow(&card.surface, std::mem::take(&mut card.fresh));
        let rate = s.window.current_monitor().and_then(|m| m.refresh_rate_millihertz());
        self.clock.set_rate(rate);
    }
    fn want_frame(&mut self) {
        if let Some(s) = self.shell.as_mut().filter(|_| !self.armed && !self.due) {
            self.armed = true;
            s.pacer.arm(self.frame + 1);
        }
    }
    /// While the window is minimized, files and agents still get their answers. A picture of
    /// the view is drawn for them, but not shown.
    fn unseen(&mut self) {
        let (Some(s), editor) = (&mut self.shell, &mut self.editor) else { return };
        editor.unseen();
        if let Some(Card { stage, .. }) = s.card.as_mut().filter(|_| !editor.pictures.is_empty()) {
            let mut out =
                egui::FullOutput { pixels_per_point: s.window.scale_factor() as f32, ..Default::default() };
            let size = (s.config.width, s.config.height);
            let (commands, free) = stage.prepare(editor, &self.egui, &mut out, size).take();
            stage.gpu.queue.submit([commands.finish()]);
            stage.finish(&free);
        }
        self.wake_at = editor.tend_due().and_then(|due| Instant::now().checked_add(due));
    }
    /// Closed while nothing is drawn, for example from the taskbar.
    fn leave_unseen(&self, events: &ActiveEventLoop) {
        if self.editor.actions.contains(&WindowAction::Close) {
            events.exit();
        }
    }
    fn draw(&mut self, events: &ActiveEventLoop) {
        let begin = Instant::now();
        self.frame += 1;
        let gone = |s: &Shell| s.card.as_ref().is_none_or(Card::failed);
        let ready = !self.shell.as_ref().is_some_and(gone) || self.renew(events);
        let Some(s) = &mut self.shell else { return };
        (self.armed, self.due) = (false, false);
        s.pacer.begun(self.frame);
        if !ready {
            return self.leave_unseen(events);
        }
        self.wake_at = None;
        if s.window.is_minimized() == Some(true) || s.window.inner_size().width == 0 {
            s.steer(false);
            self.unseen();
            return self.leave_unseen(events);
        }
        if s.card.as_ref().is_some_and(|c| c.fresh) {
            // It came while the window was minimized and had no size.
            self.configure();
        }
        let Some(s) = &mut self.shell else { return };
        let dt = self.clock.tick();
        let scale = s.window.scale_factor();
        let turned = s.mouse.take();
        // The time between two frames is as long as the movement in it.
        let part = |at: Instant| 1.0 - ((begin - at).as_secs_f64() / dt.max(1e-6)).min(1.0);
        let frame = Frame {
            dt,
            times: s.times.drain(..).map(part).collect(),
            turned: glam::DVec2::from(turned) + std::mem::take(&mut s.finger.moved),
            maximized: s.window.is_maximized(),
            fullscreen: s.window.fullscreen().is_some(),
            active: s.window.has_focus(),
            maximize: s.title.maximize_state(),
        };
        let mut raw = s.input.take_egui_input(&s.window);
        raw.screen_rect = raw.screen_rect.map(roomy);
        s.down.keep(&mut raw.events);
        let editor = &mut self.editor;
        if let Some(trial) = &mut self.trial
            && !(trial.step)(editor, dt)
        {
            events.exit();
            return;
        }
        let mut out = self.egui.run_ui(raw, |ui| editor.frame(ui, &frame));
        let cursor = out.platform_output.cursor_icon;
        s.input.handle_platform_output(&s.window, std::mem::take(&mut out.platform_output));
        // egui sets the plain cross of the system whenever the pointer comes back.
        let over = s.input.is_pointer_in_window();
        let sharp = s.cross.as_ref().is_some_and(|(at, _)| *at == scale);
        let same = std::mem::replace(&mut s.cursor, over.then_some(cursor)) == Some(cursor) && sharp;
        if over && !same && cursor == CursorIcon::Crosshair {
            if !sharp {
                s.cross = precision_cursor(events, scale).map(|c| (scale, c));
            }
            if let Some((_, cross)) = &s.cross {
                s.window.set_cursor(cross.clone());
            }
        }
        for action in std::mem::take(&mut editor.actions) {
            match action {
                WindowAction::Minimize => s.window.set_minimized(true),
                WindowAction::Maximize => s.window.set_maximized(!s.window.is_maximized()),
                WindowAction::Fullscreen => {
                    let on = s.window.fullscreen().is_none();
                    s.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                }
                WindowAction::Close => {
                    events.exit();
                    return;
                }
            }
        }
        s.steer(editor.locks_pointer());
        // Outside of a field, Ctrl+C and the like are commands for the build.
        let typing = self.egui.text_edit_focused();
        if std::mem::replace(&mut s.keys_for_text, typing) != typing {
            s.input.set_clipboard_shortcuts(typing);
        }
        if s.name != editor.window_title() {
            s.name = editor.window_title();
            s.window.set_title(&s.name);
        }
        s.title.set(editor.header.caption(scale));

        let Some(card) = &mut s.card else { return };
        let (stage, size) = (&mut card.stage, (s.config.width, s.config.height));
        let made = catch_unwind(AssertUnwindSafe(|| stage.prepare(editor, &self.egui, &mut out, size)));
        let mut ready = match made {
            Ok(ready) => ready,
            // The painter of the panels relies on a card that works.
            Err(_) if stage.gpu.lost() => return self.want_frame(),
            Err(e) => resume_unwind(e),
        };
        if stage.gpu.ran_out() {
            editor.toast("The graphics card has no room left. Parts of the picture may be missing.");
        }
        let eye = editor.eye();
        let gpu = &stage.gpu;

        // The picture is taken last. Nothing may return between here and `present`.
        let mut target = card.surface.get_current_texture();
        if matches!(target, wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost) {
            card.surface.configure(&gpu.device, &s.config);
            s.pacer.follow(&card.surface, false);
            target = card.surface.get_current_texture();
        }
        use wgpu::CurrentSurfaceTexture::{Lost, Outdated, Validation};
        card.refused = if matches!(target, Lost | Outdated | Validation) { card.refused + 1 } else { 0 };
        let (target, again) = match target {
            wgpu::CurrentSurfaceTexture::Success(t) => (Some(t), false),
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => (Some(t), true),
            _ => (None, true),
        };
        let mut blocked = Duration::ZERO;
        if let Some(target) = target {
            let view = target.texture.create_view(&Default::default());
            let mut pass = ready
                .commands
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("window"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.106, g: 0.118, b: 0.141, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            stage.paint(&mut pass, &ready);
            drop(pass);
            let (commands, free) = ready.take();
            gpu.queue.submit([commands.finish()]);
            s.window.pre_present_notify();
            let sent = Instant::now();
            gpu.queue.present(target);
            blocked = sent.elapsed();
            s.pacer.presented(blocked);
            stage.finish(&free);
        } else {
            // The picture of the build is kept, so it must be finished all the same.
            let (commands, free) = ready.take();
            gpu.queue.submit([commands.finish()]);
            stage.finish(&free);
        }
        if !s.shown {
            // Shown only now, so the window never opens empty.
            s.shown = true;
            if self.trial.is_none() {
                s.window.set_maximized(true);
            }
            s.window.set_visible(true);
        }
        let shown = Shown::read(&card.surface);
        self.log.add(dt, begin.elapsed().saturating_sub(blocked), blocked, shown, eye);
        let delay = out.viewport_output.get(&ViewportId::ROOT).map_or(Duration::MAX, |v| v.repaint_delay);
        if again || editor.moving() || self.trial.is_some() || delay.is_zero() {
            self.want_frame();
        } else {
            let delay = editor.tend_due().map_or(delay, |due| due.min(delay));
            self.wake_at = Instant::now().checked_add(delay);
            self.clock.rest();
        }
    }
}
impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.shell.is_none()
            && let Err(e) = self.open(events)
        {
            self.failed = Some(e);
            events.exit();
        }
    }
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.wake_at = None;
            self.want_frame();
        }
    }
    fn user_event(&mut self, events: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Draw => self.want_frame(),
            Wake::Pace(Pace::Ready(frame)) => {
                if self.armed && frame == self.frame + 1 {
                    (self.armed, self.due) = (false, true);
                    if let Some(s) = &self.shell {
                        // The system delivers this once no input is waiting.
                        s.window.request_redraw();
                    }
                }
            }
            Wake::Pace(Pace::Overdue(frame)) => {
                if self.due && frame == self.frame + 1 {
                    self.draw(events);
                }
            }
        }
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(s) = &mut self.shell else { return };
        match &event {
            WindowEvent::RedrawRequested => {
                if self.due {
                    self.draw(events);
                } else {
                    self.want_frame();
                }
                return;
            }
            WindowEvent::Resized(size) => {
                let _ = s.input.on_window_event(&s.window, &event);
                if size.width > 0 && size.height > 0 {
                    if (size.width, size.height) != (s.config.width, s.config.height) {
                        self.configure();
                    }
                    // Drawn at once, so the content keeps up with the edge being dragged.
                    self.draw(events);
                }
                return;
            }
            WindowEvent::CloseRequested if s.title.ending() => {
                // The system may end the program at any moment, or keep it running.
                self.editor.keep_work();
                if self.editor.modified() {
                    s.title.keep_running("Your build is not saved yet.");
                    if !self.editor.dialogs.any() {
                        self.editor.quit();
                    }
                    self.want_frame();
                } else {
                    self.editor.finish_files();
                }
                return;
            }
            WindowEvent::CloseRequested => {
                if s.window.is_minimized() != Some(true) {
                    self.editor.quit();
                } else if self.editor.quit_unseen() {
                    s.window.set_minimized(false);
                }
                self.want_frame();
                return;
            }
            WindowEvent::CursorMoved { position, .. } => {
                s.pointer = *position;
                if s.steers && s.input.is_pointer_in_window() {
                    // Raw movement counts now. The place of the pointer means nothing, but
                    // buttons only arrive once there is one.
                    return;
                }
            }
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let rate = s.window.current_monitor().and_then(|m| m.refresh_rate_millihertz());
                self.clock.set_rate(rate);
                if matches!(event, WindowEvent::Moved(_)) {
                    return; // The content stays as it is.
                }
            }
            WindowEvent::CursorEntered { device_id } => {
                // Back at the pixel where it left, nothing else would say so, and clicks and
                // the wheel would do nothing until the mouse moves.
                let back = WindowEvent::CursorMoved { device_id: *device_id, position: s.pointer };
                let _ = s.input.on_window_event(&s.window, &back);
            }
            WindowEvent::MouseInput { state, .. } => {
                if state.is_pressed() && !s.steers {
                    // This may begin a turn, and what the mouse does from here on is part of it.
                    s.pressed = Some(s.pointer);
                    s.mouse.listen(true);
                }
            }
            WindowEvent::Touch(touch) => s.finger.follow(touch),
            WindowEvent::Focused(true) => {
                theme::scroll_like_the_system(&self.egui);
                super::assist::activated(&mut self.editor);
            }
            _ => {}
        }
        let now = Instant::now();
        let repaint = s.input.on_window_event(&s.window, &event).repaint;
        s.times.resize(s.input.egui_input().events.len(), now);
        if repaint {
            self.want_frame();
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(self.wake_at.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.log.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pen_turns_by_its_place() {
        let mut finger = Finger::default();
        let mut touch = |phase, id, x, y| {
            let (device_id, location) = (winit::event::DeviceId::dummy(), PhysicalPosition::new(x, y));
            finger.follow(&Touch { device_id, phase, location, force: None, id });
            finger.moved
        };
        assert_eq!(touch(TouchPhase::Moved, 1, 50.0, 50.0), glam::DVec2::ZERO, "it only hovers");
        touch(TouchPhase::Started, 1, 100.0, 100.0);
        touch(TouchPhase::Started, 2, 900.0, 0.0);
        touch(TouchPhase::Moved, 2, 0.0, 0.0);
        assert_eq!(touch(TouchPhase::Moved, 1, 110.5, 98.0), glam::DVec2::new(10.5, -2.0));
        touch(TouchPhase::Ended, 1, 110.5, 98.0);
        touch(TouchPhase::Started, 3, 0.0, 0.0);
        assert_eq!(
            touch(TouchPhase::Moved, 3, 1.0, 1.0),
            glam::DVec2::new(11.5, -1.0),
            "no jump between two"
        );
    }
}
