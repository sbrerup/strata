//! The project being edited: blocks in shared sections, objects, parts and undo.

pub use crate::chunk::{Chunk, Chunks};
use crate::intent::Intent;
use crate::parts::Part;
use crate::{Area, Id, Map, Pos, Result, Set, Tag, fail, legal, local, offset, reading_order, section};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

const MAX_SECTIONS: usize = 150_000;
/// Hours of single blocks. Large edits reach the limits below first.
const MAX_EDITS: usize = 5000;
const MAX_EDIT_SECTIONS: usize = 50_000;
const MAX_EDIT_BYTES: usize = 256 << 20;

/// What one step of undo puts back.
#[derive(Clone, Debug)]
pub struct Edit {
    pub name: String,
    pub changes: Map<Option<Arc<Chunk>>>,
    pub selection: Option<Area>,
    pub revision: i64,
    pub parts: Arc<Vec<Part>>,
    pub intent: Intent,
    pub extensions: Arc<BTreeMap<String, Tag>>,
    pub entities: Arc<Vec<Tag>>,
    /// Set by a move, whose contents reappear elsewhere.
    pub transferred: Option<Area>,
    /// The builder agreed to lose the contents of the changed blocks.
    pub allow_detail_change: bool,
    /// Memory that this step keeps, about.
    pub bytes: usize,
}
impl Edit {
    fn measure(&mut self, w: &World) {
        let blocks: usize = self.changes.values().map(|c| c.as_ref().map_or(0, |c| c.bytes()) + 32).sum();
        let mut other = 0;
        // Data that did not change is shared with the project.
        if !Arc::ptr_eq(&self.entities, &w.entities) {
            other += self.entities.iter().map(Tag::bytes).sum::<usize>();
        }
        if !Arc::ptr_eq(&self.extensions, &w.extensions) {
            other += self.extensions.values().map(Tag::bytes).sum::<usize>();
        }
        if !Arc::ptr_eq(&self.intent.regions, &w.intent.regions) {
            other += self.intent.regions.bytes();
        }
        self.bytes = blocks + other;
    }
}

/// Cloning shares every section, so a copy for another thread or a saved
/// revision costs almost nothing.
#[derive(Clone, Debug)]
pub struct World {
    pub title: String,
    pub author: String,
    pub description: String,
    pub data_version: i32,
    pub chunks: Chunks,
    pub entities: Arc<Vec<Tag>>,
    pub count: i64,
    /// Sections to draw again.
    pub dirty: Set,
    pub selection: Option<Area>,
    pub parts: Arc<Vec<Part>>,
    pub intent: Intent,
    /// Project data owned by other features, such as phases and surveys.
    pub extensions: Arc<BTreeMap<String, Tag>>,
    pub history: VecDeque<Edit>,
    pub future: VecDeque<Edit>,
    pub active: Option<Edit>,
    /// Identifies the current contents. Undo brings back the earlier number.
    pub revision: i64,
    pub serial: i64,
}
/// A block with its data.
pub type Cell = (Id, Option<Arc<Tag>>);

impl Default for World {
    fn default() -> Self {
        Self {
            title: "Untitled".into(),
            author: String::new(),
            description: String::new(),
            data_version: 5023,
            chunks: Chunks::default(),
            entities: Arc::default(),
            count: 0,
            dirty: Set::default(),
            selection: None,
            parts: Arc::default(),
            intent: Intent::default(),
            extensions: Arc::default(),
            history: VecDeque::new(),
            future: VecDeque::new(),
            active: None,
            revision: 0,
            serial: 0,
        }
    }
}

