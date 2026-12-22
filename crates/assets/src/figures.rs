//! Heads, statues, pots, shulker boxes and other blocks that the game draws with code.
//!
//! The boxes have the numbers of the game's own models, in sixteenths of a block. In those
//! of mobs Y points down and the front is toward low Z.

use crate::geometry::{Skin, corners, cuboid, dir, quad, turn};
use crate::special::placed;
use crate::{Face, Look};
use glam::{Mat4, Vec2, Vec3, vec3};
use strata_core::Id;

/// Low corner, size, place on the sheet, and how much larger the box is drawn.
type Part = ([f32; 3], [f32; 3], [f32; 2], f32);
/// Where a limb is joined to the one before it, and its turn in degrees around X, Y and Z.
type Joint = ([f32; 3], [f32; 3]);
type Limb = (&'static [Joint], &'static [Part]);

const HEAD: Part = ([-4.0, -8.0, -4.0], [8.0; 3], [0.0; 2], 0.0);
const HAT: Part = ([-4.0, -8.0, -4.0], [8.0; 3], [32.0, 0.0], 0.25);
const PIGLIN: [Limb; 3] = [
    (
        &[],
        &[
            ([-5.0, -8.0, -4.0], [10.0, 8.0, 8.0], [0.0, 0.0], 0.0),
            ([-2.0, -4.0, -5.0], [4.0, 4.0, 1.0], [31.0, 1.0], 0.0),
            ([2.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2.0, 4.0], 0.0),
            ([-3.0, -2.0, -5.0], [1.0, 2.0, 1.0], [2.0, 0.0], 0.0),
        ],
    ),
    (&[([4.5, -6.0, 0.0], [0.0, 0.0, -40.107])], &[([0.0, 0.0, -2.0], [1.0, 5.0, 4.0], [51.0, 6.0], 0.0)]),
    (&[([-4.5, -6.0, 0.0], [0.0, 0.0, 40.107])], &[([-1.0, 0.0, -2.0], [1.0, 5.0, 4.0], [39.0, 6.0], 0.0)]),
];
/// The sheet of the dragon is four times as large as a tile, so each group of boxes names
/// the part of the sheet that it needs.
const DRAGON: [(&str, &[Part]); 4] = [
    ("#176,30", &[([-6.0, -1.0, -24.0], [12.0, 5.0, 16.0], [0.0, 14.0], 0.0)]),
    (
        "#112,0",
        &[
            ([-8.0, -8.0, -10.0], [16.0; 3], [0.0, 30.0], 0.0),
            ([-5.0, -3.0, -22.0], [2.0, 2.0, 4.0], [0.0; 2], 0.0),
            ([3.0, -3.0, -22.0], [2.0, 2.0, 4.0], [0.0; 2], 0.0),
        ],
    ),
    (
        "#0,0",
        &[
            ([-5.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0.0; 2], 0.0),
            ([3.0, -12.0, -4.0], [2.0, 4.0, 6.0], [0.0; 2], 0.0),
        ],
    ),
    // The jaw, which hangs from its own joint.
    ("#176,30", &[([-6.0, 0.0, -16.0], [12.0, 4.0, 16.0], [0.0, 35.0], 0.0)]),
];

const GOLEM_HEAD: [Part; 4] = [
    ([-4.0, -5.0, -5.0], [8.0, 5.0, 10.0], [0.0, 0.0], 0.015),
    ([-1.0, -2.0, -6.0], [2.0, 3.0, 2.0], [56.0, 0.0], 0.0),
    ([-1.0, -9.0, -1.0], [2.0, 4.0, 2.0], [37.0, 8.0], -0.015),
    ([-2.0, -13.0, -2.0], [4.0; 3], [37.0, 0.0], -0.015),
];
const RIGHT_ARM: [f32; 2] = [36.0, 16.0];
const LEFT_ARM: [f32; 2] = [50.0, 16.0];
const RIGHT_LEG: [f32; 2] = [0.0, 27.0];
const LEFT_LEG: [f32; 2] = [16.0, 27.0];
const ARM: [f32; 3] = [3.0, 10.0, 4.0];
const LEG: [f32; 3] = [4.0, 5.0, 4.0];
/// The stars of the End, which the game moves in many colored layers.
const SKY: (&str, Option<[u8; 3]>) = ("entity/end_portal/end_portal#0,0", Some([0x7c, 0xe6, 0xd4]));
const NONE: [f32; 3] = [0.0; 3];

