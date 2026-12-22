//! The tools as a builder uses them: events in, blocks and previews out.

use glam::{DVec2, DVec3, IVec3};
use std::f64::consts::FRAC_PI_2;
use strata_core::pattern::{Pattern, Shape, line, shape};
use strata_core::{Area, Id, Pos, World, block};
use strata_edit::brush::Brush;
use strata_edit::camera::Mode;
use strata_edit::pick::no_boxes;
use strata_edit::tool::{Anchor, Gesture};
use strata_edit::{Action, Button, Context, Event, Key, Mods, Outline, Tool, ToolState, Verdict};

const CENTER: DVec2 = DVec2::new(400.0, 300.0);
const NONE: Mods = Mods { shift: false, ctrl: false, alt: false, logo: false };
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const SHIFT: Mods = Mods { shift: true, ..NONE };
const ALT: Mods = Mods { alt: true, ..NONE };
use Button::{Left, Middle, Right};

/// An editor without a window.
struct Desk {
    s: ToolState,
    w: World,
    said: Vec<Action>,
    verdict: Verdict,
    asked: usize,
}
impl Desk {
    fn new(mode: Mode) -> Self {
        let mut s = ToolState::default();
        s.camera.size = DVec2::new(801.0, 601.0);
        s.camera.mode = mode;
        s.settings.reduce_motion = true;
        s.camera.smooth = false;
        let mut desk = Self { s, w: World::default(), said: Vec::new(), verdict: Verdict::Keep, asked: 0 };
        desk.load(&[]);
        desk
    }
    fn load(&mut self, blocks: &[(Pos, Id)]) {
        self.w = World::default();
        for (p, id) in blocks {
            self.w.put(*p, *id).unwrap();
        }
        self.s.open(&mut self.w, &no_boxes);
        self.s.refresh(&self.w, &no_boxes);
    }
    fn with<T>(&mut self, act: impl FnOnce(&mut ToolState, &mut Context) -> T) -> T {
        let (verdict, asked) = (self.verdict, &mut self.asked);
        let mut review = |_: &mut World| {
            *asked += 1;
            verdict
        };
        let mut cx = Context { world: &mut self.w, boxes: &no_boxes, review: &mut review };
        let out = act(&mut self.s, &mut cx);
        self.said.append(&mut self.s.actions);
        self.s.refresh(&self.w, &no_boxes);
        out
    }
    fn send(&mut self, mods: Mods, event: Event) -> bool {
        self.with(|s, cx| s.event(cx, mods, event))
    }
    fn pass(&mut self, seconds: f64) {
        self.with(|s, cx| s.advance(cx, seconds));
    }
    fn hover(&mut self, at: DVec2) {
        self.send(NONE, Event::Move(at));
    }
    fn press(&mut self, button: Button, at: DVec2) {
        self.send(NONE, Event::Press(button, at));
    }
    fn release(&mut self, button: Button, at: DVec2) {
        self.send(NONE, Event::Release(button, at));
    }
    fn click_with(&mut self, mods: Mods, button: Button, at: DVec2) {
        self.send(mods, Event::Press(button, at));
        self.send(mods, Event::Release(button, at));
        self.send(NONE, Event::Mods);
    }
    fn place(&mut self) {
        self.click_with(NONE, Right, CENTER);
    }
    fn remove(&mut self) {
        self.click_with(NONE, Left, CENTER);
    }
    fn down(&mut self, mods: Mods, key: Key) -> bool {
        self.send(mods, Event::KeyDown { key, repeat: false })
    }
    fn up(&mut self, key: Key) {
        self.send(NONE, Event::KeyUp(key));
    }
    fn tap(&mut self, mods: Mods, key: Key) -> bool {
        let taken = self.down(mods, key);
        self.send(mods, Event::KeyUp(key));
        self.send(NONE, Event::Mods);
        taken
    }
    fn letter(&mut self, letter: char) {
        assert!(self.tap(NONE, Key::Letter(letter)), "{letter}");
    }
    fn undo(&mut self) {
        self.w.undo().unwrap();
        self.s.refresh(&self.w, &no_boxes);
    }
    fn equip(&mut self, name: &str) {
        self.s.equip(block(name));
        self.s.refresh(&self.w, &no_boxes);
    }
    fn look(&mut self, target: DVec3, pitch: f64) {
        let c = &mut self.s.camera;
        (c.target, c.distance, c.yaw, c.pitch) = (target, 10.0, 0.0, pitch);
        self.hover(CENTER);
    }
    fn toasts(&self) -> Vec<&str> {
        self.said
            .iter()
            .filter_map(|a| match a {
                Action::Toast(t) | Action::Warning(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }
    fn sounds(&self) -> Vec<(Id, bool)> {
        let sound = |a: &Action| match a {
            Action::Sound { block, remove } => Some((*block, *remove)),
            _ => None,
        };
        self.said.iter().filter_map(sound).collect()
    }
    fn focus(&self) -> Pos {
        self.s.aim().focus
    }
    fn issue(&self) -> Option<&'static str> {
        self.s.aim().issue
    }
    fn at(&self, x: i32, y: i32, z: i32) -> Id {
        self.w.get(Pos::new(x, y, z))
    }
    fn property(&self, p: Pos, key: &str) -> String {
        property(self.w.get(p), key)
    }
    fn eye(&self) -> DVec3 {
        self.s.camera.view(&self.s.planes).eye
    }
    /// The blocks of the preview, where they would land.
    fn shown(&self) -> Vec<(Pos, Id)> {
        let ghost = self.s.ghost().expect("a preview");
        ghost.cells.iter().map(|c| (c.at + ghost.anchor, c.id)).collect()
    }
}
fn property(id: Id, key: &str) -> String {
    let name = id.resolved().name().to_owned();
    let list = name.split_once('[').map_or("", |(_, l)| l.trim_end_matches(']'));
    list.split(',').find_map(|p| p.strip_prefix(&format!("{key}="))).unwrap_or("").to_owned()
}
fn pos(x: i32, y: i32, z: i32) -> Pos {
    Pos::new(x, y, z)
}
fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}
fn beside(x: f64, y: f64) -> DVec2 {
    CENTER + DVec2::new(x, y)
}
fn stone() -> Id {
    block("stone")
}
fn gold() -> Id {
    block("gold_block")
}

#[test]
fn contact_and_sound() {
    let mut d = Desk::new(Mode::Free);
    d.equip("gold_block");
    d.look(v(0.5, 0.0, 0.5), 0.12);
    d.remove();
    assert_eq!(d.said, [], "erasing nothing stays quiet");
    assert!(d.w.history.is_empty());
    d.press(Right, CENTER);
    assert_eq!(d.sounds(), [(gold(), false)], "heard on the press");
    assert_eq!(d.s.aim().focus, Pos::ZERO, "the depth holds at a grazing angle");
    let last = beside(207.0, 0.0);
    d.pass(0.08);
    d.release(Right, last);
    assert_eq!(d.sounds(), [(gold(), false); 2], "one sound for the merged step, none on release");
    assert_eq!(d.w.history.len(), 1);
    let count = d.w.count as i32;
    assert!(count >= 3);
    assert!((0..count).all(|x| d.at(x, 0, 0) == gold()), "no gaps and no change of depth");
    d.undo();

    // Escape drops the drag and keeps redo.
    d.press(Right, CENTER);
    d.hover(last);
    d.tap(NONE, Key::Escape);
    d.release(Right, last);
    assert!(!d.s.busy() && d.w.active.is_none() && d.w.count == 0);
    assert!(d.w.history.is_empty() && d.w.future.len() == 1);
    assert_eq!(d.toasts(), ["Stroke canceled"]);

    // Another button does not end the stroke.
    d.press(Right, CENTER);
    d.remove();
    assert!(d.s.busy() && !d.s.aim().erasing && d.w.active.is_some() && d.at(0, 0, 0) == gold());
    d.hover(last);
    d.release(Right, CENTER);
    assert_eq!(d.toasts().len(), 1, "going back over the stroke is no obstacle");
    assert_eq!(d.w.count as i32, count);
    d.undo();

    // Leaving the view leaves a gap.
    d.press(Right, CENTER);
    d.send(NONE, Event::Leave);
    d.release(Right, last);
    assert!(d.w.count == 2 && d.at(0, 0, 0) == gold() && d.at(count - 1, 0, 0) == gold());
    d.undo();
    d.press(Right, CENTER);
    d.hover(DVec2::new(-20.0, 300.0));
    d.release(Right, last);
    assert_eq!(d.w.count, 2, "also with a captured pointer outside");
}

#[test]
fn faces_and_sampling() {
    let mut d = Desk::new(Mode::Free);
    d.load(&[(Pos::ZERO, stone())]);
    d.equip("gold_block");
    d.look(v(0.5, 0.5, 1.0), 0.0);
    assert!(d.focus() == Pos::Z && d.s.aim().on_block());
    d.down(SHIFT, Key::Shift);
    assert!(d.s.moving() && !d.s.aim().erasing && d.focus() == Pos::Z, "going down keeps the preview");
    d.send(SHIFT, Event::Press(Right, CENTER));
    d.send(SHIFT, Event::Release(Right, CENTER));
    d.up(Key::Shift);
    assert!(d.at(0, 0, 1) == gold() && d.at(0, 0, 0) == stone());
    d.look(v(0.5, 0.5, 1.0), 0.0);
    d.remove();
    assert!(!d.s.aim().erasing && d.s.tool() == Tool::Build && d.focus().z == 1);
    assert!(d.w.count == 1 && d.at(0, 0, 0) == stone(), "left breaks and the placing preview returns");

    d.letter('P');
    assert_eq!(d.focus(), Pos::ZERO, "another tool looks again at a resting pointer");
    d.click_with(ALT, Left, CENTER);
    assert!(d.s.tool() == Tool::Paint && d.s.settings.selected == stone() && d.w.count == 1);
    assert_eq!(d.toasts(), ["Sampled   ·   Stone"]);
    d.letter('I');
    d.remove();
    assert_eq!(d.s.tool(), Tool::Build, "Pick hands over to Build");

    d.equip("oak_log");
    let shown = d.s.aim().id;
    assert_eq!(property(shown, "axis"), "z");
    d.letter('R');
    assert_eq!(property(d.s.aim().id, "axis"), "x");
    assert_eq!(d.s.aim().id, d.s.settings.selected, "a turned block holds its direction");
    d.equip("oak_log");
    assert_eq!(d.s.aim().id, shown, "a fresh one turns by itself again");
    let preview = d.shown();
    d.place();
    assert!(d.at(0, 0, 1) == shown && d.w.count == 2 && preview == [(Pos::Z, shown)]);
    d.tap(CTRL, Key::Letter('Z'));
    assert!(d.focus().z == 1 && d.w.count == 1, "undo looks again");
    d.equip("oak_log[axis=y]");
    d.place();
    assert_eq!(d.at(0, 0, 1), d.s.settings.selected);
}

#[test]
fn slabs_clip_and_grid() {
    let slab = block("oak_slab");
    let mut d = Desk::new(Mode::Free);
    d.load(&[(Pos::ZERO, stone()), (Pos::Z, slab)]);
    d.equip("oak_slab");
    d.look(v(0.5, 0.75, 1.0), 0.0);
    assert_eq!(d.s.aim().hit.unwrap().cell, Pos::ZERO, "the ray passes above the slab");
    assert!(d.issue().is_some());
    d.place();
    assert_eq!(d.at(0, 0, 1), slab, "a cell in use is protected");
    d.remove();
    assert!(d.at(0, 0, 0).is_air() && d.at(0, 0, 1) == slab, "a blocked placement can still break");
    d.with(|s, cx| s.set_plane(cx, 2, false));
    d.s.planes.set_depth(1);
    d.hover(CENTER);
    let hit = d.s.aim().hit.unwrap();
    assert!(!hit.on_block() && hit.cell == Pos::Z);
    d.remove();
    assert!(d.at(0, 0, 1) == slab && d.w.active.is_none(), "a miss breaks nothing");
    d.click_with(CTRL, Left, CENTER);
    assert_eq!(d.w.count, 0, "Ctrl breaks on the grid");
    d.undo();
    d.with(|s, cx| s.set_plane(cx, 1, false));
    d.undo();

    d.look(v(0.5, 0.5, 1.5), FRAC_PI_2);
    assert!(d.s.aim().hit.unwrap().point.y == 0.5 && d.focus() == Pos::Z);
    assert_eq!(d.s.label(&d.w).unwrap().text, "Merge   ·   Oak Slab");
    d.place();
    assert!(d.property(Pos::Z, "type") == "double" && d.w.count == 2);
    d.equip("gold_block");
    d.s.planes.origin.y = 0;
    d.s.planes.cut = true;
    d.hover(CENTER);
    assert_eq!(d.issue(), Some("Above Clip Y. Press Y to show all layers."));
    d.place();
    assert_ne!(d.at(0, 0, 1), gold(), "Clip Y never turns building into painting");
    d.send(CTRL, Event::Mods);
    assert!(d.s.aim().through && !d.s.aim().on_block() && d.issue().is_none());
    assert_eq!(d.s.label(&d.w).unwrap().text, "Grid   Y 0   ·   Replace Oak Slab");
    assert!(d.s.ghost().unwrap().through);
    d.send(NONE, Event::Mods);
    d.click_with(CTRL, Right, CENTER);
    assert_eq!(d.at(0, 0, 1), gold(), "Ctrl replaces on the grid");
}

#[test]
fn pairs() {
    let mut d = Desk::new(Mode::Free);
    d.load(&[(Pos::Y, stone())]);
    d.equip("oak_door");
    d.look(v(0.5, 0.0, 0.5), FRAC_PI_2);
    d.send(CTRL, Event::Mods);
    assert!(d.issue().is_some(), "the upper half has no room");
    d.click_with(CTRL, Right, CENTER);
    assert!(d.at(0, 0, 0).is_air() && d.w.active.is_none() && d.w.history.is_empty());

    d.load(&[(Pos::ZERO, stone()), (pos(1, 1, 0), stone())]);
    d.equip("red_bed");
    let face = |d: &mut Desk| {
        (d.s.camera.target, d.s.camera.yaw, d.s.camera.pitch) = (v(0.5, 1.0, 0.5), -FRAC_PI_2, 0.98);
        d.s.camera.distance = 10.0;
        d.hover(CENTER);
    };
    face(&mut d);
    assert!(d.focus() == Pos::Y && d.issue().is_some(), "a blocked bed does not turn away");
    assert!(d.s.ghost().is_none());
    d.place();
    assert!(d.w.count == 2 && d.w.active.is_none());
    d.w.put(pos(1, 1, 0), Id::AIR).unwrap();
    d.hover(CENTER);
    let bed = d.shown();
    assert!(bed.len() == 2 && bed.iter().any(|(p, _)| *p == pos(1, 1, 0)), "it follows the camera");
    d.place();
    assert!(bed.iter().all(|(p, id)| d.w.get(*p) == *id), "placed as shown");
    d.remove();
    assert!(d.w.count == 1 && d.at(0, 0, 0) == stone(), "breaking takes both halves");
}

#[test]
fn blocked_cells_and_mirrors() {
    let mut d = Desk::new(Mode::Perspective);
    d.load(&[(Pos::X, stone())]);
    d.equip("gold_block");
    d.look(v(0.5, 0.0, 0.5), FRAC_PI_2);
    d.press(Right, CENTER);
    d.hover(beside(87.0, 0.0));
    d.hover(beside(88.0, 0.0));
    assert!(d.issue().is_some(), "a blocked cell stays marked until the next one");
    d.release(Right, beside(207.0, 0.0));
    assert!(d.at(1, 0, 0) == stone() && d.at(2, 0, 0) == gold() && d.w.history.len() == 1);
    let skipped = "Skipped cells   ·   Occupied. Ctrl + right-click the grid to replace.";
    assert_eq!(d.toasts(), [skipped]);
    d.press(Left, CENTER);
    d.release(Left, beside(207.0, 0.0));
    assert!(d.w.count == 0 && d.w.history.len() == 2, "one stroke breaks the mixed row");
    d.undo();
    assert!(d.at(0, 0, 0) == gold() && d.at(1, 0, 0) == stone() && d.at(2, 0, 0) == gold());
    d.undo();
    d.s.settings.mirror.x = true;
    d.s.settings.mirror.twice.x = 1;
    d.hover(CENTER);
    assert!(d.issue().is_some(), "an occupied mirror image shows before the click");
    d.said.clear();
    d.place();
    assert!(d.sounds().is_empty() && d.w.count == 1 && d.at(1, 0, 0) == stone());
    d.s.settings.mirror.x = false;
    d.press(Right, CENTER);
    d.tap(CTRL, Key::Letter('Z'));
    d.release(Right, CENTER);
    assert!(d.w.active.is_none() && d.w.count == 1 && d.w.history.is_empty());
}

#[test]
fn corners_and_hinges() {
    let (east, west) = (block("spruce_stairs[facing=east]"), block("spruce_stairs[facing=west]"));
    let mut d = Desk::new(Mode::Perspective);
    let floor: Vec<_> = (0..3).map(|x| (pos(x, 0, 0), stone())).collect();
    d.load(&[&floor[..], &[(pos(0, 1, -1), east), (pos(2, 1, -1), west)]].concat());
    let row = |d: &Desk, key: &str| [0, 1, 2].map(|x| d.property(pos(x, 1, 0), key));
    let draw = |d: &mut Desk, length: f64| {
        d.press(Right, CENTER);
        d.release(Right, beside(87.0 * (length - 1.0), 0.0));
    };
    d.equip("oak_stairs");
    d.look(v(0.5, 1.0, 0.5), 1.1);
    draw(&mut d, 3.0);
    assert_eq!(row(&d, "shape"), ["outer_right", "straight", "outer_left"]);
    assert!(d.at(0, 1, -1) == east && d.at(2, 1, -1) == west, "the roof beside stays");
    d.undo();
    d.equip("oak_stairs[shape=inner_left]");
    draw(&mut d, 3.0);
    assert!(row(&d, "shape").iter().all(|s| s == "inner_left"), "a chosen shape stays");
    d.undo();
    d.equip("oak_door");
    d.look(v(0.25, 1.0, 0.5), 1.1);
    draw(&mut d, 2.0);
    assert_eq!(row(&d, "hinge"), ["left", "right", ""]);
    assert_eq!(d.w.count, 9);
    d.undo();
    d.equip("oak_slab");
    d.w.put(Pos::Y, block("oak_slab")).unwrap();
    d.w.put(pos(1, 1, 0), block("oak_slab[type=bottom]")).unwrap();
    d.look(v(0.5, 1.5, 0.5), 1.1);
    draw(&mut d, 3.0);
    assert_eq!(row(&d, "type"), ["double", "double", ""], "slabs join but fill no empty cell");

    d.load(&[(Pos::Y, stone()), (Pos::Z, stone()), (pos(1, 2, 1), stone())]);
    d.equip("lantern");
    d.look(v(0.5, 1.4, 1.0), 0.0);
    draw(&mut d, 2.0);
    let hangs = [0, 1].map(|x| d.property(pos(x, 1, 1), "hanging"));
    assert_eq!(hangs, ["false", "true"], "lanterns stand or hang in every cell of the stroke");
    assert_eq!(d.w.history.len(), 1);
}

#[test]
fn large_brush() {
    for round in [false, true] {
        let mut d = Desk::new(Mode::Perspective);
        d.equip("gold_block");
        d.s.settings.brush = Brush { radius: 4, round };
        d.look(v(0.5, 0.0, 0.5), FRAC_PI_2);
        d.press(Right, CENTER);
        let mut expected = std::collections::BTreeSet::new();
        let mut from = Pos::ZERO;
        let mut end = CENTER;
        for (x, y) in [(227.0, 140.0), (-293.0, -112.0), (0.0, -271.0)] {
            end = beside(x, y);
            d.hover(end);
            for q in line(from, d.focus()).unwrap() {
                let kind = if round { Shape::Sphere } else { Shape::Box };
                expected
                    .extend(shape(Area::at(q).grown(4), kind, false, 1).unwrap().map(|p| (p.x, p.y, p.z)));
            }
            from = d.focus();
        }
        d.release(Right, end);
        assert!(d.w.history.len() == 1 && d.w.count as usize == expected.len());
        assert!(expected.iter().all(|&(x, y, z)| d.at(x, y, z) == gold()));
        d.undo();
        assert_eq!(d.w.count, 0);
    }

    // The largest cube: one slice per step.
    let mut d = Desk::new(Mode::Perspective);
    d.with(|s, cx| s.set_plane(cx, 1, true));
    d.equip("stone");
    d.s.settings.brush.radius = 24;
    (d.s.camera.target, d.s.camera.distance) = (v(0.5, 0.0, 0.5), 100.0);
    d.hover(CENTER);
    let open = |d: &Desk| {
        let cells = &d.s.ghost().unwrap().cells;
        [0, 1, 2, 3, 4, 5].map(|i| cells.iter().filter(|c| c.open & 1 << i != 0).count())
    };
    assert_eq!(open(&d), [49 * 49; 6], "only the outside is open");
    let version = d.s.ghost().unwrap().version;
    d.hover(beside(60.0, 0.0));
    let ghost = d.s.ghost().unwrap();
    assert!(ghost.anchor != Pos::ZERO && ghost.version == version, "moving it builds nothing new");
    d.s.settings.brush.round = true;
    d.hover(CENTER);
    let columns: std::collections::BTreeSet<_> =
        shape(Area::at(Pos::ZERO).grown(24), Shape::Sphere, false, 1).unwrap().map(|p| (p.x, p.z)).collect();
    assert_eq!(open(&d), [columns.len(); 6]);
    d.s.settings.brush.round = false;
    d.with(|s, cx| s.set_plane(cx, 2, true));
    d.s.camera.target = v(0.5, 0.5, 0.0);
    d.s.planes.cut = true;
    d.hover(CENTER);
    assert_eq!(open(&d)[4..], [49 * 25; 2], "the front ends at the clip layer");
    d.s.planes.cut = false;
    d.s.camera.target = v(0.5, 0.0, 0.5);
    d.with(|s, cx| s.set_plane(cx, 1, true));
    d.press(Right, CENTER);
    assert_eq!(d.w.count, 49 * 49 * 49);
    let block_size = 1.0 / d.s.camera.view(&d.s.planes).pixel(100.0);
    for i in 1..=8 {
        d.hover(beside(block_size * f64::from(i), 0.0));
        assert_eq!(d.w.count, 49 * 49 * (49 + i64::from(i)));
    }
    d.release(Right, d.s.pointer().unwrap());
    assert!(d.w.active.is_none() && d.w.history.len() == 1);
    assert_eq!(d.sounds(), [(stone(), false)], "one sound for all of it");
    d.undo();
    assert_eq!(d.w.count, 0);
}

#[test]
fn zoom_holds_the_wall() {
    let mut d = Desk::new(Mode::Perspective);
    d.load(&[(pos(0, 0, 6), stone())]);
    d.look(v(0.5, 0.5, 0.0), 0.0);
    let at = beside(76.0, 35.0);
    d.hover(at);
    let wall = d.s.aim().hit.unwrap();
    assert!(wall.on_block() && wall.point.z == 7.0);
    for i in 0..30 {
        d.send(NONE, Event::Wheel(1.0));
        let now = d.s.aim().hit.unwrap();
        assert!(now.on_block() && now.point.distance(wall.point) < 0.0005);
        assert!(d.eye().z > 7.4);
        assert!(i != 1 || d.s.camera.distance < 2.2);
    }
    // The same with eased notches, however the frames fall.
    let ends = [1.0 / 60.0, 1.0 / 155.0, 0.05].map(|dt: f64| {
        let mut d = Desk::new(Mode::Perspective);
        d.s.settings.reduce_motion = false;
        d.pass(0.0);
        d.load(&[(pos(0, 0, 6), stone())]);
        d.look(v(0.5, 0.5, 0.0), 0.0);
        d.hover(at);
        for _ in 0..4 {
            d.send(NONE, Event::Wheel(1.0));
        }
        assert!(d.s.moving());
        for _ in 0..(0.8 / dt).ceil() as i32 {
            d.pass(dt);
            assert!(d.s.aim().hit.unwrap().point.distance(wall.point) < 0.0005);
        }
        assert!(!d.s.camera.easing());
        (d.s.camera.target, d.s.camera.distance)
    });
    for (target, distance) in ends {
        assert!(target.distance(ends[0].0) < 1e-9 && (distance - ends[0].1).abs() < 1e-9);
    }
}

#[test]
fn shapes_on_every_plane() {
    let mut d = Desk::new(Mode::Perspective);
    d.equip("stone");
    assert!(d.tap(NONE, Key::F(5)) && d.s.camera.free());
    d.tap(NONE, Key::Home);
    d.tap(NONE, Key::Escape);
    assert!(d.s.camera.free(), "Home and Escape keep Free cam");
    let strafe = |d: &mut Desk| {
        d.down(NONE, Key::Right);
        (0..4).for_each(|_| d.pass(0.1));
        d.up(Key::Right);
    };
    d.press(Right, CENTER);
    strafe(&mut d);
    d.release(Right, CENTER);
    let drawn = d.w.count;
    assert!(drawn > 1 && d.w.history.len() == 1, "the brush follows the camera");
    for letter in ['A', 'C', 'V'] {
        d.tap(CTRL, Key::Letter(letter));
    }
    let source = d.focus();
    strafe(&mut d);
    strafe(&mut d);
    let to = Area::sized(d.focus(), d.s.clipboard.size);
    assert!(d.s.tool() == Tool::Paste && d.focus() != source, "so does the paste preview");
    let preview = d.shown();
    d.click_with(NONE, Left, CENTER);
    assert!(d.w.selection == Some(to) && d.w.count == 2 * drawn);
    assert!(preview.iter().all(|(p, id)| d.w.get(*p) == *id));
    d.tap(NONE, Key::Escape);
    assert!(d.s.camera.free() && d.s.tool() == Tool::Build);
    d.tap(NONE, Key::F(5));
    assert_eq!(d.s.camera.mode, Mode::Perspective);
    d.load(&[]);
    assert_eq!(d.s.camera.mode, Mode::Perspective, "another project keeps the camera mode");
    d.equip("stone");
    d.tap(NONE, Key::F(5));
    d.tap(NONE, Key::F(3));
    assert!(d.s.camera.mode == Mode::Orthographic && d.s.planes.axis == 2 && d.s.planes.letter() == 'Z');
    d.tap(NONE, Key::BracketRight);
    d.hover(CENTER);
    let start = d.s.aim().hit.unwrap().cell;
    assert!(start.z == 1 && start.x.abs() <= 1 && start.y.abs() <= 1);
    d.place();
    assert!(d.w.count == 1 && d.w.get(start) == stone() && d.s.aim().on_block());
    d.tap(NONE, Key::BracketLeft);
    assert_eq!(d.s.aim().hit.unwrap().cell.z, 1);
    d.send(CTRL, Event::Mods);
    assert_eq!(d.s.aim().hit.unwrap().cell.z, 0, "Ctrl reaches the plane behind");
    d.with(|s, cx| s.set_plane(cx, 1, false));
    assert!(d.s.aim().hit.is_none(), "a plane seen edge-on");
    d.send(NONE, Event::Mods);
    assert!(d.s.aim().on_block());
    d.undo();

    for (axis, key) in [(0, 4), (1, 2), (2, 3)] {
        d.tap(NONE, Key::F(key));
        d.s.planes.set_depth(0);
        d.place();
        d.tap(NONE, Key::BracketLeft);
        assert!(d.s.aim().on_block());
        d.send(CTRL, Event::Mods);
        let behind = d.s.aim().hit.unwrap().cell;
        assert_eq!(behind[axis], -1);
        d.click_with(CTRL, Right, CENTER);
        assert!(d.w.count == 2 && d.w.get(behind) == stone());
        d.undo();
        d.undo();
        d.s.planes.set_depth(0);
    }

    d.tap(NONE, Key::F(4));
    d.s.planes.set_depth(-7);
    d.letter('U');
    d.s.settings.height = 3;
    d.click_with(NONE, Left, CENTER);
    let end = beside(100.0, 84.0);
    d.hover(end);
    let preview = d.shown();
    let outline = d.s.marks(&d.w).into_iter().find_map(|m| match m.outline {
        Outline::Cells(area) if area.size().x == 3 => Some(area),
        _ => None,
    });
    let area = outline.unwrap();
    assert!(area.lo.x == -7 && area.size().y > 1 && area.size().z > 1);
    d.click_with(NONE, Left, end);
    assert!(d.w.bounds() == area && d.w.count as f64 == area.volume());
    let hidden = area.grown(-1).volume();
    assert!(hidden > 0.0 && preview.len() as f64 == area.volume() - hidden, "only what can be seen");
    assert_eq!(d.w.history.back().unwrap().name, "Shape");
    d.undo();
    d.tap(NONE, Key::F(2));
    d.s.planes.set_depth(1);
    d.letter('Y');
    d.tap(NONE, Key::F(4));
    assert!(d.s.planes.cut && d.s.planes.origin.y == 1 && d.s.planes.depth() == -7);
    d.tap(NONE, Key::F(3));
    assert!(d.s.planes.depth() == 0 && d.s.planes.cut);
}

#[test]
fn cylinder_across() {
    let mut d = Desk::new(Mode::Perspective);
    d.equip("stone");
    d.tap(NONE, Key::F(4));
    d.s.planes.set_depth(-7);
    d.s.camera.target = v(-6.5, 2.5, 2.5);
    d.letter('C');
    d.s.settings.height = 3;
    let pixel = |d: &Desk, p: Pos| d.s.camera.view(&d.s.planes).project(p.as_dvec3() + 0.5).unwrap() - 0.5;
    let (a, b) = (pixel(&d, pos(-7, 0, 0)), pixel(&d, pos(-7, 4, 4)));
    d.click_with(NONE, Left, a);
    assert_eq!(d.s.anchor(), Some(Anchor { cell: pos(-7, 0, 0), erase: false }));
    d.click_with(NONE, Left, b);
    assert!(d.w.count == 63 && d.at(-6, 0, 0).is_air() && d.at(-5, 2, 0) == stone());
    // The alternate action takes the same shape away again.
    d.send(SHIFT, Event::Press(Left, a));
    d.release(Left, a);
    assert!(d.s.anchor().unwrap().erase);
    d.click_with(NONE, Left, b);
    assert_eq!(d.w.count, 0, "the first click decides");
}

#[test]
fn clipped_fill_and_paste() {
    let mut d = Desk::new(Mode::Perspective);
    let mut blocks: Vec<_> = (0..5).map(|y| (pos(0, y, 0), stone())).collect();
    blocks.push((Pos::X, stone()));
    d.load(&blocks);
    d.tap(NONE, Key::F(3));
    d.s.planes.origin.y = 1;
    d.s.planes.cut = true;
    d.s.camera.target = DVec3::splat(0.5);
    d.letter('K');
    d.equip("bricks");
    let bricks = block("bricks");
    let pillar = Area::new(Pos::ZERO, pos(0, 4, 0));
    d.w.selection = Some(pillar);
    d.remove();
    assert_eq!([0, 1, 2].map(|y| d.at(0, y, 0)), [bricks, bricks, stone()]);
    assert!(d.at(1, 0, 0) == stone() && d.w.selection == Some(pillar));
    d.undo();
    d.w.selection = None;
    d.remove();
    assert!(d.w.selection.is_none() && d.at(1, 0, 0) == bricks && d.at(0, 2, 0) == stone());
    d.s.clipboard = std::sync::Arc::new(strata_core::Clip::copy(&d.w, pillar, true).unwrap());
    d.letter('T');
    let steps = d.w.history.len();
    d.click_with(CTRL, Left, beside(100.0, 0.0));
    assert!(d.w.history.len() == steps && d.w.selection.is_none());
    assert_eq!(d.toasts(), ["Paste extends above Clip Y. Press Y to show all layers."]);
}

#[test]
fn half_step_mirrors() {
    let mut d = Desk::new(Mode::Orthographic);
    d.tap(NONE, Key::F(2));
    d.s.camera.target = DVec3::splat(0.5);
    let m = &mut d.s.settings.mirror;
    (m.x, m.z, m.twice) = (true, true, pos(1, 0, -1));
    d.equip("oak_stairs[facing=east,half=top,shape=outer_left]");
    d.hover(CENTER);
    let preview = d.shown();
    assert!(d.w.count == 0 && preview.len() == 4);
    assert!(preview.iter().any(|(p, _)| *p == pos(1, 0, -1)));
    d.place();
    assert!(d.w.count == 4 && d.property(Pos::X, "facing") == "west");
    assert!(preview.iter().all(|(p, id)| d.w.get(*p) == *id), "placed as shown");
    d.undo();
    d.s.settings.mirror.twice = Pos::ZERO;
    d.place();
    assert!(d.w.count == 1 && d.at(0, 0, 0) == d.s.settings.selected, "a middle block comes once");
    d.s.planes.cut = true;
    d.load(&[]);
    assert!(d.s.planes == Default::default() && !d.s.settings.mirror.is_on());
    assert_eq!(d.s.camera.mode, Mode::Orthographic);
}

#[test]
fn saving_and_flying() {
    let mut d = Desk::new(Mode::Perspective);
    d.equip("stone");
    d.with(|s, cx| s.set_plane(cx, 1, true));
    d.s.camera.target = DVec3::splat(0.5);
    d.press(Right, CENTER);
    assert!(d.s.busy() && d.w.active.is_some() && d.w.count == 1);
    assert!(!d.tap(CTRL, Key::Letter('S')), "saving is up to the window, which then keeps the stroke");
    assert!(d.tap(CTRL, Key::Letter('O')) && d.tap(NONE, Key::F(3)), "all other shortcuts wait");
    assert_eq!(d.s.planes.axis, 1);
    d.with(ToolState::finish_stroke);
    assert!(!d.s.busy() && d.w.active.is_none() && d.w.history.len() == 1);
    d.release(Right, CENTER);
    assert_eq!(d.w.history.len(), 1, "the release keeps nothing twice");

    // One stroke while flying.
    d.load(&[(Pos::ZERO, stone())]);
    d.with(|s, cx| s.set_plane(cx, 2, true));
    d.s.camera.target = DVec3::splat(0.5);
    d.tap(NONE, Key::F(5));
    d.s.camera.distance = 10.0;
    d.hover(CENTER);
    d.tap(NONE, Key::Digit(2));
    assert!(d.s.slot == 1 && d.s.settings.selected == d.s.hotbar[1]);
    d.equip("gold_block");
    d.down(NONE, Key::Up);
    d.press(Right, CENTER);
    let end = beside(120.0, 0.0);
    d.hover(end);
    d.release(Right, end);
    assert!(d.s.moving() && d.w.history.len() == 1 && d.w.count > 2 && d.at(0, 0, 1) == gold());
    d.up(Key::Up);
    d.tap(CTRL, Key::Letter('Z'));
    assert!(d.w.count == 1 && d.s.camera.free());
    d.tap(CTRL, Key::Letter('Y'));
    assert_eq!(d.at(0, 0, 1), gold());
    d.letter('E');
    d.remove();
    assert!(d.s.tool() == Tool::Erase && d.at(0, 0, 1).is_air() && d.at(0, 0, 0) == stone());
    d.tap(CTRL, Key::Letter('Z'));
    d.tap(CTRL, Key::Letter('Z'));
    assert_eq!(d.toasts().last(), Some(&"Undid   ·   Build"));
    d.letter('L');
    d.remove();
    assert!(d.s.anchor().is_some());
    d.tap(NONE, Key::Escape);
    assert!(d.s.anchor().is_none() && d.s.camera.free());
    d.letter('B');
    let target = d.s.camera.target;
    d.w.selection = Some(Area::at(Pos::ZERO));
    d.tap(ALT, Key::Right);
    assert!(d.s.camera.target == target && d.w.selection == Some(Area::at(Pos::X)));
    assert!(d.at(1, 0, 0) == stone() && d.w.count == 1, "Alt and arrows move the selection");
}

#[test]
fn looking_and_rising() {
    let mut d = Desk::new(Mode::Perspective);
    d.load(&[(Pos::ZERO, stone())]);
    d.s.camera.target = DVec3::splat(0.5);
    d.s.camera.face(0.0, 0.0);
    for (percent, rate) in [(100, 0.008), (10, 0.0008), (50, 0.004)] {
        d.s.camera.sensitivity = percent;
        d.press(Middle, CENTER);
        assert!(d.s.locks_pointer());
        d.send(NONE, Event::Motion(DVec2::new(100.5, -25.0)));
        d.release(Middle, CENTER);
        let c = d.s.camera;
        assert_eq!(c.target, DVec3::splat(0.5));
        assert!((c.yaw + rate * 100.5).abs() < 1e-9 && (c.pitch + rate * 25.0).abs() < 1e-9);
        d.s.camera.face(0.0, 0.0);
    }
    d.tap(NONE, Key::F(5));
    d.s.camera.distance = 10.0;
    let (eye, before) = (d.eye(), d.s.camera.view(&d.s.planes));
    d.tap(CTRL, Key::Right);
    let now = d.s.camera.view(&d.s.planes);
    assert!(now.eye.distance(eye) < 1e-9 && now.forward.dot(before.right) > 0.0, "Ctrl turns in place");
    let (yaw, pitch) = (d.s.camera.yaw, d.s.camera.pitch);
    d.press(Middle, CENTER);
    d.send(NONE, Event::Motion(DVec2::new(40.0, 20.0)));
    d.release(Middle, CENTER);
    assert!(d.eye().distance(eye) < 1e-9, "Free cam looks around the eye");
    assert!((d.s.camera.yaw - yaw + 0.07).abs() < 1e-9 && (d.s.camera.pitch - pitch - 0.035).abs() < 1e-9);
    d.send(NONE, Event::Wheel(1.0));
    let view = d.s.camera.view(&d.s.planes);
    assert!((view.eye - eye).dot(view.forward) > 0.79);

    let yaw = d.s.camera.yaw;
    d.s.camera.face(yaw, 1.2);
    let view = d.s.camera.view(&d.s.planes);
    let level = v(view.right.z, 0.0, -view.right.x);
    let ways = [
        (Key::Up, level),
        (Key::Letter('W'), level),
        (Key::Left, -view.right),
        (Key::PageDown, -DVec3::Y),
        (Key::PageUp, DVec3::Y),
        (Key::Space, DVec3::Y),
        (Key::Shift, -DVec3::Y),
    ];
    for (key, way) in ways {
        let from = d.eye();
        d.tap(NONE, key);
        let moved = d.eye() - from;
        assert!((moved - way * 8.0 * 0.016).length() < 1e-9, "a tap of {key:?} moves 16 ms");
    }
    assert!(!d.s.moving() && !d.s.steering());
    d.send(ALT, Event::Press(Right, CENTER));
    let low = d.s.camera.target.y;
    d.tap(ALT, Key::Letter('E'));
    d.send(ALT, Event::Release(Right, CENTER));
    assert!(d.s.camera.target.y > low && d.w.count == 1 && d.s.tool() == Tool::Build);

    // Flight outlives a turn of the view but not the focus.
    d.down(NONE, Key::Right);
    d.click_with(NONE, Middle, CENTER);
    let target = d.s.camera.target;
    d.pass(0.01);
    assert_ne!(d.s.camera.target, target);
    d.send(NONE, Event::FocusLost);
    assert!(!d.s.moving());
    d.up(Key::Right);

    // A rise ends with the turn, and the key that is still down takes no other tool.
    d.press(Middle, CENTER);
    d.down(NONE, Key::Letter('E'));
    d.release(Middle, CENTER);
    let target = d.s.camera.target;
    d.send(NONE, Event::KeyDown { key: Key::Letter('E'), repeat: true });
    d.pass(0.05);
    assert!(d.s.camera.target == target && d.s.tool() == Tool::Build);
    d.up(Key::Letter('E'));

    d.w.selection = Some(Area::at(Pos::ZERO));
    d.down(NONE, Key::Up);
    d.tap(NONE, Key::Escape);
    assert!(d.s.camera.free() && d.w.selection.is_none());
    d.w.selection = Some(Area::at(Pos::ZERO));
    d.tap(NONE, Key::F(5));
    d.send(NONE, Event::KeyDown { key: Key::Up, repeat: true });
    d.up(Key::Up);
    assert!(d.s.camera.mode == Mode::Perspective && d.w.selection == Some(Area::at(Pos::ZERO)));
    assert!(d.w.history.is_empty() && d.w.count == 1);
    d.tap(NONE, Key::Right);
    assert!(d.w.selection == Some(Area::at(Pos::X)) && d.at(1, 0, 0) == stone());
}

#[test]
fn first_views_and_speed() {
    let mut d = Desk::new(Mode::Free);
    d.hover(CENTER);
    let hit = d.s.aim().hit.unwrap();
    assert!(hit.cell == Pos::ZERO && hit.point.distance(d.eye()) < 14.5);
    assert!(d.eye().y > 8.0, "from above, where blocks do not hide what is behind them");
    d.load(&[(Pos::ZERO, stone())]);
    d.hover(CENTER);
    let hit = d.s.aim().hit.unwrap();
    assert!(hit.on_block() && hit.point.distance(d.eye()) < 5.5, "a small build opens within reach");
    d.letter('P');
    d.down(NONE, Key::Letter('Q'));
    assert!(d.s.aim().erasing && !d.s.moving());
    d.up(Key::Letter('Q'));
    assert!(!d.s.aim().erasing);
    assert!(!d.tap(CTRL, Key::Letter('Q')), "quitting is for the window");

    d.load(&[]);
    d.s.camera.speed = 12;
    let target = d.s.camera.target;
    d.send(CTRL, Event::Wheel(0.5));
    assert_eq!(d.s.camera.speed, 12);
    d.send(CTRL, Event::Wheel(0.5));
    assert!(d.s.camera.target == target && d.s.camera.speed == 13);
    d.send(CTRL, Event::Wheel(-1.0));
    for distance in [5.0, 250.0] {
        d.s.camera.distance = distance;
        let from = d.s.camera.target;
        d.down(NONE, Key::Letter('W'));
        d.down(NONE, Key::Space);
        (0..5).for_each(|_| d.pass(0.05));
        d.up(Key::Space);
        d.up(Key::Letter('W'));
        let to = d.s.camera.target;
        assert!((to.distance(from) - 3.0).abs() < 1e-6 && to.y > from.y, "12 blocks a second");
    }
    d.load(&[]);
    assert!(d.s.camera.free() && d.s.camera.speed == 12);
}

#[test]
fn reviews() {
    let hidden = Area::at(Pos::Y);
    let mut d = Desk::new(Mode::Perspective);
    d.load(&[(Pos::ZERO, stone()), (Pos::Y, gold())]);
    d.w.selection = Some(Area::at(Pos::ZERO));
    d.tap(CTRL, Key::Letter('C'));
    d.w.selection = Some(hidden);
    d.s.planes.cut = true;
    d.verdict = Verdict::Discard;
    d.tap(CTRL, Key::Letter('X'));
    assert!(d.asked == 1 && d.s.clipboard.world.get(Pos::ZERO) == stone());
    assert!(d.at(0, 1, 0) == gold() && d.w.history.is_empty(), "nothing changed");
    // A question takes its time. Meanwhile nothing else happens.
    d.verdict = Verdict::Wait;
    d.tap(CTRL, Key::Letter('X'));
    assert!(d.s.waiting() && strata_edit::hidden_changes(&d.w, 0) == 1);
    assert!(d.tap(NONE, Key::Letter('E')) && d.s.tool() == Tool::Build);
    let (s, w) = (&mut d.s, &mut d.w);
    s.settle(w, true);
    assert!(d.s.clipboard.world.get(Pos::ZERO) == gold() && d.at(0, 1, 0).is_air());
    assert_eq!(d.w.history.back().unwrap().name, "Cut");
    d.undo();
    assert!(d.at(0, 1, 0) == gold() && d.w.count == 2);
}

/// A floor of planks from -4 to 4 by -3 to 3, seen from above its middle.
fn planks() -> Desk {
    let mut d = Desk::new(Mode::Free);
    d.s.settings.reduce_motion = false;
    d.pass(0.0);
    let mut blocks = Vec::new();
    for x in -4..=4 {
        blocks.extend((-3..=3).map(|z| (pos(x, 0, z), block("spruce_planks"))));
    }
    d.load(&blocks);
    d
}
/// The middle of a place in the build, on the screen.
fn seen(d: &Desk, x: f64, y: f64, z: f64) -> DVec2 {
    d.s.camera.view(&d.s.planes).project(v(x, y, z)).expect("in view")
}
fn outlined(d: &Desk) -> Vec<Pos> {
    let cell = |m: &strata_edit::Mark| match m.outline {
        Outline::Block(p, _) => p,
        Outline::Cells(area) => area.lo,
        other => panic!("{other:?}"),
    };
    d.s.marks(&d.w).iter().map(cell).collect()
}

#[test]
fn after_a_click_only_the_new_block_shows() {
    let mut d = planks();
    d.equip("oak_stairs");
    d.look(v(0.5, 1.0, 0.5), 0.6);
    let plan = d.s.aim().plan.cells.clone();
    assert!(outlined(&d) == [plan[0].0] && d.s.strength() == 1.0, "a single outline");
    d.place();
    assert!(plan.len() == 1 && d.w.get(plan[0].0) == plan[0].1);
    assert!(d.s.moving() && d.s.ghost().is_none() && d.s.label(&d.w).is_none());
    assert_eq!(outlined(&d), [plan[0].0], "the new block flashes");
    (0..3).for_each(|_| d.pass(0.06));
    assert!(!d.s.moving() && d.s.ghost().is_none() && outlined(&d).is_empty());
    d.hover(beside(2.0, 1.0));
    assert!(d.s.ghost().is_none(), "a slip of the hand");
    // On the same height the next one is there at once.
    d.hover(seen(&d, 2.5, 1.0, 0.5));
    assert!(d.focus() == pos(2, 1, 0) && d.s.strength() == 1.0 && !d.shown().is_empty());
    assert_eq!(outlined(&d), [pos(2, 1, 0)]);
    // Breaking leaves a hole and nothing in it.
    d.press(Left, seen(&d, 2.5, 1.0, 0.5));
    d.release(Left, seen(&d, 2.5, 1.0, 0.5));
    assert!(d.at(2, 0, 0).is_air() && d.s.ghost().is_none());
    d.hover(seen(&d, 3.5, 1.0, 1.5));
    assert!(d.focus() == pos(3, 1, 1) && d.s.strength() == 1.0, "nor does the floor blink");
}
/// The pointer rests after a click, but the view or what a click does moves on.
#[test]
fn the_preview_returns_without_the_mouse() {
    let fly = |d: &mut Desk| {
        d.down(NONE, Key::Letter('D'));
        d.pass(0.2);
        d.up(Key::Letter('D'));
    };
    let turn = |d: &mut Desk| {
        d.press(Middle, CENTER);
        d.send(NONE, Event::Motion(DVec2::new(60.0, 0.0)));
        d.release(Middle, CENTER);
    };
    let plane = |d: &mut Desk| assert!(d.tap(NONE, Key::BracketRight));
    let brush = |d: &mut Desk| d.s.settings.brush.radius = 1;
    let mirror = |d: &mut Desk| d.s.settings.mirror.x = true;
    for (what, act) in [
        ("flight", &fly as &dyn Fn(&mut Desk)),
        ("a turn", &turn),
        ("the work plane", &plane),
        ("the brush", &brush),
        ("a mirror", &mirror),
    ] {
        let mut d = planks();
        d.equip("gold_block");
        d.look(v(0.5, 1.0, 0.5), 0.6);
        d.place();
        (0..3).for_each(|_| d.pass(0.1));
        assert!(d.s.ghost().is_none() && !d.s.moving());
        act(&mut d);
        (0..3).for_each(|_| d.pass(0.1));
        assert!(d.s.ghost().is_some() && d.s.strength() == 1.0, "{what}");
    }
}

/// On its way over other blocks the preview does not hop up and down with them.
#[test]
fn another_height_fades_in() {
    let mut d = Desk::new(Mode::Free);
    d.s.settings.reduce_motion = false;
    d.load(&(-6..=6).map(|x| (pos(x, 0, 0), stone())).collect::<Vec<_>>());
    d.equip("gold_block");
    d.look(v(0.5, 0.0, 0.5), 0.6);
    d.hover(seen(&d, 0.5, 0.0, 2.5));
    assert!(d.focus() == pos(0, 0, 2) && d.s.strength() == 1.0);
    d.hover(seen(&d, 0.5, 0.5, 1.0));
    assert!(d.focus() == pos(0, 0, 1) && d.s.strength() == 1.0, "the side is on the same height");
    let top = seen(&d, 0.5, 1.0, 0.5);
    d.hover(top);
    assert!(d.focus() == pos(0, 1, 0) && d.s.ghost().is_none() && outlined(&d).is_empty());
    d.pass(0.08);
    assert!(d.s.moving() && d.s.ghost().is_none(), "just passing");
    d.hover(seen(&d, 0.5, 0.0, -2.5));
    assert!(d.focus() == pos(0, 0, -3) && d.s.ghost().is_none());
    d.hover(top);
    (0..3).for_each(|_| d.pass(0.05));
    assert!(d.s.ghost().is_some() && d.s.strength() < 1.0 && outlined(&d) == [pos(0, 1, 0)]);
    (0..2).for_each(|_| d.pass(0.05));
    assert!(d.s.strength() == 1.0 && !d.s.moving());
    d.hover(seen(&d, 3.5, 1.0, 0.5));
    assert!(d.focus() == pos(3, 1, 0) && d.s.strength() == 1.0, "along the row it stays");
    // It does so at once for those who want no motion.
    d.s.settings.reduce_motion = true;
    d.hover(seen(&d, 0.5, 0.0, 2.5));
    assert!(d.focus() == pos(0, 0, 2) && d.s.strength() == 1.0 && !d.s.moving());
}

/// Everything a trace of inputs leaves behind.
type Outcome = (Vec<(Pos, Id)>, usize, DVec3, f64, f64, f64, Vec<Action>);
/// Play inputs with exact times back at some frame rate.
fn replay(trace: &[(f64, Mods, Event)], rate: f64) -> Outcome {
    let mut d = Desk::new(Mode::Free);
    d.s.settings.reduce_motion = false;
    d.pass(0.0);
    d.load(&[(pos(2, 0, 0), stone()), (pos(3, 0, 1), stone())]);
    d.equip("gold_block");
    d.look(v(0.5, 0.0, 0.5), 0.5);
    // Whole nanoseconds, as a clock counts them.
    let (mut now, mut frame) = (0u64, 0u64);
    let end = 2_000_000_000u64;
    let mut inputs = trace.iter().peekable();
    while now < end {
        frame += 1;
        let next = ((frame as f64 / rate * 1e9) as u64).min(end);
        while let Some((at, mods, event)) = inputs.next_if(|(at, ..)| (*at * 1e9) as u64 <= next) {
            let at = (*at * 1e9) as u64;
            d.pass((at - now) as f64 * 1e-9);
            now = at;
            d.send(*mods, *event);
        }
        d.pass((next - now) as f64 * 1e-9);
        now = next;
    }
    let mut cells = Vec::new();
    d.w.visit(d.w.bounds(), |p, id| cells.push((p, id)));
    cells.sort_by_key(|(p, _)| (p.y, p.z, p.x));
    let c = d.s.camera;
    (cells, d.w.history.len(), c.target, c.yaw, c.pitch, c.distance, d.said)
}

#[test]
fn frame_rate_changes_nothing() {
    let key = |key, repeat| Event::KeyDown { key, repeat };
    let w = Key::Letter('W');
    let mut trace = vec![
        (0.010, NONE, Event::Press(Right, CENTER)),
        (0.012, NONE, key(w, false)),
        (0.200, NONE, key(Key::Letter('D'), false)),
        (0.433, NONE, Event::KeyUp(w)),
        (0.500, NONE, Event::Wheel(-2.0)),
        (0.731, NONE, Event::KeyUp(Key::Letter('D'))),
        (0.900, NONE, Event::Release(Right, beside(200.0, 40.0))),
        (0.950, NONE, Event::Press(Middle, CENTER)),
        (1.200, NONE, key(Key::Letter('E'), false)),
        (1.400, NONE, Event::KeyUp(Key::Letter('E'))),
        (1.450, NONE, Event::Release(Middle, CENTER)),
        (1.500, NONE, Event::Press(Right, CENTER)),
        (1.501, NONE, Event::Wheel(1.0)),
        (1.700, NONE, Event::Release(Right, beside(-60.0, 0.0))),
        (1.750, NONE, key(Key::Space, false)),
        (1.752, NONE, Event::KeyUp(Key::Space)),
    ];
    // A mouse at 1000 Hz.
    for i in 0..400 {
        let t = 0.05 + f64::from(i) * 0.001;
        trace.push((t, NONE, Event::Move(beside(0.5 * f64::from(i), 0.1 * f64::from(i)))));
    }
    for i in 0..300 {
        trace.push((0.96 + f64::from(i) * 0.001, NONE, Event::Motion(DVec2::new(0.7, -0.2))));
    }
    trace.sort_by(|a, b| a.0.total_cmp(&b.0));
    let expected = replay(&trace, 1000.0);
    assert!(expected.0.len() > 10 && expected.1 == 2);
    for rate in [30.0, 60.0, 144.0, 155.0, 240.0] {
        assert_eq!(replay(&trace, rate), expected, "at {rate} Hz");
    }
}

#[test]
fn selection_commands() {
    let mut d = Desk::new(Mode::Perspective);
    d.load(&[(Pos::ZERO, stone()), (Pos::X, block("oak_stairs[facing=east]"))]);
    d.letter('V');
    d.letter('G');
    d.tap(CTRL, Key::Letter('V'));
    d.tap(CTRL, Key::Letter('Y'));
    let expected = ["Select a region first  ·  V", "Copy a selection first", "Nothing to redo"];
    assert_eq!(d.toasts(), expected);
    d.said.clear();
    d.tap(CTRL, Key::Letter('A'));
    assert_eq!(d.w.selection, Some(Area::new(Pos::ZERO, Pos::X)));
    d.tap(CTRL, Key::Letter('C'));
    assert_eq!(d.toasts(), ["2 blocks copied"]);
    d.letter('R');
    assert_eq!(d.w.selection, Some(Area::new(Pos::ZERO, Pos::Z)), "it turns on the spot");
    assert_eq!(d.property(Pos::Z, "facing"), "south");
    d.tap(NONE, Key::PageUp);
    assert_eq!(d.property(pos(0, 1, 1), "facing"), "south");
    d.with(|s, cx| s.move_selection(cx, IVec3::splat(i32::MAX)));
    assert_eq!(d.toasts().last(), Some(&"Destination is outside the coordinate limits"));
    d.tap(NONE, Key::Delete);
    assert_eq!(d.w.count, 0);
    d.tap(CTRL, Key::Letter('X'));
    assert_eq!(d.toasts().last(), Some(&"Nothing to cut"));
    d.w.selection = Some(Area::new(Pos::ZERO, Pos::splat(3)));
    d.with(|s, cx| s.fill_selection(cx, true));
    assert_eq!(d.w.count, 56, "walls, floor and roof");
    let names: Vec<_> = d.w.history.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["Transform", "Move", "Delete", "Fill"]);
    // Two clicks select, the third starts again.
    d.load(&[(Pos::ZERO, stone())]);
    d.letter('V');
    d.look(v(0.5, 0.5, 0.5), FRAC_PI_2);
    d.remove();
    d.click_with(NONE, Left, beside(60.0, 0.0));
    assert!(d.w.selection.is_some_and(|s| s.lo == Pos::ZERO) && d.s.anchor().is_none());
}

