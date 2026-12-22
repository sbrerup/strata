//! A copied region that can be turned, mirrored and pasted, and the basic shapes.

use crate::block::{Transform, transform_state};
use crate::intent::Intent;
use crate::objects::{
    capture_entities, check_tile_move, compatible_tile, stamp_entities, transform_entities, transformed_tile,
};
use crate::parts::{Part, fold_name, new_uid, take_utf16, transform_parts, validate_parts};
use crate::{Area, DIRS, Id, Map, Pos, Result, Tag, World, coords, fail, local, reading_order};
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::collections::HashSet;
use std::sync::Arc;

/// Where a cell of a box of `size` lands after a turn or mirror.
pub fn transformed_position(p: Pos, size: Pos, t: Transform) -> Pos {
    match t {
        Transform::Rotate => Pos::new(size.z - 1 - p.z, p.y, p.x),
        Transform::MirrorX => Pos::new(size.x - 1 - p.x, p.y, p.z),
        Transform::MirrorZ => Pos::new(p.x, p.y, size.z - 1 - p.z),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pattern {
    pub size: Pos,
    pub blocks: Map<Id>,
    pub tiles: Map<Arc<Tag>>,
    pub entities: Vec<Tag>,
    pub intent: Intent,
    pub parts: Vec<Part>,
}
/// How a pattern lands in the project.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    /// Empty cells of the pattern remove what is there.
    pub include_air: bool,
    /// Objects are copies, not the originals moved.
    pub duplicate: bool,
    pub include_parts: bool,
}
impl Default for Stamp {
    fn default() -> Self {
        Self { include_air: false, duplicate: true, include_parts: true }
    }
}

impl Pattern {
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.intent.is_empty() && self.entities.is_empty() && self.parts.is_empty()
    }
    pub fn copy(w: &World, area: Area, include_parts: bool) -> Result<Self> {
        if !area.valid() {
            fail!("Select a region to copy");
        }
        let mut next = Self {
            size: area.size(),
            entities: capture_entities(w, area)?,
            intent: w.intent.clipped(area, -area.lo),
            ..Self::default()
        };
        if include_parts {
            let complete = |part: &&Part| part.occurrences().all(|b| area.contains(b));
            next.parts = w.parts.iter().filter(complete).map(|part| part.moved(-area.lo)).collect();
        }
        let sections = w.sections_in(area);
        let most = sections.iter().map(|(_, c)| c.count()).sum::<usize>();
        next.blocks.reserve(most.min(area.volume() as usize));
        for (key, chunk) in sections {
            let inside = |i: usize| Some(key * 16 + local(i)).filter(|p| area.has(*p)).map(|p| p - area.lo);
            next.blocks.extend(chunk.blocks().filter_map(|(i, id)| Some((inside(i)?, id))));
            let tile = |(i, tile): (&u16, &Arc<Tag>)| Some((inside(*i as usize)?, tile.clone()));
            next.tiles.extend(chunk.tiles.iter().filter_map(tile));
        }
        Ok(next)
    }
    pub fn stamp(&self, w: &mut World, to: Pos, options: Stamp) -> Result {
        let target = Area::sized(to, self.size);
        if !target.legal() {
            fail!("Paste outside the project limits");
        }
        self.tiles.values().try_for_each(|t| check_tile_move(t))?;
        if options.include_parts && !self.parts.is_empty() {
            stamp_parts(w, &self.parts, to, |p| self.blocks.contains_key(&p))?;
        }
        if options.include_air || !self.intent.is_empty() {
            if options.include_air && target.volume() > 32_000_000.0 {
                fail!("Choose a smaller volume to paste air");
            }
            let mut remove = Vec::new();
            w.visit(target, |p, _| {
                let empty = !self.blocks.contains_key(&(p - to));
                if empty && (options.include_air || self.intent.clears(p - to)) {
                    remove.push(p);
                }
            });
            remove.into_iter().try_for_each(|p| w.put(p, Id::AIR))?;
            if options.include_air {
                w.intent.mark(target, true, "")?;
            } else {
                let mut placement = self.intent.clone();
                placement.translate(to);
                w.intent.append(&placement)?;
            }
        }
        for (p, id) in &self.blocks {
            let tile = self.tiles.get(p).cloned();
            if tile.is_none() && w.tile(to + *p).is_some() {
                w.put(to + *p, Id::AIR)?;
            }
            w.put_with(to + *p, *id, tile)?;
        }
        stamp_entities(w, &self.entities, to, options.duplicate)
    }
    /// Turn or mirror everything together. On an error the pattern is unchanged.
    pub fn transform(&mut self, t: Transform) -> Result {
        let size = self.size;
        let mut assembly = World { parts: Arc::new(std::mem::take(&mut self.parts)), ..World::default() };
        let parts = assembly.parts.clone();
        let turned = transform_parts(&mut assembly, Area::sized(Pos::ZERO, size), t, Pos::ZERO)
            .and_then(|()| transform_entities(&self.entities, size, t))
            .and_then(|entities| {
                let turn = |(p, tile): (&Pos, &Arc<Tag>)| {
                    Ok((transformed_position(*p, size, t), Arc::new(transformed_tile(Tag::clone(tile), t)?)))
                };
                Ok((entities, self.tiles.iter().map(turn).collect::<Result<_>>()?))
            });
        let (entities, tiles) = match turned {
            Ok(done) => done,
            Err(e) => {
                self.parts = Vec::clone(&parts);
                return Err(e);
            }
        };
        self.parts = Vec::clone(&assembly.parts);
        self.entities = entities;
        self.tiles = tiles;
        self.intent.transform(size, t);
        let mut states = FxHashMap::default();
        let mut state = |id| *states.entry(id).or_insert_with(|| transform_state(id, t));
        self.blocks =
            self.blocks.iter().map(|(p, id)| (transformed_position(*p, size, t), state(*id))).collect();
        if t == Transform::Rotate {
            self.size = Pos::new(size.z, size.y, size.x);
        }
        Ok(())
    }
}

