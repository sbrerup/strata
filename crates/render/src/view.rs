//! Where the picture is taken from, and what it shows besides blocks.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Mat4, Vec2, Vec3, Vec4};
use strata_core::{Area, Pos};

use crate::mesh::SUN;

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// Pixels of the picture.
    pub size: (u32, u32),
    pub eye: DVec3,
    pub target: DVec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    /// Half the height seen at distance one.
    pub half_span: f32,
    pub distance: f64,
    pub ortho: bool,
    /// Free camera or Play: the grid follows the eye.
    pub free: bool,
    pub playing: bool,
    pub grid: bool,
    pub shadows: bool,
    pub night: bool,
    pub plane_axis: usize,
    pub plane_depth: i32,
    /// Twice the mirror coordinates on X and Z, where a guide is shown.
    pub mirror_x: Option<i32>,
    pub mirror_z: Option<i32>,
    pub ceiling: Option<i32>,
}

fn rows(x: Vec4, y: Vec4, z: Vec4, w: Vec4) -> Mat4 {
    Mat4::from_cols(x, y, z, w).transpose()
}
impl View {
    pub fn aspect(&self) -> f32 {
        self.size.0 as f32 / self.size.1.max(1) as f32
    }
    /// The cell that all positions on the card are relative to. Coordinates of
    /// thirty million would otherwise shake by whole pixels.
    pub fn base(&self) -> Pos {
        if self.ortho { self.target } else { self.eye }.floor().as_ivec3()
    }
    /// From positions relative to `base` to the picture. Depth is 1 up close and 0 far away.
    pub fn matrix(&self) -> Mat4 {
        let (near, far) = self.range();
        let base = self.base().as_dvec3();
        let (h, w) = (self.half_span, self.half_span * self.aspect());
        if self.ortho {
            // Measured from the target, because the eye is too far away to be exact.
            let t = (self.target - base).as_vec3();
            let back = (self.target - self.eye).dot(self.forward.as_dvec3()) as f32;
            let (sx, sy) = (1.0 / (w * self.distance as f32), 1.0 / (h * self.distance as f32));
            let depth = 1.0 / (far - near);
            return rows(
                (self.right * sx).extend(-self.right.dot(t) * sx),
                (self.up * sy).extend(-self.up.dot(t) * sy),
                (-self.forward * depth).extend((far - back + self.forward.dot(t)) * depth),
                Vec4::W,
            );
        }
        let e = (self.eye - base).as_vec3();
        let k = near / (far - near);
        rows(
            (self.right / w).extend(-self.right.dot(e) / w),
            (self.up / h).extend(-self.up.dot(e) / h),
            (-self.forward * k).extend(self.forward.dot(e) * k + near * far / (far - near)),
            self.forward.extend(-self.forward.dot(e)),
        )
    }
    fn range(&self) -> (f32, f32) {
        let d = self.distance as f32;
        if self.ortho {
            (0.01, d * 12.0 + 1000.0)
        } else {
            (if self.free { 0.025 } else { (d * 0.001).max(0.025) }, d * 12.0 + 3000.0)
        }
    }
    /// The six sides of what is visible, as planes relative to `base`.
    pub fn planes(&self) -> [Vec4; 6] {
        let m = self.matrix().transpose();
        let (x, y, z, w) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);
        [w + x, w - x, w + y, w - y, z, w - z]
    }

    pub(crate) fn floor(&self, sun: &Sun) -> Floor {
        let base = self.base();
        let rel = |p: DVec3| (p - base.as_dvec3()).as_vec3().extend(0.0);
        let away = (self.eye[self.plane_axis] - f64::from(self.plane_depth)).abs() as f32;
        let reach = if self.free { away } else { self.distance as f32 };
        let mut spacing = 1.0f32;
        while reach >= 95.0 * spacing && spacing < 1e9 {
            spacing *= 4.0;
        }
        let wrap = (spacing as i64 * 8).min(i64::from(i32::MAX)) as i32;
        let guide = |m: Option<i32>, axis: usize| {
            m.map_or(0.0, |m| ((f64::from(m) + 1.0) / 2.0 - f64::from(base[axis])) as f32)
        };
        Floor {
            sun: sun.matrix(base).to_cols_array(),
            eye: rel(self.eye).to_array(),
            center: rel(if self.free { self.eye } else { self.target }).to_array(),
            forward: self.forward.extend(0.0).to_array(),
            right: self.right.extend(0.0).to_array(),
            up: self.up.extend(0.0).to_array(),
            base: base.as_vec3().extend(0.0).to_array(),
            wrapped: base.rem_euclid(Pos::splat(wrap)).as_vec3().extend(0.0).to_array(),
            mirror: Vec2::new(guide(self.mirror_x, 0), guide(self.mirror_z, 2)).to_array(),
            half_span: self.half_span,
            aspect: self.aspect(),
            scale: self.distance as f32,
            depth: (f64::from(self.plane_depth) - f64::from(base[self.plane_axis])) as f32,
            range: if self.free { (5.0 * away).max(32.0) } else { self.distance as f32 },
            spacing,
            axis: self.plane_axis as u32,
            grid: self.grid.into(),
            ortho: self.ortho.into(),
            mirrors: u32::from(self.mirror_x.is_some()) | u32::from(self.mirror_z.is_some()) << 1,
            night: self.night.into(),
            playing: self.playing.into(),
            lit: (self.shadows && !self.night).into(),
            unused: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub(crate) struct Floor {
    sun: [f32; 16],
    eye: [f32; 4],
    center: [f32; 4],
    forward: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    base: [f32; 4],
    wrapped: [f32; 4],
    mirror: [f32; 2],
    half_span: f32,
    aspect: f32,
    scale: f32,
    depth: f32,
    range: f32,
    spacing: f32,
    axis: u32,
    grid: u32,
    ortho: u32,
    mirrors: u32,
    night: u32,
    playing: u32,
    lit: u32,
    unused: u32,
}

/// The sun's view of the build. It moves only when the bounds do, so the edges of
/// shadows stay still while building.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sun {
    center: DVec3,
    span: f32,
}
impl Sun {
    pub fn new(bounds: Area) -> Self {
        let b = if bounds.valid() { bounds } else { Area::new(Pos::ZERO, Pos::ZERO) };
        let size = if bounds.valid() { b.size().as_vec3() } else { Vec3::splat(2.0) };
        let center =
            if bounds.valid() { (b.lo.as_dvec3() + b.hi.as_dvec3() + 1.0) / 2.0 } else { DVec3::ZERO };
        Self { center, span: 0.65 * size.length() + 4.0 }
    }
    pub fn matrix(&self, base: Pos) -> Mat4 {
        let forward = -SUN;
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let c = (self.center - base.as_dvec3()).as_vec3();
        let (s, near, far) = (self.span, 0.1, 4.0 * self.span);
        let depth = 1.0 / (far - near);
        rows(
            (right / s).extend(-right.dot(c) / s),
            (up / s).extend(-up.dot(c) / s),
            (forward * depth).extend((2.0 * s - forward.dot(c) - near) * depth),
            Vec4::W,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(ortho: bool, eye: DVec3) -> View {
        let forward = Vec3::new(0.0, -0.6, -0.8);
        let distance = 20.0;
        View {
            size: (1600, 900),
            eye: if ortho { eye - forward.as_dvec3() * distance * 3.0 } else { eye },
            target: eye + forward.as_dvec3() * distance,
            right: Vec3::X,
            up: Vec3::X.cross(forward),
            forward,
            half_span: 0.5,
            distance,
            ortho,
            free: !ortho,
            playing: false,
            grid: true,
            shadows: true,
            night: false,
            plane_axis: 1,
            plane_depth: 0,
            mirror_x: None,
            mirror_z: None,
            ceiling: None,
        }
    }

    #[test]
    fn the_target_is_in_the_middle_even_far_away() {
        for ortho in [false, true] {
            for eye in [DVec3::new(0.5, 9.0, 3.25), DVec3::new(29_999_000.5, 90.0, -29_999_000.25)] {
                let v = view(ortho, eye);
                let at = |p: DVec3| v.matrix().project_point3((p - v.base().as_dvec3()).as_vec3());
                let middle = at(v.target);
                assert!(middle.x.abs() < 1e-4 && middle.y.abs() < 1e-4, "{ortho} {middle}");
                assert!(middle.z > 0.0 && middle.z < 1.0);
                let nearer = at(v.target - v.forward.as_dvec3());
                assert!(nearer.z > middle.z, "closer is a larger depth");
                let edge = at(v.target + v.up.as_dvec3() * 0.5 * v.distance);
                assert!((edge.y - 1.0).abs() < 1e-3, "{ortho} {edge}");
            }
        }
    }
    #[test]
    fn the_sun_sees_the_whole_build() {
        let area = Area::new(Pos::new(-40, 3, 9), Pos::new(200, 90, 77));
        let base = Pos::new(1000, 0, -1000);
        let m = Sun::new(area).matrix(base);
        for c in [area.lo, area.hi + 1, Pos::new(area.lo.x, area.hi.y + 1, area.lo.z)] {
            let p = m.project_point3((c - base).as_vec3());
            assert!(p.x.abs() < 1.0 && p.y.abs() < 1.0 && p.z > 0.0 && p.z < 1.0, "{p}");
        }
    }
}