#[test]
fn labels_and_gizmo() {
    let mut d = Desk::new(Mode::Perspective);
    d.hover(CENTER);
    let text = |d: &Desk| d.s.label(&d.w).map(|l| l.text);
    assert_eq!(text(&d).unwrap(), "Right-click to place   ·   Grass Block");
    d.s.settings.brush.radius = 2;
    d.hover(CENTER);
    assert_eq!(text(&d).unwrap(), "5 × 5 × 5");
    d.s.planes.cut = true;
    d.hover(CENTER);
    assert_eq!(text(&d).unwrap(), "5 × 5 × 5   ·   Clipped at Y 0");
    let gizmo = d.s.gizmo();
    d.hover(gizmo.tips[1]);
    assert_eq!(text(&d).unwrap(), "Top   ·   XZ   ·   F2");
    assert!(d.s.aim().hit.is_none() && d.s.ghost().is_none());
    d.click_with(NONE, Right, gizmo.tips[1]);
    assert_eq!(d.toasts(), ["No surface here. Align a workplane with F2, F3 or F4."]);
    d.click_with(NONE, Left, gizmo.tips[1]);
    assert!(d.s.camera.mode == Mode::Orthographic && d.w.count == 0);
    // The label stays inside the view and never covers the block.
    d.s.settings.brush.radius = 0;
    for at in [CENTER, DVec2::ZERO, DVec2::new(800.0, 600.0), DVec2::new(0.0, 600.0)] {
        d.hover(at);
        let size = DVec2::new(180.0, 29.0);
        let place = d.s.label_place(size).unwrap();
        assert!(place.x >= 10.0 && place.y >= 72.0 && place.x + size.x <= 791.0 && place.y + size.y <= 601.0);
    }
}

