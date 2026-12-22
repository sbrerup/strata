//! Which way a block faces when it is placed against a surface.

use glam::DVec3;
use std::borrow::Cow;
use strata_core::block::{Props, registry, state};
use strata_core::connect::{
    Site, placement_default, rigid_top, solid_support, supports_center, supports_face,
};
use strata_core::{DIRS, Id, Pos, Result, World, block, legal};

const FACES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const UP: Pos = Pos::Y;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    /// Attachments need support, as in the game.
    Play,
    /// A design may float. The brush checks the final cells itself.
    Editor,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Beside the block that was hit, or that block itself when the new one merges into it.
    pub cell: Pos,
    pub id: Id,
}

fn face(normal: Pos) -> Option<&'static str> {
    DIRS.iter().position(|d| *d == normal).map(|i| FACES[i])
}
/// The compass direction closest to where the builder looks.
pub fn heading(look: DVec3) -> Pos {
    let toward = |n: f64| if n > 0.0 { 1 } else { -1 };
    if look.x.abs() > look.z.abs() { Pos::new(toward(look.x), 0, 0) } else { Pos::new(0, 0, toward(look.z)) }
}
fn right_of(forward: Pos) -> Pos {
    Pos::new(-forward.z, 0, forward.x)
}
pub fn is_stair(id: Id) -> bool {
    id.base().ends_with("_stairs") && id.options().is_some_and(|o| o.contains_key("shape"))
}

/// Prefer an outside corner at the high end. A straight run beside the step takes
/// priority over turning just one of its steps sideways.
fn stair_shape(p: Pos, half: &str, forward: Pos, visible: Site) -> &'static str {
    let neighbor = |q: Pos| {
        let id = visible(q);
        if is_stair(id) && id.prop("half") == half { id.prop("facing") } else { "" }
    };
    let facing = face(forward).unwrap_or("");
    let right = right_of(forward);
    for end in [1, -1] {
        let turn = neighbor(p + end * forward);
        for side in [right, -right] {
            if face(side) == Some(turn) && neighbor(p - end * side) != facing {
                return match (end == 1, side == right) {
                    (true, true) => "outer_right",
                    (true, false) => "outer_left",
                    (false, true) => "inner_right",
                    (false, false) => "inner_left",
                };
            }
        }
    }
    "straight"
}
fn door_hinge(p: Pos, forward: Pos, point: DVec3, visible: Site) -> &'static str {
    let right = right_of(forward);
    let door = |side: Pos| {
        let id = visible(p + side);
        id.base().ends_with("_door") && id.prop("half") == "lower"
    };
    // A pair of doors gets its hinges on the outside of the opening.
    if door(right) != door(-right) {
        return if door(right) { "left" } else { "right" };
    }
    let support =
        |side: Pos| [p, p + UP].iter().filter(|q| supports_face(visible(**q + side), -side)).count();
    let (more, less) = (support(right), support(-right));
    let clicked_right = (point - p.as_dvec3() - 0.5).dot(right.as_dvec3()) > 0.0;
    if more > less || (more == less && clicked_right) { "right" } else { "left" }
}
/// Signs, torches and similar have separate blocks for floors and walls.
fn mount_variant(path: &str, wall: bool) -> Cow<'_, str> {
    for suffix in ["torch", "hanging_sign", "sign", "banner", "skull", "head", "fan"] {
        let Some(prefix) = path.strip_suffix(suffix) else { continue };
        let prefix = prefix.strip_suffix("wall_").unwrap_or(prefix);
        let variant = format!("{prefix}{}{suffix}", if wall { "wall_" } else { "" });
        if registry().contains_key(&variant) {
            return Cow::Owned(variant);
        }
    }
    Cow::Borrowed(path)
}