impl World {
    pub fn get(&self, p: Pos) -> Id {
        self.chunks.get(&section(p)).map_or(Id::AIR, |c| c.at(offset(p)))
    }
    pub fn tile(&self, p: Pos) -> Option<&Arc<Tag>> {
        self.chunks.get(&section(p))?.tiles.get(&(offset(p) as u16))
    }
    /// Place a block. Putting the same state again keeps its data.
    pub fn put(&mut self, p: Pos, id: Id) -> Result {
        self.put_with(p, id, None)
    }
    pub fn put_with(&mut self, p: Pos, id: Id, tile: Option<Arc<Tag>>) -> Result {
        self.put_row(p, &mut [(id, tile)])
    }
    /// The same for cells of one section that follow each other along X, in one go.
    pub fn put_row(&mut self, first: Pos, row: &mut [Cell]) -> Result {
        let at = |i: usize| first.with_x(first.x + i as i32);
        let key = section(first);
        let there = self.chunks.get(&key);
        let changes = |(i, (id, tile)): (usize, &Cell)| match there {
            Some(c) => tile.is_some() || c.at(offset(at(i))) != *id,
            None => !id.is_air(),
        };
        let mut changed = row.iter().enumerate().filter(|x| changes(*x)).map(|(i, _)| i);
        let Some(from) = changed.next() else { return Ok(()) };
        let to = changed.next_back().unwrap_or(from);
        let (first, last) = (at(from), at(to));
        if !legal(first) || !legal(last) {
            fail!("Coordinates must be within ±30 million");
        }
        if there.is_none() {
            self.check_room()?;
        }
        if let Some(edit) = &mut self.active {
            edit.changes.entry(key).or_insert_with(|| self.chunks.get(&key).cloned());
            // Faces and corner shading read cells one step away, also diagonally.
            let near = Area::new(first - 1, last + 1).sections();
            if near.lo == near.hi {
                self.dirty.insert(key);
            } else {
                self.dirty.extend(near.cells());
            }
        }
        self.count += self.chunks.set(first, &mut row[from..=to]);
        Ok(())
    }
    /// The same as `put` for every cell of a box, but a whole section at a time.
    pub fn fill(&mut self, area: Area, id: Id) -> Result {
        if !area.legal() {
            fail!("Coordinates must be within ±30 million");
        }
        for key in area.sections().cells() {
            let old = self.chunks.get(&key);
            if old.is_none() && id.is_air() {
                continue;
            }
            let mut cells = old.map_or_else(|| Box::new([Id::AIR; 4096]), |c| c.cells());
            let mut tiles = old.map(|c| c.tiles.clone()).unwrap_or_default();
            let mut changed = false;
            for p in area.intersection(Area::of_section(key)).cells() {
                let i = offset(p);
                if cells[i] != id {
                    cells[i] = id;
                    tiles.remove(&(i as u16));
                    changed = true;
                }
            }
            if changed {
                let mut chunk = Chunk::from_cells(&cells);
                chunk.tiles = tiles;
                self.put_section(key, Some(Arc::new(chunk)))?;
            }
        }
        Ok(())
    }
    fn check_room(&self) -> Result {
        if self.chunks.len() >= MAX_SECTIONS {
            fail!("Too many occupied sections");
        }
        Ok(())
    }
    /// Replace a whole section, much faster than cell by cell. The edit in progress
    /// remembers the old one.
    pub fn put_section(&mut self, key: Pos, chunk: Option<Arc<Chunk>>) -> Result {
        let chunk = chunk.filter(|c| c.count() > 0);
        if let Some(chunk) = &chunk {
            if !chunk.extent().moved(key * 16).legal() {
                fail!("Coordinates must be within ±30 million");
            }
            if !self.chunks.contains_key(&key) {
                self.check_room()?;
            }
        }
        self.count += chunk.as_ref().map_or(0, |c| c.count() as i64);
        let old = self.chunks.replace(key, chunk);
        self.count -= old.as_ref().map_or(0, |c| c.count() as i64);
        if let Some(edit) = &mut self.active {
            edit.changes.entry(key).or_insert(old);
            self.touch(key);
        }
        Ok(())
    }
    /// Take over the blocks, parts, objects, cleared regions and project data of another
    /// version of this project. Sections that are the same stay as they are, so undo and
    /// drawing only see differences.
    pub fn adopt(&mut self, other: &Self) -> Result {
        let mut changed = Vec::new();
        for (key, chunk) in &self.chunks {
            let new = other.chunks.get(key);
            if new.is_none_or(|c| !Arc::ptr_eq(c, chunk) && c != chunk) {
                changed.push((*key, new.cloned()));
            }
        }
        // New sections come last, when those that go away have made room.
        let new = other.chunks.iter().filter(|(key, _)| !self.chunks.contains_key(*key));
        changed.extend(new.map(|(key, chunk)| (*key, Some(chunk.clone()))));
        changed.into_iter().try_for_each(|(key, chunk)| self.put_section(key, chunk))?;
        self.parts = other.parts.clone();
        self.entities = other.entities.clone();
        self.intent = other.intent.clone();
        self.extensions = other.extensions.clone();
        Ok(())
    }

