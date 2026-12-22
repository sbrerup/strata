//! Building in first person, on the open project and with its undo steps.
//!
//! The editor waits behind it untouched: Play has tools of its own, and leaving brings back
//! the ones that were there, with an unfinished line, the camera and all.

mod effects;
mod hud;
mod inventory;
mod motion;
mod target;

use super::editor::{Editor, Frame, WindowAction};
use super::viewport::{button, notches};
use super::{chrome, dialogs, float, guide, keys, sidebar, sound};
use effects::Effects;
use egui::{CursorIcon, Event, Key as K, Modifiers, Ui};
use glam::{DVec2, DVec3};
use motion::{Motion, Walker, nanoseconds};
use std::f64::consts::FRAC_PI_2;
use strata_core::collision::collision;
use strata_core::{Area, Id, Pos, World};
use strata_edit::camera::{Fly, View};
use strata_edit::pick::{Hit, Scene, Sheet, no_boxes};
use strata_edit::player::{Player, REACH};
use strata_edit::{Action, Button, Key, Mods, ToolState};
use strata_render::Loose;
pub use target::Target;
use target::{Around, Change, IN_THE_WAY};

/// A held button acts again after this many nanoseconds, and then in this rhythm.
const FIRST: u64 = 250_000_000;
const AGAIN: u64 = 180_000_000;
/// Two taps of Space within so many seconds switch between walking and flying.
const DOUBLE_TAP: f64 = 0.3;

pub struct Play {
    motion: Motion,
    target: Target,
    /// The target has to be looked for again.
    stale: bool,
    effects: Effects,
    paused: bool,
    /// A dialog was opened from here, so Play goes on by itself after it.
    resumes: bool,
    /// Back to the editor with the next frame, so that this one is still drawn whole.
    leaves: bool,
    /// The button that is held, and when it acts next.
    button: Option<(Button, u64)>,
    wheel: f64,
    /// When Space went down, in the time of egui.
    tapped: Option<f64>,
    start: Start,
    floor: i32,
    /// The project and the pictures of blocks as they were last seen.
    seen: (i64, u64),
    field_of_view: i32,
    loose: Vec<Loose>,
    /// The editor as it was.
    tools: ToolState,
    grid: bool,
}
#[derive(Clone, Copy, Debug)]
struct Start {
    eye: DVec3,
    yaw: f64,
    pitch: f64,
    walks: bool,
}

impl Play {
    pub fn view(&self, size: DVec2) -> View {
        let w = &self.motion.shown;
        View::first_person(w.eye(), w.yaw, w.pitch, self.field_of_view, size)
    }
    /// The hand, the preview and what is being broken.
    pub fn loose(&self) -> Vec<Loose> {
        self.loose.clone()
    }
    pub fn locks_pointer(&self) -> bool {
        !self.paused && !self.leaves
    }
    /// Something moves, so another frame must follow.
    pub fn moving(&self) -> bool {
        let runs = self.motion.moving() || self.button.is_some() || self.effects.moving(self.motion.now);
        self.stale || (runs && !self.paused)
    }

