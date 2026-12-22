//! One camera that flies, orbits or looks straight on. Positions are `f64`, so a
//! build near the edge of the world is as steady as one at its center.

use crate::pick::Ray;
use crate::plane::Planes;
use glam::{DMat4, DVec2, DVec3, DVec4, Mat4};
use std::ops::RangeInclusive;
use strata_core::{Area, World};

pub const SENSITIVITY: RangeInclusive<i32> = 10..=150;
pub const SPEED: RangeInclusive<i32> = 1..=64;
pub const FIELD_OF_VIEW: RangeInclusive<i32> = 30..=90;
/// Radians per mouse count at 100 % sensitivity.
pub const ORBIT_RATE: f64 = 0.008;
pub const LOOK_RATE: f64 = 0.0035;
pub const PLAY_RATE: f64 = 0.0028;
/// Just short of straight up or down.
#[allow(clippy::approx_constant)] // Exactly the limit of older versions.
pub const STEEPEST: f64 = 1.5707;

const FLAT_FIELD: f64 = 38.0;
const NEAREST: f64 = 0.45;
const FURTHEST: f64 = 1e7;
/// Wheel steps close 95 % of the remaining way in 114 ms.
const EASE: f64 = 0.038;
/// A tap on a flight key moves at least this long.
pub const TAP: f64 = 0.016;
/// One long hitch must not throw the camera across the site.
pub(crate) const LONGEST_STEP: f64 = 0.1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Fly with the keys and look around in place.
    #[default]
    Free,
    /// Turn around the target.
    Perspective,
    Orthographic,
}
impl Mode {
    /// The name in the settings file. Anything unknown means free.
    pub fn name(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Perspective => "perspective",
            Self::Orthographic => "orthographic",
        }
    }
    pub fn from_name(name: &str) -> Self {
        match name {
            "perspective" => Self::Perspective,
            "orthographic" => Self::Orthographic,
            _ => Self::Free,
        }
    }
}

/// The keys that fly, as a set of bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held(u16);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fly {
    W,
    A,
    S,
    D,
    Q,
    E,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Space,
    Shift,
}
impl Held {
    pub fn only(key: Fly) -> Self {
        Self(1 << key as u16)
    }
    pub fn insert(&mut self, key: Fly) {
        self.0 |= 1 << key as u16;
    }
    pub fn remove(&mut self, key: Fly) {
        self.0 &= !(1 << key as u16);
    }
    pub fn has(self, key: Fly) -> bool {
        self.0 >> key as u16 & 1 == 1
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    fn axis(self, more: Fly, less: Fly) -> f64 {
        f64::from(self.has(more)) - f64::from(self.has(less))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub mode: Mode,
    pub target: DVec3,
    pub yaw: f64,
    /// Positive looks down.
    pub pitch: f64,
    pub distance: f64,
    /// The view in physical pixels.
    pub size: DVec2,
    /// Physical pixels per logical pixel.
    pub scale: f64,
    /// In percent.
    pub sensitivity: i32,
    /// Blocks per second.
    pub speed: i32,
    /// Vertical, in degrees, for free cam and Play.
    pub field_of_view: i32,
    /// Ease wheel steps. Off with Reduce motion.
    pub smooth: bool,
    /// How far the picture still trails behind the wheel: target and distance.
    lag: (DVec3, f64),
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            mode: Mode::Free,
            target: DVec3::ZERO,
            yaw: 0.58,
            pitch: 0.44,
            distance: 70.0,
            size: DVec2::new(1280.0, 720.0),
            scale: 1.0,
            sensitivity: 50,
            speed: 8,
            field_of_view: 55,
            smooth: true,
            lag: (DVec3::ZERO, 0.0),
        }
    }
}

/// Right, up and forward. Yaw alone sets `right`, which keeps an exact top view stable.
fn axes(yaw: f64, pitch: f64) -> (DVec3, DVec3, DVec3) {
    let snap = |n: f64| if n.abs() < 1e-6 { 0.0 } else { n };
    let (cy, sy, cp, sp) = (snap(yaw.cos()), snap(yaw.sin()), snap(pitch.cos()), snap(pitch.sin()));
    let right = DVec3::new(cy, 0.0, -sy);
    let forward = DVec3::new(right.z * cp, -sp, -right.x * cp);
    (right, right.cross(forward), forward)
}