    /// Sections that two versions of a project do not share.
    pub fn unshared<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = Pos> + 'a {
        let shared = |key: &Pos| match (self.chunks.get(key), other.chunks.get(key)) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        let new = other.chunks.keys().filter(|key| !self.chunks.contains_key(*key));
        self.chunks.keys().filter(move |key| !shared(key)).chain(new).copied()
    }

    /// Add a whole section outside an edit. Its blocks replace those that are
    /// there, and its empty cells leave them alone.
    pub fn add_section(&mut self, key: Pos, mut chunk: Chunk) -> Result {
        if chunk.count() == 0 {
            return Ok(());
        }
        if let Some(there) = self.chunks.get(&key) {
            let mut cells = there.cells();
            chunk.blocks().for_each(|(i, id)| cells[i] = id);
            let kept = there.tiles.iter().filter(|(i, _)| there.at(**i as usize) == cells[**i as usize]);
            let mut merged = Chunk::from_cells(&cells);
            merged.tiles = kept.map(|(i, t)| (*i, t.clone())).collect();
            merged.tiles.append(&mut chunk.tiles);
            chunk = merged;
        }
        self.put_section(key, Some(Arc::new(chunk)))
    }
    /// Mark a section and its neighbors for drawing.
    pub fn touch(&mut self, key: Pos) {
        self.dirty.extend(Area::new(key - 1, key + 1).cells());
    }
    pub fn begin(&mut self, name: &str) {
        self.commit();
        self.active = Some(Edit {
            name: name.to_owned(),
            changes: Map::default(),
            selection: self.selection,
            revision: self.revision,
            parts: self.parts.clone(),
            intent: self.intent.clone(),
            extensions: self.extensions.clone(),
            entities: self.entities.clone(),
            transferred: None,
            allow_detail_change: false,
            bytes: 0,
        });
    }
    /// Keep the edit in progress as one undo step. False when nothing changed.
    pub fn commit(&mut self) -> bool {
        fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
            Arc::ptr_eq(a, b) || a == b
        }
        let Some(mut edit) = self.active.take() else { return false };
        self.chunks.pack(edit.changes.keys().copied());
        let changed = !edit.changes.is_empty()
            || !same(&edit.parts, &self.parts)
            || !same(&edit.intent.regions, &self.intent.regions)
            || !same(&edit.entities, &self.entities)
            || !same(&edit.extensions, &self.extensions);
        if changed {
            edit.measure(self);
            self.history.push_back(edit);
            self.future.clear();
            self.serial += 1;
            self.revision = self.serial;
            let mut sections: usize = self.history.iter().map(|e| e.changes.len()).sum();
            let mut bytes: usize = self.history.iter().map(|e| e.bytes).sum();
            while self.history.len() > 1
                && (self.history.len() > MAX_EDITS || sections > MAX_EDIT_SECTIONS || bytes > MAX_EDIT_BYTES)
            {
                let oldest = self.history.pop_front();
                sections -= oldest.as_ref().map_or(0, |e| e.changes.len());
                bytes -= oldest.map_or(0, |e| e.bytes);
            }
        }
        changed
    }
    /// Put back everything since `begin`.
    pub fn cancel(&mut self) {
        if let Some(mut edit) = self.active.take() {
            self.exchange(&mut edit);
        }
    }
    /// Run one named edit. An error leaves the project as it was.
    pub fn edit<T>(&mut self, name: &str, change: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.begin(name);
        let result = change(self);
        if result.is_ok() {
            self.commit();
        } else {
            self.cancel();
        }
        result
    }
    fn exchange(&mut self, e: &mut Edit) {
        use std::mem::swap;
        for (key, other) in &mut e.changes {
            let count = |c: &Option<Arc<Chunk>>| c.as_ref().map_or(0, |c| c.count() as i64);
            self.count += count(other);
            *other = self.chunks.replace(*key, other.take());
            self.count -= count(other);
            self.touch(*key);
        }
        swap(&mut self.selection, &mut e.selection);
        swap(&mut self.parts, &mut e.parts);
        swap(&mut self.entities, &mut e.entities);
        swap(&mut self.intent, &mut e.intent);
        swap(&mut self.extensions, &mut e.extensions);
        swap(&mut self.revision, &mut e.revision);
        e.measure(self);
    }
    /// The name of the step that was undone.
    pub fn undo(&mut self) -> Option<String> {
        self.commit();
        let mut edit = self.history.pop_back()?;
        self.exchange(&mut edit);
        let name = edit.name.clone();
        self.future.push_back(edit);
        Some(name)
    }
    pub fn redo(&mut self) -> Option<String> {
        self.commit();
        let mut edit = self.future.pop_back()?;
        self.exchange(&mut edit);
        let name = edit.name.clone();
        self.history.push_back(edit);
        Some(name)
    }

    /// Bounds of the blocks, without objects or cleared regions.
    pub fn bounds(&self) -> Area {
        self.chunks.bounds()
    }
    /// Every block in the area, section by section from the bottom up.
    pub fn visit(&self, area: Area, mut each: impl FnMut(Pos, Id)) {
        for (key, chunk) in self.sections_in(area) {
            let section = Area::of_section(key);
            let inside = area.contains(section);
            for (i, id) in chunk.blocks() {
                let p = section.lo + local(i);
                if inside || area.has(p) {
                    each(p, id);
                }
            }
        }
    }
    /// The sections that touch an area, from the bottom up.
    pub fn sections_in(&self, area: Area) -> Vec<(Pos, &Arc<Chunk>)> {
        if !area.valid() {
            return Vec::new();
        }
        // Look sections up when the area is small, and go through them all when it is not.
        let keys = area.sections();
        if keys.volume() < self.chunks.len() as f64 {
            return keys.cells().filter_map(|key| Some((key, self.chunks.get(&key)?))).collect();
        }
        let mut found: Vec<_> =
            self.chunks.iter().filter(|(key, _)| keys.has(**key)).map(|(key, c)| (*key, c)).collect();
        found.sort_unstable_by_key(|(key, _)| reading_order(*key));
        found
    }
    /// Section keys from the bottom up, for output that must not depend on hashing.
    pub fn sorted_sections(&self) -> Vec<Pos> {
        let mut keys: Vec<_> = self.chunks.keys().copied().collect();
        keys.sort_unstable_by_key(|k| reading_order(*k));
        keys
    }
    /// The project without its undo history, view state or selection.
    pub fn snapshot(&self) -> Self {
        Self {
            title: self.title.clone(),
            author: self.author.clone(),
            description: self.description.clone(),
            data_version: self.data_version,
            chunks: self.chunks.clone(),
            count: self.count,
            parts: self.parts.clone(),
            entities: self.entities.clone(),
            intent: self.intent.clone(),
            extensions: self.extensions.clone(),
            ..Self::default()
        }
    }
    /// The same, as it was before the edit in progress. That one may wait for an answer for hours.
    pub fn snapshot_before_edit(&self) -> Self {
        let mut before = Self { active: self.active.clone(), ..self.snapshot() };
        before.cancel();
        before
    }
    pub fn parts_mut(&mut self) -> &mut Vec<Part> {
        Arc::make_mut(&mut self.parts)
    }
    pub fn entities_mut(&mut self) -> &mut Vec<Tag> {
        Arc::make_mut(&mut self.entities)
    }
    pub fn extensions_mut(&mut self) -> &mut BTreeMap<String, Tag> {
        Arc::make_mut(&mut self.extensions)
    }
}

