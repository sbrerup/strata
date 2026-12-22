//! The tool in the builder's hand: input goes in, edits and previews come out.
//!
//! For every frame, pass each `Event` in order, call `advance` for the time that went by
//! and `refresh` once before drawing. The result depends on the events and the time
//! between them, never on where the frames fall.

use crate::aim::{Aim, Cause, Known, Same, Stage};
use crate::brush::Brush;
use crate::camera::{Camera, Fly, Held, LONGEST_STEP, Mode, SPEED, TAP};
use crate::input::{Button, Event, Key, Mods, Tool};
use crate::mirror::Mirror;
use crate::pick::{Boxes, Hit, Sheet};
use crate::plane::Planes;
use crate::show::{Feedback, Ghost, GhostCause, Rise};
use crate::sketch::{Sketch, fills};
use crate::stamp::{Ink, Writer};
use crate::stroke::{Hold, Stroke, Track};
use glam::{DVec2, DVec3};
use std::sync::Arc;
use strata_core::connect::reconcile_edit_connections;
use strata_core::objects::delivery_bounds;
use strata_core::pattern::{Shape, Stamp, flood, line, shape};
use strata_core::survey::{Survey, site_block};
use strata_core::{Area, Clip, Id, Pos, Result, World, block};
use strata_details::furniture::{Spot, drag_along_floor, moved, spot};
use strata_details::inspect::{OBJECT_MOVE, replace_object};

/// Lock and hide the pointer while the view turns, so it never runs into the edge of
/// the screen. The old version for Linux kept it visible.
pub const LOCK_WHILE_TURNING: bool = true;
/// How far the pointer may slip, in logical pixels, for a press to stay a click.
const CLICK: f64 = 10.0;
/// A view that opens far away starts this close to the first surface.
const APPROACH: f64 = 20.0;
/// While the camera moves, a stroke follows it at these times, whatever the frame rate.
const FOLLOW: u64 = 4_000_000;

/// How blocks are placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The block in hand.
    pub selected: Id,
    pub brush: Brush,
    /// How far a flat box, cylinder or sphere is drawn out from the plane, 1 to 8192.
    pub height: i32,
    /// Shapes are one block thick.
    pub hollow: bool,
    /// Single blocks turn to the clicked face.
    pub auto_orient: bool,
    /// Fences, panes and walls join.
    pub connect: bool,
    /// Doors and beds come with their other half.
    pub pair: bool,
    /// Painted blocks keep their direction and other shared properties.
    pub preserve_paint: bool,
    /// Pasted empty cells remove what is there.
    pub include_air: bool,
    pub include_parts: bool,
    pub mirror: Mirror,
    /// Show the surveyed site.
    pub show_site: bool,
    pub reduce_motion: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            selected: block("grass_block"),
            brush: Brush::default(),
            height: 1,
            hollow: false,
            auto_orient: true,
            connect: true,
            pair: true,
            preserve_paint: true,
            include_air: false,
            include_parts: true,
            mirror: Mirror::default(),
            show_site: true,
            reduce_motion: false,
        }
    }
}

/// What the rest of the program should do after an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A short note over the view.
    Toast(String),
    /// A command failed. Shown until it is dismissed.
    Warning(String),
    Sound {
        block: Id,
        remove: bool,
    },
    /// Open the details of an object, or of a cell.
    Inspect {
        object: Option<usize>,
        cell: Pos,
    },
}
/// What to do with an edit that is complete but not kept yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    Discard,
    /// A question is on screen. `ToolState::settle` follows once it is answered.
    Wait,
}
/// What an event may touch.
pub struct Context<'a> {
    pub world: &'a mut World,
    pub boxes: Boxes<'a>,
    /// Looks at every finished edit before it becomes an undo step: details that would be
    /// lost, the site, and hidden layers.
    pub review: &'a mut dyn FnMut(&mut World) -> Verdict,
}

/// The first corner of a selection, line or shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub cell: Pos,
    pub erase: bool,
}
/// An object that follows the pointer.
#[derive(Clone, Debug)]
pub struct Move {
    pub object: usize,
    press: DVec2,
    vertical: bool,
    pub by: Pos,
    /// Where it would end up, and what is wrong with that.
    pub spot: Option<Spot>,
}
impl Move {
    pub fn problem(&self) -> Option<&str> {
        self.spot.as_ref()?.problem.as_deref()
    }
}
#[derive(Clone, Debug, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Pan {
        button: Button,
        last: DVec2,
    },
    Turn {
        button: Button,
        /// Around the eye instead of the target.
        look: bool,
    },
    Stroke(Stroke),
    Move(Move),
}

/// What follows once an edit is kept.
#[derive(Clone, Debug, Default)]
pub(crate) struct Done {
    /// The box to flash, and the blocks of a single stamp.
    pub area: Option<Area>,
    pub stamp: Vec<(Pos, Id)>,
    pub erase: bool,
    pub sound: Option<Id>,
    pub toast: Option<String>,
    pub clipboard: Option<Clip>,
}

/// Motion since the last change of speed or direction. Working from its start gives the
/// same position for any number of frames in between.
#[derive(Clone, Copy, Debug)]
struct Leg {
    from: Camera,
    since: u64,
    shown: Camera,
}