impl Camera {
    pub fn free(&self) -> bool {
        self.mode == Mode::Free
    }
    pub fn flat(&self) -> bool {
        self.mode == Mode::Orthographic
    }
    /// Half the height of the picture at a distance of one block.
    pub fn half_span(&self) -> f64 {
        let degrees = if self.free() { f64::from(self.field_of_view) } else { FLAT_FIELD };
        (degrees.to_radians() * 0.5).tan()
    }
    /// The way ahead when flying, level even while looking straight down.
    fn ahead(yaw: f64) -> DVec3 {
        let right = axes(yaw, 0.0).0;
        DVec3::new(right.z, 0.0, -right.x)
    }

    /// What this frame shows. The picture, picking and overlays all use it.
    pub fn view(&self, planes: &Planes) -> View {
        self.view_at(planes, self.target + self.lag.0, self.distance + self.lag.1)
    }
    /// The view once all wheel steps have settled.
    pub fn settled(&self, planes: &Planes) -> View {
        self.view_at(planes, self.target, self.distance)
    }
    fn view_at(&self, planes: &Planes, target: DVec3, distance: f64) -> View {
        let (right, up, forward) = axes(self.yaw, self.pitch);
        let mut back = distance;
        if self.flat() {
            back *= 4.0;
            // Keep the work plane in front of the eye when looking straight at it.
            let along = forward[planes.axis];
            if along.abs() == 1.0 {
                back += ((target[planes.axis] - f64::from(planes.depth())) * along).max(0.0);
            }
        }
        let near = match self.mode {
            Mode::Free => 0.025,
            Mode::Perspective => (distance * 0.001).max(0.025),
            Mode::Orthographic => 0.01,
        };
        View {
            right,
            up,
            forward,
            eye: target - forward * back,
            target,
            distance,
            size: self.size.max(DVec2::ONE),
            half_span: self.half_span(),
            near,
            far: distance * 12.0 + if self.flat() { 1000.0 } else { 3000.0 },
            flat: self.flat(),
        }
    }

    /// Turn by raw mouse counts, right and down positive. Looking keeps the eye in
    /// place, otherwise the camera swings around its target.
    pub fn turn_mouse(&mut self, counts: DVec2, look: bool) {
        let look = look && self.free();
        let rate = if look { LOOK_RATE } else { ORBIT_RATE } * f64::from(self.sensitivity) / 100.0;
        self.turn(-counts.x * rate, counts.y * rate, look);
    }
    pub fn turn(&mut self, yaw: f64, pitch: f64, in_place: bool) {
        let before = axes(self.yaw, self.pitch).2;
        self.yaw += yaw;
        self.pitch = (self.pitch + pitch).clamp(-STEEPEST, STEEPEST);
        if in_place {
            let moved = axes(self.yaw, self.pitch).2 - before;
            self.target += moved * self.distance;
            self.lag.0 += moved * self.lag.1;
        }
    }
    pub fn face(&mut self, yaw: f64, pitch: f64) {
        (self.yaw, self.pitch) = (yaw, pitch);
    }

    /// Fly for `dt` seconds. The result depends on the time that passed, not on how
    /// many steps it came in.
    pub fn fly(&mut self, held: Held, ctrl: bool, dt: f64) {
        self.fly_for(held, ctrl, dt.min(LONGEST_STEP));
    }
    /// The same for any time, such as since a key went down.
    pub(crate) fn fly_for(&mut self, held: Held, ctrl: bool, dt: f64) {
        if held.is_empty() || dt <= 0.0 {
            return;
        }
        let mut side = held.axis(Fly::Right, Fly::Left);
        let mut on = held.axis(Fly::Up, Fly::Down);
        let rise = held.axis(Fly::E, Fly::Q)
            + held.axis(Fly::PageUp, Fly::PageDown)
            + held.axis(Fly::Space, Fly::Shift);
        if !self.free() {
            side += held.axis(Fly::D, Fly::A);
            on += held.axis(Fly::W, Fly::S);
            let (right, _, forward) = axes(self.yaw, self.pitch);
            let wish = forward * on + right * side + DVec3::Y * rise;
            self.target += wish * (self.distance.max(3.0) * 0.5625 * dt);
            return;
        }
        let mut turned = 0.0;
        if ctrl && (side != 0.0 || on != 0.0) {
            turned = -side * 1.5 * dt;
            self.turn(turned, -on * 1.5 * dt, true);
            (side, on) = (0.0, 0.0);
        }
        side += held.axis(Fly::D, Fly::A);
        on += held.axis(Fly::W, Fly::S);
        // Flying while turning follows an arc. Its chord points along the middle heading.
        let half = turned * 0.5;
        let chord = if half == 0.0 { 1.0 } else { half.sin() / half };
        let middle = self.yaw - half;
        let level = (Self::ahead(middle) * on + axes(middle, 0.0).0 * side) * chord;
        let length = (side * side + on * on + rise * rise).sqrt().max(1.0);
        self.target += (level + DVec3::Y * rise) / length * (f64::from(self.speed) * dt);
    }