/// Where a block goes and how it turns. `target` is the cell that was hit, `normal` the
/// side, `point` the exact spot and `look` the direction of view. Nothing is written.
/// An error says why the block does not fit there.
pub fn plan_placement(
    target: Pos,
    normal: Pos,
    point: DVec3,
    look: DVec3,
    material: Id,
    visible: Site,
    rules: Rules,
) -> std::result::Result<Placement, &'static str> {
    let playing = rules == Rules::Play;
    let p = target + normal;
    if !legal(p) || face(normal).is_none() {
        return Err("Aim at a face within the project limits");
    }
    if material.is_air() {
        return Err("Choose a block first");
    }
    let material = placement_default(material);
    let name = material.base();
    let path = material.short();
    let known = material.options().is_some();
    let wall = normal.y == 0;
    let top = normal.y < 0 || (wall && point.y - f64::from(target.y) > 0.5);
    let slab = known && path.ends_with("_slab");
    let hit = visible(target);
    if known && hit.base() == name {
        // The exposed inner side of a matching slab fills its cell. A hit on its outer
        // side starts a new layer instead.
        let fills = match hit.prop("type") {
            "bottom" => normal.y > 0 || (wall && top),
            "top" => normal.y < 0 || (wall && !top),
            _ => false,
        };
        if slab && fills {
            return Ok(Placement {
                cell: target,
                id: block(&format!("{name}[type=double,waterlogged=false]")),
            });
        }
        // Piles grow in place up to their limit and keep their other properties.
        for key in ["layers", "candles", "pickles", "eggs", "flower_amount", "segment_amount"] {
            let Ok(n) = hit.prop(key).parse::<i32>() else { continue };
            if path == "snow" && normal.y != 1 {
                continue;
            }
            let more = (n + 1).to_string();
            if hit.options().and_then(|o| o.get(key)).is_some_and(|values| values.contains(&more)) {
                let mut props = hit.props().clone();
                props.insert(key.to_owned(), more);
                return Ok(Placement { cell: target, id: block(&state(name, &props)) });
            }
        }
    }
    if !visible(p).is_air() {
        return Err("That space is occupied");
    }
    let mounted = mount_variant(path, wall);
    let Some(options) = registry().get(&*mounted).filter(|_| known) else {
        return Ok(Placement { cell: p, id: material });
    };
    let mounted = &*mounted;
    let mut props = material.given().clone();
    if mounted != path {
        props.retain(|key, _| options.contains_key(key));
    }
    let original = props.clone();
    let allows = |key: &str, value: &str| options.get(key).is_some_and(|v| v.iter().any(|v| v == value));
    let set = |props: &mut Props, key: &str, value: &str| drop(props.insert(key.into(), value.into()));

    let forward = heading(look);
    let half = if top { "top" } else { "bottom" };
    let room = |q: Pos| legal(q) && visible(q).is_air();
    if slab {
        set(&mut props, "type", half);
    }
    if mounted == "rail" || mounted.ends_with("_rail") {
        if playing && !rigid_top(visible(p - UP)) {
            return Err("Rails need a rigid floor");
        }
        set(&mut props, "shape", if forward.x != 0 { "east_west" } else { "north_south" });
    }
    if matches!(mounted, "vine" | "glow_lichen" | "resin_clump" | "sculk_vein") {
        let side = face(-normal).filter(|side| options.contains_key(*side));
        let Some(side) = side.filter(|_| !playing || supports_face(hit, normal)) else {
            return Err("Aim at a solid attachment face");
        };
        FACES.iter().for_each(|side| drop(props.remove(*side)));
        set(&mut props, side, "true");
    }
    if options.contains_key("axis") {
        let along = if normal.x != 0 {
            "x"
        } else if normal.z != 0 {
            "z"
        } else {
            "y"
        };
        let level = if forward.x != 0 { "x" } else { "z" };
        set(&mut props, "axis", if allows("axis", along) { along } else { level });
    }
    if options.contains_key("rotation") {
        // Rotation zero faces south. Standing signs turn toward the builder.
        let turn = (look.x.atan2(-look.z) * 8.0 / std::f64::consts::PI).round() as i32;
        set(&mut props, "rotation", &turn.rem_euclid(16).to_string());
    }
    if mounted.ends_with("lantern") && options.contains_key("hanging") {
        let above = supports_center(visible(p + UP), true);
        let below = supports_center(visible(p - UP), false);
        if playing && !above && !below {
            return Err("Lanterns need support above or below");
        }
        let hanging = (above && !below) || (normal.y < 0 && (above || !playing));
        set(&mut props, "hanging", if hanging { "true" } else { "false" });
    }
    let held = || if wall { supports_face(hit, normal) } else { supports_center(visible(p - UP), false) };
    if playing && mounted.ends_with("torch") && !held() {
        return Err("Aim at a solid side or a supported top for a torch");
    }
    let hooked = matches!(mounted, "ladder" | "tripwire_hook");
    if hooked && (!wall || (playing && !supports_face(hit, normal))) {
        return Err("Aim at a solid side");
    }
    if mounted.ends_with("_hanging_sign") {
        if playing && normal.y > 0 {
            return Err("Aim at a side or ceiling for a hanging sign");
        }
    } else if playing
        && (mounted.ends_with("_sign") || mounted.ends_with("_banner"))
        && !solid_support(if wall { hit } else { visible(p - UP) })
    {
        return Err("Aim at a solid side or top");
    }

    if options.contains_key("facing") {
        let mut facing = -forward;
        if is_stair(material) {
            facing = forward;
            set(&mut props, "half", half);
            set(&mut props, "shape", stair_shape(p, half, forward, visible));
        } else if mounted.ends_with("_door") {
            if playing && !room(p + UP) {
                return Err("Doors need two clear blocks");
            }
            if playing && !supports_face(visible(p - UP), UP) {
                return Err("Doors need a solid floor");
            }
            facing = forward;
            set(&mut props, "half", "lower");
            set(&mut props, "hinge", door_hinge(p, forward, point, visible));
        } else if mounted.ends_with("_bed") {
            if playing && !room(p + forward) {
                return Err("Beds need two clear blocks");
            }
            facing = forward;
            set(&mut props, "part", "foot");
            set(&mut props, "occupied", "false");
        } else if mounted.ends_with("_trapdoor") {
            set(&mut props, "half", half);
            facing = if wall { normal } else { -forward };
        } else if options.contains_key("face") {
            let side = match normal.y {
                0 => "wall",
                1 => "floor",
                _ => "ceiling",
            };
            set(&mut props, "face", side);
            facing = if wall { normal } else { forward };
        } else if mounted.ends_with("_wall_hanging_sign") {
            facing = right_of(normal);
        } else if mounted.contains("wall_") || hooked {
            facing = normal;
        } else if mounted.ends_with("_fence_gate") || mounted.ends_with("campfire") {
            facing = forward;
        } else if mounted == "hopper" {
            facing = if wall { -normal } else { -UP };
        } else if allows("facing", "up") {
            let stands =
                ["lightning_rod", "shulker_box", "amethyst_bud"].iter().any(|s| mounted.ends_with(s));
            if stands || matches!(mounted, "end_rod" | "amethyst_cluster") {
                facing = normal;
            } else {
                let steep = look.y.abs() > look.x.abs().max(look.z.abs());
                let gaze = match steep {
                    true if look.y > 0.0 => UP,
                    true => -UP,
                    false => forward,
                };
                facing = if mounted == "observer" { gaze } else { -gaze };
            }
        }
        if mounted.ends_with("chest") && options.contains_key("type") {
            set(&mut props, "type", "single");
        }
        set(&mut props, "facing", face(facing).unwrap_or("north"));
    }
    // An ordinary block keeps its short name when it already faces its default way, so
    // picking it finds the original hotbar slot.
    props.retain(|key, value| {
        original.contains_key(key) || options.get(key).and_then(|v| v.first()) != Some(value)
    });
    Ok(Placement { cell: p, id: block(&state(mounted, &props)) })
}