#[test]
fn furniture() {
    use strata_core::Tag;
    let mut d = Desk::new(Mode::Perspective);
    let floor: Vec<_> = (-3..=3).flat_map(|x| (-3..=3).map(move |z| (pos(x, 0, z), stone()))).collect();
    d.load(&floor);
    let stand = Tag::map([
        ("id", Tag::from("minecraft:armor_stand")),
        ("Pos", Tag::list(vec![Tag::Double(0.5), Tag::Double(1.0), Tag::Double(0.5)])),
    ]);
    std::sync::Arc::make_mut(&mut d.w.entities).push(stand);
    d.look(v(0.5, 2.0, 0.5), 0.5);
    d.letter('J');
    assert_eq!(d.s.aim().object, Some(0));
    d.click_with(NONE, Left, beside(3.0, 0.0));
    assert!(matches!(d.said[..], [Action::Inspect { object: Some(0), .. }]) && d.w.history.is_empty());
    d.press(Left, CENTER);
    d.hover(beside(160.0, 0.0));
    let Gesture::Move(m) = d.s.gesture() else { panic!("not moving") };
    assert!(m.by.x >= 1 && m.by.y == 0 && m.problem().is_none());
    let by = m.by;
    let label = format!("Move   {}, {}, {}", by.x, by.y, by.z);
    assert_eq!(d.s.label(&d.w).unwrap().text, label);
    d.release(Left, beside(160.0, 0.0));
    assert_eq!(d.w.history.back().unwrap().name, "Move furnishing");
    assert_eq!(strata_core::objects::entity_cell(&d.w.entities[0]), Some(pos(by.x, 1, by.z)));
    d.undo();
    // Straight up it would hang in the air.
    d.send(SHIFT, Event::Press(Left, CENTER));
    d.hover(beside(0.0, -150.0));
    let Gesture::Move(m) = d.s.gesture() else { panic!("not moving") };
    assert!(m.by.y > 0 && m.problem().is_some());
    d.release(Left, beside(0.0, -150.0));
    assert!(d.toasts().last().unwrap().starts_with("Missing support at"));
    assert!(d.w.history.is_empty());
}