    /// Let the picture catch up with the wheel.
    pub fn ease(&mut self, dt: f64) {
        if !self.easing() {
            return;
        }
        let rest = (-dt.max(0.0) / EASE).exp();
        self.lag = (self.lag.0 * rest, self.lag.1 * rest);
        if !self.smooth || self.lag.0.length() + self.lag.1.abs() < 1e-6 * self.distance.min(100.0) {
            self.lag = (DVec3::ZERO, 0.0);
        }
    }
    /// The picture is still moving after a wheel step.
    pub fn easing(&self) -> bool {
        self.lag != (DVec3::ZERO, 0.0)
    }
    /// Show the settled view at once.
    pub fn settle(&mut self) {
        self.lag = (DVec3::ZERO, 0.0);
    }
    /// Move there and let the picture follow. Target and distance change in step, so the
    /// eye runs along a straight line and the point under the pointer stays put.
    fn glide(&mut self, target: DVec3, distance: f64) {
        if self.smooth {
            self.lag = (self.target + self.lag.0 - target, self.distance + self.lag.1 - distance);
        }
        (self.target, self.distance) = (target, distance);
    }
    /// Scroll in free cam: one notch moves a tenth of a second along the view.
    pub fn dolly(&mut self, steps: f64) {
        let forward = axes(self.yaw, self.pitch).2;
        self.glide(self.target + forward * (f64::from(self.speed) * 0.1 * steps), self.distance);
    }
    /// Scroll in the other modes. Whatever is under the pixel stays there. `depth` is
    /// how far in front of the settled eye the surface under the pointer lies, so the
    /// step is measured from a near wall and not from a pivot behind it.
    pub fn zoom(&mut self, steps: f64, pixel: DVec2, depth: Option<f64>) {
        let (right, up, forward) = axes(self.yaw, self.pitch);
        let mut before = self.distance;
        let mut target = self.target;
        if let (Some(depth), false) = (depth, self.flat()) {
            before = depth.clamp(NEAREST, 2.0 * self.distance);
            target += forward * (before - self.distance);
        }
        let distance = (before * 0.85_f64.powf(steps)).clamp(NEAREST, FURTHEST);
        let size = self.size.max(DVec2::ONE);
        let from_center = right * (pixel.x + 0.5 - size.x * 0.5) + up * (size.y * 0.5 - pixel.y - 0.5);
        target += from_center * ((before - distance) * 2.0 * self.half_span() / size.y);
        self.glide(target, distance);
    }
    /// Slide so that whatever lies in the target plane stays under the pointer.
    pub fn pan(&mut self, pixels: DVec2) {
        let (right, up, _) = axes(self.yaw, self.pitch);
        let slope = (up * pixels.y - right * pixels.x) * (2.0 * self.half_span() / self.size.y.max(1.0));
        self.target += slope * self.distance;
        // The grabbed point also holds while the wheel still glides.
        self.lag.0 += slope * self.lag.1;
    }
    /// Frame an area between the toolbars. With a world, the silhouette of its blocks
    /// counts, otherwise the corners of the area. An empty area shows the work plane.
    pub fn fit(&mut self, area: Area, blocks: Option<&World>, planes: &Planes, reset: bool) {
        self.settle();
        if reset {
            (self.yaw, self.pitch) = (0.57, 0.47);
        }
        if !area.valid() {
            self.target = planes.origin.as_dvec3();
            self.distance = if self.free() { 14.0 } else { 37.0 };
            if self.free() {
                self.target += 0.5;
                self.target[planes.axis] = f64::from(planes.depth());
            }
            if reset {
                // From well above a new grid, where blocks hide little of what is behind them.
                self.pitch = 0.67;
            }
            return;
        }
        self.target = area.center();
        let (right, up, forward) = axes(self.yaw, self.pitch);
        let size = self.size.max(DVec2::ONE);
        let height = (size.y / self.scale.max(0.1)).max(1.0);
        let span = self.half_span();
        let top = span * (1.0 - 148.0 / height).clamp(0.52, 0.82);
        let bottom = span * (1.0 - 2.0 * ((height / 12.0).floor().min(66.0) + 38.0) / height).clamp(0.6, 0.8);
        let side = span * size.x / size.y * 0.86;
        let flat = self.flat();
        let (mut left, mut far_right) = (f64::NEG_INFINITY, f64::INFINITY);
        let (mut above, mut below, mut front) = (f64::NEG_INFINITY, f64::INFINITY, 0.0_f64);
        let target = self.target;
        let mut test = |p: DVec3| {
            let v = p - target;
            let z = if flat { 0.0 } else { -v.dot(forward) };
            let (x, y) = (v.dot(right), v.dot(up));
            left = left.max(x + z * side);
            far_right = far_right.min(x - z * side);
            above = above.max(y + z * top);
            below = below.min(y - z * bottom);
            front = front.max(z);
        };
        if let Some(w) = blocks.filter(|w| w.count > 0) {
            w.visit(area, |p, _| test(p.as_dvec3() + 0.5));
        } else {
            let (lo, size) = (area.lo.as_dvec3(), area.size().as_dvec3());
            for i in 0..8 {
                test(lo + size * DVec3::new(f64::from(i & 1), f64::from(i >> 1 & 1), f64::from(i >> 2)));
            }
        }
        // A small build stays within reach. A narrow lens needs more room around the
        // edge cells, because their centers define the silhouette.
        let (nearest, padding) = if self.free() { (3.0, (1.0 / span).max(2.0)) } else { (5.0, 3.0) };
        let fits = ((left - far_right) / (2.0 * side)).max((above - below) / (top + bottom));
        self.distance = fits.max(front).max(nearest) + padding;
        self.target += right * ((left + far_right) * 0.5)
            + up * ((above + below + (bottom - top) * self.distance) * 0.5);
    }
}

