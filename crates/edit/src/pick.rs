//! What a ray from the eye meets first.

use crate::camera::Camera;
use crate::plane::Planes;
use crate::player;
use glam::{DVec3, Vec3};
use std::cell::Cell;
use strata_core::survey::Survey;
use strata_core::world::Chunk;
use strata_core::{Area, Id, Pos, World, legal, offset, section};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: DVec3,
    pub dir: DVec3,
}
impl Ray {
    pub fn at(&self, t: f64) -> DVec3 {
        self.origin + self.dir * t
    }
}

/// Shows the pick boxes of a block's model, such as `&|id, show| show(&assets.model(id).pick)`.
/// An empty list means the collision shape.
pub type Boxes<'a> = &'a dyn Fn(Id, &mut dyn FnMut(&[(Vec3, Vec3)]));
/// Without a Minecraft client: every block is hit where a player would bump into it.
pub fn no_boxes(_: Id, show: &mut dyn FnMut(&[(Vec3, Vec3)])) {
    show(&[]);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub cell: Pos,
    /// The side that was hit, pointing out of the cell.
    pub normal: Pos,
    /// Exactly on that side.
    pub point: DVec3,
    /// The box of the block that was hit. None on a bare work plane.
    pub surface: Option<(DVec3, DVec3)>,
}
impl Hit {
    pub fn on_block(&self) -> bool {
        self.surface.is_some()
    }
}

/// The nearest box of one block within `reach`, exactly as in Play. A hit shortens
/// `reach`, so blocks can be tested in any order.
pub fn aim_at_block(ray: &Ray, cell: Pos, id: Id, boxes: Boxes, reach: &mut f64) -> Option<Hit> {
    let mut best = None;
    if !id.is_air() {
        boxes(id, &mut |pick| {
            let aim = player::aim_at_block(ray.origin, ray.dir, cell, id, pick, reach);
            best = aim.map(|a| Hit { cell, normal: a.normal, point: a.point, surface: Some((a.lo, a.hi)) });
        });
    }
    best
}

/// A flat surface to draw on: the work plane, or the face where a stroke began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sheet {
    pub normal: Pos,
    /// Exact height along the normal's axis, such as 0.5 on a slab.
    pub height: f64,
    /// The layer of cells that belongs to it.
    pub layer: i32,
}
impl Sheet {
    pub fn axis(&self) -> usize {
        if self.normal.x != 0 {
            0
        } else if self.normal.y != 0 {
            1
        } else {
            2
        }
    }
    /// Where a ray meets the surface, in a cell that may be edited.
    pub fn trace(&self, ray: &Ray, reach: f64, ceiling: i32) -> Option<Hit> {
        let axis = self.axis();
        if ray.dir[axis].abs() < 0.001 {
            return None;
        }
        let t = (self.height - ray.origin[axis]) / ray.dir[axis];
        if !(0.0..=reach).contains(&t) {
            return None;
        }
        let mut point = ray.at(t);
        point[axis] = self.height;
        let mut cell = point.floor().as_ivec3();
        cell[axis] = self.layer;
        (legal(cell) && cell.y <= ceiling).then_some(Hit { cell, normal: self.normal, point, surface: None })
    }
}