const STANDING: [Limb; 6] = [
    (&[([0.0, -5.0, 0.0], NONE)], &[([-4.0, -6.0, -3.0], [8.0, 6.0, 6.0], [0.0, 15.0], 0.0)]),
    (&[([0.0, -11.0, 0.0], NONE)], &GOLEM_HEAD),
    (&[([-4.0, -11.0, 0.0], NONE)], &[([-3.0, -1.0, -2.0], ARM, RIGHT_ARM, 0.0)]),
    (&[([4.0, -11.0, 0.0], NONE)], &[([0.0, -1.0, -2.0], ARM, LEFT_ARM, 0.0)]),
    (&[([0.0, -5.0, 0.0], NONE)], &[([-4.0, 0.0, -2.0], LEG, RIGHT_LEG, 0.0)]),
    (&[([0.0, -5.0, 0.0], NONE)], &[([0.0, 0.0, -2.0], LEG, LEFT_LEG, 0.0)]),
];
const RUNNING: [Limb; 6] = [
    (
        &[([0.036, -4.9, 0.7], [6.898, -0.367, -4.463])],
        &[([-4.02, -6.116, -3.5], [8.0, 6.0, 6.0], [0.0, 15.0], 0.0)],
    ),
    (&[([-0.364, -10.7, -1.8], NONE)], &GOLEM_HEAD),
    (&[([-4.364, -11.248, -1.62], [57.5, 0.0, 0.0])], &[([-3.052, -1.11, -2.036], ARM, RIGHT_ARM, 0.0)]),
    (&[([3.668, -11.0, 0.0], [-49.93, -3.065, -2.573])], &[([0.032, -1.1, -2.0], ARM, LEFT_ARM, 0.0)]),
    (&[([-2.016, -5.0, -0.9], [-50.0, 0.0, 0.0])], &[([-1.856, -0.1, -1.09], LEG, RIGHT_LEG, 0.0)]),
    (&[([1.936, -5.0, 0.0], [45.0, 0.0, 0.0])], &[([-2.088, -0.1, -2.0], LEG, LEFT_LEG, 0.0)]),
];
const SITTING: [Limb; 7] = [
    (
        &[([0.0, -3.0, 2.325], NONE)],
        &[
            ([-3.0, -4.0, -4.525], [6.0, 1.0, 6.0], [3.0, 19.0], 0.0),
            ([-4.0, -3.0, -3.525], [8.0, 6.0, 6.0], [0.0, 15.0], 0.0),
        ],
    ),
    (
        &[([0.0, -4.0, -2.0], [0.0, 0.0, 180.0])],
        &[([-4.0, -3.0, -2.2], [8.0, 6.0, 3.0], [3.0, 18.0], -0.015)],
    ),
    (&[([0.0, -7.0, -0.2], NONE)], &GOLEM_HEAD),
    (
        &[([-4.0, -8.6, 0.525], [25.0, 0.0, 0.0]), ([0.0, 0.0893, 0.1198], [-60.0, 0.0, 0.0])],
        &[([-3.075, -0.9733, -1.9966], ARM, RIGHT_ARM, 0.0)],
    ),
    (
        &[([4.0, -8.6, 0.625], [25.0, 0.0, 0.0]), ([0.0, -0.0015, -0.0808], [-60.0, 0.0, 0.0])],
        &[([0.075, -1.0443, -1.8997], ARM, LEFT_ARM, 0.0)],
    ),
    (&[([-2.05, -4.0, -1.0], [-90.0, 0.0, 0.0])], &[([-2.0, 0.975, 0.0], LEG, RIGHT_LEG, 0.0)]),
    (&[([2.05, -4.0, -1.0], [-90.0, 0.0, 0.0])], &[([-2.0, 0.975, 0.0], LEG, LEFT_LEG, 0.0)]),
];
const STAR: [Limb; 6] = [
    STANDING[0],
    STANDING[1],
    (&[([-3.0, -10.0, 0.0], [0.0, 0.0, 110.0])], &[([-1.5, -5.0, -2.0], ARM, RIGHT_ARM, 0.0)]),
    (&[([3.0, -10.0, 0.0], [0.0, 0.0, -110.0])], &[([-1.5, -5.0, -2.0], ARM, LEFT_ARM, 0.0)]),
    (&[([-2.65, -3.0, 0.01], [0.0, 0.0, 15.0])], &[([-2.0, -2.5, -2.0], LEG, RIGHT_LEG, 0.0)]),
    (&[([2.65, -3.0, 0.0], [0.0, 0.0, -15.0])], &[([-2.0, -2.5, -2.0], LEG, LEFT_LEG, 0.0)]),
];