    pub fn player(&self) -> &Player {
        &self.motion.shown.player
    }
    pub fn target(&self) -> &Target {
        &self.target
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    /// How clearly the next block shows, 0 to 1.
    pub fn strength(&self) -> f64 {
        self.effects.strength(self.motion.now, self.motion.shown.forward())
    }
    /// Bits of a broken block in the air.
    pub fn chips(&self) -> usize {
        self.effects.chips()
    }
    /// The hand has not come back from its last swing.
    pub fn swings(&self) -> bool {
        self.effects.swing(self.motion.now) > 0.0
    }
    /// What was just placed, while it flashes.
    pub fn placed(&self) -> &[(Pos, Id)] {
        &self.effects.placed
    }
    /// The next block shows in the view.
    pub fn previews(&self) -> bool {
        self.shows_preview()
    }
    /// What the line over the hotbar says.
    pub fn hint(&self) -> String {
        hud::hint(self).0
    }
    fn breaks(&self) -> bool {
        self.button.is_some_and(|(b, _)| b == Button::Left) && self.target.block().is_some()
    }
    fn shows_preview(&self) -> bool {
        let left = self.button.is_some_and(|(b, _)| b == Button::Left);
        !self.paused && !left && !self.target.uses && !self.target.cells.is_empty()
    }
    fn pause(&mut self) {
        self.paused = true;
        (self.button, self.tapped, self.wheel) = (None, None, 0.0);
        self.motion.stop();
        self.effects.clear();
    }
}

fn scene<'a>(world: &'a World, tools: &'a ToolState) -> Scene<'a> {
    Scene { world, site: tools.survey().map(|s| &**s), boxes: &no_boxes }
}
/// Work with Play while the blocks around it can be seen.
fn with<R>(ed: &mut Editor, act: impl FnOnce(&mut Play, Around) -> R) -> Option<R> {
    let Editor { play: Some(play), world, tools, .. } = ed else { return None };
    let scene = scene(world, tools);
    let blocks = scene.reader();
    Some(act(play, Around { visible: &|p| blocks.get(p), survey: scene.site }))
}

/// The height of the ground outside the build.
pub fn ground(ed: &Editor) -> i32 {
    ed.play.as_ref().and_then(|p| p.player().floor).unwrap_or(0)
}
/// Start to play, or go back to the editor. The layout of the window changes with the next
/// frame, never in the middle of one.
pub fn toggle(ed: &mut Editor) {
    match &mut ed.play {
        Some(play) => play.leaves = true,
        None if ed.dialogs.any() || ed.choosing => return,
        None => {}
    }
    let leaves = ed.play.is_some();
    if !leaves {
        prepare_hotbar(ed);
    }
    ed.jobs.push(Box::new(move |ed| {
        if leaves {
            leave(ed)
        } else {
            enter(ed)
        }
        true
    }));
    (ed.workers.wake)();
}
/// The slots are larger when the view fills the window. Their pictures are made on other
/// threads until the next frame shows them.
fn prepare_hotbar(ed: &Editor) {
    let Some(view) = ed.viewport.rect else { return };
    let window = view.max.to_vec2() + egui::vec2(sidebar::WIDTH, chrome::STATUS + 1.0);
    let pixels = ((float::slot_size(window) - 17.0) * ed.view_size().1 as f32).round() as u32;
    for id in ed.tools.hotbar {
        let look = ed.assets.look();
        if look.made_icon(id, pixels).is_none() {
            drop(ed.task(move || {
                look.icon(id, pixels);
                Ok(())
            }));
        }
    }
}

fn enter(ed: &mut Editor) {
    if ed.play.is_some() || ed.dialogs.any() || ed.choosing {
        return;
    }
    // Keeps a stroke, drops furniture that is on the move, and stands still.
    ed.with(|tools, cx| tools.event(cx, Mods::default(), strata_edit::Event::FocusLost));
    if ed.tools.waiting() || ed.world.active.is_some() {
        return;
    }
    let (start, floor) = approach(ed);
    let old = &ed.tools;
    let mut tools = ToolState::default();
    (tools.camera, tools.hotbar, tools.slot) = (old.camera, old.hotbar, old.slot);
    tools.clipboard = old.clipboard.clone();
    tools.settings = strata_edit::Settings {
        selected: old.settings.selected,
        auto_orient: old.settings.auto_orient,
        connect: old.settings.connect,
        pair: old.settings.pair,
        reduce_motion: old.settings.reduce_motion,
        ..Default::default()
    };
    let field_of_view = old.camera.field_of_view;
    ed.play = Some(Play {
        motion: Motion::default(),
        target: Target::default(),
        stale: true,
        effects: Effects::default(),
        paused: false,
        resumes: false,
        leaves: false,
        button: None,
        wheel: 0.0,
        tapped: None,
        start,
        floor,
        seen: (ed.world.revision, ed.assets.generation()),
        field_of_view,
        loose: Vec::new(),
        tools: std::mem::replace(&mut ed.tools, tools),
        grid: ed.grid,
    });
    ed.note = None;
    ed.with(|tools, cx| tools.refresh(cx.world, cx.boxes));
    spawn(ed);
    sound::ready(ed);
}
/// Back to the editor, if playing.
pub fn leave(ed: &mut Editor) {
    if ed.play.is_none() {
        return;
    }
    if ed.tools.waiting() {
        ed.tools.settle(&mut ed.world, false);
        ed.after = None;
    }
    let Some(play) = ed.play.take() else { return };
    let played = std::mem::replace(&mut ed.tools, play.tools);
    let tools = &mut ed.tools;
    (tools.hotbar, tools.slot, tools.clipboard) = (played.hotbar, played.slot, played.clipboard);
    tools.settings.selected = played.settings.selected;
    tools.settings.reduce_motion = played.settings.reduce_motion;
    (tools.camera.sensitivity, tools.camera.speed) = (played.camera.sensitivity, played.camera.speed);
    tools.camera.field_of_view = played.camera.field_of_view;
    ed.grid = play.grid;
}

/// Where Play begins, and the height of its floor: where free cam is, if something is within
/// reach there, or else in front of what the pointer shows.
fn approach(ed: &Editor) -> (Start, i32) {
    let tools = &ed.tools;
    let (camera, planes) = (&tools.camera, &tools.planes);
    let view = camera.view(planes);
    let bounds = tools.shown_bounds(&ed.world);
    let floor = if bounds.valid() { planes.origin.y.min(bounds.lo.y) } else { planes.origin.y };

    let look = ed.assets.look();
    let boxes = |id: Id, show: &mut dyn FnMut(&[(glam::Vec3, glam::Vec3)])| show(&look.model(id).pick);
    let scene = Scene {
        site: tools.survey().filter(|_| tools.settings.show_site).map(|s| &**s),
        ..Scene { boxes: &boxes, ..scene(&ed.world, tools) }
    };
    let ray = view.ray(tools.pointer().unwrap_or(view.size * 0.5 - 0.5));
    let (reach, ceiling) = (view.reach(&ray), planes.ceiling());
    let plane = Sheet { normal: planes.normal(), height: f64::from(planes.depth()), layer: planes.depth() };
    let hit = scene.trace(&ray, reach, scene.bounds(), ceiling).or_else(|| plane.trace(&ray, reach, ceiling));

    let mut start = Start { eye: view.eye, yaw: camera.yaw, pitch: camera.pitch, walks: false };
    if camera.free() && hit.is_none_or(|h| h.point.distance(view.eye) <= REACH) {
        return (start, floor);
    }
    let found = hit.filter(Hit::on_block);
    let (point, distance);
    if let Some(hit) = found {
        start.pitch =
            if hit.normal.y != 0 { f64::from(hit.normal.y) * 0.83 } else { camera.pitch.clamp(-0.65, 0.85) };
        point = hit.cell.as_dvec3() + 0.5 + hit.normal.as_dvec3() * 0.5;
        distance = 4.3;
    } else {
        start.pitch = 0.48;
        let cell = hit.map_or_else(|| camera.target.floor().as_ivec3(), |h| h.cell);
        point = (cell.as_dvec3() + 0.5).with_y(floor.into());
        distance = Player::EYE / start.pitch.sin();
    }
    start.eye = point - Walker::new(Player::default(), start.yaw, start.pitch).forward() * distance;

    let size = bounds.size();
    let wide = tools.pointer().is_none()
        && ed.world.selection.is_none()
        && !camera.flat()
        && !planes.cut
        && (camera.free() || camera.distance > 32.0)
        && bounds.valid()
        && size.x.min(size.z) >= 16
        && size.y < 256;
    if wide && let Some(entrance) = entrance(&|p| scene.block(p), bounds, camera.yaw) {
        start = entrance;
    }
    (start, floor)
}
/// Walk up to a build that is seen as a whole: from the near side, on a path if there is one.
fn entrance(visible: &dyn Fn(Pos) -> Id, bounds: Area, yaw: f64) -> Option<Start> {
    let yaw = (yaw / FRAC_PI_2).round() * FRAC_PI_2;
    let side = Pos::new(yaw.sin().round() as i32, 0, yaw.cos().round() as i32);
    let size = bounds.size();
    let front = bounds.lo + size / 2 + side * (size * 2 / 5);
    let mut best = None;
    for i in 0..=16 {
        let aside = if i % 2 == 1 { -(i + 1) / 2 } else { i / 2 };
        let column = front + Pos::new(side.z, 0, -side.x) * aside;
        let blocks = (bounds.lo.y..=bounds.hi.y).rev().map(|y| column.with_y(y)).map(|p| (p, visible(p)));
        // Water has no body either, but nobody starts in it.
        let wet = |id: Id| matches!(id.base(), "minecraft:water" | "minecraft:lava");
        let top =
            blocks.filter(|(_, id)| !id.is_air()).find(|(_, id)| wet(*id) || !collision(*id).is_empty());
        let Some((p, id)) = top.filter(|(_, id)| !wet(*id)) else { continue };
        let eye = p.as_dvec3() + DVec3::new(0.5, 1.0 + Player::EYE, 0.5);
        let start = Start { eye, yaw, pitch: -0.15, walks: true };
        if id.base() == "minecraft:dirt_path" {
            return Some(start);
        }
        best = best.or(Some(start));
    }
    best
}
/// Stand where Play began.
fn spawn(ed: &mut Editor) {
    let bounds = ed.tools.shown_bounds(&ed.world);
    with(ed, |play, around| {
        if bounds.valid() {
            play.floor = play.floor.min(bounds.lo.y);
        }
        let start = play.start;
        let (floor, top) = (Some(play.floor), if bounds.valid() { bounds.hi.y } else { play.floor });
        let player = Player::spawn(start.eye, !start.walks, floor, top, around.visible);
        play.motion.place(Walker::new(player, start.yaw, start.pitch));
        play.effects.clear();
        (play.button, play.stale) = (None, true);
    });
}
/// Put the player somewhere, for tests and pictures.
pub fn stand(ed: &mut Editor, feet: DVec3, yaw: f64, pitch: f64) {
    if let Some(play) = &mut ed.play {
        let player = Player { feet, velocity: DVec3::ZERO, ..*play.player() };
        play.motion.place(Walker::new(player, yaw, pitch));
        play.stale = true;
    }
}
/// Get out of blocks that appeared around the player.
fn recover(ed: &mut Editor) {
    let bounds = ed.tools.shown_bounds(&ed.world);
    with(ed, |play, around| {
        play.motion.change(|p| {
            if !p.recover(around.visible) {
                (p.feet.y, p.velocity, p.flying) = (f64::from(bounds.hi.y) + 2.0, DVec3::ZERO, true);
            }
        });
        play.stale = true;
    });
}
/// Let go of the mouse and of every key, and wait.
pub fn pause(ed: &mut Editor) {
    if let Some(play) = ed.play.as_mut().filter(|p| !p.paused) {
        play.pause();
    }
}
fn resume(ed: &mut Editor) {
    if let Some(play) = &mut ed.play {
        (play.paused, play.resumes, play.stale) = (false, false, true);
    }
}

/// One frame in place of the ordinary view.
pub fn frame(ed: &mut Editor, ui: &mut Ui, frame: &Frame) {
    // A question or a file dialog has the keys and the pointer.
    let away = |ed: &Editor| ed.dialogs.any() || ed.choosing || ed.tools.waiting();
    let waits = away(ed);
    if waits || !frame.active {
        pause(ed);
    } else if ed.play.as_ref().is_some_and(|p| p.resumes) {
        resume(ed);
    }
    ed.with(|tools, cx| tools.refresh(cx.world, cx.boxes));
    let seen = (ed.world.revision, ed.assets.generation());
    let Some(play) = &mut ed.play else { return };
    if std::mem::replace(&mut play.seen, seen) != seen {
        // Somebody else changed the project, such as an agent.
        recover(ed);
    }
    let sensitivity = ed.tools.camera.sensitivity;
    let turned = frame.turned;
    let (begin, before) = with(ed, |play, around| {
        let before = play.motion.shown;
        if turned != DVec2::ZERO && !play.paused {
            play.motion.look(turned, sensitivity, around.visible);
            play.stale = true;
        }
        (play.motion.now, before)
    })
    .unwrap_or_default();

    let (events, end_time) = ui.input(|i| (i.events.clone(), i.time));
    let mut done = 0.0;
    for (i, event) in events.iter().enumerate().filter(|_| !waits) {
        // A key counts from the moment it went down.
        let part = frame.times.get(i).map_or(done, |t| t.clamp(done, 1.0));
        travel(ed, begin + nanoseconds(part * frame.dt), None);
        done = part;
        if ed.play.as_ref().is_none_or(|p| p.leaves) || away(ed) {
            break;
        }
        take(ed, event, end_time - (1.0 - part) * frame.dt);
    }
    travel(ed, begin + nanoseconds(frame.dt), Some(&before));
    aim(ed);
    let Some(play) = &mut ed.play else { return };
    ed.grid = play.player().floor.is_some();
    let hides = play.locks_pointer();
    ui.ctx().set_cursor_icon(if hides { CursorIcon::None } else { CursorIcon::Default });
    if !waits {
        // The first letter in the search field is not the key that opened it.
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_))));
    }
    prepare(ed);
    hud::draw(ed, ui);
}