/// The blocks a builder can see: the design, and the surveyed site where the design
/// has nothing.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub world: &'a World,
    /// Only while the site is shown.
    pub site: Option<&'a Survey>,
    pub boxes: Boxes<'a>,
}
impl<'a> Scene<'a> {
    pub fn block(&self, p: Pos) -> Id {
        strata_core::survey::site_block(self.world, self.site, p)
    }
    /// For looking at many cells close together.
    pub fn reader(&self) -> Reader<'a> {
        Reader { world: self.world, site: self.site, near: Cell::new(None) }
    }
    /// Bounds of everything a ray can hit.
    pub fn bounds(&self) -> Area {
        let mut bounds = self.world.bounds();
        if let Some(site) = self.site {
            bounds.include(site.terrain.bounds());
        }
        bounds
    }
    /// The part of the way from a small place to the eye that no block bars, so that a roof does
    /// not hide what is below it. All of it, when there is no room for the eye before the first
    /// block.
    pub fn clear_part(&self, to: &Camera, planes: &Planes, place: Area) -> f64 {
        if to.flat() || !place.valid() || place.size().max_element() > 4 {
            return 1.0;
        }
        let center = place.center();
        let way = to.settled(planes).eye - center;
        let (length, dir) = (way.length(), way.normalize());
        let edge = (place.size().as_dvec3() / 2.0 / dir.abs()).min_element() - 0.01;
        let ray = Ray { origin: center + dir * edge, dir };
        let hit = self.trace(&ray, length - edge, self.bounds(), planes.ceiling());
        let room = hit.map(|hit| hit.point.distance(ray.origin) - 0.3).filter(|room| *room > 1.0);
        room.map_or(1.0, |room| (edge + room) / length)
    }
    /// The first block on a ray, inside `bounds` and not above `ceiling`.
    pub fn trace(&self, ray: &Ray, mut reach: f64, mut bounds: Area, ceiling: i32) -> Option<Hit> {
        bounds.hi.y = bounds.hi.y.min(ceiling);
        if !bounds.valid() {
            return None;
        }
        let steady = |n: f64| if n.abs() < 1e-8 { 1e-8 } else { n };
        let dir = DVec3::new(steady(ray.dir.x), steady(ray.dir.y), steady(ray.dir.z));
        let a = (bounds.lo.as_dvec3() - ray.origin) / dir;
        let b = (bounds.hi.as_dvec3() + 1.0 - ray.origin) / dir;
        let enter = a.min(b).max_element().max(0.0);
        let exit = a.max(b).min_element().min(reach);
        if exit <= enter {
            return None;
        }
        let mut p = (ray.origin + dir * enter).floor().as_ivec3().clamp(bounds.lo, bounds.hi);
        let step = dir.signum().as_ivec3();
        let delta = (1.0 / dir).abs();
        let mut next = ((p + step.max(Pos::ZERO)).as_dvec3() - ray.origin) / dir;
        let blocks = self.reader();
        for _ in 0..100_000 {
            let id = blocks.get(p);
            if let Some(hit) = aim_at_block(ray, p, id, self.boxes, &mut reach) {
                return Some(hit);
            }
            let side = if next.x < next.y {
                if next.x < next.z { 0 } else { 2 }
            } else if next.y < next.z {
                1
            } else {
                2
            };
            if next[side] > exit {
                break;
            }
            p[side] += step[side];
            next[side] += delta[side];
            if !bounds.has(p) {
                break;
            }
        }
        None
    }
}

type Near<'a> = (Pos, Option<&'a Chunk>, Option<&'a Chunk>);
/// Remembers the last section, so a walk through neighboring cells or across empty land
/// looks each section up once.
pub struct Reader<'a> {
    world: &'a World,
    site: Option<&'a Survey>,
    near: Cell<Option<Near<'a>>>,
}
impl Reader<'_> {
    pub fn get(&self, p: Pos) -> Id {
        let key = section(p);
        let (_, design, site) = self.near.get().filter(|n| n.0 == key).unwrap_or_else(|| {
            let site = self.site.and_then(|s| s.terrain.chunks.get(&key));
            let near = (key, self.world.chunks.get(&key).map(|c| &**c), site.map(|c| &**c));
            self.near.set(Some(near));
            near
        });
        let id = design.map_or(Id::AIR, |c| c.at(offset(p)));
        match site {
            Some(site) if id.is_air() => {
                let id = site.at(offset(p));
                if id.is_air() || self.world.intent.clears(p) { Id::AIR } else { id }
            }
            _ => id,
        }
    }
}

