//! Walking and flying through the build, and what a ray from the eye rests on.

use glam::{DVec3, Vec3};
use strata_core::collision::{CUBE, Solid, collision};
use strata_core::connect::Site;
use strata_core::{Area, DIRS, Id, Pos, legal};

const RADIUS: f64 = 0.3;
const HEIGHT: f64 = 1.8;
const CROUCHED: f64 = 1.5;
const STEP: f64 = 0.6;
/// Touching a wall is not standing in it.
const TOUCH: f64 = 0.00001;
const GRAVITY: f64 = 30.0;
/// Reaches 1.22 blocks, enough for one block and not for a fence.
const JUMP: f64 = 8.575;
const TERMINAL: f64 = -64.0;
/// How far the player can break and place.
pub const REACH: f64 = 5.5;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    lo: DVec3,
    hi: DVec3,
}
impl Bounds {
    fn placed(solid: &Solid, p: Pos) -> Self {
        Self { lo: p.as_dvec3() + solid.lo.as_dvec3(), hi: p.as_dvec3() + solid.hi.as_dvec3() }
    }
    fn body(feet: DVec3, crouching: bool) -> Self {
        let height = if crouching { CROUCHED } else { HEIGHT };
        Self { lo: feet - DVec3::new(RADIUS, 0.0, RADIUS), hi: feet + DVec3::new(RADIUS, height, RADIUS) }
    }
    fn overlaps(&self, b: &Self) -> bool {
        (self.hi.min(b.hi) - self.lo.max(b.lo)).cmpgt(DVec3::splat(TOUCH)).all()
    }
    /// Solid boxes inside, looking half a cell lower for fences and walls.
    fn obstacles(&self, at: Site, mut each: impl FnMut(Bounds)) {
        let lo = (self.lo - DVec3::Y * 0.5).floor().as_ivec3();
        for p in Area::new(lo, self.hi.floor().as_ivec3()).cells() {
            for solid in collision(at(p)) {
                let b = Self::placed(solid, p);
                if self.overlaps(&b) {
                    each(b);
                }
            }
        }
    }
}

/// What the player asks for during a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Direction in the world. Its height is ignored and it never counts for more than 1.
    pub wish: Vec3,
    /// Also climbs a ladder, and rises in flight.
    pub jump: bool,
    /// Also holds on to a ladder, and descends in flight.
    pub sneak: bool,
    pub sprint: bool,
}
impl Input {
    /// `ahead` and `right` are 1, 0 or -1 for the movement keys. Looking up or down does not slow walking.
    pub fn toward(yaw: f32, ahead: f32, right: f32) -> Vec3 {
        let (sin, cos) = yaw.sin_cos();
        Vec3::new(right * cos - ahead * sin, 0.0, -right * sin - ahead * cos)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// The middle of the soles.
    pub feet: DVec3,
    /// Blocks per second.
    pub velocity: DVec3,
    pub flying: bool,
    pub grounded: bool,
    pub crouching: bool,
    /// Height of the temporary floor.
    pub floor: Option<i32>,
}
impl Default for Player {
    fn default() -> Self {
        Self {
            feet: DVec3::ZERO,
            velocity: DVec3::ZERO,
            flying: true,
            grounded: false,
            crouching: false,
            floor: None,
        }
    }
}

/// Speed and distance after `t` seconds of approaching a wanted speed. Exact, so
/// the result does not depend on how time was cut into frames.
fn approach(speed: f64, wanted: f64, rate: f64, t: f64) -> (f64, f64) {
    let gap = (speed - wanted) * (-rate * t).exp();
    // Come to a full stop, so a view at rest knows that nothing moves.
    let gap = if gap.abs() < 1e-5 { 0.0 } else { gap };
    (wanted + gap, wanted * t + (speed - wanted - gap) / rate)
}

impl Player {
    /// Height of the eye above the feet, standing.
    pub const EYE: f64 = 1.62;