/// Add copied parts. `holds` tells which cells of the copy have a block.
pub(crate) fn stamp_parts(w: &mut World, parts: &[Part], to: Pos, holds: impl Fn(Pos) -> bool) -> Result {
    let mut combined = Vec::clone(&w.parts);
    let mut ids: HashSet<_> = combined.iter().map(|p| p.uid.clone()).collect();
    let mut names: HashSet<_> = combined.iter().map(|p| fold_name(&p.name)).collect();
    for part in parts {
        let mut part = part.moved(to);
        if !part.copies.is_empty() {
            for area in part.occurrences() {
                let mut blocked = None;
                w.visit(area, |q, _| {
                    if blocked.is_none_or(|b| reading_order(q) < reading_order(b)) && !holds(q - to) {
                        blocked = Some(q);
                    }
                });
                if let Some(q) = blocked {
                    fail!(
                        "Linked region contains existing scenery at {}. Move it or paste without links.",
                        coords(q, "  ")
                    );
                }
            }
        }
        if ids.contains(&part.uid) {
            part.uid = new_uid();
        }
        ids.insert(part.uid.clone());
        let stem = take_utf16(&part.name, 74).to_owned();
        for n in 2.. {
            if !names.contains(&fold_name(&part.name)) {
                break;
            }
            part.name = format!("{stem} {n}");
        }
        names.insert(fold_name(&part.name));
        combined.push(part);
    }
    validate_parts(&combined)?;
    w.parts = Arc::new(combined);
    Ok(())
}