pub struct ToolState {
    pub camera: Camera,
    pub planes: Planes,
    pub settings: Settings,
    pub clipboard: Arc<Clip>,
    /// Nine blocks, and the slot that is in use.
    pub hotbar: [Id; 9],
    pub slot: usize,
    /// For the caller to take after every event.
    pub actions: Vec<Action>,
    pub(crate) tool: Tool,
    pub(crate) anchor: Option<Anchor>,
    pub(crate) gesture: Gesture,
    pub(crate) mods: Mods,
    /// Q in free cam.
    pub(crate) alternate: bool,
    /// Space in the other modes.
    pub(crate) pan_key: bool,
    pub(crate) pointer: Option<DVec2>,
    /// Nanoseconds since the start.
    pub(crate) now: u64,
    held: Held,
    /// When each flight key went down.
    pressed: [u64; 14],
    /// Keys that do nothing until they are pressed again.
    ignored: Vec<Key>,
    leg: Leg,
    /// The camera as the stroke last saw it.
    followed: Camera,
    /// Parts of a step of Ctrl and the wheel.
    speed_steps: f64,
    pub(crate) known: Known,
    pub(crate) aim: Aim,
    pub(crate) cause: Option<Cause>,
    pub(crate) ghost: Option<Ghost>,
    pub(crate) ghost_cause: Option<GhostCause>,
    pub(crate) ghost_version: u64,
    pub(crate) sketch: Sketch,
    /// Cells that a paste would replace or may not touch, up to 64.
    pub(crate) conflicts: Vec<Pos>,
    pub(crate) conflict_cause: Option<(Same<Clip>, Pos, Stage)>,
    pub(crate) feedback: Feedback,
    pub(crate) rise: Rise,
    pending: Option<Done>,
}
impl Default for ToolState {
    fn default() -> Self {
        const BLOCKS: [&str; 9] = [
            "grass_block",
            "stone_bricks",
            "spruce_planks",
            "oak_log",
            "oak_leaves[persistent=true]",
            "glass",
            "bricks",
            "oxidized_copper",
            "lantern",
        ];
        let camera = Camera::default();
        Self {
            camera,
            planes: Planes::default(),
            settings: Settings::default(),
            clipboard: Arc::default(),
            hotbar: BLOCKS.map(block),
            slot: 0,
            actions: Vec::new(),
            tool: Tool::Build,
            anchor: None,
            gesture: Gesture::Idle,
            mods: Mods::default(),
            alternate: false,
            pan_key: false,
            pointer: None,
            now: 0,
            held: Held::default(),
            pressed: [0; 14],
            ignored: Vec::new(),
            leg: Leg { from: camera, since: 0, shown: camera },
            followed: camera,
            speed_steps: 0.0,
            known: Known::default(),
            aim: Aim::default(),
            cause: None,
            ghost: None,
            ghost_cause: None,
            ghost_version: 0,
            sketch: Sketch::default(),
            conflicts: Vec::new(),
            conflict_cause: None,
            feedback: Feedback::default(),
            rise: Rise::default(),
            pending: None,
        }
    }
}

fn nanoseconds(seconds: f64) -> u64 {
    (seconds.clamp(0.0, LONGEST_STEP) * 1e9).round() as u64
}
/// In points. A hand cannot follow a row that looks narrower.
const NARROW_ROW: f64 = 12.0;
/// In points. After a click, a slip of the hand up to this long does not count as moving on.
const REST: f64 = 3.0;
const FLIGHT_KEYS: [(Key, Fly); 14] = [
    (Key::Letter('W'), Fly::W),
    (Key::Letter('A'), Fly::A),
    (Key::Letter('S'), Fly::S),
    (Key::Letter('D'), Fly::D),
    (Key::Letter('Q'), Fly::Q),
    (Key::Letter('E'), Fly::E),
    (Key::Left, Fly::Left),
    (Key::Right, Fly::Right),
    (Key::Up, Fly::Up),
    (Key::Down, Fly::Down),
    (Key::PageUp, Fly::PageUp),
    (Key::PageDown, Fly::PageDown),
    (Key::Space, Fly::Space),
    (Key::Shift, Fly::Shift),
];
fn fly_key(key: Key) -> Option<Fly> {
    FLIGHT_KEYS.into_iter().find(|(k, _)| *k == key).map(|(_, fly)| fly)
}

/// Reading the state.
impl ToolState {
    pub fn tool(&self) -> Tool {
        self.tool
    }
    pub fn anchor(&self) -> Option<Anchor> {
        self.anchor
    }
    pub fn gesture(&self) -> &Gesture {
        &self.gesture
    }
    /// The target of the tool, as of the last `refresh`.
    pub fn aim(&self) -> &Aim {
        &self.aim
    }
    /// In physical pixels, while it is over the view.
    pub fn pointer(&self) -> Option<DVec2> {
        self.pointer
    }
    /// The survey of the project, also while it is hidden.
    pub fn survey(&self) -> Option<&Arc<Survey>> {
        self.known.survey.as_ref()
    }
    /// What is seen in a cell: a block of the build, or of the site where that is shown.
    pub fn block_at(&self, w: &World, p: Pos) -> Id {
        site_block(w, self.land().site(), p)
    }
    /// A stroke is being drawn or an object moved. Window shortcuts wait until it is done.
    pub fn busy(&self) -> bool {
        matches!(self.gesture, Gesture::Stroke(_) | Gesture::Move(_))
    }
    /// The view turns or slides with the mouse.
    pub fn steering(&self) -> bool {
        matches!(self.gesture, Gesture::Turn { .. } | Gesture::Pan { .. })
    }
    /// A key moves the camera, not only Shift.
    pub fn flying(&self) -> bool {
        FLIGHT_KEYS.iter().any(|(_, fly)| *fly != Fly::Shift && self.held.has(*fly))
    }
    /// Lock and hide the pointer, and read raw movement. It reappears where it was.
    pub fn locks_pointer(&self) -> bool {
        LOCK_WHILE_TURNING && matches!(self.gesture, Gesture::Turn { .. })
    }
    /// An edit waits for `settle`.
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    /// The next frame will differ from this one without any input.
    pub fn moving(&self) -> bool {
        let glides = !self.held.is_empty() || self.camera.easing();
        glides || self.stroke_lags() || self.feedback.running(self.now) || self.rise.running(self.now)
    }
}