/// A joint of a mob, turned over to have Y up and the front to the south.
fn joint(m: Mat4, (at, by): &Joint) -> Mat4 {
    let spin = [(2, -by[2]), (1, -by[1]), (0, by[0])].map(|(axis, angle)| turn(axis, angle));
    m * Mat4::from_translation(vec3(at[0], -at[1], -at[2])) * Mat4::from_mat3(spin[0] * spin[1] * spin[2])
}
fn mob(out: &mut Vec<Face>, m: &Mat4, texture: u16, sheet: [f32; 2], parts: &[Part]) {
    for (lo, size, origin, grow) in parts {
        let (lo, size) = (Vec3::from(*lo), Vec3::from(*size));
        let hi = lo + size;
        let (lo, hi) = (vec3(lo.x, -hi.y, -hi.z) - *grow, vec3(hi.x, -lo.y, -lo.z) + *grow);
        let skin = Skin { origin: Vec2::from(*origin), size, sheet: Vec2::from(sheet), upright: false };
        cuboid(out, m, lo, hi, texture, Some(skin));
    }
}
fn limbs(out: &mut Vec<Face>, m: &Mat4, texture: u16, limbs: &[Limb]) {
    for (joints, parts) in limbs {
        mob(out, &joints.iter().fold(*m, joint), texture, [64.0; 2], parts);
    }
}
fn at(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(vec3(x, y, z))
}
fn spin(axis: usize, degrees: f32) -> Mat4 {
    Mat4::from_mat3(turn(axis, degrees))
}