/// Place, paint or break one cell on the grid, seen from above.
fn put(d: &mut Desk, tool: Tool, p: Pos, name: &str) {
    d.with(|s, cx| s.set_plane(cx, 1, true));
    d.s.planes.set_depth(p.y);
    (d.s.camera.target, d.s.camera.distance) = (p.as_dvec3() + 0.5, 10.0);
    d.letter(tool.letter());
    if tool != Tool::Erase {
        d.equip(name);
    }
    d.hover(CENTER);
    d.click_with(CTRL, if tool == Tool::Build { Right } else { Left }, CENTER);
    d.s.planes.cut = false;
}

#[test]
fn other_halves() {
    use Tool::{Build, Erase, Paint};
    let mut d = Desk::new(Mode::Orthographic);
    let (lower, upper, foot) = (Pos::ZERO, Pos::Y, -Pos::X);
    let door = "oak_door[facing=west,hinge=right]";
    put(&mut d, Build, lower, door);
    assert_eq!(d.w.count, 2);
    assert_eq!(["half", "hinge", "facing"].map(|k| d.property(upper, k)), ["upper", "right", "west"]);
    d.s.planes.cut = true;
    put(&mut d, Erase, lower, "");
    assert_eq!(d.w.count, 2, "half of the door is above Clip Y");
    put(&mut d, Erase, upper, "");
    assert_eq!(d.w.count, 0, "both halves go from the top");
    d.undo();
    assert_eq!(d.w.count, 2);
    d.undo();
    put(&mut d, Build, upper, "stone");
    put(&mut d, Build, lower, door);
    assert!(d.w.count == 1 && d.at(0, 1, 0) == stone(), "never one half alone");
    put(&mut d, Erase, upper, "");
    d.s.planes.cut = true;
    put(&mut d, Build, lower, door);
    assert_eq!(d.w.count, 0);
    d.s.settings.pair = false;
    put(&mut d, Build, lower, door);
    assert_eq!(d.w.count, 1, "unless asked for");
    put(&mut d, Erase, lower, "");
    d.s.settings.pair = true;
    let head = "red_bed[part=head,facing=east]";
    put(&mut d, Build, lower, head);
    assert!(d.w.count == 2 && d.property(foot, "part") == "foot" && d.property(foot, "facing") == "east");
    put(&mut d, Erase, foot, "");
    assert_eq!(d.w.count, 0);
    d.w.put(foot, stone()).unwrap();
    d.w.put(lower, block(head)).unwrap();
    put(&mut d, Erase, lower, "");
    assert!(d.w.count == 1 && d.w.get(foot) == stone(), "a neighbor that is no half stays");

    put(&mut d, Build, lower, "oak_stairs[half=top,facing=west,waterlogged=true]");
    put(&mut d, Paint, lower, "spruce_stairs");
    assert!(d.at(0, 0, 0).base().ends_with("spruce_stairs"));
    assert_eq!(["half", "facing", "waterlogged"].map(|k| d.property(lower, k)), ["top", "west", "true"]);
    d.s.settings.preserve_paint = false;
    put(&mut d, Paint, lower, "oak_stairs");
    assert_eq!(d.at(0, 0, 0), block("oak_stairs"));
}

