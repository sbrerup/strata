//! The clipboard: a copied region of any size, kept in sections like a project.

use crate::block::{Transform, transform_state};
use crate::objects::{
    capture_entities, check_tile_move, stamp_entities, transform_entities, transformed_tile,
};
use crate::parts::transform_parts;
use crate::pattern::{Pattern, Stamp, stamp_parts, transformed_position};
use crate::world::Chunk;
use crate::{Area, Id, Map, Pos, Result, Set, Tag, World, fail, local, offset, reading_order, section};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// `Pattern` is easier to fill cell by cell. This is the one for copies of a project,
/// which may hold millions of blocks.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    pub size: Pos,
    /// Blocks, objects, cleared cells and parts. The lowest corner is at 0, 0, 0.
    pub world: World,
}

/// How cells of one world land in another: turned, mirrored or moved in one piece.
struct Remap<'a, To, Back, Turn, Data> {
    from: &'a World,
    /// Only these cells of `from`.
    area: Area,
    to: To,
    back: Back,
    turn: Turn,
    data: Data,
}
impl<To, Back, Turn, Data> Remap<'_, To, Back, Turn, Data>
where
    To: Fn(Pos) -> Pos + Sync,
    Back: Fn(Pos) -> Pos + Sync,
    Turn: Fn(Id) -> Id + Sync,
    Data: Fn(&Arc<Tag>) -> Result<Arc<Tag>> + Sync,
{
    fn run(&self) -> Result<Vec<(Pos, Arc<Chunk>)>> {
        let mut keys = Set::default();
        for (key, chunk) in self.from.sections_in(self.area) {
            let there = chunk.extent().moved(key * 16).intersection(self.area);
            if there.valid() {
                keys.extend(Area::new((self.to)(there.lo), (self.to)(there.hi)).sections().cells());
            }
        }
        let mut keys = Vec::from_iter(keys);
        keys.sort_unstable_by_key(|k| reading_order(*k));
        let made = keys.par_iter().map(|key| Ok((*key, self.section(*key)?)));
        let made: Vec<_> = made.collect::<Result<_>>()?;
        Ok(made.into_iter().filter(|(_, c)| c.count() > 0).collect())
    }
    fn section(&self, key: Pos) -> Result<Arc<Chunk>> {
        let first = (self.back)(key * 16);
        let source = Area::new(first, (self.back)(key * 16 + 15));
        let steps = [Pos::X, Pos::Y, Pos::Z].map(|d| (self.back)(key * 16 + d) - first);
        // The cells come from up to eight sections.
        let base = section(source.lo);
        let sources = Area { lo: base, hi: base + 1 }.cells();
        let chunks: Vec<_> = sources.map(|k| (k, self.from.chunks.get(&k))).collect();
        let cells: Vec<_> = chunks.iter().map(|(_, c)| c.map(|c| c.turned(&self.turn))).collect();
        let whole = self.area.contains(source);
        let mut out = [Id::AIR; 4096];
        for (row, out) in out.chunks_mut(16).enumerate() {
            let start = local(row * 16);
            let mut p = first + steps[1] * start.y + steps[2] * start.z;
            for cell in out {
                let q = section(p) - base;
                if let Some(cells) = &cells[(q.x + q.z * 2 + q.y * 4) as usize]
                    && (whole || self.area.has(p))
                {
                    *cell = cells[offset(p)];
                }
                p += steps[0];
            }
        }
        let mut chunk = Chunk::from_cells(&out);
        for (k, from) in chunks {
            for (i, tile) in from.into_iter().flat_map(|c| &c.tiles) {
                let p = k * 16 + local(*i as usize);
                let q = (self.to)(p);
                if section(q) == key && self.area.has(p) {
                    chunk.tiles.insert(offset(q) as u16, (self.data)(tile)?);
                }
            }
        }
        Ok(Arc::new(chunk))
    }
}