/// Let time pass until `to`. A held button acts at its own moments, not once in a frame.
/// `before` is what the last frame showed, given at the end of this one.
fn travel(ed: &mut Editor, to: u64, before: Option<&Walker>) {
    loop {
        let Some(play) = ed.play.as_ref().filter(|p| !p.paused) else { return };
        let due = play.button.filter(|(_, at)| *at <= to);
        let falls = with(ed, |play, around| {
            let was = play.motion.shown;
            match before.filter(|_| due.is_none()) {
                Some(before) => play.motion.show(to, before, around.visible),
                None => play.motion.reach(due.map_or(to, |d| d.1), around.visible),
            }
            play.stale |= play.motion.shown != was;
            let p = play.player();
            let falls = p.floor.is_none() && !p.flying && p.feet.y < f64::from(play.floor) - 20.0;
            if falls {
                play.motion.change(|p| (p.flying, p.velocity) = (true, DVec3::ZERO));
            }
            falls
        });
        if falls == Some(true) {
            ed.toast("Flight enabled   ·   Home to return");
        }
        let Some((button, at)) = due else { return };
        if let Some(play) = &mut ed.play {
            play.button = Some((button, at + AGAIN));
        }
        act(ed, button, false);
    }
}

fn take(ed: &mut Editor, event: &Event, time: f64) {
    let scale = ed.view_size().1;
    let Some(play) = &mut ed.play else { return };
    if let Event::ModifiersChanged(m)
    | Event::Key { modifiers: m, .. }
    | Event::PointerButton { modifiers: m, .. }
    | Event::MouseWheel { modifiers: m, .. } = event
        && !play.paused
    {
        let keys = &mut play.motion.keys;
        // Shift decides between using a door and building against it.
        play.stale |= keys.sneak != m.shift;
        (keys.sneak, keys.sprint) = (m.shift, m.ctrl);
    }
    match event {
        Event::Key { key: k, physical_key, pressed, repeat: false, modifiers, .. } => {
            let known = keys::placed(*k, *physical_key);
            if *pressed {
                press(ed, *k, known, *modifiers, time);
            } else if let Some(fly) = known.and_then(movement) {
                play.motion.keys.held.remove(fly);
            }
        }
        Event::PointerButton { button: b, pressed, .. } => {
            let Some(b) = button(*b) else { return };
            if !*pressed {
                play.button = play.button.filter(|(held, _)| *held != b);
            } else if play.paused {
                resume(ed);
            } else {
                let first = play.motion.now + FIRST;
                play.button = (b != Button::Middle).then_some((b, first));
                act(ed, b, true);
            }
        }
        Event::MouseWheel { unit, delta, .. } if !play.paused => {
            play.wheel += notches(*unit, *delta, scale);
            let steps = (play.wheel + play.wheel.signum() * 1e-3).trunc();
            play.wheel -= steps;
            if steps != 0.0 {
                let slot = (ed.tools.slot as i64 - steps as i64).rem_euclid(9);
                choose(ed, slot as usize);
            }
        }
        Event::WindowFocused(false) => pause(ed),
        _ => {}
    }
}
fn movement(key: Key) -> Option<Fly> {
    Some(match key {
        Key::Letter('W') => Fly::W,
        Key::Letter('A') => Fly::A,
        Key::Letter('S') => Fly::S,
        Key::Letter('D') => Fly::D,
        Key::Left => Fly::Left,
        Key::Right => Fly::Right,
        Key::Up => Fly::Up,
        Key::Down => Fly::Down,
        Key::Space => Fly::Space,
        _ => return None,
    })
}
fn choose(ed: &mut Editor, slot: usize) {
    ed.with(|tools, cx| tools.choose_slot(cx.world, slot));
    if let Some(play) = &mut ed.play {
        play.stale = true;
    }
}
/// Open something that Play waits for.
fn open(ed: &mut Editor, what: impl FnOnce(&mut Editor)) {
    pause(ed);
    if let Some(play) = &mut ed.play {
        play.resumes = true;
    }
    what(ed);
}