#[test]
fn joints() {
    let mut d = Desk::new(Mode::Orthographic);
    d.equip("oak_fence");
    let (middle, end) = (pos(15, 0, 0), pos(16, 0, 0));
    d.with(|s, cx| s.set_plane(cx, 1, true));
    (d.s.camera.target, d.s.camera.distance) = (v(15.5, 0.5, 0.5), 10.0);
    d.letter('L');
    let pixel = |d: &Desk, p: Pos| d.s.camera.view(&d.s.planes).project(p.as_dvec3() + 0.5).unwrap() - 0.5;
    let ends = [pixel(&d, pos(14, 0, 0)), pixel(&d, end)];
    d.click_with(NONE, Left, ends[0]);
    d.hover(ends[1]);
    let preview = d.shown();
    d.click_with(NONE, Left, ends[1]);
    assert!(preview.len() == 3 && preview.iter().all(|(p, id)| d.w.get(*p) == *id), "joined as shown");
    let east = |d: &Desk| d.property(middle, "east");
    assert!(d.property(middle, "west") == "true" && east(&d) == "true");
    d.w.selection = Some(Area::at(end));
    d.tap(NONE, Key::Delete);
    assert!(d.w.get(end).is_air() && east(&d) == "false", "across sections too");
    d.undo();
    assert!(!d.w.get(end).is_air() && east(&d) == "true");
    for (name, joins) in [
        ("nether_brick_fence", "false"),
        ("oak_fence_gate", "true"),
        ("oak_fence_gate[facing=east]", "false"),
        ("oak_slab", "false"),
        ("oak_slab[type=double]", "true"),
    ] {
        put(&mut d, Tool::Build, end, name);
        assert_eq!(east(&d), joins, "{name}");
    }

    d.load(&[]);
    d.w.selection = Some(Area::new(Pos::ZERO, pos(2, 0, 0)));
    d.equip("brick_wall");
    d.with(|s, cx| s.fill_selection(cx, false));
    assert!(d.property(Pos::X, "west") == "low" && d.property(Pos::X, "up") == "false");
    put(&mut d, Tool::Build, pos(1, 1, 0), "stone");
    assert_eq!(d.property(Pos::X, "east"), "tall", "a wall under a full block");
    put(&mut d, Tool::Build, pos(3, 0, 0), "copper_bars");
    assert!(d.property(pos(2, 0, 0), "east") == "low" && d.property(pos(3, 0, 0), "west") == "true");
    let mut pane = Pattern { size: Pos::ONE, ..Pattern::default() };
    pane.blocks.insert(Pos::ZERO, block("glass_pane"));
    d.with(|s, cx| s.apply(cx, "Paste", |w| pane.stamp(w, pos(4, 0, 0), Default::default())));
    assert!(d.property(pos(4, 0, 0), "west") == "true" && d.property(pos(3, 0, 0), "east") == "true");
    d.s.settings.connect = false;
    put(&mut d, Tool::Build, pos(5, 0, 0), "glass_pane");
    assert_eq!(d.property(pos(5, 0, 0), "west"), "false");
}