    /// Start with the eye at a point, lifted out of blocks. When a column is too
    /// tall for that, start in flight above `top`, the highest cell of the build.
    pub fn spawn(eye: DVec3, flying: bool, floor: Option<i32>, top: i32, at: Site) -> Self {
        let feet = eye - DVec3::Y * Self::EYE;
        let mut player = Self { feet, flying, floor, ..Self::default() };
        if !player.recover(at) {
            player.feet.y = f64::from(top) + 2.0;
            player.flying = true;
        }
        player
    }

    pub fn eye(&self) -> DVec3 {
        self.feet + DVec3::Y * if self.crouching { 1.27 } else { Self::EYE }
    }
    /// Whether a block at `p` would be inside the player.
    pub fn overlaps(&self, p: Pos, id: Id) -> bool {
        let body = Bounds::body(self.feet, self.crouching);
        collision(id).iter().any(|s| body.overlaps(&Bounds::placed(s, p)))
    }

    /// How far the body gets along one axis, and the highest obstacle on the way
    /// above the feet. Tests the whole swept volume, so nothing thin is skipped.
    fn sweep(&self, at: Site, feet: DVec3, axis: usize, mut distance: f64) -> (f64, f64) {
        let body = Bounds::body(feet, self.crouching);
        let mut area = body;
        if distance < 0.0 {
            area.lo[axis] += distance;
        } else {
            area.hi[axis] += distance;
        }
        if let (1, Some(floor)) = (axis, self.floor) {
            distance = distance.max(f64::from(floor) - feet.y);
        }
        let mut rise = 0f64;
        area.obstacles(at, |b| {
            rise = rise.max(b.hi.y - feet.y);
            distance = if distance > 0.0 {
                distance.min((b.lo[axis] - body.hi[axis]).max(0.0))
            } else {
                distance.max((b.hi[axis] - body.lo[axis]).min(0.0))
            };
        });
        (distance, rise)
    }
    fn free(&self, at: Site, feet: DVec3, axis: usize, distance: f64) -> bool {
        self.sweep(at, feet, axis, distance).0 == distance
    }
    fn touches_ground(&self, at: Site) -> bool {
        !self.flying && self.velocity.y <= 0.0 && !self.free(at, self.feet, 1, -0.01)
    }

    /// Lift the player out of blocks that undo or an edit put there. False when
    /// 128 steps up are not enough; the player then stays where it was.
    pub fn recover(&mut self, at: Site) -> bool {
        let mut p = self.feet;
        if let Some(floor) = self.floor {
            p.y = p.y.max(floor.into());
        }
        for _ in 0..128 {
            let mut y = p.y;
            Bounds::body(p, self.crouching).obstacles(at, |b| y = y.max(b.hi.y));
            if y == p.y {
                if p != self.feet {
                    self.velocity = DVec3::ZERO;
                    self.feet = p;
                }
                self.grounded = self.touches_ground(at);
                return true;
            }
            p.y = y;
        }
        false
    }