/// Every cell on a straight line, both ends included.
pub fn line(a: Pos, b: Pos) -> Result<impl Iterator<Item = Pos>> {
    let n = (a - b).abs().max_element().max(1);
    if n > 2_000_000 {
        fail!("Line exceeds two million blocks");
    }
    let step = (b - a).as_dvec3();
    Ok((0..=n).map(move |i| {
        let v = step * (f64::from(i) / f64::from(n));
        // Halves round away from zero, as they always have in saved lines.
        a + Pos::new(v.x.round() as i32, v.y.round() as i32, v.z.round() as i32)
    }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    Box,
    Cylinder,
    Sphere,
}
/// Cells of a shape that fills a box. A cylinder stands along `axis`.
pub fn shape(b: Area, kind: Shape, hollow: bool, axis: usize) -> Result<impl Iterator<Item = Pos>> {
    if b.volume() > 32_000_000.0 {
        fail!("Edit at most 32 million cells at once");
    }
    let size = b.size().as_dvec3();
    let inside = move |p: Pos| {
        if !b.has(p) {
            return false;
        }
        if kind == Shape::Box {
            return true;
        }
        let mut d = ((p - b.lo).as_dvec3() * 2.0 + 1.0) / size - DVec3::ONE;
        if kind == Shape::Cylinder {
            d[axis] = 0.0;
        }
        d.length_squared() <= 1.000001
    };
    let buried = move |p| inside(p) && DIRS.iter().all(|d| inside(p + *d));
    // The buried cells of a row are one run, so a row is searched from both ends only and
    // a large hollow shape costs little more than its shell.
    let rows = Area { lo: b.lo, hi: Pos::new(b.lo.x, b.hi.y, b.hi.z) };
    Ok(rows.cells().flat_map(move |row| {
        let at = move |x| Pos::new(x, row.y, row.z);
        let (lo, hi) = (b.lo.x, b.hi.x);
        let first = (lo..=hi).find(|x| hollow && buried(at(*x)));
        let last = first.and_then(|_| (lo..=hi).rfind(|x| buried(at(*x))));
        let left = lo..=first.map_or(hi, |x| x - 1);
        left.chain(last.into_iter().flat_map(move |x| x + 1..=hi)).map(at).filter(move |p| inside(*p))
    }))
}

/// Replace connected cells of the same state, inside the selection if there is one.
pub fn flood(w: &mut World, start: Pos, id: Id) -> Result {
    let old = w.get(start);
    if old == id || old.is_air() {
        return Ok(());
    }
    let replace = |w: &mut World, p: Pos| {
        let tile = compatible_tile(old, id, w.tile(p).map(|t| &**t)).map(Arc::new);
        w.put_with(p, id, tile)
    };
    let mut todo = vec![start];
    replace(w, start)?;
    while let Some(p) = todo.pop() {
        for q in DIRS.map(|d| p + d) {
            if w.get(q) == old && w.selection.is_none_or(|s| s.has(q)) {
                replace(w, q)?;
                todo.push(q);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    #[test]
    fn shapes() {
        let b = Area::new(Pos::ZERO, Pos::splat(4));
        let count = |kind, hollow| shape(b, kind, hollow, 1).unwrap().count();
        assert_eq!((count(Shape::Box, false), count(Shape::Box, true)), (125, 125 - 27));
        assert!(count(Shape::Sphere, false) < count(Shape::Cylinder, false));
        assert_eq!(line(Pos::ZERO, Pos::new(3, 1, 0)).unwrap().count(), 4);
        assert_eq!(line(Pos::ONE, Pos::ONE).unwrap().collect::<HashSet<_>>().len(), 1);
    }
    #[test]
    fn a_hollow_shape_is_the_shell_of_the_solid_one() {
        let lo = Pos::new(-9, 14, -1);
        for size in Area::new(Pos::ONE, Pos::new(9, 6, 7)).cells().chain([Pos::new(33, 20, 41)]) {
            let b = Area::sized(lo, size);
            for (kind, axis) in [Shape::Box, Shape::Cylinder, Shape::Sphere].into_iter().zip(0..) {
                let cells = |hollow| shape(b, kind, hollow, (axis + size.x as usize) % 3).unwrap();
                let solid: HashSet<Pos> = cells(false).collect();
                let shell = b.cells().filter(|p| solid.contains(p));
                let shell = shell.filter(|p| DIRS.iter().any(|d| !solid.contains(&(*p + *d))));
                assert!(cells(true).eq(shell), "{kind:?} {size}");
            }
        }
    }
    #[test]
    fn midpoints_and_faces() {
        let cells = |b| line(Pos::ZERO, b).unwrap().map(|p| (p.x, p.y, p.z)).collect::<Vec<_>>();
        assert_eq!(cells(Pos::new(2, 1, -1)), [(0, 0, 0), (1, 1, -1), (2, 1, -1)], "halves go outward");
        assert!(line(Pos::ZERO, Pos::new(2_000_001, 0, 0)).is_err());
        let b = Area::new(Pos::ZERO, Pos::new(4, 6, 4));
        let layers = |axis| {
            let mut layers = [0; 7];
            shape(b, Shape::Cylinder, true, axis).unwrap().for_each(|p| layers[p.y as usize] += 1);
            layers
        };
        let standing = layers(1);
        assert!(standing[0] == standing[6] && standing[0] > standing[3], "both ends are closed");
        assert_ne!(standing, layers(0));
        assert!(shape(Area::sized(Pos::ZERO, Pos::splat(318)), Shape::Box, false, 1).is_err());
    }
    #[test]
    fn filling_stays_in_the_selection() {
        let (stone, stairs) = (block("stone"), block("oak_stairs[facing=north]"));
        let mut w = World::default();
        let cube = Area::new(Pos::splat(-12), Pos::splat(12));
        w.edit("Fill", |w| cube.cells().try_for_each(|p| w.put(p, stone))).unwrap();
        w.edit("Flood", |w| flood(w, Pos::ZERO, stairs)).unwrap();
        assert!(w.count == 15_625 && cube.cells().all(|p| w.get(p) == stairs));
        w.undo();
        assert_eq!(w.get(Pos::ZERO), stone);
        w.selection = Some(Area::new(Pos::ZERO, Pos::splat(2)));
        // The start itself always changes, and only selected neighbors follow.
        flood(&mut w, Pos::new(-1, 0, 0), stairs).unwrap();
        assert_eq!(cube.cells().filter(|p| w.get(*p) == stairs).count(), 28);
        flood(&mut w, Pos::splat(40), stone).unwrap();
        assert_eq!(w.count, 15_625, "nothing to fill in empty space");
    }
    #[test]
    fn a_failed_turn_changes_nothing() {
        let mut w = World::default();
        w.put(Pos::ZERO, block("oak_stairs[facing=east]")).unwrap();
        w.entities_mut().push(Tag::map([("id", "minecraft:pig".into())]));
        let mut p = Pattern::copy(&w, w.bounds(), false).unwrap();
        p.entities = vec![Tag::map([("id", "minecraft:pig".into())])];
        let before = p.clone();
        assert!(p.transform(Transform::Rotate).is_err());
        assert!(p.blocks == before.blocks && p.size == before.size && p.entities == before.entities);
        let outside = p.stamp(&mut w, Pos::splat(crate::LIMIT + 1), Stamp::default());
        assert_eq!(outside.unwrap_err().0, "Paste outside the project limits");
        assert_eq!(Pattern::copy(&w, Area::EMPTY, false).err().unwrap().0, "Select a region to copy");
    }
    #[test]
    fn turning_a_pattern_four_times_changes_nothing() {
        let mut w = World::default();
        w.put(Pos::ZERO, block("oak_stairs[facing=east]")).unwrap();
        w.put(Pos::new(3, 1, 1), block("oak_log[axis=x]")).unwrap();
        w.intent.mark(Area::new(Pos::X, Pos::new(2, 0, 0)), true, "").unwrap();
        let original = Pattern::copy(&w, Area::new(Pos::ZERO, Pos::new(3, 1, 1)), true).unwrap();
        let mut p = original.clone();
        p.transform(Transform::Rotate).unwrap();
        assert_eq!((p.size, p.blocks[&Pos::new(1, 0, 0)].prop("facing")), (Pos::new(2, 2, 4), "south"));
        (0..3).for_each(|_| p.transform(Transform::Rotate).unwrap());
        assert_eq!((&p.blocks, &p.intent), (&original.blocks, &original.intent));
        let mut target = World::default();
        target.put(Pos::new(11, 0, 0), block("dirt")).unwrap();
        p.stamp(&mut target, Pos::new(10, 0, 0), Stamp::default()).unwrap();
        assert_eq!((target.count, target.get(Pos::new(11, 0, 0))), (2, Id::AIR), "cleared cells apply");
    }
}