/// Time and the pointer.
impl ToolState {
    /// Let `seconds` pass. Flight, the wheel and flashes move on, and a stroke follows
    /// the moving camera.
    pub fn advance(&mut self, cx: &mut Context, seconds: f64) {
        let end = self.now + nanoseconds(seconds);
        if self.stroke_lags() {
            let mut next = (self.now / FOLLOW + 1) * FOLLOW;
            while next <= end {
                self.move_to(next);
                self.stroke_on(cx);
                next += FOLLOW;
            }
        }
        self.move_to(end);
        self.camera.smooth = !self.settings.reduce_motion;
    }
    /// The camera moves, or did since the stroke last followed it.
    fn stroke_lags(&self) -> bool {
        let moves = !self.held.is_empty() || self.camera.easing() || self.camera != self.followed;
        matches!(self.gesture, Gesture::Stroke(_)) && moves
    }
    fn move_to(&mut self, now: u64) {
        if self.camera != self.leg.shown {
            self.new_leg();
        }
        self.now = now;
        let time = (now - self.leg.since) as f64 * 1e-9;
        self.camera = self.leg.from;
        self.camera.fly_for(self.held, self.mods.ctrl, time);
        self.camera.ease(time);
        self.leg.shown = self.camera;
    }
    fn new_leg(&mut self) {
        self.leg = Leg { from: self.camera, since: self.now, shown: self.camera };
    }

    /// Take one event. False when it is not for the view, such as another shortcut.
    pub fn event(&mut self, cx: &mut Context, mods: Mods, event: Event) -> bool {
        if self.waiting() {
            // Once it is answered, the pointer and the modifiers must be where they are.
            self.mods = mods;
            match event {
                Event::Move(at) | Event::Release(_, at) => self.pointer = Some(at),
                Event::Leave => self.pointer = None,
                _ => {}
            }
            return true;
        }
        if !self.busy() {
            self.known.update(cx.world);
        }
        if mods.ctrl != self.mods.ctrl {
            self.new_leg();
        }
        self.mods = mods;
        if mods.any() {
            self.feedback.resting = None;
        }
        let taken = self.take(cx, event);
        // The camera may have moved on since the last look at the pointer.
        self.stroke_on(cx);
        taken
    }
    fn take(&mut self, cx: &mut Context, event: Event) -> bool {
        match event {
            Event::Move(at) => self.move_pointer(cx, at),
            Event::Motion(counts) => {
                if let Gesture::Turn { look, .. } = self.gesture {
                    self.camera.turn_mouse(counts, look);
                }
            }
            Event::Press(button, at) => self.press(cx, button, at),
            Event::Release(button, at) => self.release(cx, button, at),
            Event::Wheel(steps) => self.wheel(cx, steps),
            Event::KeyDown { key, repeat } => return self.key_down(cx, key, repeat),
            Event::KeyUp(key) => self.key_up(key),
            Event::Mods => {}
            Event::Leave => {
                if !matches!(self.gesture, Gesture::Turn { .. }) {
                    self.pointer = None;
                    self.feedback.resting = None;
                }
                if let Gesture::Stroke(stroke) = &mut self.gesture {
                    stroke.gap = true;
                }
            }
            Event::FocusLost => {
                if matches!(self.gesture, Gesture::Move(_)) {
                    self.cancel(cx.world);
                }
                self.stop_navigation(true);
                self.finish_stroke(cx);
            }
        }
        true
    }
    /// Bring the target and the preview up to date. Costs nothing while nothing changed.
    pub fn refresh(&mut self, w: &World, boxes: Boxes) {
        match &self.gesture {
            Gesture::Pan { .. } | Gesture::Turn { .. } => return,
            Gesture::Stroke(stroke) => {
                // The mode is fixed at the press. Only the cell moves on.
                (self.aim.focus, self.aim.issue) = (stroke.at, stroke.issue);
                (self.cause, self.ghost, self.ghost_cause) = (None, None, None);
                return;
            }
            Gesture::Idle | Gesture::Move(_) => {}
        }
        let cause = Some(self.cause(w));
        if self.cause == cause {
            return;
        }
        if let Some((at, spot)) = self.feedback.resting {
            let seen = self.camera.view(&self.planes).project(spot);
            let other = |c: &Cause| c.planes != self.planes || c.settings != self.settings;
            if seen.is_none_or(|p| self.logical_steps(p, at) > REST) || self.cause.as_ref().is_some_and(other)
            {
                self.feedback.resting = None;
            }
        }
        self.known.update(w);
        self.aim = self.aim_now(w, boxes, None);
        self.cause = cause;
        self.follow_height();
        self.update_ghost(w);
    }

    fn move_pointer(&mut self, cx: &mut Context, at: DVec2) {
        match &mut self.gesture {
            Gesture::Turn { .. } => {
                if !LOCK_WHILE_TURNING {
                    self.pointer = Some(at);
                }
            }
            Gesture::Pan { last, .. } => {
                self.camera.pan(at - *last);
                *last = at;
                self.pointer = Some(at);
            }
            Gesture::Move(_) => {
                self.pointer = Some(at);
                self.drag_object(cx.world);
            }
            Gesture::Stroke(_) => self.pointer = Some(at),
            Gesture::Idle => {
                self.pointer = Some(at);
                if self.feedback.resting.is_some_and(|(p, _)| self.logical_steps(p, at) > REST) {
                    self.feedback.resting = None;
                }
            }
        }
    }
    /// Distance along both axes, in logical pixels.
    fn logical_steps(&self, a: DVec2, b: DVec2) -> f64 {
        (a - b).abs().element_sum() / self.camera.scale.max(0.1)
    }

