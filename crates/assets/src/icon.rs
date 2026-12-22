//! Blocks as items: the pictures in the library, the hotbar and dialogs.

use crate::geometry::corners;
use crate::{Face, Look, TILE};
use glam::{Vec2, Vec3, Vec4, vec3};
use strata_core::format::Picture;
use strata_core::{Id, connect};

/// Toward the viewer, and right and down in the picture.
fn camera() -> (Vec3, Vec3, Vec3) {
    let eye = vec3(0.85, 0.79, 1.0).normalize();
    let right = Vec3::Y.cross(eye).normalize();
    (eye, right, right.cross(eye))
}
/// A block too thin to recognize shows its item instead, when the client has it.
fn sprite(look: &Look, id: Id) -> Option<String> {
    let name = id.base().strip_prefix("minecraft:")?;
    let sprite = match name {
        "tripwire" => "string".to_owned(),
        "melon_stem" | "pumpkin_stem" if id.prop("age") == "0" => name.replace("stem", "seeds"),
        "barrier" | "structure_void" => name.to_owned(),
        "light" => format!("light_{:0>2}", id.prop("level")),
        _ => return None,
    };
    look.has(&format!("minecraft/textures/item/{sprite}.png")).then(|| format!("item/{sprite}"))
}
/// Chests, heads, statues and banners as items look south, as the client's item files expect.
fn front(id: Id) -> Id {
    let name = id.short();
    let any = |ends: &[&str]| ends.iter().any(|e| name.ends_with(e));
    let south = if !id.given().is_empty() {
        None
    } else if any(&["chest", "golem_statue", "_wall_head", "_wall_skull"]) {
        Some(("facing", "south"))
    } else if any(&["_head", "_skull"]) {
        Some(("rotation", "8"))
    } else if any(&["_banner"]) {
        Some(("rotation", "0"))
    } else {
        None
    };
    let south = south.filter(|(key, _)| id.options().is_some_and(|o| o.contains_key(*key)));
    south.map_or(id, |(key, value)| id.with(key, value))
}
/// The faces of a block as an item, in a cell from 0 to 1. Doors and beds have both halves.
pub fn item_faces(look: &Look, id: Id) -> Vec<Face> {
    if let Some(name) = sprite(look, id) {
        let (eye, right, down) = camera();
        let uv = corners(Vec2::ZERO, Vec2::ONE);
        let p = uv.map(|at| 0.5 + right * (at.x - 0.5) + down * (at.y - 0.5));
        return vec![Face { p, uv, normal: eye, texture: look.texture(&name, None), cull: None }];
    }
    let id = front(id);
    let mut faces = look.model(id).faces.clone();
    if let Some(pair) = connect::partner(id) {
        let by = pair.offset.as_vec3();
        faces.extend(look.model(pair.other).faces.iter().map(|f| Face { p: f.p.map(|p| p + by), ..*f }));
        let points = || faces.iter().flat_map(|f| f.p);
        let lo = points().fold(Vec3::INFINITY, Vec3::min);
        let hi = points().fold(Vec3::NEG_INFINITY, Vec3::max);
        for f in &mut faces {
            f.p = f.p.map(|p| (p - (lo + hi) * 0.5) * 0.6 + 0.5);
        }
    }
    faces
}