/// Whether a cell holds the same block and data in both, wherever it was saved.
pub fn same_cell(a: &World, b: &World, p: Pos) -> bool {
    let (from, to) = (a.get(p), b.get(p));
    if from != to && from.resolved() != to.resolved() {
        return false;
    }
    let unplaced = |t: &Tag| {
        let mut t = t.clone();
        ["x", "y", "z"].iter().for_each(|k| drop(t.remove(k)));
        t
    };
    match (a.tile(p), b.tile(p)) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y || unplaced(x) == unplaced(y),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    #[test]
    fn undo_restores_everything() {
        let mut w = World::default();
        let (stone, chest) = (block("stone"), block("chest"));
        w.edit("Stone", |w| Area::new(Pos::ZERO, Pos::splat(17)).cells().try_for_each(|p| w.put(p, stone)))
            .unwrap();
        assert_eq!((w.count, w.chunks.len(), w.revision), (18 * 18 * 18, 8, 1));
        let shared = w.clone();
        let data = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
        w.edit("Chest", |w| w.put_with(Pos::ZERO, chest, Some(data.clone()))).unwrap();
        assert_eq!((shared.get(Pos::ZERO), w.get(Pos::ZERO)), (stone, chest));
        w.edit("Same", |w| w.put(Pos::ZERO, chest)).unwrap();
        assert_eq!((w.history.len(), w.tile(Pos::ZERO)), (2, Some(&data)), "same state keeps its data");
        assert_eq!(w.undo().as_deref(), Some("Chest"));
        assert_eq!((w.revision, w.get(Pos::ZERO), w.tile(Pos::ZERO)), (1, stone, None));
        w.undo();
        assert_eq!((w.count, w.chunks.len(), w.bounds().valid()), (0, 0, false));
        w.redo();
        w.redo();
        assert_eq!((w.revision, w.count, w.get(Pos::ZERO)), (2, 5832, chest));
        let failed = w.edit("Broken", |w| {
            w.put(Pos::ONE, Id::AIR)?;
            w.put(Pos::splat(30_000_001), stone)
        });
        assert!(failed.is_err() && w.get(Pos::ONE) == stone && w.history.len() == 2);
        w.dirty.clear();
        w.edit("Edge", |w| w.put(Pos::new(15, 3, 3), chest)).unwrap();
        assert_eq!(w.dirty, Set::from_iter([Pos::ZERO, Pos::X]));
        w.dirty.clear();
        w.edit("Corner", |w| w.put(Pos::splat(16), chest)).unwrap();
        assert_eq!(w.dirty.len(), 8, "shading reads diagonal cells");
    }
    #[test]
    fn rows_are_the_same_as_single_cells() {
        let kinds = [Id::AIR, Id::AIR, block("stone"), block("chest"), block("barrel")];
        let data = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
        let (mut rows, mut cells) = (World::default(), World::default());
        let mut random = 7u32;
        let mut next = |n: usize| {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (random >> 16) as usize % n
        };
        for step in 0..3000 {
            let start = next(16);
            let first =
                Pos::new(start as i32 - 16 * next(2) as i32, next(2) as i32 * 15, next(2) as i32 * 15);
            let row: Vec<Cell> = (0..=next(16 - start))
                .map(|_| (kinds[next(kinds.len())], (next(4) == 0).then(|| data.clone())))
                .collect();
            rows.dirty.clear();
            cells.dirty.clear();
            rows.edit("Row", |w| w.put_row(first, &mut row.clone())).unwrap();
            cells
                .edit("Cells", |w| {
                    row.iter().cloned().enumerate().try_for_each(|(i, (id, tile))| {
                        w.put_with(first.with_x(first.x + i as i32), id, tile)
                    })
                })
                .unwrap();
            assert!(rows.chunks == cells.chunks, "{step}");
            assert_eq!((rows.count, rows.bounds()), (cells.count, cells.bounds()), "{step}");
            assert!(rows.dirty.is_superset(&cells.dirty), "{step}");
            assert_eq!(rows.history.len(), cells.history.len(), "{step}");
        }
    }
    /// Random edits against a plain map of cells.
    #[test]
    fn same_as_a_plain_map() {
        type Plain = std::collections::BTreeMap<(i32, i32, i32), (Id, bool)>;
        fn check(w: &World, plain: &Plain, step: usize) {
            let mut seen = Vec::new();
            w.visit(Area::new(Pos::splat(-99), Pos::splat(99)), |p, id| {
                seen.push((reading_order(p), (id, w.tile(p).is_some())));
            });
            // Sections come one after another, each in reading order.
            seen.sort_unstable();
            assert!(seen.iter().copied().eq(plain.iter().map(|(p, c)| (*p, *c))), "step {step}");
            assert_eq!(w.count as usize, plain.len());
            let bounds = plain.keys().fold(Area::EMPTY, |mut b, (y, z, x)| {
                b.add(Pos::new(*x, *y, *z));
                b
            });
            assert_eq!(w.bounds(), bounds, "step {step}");
            assert!(w.chunks.values().all(|c| c.count() > 0 && (w.active.is_some() || c.packed().is_none())));
        }
        let mut states: Vec<Id> = (0..400).map(|n| block(&format!("strata_check:random_{n}"))).collect();
        states[0] = Id::AIR;
        let data = Arc::new(Tag::default());
        let mut random = 77u64;
        let mut next = |n: usize| {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (random >> 33) as usize % n
        };
        let (mut w, mut plain) = (World::default(), Plain::new());
        let (mut before, mut after): (Vec<Plain>, Vec<Plain>) = (Vec::new(), Vec::new());
        for step in 0..240 {
            match next(8) {
                0 | 1 if !before.is_empty() => {
                    after.push(std::mem::replace(&mut plain, before.pop().unwrap()));
                    w.undo().unwrap();
                }
                2 if !after.is_empty() => {
                    before.push(std::mem::replace(&mut plain, after.pop().unwrap()));
                    w.redo().unwrap();
                }
                kind => {
                    let old = plain.clone();
                    // From one state in a few cells to hundreds in all of them.
                    let kinds = [1, 2, 4, 15, 60, 400][next(6)];
                    let size = [2, 9, 20][next(3)];
                    let corner = Pos::new(next(40) as i32, next(40) as i32, next(40) as i32) - 25;
                    w.begin("Edit");
                    for _ in 0..[1, 40, 6000][next(3)] {
                        let p = corner + Pos::new(next(size) as i32, next(size) as i32, next(size) as i32);
                        let id = states[next(kinds + 1).min(399)];
                        let tile = next(9) == 0;
                        w.put_with(p, id, tile.then(|| data.clone())).unwrap();
                        let kept = plain.get(&reading_order(p)).is_some_and(|c| *c == (id, true));
                        if id.is_air() {
                            plain.remove(&reading_order(p));
                        } else {
                            plain.insert(reading_order(p), (id, tile || kept));
                        }
                    }
                    if step % 5 == 0 {
                        check(&w, &plain, step);
                    }
                    if kind == 7 {
                        w.cancel();
                        plain = old;
                    } else if w.commit() {
                        before.push(old);
                        after.clear();
                    }
                }
            }
            check(&w, &plain, step);
        }
    }
    #[test]
    fn another_version() {
        let mut w = World { title: "Mine".into(), ..World::default() };
        let spots = [0, 40, 80].map(|x| Pos::new(x, 1, 2));
        spots.iter().for_each(|p| w.put(*p, block("stone")).unwrap());
        let before = w.snapshot();
        let mut other = w.snapshot();
        other.title = "Theirs".into();
        other.put(spots[0], block("dirt")).unwrap();
        other.put(spots[0], block("stone")).unwrap();
        other.put(spots[1], Id::AIR).unwrap();
        other.put(spots[2], block("glass")).unwrap();
        other.put(-spots[2], block("glass")).unwrap();
        other.entities_mut().push(Tag::map([("id", "minecraft:pig".into())]));
        other.extensions_mut().insert("Notes".into(), Tag::default());
        w.edit("Restore", |w| w.adopt(&other)).unwrap();
        let same = |a: &World, b: &World| {
            a.chunks == b.chunks
                && (a.count, a.bounds()) == (b.count, b.bounds())
                && (&a.entities, &a.extensions) == (&b.entities, &b.extensions)
        };
        assert!(same(&w, &other) && w.title == "Mine");
        let mut touched: Vec<_> = w.history[0].changes.keys().map(|k| k.x).collect();
        touched.sort_unstable();
        assert_eq!(touched, [-5, 2, 5], "equal sections are left alone");
        w.undo();
        assert!(same(&w, &before));
        w.redo();
        assert!(same(&w, &other));
    }
    #[test]
    fn a_filled_box_is_the_same_as_cell_by_cell() {
        let mut start = World::default();
        let (stone, chest) = (block("stone"), block("chest"));
        let data = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
        for (i, p) in Area::new(Pos::splat(-20), Pos::splat(3)).cells().enumerate() {
            match i % 7 {
                0 => start.put(p, stone).unwrap(),
                3 => start.put_with(p, chest, Some(data.clone())).unwrap(),
                _ => {}
            }
        }
        start.edit("Base", |w| w.put(Pos::splat(40), stone)).unwrap();
        for area in [Area::new(Pos::new(-17, -33, -9), Pos::new(18, 2, 16)), Area::at(Pos::splat(3))] {
            for id in [stone, chest, Id::AIR, block("glass")] {
                let (mut a, mut b) = (start.clone(), start.clone());
                a.edit("Fill", |w| w.fill(area, id)).unwrap();
                b.edit("Fill", |w| area.cells().try_for_each(|p| w.put(p, id))).unwrap();
                assert!(a.chunks == b.chunks && a.count == b.count && a.bounds() == b.bounds());
                assert!(a.history.len() == b.history.len() && a.dirty.is_superset(&b.dirty));
                // Where nothing changes there is no step to undo.
                if a.history.len() > start.history.len() {
                    a.undo();
                }
                assert!(a.chunks == start.chunks && a.count == start.count);
            }
        }
        let far = Area::new(Pos::splat(crate::LIMIT), Pos::splat(crate::LIMIT + 1));
        assert!(start.edit("Far", |w| w.fill(far, stone)).is_err());
    }
    #[test]
    fn whole_sections() {
        let mut w = World::default();
        let full = Arc::new(Chunk::from_cells(&[block("stone"); 4096]));
        w.edit("Two", |w| {
            w.put_section(Pos::ZERO, Some(full.clone()))?;
            w.put_section(Pos::new(3, 0, 0), Some(full.clone()))
        })
        .unwrap();
        assert_eq!((w.count, w.bounds()), (8192, Area::new(Pos::ZERO, Pos::new(63, 15, 15))));
        let shared = w.snapshot();
        let version = |w: &World| w.chunks[&Pos::ZERO].version();
        w.edit("Less", |w| {
            w.put(Pos::ONE, Id::AIR)?;
            w.put_section(Pos::new(3, 0, 0), None)
        })
        .unwrap();
        assert_eq!((w.count, w.bounds().hi, w.dirty.len()), (4095, Pos::splat(15), 27 + 27));
        assert_ne!(version(&w), version(&shared));
        assert_eq!((shared.count, shared.get(Pos::ONE)), (8192, block("stone")), "a copy stays as it was");
        w.undo();
        assert!(w.chunks == shared.chunks && version(&w) == version(&shared) && w.count == 8192);
        let far = w.put_section(Pos::splat(2_000_000), Some(full));
        assert_eq!(far.unwrap_err().0, "Coordinates must be within ±30 million");
    }
    #[test]
    fn history_stays_small() {
        let mut w = World::default();
        for n in 0..MAX_EDITS + 40 {
            w.edit("Edit", |w| w.put(Pos::ZERO, block(if n % 2 == 0 { "stone" } else { "dirt" }))).unwrap();
        }
        assert_eq!((w.history.len(), w.revision), (MAX_EDITS, MAX_EDITS as i64 + 40));
        // Objects with 60 MB of data that every edit replaces.
        let heavy = |n: i64| Tag::Longs(vec![n; 7_500_000]);
        for n in 0..7 {
            w.edit("Heavy", |w| {
                w.extensions_mut().insert("Notes".into(), heavy(n));
                Ok(())
            })
            .unwrap();
        }
        let bytes: usize = w.history.iter().map(|e| e.bytes).sum();
        assert!(bytes <= MAX_EDIT_BYTES && w.history.len() == 4, "{bytes} in {}", w.history.len());
        assert_eq!(w.undo().as_deref(), Some("Heavy"));
        assert_eq!(w.extensions["Notes"], heavy(5));
    }
    /// Each step of digging into a site keeps a list of its own.
    #[test]
    fn dug_sites_count() {
        let mut w = World::default();
        let dug =
            |x| crate::intent::Region { name: String::new(), area: Area::at(Pos::new(x, 0, 0)), mask: None };
        w.intent = (0..1000).map(dug).collect::<Vec<_>>().into();
        for x in 1000..1010 {
            w.begin("Dig");
            w.intent.add(dug(x));
            assert!(w.commit() && w.intent.clears(Pos::new(x, 0, 0)));
        }
        let list = 1000 * size_of::<crate::intent::Region>();
        w.undo();
        for step in w.history.iter().chain(&w.future) {
            assert!((list..list * 3).contains(&step.bytes), "{} of {list}", step.bytes);
        }
        w.edit("Stone", |w| w.put(Pos::ZERO, block("stone"))).unwrap();
        assert!(w.history.back().unwrap().bytes < 100, "a shared list costs nothing");
    }
    #[test]
    fn visits_only_the_area() {
        let mut w = World::default();
        for p in Area::new(Pos::splat(-20), Pos::splat(20)).cells().step_by(7) {
            w.put(p, block("stone")).unwrap();
        }
        for area in [Area::new(Pos::splat(-3), Pos::splat(4)), Area::new(Pos::splat(-99), Pos::splat(99))] {
            let mut seen = 0;
            w.visit(area, |p, _| seen += i32::from(area.has(p)));
            assert_eq!(seen, area.cells().filter(|p| !w.get(*p).is_air()).count() as i32);
        }
    }
}
