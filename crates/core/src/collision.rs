//! The boxes a player stands on and bumps into, by block state.

use crate::block::registry;
use crate::{DIRS, Id, Pos};
use glam::Vec3;
use std::sync::OnceLock;

/// A box inside a cell, 0 to 1 on each axis. A closed fence reaches 1.5 high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub lo: Vec3,
    pub hi: Vec3,
}
pub const CUBE: Solid = Solid { lo: Vec3::ZERO, hi: Vec3::ONE };

const EAST: Pos = DIRS[0];
const WEST: Pos = DIRS[1];
const UP: Pos = DIRS[2];
const DOWN: Pos = DIRS[3];
const SOUTH: Pos = DIRS[4];
const NORTH: Pos = DIRS[5];

/// Shared for the life of the program. Empty for plants, signs and other blocks to walk through.
pub fn collision(id: Id) -> &'static [Solid] {
    static SHAPES: [OnceLock<Box<[Solid]>>; 65536] = [const { OnceLock::new() }; 65536];
    if id.is_air() {
        return &[];
    }
    SHAPES[id.0 as usize].get_or_init(|| shape(id).into())
}

impl Solid {
    const fn new(lo: [f32; 3], hi: [f32; 3]) -> Self {
        Self { lo: Vec3::from_array(lo), hi: Vec3::from_array(hi) }
    }
    /// The part of this box within `depth` of the cell's face toward `side`.
    fn slice(mut self, side: Pos, depth: f32) -> Self {
        for axis in 0..3 {
            match side[axis] {
                1 => self.lo[axis] = 1.0 - depth,
                -1 => self.hi[axis] = depth,
                _ => {}
            }
        }
        self
    }
    fn high(height: f32) -> Self {
        CUBE.slice(DOWN, height)
    }
}

/// Plants, fluids and flat things without a collision shape.
fn walk_through(path: &str) -> bool {
    const ENDINGS: [&str; 8] =
        ["torch", "rail", "_banner", "_sign", "_button", "_pressure_plate", "_sapling", "_tulip"];
    ENDINGS.iter().any(|e| path.ends_with(e))
        || matches!(
            path,
            "cave_air"
                | "void_air"
                | "light"
                | "structure_void"
                | "water"
                | "lava"
                | "bubble_column"
                | "short_grass"
                | "tall_grass"
                | "short_dry_grass"
                | "tall_dry_grass"
                | "fern"
                | "large_fern"
                | "dead_bush"
                | "seagrass"
                | "tall_seagrass"
                | "kelp"
                | "kelp_plant"
                | "nether_sprouts"
                | "nether_wart"
                | "vine"
                | "glow_lichen"
                | "fire"
                | "soul_fire"
                | "lever"
                | "redstone_wire"
                | "tripwire"
                | "tripwire_hook"
                | "wheat"
                | "potatoes"
                | "carrots"
                | "beetroots"
                | "sugar_cane"
                | "bush"
                | "dandelion"
                | "poppy"
                | "cornflower"
                | "oxeye_daisy"
                | "allium"
                | "azure_bluet"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "lily_of_the_valley"
                | "blue_orchid"
                | "pink_petals"
                | "wildflowers"
                | "leaf_litter"
                | "hanging_roots"
                | "resin_clump"
                | "sculk_vein"
                | "brown_mushroom"
                | "red_mushroom"
                | "cobweb"
                | "torchflower"
        )
}
fn facing(id: Id) -> Pos {
    match id.prop("facing") {
        "east" => EAST,
        "west" => WEST,
        "south" => SOUTH,
        _ => NORTH,
    }
}
/// A quarter turn clockwise seen from above.
fn right_of(dir: Pos) -> Pos {
    Pos::new(-dir.z, 0, dir.x)
}