/// What one frame sees. Pixels run right and down from the upper left corner of the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub right: DVec3,
    pub up: DVec3,
    pub forward: DVec3,
    pub eye: DVec3,
    pub target: DVec3,
    pub distance: f64,
    pub size: DVec2,
    /// Half the height of the picture at a distance of one block.
    pub half_span: f64,
    pub near: f64,
    pub far: f64,
    pub flat: bool,
}
impl View {
    /// Through the eyes of the player.
    pub fn first_person(eye: DVec3, yaw: f64, pitch: f64, field_of_view: i32, size: DVec2) -> Self {
        let (right, up, forward) = axes(yaw, pitch);
        Self {
            right,
            up,
            forward,
            eye,
            target: eye + forward * 4.0,
            distance: 4.0,
            size: size.max(DVec2::ONE),
            half_span: (f64::from(field_of_view).to_radians() * 0.5).tan(),
            near: 0.025,
            far: 3048.0,
            flat: false,
        }
    }
    /// From positions relative to `origin` to clip space, with depth 0 at the near plane
    /// and 1 at the far one. An origin near the eye keeps `f32` positions exact.
    pub fn matrix(&self, origin: DVec3) -> Mat4 {
        self.exact_matrix(origin).as_mat4()
    }
    pub fn exact_matrix(&self, origin: DVec3) -> DMat4 {
        let (r, u, f, eye) = (self.right, self.up, self.forward, self.eye - origin);
        let turn = DMat4::from_cols(
            DVec4::new(r.x, u.x, -f.x, 0.0),
            DVec4::new(r.y, u.y, -f.y, 0.0),
            DVec4::new(r.z, u.z, -f.z, 0.0),
            DVec4::new(-r.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
        );
        // Written out because these few numbers must match `ray` and `project`.
        let (near, far) = (self.near, self.far);
        let tall = self.half_span * if self.flat { self.distance } else { 1.0 };
        let (x, y) = (self.size.y / self.size.x / tall, 1.0 / tall);
        let lens = if self.flat {
            let z = 1.0 / (near - far);
            DMat4::from_cols(DVec4::X * x, DVec4::Y * y, DVec4::Z * z, DVec4::new(0.0, 0.0, near * z, 1.0))
        } else {
            let z = far / (near - far);
            DMat4::from_cols(DVec4::X * x, DVec4::Y * y, DVec4::new(0.0, 0.0, z, -1.0), DVec4::Z * near * z)
        };
        lens * turn
    }
    /// The ray through the middle of a pixel, given by its index. Fractions are allowed.
    pub fn ray(&self, pixel: DVec2) -> Ray {
        let offset = (self.right * (pixel.x + 0.5 - self.size.x * 0.5)
            + self.up * (self.size.y * 0.5 - pixel.y - 0.5))
            * (2.0 * self.half_span / self.size.y);
        if self.flat {
            Ray { origin: self.eye + offset * self.distance, dir: self.forward }
        } else {
            Ray { origin: self.eye, dir: (self.forward + offset).normalize() }
        }
    }
    /// How far a ray reaches before the far plane.
    pub fn reach(&self, ray: &Ray) -> f64 {
        self.far / ray.dir.dot(self.forward)
    }
    /// How far in front of the eye a point lies.
    pub fn depth(&self, p: DVec3) -> f64 {
        (p - self.eye).dot(self.forward)
    }
    /// Where a point appears, from 0 to `size`. The middle of pixel 7 is 7.5. None for
    /// points at or behind the eye.
    pub fn project(&self, p: DVec3) -> Option<DVec2> {
        let v = p - self.eye;
        let depth = v.dot(self.forward);
        if depth < 0.02 {
            return None;
        }
        let tall = self.half_span * if self.flat { self.distance } else { depth };
        let pixels = self.size.y * 0.5 / tall;
        Some(self.size * 0.5 + DVec2::new(v.dot(self.right), -v.dot(self.up)) * pixels)
    }
    /// The size of one pixel in blocks at a depth in front of the eye.
    pub fn pixel(&self, depth: f64) -> f64 {
        2.0 * self.half_span * if self.flat { self.distance } else { depth } / self.size.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Pos, block};

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-9 * a.length().max(1.0)
    }
    fn camera(mode: Mode) -> Camera {
        Camera { mode, size: DVec2::new(801.0, 601.0), target: DVec3::splat(0.5), ..Camera::default() }
    }