impl From<&Pattern> for Clip {
    /// Large patterns are faster to paste this way.
    fn from(pattern: &Pattern) -> Self {
        let mut sections: Map<Box<[Id; 4096]>> = Map::default();
        for (p, id) in &pattern.blocks {
            let cells = sections.entry(section(*p)).or_insert_with(|| Box::new([Id::AIR; 4096]));
            cells[offset(*p)] = *id;
        }
        let mut world = World {
            intent: pattern.intent.clone(),
            entities: Arc::new(pattern.entities.clone()),
            parts: Arc::new(pattern.parts.clone()),
            ..World::default()
        };
        let mut chunks: Map<Chunk> =
            sections.into_iter().map(|(key, cells)| (key, Chunk::from_cells(&cells))).collect();
        for (p, tile) in &pattern.tiles {
            if let Some(chunk) = chunks.get_mut(&section(*p)) {
                chunk.tiles.insert(offset(*p) as u16, tile.clone());
            }
        }
        world.count = chunks.values().map(|c| c.count() as i64).sum();
        world.chunks = chunks.into_iter().map(|(key, chunk)| (key, Arc::new(chunk))).collect();
        Self { size: pattern.size, world }
    }
}
impl Clip {
    pub fn is_empty(&self) -> bool {
        let w = &self.world;
        w.count == 0 && w.intent.is_empty() && w.entities.is_empty() && w.parts.is_empty()
    }
    /// Every block, with its place in the clip.
    pub fn visit(&self, each: impl FnMut(Pos, Id)) {
        self.world.visit(self.world.bounds(), each);
    }
    pub fn copy(w: &World, area: Area, include_parts: bool) -> Result<Self> {
        if !area.valid() {
            fail!("Select a region to copy");
        }
        let mut world = World {
            data_version: w.data_version,
            entities: Arc::new(capture_entities(w, area)?),
            intent: w.intent.clipped(area, -area.lo),
            ..World::default()
        };
        if include_parts {
            let complete = |part: &&crate::Part| part.occurrences().all(|b| area.contains(b));
            world.parts =
                Arc::new(w.parts.iter().filter(complete).map(|part| part.moved(-area.lo)).collect());
        }
        let moved = Remap {
            from: w,
            area,
            to: |p| p - area.lo,
            back: |p| p + area.lo,
            turn: |id| id,
            data: |t: &Arc<Tag>| Ok(t.clone()),
        };
        moved.run()?.into_iter().try_for_each(|(key, chunk)| world.put_section(key, Some(chunk)))?;
        Ok(Self { size: area.size(), world })
    }
    pub fn stamp(&self, w: &mut World, to: Pos, options: Stamp) -> Result {
        let target = Area::sized(to, self.size);
        if !target.legal() {
            fail!("Paste outside the project limits");
        }
        if options.include_air && target.volume() > 32_000_000.0 {
            fail!("Choose a smaller volume to paste air");
        }
        let clip = &self.world;
        clip.chunks.values().flat_map(|c| c.tiles.values()).try_for_each(|t| check_tile_move(t))?;
        if options.include_parts && !clip.parts.is_empty() {
            stamp_parts(w, &clip.parts, to, |p| !clip.get(p).is_air())?;
        }
        let moved = Remap {
            from: clip,
            area: clip.bounds(),
            to: |p| p + to,
            back: |p| p - to,
            turn: |id| id,
            data: |t: &Arc<Tag>| Ok(t.clone()),
        };
        let mut work: Vec<_> = moved.run()?.into_iter().map(|(key, chunk)| (key, Some(chunk))).collect();
        let clears = options.include_air || !clip.intent.is_empty();
        if clears {
            let known: Set = work.iter().map(|(key, _)| *key).collect();
            let there = w.sections_in(target).into_iter().filter(|(key, _)| !known.contains(key));
            work.extend(there.map(|(key, _)| (key, None)));
        }
        let old = &w.chunks;
        let changed = work.into_par_iter().filter_map(|(key, new)| {
            let Some(old) = old.get(&key) else { return Some((key, new)) };
            let section = Area::of_section(key);
            let (mut cells, mut tiles) = (old.cells(), old.tiles.clone());
            let mut remove = |p: Pos| {
                cells[offset(p)] = Id::AIR;
                tiles.remove(&(offset(p) as u16));
            };
            if options.include_air {
                target.intersection(section).cells().for_each(&mut remove);
            } else {
                for r in clip.intent.regions.iter() {
                    let cells = r.area.moved(to).intersection(section).cells();
                    cells.filter(|p| r.covers(*p - to)).for_each(&mut remove);
                }
            }
            for (i, id) in new.iter().flat_map(|c| c.blocks()) {
                cells[i] = id;
                tiles.remove(&(i as u16));
            }
            tiles.extend(new.iter().flat_map(|c| &c.tiles).map(|(i, t)| (*i, t.clone())));
            let mut chunk = Chunk::from_cells(&cells);
            chunk.tiles = tiles;
            (**old != chunk).then(|| (key, Some(Arc::new(chunk))))
        });
        let mut changed: Vec<_> = changed.collect();
        changed.sort_unstable_by_key(|(key, _)| reading_order(*key));
        changed.into_iter().try_for_each(|(key, chunk)| w.put_section(key, chunk))?;
        if options.include_air {
            w.intent.mark(target, true, "")?;
        } else if clears {
            let mut placement = clip.intent.clone();
            placement.translate(to);
            w.intent.append(&placement)?;
        }
        stamp_entities(w, &clip.entities, to, options.duplicate)
    }
    /// Turn or mirror everything together. On an error the clip is unchanged.
    pub fn transform(&mut self, t: Transform) -> Result {
        let (old, size) = (&self.world, self.size);
        let mut world = World {
            data_version: old.data_version,
            parts: old.parts.clone(),
            entities: Arc::new(transform_entities(&old.entities, size, t)?),
            intent: old.intent.clone(),
            ..World::default()
        };
        world.intent.transform(size, t);
        transform_parts(&mut world, Area::sized(Pos::ZERO, size), t, Pos::ZERO)?;
        let mut states = FxHashMap::default();
        for id in old.chunks.values().flat_map(|c| c.states()) {
            states.entry(id).or_insert_with(|| transform_state(id, t));
        }
        let turned = Remap {
            from: old,
            area: old.bounds(),
            to: |p| transformed_position(p, size, t),
            back: |p: Pos| match t {
                Transform::Rotate => Pos::new(p.z, p.y, size.z - 1 - p.x),
                // A mirror is its own opposite.
                _ => transformed_position(p, size, t),
            },
            turn: |id| states.get(&id).copied().unwrap_or(id),
            data: |tile: &Arc<Tag>| Ok(Arc::new(transformed_tile(Tag::clone(tile), t)?)),
        };
        turned.run()?.into_iter().try_for_each(|(key, chunk)| world.put_section(key, Some(chunk)))?;
        self.world = world;
        if t == Transform::Rotate {
            self.size = Pos::new(size.z, size.y, size.x);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Part, block, parts::Copy};

    /// A small build across several sections, with everything a clipboard carries.
    fn yard() -> World {
        let names =
            ["oak_stairs[facing=east]", "oak_log[axis=x]", "stone", "lantern", "rail[shape=ascending_east]"];
        let mut w = World::default();
        let mut random = 9u32;
        for p in Area::new(Pos::new(-9, 3, -22), Pos::new(24, 21, 13)).cells() {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if let Some(name) = names.get((random >> 24) as usize % 9) {
                w.put(p, block(name)).unwrap();
            }
        }
        for (i, p) in [Pos::new(-9, 4, 0), Pos::new(15, 15, 15), Pos::new(16, 15, 5)].into_iter().enumerate()
        {
            let sign = Tag::map([("id", "minecraft:sign".into()), ("n", (i as i32).into())]);
            w.put_with(p, block("oak_sign[rotation=4]"), Some(Arc::new(sign))).unwrap();
        }
        let clear = Area::new(Pos::new(0, 2, 0), Pos::new(9, 9, 9));
        clear.cells().for_each(|p| w.put(p, Id::AIR).unwrap());
        w.intent.mark(clear, true, "Yard").unwrap();
        w.intent.mark(Area::new(Pos::splat(3), Pos::splat(5)), false, "").unwrap();
        let stand = [2.5, 3.0, 4.5].map(Tag::Double).to_vec();
        w.entities_mut().push(Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", Tag::list(stand))]));
        let mut part = Part::new("Wall", Area::new(Pos::new(-8, 3, -8), Pos::new(-4, 6, -8)));
        part.copies.push(Copy { at: Pos::new(4, 3, -20), ..Copy::default() });
        w.parts_mut().push(part);
        w
    }
    fn same(clip: &Clip, pattern: &Pattern) {
        assert_eq!(clip.size, pattern.size);
        assert_eq!(clip.world.count, pattern.blocks.len() as i64);
        assert!(pattern.blocks.iter().all(|(p, id)| clip.world.get(*p) == *id));
        assert!(pattern.tiles.iter().all(|(p, t)| clip.world.tile(*p) == Some(t)));
        let tiles: usize = clip.world.chunks.values().map(|c| c.tiles.len()).sum();
        assert_eq!(tiles, pattern.tiles.len());
        assert_eq!((&clip.world.intent, &*clip.world.parts), (&pattern.intent, &pattern.parts));
        assert_eq!(*clip.world.entities, pattern.entities);
    }
    #[test]
    fn agrees_with_a_pattern() {
        let w = yard();
        for area in [w.bounds().grown(2), Area::new(Pos::new(-5, 3, -7), Pos::new(17, 20, 13))] {
            let mut clip = Clip::copy(&w, area, true).unwrap();
            let mut pattern = Pattern::copy(&w, area, true).unwrap();
            same(&clip, &pattern);
            assert_eq!(Clip::from(&pattern).world.chunks, clip.world.chunks);
            same(&Clip::from(&pattern), &pattern);
            for t in [Transform::Rotate, Transform::MirrorX, Transform::Rotate, Transform::MirrorZ] {
                clip.transform(t).unwrap();
                pattern.transform(t).unwrap();
                same(&clip, &pattern);
                for options in [
                    Stamp { duplicate: false, include_parts: false, ..Stamp::default() },
                    Stamp { include_air: true, duplicate: false, include_parts: false },
                ] {
                    let (mut a, mut b) = (yard(), yard());
                    let to = Pos::new(5, -4, 7);
                    a.edit("Paste", |w| clip.stamp(w, to, options)).unwrap();
                    b.edit("Paste", |w| pattern.stamp(w, to, options)).unwrap();
                    assert!(a.chunks == b.chunks && a.count == b.count && a.bounds() == b.bounds());
                    assert!(a.intent == b.intent && a.entities == b.entities);
                    assert!(a.dirty.is_superset(&b.dirty));
                    a.undo();
                    assert!(a.chunks == yard().chunks && a.count == yard().count);
                }
            }
        }
    }
    #[test]
    fn four_turns_and_two_mirrors_change_nothing() {
        let w = yard();
        let original = Clip::copy(&w, w.bounds(), true).unwrap();
        let mut clip = original.clone();
        for t in [
            [Transform::Rotate; 4],
            [Transform::MirrorX, Transform::MirrorZ, Transform::MirrorX, Transform::MirrorZ],
        ] {
            t.into_iter().for_each(|t| clip.transform(t).unwrap());
            assert!(clip.world.chunks == original.world.chunks && clip.world.parts == original.world.parts);
        }
        let mut empty = World::default();
        clip.stamp(&mut empty, w.bounds().lo, Stamp { duplicate: false, ..Stamp::default() }).unwrap();
        assert!(empty.chunks == w.chunks && empty.intent == w.intent.clipped(w.bounds(), Pos::ZERO));
        assert!(Clip::default().is_empty() && !clip.is_empty());
        assert_eq!(Clip::copy(&w, Area::EMPTY, true).unwrap_err().0, "Select a region to copy");
        let far = clip.stamp(&mut empty, Pos::splat(crate::LIMIT), Stamp::default());
        assert_eq!(far.unwrap_err().0, "Paste outside the project limits");
    }
}