fn head(look: &Look, out: &mut Vec<Face>, kind: &str, m: &Mat4) {
    let texture = |name: &str| look.texture(&format!("entity/{name}"), None);
    let mut simple = |name: &str, sheet: [f32; 2], parts: &[Part]| mob(out, m, texture(name), sheet, parts);
    match kind {
        "skeleton" => simple("skeleton/skeleton", [64.0, 32.0], &[HEAD]),
        "wither_skeleton" => simple("skeleton/wither_skeleton", [64.0, 32.0], &[HEAD]),
        "creeper" => simple("creeper/creeper", [64.0, 32.0], &[HEAD]),
        "zombie" => simple("zombie/zombie", [64.0; 2], &[HEAD, HAT]),
        "player" => simple("player/wide/steve", [64.0; 2], &[HEAD, HAT]),
        "piglin" => limbs(out, m, texture("piglin/piglin"), &PIGLIN),
        "dragon" => {
            let skull = *m * at(0.0, 7.98667, 0.0) * Mat4::from_scale(Vec3::splat(0.75));
            let jaw = joint(skull, &([0.0, 4.0, -8.0], [11.459, 0.0, 0.0]));
            for (i, (part, boxes)) in DRAGON.iter().enumerate() {
                let sheet = texture(&format!("enderdragon/dragon{part}"));
                mob(out, if i == 3 { &jaw } else { &skull }, sheet, [64.0; 2], boxes);
            }
        }
        _ => {}
    }
}
fn golem(look: &Look, out: &mut Vec<Face>, age: &str, pose: &str, m: &Mat4) {
    let texture = look.texture(&format!("entity/copper_golem/copper_golem{age}"), None);
    let pose: &[Limb] = match pose {
        "sitting" => &SITTING,
        "running" => &RUNNING,
        "star" => &STAR,
        _ => &STANDING,
    };
    limbs(out, m, texture, pose);
}
fn pot(look: &Look, out: &mut Vec<Face>, m: &Mat4) {
    let base = look.texture("entity/decorated_pot/decorated_pot_base", None);
    let side = look.texture("entity/decorated_pot/decorated_pot_side", None);
    let rim = [
        ([4.0, 17.0, 4.0], [8.0, 3.0, 8.0], [0.0, 0.0], -0.1),
        ([5.0, 20.0, 5.0], [6.0, 1.0, 6.0], [0.0, 5.0], 0.2),
    ];
    mob(out, &(*m * at(-8.0, 37.0, 8.0)), base, [32.0; 2], &rim);
    let first = out.len();
    cuboid(out, m, vec3(-7.0, 0.0, -7.0), vec3(7.0, 16.0, 7.0), side, None);
    for (i, f) in out[first..].iter_mut().enumerate() {
        let (origin, span) = match i {
            2 => (Vec2::new(14.0, 27.0) / 32.0, Vec2::new(14.0, -14.0) / 32.0),
            3 => (Vec2::new(0.0, 13.0) / 32.0, Vec2::splat(14.0 / 32.0)),
            _ => (Vec2::new(1.0 / 16.0, 0.0), Vec2::new(14.0 / 16.0, 1.0)),
        };
        f.uv = corners(origin, span);
        if i / 2 == 1 {
            f.texture = base;
        }
    }
}
/// The lid hangs over the lower half. The gaps in its edge show what is behind it.
fn shulker_box(look: &Look, out: &mut Vec<Face>, color: Option<&str>, facing: &str) {
    let texture = match color {
        Some(color) => look.texture(&format!("entity/shulker/shulker_{color}"), None),
        None => look.texture("entity/shulker/shulker", None),
    };
    let tipped = match facing {
        "down" => spin(0, 180.0),
        "south" => spin(0, 90.0),
        "north" => spin(0, 90.0) * spin(2, 180.0),
        "west" => spin(0, 90.0) * spin(2, 90.0),
        "east" => spin(0, 90.0) * spin(2, -90.0),
        _ => Mat4::IDENTITY,
    };
    let m = Mat4::from_scale(Vec3::splat(1.0 / 16.0)) * at(8.0, 8.0, 8.0) * tipped;
    mob(out, &m, texture, [64.0; 2], &[([-8.0, 0.0, -8.0], [16.0, 8.0, 16.0], [0.0, 28.0], 0.0)]);
    for f in &mut *out {
        // Behind the lid where both are at the same place.
        let inward = f.normal * 0.002;
        f.p = f.p.map(|p| if (p - 0.5).dot(f.normal) > 0.49 { p - inward } else { p });
    }
    mob(out, &m, texture, [64.0; 2], &[([-8.0; 3], [16.0, 12.0, 16.0], [0.0; 2], 0.0)]);
    // Nobody sees the inside.
    out.remove(9);
    out.remove(2);
}
/// Boxes for a block whose model file is empty. Nothing for any other block.
pub fn faces(look: &Look, id: Id, out: &mut Vec<Face>) {
    let (Some(_), name) = (id.options(), id.short()) else { return };
    let (m, turned) = (placed(id), placed(id) * spin(1, 180.0));
    let first = out.len();
    let wall = name.strip_suffix("_wall_head").or(name.strip_suffix("_wall_skull"));
    let whole = |out: &mut Vec<Face>, lo: Vec3, hi: Vec3, (texture, tint): (&str, Option<[u8; 3]>)| {
        cuboid(out, &Mat4::IDENTITY, lo, hi, look.texture(texture, tint), None);
    };
    let sprite = |name: &str| format!("item/{name}");
    match name {
        _ if wall.is_some() => head(look, out, wall.unwrap_or(""), &(m * at(0.0, 4.0, -4.0))),
        "decorated_pot" => pot(look, out, &turned),
        "conduit" => {
            let texture = look.texture("entity/conduit/base", None);
            let (size, sheet) = (Vec3::splat(6.0), Vec2::new(32.0, 16.0));
            let skin = Skin { origin: Vec2::ZERO, size, sheet, upright: true };
            let m = m * at(0.0, 8.0, 0.0);
            cuboid(out, &m, Vec3::splat(-3.0), Vec3::splat(3.0), texture, Some(skin));
        }
        "end_portal" => {
            let texture = look.texture(SKY.0, SKY.1);
            let uv = corners(Vec2::ZERO, Vec2::ONE);
            let flat =
                |y: f32, down: Vec3| quad(&Mat4::IDENTITY, vec3(0.5, y, 0.5), Vec3::X, down, texture, uv);
            out.extend([flat(0.75, Vec3::Z), flat(0.375, Vec3::NEG_Z)]);
        }
        "end_gateway" => whole(out, Vec3::ZERO, Vec3::ONE, SKY),
        // The game shows these only to builders who hold one, as a floating item.
        "barrier" => whole(out, Vec3::ZERO, Vec3::ONE, (&sprite(name), None)),
        "structure_void" => whole(out, Vec3::splat(0.25), Vec3::splat(0.75), (&sprite(name), None)),
        "light" => {
            let level = sprite(&format!("light_{:0>2}", id.prop("level")));
            whole(out, Vec3::splat(0.25), Vec3::splat(0.75), (&level, None));
        }
        _ => {
            if let Some(kind) = name.strip_suffix("_head").or(name.strip_suffix("_skull")) {
                head(look, out, kind, &turned);
            } else if let Some(age) = name.strip_suffix("copper_golem_statue") {
                let age = age.strip_prefix("waxed_").unwrap_or(age).trim_end_matches('_');
                let age = if age.is_empty() { String::new() } else { format!("_{age}") };
                golem(look, out, &age, id.prop("copper_golem_pose"), &m);
            } else if let Some(color) = name.strip_suffix("shulker_box") {
                shulker_box(look, out, color.strip_suffix('_'), id.prop("facing"));
            }
        }
    }
    // Sides on the edge of the cell are hidden by a solid neighbor.
    for f in &mut out[first..] {
        let flush = |i: usize| f.p.iter().all(|p| ((*p - 0.5).dot(dir(i)) - 0.5).abs() < 3e-3);
        f.cull = (0..6).find(|i| f.normal.dot(dir(*i)) > 0.99 && flush(*i)).map(|i| i as u8);
    }
}