/// The object under a ray, by its footprint. `block` is the cell of the nearest block:
/// an object behind it does not count.
pub fn aim_at_object(ray: &Ray, footprints: &[Area], block: Option<Pos>, ceiling: i32) -> Option<usize> {
    let steady = |n: f64| if n.abs() < 1e-8 { 1e-8 } else { n };
    let dir = DVec3::new(steady(ray.dir.x), steady(ray.dir.y), steady(ray.dir.z));
    let distance = |b: &Area| {
        let (a, z) = ((b.lo.as_dvec3() - ray.origin) / dir, (b.hi.as_dvec3() + 1.0 - ray.origin) / dir);
        let start = a.min(z).max_element().max(0.0);
        if start <= a.max(z).min_element() { start } else { f64::INFINITY }
    };
    let mut best = block.map_or(f64::INFINITY, |p| distance(&Area::at(p)) + 0.001);
    let mut picked = None;
    for (i, b) in footprints.iter().enumerate().filter(|(_, b)| b.valid() && b.lo.y <= ceiling) {
        let near = distance(b);
        if near < best {
            (best, picked) = (near, Some(i));
        }
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    /// The post and one arm of a fence, and the lower half of a slab.
    fn posts(id: Id, show: &mut dyn FnMut(&[(Vec3, Vec3)])) {
        match id.short() {
            "oak_fence" => show(&[
                (Vec3::new(0.375, 0.0, 0.375), Vec3::new(0.625, 1.0, 0.625)),
                (Vec3::new(0.625, 0.375, 0.4375), Vec3::new(1.0, 0.5625, 0.5625)),
                (Vec3::new(0.625, 0.75, 0.4375), Vec3::new(1.0, 0.9375, 0.5625)),
            ]),
            "oak_slab" => show(&[(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))]),
            _ => show(&[]),
        }
    }
    fn ray(origin: [f64; 3], dir: [f64; 3]) -> Ray {
        Ray { origin: origin.into(), dir: DVec3::from(dir).normalize() }
    }

    #[test]
    fn a_clear_way_to_the_eye() {
        let (mut w, planes, mut to) = (World::default(), Planes::default(), Camera::default());
        let place = Area::at(Pos::ZERO);
        w.put(Pos::ZERO, block("oak_sign")).unwrap();
        (to.target, to.pitch, to.distance) = (place.center(), 1.2, 12.0);
        let part = |w: &World, place| {
            Scene { world: w, site: None, boxes: &no_boxes }.clear_part(&to, &planes, place)
        };
        assert_eq!(part(&w, place), 1.0, "nothing is in the way");
        for (x, z) in (-9..10).flat_map(|x| (-9..10).map(move |z| (x, z))) {
            w.put(Pos::new(x, 4, z), block("stone")).unwrap();
        }
        let eye = place.center().y + 12.0 * 1.2_f64.sin() * part(&w, place);
        assert!((3.0..4.0).contains(&eye), "just below the roof: {eye}");
        assert_eq!(part(&w, Area::new(Pos::ZERO, Pos::splat(8))), 1.0, "too large to go inside");
        w.put(Pos::Y, block("stone")).unwrap();
        assert_eq!(part(&w, place), 1.0, "no room at all");
    }
    #[test]
    fn partial_blocks() {
        let fence = block("oak_fence[east=true]");
        let aim = |x: f64, y: f64| {
            aim_at_block(&ray([x, y, 3.0], [0.0, 0.0, -1.0]), Pos::ZERO, fence, &posts, &mut 5.0)
        };
        assert_eq!(aim(0.85, 0.1), None, "through the gap under a rail");
        let hit = aim(0.5, 0.1).unwrap();
        assert_eq!((hit.point, hit.normal), (DVec3::new(0.5, 0.1, 0.625), Pos::Z));
        assert_eq!(aim(0.85, 0.5).unwrap().point.z, 0.5625);
        // Reach shrinks to the nearest box.
        let mut reach = 5.0;
        aim_at_block(&ray([0.5, 0.1, 3.0], [0.0, 0.0, -1.0]), Pos::ZERO, fence, &posts, &mut reach);
        assert_eq!(reach, 2.375);
        let mut short = 2.0;
        assert!(
            aim_at_block(&ray([0.5, 0.1, 3.0], [0.0, 0.0, -1.0]), Pos::ZERO, fence, &posts, &mut short)
                .is_none()
        );
        // Without a model the block still has a shape, and air never does.
        assert!(
            aim_at_block(
                &ray([0.5, 0.5, 3.0], [0.0, 0.0, -1.0]),
                Pos::ZERO,
                block("poppy"),
                &no_boxes,
                &mut 5.0
            )
            .is_some()
        );
        assert!(
            aim_at_block(&ray([0.5, 0.5, 3.0], [0.0, 0.0, -1.0]), Pos::ZERO, Id::AIR, &no_boxes, &mut 5.0)
                .is_none()
        );
        assert!(
            aim_at_block(
                &ray([0.5, 0.5, 0.5], [0.0, 0.0, -1.0]),
                Pos::ZERO,
                block("stone"),
                &no_boxes,
                &mut 5.0
            )
            .is_none(),
            "not from inside"
        );
    }
    #[test]
    fn tall_boxes_do_not_own_the_air_above() {
        let tall =
            |_: Id, show: &mut dyn FnMut(&[(Vec3, Vec3)])| show(&[(Vec3::ZERO, Vec3::new(1.0, 1.5, 1.0))]);
        let down = ray([0.5, 4.0, 0.5], [0.0, -1.0, 0.0]);
        let hit = aim_at_block(&down, Pos::ZERO, block("oak_fence"), &tall, &mut 9.0).unwrap();
        assert_eq!(hit.point.y, 1.0);
    }
    #[test]
    fn first_block_on_the_way() {
        let mut w = World::default();
        let stone = block("stone");
        w.put(Pos::new(0, 0, 0), block("oak_slab")).unwrap();
        w.put(Pos::new(-1, 0, 0), stone).unwrap();
        w.put(Pos::new(-40_000, 0, 0), stone).unwrap();
        w.put(Pos::new(0, 5, 0), stone).unwrap();
        let mut site = Survey::default();
        site.terrain.put(Pos::new(3, 0, 0), stone).unwrap();
        let mut bounds = w.bounds();
        bounds.include(site.terrain.bounds());
        let scene = |site| Scene { world: &w, site, boxes: &posts };
        let level = |y: f64| ray([9.5, y, 0.5], [-1.0, 0.0, 0.0]);
        let cell = |s: Scene, r: &Ray, ceiling| s.trace(r, 1e6, bounds, ceiling).map(|h| h.cell);
        assert_eq!(cell(scene(None), &level(0.25), 99), Some(Pos::ZERO));
        assert_eq!(cell(scene(None), &level(0.75), 99), Some(Pos::new(-1, 0, 0)), "over the slab");
        assert_eq!(cell(scene(Some(&site)), &level(0.75), 99), Some(Pos::new(3, 0, 0)), "the site shows");
        let far = ray([-1.5, 0.5, 0.5], [-1.0, 0.0, 0.0]);
        assert_eq!(cell(scene(None), &far, 99), Some(Pos::new(-40_000, 0, 0)));
        let down = ray([0.5, 9.0, 0.5], [0.0, -1.0, 0.0]);
        assert_eq!(cell(scene(None), &down, 99), Some(Pos::new(0, 5, 0)));
        assert_eq!(cell(scene(None), &down, 4), Some(Pos::ZERO), "hidden layers cannot be hit");
        assert_eq!(cell(scene(None), &down, -1), None);
        assert_eq!(scene(None).trace(&down, 3.0, bounds, 99), None, "out of reach");
        let mut cleared = w.clone();
        cleared.intent.mark(Area::at(Pos::new(3, 0, 0)), true, "").unwrap();
        let scene = Scene { world: &cleared, site: Some(&site), boxes: &posts };
        assert_eq!(cell(scene, &level(0.75), 99), Some(Pos::new(-1, 0, 0)), "cleared cells are open");
    }
    #[test]
    fn sheets() {
        let slab = Sheet { normal: Pos::Y, height: 0.5, layer: 0 };
        let hit = slab.trace(&ray([0.75, 4.0, 0.5], [1.0, -1.0, 0.0]), 99.0, 9).unwrap();
        assert_eq!(
            (hit.cell, hit.point, hit.on_block()),
            (Pos::new(4, 0, 0), DVec3::new(4.25, 0.5, 0.5), false)
        );
        assert!(slab.trace(&ray([0.5, 4.0, 0.5], [1.0, 0.0, 0.0]), 99.0, 9).is_none());
        assert!(slab.trace(&ray([0.5, 4.0, 0.5], [0.0, -1.0, 0.0]), 99.0, -1).is_none(), "above the cut");
        assert!(slab.trace(&ray([0.5, 4.0, 0.5], [0.0, 1.0, 0.0]), 99.0, 9).is_none(), "behind the eye");
        assert!(slab.trace(&ray([3e7 + 5.0, 4.0, 0.0], [0.0, -1.0, 0.0]), 99.0, 9).is_none(), "off the map");
    }
    #[test]
    fn objects() {
        let at = |x| Area::at(Pos::new(x, 0, 0));
        let along = ray([-5.0, 0.5, 0.5], [1.0, 0.0, 0.0]);
        let list = [at(8), Area::EMPTY, at(4)];
        assert_eq!(aim_at_object(&along, &list, None, 9), Some(2));
        assert_eq!(aim_at_object(&along, &list, Some(Pos::new(2, 0, 0)), 9), None, "behind a block");
        assert_eq!(aim_at_object(&along, &list, Some(Pos::new(4, 0, 0)), 9), Some(2), "in the same cell");
        assert_eq!(aim_at_object(&along, &list, None, -1), None);
    }
}
