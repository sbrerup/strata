//! Beds, banners, signs and chests for clients that draw them without a block model.

use crate::geometry::{Skin, cuboid, turn};
use crate::{Face, Look, dye};
use glam::{Mat4, Vec2, Vec3, vec3};
use strata_core::Id;

/// Sixteenths of a block from the middle of the floor, with the front to the south.
pub fn placed(id: Id) -> Mat4 {
    let turned = match id.prop("facing") {
        "west" => 90.0,
        "north" => 180.0,
        "east" => 270.0,
        _ => id.prop("rotation").parse::<u8>().map_or(0.0, |n| f32::from(n % 16) * 22.5),
    };
    let spin = Mat4::from_mat3(turn(1, -turned));
    Mat4::from_translation(vec3(0.5, 0.0, 0.5)) * spin * Mat4::from_scale(Vec3::splat(1.0 / 16.0))
}

/// Adds six faces for each box, or nothing for any other block.
pub fn faces(look: &Look, id: Id, out: &mut Vec<Face>) {
    let (Some(_), name, m) = (id.options(), id.short(), placed(id)) else { return };
    let mut add = |m: &Mat4, lo: Vec3, hi: Vec3, texture| cuboid(out, m, lo, hi, texture, None);
    if let (Some(color), "head" | "foot") = (name.strip_suffix("_bed"), id.prop("part")) {
        // Nine sixteenths high, like the bed one walks on.
        let head = id.prop("part") == "head";
        let wood = look.texture("block/oak_planks", None);
        let cover = look.texture("block/white_wool", Some(dye(color)));
        let z = if head { 5.0 } else { -8.0 };
        for x in [-8.0, 5.0] {
            add(&m, vec3(x, 0.0, z), vec3(x + 3.0, 3.0, z + 3.0), wood);
        }
        add(&m, vec3(-8.0, 3.0, -8.0), vec3(8.0, 5.0, 8.0), wood);
        add(&m, vec3(-8.0, 5.0, -8.0), vec3(8.0, 9.0, if head { 2.0 } else { 8.0 }), cover);
        if head {
            let pillow = look.texture("block/white_wool", None);
            add(&m, vec3(-8.0, 5.0, 2.0), vec3(8.0, 9.0, 8.0), pillow);
        }
    } else if let Some(color) = name.strip_suffix("_banner") {
        let hanging = color.strip_suffix("_wall");
        let wood = look.texture("block/oak_planks", None);
        let cloth = look.texture("block/white_wool", Some(dye(hanging.unwrap_or(color))));
        let top = if hanging.is_some() { vec3(0.0, 16.0, -6.0) } else { vec3(0.0, 30.0, 0.0) };
        let frame = m * Mat4::from_translation(top) * Mat4::from_scale(Vec3::splat(2.0 / 3.0));
        if hanging.is_none() {
            let r = 2.0 / 3.0;
            add(&m, vec3(-r, 0.0, -r), vec3(r, 30.0, r), wood);
        }
        add(&frame, vec3(-10.0, -1.0, -1.0), vec3(10.0, 1.0, 1.0), wood);
        add(&frame, vec3(-10.0, -40.0, 1.0), vec3(10.0, 0.0, 2.0), cloth);
    } else if let Some(kind) = name.strip_suffix("_sign") {
        let (kind, hanging) = kind.strip_suffix("_hanging").map_or((kind, false), |k| (k, true));
        let (kind, wall) = kind.strip_suffix("_wall").map_or((kind, false), |k| (k, true));
        let wood = look.texture(&format!("block/{kind}_planks"), None);
        if hanging {
            add(&m, vec3(-7.0, 0.0, -1.0), vec3(7.0, 10.0, 1.0), wood);
            for x in [-5.0, 5.0] {
                add(&m, vec3(x - 0.4, 10.0, -0.4), vec3(x + 0.4, 16.0, 0.4), wood);
            }
            return;
        }
        let by = if wall { vec3(0.0, -5.0, -7.0) } else { Vec3::ZERO };
        if !wall {
            add(&m, vec3(-0.67, 0.0, -0.67), vec3(0.67, 9.34, 0.67), wood);
        }
        add(&m, by + vec3(-8.0, 9.333, -0.667), by + vec3(8.0, 17.333, 0.667), wood);
    } else if name == "chest"
        || matches!(name, "trapped_chest" | "ender_chest")
        || name.ends_with("copper_chest")
    {
        let kind = match name.strip_prefix("waxed_").unwrap_or(name) {
            "chest" => "normal",
            "trapped_chest" => "trapped",
            "ender_chest" => "ender",
            "exposed_copper_chest" => "copper_exposed",
            "weathered_copper_chest" => "copper_weathered",
            "oxidized_copper_chest" => "copper_oxidized",
            _ => "copper",
        };
        // A left half that faces south has its partner to the west.
        let (half, lo, hi, lock) = match id.prop("type") {
            "left" => ("_left", -8.0, 7.0, (-8.0, -7.0)),
            "right" => ("_right", -7.0, 8.0, (7.0, 8.0)),
            _ => ("", -7.0, 7.0, (-1.0, 1.0)),
        };
        let texture = look.texture(&format!("entity/chest/{kind}{half}"), None);
        let mut add = |lo: Vec3, hi: Vec3, v: f32| {
            let sheet = Vec2::splat(64.0);
            let skin = Skin { origin: Vec2::new(0.0, v), size: hi - lo, sheet, upright: true };
            cuboid(out, &m, lo, hi, texture, Some(skin));
        };
        add(vec3(lo, 0.0, -7.0), vec3(hi, 10.0, 7.0), 19.0);
        add(vec3(lo, 9.0, -7.0), vec3(hi, 14.0, 7.0), 0.0);
        add(vec3(lock.0, 7.0, 7.0), vec3(lock.1, 11.0, 8.0), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use crate::{Assets, Face};
    use glam::{Vec2, Vec3};
    use strata_core::block;

    /// The lowest and highest corner of each box.
    fn boxes(name: &str) -> Vec<(Vec3, Vec3)> {
        let faces = &Assets::without_client().model(block(name)).faces;
        let ends = |f: &[Face]| {
            let points = || f.iter().flat_map(|f| f.p);
            (points().fold(Vec3::MAX, Vec3::min) * 16.0, points().fold(Vec3::MIN, Vec3::max) * 16.0)
        };
        faces.chunks(6).map(ends).collect()
    }
    #[test]
    fn chest_halves_meet() {
        let [left, right] = ["left", "right"].map(|t| boxes(&format!("chest[facing=south,type={t}]")));
        // The partner of a left half is to the west: it touches that side of its cell,
        // and the lock sits where the two meet.
        assert_eq!(left[1], (Vec3::new(0.0, 9.0, 1.0), Vec3::new(15.0, 14.0, 15.0)));
        assert_eq!(left[2], (Vec3::new(0.0, 7.0, 15.0), Vec3::new(1.0, 11.0, 16.0)));
        assert_eq!(right[1], (Vec3::new(1.0, 9.0, 1.0), Vec3::new(16.0, 14.0, 15.0)));
        assert_eq!(right[2], (Vec3::new(15.0, 7.0, 15.0), Vec3::new(16.0, 11.0, 16.0)));
        let north = boxes("chest[type=left]");
        assert_eq!((north[0].0.x, north[0].1.x), (1.0, 16.0), "turned around");
    }
    #[test]
    fn the_lid_is_closed() {
        let lid = &Assets::without_client().model(block("chest[facing=south]")).faces[6..12];
        let pixels = |f: &Face| f.uv.map(|uv| uv * 64.0);
        // The game puts the outside of the lid at the right of its sheet, the inside left.
        assert_eq!(pixels(&lid[2])[..2], [Vec2::new(28.0, 14.0), Vec2::new(42.0, 14.0)]);
        assert_eq!(pixels(&lid[3])[..2], [Vec2::new(14.0, 0.0), Vec2::new(28.0, 0.0)]);
        assert_eq!(pixels(&lid[4])[0], Vec2::new(56.0, 19.0), "the front stands on its head");
    }
    #[test]
    fn furniture() {
        let head = boxes("red_bed[facing=south,part=head]");
        assert_eq!(head.last(), Some(&(Vec3::new(0.0, 5.0, 10.0), Vec3::new(16.0, 9.0, 16.0))));
        assert_eq!(boxes("red_bed").len(), 4);
        let (low, high) = boxes("blue_banner[rotation=0]")[2];
        assert!((low.y - 10.0 / 3.0).abs() < 1e-3 && (high.y - 30.0).abs() < 1e-3, "{low} {high}");
        assert_eq!(boxes("blue_wall_banner").len(), 2);
        assert_eq!((boxes("oak_sign").len(), boxes("oak_wall_sign").len()), (2, 1));
        let sign = boxes("dark_oak_wall_hanging_sign[facing=south]");
        assert_eq!((sign.len(), sign[0].1.y), (3, 10.0));
        let model = Assets::without_client().model(block("oak_wall_sign[facing=south]"));
        assert_eq!(model.pick.len(), 1);
        assert!(model.pick[0].0.z > 0.0 && model.pick[0].1.z < 0.11, "flat on the wall behind it");
    }
}
