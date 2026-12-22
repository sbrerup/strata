//! Which sides of a block show, and how bright they are. The 3D view, pictures drawn
//! without a graphics card and cut planes all use these rules.

use crate::{Face, Look, Model};
use glam::Vec3;
use strata_core::{DIRS, Id, Pos};

/// Toward the sun: (-0.55, 1, 0.48) with length 1.
pub const SUN: Vec3 = Vec3::new(-0.444_227_85, 0.807_687, 0.387_689_76);
/// How much a corner loses for each of up to three steps of darkness.
pub const CORNER: f32 = 0.102;
/// Blocks of the surveyed site are drawn darker than the design.
pub const SURVEY: f32 = 0.65;
/// How strongly shadows and the night act on blocks and on furnishings. Bright ones have none.
pub const BLOCK_SHADOW: f32 = 0.84;
pub const DETAIL_SHADOW: f32 = 0.78;

/// Whether the block `next` on the other side of a culled face hides it.
pub fn covered(id: Id, glass: bool, next: Id, next_solid: bool) -> bool {
    !next.is_air() && (next_solid || (next == id && glass))
}
/// Sunlight on a side of a block.
pub fn light(normal: Vec3, bright: bool) -> f32 {
    if bright {
        return 1.32;
    }
    0.691 + 0.307 * normal.dot(SUN).max(0.0) + 0.09 * normal.y + 0.065 * normal.z.max(0.0)
}
/// Sunlight on a side of an item frame, a stand, a sign's text and other furnishings.
pub fn detail_light(normal: Vec3, bright: bool) -> f32 {
    if bright { 1.0 } else { 0.76 + 0.28 * normal.dot(SUN).max(0.0) }
}
/// How dark each corner of a face is, 0 to 3. `solid` answers for a cell relative to
/// the block. Faces inside a block have no corners to darken.
pub fn corners(face: &Face, solid: impl Fn(Pos) -> bool) -> [u8; 4] {
    let Some(cull) = face.cull else { return [0; 4] };
    let a = (cull as usize / 2 + 1) % 3;
    let b = (a + 1) % 3;
    let front = DIRS[cull as usize];
    face.p.map(|p| {
        let toward = |axis: usize| Pos::AXES[axis] * if p[axis] > 0.5 { 1 } else { -1 };
        let (dx, dy) = (toward(a), toward(b));
        let count = u8::from(solid(front + dx)) + u8::from(solid(front + dy));
        count + u8::from(count == 2 || solid(front + dx + dy))
    })
}
/// The brightness of the four corners of a face.
pub fn shades(face: &Face, bright: bool, survey: bool, solid: impl Fn(Pos) -> bool) -> [f32; 4] {
    let base = light(face.normal, bright) * if survey { SURVEY } else { 1.0 };
    if bright {
        return [base; 4];
    }
    corners(face, solid).map(|n| base * (1.0 - CORNER * f32::from(n)))
}
/// Every visible face of the block at `p` with the brightness of its corners. `read`
/// gives the block that is seen at a cell, air where a cut plane hides it.
pub fn faces<'a>(
    look: &Look,
    p: Pos,
    id: Id,
    model: &'a Model,
    survey: bool,
    read: impl Fn(Pos) -> Id,
    mut each: impl FnMut(&'a Face, [f32; 4]),
) {
    let solid = |id: Id| !id.is_air() && look.model(id).solid;
    for face in &model.faces {
        if let Some(cull) = face.cull {
            let next = read(p + DIRS[cull as usize]);
            if covered(id, model.glass, next, solid(next)) {
                continue;
            }
        }
        each(face, shades(face, model.bright, survey, |d| solid(read(p + d))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Assets;
    use strata_core::block;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }
    #[test]
    fn sunlight() {
        assert!(SUN.abs_diff_eq(Vec3::new(-0.55, 1.0, 0.48).normalize(), 1e-6));
        assert!(near(light(Vec3::Y, false), 0.691 + 0.307 * SUN.y + 0.09));
        assert!(near(light(Vec3::NEG_Y, false), 0.601));
        assert!(near(light(Vec3::Z, false), 0.691 + 0.307 * SUN.z + 0.065));
        assert!(near(light(Vec3::NEG_Z, false), 0.691));
        assert_eq!((light(Vec3::Y, true), detail_light(Vec3::X, true)), (1.32, 1.0));
        assert!(near(detail_light(SUN, false), 1.04) && near(detail_light(-SUN, false), 0.76));
    }
    #[test]
    fn hidden_sides() {
        let [glass, red, stone] = ["glass", "red_stained_glass", "stone"].map(block);
        assert!(covered(glass, true, glass, false), "no walls inside a glass block");
        assert!(!covered(glass, true, red, false) && covered(glass, true, stone, true));
        assert!(!covered(stone, false, Id::AIR, true) && !covered(stone, false, glass, false));
    }
    #[test]
    fn dark_corners() {
        let look = Assets::without_client().look();
        let up = look.model(block("stone")).faces[2];
        // One neighbor above to the east, then a second to the south that closes the corner.
        let east = |d: Pos| d == Pos::new(1, 1, 0);
        assert_eq!(corners(&up, east), up.p.map(|p| u8::from(p.x > 0.5)));
        let both = |d: Pos| east(d) || d == Pos::new(0, 1, 1);
        let count = |p: Vec3| match (p.x > 0.5, p.z > 0.5) {
            (true, true) => 3,
            (false, false) => 0,
            _ => 1,
        };
        assert_eq!(corners(&up, both), up.p.map(count));
        assert_eq!(corners(&Face { cull: None, ..up }, |_| true), [0; 4]);
        let base = light(Vec3::Y, false);
        assert!(shades(&up, false, true, |_| true).iter().all(|s| near(*s, base * 0.65 * (1.0 - 0.306))));
        assert_eq!(shades(&up, true, false, |_| true), [1.32; 4]);
    }
}