#[test]
fn on_a_site() {
    use strata_core::survey::{attach_survey, protect_area};
    let mut terrain = World::default();
    for p in shape(Area::new(pos(-4, -3, -4), pos(4, -1, 4)), Shape::Box, false, 1).unwrap() {
        terrain.put(p, block("dirt")).unwrap();
    }
    let mut d = Desk::new(Mode::Perspective);
    attach_survey(&mut d.w, &terrain, terrain.bounds().lo, 0).unwrap();
    protect_area(&mut d.w, Area::at(pos(2, 0, 0)), true).unwrap();
    assert!(d.s.survey().is_none());
    d.s.open(&mut d.w, &no_boxes);
    d.equip("stone");
    d.look(v(0.5, 0.0, 0.5), FRAC_PI_2);
    assert!(d.s.aim().on_block() && d.focus() == Pos::ZERO, "it stands on the site");
    let steps = d.w.history.len();
    d.press(Right, CENTER);
    d.release(Right, beside(87.0 * 3.0, 0.0));
    assert_eq!([0, 1, 2, 3].map(|x| d.at(x, 0, 0).is_air()), [false, false, true, false]);
    d.undo();
    assert_eq!(d.w.history.len(), steps);

    // Breaking the site clears it cell by cell, and a stroke never digs deeper.
    let site = |d: &Desk, p: Pos| strata_core::survey::site_block(&d.w, d.s.survey().map(|s| &**s), p);
    d.press(Left, CENTER);
    d.hover(beside(87.0, 0.0));
    d.release(Left, CENTER);
    let gone = |d: &Desk, y: i32| [0, 1].map(|x| site(d, pos(x, y, 0)).is_air());
    assert!(gone(&d, -1) == [true; 2] && gone(&d, -2) == [false; 2]);
    assert!(d.w.count == 0 && d.w.intent.regions.len() == 2, "one region for every stamp");
    d.undo();
    assert_eq!(gone(&d, -1), [false; 2]);

    // Protection counts even while the site is hidden.
    d.look(v(2.5, 0.0, 0.5), FRAC_PI_2);
    assert_eq!(d.issue(), Some("This cell is protected"));
    d.letter('K');
    assert_eq!(d.issue(), Some("Choose a design block to fill"));
    d.letter('B');
    d.s.settings.show_site = false;
    d.hover(CENTER);
    assert!(!d.s.aim().on_block());
    assert_eq!(d.issue(), Some("This cell is protected"));
}