    #[test]
    fn turning_follows_the_raw_counts() {
        for (percent, rate) in [(100, 0.008), (10, 0.0008), (50, 0.004)] {
            let mut c = camera(Mode::Orthographic);
            c.face(0.0, 0.0);
            c.sensitivity = percent;
            c.turn_mouse(DVec2::new(100.0, -25.0), false);
            assert!((c.yaw + rate * 100.0).abs() < 1e-12 && (c.pitch + rate * 25.0).abs() < 1e-12);
            assert_eq!(c.target, DVec3::splat(0.5), "orbit keeps the pivot");
        }
        // Many small counts add up to the same turn as one large one.
        let mut c = camera(Mode::Free);
        let eye = c.view(&Planes::default()).eye;
        let yaw = c.yaw;
        (0..100_000).for_each(|_| c.turn_mouse(DVec2::new(1.0, 0.0), true));
        assert!((c.yaw - yaw + 100_000.0 * 0.0035 * 0.5).abs() < 1e-4);
        assert!((c.view(&Planes::default()).eye - eye).length() < 1e-6, "looking keeps the eye");
        c.turn_mouse(DVec2::new(0.0, 1e6), true);
        assert_eq!(c.pitch, STEEPEST);
        // Half counts turn both axes alike, and coming back undoes them.
        c.face(0.0, 0.0);
        c.turn_mouse(DVec2::new(0.5, -0.5), false);
        assert!((c.yaw + 0.002).abs() < 1e-12 && (c.pitch + 0.002).abs() < 1e-12);
        c.turn_mouse(DVec2::new(-0.5, 0.5), false);
        assert!(c.yaw.abs() < 1e-12 && c.pitch.abs() < 1e-12);
    }
    #[test]
    fn matrix_ray_and_projection_agree() {
        let planes = Planes::default();
        let top = std::f64::consts::FRAC_PI_2;
        for mode in [Mode::Free, Mode::Perspective, Mode::Orthographic] {
            for (yaw, pitch, at, scale) in [
                (0.58, 0.44, 0.0, 1.0),
                (2.1, -1.2, 29_999_000.0, 1.25),
                (0.0, top, -4000.0, 1.5),
                (4.0, 0.1, 12.0, 2.0),
            ] {
                for fov in [45, 75] {
                    let mut c = camera(mode);
                    c.target = DVec3::new(at, 60.0, -at);
                    c.size = DVec2::new(1433.0, 877.0) * scale;
                    c.field_of_view = fov;
                    c.distance = 12.0;
                    c.face(yaw, pitch);
                    let view = c.view(&planes);
                    let pixel = DVec2::new(173.0, 588.0);
                    let ray = view.ray(pixel);
                    let p = ray.at(17.0);
                    let seen = view.project(p).unwrap() - 0.5;
                    assert!((seen - pixel).length() < 1e-5, "{mode:?} {seen}");
                    let origin = view.eye.floor();
                    let clip = view.matrix(origin) * (p - origin).as_vec3().extend(1.0);
                    let ndc = clip.truncate() / clip.w;
                    let drawn = DVec2::new(1.0 + f64::from(ndc.x), 1.0 - f64::from(ndc.y)) * view.size * 0.5;
                    assert!((drawn - 0.5 - pixel).length() < 0.01, "{mode:?} {drawn}");
                    assert!(ndc.z > 0.0 && ndc.z < 1.0);
                }
            }
        }
        let view = camera(Mode::Free).view(&planes);
        let depth = |d: f64| {
            let clip = view.exact_matrix(DVec3::ZERO) * (view.eye + view.forward * d).extend(1.0);
            clip.z / clip.w
        };
        assert!(depth(view.near).abs() < 1e-9 && (depth(view.far) - 1.0).abs() < 1e-9);
    }
    #[test]
    fn flight_does_not_depend_on_the_frame_rate() {
        let mut held = Held::default();
        [Fly::W, Fly::D, Fly::Space, Fly::Right].into_iter().for_each(|k| held.insert(k));
        let run = |hz: f64, ctrl: bool| {
            let mut c = camera(Mode::Free);
            c.speed = 12;
            let steps = (0.5 * hz).round() as i32;
            (0..steps).for_each(|_| c.fly(held, ctrl, 0.5 / f64::from(steps)));
            (c.target, c.yaw)
        };
        for ctrl in [false, true] {
            let (slow, fast) = (run(30.0, ctrl), run(240.0, ctrl));
            assert!((slow.0 - fast.0).length() < 1e-9 && (slow.1 - fast.1).abs() < 1e-9, "{slow:?} {fast:?}");
        }
    }
    #[test]
    fn flight_speed_ignores_the_camera_distance() {
        for distance in [5.0, 250.0] {
            let mut c = camera(Mode::Free);
            (c.speed, c.distance) = (12, distance);
            let mut held = Held::only(Fly::W);
            held.insert(Fly::Space);
            let start = c.target;
            // A quarter second in frames, because one step is limited to a tenth.
            (0..25).for_each(|_| c.fly(held, false, 0.01));
            assert!((c.target.distance(start) - 3.0).abs() < 1e-9 && c.target.y > start.y);
        }
        // W stays level even while looking almost straight down.
        let mut c = camera(Mode::Free);
        c.face(0.3, 1.2);
        let view = c.view(&Planes::default());
        let level = DVec3::new(view.right.z, 0.0, -view.right.x);
        for (key, way) in [
            (Fly::Up, level),
            (Fly::W, level),
            (Fly::Left, -view.right),
            (Fly::PageDown, -DVec3::Y),
            (Fly::PageUp, DVec3::Y),
            (Fly::Space, DVec3::Y),
            (Fly::Shift, -DVec3::Y),
        ] {
            let start = c.target;
            c.fly(Held::only(key), false, TAP);
            assert!(close((c.target - start).normalize(), way), "{key:?}");
        }
        // Ctrl and the arrows turn in place.
        let eye = c.view(&Planes::default()).eye;
        c.fly(Held::only(Fly::Right), true, 0.1);
        let after = c.view(&Planes::default());
        assert!((after.eye - eye).length() < 1e-9 && after.forward.dot(view.right) > 0.0);
    }
    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let planes = Planes::default();
        for (mode, smooth) in
            [Mode::Perspective, Mode::Orthographic].into_iter().flat_map(|m| [(m, false), (m, true)])
        {
            let mut c = camera(mode);
            c.smooth = smooth;
            (c.distance, c.target) = (10.0, DVec3::new(0.5, 0.5, 0.0));
            c.face(0.0, 0.0);
            let pixel = DVec2::new(476.0, 335.0);
            let wall = |view: &View| {
                let ray = view.ray(pixel);
                ray.at((7.0 - ray.origin.z) / ray.dir.z)
            };
            let point = wall(&c.view(&planes));
            for i in 0..30 {
                let view = c.settled(&planes);
                let depth = view.depth(wall(&view));
                c.zoom(1.0, pixel, Some(depth));
                for _ in 0..3 {
                    c.ease(1.0 / 155.0);
                    assert!((wall(&c.view(&planes)) - point).length() < 5e-4, "{mode:?} step {i}");
                    assert!(mode == Mode::Orthographic || c.view(&planes).eye.z > 7.4);
                }
                if i == 1 && mode == Mode::Perspective {
                    assert!(c.distance < 2.2, "measured from the wall");
                }
            }
        }
    }
    #[test]
    fn easing_reaches_the_exact_goal() {
        let planes = Planes::default();
        let run = |hz: f64, smooth: bool| {
            let mut c = camera(Mode::Free);
            c.smooth = smooth;
            c.dolly(1.0);
            (0..(0.12 * hz).ceil() as i32).for_each(|_| c.ease(1.0 / hz));
            c.dolly(2.5);
            (0..hz as i32).for_each(|_| c.ease(1.0 / hz));
            (c.view(&planes).eye, c.easing())
        };
        let jump = run(155.0, false);
        for hz in [60.0, 144.0, 155.0, 240.0] {
            let eased = run(hz, true);
            assert!((eased.0 - jump.0).length() < 1e-9 && !eased.1, "{hz}");
        }
        let mut c = camera(Mode::Free);
        let start = c.view(&planes).eye;
        c.dolly(1.0);
        let goal = c.settled(&planes).eye;
        assert!((goal.distance(start) - 0.8).abs() < 1e-9 && c.view(&planes).eye.distance(start) < 1e-9);
        c.ease(1.0 / 155.0);
        assert!(c.view(&planes).eye.distance(start) > 0.08, "moves in the next frame");
        c.ease(0.12 - 1.0 / 155.0);
        let gone = c.view(&planes).eye.distance(start) / 0.8;
        assert!(gone > 0.95 && gone < 1.0, "{gone}");
    }
    #[test]
    fn panning_holds_the_grabbed_point() {
        let planes = Planes::default();
        for mode in [Mode::Free, Mode::Perspective, Mode::Orthographic] {
            let mut c = camera(mode);
            let from = DVec2::new(300.0, 200.0);
            let view = c.view(&planes);
            let ray = view.ray(from);
            let point = ray.at((view.target - ray.origin).dot(view.forward) / ray.dir.dot(view.forward));
            c.pan(DVec2::new(1700.0, -911.0));
            let now = c.view(&planes).project(point).unwrap() - 0.5;
            assert!((now - from - DVec2::new(1700.0, -911.0)).length() < 1e-6);
        }
    }
    #[test]
    fn framing() {
        let mut c = camera(Mode::Free);
        let planes = Planes::default();
        c.fit(Area::EMPTY, None, &planes, true);
        let view = c.view(&planes);
        assert!(c.target == DVec3::new(0.5, 0.0, 0.5) && (8.0..10.0).contains(&view.eye.y));
        let mut w = World::default();
        for p in Area::new(Pos::ZERO, Pos::new(40, 12, 7)).cells() {
            w.put(p, block("stone")).unwrap();
        }
        for mode in [Mode::Free, Mode::Perspective, Mode::Orthographic] {
            c.mode = mode;
            for cells in [Some(&w), None] {
                c.fit(w.bounds(), cells, &planes, true);
                let view = c.view(&planes);
                for p in w.bounds().cells() {
                    let q = view.project(p.as_dvec3() + 0.5).unwrap() / view.size;
                    assert!(q.cmpgt(DVec2::splat(0.05)).all() && q.cmplt(DVec2::splat(0.95)).all(), "{q}");
                }
            }
        }
    }
    #[test]
    fn straight_views_keep_the_plane_in_front() {
        let mut c = camera(Mode::Orthographic);
        let mut planes = Planes { axis: 1, origin: Pos::new(0, 500, 0), cut: false };
        c.distance = 5.0;
        let (yaw, pitch) = Planes::facing(1);
        c.face(yaw, pitch);
        assert_eq!(c.view(&planes).forward, DVec3::new(0.0, -1.0, 0.0));
        assert!(c.view(&planes).depth(DVec3::new(0.0, 500.0, 0.0)) > 0.0);
        planes.origin.y = -500;
        assert_eq!(c.view(&planes).depth(c.target), 20.0);
    }
}