    fn press(&mut self, cx: &mut Context, button: Button, at: DVec2) {
        if !matches!(self.gesture, Gesture::Idle) {
            return;
        }
        self.pointer = Some(at);
        let (free, build) = (self.camera.free(), self.tool == Tool::Build);
        if button == Button::Left
            && let Some(axis) = self.gizmo_at(at)
        {
            return self.set_plane(cx, axis, true);
        }
        let mods = self.mods;
        let pans = match button {
            Button::Middle => !build || mods.ctrl,
            Button::Right => !build && !free && mods.shift,
            Button::Left => false,
        };
        if self.pan_key || pans {
            self.gesture = Gesture::Pan { button, last: at };
            return;
        }
        let turns = match button {
            Button::Middle => true,
            Button::Right => !build || mods.alt,
            Button::Left => false,
        };
        if turns || self.tool == Tool::Hand {
            // Only the left button swings around the target in free cam, with the Hand tool.
            self.gesture = Gesture::Turn { button, look: free && button != Button::Left };
            return;
        }
        if button == Button::Left || (build && button == Button::Right) {
            let aim = self.aim_now(cx.world, cx.boxes, Some(button));
            if let Err(e) = self.act(cx, button, at, aim) {
                self.cancel(cx.world);
                cx.world.cancel();
                self.toast(e.0);
            }
        }
    }
    fn act(&mut self, cx: &mut Context, button: Button, at: DVec2, aim: Aim) -> Result {
        if self.tool == Tool::Detail && !aim.sampling {
            if let Some(object) = aim.object {
                let vertical = self.alternates();
                self.gesture = Gesture::Move(Move { object, press: at, vertical, by: Pos::ZERO, spot: None });
                self.drag_object(cx.world);
            } else if let Some(hit) = aim.hit {
                self.actions.push(Action::Inspect { object: None, cell: hit.cell });
            }
            return Ok(());
        }
        // A ray that passes a partial block still meets its cell on the grid. Only Ctrl
        // breaks a block that the pointer missed.
        let missed = self.tool == Tool::Build && self.single() && aim.erasing && !aim.through;
        if missed && !aim.on_block() {
            return Ok(());
        }
        let Some(hit) = aim.hit else {
            self.toast("No surface here. Align a workplane with F2, F3 or F4.");
            return Ok(());
        };
        if let Some(issue) = aim.issue {
            self.toast(issue);
            return Ok(());
        }
        if aim.sampling {
            if hit.on_block() {
                let id = self.block_at(cx.world, hit.cell);
                self.equip(id.resolved());
                if self.tool == Tool::Pick {
                    self.set_tool(cx.world, Tool::Build);
                }
                self.toast(format!("Sampled   ·   {}", id.title()));
            } else {
                self.toast("Aim at a block to sample it");
            }
            return Ok(());
        }
        match self.tool {
            Tool::Fill => self.fill(cx, &aim, hit),
            Tool::Paste => self.paste(cx, &aim),
            _ if self.tool.takes_two() => {
                if self.anchor.is_some() {
                    self.finish_shape(cx, &aim)
                } else {
                    self.anchor = Some(Anchor { cell: aim.focus, erase: aim.erasing });
                    Ok(())
                }
            }
            _ if self.tool.is_brush() => self.begin_stroke(cx, button, aim, hit),
            _ => Ok(()),
        }
    }
    fn release(&mut self, cx: &mut Context, button: Button, at: DVec2) {
        match &self.gesture {
            Gesture::Stroke(stroke) if stroke.button == button => {
                // Some systems merge every move between a press and a quick release.
                self.pointer = Some(at);
                self.stroke_on(cx);
                self.finish_stroke(cx);
            }
            Gesture::Move(_) if button == Button::Left => {
                self.pointer = Some(at);
                self.drop_object(cx, at);
            }
            Gesture::Pan { button: own, .. } if *own == button => {
                self.move_pointer(cx, at);
                self.stop_navigation(!self.camera.free());
            }
            Gesture::Turn { button: own, .. } if *own == button => {
                if !LOCK_WHILE_TURNING {
                    self.pointer = Some(at);
                }
                self.stop_navigation(!self.camera.free());
            }
            _ => {}
        }
    }
    fn wheel(&mut self, cx: &mut Context, steps: f64) {
        if steps == 0.0 || !steps.is_finite() {
            return;
        }
        self.camera.smooth = !self.settings.reduce_motion;
        if self.camera.free() {
            if !self.mods.ctrl {
                self.camera.dolly(steps);
                return;
            }
            self.speed_steps += steps;
            let whole = self.speed_steps.trunc();
            self.speed_steps -= whole;
            self.camera.speed = (self.camera.speed + whole as i32).clamp(*SPEED.start(), *SPEED.end());
            return;
        }
        let at = self.pointer.unwrap_or(self.camera.size * 0.5 - 0.5);
        // Measured where the view will come to rest, so quick notches add up exactly.
        let view = self.camera.settled(&self.planes);
        let surface = match &self.gesture {
            Gesture::Stroke(stroke) => {
                let ray = view.ray(at);
                stroke.track.sheet.trace(&ray, view.reach(&ray), stroke.ink.ceiling)
            }
            _ if view.flat => None,
            _ => self.trace(cx.world, cx.boxes, &view, at, false),
        };
        self.camera.zoom(steps, at, surface.map(|hit| view.depth(hit.point)));
    }
}