/// An open or closed book. `open` is how far each cover is from the middle, in radians.
fn book(look: &Look, out: &mut Vec<Face>, m: &Mat4, open: f32) {
    let texture = look.texture("entity/enchantment/enchanting_table_book", None);
    let mut sheet = |m: Mat4, lo: [f32; 3], size: [f32; 3], origin: [f32; 2]| {
        let (lo, size) = (Vec3::from(lo), Vec3::from(size));
        // The game makes covers and leaves flat. Their two sides would then flicker.
        let thick = Vec3::Z * if size.z == 0.0 { 0.05 } else { 0.0 };
        let skin = Skin { origin: Vec2::from(origin), size, sheet: Vec2::new(64.0, 32.0), upright: true };
        cuboid(out, &m, lo - thick, lo + size + thick, texture, Some(skin));
    };
    let y = |angle: f32| *m * Mat4::from_rotation_y(angle);
    let hinge = |angle: f32| *m * at(open.sin(), 0.0, 0.0) * Mat4::from_rotation_y(angle);
    sheet(
        *m * at(0.0, 0.0, -1.0) * spin(1, 180.0 + open.to_degrees()),
        [-6.0, -5.0, 0.0],
        [6.0, 10.0, 0.0],
        [0.0, 0.0],
    );
    sheet(
        *m * at(0.0, 0.0, 1.0) * spin(1, -open.to_degrees()),
        [0.0, -5.0, 0.0],
        [6.0, 10.0, 0.0],
        [16.0, 0.0],
    );
    sheet(y(std::f32::consts::FRAC_PI_2), [-1.0, -5.0, 0.0], [2.0, 10.0, 0.0], [12.0, 0.0]);
    sheet(hinge(open), [0.0, -4.0, -0.99], [5.0, 8.0, 1.0], [0.0, 10.0]);
    sheet(hinge(-open), [0.0, -4.0, -0.01], [5.0, 8.0, 1.0], [12.0, 10.0]);
}
/// What the game draws in addition to a model file: the bell in its frame, and books.
pub fn extra(look: &Look, id: Id, out: &mut Vec<Face>) {
    let m = placed(id);
    match id.short() {
        "bell" => {
            let texture = look.texture("entity/bell/bell_body", None);
            for (lo, hi, v) in [
                (vec3(-3.0, 6.0, -3.0), vec3(3.0, 13.0, 3.0), 0.0),
                (vec3(-4.0, 4.0, -4.0), vec3(4.0, 6.0, 4.0), 13.0),
            ] {
                let skin = Skin {
                    origin: Vec2::new(0.0, v),
                    size: hi - lo,
                    sheet: Vec2::splat(32.0),
                    upright: true,
                };
                cuboid(out, &m, lo, hi, texture, Some(skin));
            }
        }
        "lectern" if id.prop("has_book") == "true" => {
            // It lies on the slope, with its back toward the front of the stand.
            let m = m * at(0.0, 17.0, 0.0) * spin(1, -90.0) * spin(2, 67.5) * at(0.0, -2.0, 0.0);
            book(look, out, &m, 1.5);
        }
        "enchanting_table" => {
            book(look, out, &(m * at(0.0, 13.6, 0.0) * spin(2, 80.0)), 0.0);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Assets, Model};
    use std::sync::Arc;
    use strata_core::{block, block::registry};

    fn model(name: &str) -> Arc<Model> {
        Assets::without_client().model(block(name))
    }
    fn ends(faces: &[Face]) -> (Vec3, Vec3) {
        let points = || faces.iter().flat_map(|f| f.p);
        (points().fold(Vec3::MAX, Vec3::min) * 16.0, points().fold(Vec3::MIN, Vec3::max) * 16.0)
    }
    #[test]
    fn heads_look_the_right_way() {
        // The face is at (8, 8) of the sheet, 8 by 8 pixels.
        let front = |name: &str| {
            let model = model(name);
            let sheet =
                if name.starts_with("player") { vec3(64.0, 64.0, 0.0) } else { vec3(64.0, 32.0, 0.0) };
            let face = model.faces[..6].iter().find(|f| f.uv[0] * sheet.truncate() == Vec2::splat(8.0));
            face.unwrap().normal
        };
        for (name, to) in [
            ("skeleton_skull", Vec3::NEG_Z),
            ("player_head[rotation=4]", Vec3::X),
            ("creeper_head[rotation=8]", Vec3::Z),
            ("wither_skeleton_wall_skull[facing=west]", Vec3::NEG_X),
            ("player_wall_head[facing=south]", Vec3::Z),
        ] {
            assert!(front(name).abs_diff_eq(to, 1e-5), "{name} looks {}", front(name));
        }
        let near =
            |a: (Vec3, Vec3), lo: Vec3, hi: Vec3| a.0.abs_diff_eq(lo, 1e-3) && a.1.abs_diff_eq(hi, 1e-3);
        let skull = model("skeleton_skull");
        assert!(near(ends(&skull.faces), vec3(4.0, 0.0, 4.0), vec3(12.0, 8.0, 12.0)));
        assert_eq!((skull.pick.len(), skull.solid), (1, false));
        // On a wall it touches the block behind it.
        let hung = ends(&model("skeleton_wall_skull[facing=south]").faces);
        assert!(near(hung, vec3(4.0, 4.0, 0.0), vec3(12.0, 12.0, 8.0)), "{hung:?}");
        let hung = ends(&model("skeleton_wall_skull[facing=east]").faces);
        assert!(near(hung, vec3(0.0, 4.0, 4.0), vec3(8.0, 12.0, 12.0)), "{hung:?}");
    }
    #[test]
    fn blocks_drawn_with_code_have_a_shape() {
        let kinds = ["_skull", "_head", "golem_statue", "decorated_pot", "conduit"];
        let names: Vec<_> = registry()
            .keys()
            .filter(|n| kinds.iter().any(|k| n.ends_with(k)) && *n != "piston_head")
            .collect();
        assert_eq!(names.len(), 14 + 8 + 2);
        for name in names {
            let model = model(name);
            assert!(!model.solid && !model.pick.is_empty(), "{name}");
            assert!(
                model.faces.len().is_multiple_of(6) && model.faces.iter().all(|f| f.normal.is_normalized()),
                "{name}"
            );
            assert!(
                model.pick.iter().all(|(lo, hi)| lo.cmpge(Vec3::ZERO).all() && hi.cmple(Vec3::ONE).all())
            );
        }
        let poses = ["standing", "sitting", "running", "star"]
            .map(|p| ends(&model(&format!("copper_golem_statue[facing=south,copper_golem_pose={p}]")).faces));
        for (i, (lo, hi)) in poses.iter().enumerate() {
            assert!((-0.5..0.6).contains(&lo.y) && (18.0..24.1).contains(&hi.y), "{i}: {lo} {hi}");
            assert!(lo.x > -1.0 && hi.x < 17.0 && lo.z > 0.0 && hi.z < 16.1, "{i}: {lo} {hi}");
            assert!(poses[..i].iter().all(|other| other != &poses[i]), "every pose is its own");
        }
    }
    #[test]
    fn what_hides_its_neighbors() {
        for name in
            ["shulker_box", "red_shulker_box[facing=down]", "blue_shulker_box[facing=east]", "end_gateway"]
        {
            let model = model(name);
            assert!(model.solid && model.pick.is_empty(), "{name}");
            assert!(model.faces.iter().all(|f| f.cull.is_some()), "{name}");
            assert_eq!(ends(&model.faces), (Vec3::ZERO, Vec3::splat(16.0)), "{name}");
        }
        for name in ["barrier", "light", "structure_void", "end_portal", "bubble_column"] {
            assert!(!model(name).solid, "{name} hides the floor below it");
        }
        assert_eq!(model("barrier").pick.len(), 1);
        assert_eq!(model("end_portal").pick, [(vec3(0.0, 0.375, 0.0), vec3(1.0, 0.75, 1.0))]);
    }
}
