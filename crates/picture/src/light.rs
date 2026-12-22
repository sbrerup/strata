//! Block light: what glows, how far it reaches, and which floors stay dark.

use glam::Vec3;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use strata_assets::Look;
pub use strata_assets::emission;
pub use strata_assets::shade::SUN;
use strata_core::survey::survey;
use strata_core::{Area, DIRS, Id, Pos, Result, Survey, World, fail};

const REACH: i32 = 15;
const MAX_CELLS: f64 = 4_000_000.0;
const MAX_SPOTS: usize = 200;
const OPAQUE: u8 = 16;
const TAKEN: u8 = 32;

/// Light in every cell of an area, from lamps in and up to 15 cells around it.
/// Skylight is left out.
pub struct LightField {
    area: Area,
    /// Low four bits hold the light, then `OPAQUE` and `TAKEN`.
    cells: Vec<u8>,
}
impl LightField {
    /// Blocks of the design, and of the survey where the design leaves it visible.
    pub fn new(look: &Look, w: &World, survey: Option<&Survey>, area: Area) -> Result<Self> {
        if !area.valid() {
            fail!("Place some floor blocks or select a region first.");
        }
        let area = area.grown(REACH);
        if area.volume() > MAX_CELLS {
            fail!("Select a smaller floor or room to analyze the lighting.");
        }
        let mut cells = vec![0u8; area.volume() as usize];
        let mut known: FxHashMap<Id, u8> = FxHashMap::default();
        let mut start: [Vec<u32>; 16] = Default::default();
        let mut collect = |p: Pos, id: Id| {
            let cell = *known.entry(id).or_insert_with(|| {
                let opaque = id.base() == "minecraft:tinted_glass" || look.model(id).solid;
                emission(id) | TAKEN | if opaque { OPAQUE } else { 0 }
            });
            let i = area.index(p);
            cells[i] = cell;
            start[usize::from(cell & 15)].push(i as u32);
        };
        w.visit(area, &mut collect);
        if let Some(s) = survey {
            s.terrain.visit(area, |p, id| {
                if w.get(p).is_air() && !w.intent.clears(p) {
                    collect(p, id);
                }
            });
        }
        // Spread from the brightest level down, so each cell gets its final light at once.
        let size = area.size();
        let steps = [1, size.x, size.x * size.z];
        for light in (2..=15u8).rev() {
            let from = std::mem::take(&mut start[usize::from(light)]);
            for i in from {
                let i = i as i32;
                if cells[i as usize] & 15 != light {
                    continue;
                }
                let at = [i % size.x, i / steps[2], i / size.x % size.z];
                for (d, dir) in DIRS.iter().enumerate() {
                    let axis = d / 2;
                    let step = [steps[0], steps[2], steps[1]][axis] * if d % 2 == 0 { 1 } else { -1 };
                    let next = at[axis] + dir[axis];
                    if next < 0 || next >= size[axis] {
                        continue;
                    }
                    let cell = &mut cells[(i + step) as usize];
                    if *cell & OPAQUE == 0 && *cell & 15 < light - 1 {
                        *cell = *cell & !15 | (light - 1);
                        start[usize::from(light - 1)].push((i + step) as u32);
                    }
                }
            }
        }
        Ok(Self { area, cells })
    }
    /// The area that was asked for and 15 cells around it.
    pub fn area(&self) -> Area {
        self.area
    }
    fn cell(&self, p: Pos) -> u8 {
        if self.area.has(p) { self.cells[self.area.index(p)] } else { 0 }
    }
    /// Light at a cell, 0 to 15. Zero outside the area.
    pub fn level(&self, p: Pos) -> u8 {
        self.cell(p) & 15
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightReport {
    /// Floor cells with two empty cells above them.
    pub checked: usize,
    pub below: usize,
    /// The darkest floor cell, or 15 without any.
    pub minimum: u8,
    /// Up to 200 cells above dark floors, darkest first.
    pub spots: Vec<(u8, Pos)>,
}
/// Find floor cells with less light than `target`.
pub fn light_check(look: &Look, w: &World, area: Area, target: u8) -> Result<LightReport> {
    let site = survey(w)?;
    let field = LightField::new(look, w, site.as_deref(), area)?;
    let layer = |y: i32| {
        let mut r = LightReport { checked: 0, below: 0, minimum: 15, spots: Vec::new() };
        let flat = Area::new(Pos::new(area.lo.x, y, area.lo.z), Pos::new(area.hi.x, y, area.hi.z));
        for p in flat.cells() {
            let above = p + Pos::Y;
            let empty = |p| field.cell(p) & TAKEN == 0;
            if field.cell(p) & OPAQUE == 0 || !empty(above) || !empty(above + Pos::Y) {
                continue;
            }
            let light = field.level(above);
            r.checked += 1;
            r.minimum = r.minimum.min(light);
            if light < target {
                r.below += 1;
                r.spots.push((light, above));
            }
        }
        r.spots.sort_by_key(|(light, _)| *light);
        r.spots.truncate(MAX_SPOTS);
        r
    };
    let layers: Vec<_> = (area.lo.y..=area.hi.y).into_par_iter().map(layer).collect();
    let mut out = LightReport { checked: 0, below: 0, minimum: 15, spots: Vec::new() };
    for r in layers {
        out.checked += r.checked;
        out.below += r.below;
        out.minimum = out.minimum.min(r.minimum);
        out.spots.extend(r.spots);
    }
    // Equal light stays in scan order, from the lowest layer up.
    out.spots.sort_by_key(|(light, _)| *light);
    out.spots.truncate(MAX_SPOTS);
    Ok(out)
}

/// A light source for the night preview.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub at: Vec3,
    pub level: u8,
}
/// Lamps the night preview adds up at once.
pub const MAX_LAMPS: usize = 32;

/// The lamps nearest to a point, nearest first. Equal distances keep their order.
pub fn nearest_lamps(lamps: impl IntoIterator<Item = Lamp>, target: Vec3) -> Vec<Lamp> {
    let mut near: Vec<(f32, Lamp)> = lamps.into_iter().map(|l| (l.at.distance_squared(target), l)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(MAX_LAMPS);
    near.into_iter().map(|(_, l)| l).collect()
}
/// Every lamp of the design and of the visible survey in an area, from the bottom up.
pub fn lamps(w: &World, survey: Option<&Survey>, area: Area) -> Vec<Lamp> {
    let mut found: Vec<(Pos, u8)> = Vec::new();
    let mut known: FxHashMap<Id, u8> = FxHashMap::default();
    let mut add = |p: Pos, id: Id| {
        let level = *known.entry(id).or_insert_with(|| emission(id));
        if level > 0 {
            found.push((p, level));
        }
    };
    w.visit(area, &mut add);
    if let Some(s) = survey {
        s.terrain.visit(area, |p, id| {
            if w.get(p).is_air() && !w.intent.clears(p) {
                add(p, id);
            }
        });
    }
    found.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
    found.into_iter().map(|(p, level)| Lamp { at: p.as_vec3() + 0.5, level }).collect()
}
/// Color of a surface at night: multiply with its texture and its light by direction.
/// Walls do not stop this light.
pub fn night(lamps: &[Lamp], at: Vec3) -> Vec3 {
    let glow = |l: &Lamp| ((f32::from(l.level) - l.at.distance(at) * 1.6) / 15.0).clamp(0.0, 1.0);
    let glow = lamps.iter().map(glow).fold(0.0, f32::max);
    Vec3::new(0.27, 0.36, 0.56) + Vec3::new(1.08, 0.72, 0.30) * glow * glow
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_lamps_come_first() {
        let lamp = |x: i32| Lamp { at: Vec3::new(x as f32, 0.0, 0.0), level: 15 };
        let near = nearest_lamps((0..100).map(lamp), Vec3::new(50.0, 0.0, 0.0));
        assert_eq!((near.len(), near[0].at.x, near[1].at.x), (MAX_LAMPS, 50.0, 49.0));
        assert!(night(&near, Vec3::new(50.0, 1.0, 0.0)).x > night(&[], Vec3::ZERO).x);
    }
}