/// Keys.
impl ToolState {
    /// Whether a key steers the camera right now.
    fn flies(&self, key: Fly) -> bool {
        let (free, turning) = (self.camera.free(), matches!(self.gesture, Gesture::Turn { .. }));
        match key {
            Fly::Shift | Fly::Space => free && !self.mods.ctrl && !self.mods.logo,
            // Outside a turn, E takes the Erase tool.
            Fly::Q | Fly::E => turning,
            Fly::W | Fly::A | Fly::S | Fly::D => free || turning,
            _ => free && !self.mods.alt,
        }
    }
    fn steer(&mut self, key: Key, repeat: bool) -> bool {
        let free = self.camera.free();
        if key == Key::Space && !free {
            self.pan_key = true;
            return true;
        }
        let turning = matches!(self.gesture, Gesture::Turn { .. });
        if key == Key::Letter('Q') && free && !turning {
            self.alternate |= !repeat;
            return true;
        }
        let Some(fly) = fly_key(key).filter(|k| self.flies(*k)) else { return false };
        if !repeat && !self.held.has(fly) {
            self.new_leg();
            self.held.insert(fly);
            self.pressed[fly as usize] = self.now;
        }
        true
    }
    fn key_up(&mut self, key: Key) {
        self.ignored.retain(|k| *k != key);
        match key {
            Key::Space => self.pan_key = false,
            Key::Letter('Q') => self.alternate = false,
            _ => {}
        }
        let Some(fly) = fly_key(key).filter(|k| self.held.has(*k)) else { return };
        // A tap between two frames still moves, by as much as a short press.
        let rest = TAP - (self.now - self.pressed[fly as usize]) as f64 * 1e-9;
        self.camera.fly_for(Held::only(fly), self.mods.ctrl, rest);
        self.new_leg();
        self.held.remove(fly);
    }
    fn key_down(&mut self, cx: &mut Context, key: Key, repeat: bool) -> bool {
        let flying = fly_key(key).is_some_and(|k| self.held.has(k));
        if repeat && (flying || self.ignored.contains(&key)) {
            return true;
        }
        self.ignored.retain(|k| *k != key);
        let ctrl = self.mods.ctrl;
        let shortcut = matches!(key, Key::Letter('D' | 'G' | 'K'..='S'));
        if self.busy() {
            // Keep a stroke whole. Only saving may end it early, by keeping it.
            if ctrl && key == Key::Letter('S') {
                return false;
            }
            if key == Key::Escape || (ctrl && key == Key::Letter('Z')) {
                let stroke = matches!(self.gesture, Gesture::Stroke(_));
                self.cancel(cx.world);
                self.ignored.push(key);
                if stroke {
                    self.toast("Stroke canceled");
                }
                return true;
            }
            self.steer(key, repeat);
            return true;
        }
        if let Key::F(n) = key {
            match n {
                2 => self.set_plane(cx, 1, true),
                3 => self.set_plane(cx, 2, true),
                4 => self.set_plane(cx, 0, true),
                5 if !repeat => {
                    let mode = if self.camera.free() { Mode::Perspective } else { Mode::Free };
                    self.set_mode(cx, mode);
                }
                5 => {}
                _ => return false,
            }
            return true;
        }
        if ctrl && shortcut {
            return false; // Save, search and the like belong to the window.
        }
        if self.steering() && !(key == Key::Escape && self.camera.free()) {
            // No other command may start under a hidden pointer.
            self.steer(key, repeat);
            return true;
        }
        if ctrl {
            match key {
                Key::Letter('A') => self.select_all(cx.world),
                Key::Letter('C') => self.copy(cx.world),
                Key::Letter('X') => self.cut(cx),
                Key::Letter('V') => self.choose_tool(cx.world, Tool::Paste),
                Key::Letter('Z') => self.undo(cx.world, self.mods.shift),
                Key::Letter('Y') => self.undo(cx.world, true),
                _ => return self.steer(key, repeat),
            }
            return true;
        }
        if self.steer(key, repeat) {
            return true;
        }
        let depth = self.planes.depth();
        match key {
            Key::Digit(n @ 1..=9) => self.choose_slot(cx.world, usize::from(n) - 1),
            Key::Letter(letter) => match (Tool::from_letter(letter), letter) {
                (Some(tool), _) => self.choose_tool(cx.world, tool),
                (_, 'F') => self.fit(cx.world, false),
                (_, 'R' | 'X' | 'Z') => {
                    use strata_core::Transform::{MirrorX, MirrorZ, Rotate};
                    let turn = [('R', Rotate), ('X', MirrorX), ('Z', MirrorZ)];
                    for (_, t) in turn.into_iter().filter(|(l, _)| *l == letter) {
                        self.transform(cx, t);
                    }
                }
                (_, 'Y') => self.planes.cut = !self.planes.cut,
                (_, 'G') => self.fill_selection(cx, false),
                _ => return false,
            },
            Key::Escape if !repeat => self.escape(cx.world),
            Key::Escape => {}
            Key::Home => self.fit(cx.world, true),
            Key::Delete => self.delete(cx),
            Key::BracketLeft => self.planes.set_depth(depth - 1),
            Key::BracketRight => self.planes.set_depth(depth + 1),
            Key::Left => self.move_selection(cx, -Pos::X),
            Key::Right => self.move_selection(cx, Pos::X),
            Key::Up => self.move_selection(cx, -Pos::Z),
            Key::Down => self.move_selection(cx, Pos::Z),
            Key::PageUp => self.move_selection(cx, Pos::Y),
            Key::PageDown => self.move_selection(cx, -Pos::Y),
            _ => return false,
        }
        true
    }
    /// Step back once: an anchor, the Paste tool, then the selection. The camera stays.
    fn escape(&mut self, w: &mut World) {
        if self.anchor.is_some() {
            self.cancel(w);
        } else if self.tool == Tool::Paste {
            self.choose_tool(w, Tool::Build);
        } else {
            w.selection = None;
        }
    }
}

