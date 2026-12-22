//! Long random input: hands that press everything at once must never break the program
//! or lose work.

use glam::{DVec2, DVec3};
use std::collections::HashSet;
use strata_core::connect::{auto_connects, no_site, reconcile_edit_connections};
use strata_core::survey::attach_survey;
use strata_core::*;
use strata_edit::brush::Brush;
use strata_edit::camera::Mode;
use strata_edit::mirror::Mirror;
use strata_edit::pick::no_boxes;
use strata_edit::tool::Gesture;
use strata_edit::{Action, Button, Context, Event, Key, Mods, Tool, ToolState, Verdict};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn part(&mut self) -> f64 {
        self.below(1_000_000) as f64 * 1e-6
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len() as u64) as usize]
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Input(Mods, Event),
    Brush(Brush),
    Mirror(Mirror),
    Equip(&'static str),
    Tool(Tool),
    /// Back to the build, wherever the camera went.
    Look,
}
const BUTTONS: [Button; 3] = [Button::Left, Button::Middle, Button::Right];
const BLOCKS: [&str; 10] = [
    "stone",
    "oak_fence",
    "oak_stairs",
    "oak_slab",
    "oak_door",
    "red_bed",
    "cobblestone_wall",
    "oak_log",
    "lantern",
    "glass_pane",
];
const SIZE: DVec2 = DVec2::new(801.0, 601.0);

/// A script with times in nanoseconds.
fn script(seed: u64, steps: usize) -> Vec<(u64, Step)> {
    let mut r = Random(seed);
    let keys: Vec<Key> = ('A'..='Z')
        .filter(|c| !matches!(c, 'G' | 'F'))
        .map(Key::Letter)
        .chain((1..=9).map(Key::Digit))
        .chain((2..=5).map(Key::F))
        .chain([Key::Space, Key::Shift, Key::Escape, Key::Escape, Key::Delete, Key::PageUp, Key::PageDown])
        .chain([Key::Left, Key::Right, Key::Up, Key::Down, Key::BracketLeft, Key::BracketRight])
        .collect();
    let flight = ['W', 'A', 'S', 'D', 'Q', 'E'].map(Key::Letter);
    let (mut now, mut at, mut way) = (0u64, SIZE * 0.5, DVec2::ZERO);
    let (mut mods, mut last) = (Mods::default(), Button::Left);
    let mut out = Vec::new();
    while out.len() < steps {
        now += r.below(12_000_000);
        let step = match r.below(100) {
            0..=44 => {
                if r.chance(10) {
                    if (at - SIZE * 0.5).length() > 200.0 {
                        at = SIZE * 0.5;
                    }
                    way =
                        DVec2::new(r.part() - 0.5, r.part() - 0.5) * if r.chance(20) { 300.0 } else { 16.0 };
                }
                at = (at + way).clamp(DVec2::splat(-30.0), SIZE + 30.0);
                Event::Move(at)
            }
            45..=49 => Event::Motion(DVec2::new(r.part() - 0.5, r.part() - 0.5) * 60.0),
            50..=61 => {
                last = r.of(&BUTTONS);
                Event::Press(last, at)
            }
            62..=74 => Event::Release(if r.chance(70) { last } else { r.of(&BUTTONS) }, at),
            75..=78 => Event::Wheel(r.of(&[-1.0, 1.0, 0.25, -3.0, 2.0])),
            79..=84 => {
                let key = if r.chance(60) { r.of(&flight) } else { r.of(&keys) };
                Event::KeyDown { key, repeat: r.chance(15) }
            }
            85..=90 => Event::KeyUp(if r.chance(60) { r.of(&flight) } else { r.of(&keys) }),
            91..=94 => {
                mods = Mods::default();
                match r.below(9) {
                    0 => mods.shift = true,
                    1 => mods.ctrl = true,
                    2 => mods.alt = true,
                    _ => {}
                }
                Event::Mods
            }
            95 if r.chance(50) => Event::Leave,
            95 => Event::FocusLost,
            96 => {
                let ctrl = Mods { ctrl: true, ..Mods::default() };
                let key = Key::Letter(r.of(&['Z', 'Z', 'Z', 'Y', 'Y', 'A', 'C', 'V', 'X']));
                out.push((now, Step::Input(ctrl, Event::KeyDown { key, repeat: false })));
                out.push((now, Step::Input(ctrl, Event::KeyUp(key))));
                Event::Mods
            }
            _ => {
                let step = match r.below(11) {
                    0 => Step::Brush(Brush { radius: r.of(&[0, 0, 0, 1, 2, 5]), round: r.chance(50) }),
                    1 => Step::Mirror(Mirror {
                        x: r.chance(30),
                        z: r.chance(30),
                        twice: Pos::new(r.below(9) as i32 - 4, 0, r.below(9) as i32 - 4),
                    }),
                    2 | 3 => Step::Equip(r.of(&BLOCKS)),
                    4..=8 => Step::Look,
                    _ => Step::Tool(r.of(&Tool::ALL)),
                };
                out.push((now, step));
                continue;
            }
        };
        out.push((now, Step::Input(mods, step)));
    }
    out
}

