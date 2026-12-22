//! Rectangles and boxes placed with a matrix, on top of what the assets library has.

use glam::{Mat4, Vec2, Vec3};
use strata_assets::Face;
use strata_assets::geometry::{self, corners, quad, turn};

pub use geometry::Skin;

pub fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}
pub fn scale(by: f32) -> Mat4 {
    Mat4::from_scale(Vec3::splat(by))
}
pub fn turn_x(degrees: f32) -> Mat4 {
    Mat4::from_mat3(turn(0, degrees))
}
pub fn turn_y(degrees: f32) -> Mat4 {
    Mat4::from_mat3(turn(1, degrees))
}
pub fn turn_z(degrees: f32) -> Mat4 {
    Mat4::from_mat3(turn(2, degrees))
}
/// The face in its new place, still facing outward after a mirror.
pub fn placed(face: &Face, m: &Mat4) -> Face {
    let mut f = Face { p: face.p.map(|p| m.transform_point3(p)), cull: None, ..*face };
    if m.determinant() < 0.0 {
        f.p.swap(1, 3);
        f.uv.swap(1, 3);
    }
    f.normal = (f.p[3] - f.p[0]).cross(f.p[1] - f.p[0]).normalize_or_zero();
    f
}
/// A rectangle around `center`, spanned by the way to its right and lower edges.
pub fn rectangle(m: &Mat4, center: Vec3, right: Vec3, down: Vec3, texture: u16, uv: [Vec2; 2]) -> Face {
    placed(&quad(&Mat4::IDENTITY, center, right, down, texture, corners(uv[0], uv[1] - uv[0])), m)
}
pub const WHOLE: [Vec2; 2] = [Vec2::ZERO, Vec2::ONE];

/// The six sides of a box in the order of `DIRS`. Left limbs show the right one in a mirror.
pub fn cuboid(
    out: &mut Vec<Face>,
    m: &Mat4,
    lo: Vec3,
    hi: Vec3,
    texture: u16,
    skin: Option<Skin>,
    mirrored: bool,
) {
    let mut sides = Vec::with_capacity(6);
    geometry::cuboid(&mut sides, &Mat4::IDENTITY, lo, hi, texture, skin);
    if mirrored {
        let uv = [1, 0, 2, 3, 4, 5].map(|i: usize| sides[i].uv);
        for (f, [a, b, c, d]) in sides.iter_mut().zip(uv) {
            f.uv = [b, a, d, c];
        }
    }
    out.extend(sides.iter().map(|f| placed(f, m)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_face_outward_even_in_a_mirror() {
        for m in [Mat4::IDENTITY, turn_y(30.0) * turn_x(20.0), Mat4::from_scale(Vec3::new(-1.0, 2.0, 1.0))] {
            let mut faces = Vec::new();
            cuboid(&mut faces, &m, Vec3::splat(-1.0), Vec3::ONE, 0, None, false);
            for f in faces {
                let center = (f.p[0] + f.p[2]) * 0.5;
                assert!(f.normal.dot(center) > 0.9, "{f:?}");
                assert_eq!((f.uv[0], f.uv[2]), (Vec2::ZERO, Vec2::ONE));
            }
        }
    }
    #[test]
    fn mirrored_skins_swap_the_sides() {
        let size = Vec3::new(4.0, 12.0, 4.0);
        let skin = Skin { origin: Vec2::ZERO, size, sheet: Vec2::new(64.0, 32.0), upright: false };
        let sides = |mirrored| {
            let mut faces = Vec::new();
            cuboid(&mut faces, &Mat4::IDENTITY, Vec3::ZERO, Vec3::ONE, 0, Some(skin), mirrored);
            faces
        };
        let (plain, mirror) = (sides(false), sides(true));
        assert_eq!(plain[0].uv[0], mirror[1].uv[1]);
        assert_eq!((plain[4].uv[0], plain[4].uv[1]), (mirror[4].uv[1], mirror[4].uv[0]));
        assert_eq!(plain[4].uv[0] * skin.sheet, Vec2::splat(4.0));
    }
}