#[test]
fn long_jumps() {
    let mut d = Desk::new(Mode::Orthographic);
    d.tap(NONE, Key::F(2));
    d.equip("stone");
    (d.s.camera.target, d.s.camera.distance) = (DVec3::splat(0.5), 2000.0);
    let block_size = 1.0 / d.s.camera.view(&d.s.planes).pixel(2000.0);
    d.press(Right, CENTER);
    d.hover(beside(block_size * 511.0, 0.0));
    assert_eq!(d.w.count, 512);
    d.release(Right, beside(-block_size, 0.0));
    assert!(d.w.count == 513 && d.at(-1, 0, 0) == stone(), "only the end of a long jump");
    let note = "Skipped cells   ·   Long jump skipped. Use Line for spans of 512 blocks or more.";
    assert_eq!(d.toasts(), [note]);
}
/// A floor with one hole, seen from above at an angle.
fn floor(mode: Mode) -> Desk {
    let mut d = Desk::new(mode);
    let cells: Vec<_> = Area::new(pos(-20, 0, -20), pos(20, 0, 20)).cells().map(|p| (p, stone())).collect();
    d.load(&cells);
    d.equip("gold_block");
    d.look(v(0.5, 1.0, 0.5), 0.9);
    d
}
#[test]
fn steering_hides_the_preview_and_keeps_the_keys() {
    let mut d = floor(Mode::Perspective);
    assert!(d.s.ghost().is_some());
    for button in [Middle, Right] {
        let mods = if button == Right { ALT } else { NONE };
        d.send(mods, Event::Press(button, CENTER));
        assert!(d.s.steering() && d.s.ghost().is_none(), "nothing is placed while the view turns");
        d.send(NONE, Event::Motion(DVec2::new(40.0, 0.0)));
        assert!(d.s.ghost().is_none() && d.s.label(&d.w).is_none());
        for key in ['F', 'N', 'M', 'B', 'V', 'R', 'G', 'Y'].map(Key::Letter) {
            assert!(d.tap(NONE, key), "{key:?} waits until the turn is over");
        }
        for key in [Key::Home, Key::Delete, Key::BracketLeft, Key::Escape, Key::Digit(3)] {
            assert!(d.tap(NONE, key), "{key:?} waits until the turn is over");
        }
        assert!(!d.tap(CTRL, Key::Letter('S')), "saving works at any time");
        d.release(button, CENTER);
        assert!(d.s.ghost().is_some() && d.s.tool() == Tool::Build && !d.s.planes.cut);
    }
}
#[test]
fn a_grabbed_point_stays_under_the_pointer_while_the_wheel_glides() {
    for mode in [Mode::Perspective, Mode::Orthographic] {
        let mut d = floor(mode);
        d.s.settings.reduce_motion = false;
        d.pass(0.001);
        d.send(NONE, Event::Wheel(6.0));
        d.pass(0.01);
        assert!(d.s.camera.easing());
        // On the plane through the target, where the scale of a pan is exact.
        let grabbed = |d: &Desk, at: DVec2| {
            let view = d.s.camera.view(&d.s.planes);
            let ray = view.ray(at);
            let t = (d.s.camera.target - ray.origin).dot(view.forward) / ray.dir.dot(view.forward);
            ray.origin + ray.dir * t
        };
        d.send(CTRL, Event::Press(Middle, CENTER));
        for step in 1..=10 {
            let (from, to) = (beside(f64::from(step - 1) * 11.0, 0.0), beside(f64::from(step) * 11.0, 0.0));
            let before = grabbed(&d, from);
            d.send(CTRL, Event::Move(to));
            let after = d.s.camera.view(&d.s.planes).project(before).unwrap();
            assert!(after.distance(to) < 1.0, "{mode:?}: {after} under {to}");
        }
    }
}
#[test]
fn an_open_question_keeps_the_edit_whole() {
    let mut d = floor(Mode::Perspective);
    d.verdict = Verdict::Wait;
    d.place();
    assert!(d.s.waiting() && d.w.active.is_some());
    let count = d.w.count;
    d.with(|s, cx| s.undo(cx.world, false));
    d.with(|s, cx| s.apply(cx, "Other", |w| w.put(Pos::ZERO, Id::AIR)));
    d.with(|s, cx| s.fill_selection(cx, false));
    d.with(|s, cx| s.set_plane(cx, 0, true));
    d.with(|s, cx| s.finish_stroke(cx));
    d.with(|s, cx| s.choose_tool(cx.world, Tool::Paint));
    assert!(d.s.waiting() && d.w.active.is_some() && d.w.count == count, "still the same edit");
    // What happens to the mouse and the keys meanwhile counts afterwards.
    d.send(CTRL, Event::Move(beside(90.0, 20.0)));
    d.with(|s, cx| s.settle(cx.world, false));
    assert!(d.w.count == count - 1 && d.w.active.is_none() && d.w.history.is_empty());
    assert_eq!(d.s.pointer(), Some(beside(90.0, 20.0)));
    assert!(d.s.aim().through);
}