fn press(ed: &mut Editor, k: K, known: Option<Key>, m: Modifiers, time: f64) {
    let Some(play) = &mut ed.play else { return };
    match known {
        Some(Key::F(6)) => return toggle(ed),
        Some(Key::F(11)) => return ed.actions.push(WindowAction::Fullscreen),
        _ => {}
    }
    if play.paused {
        if matches!(k, K::Escape | K::Enter) {
            resume(ed);
        }
        return;
    }
    let held = play.motion.keys.held;
    let runs = [Fly::W, Fly::A, Fly::D].iter().any(|key| held.has(*key));
    match known {
        Some(Key::Escape) => play.pause(),
        Some(Key::Letter(c @ ('Z' | 'Y'))) if m.ctrl => {
            play.button = None;
            let redo = c == 'Y' || m.shift;
            if (if redo { &ed.world.future } else { &ed.world.history }).is_empty() {
                return;
            }
            play.effects.clear();
            ed.undo(redo);
            recover(ed);
        }
        Some(Key::Letter('S')) if m.ctrl && !runs => {
            ed.save(m.shift);
            if ed.choosing || ed.dialogs.any() {
                open(ed, |_| ());
            }
        }
        Some(Key::Letter('M')) if !m.ctrl => sound::toggle(ed),
        Some(Key::Letter('E')) => open(ed, inventory::open),
        None if k == K::Slash => open(ed, inventory::open),
        Some(Key::F(1)) => open(ed, guide::open),
        Some(Key::F(7)) => open(ed, dialogs::camera::open),
        Some(Key::Digit(n @ 1..=9)) => choose(ed, usize::from(n) - 1),
        Some(Key::Home) => spawn(ed),
        Some(Key::Letter('G')) => {
            let bounds = ed.tools.shown_bounds(&ed.world);
            let Some(play) = &mut ed.play else { return };
            if bounds.valid() {
                play.floor = play.floor.min(bounds.lo.y);
            }
            let y = play.floor;
            let shows = play.player().floor.is_none();
            play.motion.change(|p| p.floor = shows.then_some(y));
            recover(ed);
            ed.toast(if shows { format!("Floor at Y {y}") } else { "Floor hidden".into() });
        }
        Some(Key::Letter('F')) => change_flight(play),
        Some(Key::Space) => {
            play.motion.keys.held.insert(Fly::Space);
            if play.tapped.is_some_and(|before| time - before < DOUBLE_TAP) {
                change_flight(play);
            } else {
                play.motion.keys.jump = !play.player().flying;
                play.tapped = Some(time);
            }
        }
        Some(known) => {
            if let Some(fly) = movement(known) {
                play.motion.keys.held.insert(fly);
            }
        }
        None => {}
    }
}
fn change_flight(play: &mut Play) {
    play.motion.change(|p| (p.flying, p.velocity) = (!p.flying, DVec3::ZERO));
    (play.motion.keys.jump, play.tapped, play.stale) = (false, None, true);
}