fn shape(id: Id) -> Vec<Solid> {
    let Some(path) = id.base().strip_prefix("minecraft:") else { return vec![CUBE] };
    let is = |ending: &str| path.ends_with(ending);
    if path == "flower_pot" || path.starts_with("potted_") {
        return vec![Solid::new([0.3125, 0.0, 0.3125], [0.6875, 0.375, 0.6875])];
    }
    if walk_through(path) {
        return vec![];
    }
    let top = id.prop("half") == "top";
    let (outer, inner) = if top { (UP, DOWN) } else { (DOWN, UP) };
    if is("_slab") {
        return match id.prop("type") {
            "double" => vec![CUBE],
            "top" => vec![CUBE.slice(UP, 0.5)],
            _ => vec![CUBE.slice(DOWN, 0.5)],
        };
    }
    if is("_stairs") {
        let (base, rise) = (CUBE.slice(outer, 0.5), CUBE.slice(inner, 0.5));
        let (dir, shape) = (facing(id), id.prop("shape"));
        let side = if shape.ends_with("left") { -right_of(dir) } else { right_of(dir) };
        let back = rise.slice(dir, 0.5);
        return match shape.split('_').next() {
            Some("outer") => vec![base, back.slice(side, 0.5)],
            Some("inner") => vec![base, back, rise.slice(-dir, 0.5).slice(side, 0.5)],
            _ => vec![base, back],
        };
    }
    let open = id.prop("open") == "true";
    if is("_trapdoor") && !open {
        return vec![CUBE.slice(outer, 3.0 / 16.0)];
    }
    if is("_door") || is("_trapdoor") || path == "ladder" {
        let mut dir = facing(id);
        if open && is("_door") {
            dir = if id.prop("hinge") == "right" { -right_of(dir) } else { right_of(dir) };
        }
        return vec![CUBE.slice(-dir, 3.0 / 16.0)];
    }
    if is("_fence_gate") {
        return match (open, facing(id).x) {
            (true, _) => vec![],
            (false, 0) => vec![Solid::new([0.0, 0.0, 0.375], [1.0, 1.5, 0.625])],
            (false, _) => vec![Solid::new([0.375, 0.0, 0.0], [0.625, 1.5, 1.0])],
        };
    }
    let post = match () {
        _ if is("_wall") => Some((0.5, 1.5)),
        _ if is("_pane") || is("_bars") => Some((0.125, 1.0)),
        _ if is("_fence") => Some((0.25, 1.5)),
        _ => None,
    };
    if let Some((width, height)) = post {
        let (near, far) = (0.5 - width / 2.0, 0.5 + width / 2.0);
        let post = Solid::new([near, 0.0, near], [far, height, far]);
        let joined = |side: &str| matches!(id.prop(side), "true" | "low" | "tall");
        let reach = |axis: usize, lower: &str, upper: &str| {
            let mut arm = post;
            if joined(lower) {
                arm.lo[axis] = 0.0;
            }
            if joined(upper) {
                arm.hi[axis] = 1.0;
            }
            arm
        };
        return vec![reach(0, "west", "east"), reach(2, "north", "south")];
    }
    if is("_chest") || path == "chest" {
        return vec![Solid::new([0.0625, 0.0, 0.0625], [0.9375, 0.875, 0.9375])];
    }
    // Copper lanterns hang too. A sea lantern or jack o'lantern is a full block.
    let hangs = || registry().get(path).is_some_and(|o| o.contains_key("hanging"));
    if path == "lantern" || (is("_lantern") && hangs()) {
        let bottom = if id.prop("hanging") == "true" { 0.125 } else { 0.0 };
        return vec![Solid::new([0.3125, bottom, 0.3125], [0.6875, bottom + 0.5625, 0.6875])];
    }
    if is("_chain") || path == "chain" {
        let axis = match id.prop("axis") {
            "x" => 0,
            "z" => 2,
            _ => 1,
        };
        let mut chain = Solid { lo: Vec3::splat(0.40625), hi: Vec3::splat(0.59375) };
        (chain.lo[axis], chain.hi[axis]) = (0.0, 1.0);
        return vec![chain];
    }
    let sixteenths = match path {
        _ if is("_bed") => 9.0,
        _ if is("_carpet") || path == "lily_pad" => 1.0,
        "snow" => id.prop("layers").parse::<i32>().unwrap_or(1).clamp(1, 8) as f32 * 2.0,
        "dirt_path" | "farmland" => 15.0,
        "mud" | "soul_sand" => 14.0,
        _ => 16.0,
    };
    vec![Solid::high(sixteenths / 16.0)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    fn boxes(name: &str) -> Vec<[f32; 6]> {
        let flat = |s: &Solid| [s.lo.x, s.lo.y, s.lo.z, s.hi.x, s.hi.y, s.hi.z].map(|n| n * 16.0);
        collision(block(name)).iter().map(flat).collect()
    }

    #[test]
    fn half_blocks_and_stairs() {
        assert_eq!(boxes("air"), [[0f32; 6]; 0]);
        assert_eq!(boxes("oak_slab"), [[0., 0., 0., 16., 8., 16.]]);
        assert_eq!(boxes("oak_slab[type=top]"), [[0., 8., 0., 16., 16., 16.]]);
        assert_eq!(collision(block("oak_slab[type=double]")), [CUBE]);
        let base = [0., 0., 0., 16., 8., 16.];
        assert_eq!(boxes("oak_stairs[facing=east]"), [base, [8., 8., 0., 16., 16., 16.]]);
        assert_eq!(
            boxes("oak_stairs[facing=north,half=top]"),
            [[0., 8., 0., 16., 16., 16.], [0., 0., 0., 16., 8., 8.]]
        );
        // Facing north the right-hand side is east.
        assert_eq!(boxes("oak_stairs[shape=outer_right]"), [base, [8., 8., 0., 16., 16., 8.]]);
        assert_eq!(boxes("oak_stairs[shape=outer_left]"), [base, [0., 8., 0., 8., 16., 8.]]);
        assert_eq!(
            boxes("oak_stairs[shape=inner_right]"),
            [base, [0., 8., 0., 16., 16., 8.], [8., 8., 8., 16., 16., 16.]]
        );
    }
    #[test]
    fn doors_fences_and_thin_things() {
        assert_eq!(boxes("oak_door[facing=east]"), [[0., 0., 0., 3., 16., 16.]]);
        assert_eq!(boxes("oak_door[facing=east,open=true]"), [[0., 0., 0., 16., 16., 3.]]);
        assert_eq!(boxes("oak_door[facing=east,open=true,hinge=right]"), [[0., 0., 13., 16., 16., 16.]]);
        assert_eq!(boxes("ladder[facing=south]"), [[0., 0., 0., 16., 16., 3.]]);
        assert_eq!(boxes("oak_trapdoor[half=top]"), [[0., 13., 0., 16., 16., 16.]]);
        assert_eq!(boxes("oak_trapdoor[facing=west,open=true]"), [[13., 0., 0., 16., 16., 16.]]);
        assert_eq!(boxes("oak_fence_gate[facing=east]"), [[6., 0., 0., 10., 24., 16.]]);
        assert!(boxes("oak_fence_gate[open=true]").is_empty());
        assert_eq!(boxes("oak_fence[east=true]"), [[6., 0., 6., 16., 24., 10.], [6., 0., 6., 10., 24., 10.]]);
        assert_eq!(
            boxes("cobblestone_wall[north=low,south=tall]"),
            [[4., 0., 4., 12., 24., 12.], [4., 0., 0., 12., 24., 16.]]
        );
        assert_eq!(boxes("iron_bars[west=true]")[0], [0., 0., 7., 9., 16., 9.]);
        assert_eq!(boxes("lantern[hanging=true]"), [[5., 2., 5., 11., 11., 11.]]);
        assert_eq!(boxes("soul_lantern"), [[5., 0., 5., 11., 9., 11.]]);
        assert_eq!(collision(block("sea_lantern")), [CUBE]);
        assert_eq!(boxes("iron_chain[axis=x]"), [[0., 6.5, 6.5, 16., 9.5, 9.5]]);
    }
    #[test]
    fn heights_and_open_cells() {
        let height = |name: &str| collision(block(name)).iter().fold(0f32, |h, b| h.max(b.hi.y)) * 16.0;
        for (name, expected) in [
            ("snow", 2.0),
            ("snow[layers=5]", 10.0),
            ("snow[layers=99]", 16.0),
            ("red_bed", 9.0),
            ("white_carpet", 1.0),
            ("farmland", 15.0),
            ("soul_sand", 14.0),
            ("chest", 14.0),
            ("flower_pot", 6.0),
            ("potted_poppy", 6.0),
            ("potted_oak_sapling", 6.0),
            ("mod:thing", 16.0),
        ] {
            assert_eq!(height(name), expected, "{name}");
        }
        for name in ["water", "wall_torch", "powered_rail", "oak_wall_sign", "red_banner", "poppy", "lever"] {
            assert!(collision(block(name)).is_empty(), "{name}");
        }
        for name in registry().keys() {
            for b in collision(block(name)) {
                assert!(b.lo.cmplt(b.hi).all() && b.lo.cmpge(Vec3::ZERO).all(), "{name}");
                assert!(b.hi.cmple(Vec3::new(1.0, 1.5, 1.0)).all(), "{name}");
            }
        }
    }
}