/// Draw from one place in the build to another, with a hand that shakes by so many pixels.
fn drag(d: &mut Desk, button: Button, from: DVec3, to: DVec3, shake: f64) {
    const STEPS: i32 = 90;
    let view = d.s.camera.view(&d.s.planes);
    let at = |i: i32| {
        let p = view.project(from.lerp(to, f64::from(i) / f64::from(STEPS))).expect("in view");
        let i = f64::from(i);
        p + DVec2::new((i * 0.37).sin(), (i * 0.23).sin()) * (shake * (i / 6.0).min(1.0))
    };
    d.hover(at(0));
    d.press(button, at(0));
    for i in 1..=STEPS {
        d.hover(at(i));
        d.pass(0.007);
    }
    d.release(button, at(STEPS));
}
/// Blocks in rows along X from 0 to 12, and the camera at an angle to them.
fn rows(cells: &[(i32, i32)], (yaw, pitch): (f64, f64)) -> Desk {
    let mut d = Desk::new(Mode::Free);
    let blocks: Vec<_> =
        cells.iter().flat_map(|(y, z)| (0..=12).map(|x| (pos(x, *y, *z), stone()))).collect();
    d.load(&blocks);
    d.s.camera.target = v(6.0, 0.0, 0.0);
    (d.s.camera.distance, d.s.camera.yaw, d.s.camera.pitch) = (16.0, yaw, pitch);
    d.equip("gold_block");
    d
}
fn golden(d: &Desk) -> Vec<Pos> {
    let mut found = Vec::new();
    d.w.visit(d.w.bounds(), |p, id| found.extend((id == gold()).then_some(p)));
    found
}
const ANGLES: [(f64, f64); 4] = [(0.58, 0.44), (0.0, 0.33), (0.58, 0.8), (-0.4, 0.3)];

#[test]
fn a_shaky_hand_keeps_the_height() {
    for angle in ANGLES {
        for shake in [0.0, 6.0, 12.0, 20.0] {
            // A second row, drawn along the side of the first.
            let mut d = rows(&[(0, 0)], angle);
            drag(&mut d, Right, v(0.5, 0.5, 1.0), v(12.5, 0.5, 1.0), shake);
            let new = golden(&d);
            assert!(new.iter().all(|p| p.y == 0 && p.z > 0), "{angle:?} {shake}: {new:?}");
            let beside = new.iter().filter(|p| p.z == 1).count();
            assert!(shake > 12.0 || beside >= 12, "{angle:?} {shake}: {new:?}");
            assert!(shake > 6.0 || new.len() == 13, "{angle:?} {shake}: {new:?}");
            assert_eq!(d.toasts(), Vec::<&str>::new());
            // The front row of a floor comes off again, and nothing else.
            let mut d = rows(&[(0, 0), (0, -1), (0, -2)], angle);
            drag(&mut d, Left, v(0.5, 0.5, 1.0), v(12.5, 0.5, 1.0), shake.min(6.0));
            assert!((0..=12).all(|x| d.at(x, 0, 0).is_air()) && d.w.count == 26, "{angle:?} {shake}");
            // Along the foot of a wall.
            let mut d = rows(&[(0, 0), (1, 0), (2, 0)], angle);
            drag(&mut d, Right, v(0.5, 0.5, 1.0), v(12.5, 0.5, 1.0), shake.min(12.0));
            let new = golden(&d);
            assert!(new.iter().all(|p| p.y == 0 && p.z == 1), "{angle:?} {shake}: {new:?}");
            // A shaking hand may stop a block early or late.
            assert!(new.len().abs_diff(13) <= usize::from(shake > 6.0), "{angle:?} {shake}: {new:?}");
        }
    }
}
/// Erase and Paint, from the front of a floor over its top.
#[test]
fn inward_the_row_under_the_pointer_goes() {
    let deep: Vec<_> = (-9..=0).map(|z| (0, z)).collect();
    for angle in [(0.0, 0.4), (0.3, 0.44), (-0.4, 0.8)] {
        for part in [0.1, 0.5, 0.9] {
            for tool in [Tool::Erase, Tool::Paint] {
                let mut d = rows(&deep, angle);
                d.with(|s, cx| s.choose_tool(cx.world, tool));
                let at = seen(&d, 6.5, part, 1.0);
                d.hover(at);
                d.press(Left, at);
                for i in 1..=60 {
                    let z = 1.0 - f64::from(i) * 0.1;
                    d.hover(seen(&d, 6.5, 1.0, z));
                    let Gesture::Stroke(stroke) = d.s.gesture() else { panic!("{tool:?} stopped") };
                    // It leaves a row a little late, as every stroke along a side does.
                    let (row, slip) = (f64::from(stroke.at.z), 0.45);
                    let near = (row - slip..=row + 1.0 + slip).contains(&z);
                    assert!(
                        near && stroke.at.x == 6 && stroke.at.y == 0,
                        "{angle:?} {part} {z}: {}",
                        stroke.at
                    );
                }
                // A flick over the horizon ends it, and does not come back over the floor.
                let (before, high) = (d.w.clone(), DVec2::new(790.0, 5.0));
                let low = d.s.camera.view(&d.s.planes).ray(high).dir.y < 0.0;
                d.hover(high);
                d.release(Left, high);
                assert!(low || d.w.chunks == before.chunks, "{tool:?} {angle:?} {part}");
            }
        }
    }
}
/// From low above the ground the next row is only a few pixels away.
#[test]
fn a_low_view_keeps_the_row() {
    for angle in [(0.0, 0.06), (0.58, 0.1), (-0.4, 0.15)] {
        for shake in [0.0, 6.0, 12.0] {
            let mut d = rows(&[(0, 0)], angle);
            drag(&mut d, Right, v(0.5, 0.5, 1.0), v(12.5, 0.5, 1.0), shake);
            let new = golden(&d);
            assert!(new.iter().all(|p| p.y == 0 && p.z == 1), "{angle:?} {shake}: {new:?}");
            assert!(new.len().abs_diff(13) <= 1, "{angle:?} {shake}: {new:?}");
        }
    }
}
#[test]
fn the_edge_of_a_floor_widens_and_a_wall_climbs() {
    for angle in ANGLES {
        let mut d = rows(&[(0, 0)], angle);
        drag(&mut d, Right, v(6.5, 0.5, 1.0), v(6.5, 0.5, 4.5), 0.0);
        assert_eq!(golden(&d), (1..=4).map(|z| pos(6, 0, z)).collect::<Vec<_>>(), "{angle:?}");
        let mut d = rows(&[(0, 0), (1, 0), (2, 0)], angle);
        drag(&mut d, Right, v(6.5, 0.5, 1.0), v(6.5, 2.5, 1.0), 0.0);
        assert_eq!(golden(&d), (0..=2).map(|y| pos(6, y, 1)).collect::<Vec<_>>(), "{angle:?}");
    }
    // So does one that fills its cells only in part, while a flower on a floor is no wall.
    for (name, top) in [("oak_leaves", 2), ("glass_pane", 2), ("oak_fence", 2), ("stone", 0)] {
        let mut d = rows(&[(0, 0), (1, 0), (2, 0)], ANGLES[0]);
        let flower = if name == "stone" { "poppy" } else { name };
        for p in Area::new(pos(0, 0, 0), pos(12, 2, 0)).cells() {
            let id = [name, flower, if name == "stone" { "air" } else { name }][p.y as usize];
            d.w.put(p, block(id)).unwrap();
        }
        let from = if name == "stone" || name == "oak_leaves" { 1.0 } else { 0.6 };
        drag(&mut d, Right, v(6.5, 0.5, from), v(6.5, 2.5, from), 0.0);
        assert_eq!(golden(&d).iter().map(|p| p.y).max(), Some(top), "{name}: {:?}", golden(&d));
    }
    // Clip Y hides the rest of the wall, so its lowest layer is a floor.
    let mut d = rows(&[(0, 0), (1, 0), (2, 0)], ANGLES[0]);
    d.s.planes.cut = true;
    drag(&mut d, Right, v(6.5, 0.5, 1.0), v(6.5, 0.5, 3.5), 0.0);
    assert_eq!(golden(&d), (1..=3).map(|z| pos(6, 0, z)).collect::<Vec<_>>());
}