/// Draw at `size` pixels with `fine` by `fine` samples in each.
pub fn draw(look: &Look, faces: &[Face], bright: bool, size: usize, fine: usize) -> Picture {
    let (eye, right, down) = camera();
    let flat = |p: Vec3| Vec2::new(p.dot(right), p.dot(down));
    let mut seen: Vec<&Face> = faces.iter().filter(|f| f.normal.dot(eye) > 0.0).collect();
    let depth = |f: &Face| (f.p[0] + f.p[2]).dot(eye);
    seen.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
    let points = || seen.iter().flat_map(|f| f.p).map(flat);
    let (lo, hi) = (points().fold(Vec2::INFINITY, Vec2::min), points().fold(Vec2::NEG_INFINITY, Vec2::max));
    let n = size * fine;
    let mut canvas = vec![Vec4::ZERO; n * n];
    let mut near = vec![f32::NEG_INFINITY; n * n];
    if !seen.is_empty() {
        // Fit tall banners and the corners of full cubes. Enlarge small items without
        // making a button look as large as a wall panel.
        let span = (hi - lo).max_element().max(0.001);
        let scale = (92.0 / span).min((68.0 / span).max(54.0)).min(112.0) * n as f32 / 96.0;
        let place = |p: Vec3| (flat(p) - (lo + hi) * 0.5) * scale + n as f32 * 0.5;
        for f in seen {
            let shade = if bright {
                1.0
            } else if f.normal.y > 0.7 {
                1.06
            } else if f.normal.x > 0.7 {
                0.68
            } else {
                0.88
            };
            let far = f.p.map(|p| p.dot(eye));
            paint(&mut canvas, &mut near, n, (f.p.map(place), far), f.uv, &look.tile(f.texture), shade);
        }
    }
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let rows = (0..fine).map(|j| (y * fine + j) * n + x * fine);
            let sum: Vec4 = rows.flat_map(|at| &canvas[at..at + fine]).sum();
            // Colors are weighted by their opacity. Take that out again.
            let color = if sum.w > 0.0 { sum.truncate() / sum.w } else { Vec3::ZERO };
            let alpha = sum.w / (fine * fine) as f32 * 255.0;
            rgba.extend([color.x, color.y, color.z, alpha].map(|c| c.round().clamp(0.0, 255.0) as u8));
        }
    }
    Picture { width: size as u32, height: size as u32, rgba }
}
/// Lay a tile over a parallelogram, on top of what is there. The order of the faces is
/// not enough for boxes that reach into each other, so `near` keeps the depth of each pixel.
fn paint(
    canvas: &mut [Vec4],
    near: &mut [f32],
    n: usize,
    (p, depth): ([Vec2; 4], [f32; 4]),
    uv: [Vec2; 4],
    tile: &[u8],
    shade: f32,
) {
    let (dx, dy) = (p[1] - p[0], p[3] - p[0]);
    let det = dx.perp_dot(dy);
    if !det.is_finite() || det.abs() < 1e-6 {
        return;
    }
    let far = p.iter().copied().fold(Vec2::NEG_INFINITY, Vec2::max);
    let first = p.iter().copied().fold(Vec2::INFINITY, Vec2::min);
    let limit = |v: f32| v.clamp(0.0, n as f32) as usize;
    let texel = |v: f32| ((v * TILE as f32) as isize).clamp(0, TILE as isize - 1) as usize;
    for y in limit(first.y.floor())..limit(far.y.ceil()) {
        for x in limit(first.x.floor())..limit(far.x.ceil()) {
            let at = Vec2::new(x as f32, y as f32) + 0.5 - p[0];
            let (s, t) = (at.perp_dot(dy) / det, dx.perp_dot(at) / det);
            if s < 0.0 || t < 0.0 || s >= 1.0 || t >= 1.0 {
                continue;
            }
            let depth = depth[0] + (depth[1] - depth[0]) * s + (depth[3] - depth[0]) * t;
            if depth < near[y * n + x] - 1e-4 {
                continue;
            }
            let uv = uv[0] + (uv[1] - uv[0]) * s + (uv[3] - uv[0]) * t;
            let i = 4 * (texel(uv.y) * TILE + texel(uv.x));
            let color = [tile[i], tile[i + 1], tile[i + 2]].map(|c| (f32::from(c) * shade).min(255.0));
            let alpha = f32::from(tile[i + 3]) / 255.0;
            if alpha == 1.0 {
                near[y * n + x] = near[y * n + x].max(depth);
            }
            let under = &mut canvas[y * n + x];
            *under = (Vec3::from(color) * alpha).extend(alpha) + *under * (1.0 - alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Assets;
    use strata_core::block;

    #[test]
    fn both_halves_of_doors_and_beds() {
        let look = Assets::without_client().look();
        for name in ["oak_door", "oak_door[half=upper]", "red_bed", "red_bed[part=head]"] {
            let faces = item_faces(&look, block(name));
            assert!(faces.len() > look.model(block(name)).faces.len(), "{name}");
            let points = || faces.iter().flat_map(|f| f.p);
            let (lo, hi) = (points().fold(Vec3::MAX, Vec3::min), points().fold(Vec3::MIN, Vec3::max));
            assert!((lo + hi).abs_diff_eq(Vec3::ONE, 1e-5), "{name} is in the middle");
            assert!(((hi - lo).max_element() - 1.2).abs() < 1e-5, "{name} is drawn at 0.6");
        }
        assert_eq!(item_faces(&look, block("stone")).len(), 6);
    }
    #[test]
    fn shape_of_an_icon() {
        let look = Assets::without_client().look();
        for size in [16, 28, 33, 96, 200] {
            let icon = look.icon(block("stone"), size);
            let opaque = |x: u32, y: u32| icon.rgba[((y * size + x) * 4 + 3) as usize] == 255;
            assert!(opaque(size / 2, size / 2) && !opaque(0, 0) && !opaque(size - 1, size - 1));
            let area = icon.rgba.as_chunks::<4>().0.iter().filter(|c| c[3] > 127).count() as f32;
            let part = area / (size * size) as f32;
            assert!((0.48..0.58).contains(&part), "a cube covers {part} at {size}");
        }
        assert_eq!(look.icon(block("stone"), 0).width, 1);
        assert!(look.icon(Id::AIR, 24).rgba.iter().all(|b| *b == 0));
    }
    #[test]
    fn items_show_their_front() {
        let look = Assets::without_client().look();
        let icon = look.icon(block("red_banner"), 64);
        let middle = &icon.rgba[(32 * 64 + 32) * 4..][..3];
        assert!(middle[0] > 2 * middle[1], "cloth in front of the pole: {middle:?}");
        assert_eq!(front(block("chest")), block("chest[facing=south]"));
        assert_eq!(front(block("piston_head")), block("piston_head"));
        // A block picked from the design looks as it does there.
        assert_eq!(front(block("chest[facing=north]")), block("chest[facing=north]"));
    }
}