/// Tools, planes and the camera.
impl ToolState {
    /// Nothing else may touch the edit that a question is about.
    pub(crate) fn asks(&mut self) -> bool {
        if self.waiting() {
            self.toast("Answer the open question first");
        }
        self.waiting()
    }
    pub(crate) fn toast(&mut self, text: impl Into<String>) {
        self.actions.push(Action::Toast(text.into()));
    }
    /// Take a tool. Pasting needs something to paste.
    pub fn choose_tool(&mut self, w: &mut World, tool: Tool) {
        if self.asks() {
            return;
        }
        if tool == Tool::Paste && self.clipboard.is_empty() {
            return self.toast("Copy a selection first");
        }
        self.set_tool(w, tool);
    }
    pub(crate) fn set_tool(&mut self, w: &mut World, tool: Tool) {
        self.cancel(w);
        self.tool = tool;
    }
    /// Take a slot of the hotbar. Tools that place nothing give way to Build.
    pub fn choose_slot(&mut self, w: &mut World, slot: usize) {
        let Some(id) = self.hotbar.get(slot).copied() else { return };
        self.slot = slot;
        self.equip(id);
        if matches!(self.tool, Tool::Erase | Tool::Hand | Tool::Pick) {
            self.set_tool(w, Tool::Build);
        }
    }
    /// Put a block into the current slot and take it.
    pub fn equip(&mut self, id: Id) {
        if id.is_air() {
            return;
        }
        self.settings.selected = id;
        if let Some(slot) = self.hotbar.get_mut(self.slot) {
            *slot = id;
        }
        self.feedback.resting = None;
    }
    /// Drop whatever is going on: a stroke, an anchor, an object on the move, a flash.
    pub fn cancel(&mut self, w: &mut World) {
        self.feedback = Feedback::default();
        if let Gesture::Stroke(_) = self.gesture {
            w.cancel();
        }
        if self.busy() {
            self.gesture = Gesture::Idle;
        }
        self.anchor = None;
        self.cause = None;
    }
    fn stop_navigation(&mut self, stop_flight: bool) {
        let turned = matches!(self.gesture, Gesture::Turn { .. });
        if self.steering() {
            self.gesture = Gesture::Idle;
        }
        self.cause = None;
        for (key, fly) in FLIGHT_KEYS {
            // Q and E only fly while the view turns. A key that is still down must not
            // start moving the selection or take another tool.
            let ends = stop_flight || (turned && matches!(fly, Fly::Q | Fly::E));
            if ends && self.held.has(fly) {
                self.new_leg();
                self.held.remove(fly);
                self.ignored.push(key);
            }
        }
        if stop_flight {
            (self.alternate, self.pan_key, self.speed_steps) = (false, false, 0.0);
        }
    }
    /// Stop steering and flying, such as when Play begins or a dialog opens.
    pub fn stop(&mut self) {
        self.stop_navigation(true);
    }
    /// Change the work plane, and look straight at it with `align`.
    pub fn set_plane(&mut self, cx: &mut Context, axis: usize, align: bool) {
        if axis != self.planes.axis {
            self.cancel(cx.world);
        }
        self.planes.axis = axis.min(2);
        if align {
            self.set_mode(cx, Mode::Orthographic);
            let (yaw, pitch) = Planes::facing(axis);
            self.camera.face(yaw, pitch);
        }
    }
    pub fn set_mode(&mut self, cx: &mut Context, mode: Mode) {
        if mode == self.camera.mode {
            return;
        }
        if self.camera.free() || mode == Mode::Free {
            self.finish_stroke(cx);
            if matches!(self.gesture, Gesture::Move(_)) {
                self.cancel(cx.world);
            }
            self.stop_navigation(true);
        }
        self.camera.settle();
        self.camera.mode = mode;
    }
    /// The view from above a corner, with equal lengths along every axis.
    pub fn set_isometric(&mut self, cx: &mut Context) {
        self.set_plane(cx, 1, false);
        self.set_mode(cx, Mode::Orthographic);
        self.camera.face(std::f64::consts::FRAC_PI_4, 0.61548);
    }
    /// Bounds of everything that is shown.
    pub fn shown_bounds(&self, w: &World) -> Area {
        let mut bounds = delivery_bounds(w);
        if let Some(site) = self.land().site() {
            bounds.include(site.terrain.bounds());
        }
        bounds
    }
    /// Frame the selection, or else the project.
    pub fn fit(&mut self, w: &World, reset: bool) {
        self.known.update(w);
        let area = w.selection.unwrap_or_else(|| self.shown_bounds(w));
        let only_blocks = w.selection.is_none()
            && self.known.survey.is_none()
            && w.intent.is_empty()
            && w.entities.is_empty()
            && w.count < 1_500_000;
        self.camera.fit(area, only_blocks.then_some(w), &self.planes, reset);
    }
    /// The first view of a project. Free cam starts near the first surface.
    pub fn first_view(&mut self, w: &World, boxes: Boxes) {
        self.fit(w, true);
        if !self.camera.free() || w.selection.is_some() {
            return;
        }
        let view = self.camera.view(&self.planes);
        let hit = self.trace(w, boxes, &view, view.size * 0.5 - 0.5, false);
        if let Some(hit) = hit.filter(Hit::on_block)
            && view.depth(hit.point) > APPROACH
        {
            (self.camera.target, self.camera.distance) = (hit.point, APPROACH);
        }
    }
    /// Start with another project. The camera mode, the settings of brushes, the hotbar
    /// and the clipboard stay.
    pub fn open(&mut self, w: &mut World, boxes: Boxes) {
        self.cancel(w);
        self.pending = None;
        self.stop_navigation(true);
        self.pointer = None;
        (self.known, self.planes, self.settings.mirror) = Default::default();
        self.settings.show_site = true;
        self.tool = Tool::Build;
        self.first_view(w, boxes);
    }
    /// Look at the project again after it changed outside an edit.
    pub fn touch(&mut self) {
        (self.known, self.cause, self.ghost_cause, self.conflict_cause) = Default::default();
    }
}