struct Desk {
    s: ToolState,
    w: World,
    said: Vec<Action>,
    asked: usize,
    open: usize,
}
impl Desk {
    fn new(seed: u64) -> Self {
        let mut r = Random(seed ^ 77);
        let mut w = World::default();
        w.begin("Yard");
        // Across the section edges around zero.
        for p in Area::new(Pos::new(-9, -2, -9), Pos::new(8, 0, 8)).cells() {
            if !r.chance(8) {
                w.put(p, block(r.of(&["stone", "oak_planks", "oak_fence", "cobblestone_wall"]))).unwrap();
            }
        }
        for _ in 0..12 {
            let p = Pos::new(r.below(18) as i32 - 9, 1, r.below(18) as i32 - 9);
            w.put(p, block(r.of(&BLOCKS))).unwrap();
        }
        let text = Tag::map([("id", "minecraft:sign".into())]);
        w.put_with(Pos::new(2, 1, 2), block("oak_sign"), Some(text.into())).unwrap();
        reconcile_edit_connections(&mut w, &no_site, LIMIT).unwrap();
        for i in 0..4 {
            let at = [f64::from(i) * 4.0 - 6.5, 1.0, f64::from(i) - 1.5].map(Tag::Double).to_vec();
            w.entities_mut().push(Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", Tag::list(at))]));
        }
        w.commit();
        if seed.is_multiple_of(3) {
            // A surveyed site below and beside the build, with cells that are cleared.
            let mut site = World::default();
            for p in Area::new(Pos::new(-14, -4, -12), Pos::new(11, -1, 19)).cells() {
                if !r.chance(5) {
                    site.put(p, block(r.of(&["dirt", "stone", "oak_fence", "sand"]))).unwrap();
                }
            }
            attach_survey(&mut w, &site, site.bounds().lo, 0).unwrap();
            for _ in 0..5 {
                let p = Pos::new(r.below(18) as i32 - 9, -2, r.below(18) as i32 - 9);
                w.intent.mark(Area::new(p, p + 2), true, "").unwrap();
            }
        }
        w.history.clear();
        let mut s = ToolState::default();
        (s.camera.size, s.camera.mode) = (SIZE, r.of(&[Mode::Free, Mode::Perspective, Mode::Orthographic]));
        s.settings.reduce_motion = r.chance(30);
        s.open(&mut w, &no_boxes);
        s.camera.fit(w.bounds(), None, &s.planes, true);
        s.refresh(&w, &no_boxes);
        Self { s, w, said: Vec::new(), asked: 0, open: 0 }
    }
    fn with(&mut self, act: impl FnOnce(&mut ToolState, &mut Context)) {
        let asked = &mut self.asked;
        let mut review = |_: &mut World| {
            *asked += 1;
            match *asked % 7 {
                3 => Verdict::Discard,
                5 => Verdict::Wait,
                _ => Verdict::Keep,
            }
        };
        act(&mut self.s, &mut Context { world: &mut self.w, boxes: &no_boxes, review: &mut review });
        self.said.append(&mut self.s.actions);
    }
    fn pass(&mut self, nanoseconds: u64) {
        // The clock of the tools starts at a whole number, so this adds up exactly.
        self.with(|s, cx| s.advance(cx, nanoseconds as f64 * 1e-9));
    }
    fn take(&mut self, step: Step) {
        match step {
            Step::Input(mods, event) => self.with(|s, cx| {
                s.event(cx, mods, event);
            }),
            Step::Brush(brush) => self.s.settings.brush = brush,
            Step::Mirror(mirror) => self.s.settings.mirror = mirror,
            Step::Equip(name) => self.s.equip(block(name)),
            Step::Tool(tool) => self.s.choose_tool(&mut self.w, tool),
            Step::Look => {
                let s = &mut self.s;
                (s.camera.yaw, s.camera.pitch) = (0.6, 0.7);
                s.planes.cut = false;
                s.camera.fit(Area::new(Pos::new(-9, -2, -9), Pos::new(8, 2, 8)), None, &s.planes, true);
            }
        }
        // The answer comes a few inputs later.
        self.open = if self.s.waiting() { self.open + 1 } else { 0 };
        if self.open > 9 {
            self.s.settle(&mut self.w, self.asked.is_multiple_of(2));
            self.said.append(&mut self.s.actions);
        }
    }
    fn blocks(&self) -> Vec<(Pos, Id)> {
        let mut cells = Vec::new();
        self.w.visit(self.w.bounds(), |p, id| cells.push((p, id)));
        cells.sort_by_key(|(p, _)| (p.y, p.z, p.x));
        cells
    }
    fn check(&self, when: &str) {
        let stroke = matches!(self.s.gesture(), Gesture::Stroke(_));
        assert_eq!(
            self.w.active.is_some(),
            stroke || self.s.waiting(),
            "{when}: an edit belongs to a stroke"
        );
        assert!(self.s.camera.target.is_finite() && self.s.camera.distance.is_finite(), "{when}");
        let count = self.w.chunks.values().map(|c| c.count() as i64).sum::<i64>();
        assert_eq!(self.w.count, count, "{when}");
    }
    /// Everybody lets go.
    fn rest(&mut self) {
        self.take(Step::Input(Mods::default(), Event::FocusLost));
        if self.s.waiting() {
            self.s.settle(&mut self.w, true);
        }
        for button in BUTTONS {
            self.take(Step::Input(Mods::default(), Event::Release(button, SIZE * 0.5)));
        }
        (0..10).for_each(|_| self.pass(100_000_000));
        if self.s.waiting() {
            self.s.settle(&mut self.w, true);
        }
        self.check("at rest");
        assert!(matches!(self.s.gesture(), Gesture::Idle) && !self.s.locks_pointer());
        assert!(!self.s.moving(), "nothing moves on by itself");
        let camera = self.s.camera;
        self.pass(1_000_000_000);
        assert_eq!(self.s.camera, camera, "no key is stuck");
    }
}

#[test]
fn nothing_breaks_or_sticks() {
    let mut total = 0;
    for seed in 1..=60 {
        let mut d = Desk::new(seed);
        let first = (d.w.snapshot(), d.blocks());
        let mut now = 0;
        for (i, (at, step)) in script(seed, 1500).into_iter().enumerate() {
            d.pass(at - now);
            now = at;
            d.take(step);
            if i % 3 == 0 {
                d.s.refresh(&d.w, &no_boxes);
                let _ = (d.s.marks(&d.w), d.s.label(&d.w), d.s.ghost(), d.s.gizmo(), d.s.cursor());
            }

            d.check(&format!("seed {seed}, step {i}, {step:?}"));
        }
        d.rest();
        let last = (d.w.snapshot(), d.blocks(), d.w.revision);
        let steps = d.w.history.len();
        (0..steps).for_each(|_| drop(d.w.undo()));
        let same =
            d.w.chunks == first.0.chunks && d.w.intent == first.0.intent && d.w.entities == first.0.entities;
        assert!(d.w.history.is_empty() && same, "seed {seed}: undo all");
        assert_eq!((d.w.count, d.blocks()), (first.0.count, first.1.clone()), "seed {seed}");
        (0..steps).for_each(|_| drop(d.w.redo()));
        let same = d.w.chunks == last.0.chunks && d.w.entities == last.0.entities;
        assert!(same && d.blocks() == last.1 && d.w.revision == last.2, "seed {seed}: redo all");
        assert!(d.w.intent == last.0.intent, "seed {seed}");
        total += steps;
    }
    assert!(total > 200, "{total}");
}

type Outcome = (Vec<(Pos, Id)>, usize, DVec3, [f64; 3], Vec<Action>);
fn replay(seed: u64, script: &[(u64, Step)], rate: u64) -> Outcome {
    let mut d = Desk::new(seed);
    let (mut now, mut frame) = (0, 0);
    let end = script.last().unwrap().0 + 100_000_000;
    let mut steps = script.iter().peekable();
    while now < end {
        frame += 1;
        let next = (frame * 1_000_000_000 / rate).min(end);
        while let Some((at, step)) = steps.next_if(|(at, _)| *at <= next) {
            d.pass(at - now);
            now = *at;
            d.take(*step);
        }
        d.pass(next - now);
        now = next;
        d.s.refresh(&d.w, &no_boxes);
    }
    let c = d.s.camera;
    (d.blocks(), d.w.history.len(), c.target, [c.yaw, c.pitch, c.distance], d.said)
}
#[test]
fn any_frame_rate_gives_the_same() {
    for seed in 100..=120 {
        let script = script(seed, 900);
        let expected = replay(seed, &script, 1000);
        for rate in [7, 30, 60, 155, 240] {
            let got = replay(seed, &script, rate);
            assert!(
                got == expected,
                "seed {seed} at {rate} Hz: {:?} {:?}",
                (got.1, got.2, got.3),
                (expected.1, expected.2, expected.3)
            );
        }
    }
}

/// A click does what the preview showed, and nothing else.
#[test]
fn clicks_do_what_was_shown() {
    let mut compared = 0;
    for seed in 200..=260 {
        let mut d = Desk::new(seed);
        d.s.settings.reduce_motion = true;
        let mut r = Random(seed);
        for (_, step) in script(seed, 700) {
            d.take(step);
            if !matches!(d.s.gesture(), Gesture::Idle) || d.s.waiting() || !r.chance(12) {
                continue;
            }
            d.pass(500_000_000);
            d.s.refresh(&d.w, &no_boxes);
            let (tool, mods) = (d.s.tool(), Mods::default());
            d.take(Step::Input(mods, Event::Mods));
            d.s.refresh(&d.w, &no_boxes);
            let Some(at) = d.s.pointer() else { continue };
            let Some(ghost) = d.s.ghost().cloned() else { continue };
            if tool.is_shape() && d.s.anchor().is_none() {
                continue;
            }
            let shown: Vec<_> = ghost.cells.iter().map(|c| (c.at + ghost.anchor, c.id)).collect();
            let (serial, asked, before) = (d.w.serial, d.asked, d.blocks());
            let button = if tool == Tool::Build { Button::Right } else { Button::Left };
            d.take(Step::Input(mods, Event::Press(button, at)));
            d.take(Step::Input(mods, Event::Release(button, at)));
            if d.asked == asked || d.w.serial == serial || d.w.active.is_some() {
                continue;
            }
            compared += 1;
            for (p, id) in &shown {
                let now = d.w.get(*p);
                let same = if ghost.erase { now.is_air() } else { now == *id };
                assert!(same, "seed {seed} {tool:?} at {p}: {} but {}", id.name(), now.name());
            }
            let after = d.blocks();
            let [old, new] = [&before, &after].map(|v| v.iter().copied().collect::<HashSet<_>>());
            let changed: HashSet<Pos> = old.symmetric_difference(&new).map(|(p, _)| *p).collect();
            let seen: HashSet<Pos> = shown.iter().map(|(p, _)| *p).collect();
            for p in changed.difference(&seen) {
                let now = d.w.get(*p);
                // Fences and walls beside it join, and what lies within others is not drawn.
                let joined =
                    auto_connects(now) && before.iter().any(|(q, b)| q == p && b.base() == now.base());
                let part = |q| seen.contains(&q) || changed.contains(&q) || d.w.get(q) == now;
                let within = DIRS.iter().all(|d| part(p + d));
                assert!(joined || within, "seed {seed} {tool:?} at {p}: {} was not shown", now.name());
            }
        }
    }
    assert!(compared > 300, "{compared}");
}