/// Look at what the crosshair rests on, if anything changed since the last time.
fn aim(ed: &mut Editor) {
    let (look, material) = (ed.assets.look(), ed.tools.settings.selected);
    with(ed, |play, around| {
        if !std::mem::take(&mut play.stale) {
            return;
        }
        let w = play.motion.shown;
        let (forward, sneaks) = (w.forward(), play.motion.keys.sneak);
        let found = Target::find(w.eye(), forward, w.player.floor, &look, around);
        play.target = Target::plan(found, forward, &w.player, material, sneaks, around, &mut play.effects);
    });
}

fn act(ed: &mut Editor, button: Button, first: bool) {
    if ed.world.active.is_some() || ed.tools.waiting() {
        return;
    }
    aim(ed);
    let Some(play) = &mut ed.play else { return };
    let player = *play.player();
    let target = play.target.clone();
    let Some(aim) = target.aim else { return refuse(ed, "Move closer or aim at a surface", first) };
    let removes = button == Button::Left;
    let planned = match button {
        Button::Middle => {
            if let Some(block) = target.block() {
                if let Some(slot) = ed.tools.hotbar.iter().position(|id| *id == block.id) {
                    ed.tools.slot = slot;
                }
                ed.tools.equip(block.id);
                play.stale = true;
            }
            return;
        }
        Button::Left if aim.id.is_air() => return,
        Button::Left => with(ed, |_, around| Target::removal(&aim, around)).unwrap_or(Err("")),
        Button::Right => {
            if target.uses {
                // Holding the button never swings a door to and fro.
                play.button = None;
                if !first {
                    return;
                }
            }
            target.issue.map_or_else(|| Ok(target.change()), Err)
        }
    };
    let change: Change = match planned {
        Ok(change) => change,
        Err(issue) => return refuse(ed, issue, first),
    };
    let placed = target.place.filter(|_| !target.uses);
    let (what, block) = match placed.filter(|_| !removes) {
        Some((_, id)) => ("Place", id),
        None => (if removes { "Break" } else { "Toggle" }, aim.id),
    };
    let name = format!("{what} {}", block.title());

    let before = ed.world.revision;
    let survey = ed.tools.survey().cloned();
    let blocked = ed.with(|tools, cx| {
        let mut blocked = false;
        // Fences and panes always join in Play, whatever the editor is set to.
        let connect = std::mem::replace(&mut tools.settings.connect, true);
        tools.apply(cx, &name, |w| {
            let done = change.write(w, survey.as_deref(), &player);
            blocked = done.as_ref().is_err_and(|e| e.0 == IN_THE_WAY);
            done
        });
        tools.settings.connect = connect;
        if blocked {
            tools.actions.retain(|a| !matches!(a, Action::Warning(_)));
        }
        blocked
    });
    if blocked {
        return refuse(ed, IN_THE_WAY, first);
    }
    let kept = move |ed: &mut Editor| {
        ed.sound(block, removes);
        finish(ed, removes, placed.map(|(p, _)| p), &target);
    };
    if ed.tools.waiting() {
        ed.after = Some(Box::new(kept));
    } else if ed.world.revision != before {
        kept(ed);
    } else if let Some(play) = &mut ed.play {
        play.button = None;
    }
}
fn refuse(ed: &mut Editor, why: &'static str, first: bool) {
    if first && let Some(play) = &mut ed.play {
        play.effects.refuse(play.motion.now);
        ed.toast(why);
    }
}
/// An edit was kept. Show that at once.
fn finish(ed: &mut Editor, removes: bool, placed: Option<Pos>, target: &Target) {
    let look = ed.assets.look();
    let still = ed.tools.settings.reduce_motion;
    let revision = ed.world.revision;
    let (now, forward) = {
        let Some(play) = &mut ed.play else { return };
        play.seen.0 = revision;
        play.effects.resting = None;
        (play.motion.now, play.motion.shown.forward())
    };
    recover(ed);
    let Editor { play: Some(play), world, .. } = ed else { return };
    if play.paused || still {
        play.effects.clear();
    } else {
        play.effects.act(now, forward);
        if let (true, Some(aim)) = (removes, target.aim) {
            play.effects.shatter(&look, &aim, now);
        } else if !target.uses {
            let there = target.cells.iter().map(|(p, _)| (*p, world.get(*p)));
            play.effects.placed = there.filter(|(_, id)| !id.is_air()).collect();
        }
    }
    aim(ed);
    let Some(play) = &mut ed.play else { return };
    // The block just placed should not vanish behind a second preview at the same spot.
    let resting = play.target.aim.filter(|a| !removes && Some(a.cell) == placed);
    play.effects.resting = resting.map(|a| a.point);
}

/// Get the hand, the preview and the chips ready for this frame.
fn prepare(ed: &mut Editor) {
    let (look, generation) = (ed.assets.look(), ed.assets.generation());
    let size = ed.view_size().0;
    let (material, still) = (ed.tools.settings.selected, ed.tools.settings.reduce_motion);
    let field_of_view = ed.tools.camera.field_of_view;
    with(ed, |play, around| {
        play.field_of_view = field_of_view;
        let (now, walker) = (play.motion.now, play.motion.shown);
        play.effects.tidy(now, walker.player.floor, around.visible);
        let (view, strength, shows) = (play.view(size), play.strength(), play.shows_preview());
        let (effects, cells) = (&mut play.effects, &play.target.cells);
        let preview =
            if shows { effects.draw_preview(&look, generation, cells, strength, size) } else { None };
        let hand = effects.draw_hand(&look, generation, material, size, now, &walker, still);
        play.loose = effects.draw_chips(now, &view).into_iter().chain(preview).chain(hand).collect();
    });
}