    /// Move for `seconds` of real time. Short pieces keep stairs, ladders and
    /// edges exact on a slow frame. A landing grips the ground for one piece, so
    /// they must be short for a series of jumps to go equally far at 60 and 240 Hz.
    pub fn step(&mut self, seconds: f64, input: Input, at: Site) {
        // The cap only matters after the computer slept.
        let seconds = seconds.min(5.0);
        if seconds.is_nan() || seconds <= 0.0 {
            return;
        }
        let wish = input.wish.as_dvec3().with_y(0.0);
        let wish = if wish.is_finite() { wish / wish.length().max(1.0) } else { DVec3::ZERO };
        let pieces = (seconds * 480.0).ceil().max(1.0);
        for _ in 0..pieces as usize {
            self.advance(seconds / pieces, wish, input, at);
        }
    }
    fn advance(&mut self, dt: f64, wish: DVec3, input: Input, at: Site) {
        self.grounded = self.touches_ground(at);
        if input.sneak && !self.flying {
            self.crouching = true;
        } else if self.crouching && self.free(at, self.feet, 1, HEIGHT - CROUCHED) {
            self.crouching = false;
        }
        let speed = match () {
            _ if self.flying => {
                if input.sprint {
                    17.0
                } else {
                    9.0
                }
            }
            _ if self.crouching => 1.4,
            _ if input.sprint => 5.6,
            _ => 4.3,
        };
        let rate = match () {
            _ if self.flying => 15.0,
            _ if self.grounded => 28.0,
            _ => 7.2,
        };
        let climb = self.climb(wish, input, at);
        let rise = match climb {
            _ if self.flying => {
                let wanted = 6.0 * (f64::from(input.jump) - f64::from(input.sneak));
                let (vy, dy) = approach(self.velocity.y, wanted, rate, dt);
                self.velocity.y = vy;
                dy
            }
            Some(climb) => {
                self.velocity.y = climb;
                climb * dt
            }
            None => {
                if self.grounded && input.jump {
                    self.velocity.y = JUMP;
                }
                let before = self.velocity.y;
                self.velocity.y = (before - GRAVITY * dt).max(TERMINAL);
                (before + self.velocity.y) * 0.5 * dt
            }
        };
        let (moved, _) = self.sweep(at, self.feet, 1, rise);
        if moved != rise {
            self.velocity.y = 0.0;
        }
        self.feet.y += moved;
        self.grounded = self.touches_ground(at);
        for axis in [0, 2] {
            let (v, distance) = approach(self.velocity[axis], wish[axis] * speed, rate, dt);
            self.velocity[axis] = v;
            if distance != 0.0 {
                self.walk(axis, distance, at);
            }
        }
    }
    /// Vertical speed on a ladder. Jumping or pushing against its wall climbs.
    fn climb(&self, wish: DVec3, input: Input, at: Site) -> Option<f64> {
        let id = at((self.feet + DVec3::Y * TOUCH).floor().as_ivec3());
        if id.base() != "minecraft:ladder" {
            return None;
        }
        let facing = match id.prop("facing") {
            "east" => DIRS[0],
            "west" => DIRS[1],
            "south" => DIRS[4],
            _ => DIRS[5],
        };
        let up = input.jump || wish.dot(facing.as_dvec3()) < -0.5;
        Some(match () {
            _ if input.sneak => 0.0,
            _ if up => 3.0,
            _ => -2.0,
        })
    }
    /// Move along one level axis, up a low step if there is one. Each axis on its
    /// own lets the player slide along walls.
    fn walk(&mut self, axis: usize, wanted: f64, at: Site) {
        let (mut actual, rise) = self.sweep(at, self.feet, axis, wanted);
        let mut next = self.feet;
        next[axis] += actual;
        if self.grounded && rise > 0.0 && rise <= STEP && self.free(at, self.feet, 1, rise) {
            // Lift by exactly the step, so a crouched player fits into a gap of
            // one and a half blocks above a slab.
            let mut raised = self.feet;
            raised.y += rise;
            let (across, _) = self.sweep(at, raised, axis, wanted);
            if across.abs() > actual.abs() {
                raised[axis] += across;
                raised.y += self.sweep(at, raised, 1, -rise).0;
                (actual, next) = (across, raised);
            }
        }
        if self.grounded && self.crouching && self.free(at, next, 1, -STEP) {
            self.velocity[axis] = 0.0;
            return;
        }
        self.feet = next;
        if actual != wanted {
            self.velocity[axis] = 0.0;
        }
    }
}

/// The spot on a block that a ray rests on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub cell: Pos,
    /// Points out of the face that was hit.
    pub normal: Pos,
    /// Lies exactly on the face.
    pub point: DVec3,
    /// The box that was hit, one step of a stair for example.
    pub lo: DVec3,
    pub hi: DVec3,
    pub id: Id,
    /// Length of the ray, in units of its direction.
    pub distance: f64,
}