/// A few words about how a block is turned, or "".
pub fn placement_hint(id: Id) -> String {
    let props = id.props();
    let prop = |key: &str| props.get(key).map(String::as_str);
    if let Some(hinge) = prop("hinge") {
        return if hinge == "right" { "Right hinge" } else { "Left hinge" }.to_owned();
    }
    if let Some(axis) = prop("axis") {
        return format!("{} axis", axis.to_uppercase());
    }
    if prop("part").is_some() && id.base().ends_with("_bed") {
        return format!("Head points {}", id.prop("facing"));
    }
    let mut hint = match prop("half").or_else(|| prop("type")) {
        Some("top") => "Top half".to_owned(),
        Some("bottom") => "Bottom half".to_owned(),
        _ => return String::new(),
    };
    if is_stair(id) {
        hint += "   ·   Facing ";
        hint += id.prop("facing");
    }
    hint
}

/// Turn the corners of stairs beside a changed cell. Only blocks of the design change,
/// and stairs with data of their own stay as they are. Used in Play.
pub fn update_stairs(w: &mut World, changed: Pos, site: Site) -> Result {
    for by in [Pos::ZERO, DIRS[0], DIRS[1], DIRS[4], DIRS[5]] {
        let p = changed + by;
        let id = w.get(p);
        if !is_stair(id) || w.tile(p).is_some() {
            continue;
        }
        let Some(facing) = FACES.iter().position(|f| *f == id.prop("facing")) else { continue };
        let visible = |q: Pos| match w.get(q) {
            Id::AIR if !w.intent.clears(q) => site(q),
            id => id,
        };
        let shape = stair_shape(p, id.prop("half"), DIRS[facing], &visible);
        if shape != id.prop("shape") {
            w.put(p, id.with("shape", shape))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::connect::no_site;

    const TARGET: Pos = Pos::new(-4, -2, 8);
    const EAST: Pos = DIRS[0];
    const NORTH: Pos = DIRS[5];

    fn place_at(
        w: &World,
        name: &str,
        normal: Pos,
        height: f64,
    ) -> std::result::Result<Placement, &'static str> {
        let point = TARGET.as_dvec3() + DVec3::new(0.75, height, 0.5);
        plan_placement(
            TARGET,
            normal,
            point,
            DVec3::new(0.1, -0.3, -1.0),
            block(name),
            &|p| w.get(p),
            Rules::Play,
        )
    }
    fn place(w: &World, name: &str, normal: Pos) -> std::result::Result<Placement, &'static str> {
        place_at(w, name, normal, 0.25)
    }
    fn prop(w: &World, name: &str, normal: Pos, key: &str) -> &'static str {
        place(w, name, normal).unwrap_or_else(|e| panic!("{name}: {e}")).id.prop(key)
    }

    #[test]
    fn faces_decide_the_orientation() {
        let mut w = World::default();
        let stone = block("stone");
        w.put(TARGET, stone).unwrap();
        assert_eq!(place(&w, "stone", UP), Ok(Placement { cell: TARGET + UP, id: stone }));
        assert_eq!(place(&w, "oak_log", UP).unwrap().id, block("oak_log"));
        assert_eq!(prop(&w, "oak_log", EAST, "axis"), "x");
        assert_eq!(prop(&w, "oak_log[axis=x]", -NORTH, "axis"), "z");
        assert_eq!(prop(&w, "oak_leaves", NORTH, "persistent"), "true");
        let modded = block("custom:oak_log[axis=y]");
        assert_eq!(place(&w, "custom:oak_log[axis=y]", EAST).unwrap().id, modded);
        assert_eq!(prop(&w, "furnace[lit=true]", UP, "facing"), "south");
        assert_eq!(prop(&w, "furnace[lit=true]", UP, "lit"), "true");
        assert_eq!(prop(&w, "chest[type=right]", UP, "type"), "single");
        assert_eq!(place_at(&w, "oak_trapdoor", EAST, 0.8).unwrap().id.prop("half"), "top");
        assert_eq!(prop(&w, "oak_trapdoor", EAST, "facing"), "east");
        assert_eq!(prop(&w, "lever", -UP, "face"), "ceiling");
        let torch = place(&w, "redstone_torch[lit=false]", NORTH).unwrap().id;
        assert_eq!(
            (torch.short(), torch.prop("facing"), torch.prop("lit")),
            ("redstone_wall_torch", "north", "false")
        );
        assert_eq!(place(&w, "wall_torch[facing=east]", UP).unwrap().id, block("torch"));
        assert!(place(&w, "ladder", UP).is_err() && place(&w, "torch", -UP).is_err());
        assert!(place(&w, "lantern", NORTH).is_err());
        assert_eq!(prop(&w, "ladder", EAST, "facing"), "east");
        assert_eq!(prop(&w, "lantern", -UP, "hanging"), "true");
        assert_eq!(place(&w, "oak_sign[rotation=4]", EAST).unwrap().id.short(), "oak_wall_sign");
        assert_eq!(prop(&w, "oak_wall_sign[facing=east]", UP, "rotation"), "0");
        assert_eq!(prop(&w, "vine", EAST, "west"), "true");
        assert_eq!(prop(&w, "glow_lichen", -UP, "up"), "true");
        assert!(place(&w, "vine", UP).is_err());
        assert_eq!(prop(&w, "rail", UP, "shape"), "north_south");
        let east =
            plan_placement(TARGET, UP, DVec3::ZERO, DVec3::X, block("rail"), &|p| w.get(p), Rules::Play)
                .unwrap();
        assert_eq!(east.id.prop("shape"), "east_west");
        assert_eq!(prop(&w, "red_bed[part=head]", UP, "part"), "foot");
        let door = place(&w, "oak_door[half=upper]", UP).unwrap().id;
        assert_eq!((door.prop("half"), door.prop("hinge"), door.prop("facing")), ("lower", "right", "north"));
        assert_eq!(placement_hint(door), "Right hinge");
        w.put(TARGET + UP * 2, stone).unwrap();
        w.put(TARGET + UP + NORTH, stone).unwrap();
        assert_eq!(place(&w, "oak_door", UP), Err("Doors need two clear blocks"));
        assert_eq!(place(&w, "red_bed", UP), Err("Beds need two clear blocks"));
        assert!(place(&w, "stone", NORTH + UP).is_err());
        w.put(TARGET + UP, stone).unwrap();
        assert_eq!(place(&w, "oak_log", UP), Err("That space is occupied"));
        assert_eq!(place(&w, "air", UP), Err("Choose a block first"));
        assert_eq!(w.count, 4);
    }
    #[test]
    fn slabs_and_piles_merge() {
        let mut w = World::default();
        w.put(TARGET, block("oak_slab[waterlogged=true]")).unwrap();
        let full = place(&w, "oak_slab", UP).unwrap();
        assert_eq!(
            (full.cell, full.id.prop("type"), full.id.prop("waterlogged")),
            (TARGET, "double", "false")
        );
        assert_eq!(place(&w, "spruce_slab", UP).unwrap().cell, TARGET + UP);
        let below = place(&w, "oak_slab", -UP).unwrap();
        assert_eq!((below.cell, below.id.prop("type")), (TARGET - UP, "top"));
        assert_eq!(place_at(&w, "spruce_slab", EAST, 0.8).unwrap().id.prop("type"), "top");
        assert_eq!(prop(&w, "spruce_slab", EAST, "type"), "bottom");
        w.put(TARGET, block("snow[layers=7]")).unwrap();
        let snow = place(&w, "snow", UP).unwrap();
        assert_eq!((snow.cell, snow.id.prop("layers")), (TARGET, "8"));
        assert_eq!(place(&w, "snow", EAST).unwrap().cell, TARGET + EAST, "snow only grows from above");
        w.put(TARGET, snow.id).unwrap();
        assert_eq!(place(&w, "snow", UP).unwrap().cell, TARGET + UP, "a full pile");
        w.put(TARGET, block("candle[candles=3,lit=true]")).unwrap();
        let candles = place(&w, "candle", EAST).unwrap().id;
        assert_eq!((candles.prop("candles"), candles.prop("lit")), ("4", "true"));
    }
    #[test]
    fn stairs_turn_at_corners() {
        let mut w = World::default();
        w.put(TARGET, block("stone")).unwrap();
        let step = TARGET + UP;
        w.put(step + NORTH, block("spruce_stairs[facing=east]")).unwrap();
        let stairs = place(&w, "oak_stairs[half=top,facing=west]", UP).unwrap().id;
        assert_eq!(
            (stairs.prop("facing"), stairs.prop("half"), stairs.prop("shape")),
            ("north", "bottom", "outer_right")
        );
        assert_eq!(placement_hint(stairs), "Bottom half   ·   Facing north");
        w.put(step, stairs).unwrap();
        w.edit("Change corner", |w| {
            w.put(step + NORTH, Id::AIR)?;
            w.put(step - NORTH, block("stone_stairs[facing=west]"))?;
            update_stairs(w, step + NORTH, &no_site)
        })
        .unwrap();
        assert_eq!(w.get(step).prop("shape"), "inner_left");
        w.undo();
        assert_eq!(w.get(step), stairs, "undone with its neighbor");
    }
    #[test]
    fn every_block_on_every_face_is_a_real_state() {
        let mut w = World::default();
        w.put(TARGET, block("stone")).unwrap();
        for rules in [Rules::Play, Rules::Editor] {
            for name in registry().keys() {
                for normal in DIRS {
                    let point = TARGET.as_dvec3() + DVec3::new(0.75, 0.25, 0.5);
                    let look = DVec3::new(0.1, -0.3, -1.0);
                    let plan = plan_placement(TARGET, normal, point, look, block(name), &|p| w.get(p), rules);
                    let Ok(plan) = plan else { continue };
                    let options = plan.id.options().expect("a vanilla block");
                    for (key, value) in plan.id.given() {
                        assert!(options.get(key).is_some_and(|v| v.contains(value)), "{:?}", plan.id);
                    }
                }
            }
        }
    }
}