/// Edits.
impl ToolState {
    fn begin_stroke(&mut self, cx: &mut Context, button: Button, aim: Aim, hit: Hit) -> Result {
        let axis = if hit.normal.x != 0 { 0 } else { 2 - (hit.normal.y != 0) as usize };
        let sheet = Sheet { normal: hit.normal, height: hit.point[axis], layer: aim.focus[axis] };
        let old = site_block(cx.world, self.land().site(), aim.focus);
        let mut stroke = Stroke {
            button,
            ink: self.ink(&aim),
            brush: self.settings.brush,
            track: Track { sheet, contact: hit.point, hold: self.hold(cx.world, &aim, hit) },
            heading: aim.heading.map(|look| (look, self.settings.selected)),
            vacant: self.vacant(&aim, true),
            connect: self.settings.connect,
            start: aim.focus,
            at: aim.focus,
            gap: false,
            issue: None,
            skipped: None,
            last: Vec::new(),
            material: if aim.erasing { old } else { aim.id },
            sounded: None,
        };
        self.feedback = Feedback::default();
        cx.world.begin(match self.tool {
            _ if aim.erasing => "Erase",
            Tool::Paint => "Paint",
            _ => "Build",
        });
        self.aim = aim;
        let heard = stroke.begin(cx.world, self.land(), self.now);
        let erase = stroke.erases();
        // The error handler cancels a stroke that is already in hand.
        self.gesture = Gesture::Stroke(stroke);
        self.hear(heard?, erase);
        Ok(())
    }
    /// From the side of a block, tell the edge of a floor from the face of a wall.
    fn hold(&self, w: &World, aim: &Aim, hit: Hit) -> Hold {
        if !hit.on_block() || hit.normal.y != 0 {
            return Hold::Nothing;
        }
        // A hedge or a row of panes is a wall as well, while flowers on a floor are not.
        let kind = self.block_at(w, hit.cell).base();
        let solid = |p| {
            let id = self.block_at(w, p);
            !self.planes.hides(p) && (fills(id) || id.base() == kind)
        };
        let goes_on = |step: Pos| solid(hit.cell + step) && !solid(hit.cell + step + hit.normal);
        if goes_on(Pos::Y) || goes_on(-Pos::Y) {
            return Hold::Wall;
        }
        let way = if aim.focus == hit.cell { -hit.normal } else { hit.normal };
        // Erase and Paint act on the layer itself, so the pointer moves over its own faces.
        let own = hit.surface.filter(|_| aim.erasing || self.tool == Tool::Paint);
        let faces = own.map_or([hit.point.y; 2], |(lo, hi)| [hi.y, lo.y]);
        // How wide a row of the layer is on the screen, across its length.
        let view = self.camera.view(&self.planes);
        let along = hit.normal.as_dvec3().cross(DVec3::Y);
        let seen = |p: DVec3| view.project(hit.point + p);
        let width = seen(DVec3::ZERO).zip(seen(along)).zip(seen(way.as_dvec3())).map(|((o, a), b)| {
            let (a, b) = (a - o, b - o);
            a.perp_dot(b).abs() / a.length().max(1.0) / self.camera.scale.max(0.1)
        });
        if width.is_some_and(|w| w < NARROW_ROW) { Hold::Row } else { Hold::Level { way, faces } }
    }
    fn hear(&mut self, heard: Option<Id>, remove: bool) {
        if let Some(block) = heard.filter(|id| !id.is_air()) {
            self.actions.push(Action::Sound { block, remove });
        }
    }
    /// Draw to where the pointer is now.
    fn stroke_on(&mut self, cx: &mut Context) {
        if !matches!(self.gesture, Gesture::Stroke(_)) {
            return;
        }
        self.followed = self.camera;
        let view = self.camera.view(&self.planes);
        let at = self.pointer.filter(|p| self.inside(*p));
        let Gesture::Stroke(mut stroke) = std::mem::take(&mut self.gesture) else { return };
        if cx.world.active.is_none() {
            return; // Something else ended the edit.
        }
        let hit = at.and_then(|at| {
            let ray = view.ray(at);
            stroke.track.trace(&ray, view.reach(&ray), stroke.ink.ceiling, stroke.start, stroke.at)
        });
        let heard = match hit {
            None => {
                stroke.gap = true;
                Ok(None)
            }
            Some(hit) if hit.cell == stroke.at && !stroke.gap => Ok(None),
            Some(hit) => stroke.reach(cx.world, self.land(), hit.cell, self.now),
        };
        let erase = stroke.erases();
        self.gesture = Gesture::Stroke(stroke);
        match heard {
            Ok(heard) => self.hear(heard, erase),
            Err(e) => {
                self.cancel(cx.world);
                self.toast(e.0);
            }
        }
    }
    /// Keep the stroke that is being drawn, such as before saving.
    pub fn finish_stroke(&mut self, cx: &mut Context) {
        let Gesture::Stroke(_) = self.gesture else { return };
        let Gesture::Stroke(stroke) = std::mem::take(&mut self.gesture) else { return };
        self.cause = None;
        if !stroke.erases() {
            self.rise = Rise::on(stroke.at, stroke.track.sheet.normal);
        }
        let single = stroke.single();
        let landed = stroke.issue.is_none() && (!single || !stroke.last.is_empty());
        let done = Done {
            area: landed.then(|| Area::at(stroke.at).grown(stroke.brush.radius)),
            erase: stroke.erases(),
            sound: stroke.sounded.is_none().then_some(stroke.material),
            toast: stroke.skipped.map(|why| format!("Skipped cells   ·   {why}")),
            stamp: stroke.last,
            clipboard: None,
        };
        self.finish(cx, done);
    }
    fn fill(&mut self, cx: &mut Context, aim: &Aim, hit: Hit) -> Result {
        let id = if aim.erasing { Id::AIR } else { self.settings.selected };
        let w = &mut *cx.world;
        w.begin("Flood fill");
        let selection = w.selection;
        if self.planes.cut {
            let mut visible = selection.unwrap_or_else(|| w.bounds());
            visible.hi.y = visible.hi.y.min(self.planes.ceiling());
            w.selection = Some(visible);
        }
        let filled = flood(w, hit.cell, id);
        w.selection = selection;
        filled?;
        self.finish(cx, Done::default());
        Ok(())
    }
    fn paste(&mut self, cx: &mut Context, aim: &Aim) -> Result {
        let s = &self.settings;
        let how = Stamp { include_air: s.include_air, duplicate: true, include_parts: s.include_parts };
        let area = self.area(aim);
        cx.world.begin("Paste");
        self.clipboard.stamp(cx.world, aim.focus, how)?;
        cx.world.selection = Some(area);
        self.finish(cx, Done { area: Some(area), ..Done::default() });
        Ok(())
    }
    /// The cells between two corners, exactly as they are shown and placed.
    pub(crate) fn shape_cells(&self, aim: &Aim) -> Result<Box<dyn Iterator<Item = Pos>>> {
        let from = self.anchor.map_or(aim.focus, |a| a.cell);
        let kind = match self.tool {
            Tool::Line => return Ok(Box::new(line(from, aim.focus)?)),
            Tool::Cylinder => Shape::Cylinder,
            Tool::Sphere => Shape::Sphere,
            _ => Shape::Box,
        };
        Ok(Box::new(shape(self.area(aim), kind, self.settings.hollow, self.planes.axis)?))
    }
    fn finish_shape(&mut self, cx: &mut Context, aim: &Aim) -> Result {
        let area = self.area(aim);
        if self.tool == Tool::Select {
            cx.world.selection = Some(area);
        } else {
            let cells = self.shape_cells(aim)?;
            let ink: Ink = self.ink(aim);
            cx.world.begin(if self.tool == Tool::Line { "Line" } else { "Shape" });
            Writer::new(cx.world, self.land().site()).fill(&ink, cells)?;
            let sound = Some(self.settings.selected);
            let erase = aim.erasing;
            self.finish(cx, Done { area: Some(area), erase, sound, ..Done::default() });
        }
        self.anchor = None;
        Ok(())
    }
    /// Join fences, panes and walls next to the edit in progress. `finish` does it before
    /// the review. A review that changes the edit does it again.
    pub fn join(&self, w: &mut World) -> Result {
        if !self.settings.connect {
            return Ok(());
        }
        let site = self.land().site();
        reconcile_edit_connections(w, &|p| site.map_or(Id::AIR, |s| s.terrain.get(p)), self.planes.ceiling())
    }
    pub(crate) fn finish(&mut self, cx: &mut Context, done: Done) {
        if let Err(e) = self.join(cx.world) {
            cx.world.cancel();
            return self.toast(e.0);
        }
        match (cx.review)(cx.world) {
            Verdict::Keep => self.keep(cx.world, done),
            Verdict::Discard => cx.world.cancel(),
            Verdict::Wait => {
                self.stop_navigation(true);
                self.pending = Some(done);
            }
        }
    }
    /// Answer the question behind `Verdict::Wait`.
    pub fn settle(&mut self, w: &mut World, keep: bool) {
        match self.pending.take() {
            Some(done) if keep => self.keep(w, done),
            Some(_) => w.cancel(),
            None => {}
        }
    }
    fn keep(&mut self, w: &mut World, done: Done) {
        if !w.commit() {
            return;
        }
        if let Some(area) = done.area {
            let view = self.camera.view(&self.planes);
            let middle = (area.lo + area.hi + 1).as_dvec3() * 0.5;
            let resting = self.pointer.map(|at| {
                let ray = view.ray(at);
                (at, ray.at((middle - ray.origin).dot(ray.dir)))
            });
            self.feedback = Feedback::new(area, done.stamp, done.erase, resting, self.now, &self.settings);
        }
        self.hear(done.sound, done.erase);
        if let Some(clip) = done.clipboard {
            self.take_clipboard(clip);
        }
        if let Some(toast) = done.toast {
            self.toast(toast);
        }
    }