/// Follow a ray to the visible surface of one block. `pick` holds the boxes of its
/// model, `Model::pick`; without any the collision shape counts, and a plant fills
/// its cell. A hit shortens `reach`, so the next block only wins when it is nearer.
pub fn aim_at_block(
    origin: DVec3,
    dir: DVec3,
    cell: Pos,
    id: Id,
    pick: &[(Vec3, Vec3)],
    reach: &mut f64,
) -> Option<Aim> {
    if id.is_air() {
        return None;
    }
    let mut best = None;
    let mut test = |lo: Vec3, hi: Vec3| {
        // Walls stop movement above the post, but do not own the air above it.
        let (lo, hi) = (lo.as_dvec3(), hi.as_dvec3().min(DVec3::ONE));
        let Some((enter, side)) = enter(origin - cell.as_dvec3(), dir, lo, hi) else { return };
        if enter > *reach {
            return;
        }
        let up = dir[side] < 0.0;
        let mut normal = Pos::ZERO;
        normal[side] = if up { 1 } else { -1 };
        let mut point = origin + dir * enter;
        point[side] = f64::from(cell[side]) + if up { hi[side] } else { lo[side] };
        let place = cell.as_dvec3();
        best = Some(Aim { cell, normal, point, lo: place + lo, hi: place + hi, id, distance: enter });
        *reach = enter;
    };
    let solids = collision(id);
    if !pick.is_empty() {
        pick.iter().for_each(|(lo, hi)| test(*lo, *hi));
    } else if solids.is_empty() {
        test(CUBE.lo, CUBE.hi);
    } else {
        solids.iter().for_each(|s| test(s.lo, s.hi));
    }
    best
}
/// What the crosshair rests on within `reach`: the nearest block, or the temporary
/// floor seen from above, which has no `id`. `block` aims at one cell, usually
/// through `aim_at_block`.
pub fn aim_in_reach(
    origin: DVec3,
    dir: DVec3,
    mut reach: f64,
    floor: Option<i32>,
    block: &mut dyn FnMut(Pos, &mut f64) -> Option<Aim>,
) -> Option<Aim> {
    let mut best = None;
    if let (Some(floor), true) = (floor, dir.y < -0.0001) {
        let distance = (f64::from(floor) - origin.y) / dir.y;
        let point = (origin + dir * distance).with_y(floor.into());
        let cell = point.floor().as_ivec3().with_y(floor - 1);
        if (0.0..=reach).contains(&distance) && legal(cell + DIRS[2]) {
            let lo = cell.as_dvec3();
            best = Some(Aim { cell, normal: DIRS[2], point, lo, hi: lo + 1.0, id: Id::AIR, distance });
            reach = distance;
        }
    }
    let end = origin + dir * reach;
    for p in Area::new(origin.floor().as_ivec3(), end.floor().as_ivec3()).cells() {
        best = block(p, &mut reach).or(best);
    }
    best
}
/// Where a ray enters a box from outside, and through which axis.
fn enter(origin: DVec3, dir: DVec3, lo: DVec3, hi: DVec3) -> Option<(f64, usize)> {
    let (mut enter, mut exit, mut side) = (f64::NEG_INFINITY, f64::INFINITY, None);
    for axis in 0..3 {
        if dir[axis].abs() < 1e-8 {
            if origin[axis] < lo[axis] || origin[axis] >= hi[axis] {
                return None;
            }
            continue;
        }
        let a = (lo[axis] - origin[axis]) / dir[axis];
        let b = (hi[axis] - origin[axis]) / dir[axis];
        if a.min(b) > enter {
            (enter, side) = (a.min(b), Some(axis));
        }
        exit = exit.min(a.max(b));
    }
    side.filter(|_| enter >= 0.0 && enter < exit).map(|side| (enter, side))
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Map, block};

    const EAST: Vec3 = Vec3::X;
    const SOUTH: Vec3 = Vec3::Z;
    const STILL: Vec3 = Vec3::ZERO;

    /// A player on a small piece of ground.
    struct Scene {
        blocks: Map<Id>,
        player: Player,
    }
    impl Scene {
        fn new(blocks: &[([i32; 3], &str)]) -> Self {
            let feet = DVec3::new(0.5, 0.0, 0.5);
            let player = Player { feet, flying: false, floor: Some(0), ..Player::default() };
            let mut scene = Self { blocks: Map::default(), player };
            blocks.iter().for_each(|(p, name)| scene.put(*p, name));
            scene
        }
        fn put(&mut self, p: [i32; 3], name: &str) {
            self.blocks.insert(Pos::from_array(p), block(name));
        }
        fn step(&mut self, seconds: f64, input: Input) {
            self.player.step(seconds, input, &|p| self.blocks.get(&p).copied().unwrap_or_default());
        }
        fn recover(&mut self) -> bool {
            self.player.recover(&|p| self.blocks.get(&p).copied().unwrap_or_default())
        }
        fn x(&self) -> f64 {
            self.player.feet.x
        }
        fn y(&self) -> f64 {
            self.player.feet.y
        }
    }
    fn go(wish: Vec3) -> Input {
        Input { wish, ..Input::default() }
    }
    fn jump(wish: Vec3) -> Input {
        Input { jump: true, ..go(wish) }
    }
    fn sneak(wish: Vec3) -> Input {
        Input { sneak: true, ..go(wish) }
    }
    fn sprint(wish: Vec3) -> Input {
        Input { sprint: true, ..go(wish) }
    }
    #[track_caller]
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 0.001, "{a} is not {b}");
    }

    #[test]
    fn jumps_and_lands_on_a_blank_floor() {
        let mut s = Scene::new(&[]);
        s.player.floor = Some(17);
        assert!(s.recover());
        near(s.player.eye().y, 18.62);
        s.step(0.28, jump(STILL));
        assert!(s.y() > 18.2 && s.y() < 18.25 && !s.player.grounded, "{}", s.y());
        s.step(0.7, go(STILL));
        assert!(s.player.grounded);
        assert_eq!((s.y(), s.player.velocity), (17.0, DVec3::ZERO));
    }
    #[test]
    fn speeds() {
        let after = |input: Input, flying: bool| {
            let mut s = Scene::new(&[]);
            s.player.flying = flying;
            s.step(1.0, input);
            (s.player.feet - DVec3::new(0.5, 0.0, 0.5)).length()
        };
        let walked = after(go(EAST), false);
        assert!((4.1..4.3).contains(&walked), "{walked}");
        near(after(go(EAST + SOUTH), false), walked);
        near(after(go(EAST * 9.0), false), walked);
        assert!((5.3..5.6).contains(&after(sprint(EAST), false)));
        assert!((1.3..1.4).contains(&after(sneak(EAST), false)));
        assert!((8.2..9.0).contains(&after(go(EAST), true)));
        assert!((15.7..17.0).contains(&after(sprint(EAST), true)));
        near(after(go(EAST * f32::NAN), false), 0.0);
        assert!(Input::toward(0.0, 1.0, 0.0).distance(-SOUTH) < 1e-6, "yaw 0 looks north");
        assert!(Input::toward(0.0, 0.0, 1.0).distance(EAST) < 1e-6);
        assert!(Input::toward(std::f32::consts::FRAC_PI_2, 1.0, 0.0).distance(-EAST) < 1e-6);
    }
    #[test]
    fn the_frame_rate_does_not_matter() {
        // Run, jump onto a block, climb stairs, stop, then take off and descend.
        let script = [
            (0.30, sprint(EAST)),
            (0.10, jump(EAST)),
            (0.90, go(EAST)),
            (0.80, go(EAST + SOUTH * 0.2)),
            (0.40, go(STILL)),
            (0.50, jump(SOUTH)),
            (0.70, sneak(EAST)),
        ];
        let run = |frame: &dyn Fn(usize) -> f64| {
            let mut s = Scene::new(&[
                ([3, 0, 0], "stone"),
                ([5, 0, 0], "oak_stairs[facing=east]"),
                ([6, 0, 0], "stone"),
                ([6, 1, 0], "oak_slab"),
            ]);
            let (mut path, mut n) = (vec![s.player.feet], 0);
            for (part, (seconds, input)) in script.into_iter().enumerate() {
                s.player.flying = part >= 5;
                let mut left: f64 = seconds;
                while left > 1e-9 {
                    let dt = frame(n).min(left);
                    s.step(dt, input);
                    (left, n) = (left - dt, n + 1);
                }
                path.push(s.player.feet);
            }
            path
        };
        let reference = run(&|_| 1.0 / 1000.0);
        assert_eq!(reference[3].y, 1.5, "over the block and up the stairs");
        let length: f64 = reference.windows(2).map(|p| p[0].distance(p[1])).sum();
        let mut rates: Vec<(String, Vec<DVec3>)> = [60.0, 75.0, 120.0, 144.0, 155.0, 165.0, 240.0]
            .map(|hz| (format!("{hz} Hz"), run(&|_| 1.0 / hz)))
            .into();
        rates.push(("uneven frames".into(), run(&|n| [0.004, 0.021, 0.007, 0.05, 0.0001][n % 5])));
        for (name, path) in rates {
            for (a, b) in path.iter().zip(&reference) {
                assert!(a.distance(*b) < length * 0.01, "{name}: {a} is not {b}");
            }
        }
    }
    #[test]
    fn flight() {
        let mut s = Scene::new(&[([0, 4, 0], "stone")]);
        s.player.flying = true;
        s.step(1.0, jump(STILL));
        near(s.y(), 2.2);
        assert_eq!(s.player.velocity.y, 0.0, "stops under a ceiling");
        s.step(0.5, go(STILL));
        near(s.y(), 2.2);
        s.step(0.6, sneak(STILL));
        near(s.y(), 0.0);
        assert!(!s.player.crouching);
        s.put([4, 0, 0], "glass_pane[north=true,south=true]");
        s.step(1.0, sprint(EAST));
        near(s.x(), 4.1375);
    }
    #[test]
    fn walls_and_jumps() {
        let mut s = Scene::new(&[([0, 0, 1], "short_grass"), ([0, 1, 2], "wall_torch")]);
        (0..5).for_each(|z| s.put([1, 0, z], "stone"));
        s.step(1.0, go(EAST + SOUTH));
        near(s.x(), 0.7);
        assert!(s.player.feet.z > 3.0, "slides along a wall through grass and torches");

        let mut s = Scene::new(&[([1, 0, 0], "stone")]);
        s.step(0.3, go(EAST));
        near(s.x(), 0.7);
        assert!(!s.player.overlaps(Pos::X, block("stone")));
        s.step(0.55, jump(EAST));
        assert!(s.x() > 1.0 && s.y() >= 1.0, "jumps onto a full block");

        let mut s = Scene::new(&[([1, 0, 0], "oak_fence")]);
        s.step(0.6, jump(EAST));
        assert!(s.x() < 1.1, "a fence is taller than a jump");

        let mut s = Scene::new(&[([1, 0, 0], "oak_door[facing=east]")]);
        s.step(0.5, go(EAST));
        near(s.x(), 0.7);
        s.put([1, 0, 0], "oak_door[facing=east,open=true]");
        s.step(0.5, go(EAST));
        assert!(s.x() > 2.0, "walks through an open door");
    }
    #[test]
    fn steps_and_stairs() {
        let mut s = Scene::new(&[([1, 0, 0], "oak_slab")]);
        s.step(0.22, go(EAST));
        near(s.y(), 0.5);
        assert!(!s.player.overlaps(Pos::X, block("oak_slab")));
        assert!(s.player.overlaps(Pos::X, block("oak_slab[type=double]")));

        let stair = "oak_stairs[facing=east]";
        let mut s = Scene::new(&[([1, 0, 0], stair), ([2, 1, 0], stair)]);
        s.step(0.54, go(EAST));
        near(s.y(), 2.0);

        let mut s = Scene::new(&[([1, 0, 0], "oak_slab"), ([1, 2, 0], "stone")]);
        s.step(0.5, go(EAST));
        near(s.x(), 0.7);
        s.step(0.6, sneak(EAST));
        s.step(0.1, go(STILL));
        assert!(s.player.crouching && s.x() > 1.0, "stays low under a ceiling");
        near(s.player.eye().y, 1.77);
        s.step(1.0, go(EAST));
        assert!(!s.player.crouching);
        near(s.y(), 0.0);
    }
    #[test]
    fn edges_and_negative_cells() {
        let mut s = Scene::new(&[([0, -1, 0], "stone")]);
        s.player.floor = None;
        s.step(1.0, sneak(-EAST));
        assert!(s.player.grounded && s.x() < -0.25 && s.x() > -0.3, "{}", s.x());
        s.put([-2, -4, 0], "stone");
        s.step(0.3, go(-EAST));
        assert!(!s.player.grounded && s.y() < -1.0);
        s.step(0.25, go(STILL));
        near(s.y(), -3.0);
    }
    #[test]
    fn far_from_the_center() {
        let mut s = Scene::new(&[([29_999_990, 0, 0], "stone")]);
        s.player.feet.x = 29_999_987.5;
        for _ in 0..240 {
            s.step(1.0 / 240.0, go(EAST));
        }
        near(s.x(), 29_999_989.7);
    }
    #[test]
    fn a_series_of_jumps_goes_equally_far() {
        let far = |hz: i32| {
            let mut s = Scene::new(&[]);
            (0..hz).for_each(|_| s.step(1.0 / f64::from(hz), Input { sprint: true, ..jump(EAST) }));
            s.x() - 0.5
        };
        let slow = far(60);
        for hz in [72, 75, 90, 100, 120, 144, 155, 165, 200, 240] {
            assert!((far(hz) / slow - 1.0).abs() < 0.002, "{hz} Hz: {} and {slow}", far(hz));
        }
    }
    #[test]
    fn ladders() {
        let mut s = Scene::new(&[]);
        (0..3).for_each(|y| s.put([0, y, 0], "ladder[facing=east]"));
        s.step(0.5, go(-EAST));
        near(s.y(), 1.5);
        s.step(0.5, sneak(STILL));
        near(s.y(), 1.5);
        s.step(0.25, go(STILL));
        near(s.y(), 1.0);
        s.step(0.6, jump(STILL));
        assert!(s.y() > 2.5);
        // A climb can end a rounding error below the floor it leads to, with the next ladder there.
        for under in [0.0, 1e-15, 1e-9] {
            let mut s = Scene::new(&[([0, 0, 0], "stone"), ([0, 1, 0], "ladder[facing=east]")]);
            s.player.feet.y = 1.0 - under;
            s.step(0.1, go(-EAST));
            near(s.y(), 1.3);
        }
    }
    #[test]
    fn recovers_from_blocks_that_come_back() {
        let mut s = Scene::new(&[([0, 0, 0], "stone"), ([0, 1, 0], "oak_slab")]);
        s.player.velocity = DVec3::X;
        assert!(s.recover());
        near(s.y(), 1.5);
        assert_eq!((s.player.velocity, s.player.grounded), (DVec3::ZERO, true));
        let before = s.player;
        let stone = block("stone");
        assert!(!s.player.recover(&|_| stone) && s.player == before);
        let eye = DVec3::new(0.5, 3.0, 0.5);
        let up = Player::spawn(eye, false, None, 400, &|p| if p.y < 401 { stone } else { Id::AIR });
        assert_eq!((up.feet.y, up.flying), (402.0, true));
        near(Player::spawn(eye, false, Some(0), 0, &|_| Id::AIR).eye().y, 3.0);
    }

    fn aim(origin: [f64; 3], name: &str, pick: &[(Vec3, Vec3)]) -> Option<Aim> {
        aim_at_block(DVec3::from_array(origin), -DVec3::Z, Pos::ZERO, block(name), pick, &mut 5.0)
    }
    #[test]
    fn aiming_follows_the_visible_surface() {
        // Under the rail of a fence there is only air, which the collision shape hides.
        let post = (Vec3::new(0.375, 0.0, 0.375), Vec3::new(0.625, 1.0, 0.625));
        let rail = (Vec3::new(0.5, 0.375, 0.4375), Vec3::new(1.0, 0.5625, 0.5625));
        let fence = "oak_fence[east=true]";
        assert!(aim([0.85, 0.1, 3.0], fence, &[post, rail]).is_none());
        assert!(aim([0.85, 0.1, 3.0], fence, &[]).is_some());
        let hit = aim([0.5, 0.1, 3.0], fence, &[post, rail]).unwrap();
        assert_eq!((hit.point.z, hit.normal, hit.distance), (0.625, Pos::Z, 2.375));

        assert!(aim([0.5, 0.75, 3.0], "oak_slab", &[]).is_none(), "above a slab");
        assert!(aim([0.5, 1.2, 3.0], "oak_fence", &[]).is_none(), "above a post");
        assert!(aim([0.5, 0.5, 3.0], "poppy", &[]).is_some(), "plants can be picked");
        assert!(aim([0.5, 0.5, 0.5], "stone", &[]).is_none(), "from inside");
        assert!(aim([0.5, 0.5, 9.0], "stone", &[]).is_none(), "out of reach");
        // The upper half of a stair starts further back.
        let stair = "oak_stairs[facing=north]";
        assert_eq!(aim([0.5, 0.25, 3.0], stair, &[]).unwrap().point.z, 1.0);
        assert_eq!(aim([0.5, 0.75, 3.0], stair, &[]).unwrap().point.z, 0.5);

        let (eye, down) = (DVec3::new(0.5, 3.0, 0.5), DVec3::new(0.1, -1.0, 0.0).normalize());
        let slab = aim_at_block(eye, down, Pos::ZERO, block("oak_slab"), &[], &mut 5.0).unwrap();
        assert_eq!((slab.point.y, slab.normal, slab.hi.y), (0.5, Pos::Y, 0.5));
    }
    #[test]
    fn the_crosshair_finds_blocks_and_the_floor() {
        let eye = DVec3::new(0.5, 1.62, 0.5);
        let look = |dir: DVec3, floor| {
            let dir = dir.normalize();
            aim_in_reach(eye, dir, REACH, floor, &mut |p, reach| {
                let id = if p.x == 3 { block("stone") } else { Id::AIR };
                aim_at_block(eye, dir, p, id, &[], reach)
            })
        };
        let wall = look(DVec3::X, Some(0)).unwrap();
        assert_eq!((wall.cell, wall.normal), (Pos::new(3, 1, 0), -Pos::X));
        let floor = look(DVec3::new(1.0, -1.0, 0.0), Some(0)).unwrap();
        assert_eq!((floor.cell, floor.id, floor.point.y), (Pos::new(2, -1, 0), Id::AIR, 0.0));
        assert!(look(DVec3::new(-1.0, -1.0, 0.0), None).is_none());
        assert!(look(DVec3::new(-9.0, -1.0, 0.0), Some(0)).is_none(), "the floor is out of reach");
    }
}
