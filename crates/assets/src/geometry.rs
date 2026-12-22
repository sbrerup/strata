//! Flat sides and boxes, shared by blocks without a model and by furnishings.

use crate::Face;
use glam::{Mat3, Mat4, Vec2, Vec3};
use strata_core::DIRS;

/// To the right and down along each side as seen from outside, in the order of `DIRS`.
pub const RIGHT: [Vec3; 6] = [Vec3::NEG_Z, Vec3::Z, Vec3::X, Vec3::X, Vec3::X, Vec3::NEG_X];
pub const DOWN: [Vec3; 6] = [Vec3::NEG_Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z, Vec3::NEG_Y, Vec3::NEG_Y];

pub fn dir(i: usize) -> Vec3 {
    DIRS[i].as_vec3()
}
/// A turn around X, Y or Z. Quarter turns are exact, so edges of turned models still meet.
pub fn turn(axis: usize, degrees: f32) -> Mat3 {
    let (sin, cos) = match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        other => other.to_radians().sin_cos(),
    };
    match axis {
        0 => Mat3::from_cols(Vec3::X, Vec3::new(0.0, cos, sin), Vec3::new(0.0, -sin, cos)),
        1 => Mat3::from_cols(Vec3::new(cos, 0.0, -sin), Vec3::Y, Vec3::new(sin, 0.0, cos)),
        _ => Mat3::from_cols(Vec3::new(cos, sin, 0.0), Vec3::new(-sin, cos, 0.0), Vec3::Z),
    }
}
/// The four corners of a rectangle, from top left, clockwise.
pub fn corners(origin: Vec2, span: Vec2) -> [Vec2; 4] {
    [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|at| origin + span * at)
}
/// A rectangle around `center`, `right` and `down` being its full edges.
pub fn quad(m: &Mat4, center: Vec3, right: Vec3, down: Vec3, texture: u16, uv: [Vec2; 4]) -> Face {
    let p = corners(Vec2::splat(-0.5), Vec2::ONE).map(|at| center + right * at.x + down * at.y);
    let p = p.map(|p| m.transform_point3(p));
    let normal = (p[3] - p[0]).cross(p[1] - p[0]).normalize_or_zero();
    Face { p, uv, normal, texture, cull: None }
}

/// How the sides of a box are cut from one sheet, as Minecraft draws chests and mobs.
#[derive(Clone, Copy, Debug)]
pub struct Skin {
    /// Top left corner of the cuts in pixels.
    pub origin: Vec2,
    /// Size of the box in pixels. Armor is drawn larger than it is cut.
    pub size: Vec3,
    pub sheet: Vec2,
    /// Mobs are modeled upside down and turned over. Chests are not.
    pub upright: bool,
}
impl Skin {
    fn uv(&self, side: usize) -> [Vec2; 4] {
        let (x, y, z) = (self.size.x, self.size.y, self.size.z);
        let across = Vec2::new(x + z, z);
        let (at, span) = match side {
            0 => (across, Vec2::new(z, y)),
            1 => (Vec2::new(0.0, z), Vec2::new(z, y)),
            2 => (Vec2::new(z, 0.0), Vec2::new(x, z)),
            3 => (Vec2::new(x + z, 0.0), Vec2::new(x, z)),
            4 => (Vec2::splat(z), Vec2::new(x, y)),
            _ => (Vec2::new(x + 2.0 * z, z), Vec2::new(x, y)),
        };
        corners((self.origin + at) / self.sheet, span / self.sheet)
    }
    fn side(&self, side: usize) -> [Vec2; 4] {
        if !self.upright {
            return self.uv(side);
        }
        match side {
            // Top and bottom change places, and the top is flipped front to back.
            2 => {
                let uv = self.uv(3);
                [uv[3], uv[2], uv[1], uv[0]]
            }
            3 => self.uv(2),
            // The front and the back change places. All four sides stand on their heads.
            _ => {
                let mut uv = self.uv(if side >= 4 { side ^ 1 } else { side });
                uv.rotate_left(2);
                uv
            }
        }
    }
}
/// Six sides in the order of `DIRS`. Without a skin the texture is stretched over each.
pub fn cuboid(out: &mut Vec<Face>, m: &Mat4, lo: Vec3, hi: Vec3, texture: u16, skin: Option<Skin>) {
    let size = hi - lo;
    for i in 0..6 {
        let center = (lo + hi + size * dir(i)) * 0.5;
        let uv = skin.map_or(corners(Vec2::ZERO, Vec2::ONE), |s| s.side(i));
        out.push(quad(m, center, RIGHT[i] * size, DOWN[i] * size, texture, uv));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_face_outward() {
        let mut faces = Vec::new();
        cuboid(&mut faces, &Mat4::IDENTITY, Vec3::ZERO, Vec3::ONE, 0, None);
        for (i, f) in faces.iter().enumerate() {
            assert_eq!(f.normal, dir(i));
            assert_eq!(f.p[1] - f.p[0], RIGHT[i]);
            assert!(f.p.iter().all(|p| (*p - 0.5).dot(f.normal) == 0.5));
        }
    }
    #[test]
    fn quarter_turns_are_exact() {
        for axis in 0..3 {
            for quarter in -4..8 {
                let m = turn(axis, quarter as f32 * 90.0);
                assert!(m.to_cols_array().iter().all(|v| [0.0, 1.0, -1.0].contains(v)));
                let usual = Mat3::from_axis_angle(Vec3::AXES[axis], (quarter as f32 * 90.0).to_radians());
                assert!(m.abs_diff_eq(usual, 1e-5));
            }
            let usual = Mat3::from_axis_angle(Vec3::AXES[axis], 22.5f32.to_radians());
            assert!(turn(axis, 22.5).abs_diff_eq(usual, 1e-6));
        }
    }
}