    fn clip(&self) -> Option<i32> {
        self.planes.cut.then_some(self.planes.origin.y)
    }
    fn drag_object(&mut self, w: &World) {
        let (view, clip) = (self.camera.view(&self.planes), self.clip());
        let (at, land) = (self.pointer, self.known.survey.clone());
        let Gesture::Move(m) = &mut self.gesture else { return };
        let Some((object, at)) = w.entities.get(m.object).zip(at) else { return };
        let Some(cell) = strata_core::objects::entity_cell(object) else { return };
        let pivot = cell.as_dvec3() + 0.5;
        let size = view.pixel(view.depth(pivot));
        let ray = |at| {
            let r = view.ray(at);
            (r.origin, r.dir)
        };
        m.by = if m.vertical {
            Pos::new(0, ((m.press.y - at.y) * size).round() as i32, 0)
        } else {
            drag_along_floor(pivot, ray(m.press), ray(at), view.right * (size * (at.x - m.press.x)))
        };
        m.spot = Some(match moved(object, m.by) {
            Ok(next) => spot(w, land.as_deref(), &next, Some(m.object), clip),
            Err(e) => Spot { footprint: Area::EMPTY, support: None, problem: Some(e.0) },
        });
    }
    fn drop_object(&mut self, cx: &mut Context, at: DVec2) {
        self.drag_object(cx.world);
        let Gesture::Move(m) = std::mem::take(&mut self.gesture) else { return };
        self.cause = None;
        let Some(object) = cx.world.entities.get(m.object) else { return };
        if self.logical_steps(m.press, at) < CLICK {
            let cell = m.spot.map_or(Pos::ZERO, |s| s.footprint.lo);
            self.actions.push(Action::Inspect { object: Some(m.object), cell });
        } else if let Some(problem) = m.problem() {
            self.toast(problem);
        } else if m.by != Pos::ZERO {
            let next = moved(object, m.by);
            cx.world.begin(OBJECT_MOVE);
            match next.and_then(|next| replace_object(cx.world, m.object, next)) {
                Ok(()) => self.finish(cx, Done::default()),
                Err(e) => {
                    cx.world.cancel();
                    self.toast(e.0);
                }
            }
        }
    }
}
