//! Storage of 16×16×16 cells. Most sections hold a few states, so a cell takes one to
//! eight bits, and a section of one state or a few blocks takes next to nothing.

use crate::world::Cell;
use crate::{Area, Id, Map, Pos, Tag, local};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Sections with fewer blocks than this list them.
const FEW: usize = 16;

#[derive(Clone, Debug)]
enum Cells {
    One(Id),
    /// The occupied cells and their index, in order.
    Few(Box<[(u16, Id)]>),
    /// The words hold 1, 2, 4 or 8 bits for each cell, which number the states in the
    /// order of their first use. State 0 is always air.
    Packed {
        bits: u32,
        states: Box<[Id]>,
        words: Box<[u64]>,
    },
    /// While a section changes, or with more than 255 states.
    Wide(Box<[Id; 4096]>),
}
/// One bit for each field of a word that is not zero, side by side.
fn occupied<const BITS: u32>(mut word: u64) -> u64 {
    // Ones in the lowest `have` bits of every `width` bits.
    const fn every(have: u32, width: u32) -> u64 {
        !0 / ((1 << width) - 1) * ((1 << have) - 1)
    }
    let mut shift = BITS / 2;
    while shift > 0 {
        word |= word >> shift;
        shift /= 2;
    }
    if BITS == 1 {
        return word;
    }
    word &= every(1, BITS);
    let (mut have, mut width) = (1, BITS);
    while width < 64 {
        word |= word >> (width - have);
        have *= 2;
        width *= 2;
        word &= if width == 64 { (1 << have) - 1 } else { every(have, width) };
    }
    word
}
impl Cells {
    fn at(&self, i: usize) -> Id {
        match self {
            Self::One(id) => *id,
            Self::Few(blocks) => {
                blocks.iter().find(|(at, _)| *at as usize == i).map_or(Id::AIR, |(_, id)| *id)
            }
            Self::Packed { bits, states, words } => {
                let at = i * *bits as usize;
                states[(words[at / 64] >> (at % 64)) as usize & ((1 << bits) - 1)]
            }
            Self::Wide(cells) => cells[i],
        }
    }
    /// The smallest form for these cells. The same cells always give the same form.
    fn pack(cells: &[Id; 4096]) -> Option<Self> {
        thread_local! {
            // The number of each state plus one, or zero.
            static KNOWN: RefCell<Vec<u16>> = RefCell::new(vec![0; 65536]);
        }
        if cells.iter().all(|c| *c == cells[0]) {
            return Some(Self::One(cells[0]));
        }
        let mut blocks = (0..).zip(cells).filter(|(_, id)| !id.is_air()).map(|(i, id)| (i, *id));
        let few: Vec<_> = blocks.by_ref().take(FEW).collect();
        if few.len() < FEW {
            return Some(Self::Few(few.into()));
        }
        let mut states = vec![Id::AIR];
        let mut numbers = [0u8; 4096];
        let fits = KNOWN.with_borrow_mut(|known| {
            known[0] = 1;
            let fits = numbers.iter_mut().zip(cells).all(|(number, id)| {
                let known = &mut known[id.0 as usize];
                if *known == 0 {
                    if states.len() == 256 {
                        return false;
                    }
                    states.push(*id);
                    *known = states.len() as u16;
                }
                *number = (*known - 1) as u8;
                true
            });
            states.iter().for_each(|id| known[id.0 as usize] = 0);
            fits
        });
        if !fits {
            return None;
        }
        let bits = match states.len() {
            0..=2 => 1,
            3..=4 => 2,
            5..=16 => 4,
            _ => 8,
        };
        let word = |fields: &[u8]| fields.iter().rev().fold(0, |word, n| word << bits | u64::from(*n));
        let words = numbers.chunks(64 / bits).map(word).collect();
        Some(Self::Packed { bits: bits as u32, states: states.into(), words })
    }
    /// All cells, each state replaced by what `turn` makes of it.
    fn unpack(&self, out: &mut [Id; 4096], turn: impl Fn(Id) -> Id) {
        match self {
            Self::One(id) => out.fill(turn(*id)),
            Self::Few(blocks) => {
                out.fill(Id::AIR);
                blocks.iter().for_each(|(i, id)| out[*i as usize] = turn(*id));
            }
            Self::Packed { bits, states, words } => {
                let mut turned = [Id::AIR; 256];
                turned.iter_mut().zip(states).for_each(|(to, id)| *to = turn(*id));
                for (out, word) in out.chunks_mut(64 / *bits as usize).zip(words) {
                    let mut word = *word;
                    for cell in out {
                        *cell = turned[(word & ((1 << bits) - 1)) as usize];
                        word >>= bits;
                    }
                }
            }
            Self::Wide(cells) => out.iter_mut().zip(cells.iter()).for_each(|(to, id)| *to = turn(*id)),
        }
    }
    /// Which of 64 cells in a row are occupied.
    fn mask(&self, group: usize) -> u64 {
        match self {
            Self::One(id) => u64::from(id.is_air()).wrapping_sub(1),
            Self::Few(blocks) => {
                let here = blocks.iter().filter(|(i, _)| *i as usize / 64 == group);
                here.fold(0, |mask, (i, _)| mask | 1 << (i % 64))
            }
            Self::Packed { bits, words, .. } => {
                let n = *bits as usize;
                let gather = match bits {
                    1 => occupied::<1>,
                    2 => occupied::<2>,
                    4 => occupied::<4>,
                    _ => occupied::<8>,
                };
                let words = words[group * n..][..n].iter().enumerate();
                words.fold(0, |mask, (i, word)| mask | gather(*word) << (i * 64 / n))
            }
            Self::Wide(cells) => {
                let cells = cells[group * 64..][..64].iter().enumerate();
                cells.fold(0, |mask, (i, id)| mask | u64::from(!id.is_air()) << i)
            }
        }
    }
    fn wide(&mut self) -> &mut [Id; 4096] {
        if !matches!(self, Self::Wide(_)) {
            let mut cells = Box::new([Id::AIR; 4096]);
            self.unpack(&mut cells, |id| id);
            *self = Self::Wide(cells);
        }
        let Self::Wide(cells) = self else { unreachable!() };
        cells
    }
}

/// Sixteen cells in each direction. Copied only when a shared one changes.
#[derive(Clone, Debug)]
pub struct Chunk {
    cells: Cells,
    count: usize,
    /// Extra data of chests, signs and similar blocks, by cell.
    pub tiles: BTreeMap<u16, Arc<Tag>>,
    extent: OnceLock<Area>,
    version: u64,
}
impl Default for Chunk {
    fn default() -> Self {
        Self {
            cells: Cells::One(Id::AIR),
            count: 0,
            tiles: BTreeMap::new(),
            extent: OnceLock::new(),
            version: 0,
        }
    }
}
impl PartialEq for Chunk {
    fn eq(&self, other: &Self) -> bool {
        self.count == other.count
            && self.tiles == other.tiles
            && match (&self.cells, &other.cells) {
                (Cells::One(a), Cells::One(b)) => a == b,
                (Cells::Few(a), Cells::Few(b)) => a == b,
                (Cells::Wide(a), Cells::Wide(b)) => a == b,
                (Cells::Packed { states: a, words: x, .. }, Cells::Packed { states: b, words: y, .. }) => {
                    a == b && x == y
                }
                _ => self.cells() == other.cells(),
            }
    }
}
fn next_version() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}
impl Chunk {
    /// A section from all its cells in the order of `offset`.
    pub fn from_cells(cells: &[Id; 4096]) -> Self {
        let cells = Cells::pack(cells).unwrap_or_else(|| Cells::Wide(Box::new(*cells)));
        let count = (0..64).map(|g| cells.mask(g).count_ones() as usize).sum();
        let chunk = Self { cells, count, version: next_version(), ..Self::default() };
        chunk.extent();
        chunk
    }
    /// All cells in the order of `offset`.
    pub fn cells(&self) -> Box<[Id; 4096]> {
        self.turned(|id| id)
    }
    /// All cells, each state replaced by what `turn` makes of it.
    pub(crate) fn turned(&self, turn: impl Fn(Id) -> Id) -> Box<[Id; 4096]> {
        let mut out = Box::new([Id::AIR; 4096]);
        self.cells.unpack(&mut out, turn);
        out
    }
    /// The state of a cell, by `offset`.
    pub fn at(&self, i: usize) -> Id {
        self.cells.at(i)
    }
    /// Occupied cells.
    pub fn count(&self) -> usize {
        self.count
    }
    /// Occupied cells and their index.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, Id)> + '_ {
        (0..64).flat_map(move |group| {
            let mut left = self.cells.mask(group);
            std::iter::from_fn(move || {
                let i = group * 64 + left.trailing_zeros() as usize;
                (left != 0).then(|| {
                    left &= left - 1;
                    (i, self.cells.at(i))
                })
            })
        })
    }
    /// Every state in this section once, without air.
    pub fn states(&self) -> Vec<Id> {
        let mut states = match &self.cells {
            Cells::One(id) => vec![*id],
            Cells::Few(blocks) => blocks.iter().map(|(_, id)| *id).collect(),
            Cells::Packed { states, .. } => states.to_vec(),
            Cells::Wide(cells) => cells.to_vec(),
        };
        states.sort_unstable();
        states.dedup();
        states.retain(|id| !id.is_air());
        states
    }
    /// Bounds of the occupied cells, in cells of this section.
    pub fn extent(&self) -> Area {
        *self.extent.get_or_init(|| {
            let mut b = Area::EMPTY;
            for group in 0..64 {
                let mask = self.cells.mask(group);
                if mask == 0 {
                    continue;
                }
                // A group holds four rows along X.
                let (first, last) = (mask.trailing_zeros() as i32 / 16, 3 - mask.leading_zeros() as i32 / 16);
                let row = (mask | mask >> 16 | mask >> 32 | mask >> 48) as u16;
                let start = local(group * 64);
                let (west, east) = (row.trailing_zeros() as i32, 15 - row.leading_zeros() as i32);
                b.add(start + Pos::new(west, 0, first));
                b.add(start + Pos::new(east, 0, last));
            }
            b
        })
    }
    /// Another number whenever the contents may have changed. Undo brings back the
    /// earlier one, and no other contents ever have it.
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Memory that this section takes, about.
    pub(crate) fn bytes(&self) -> usize {
        let cells = match &self.cells {
            Cells::One(_) => 0,
            Cells::Few(blocks) => blocks.len() * 4,
            Cells::Packed { states, words, .. } => states.len() * 2 + words.len() * 8,
            Cells::Wide(_) => 8192,
        };
        let tiles: usize = self.tiles.values().map(|t| t.bytes() + 24).sum();
        size_of::<Self>() + cells + tiles
    }

    pub(crate) fn set(&mut self, i: usize, id: Id) {
        let old = std::mem::replace(&mut self.cells.wide()[i], id);
        let p = local(i);
        let shrinks = |b: &Area| p.cmpeq(b.lo).any() || p.cmpeq(b.hi).any();
        match (old.is_air(), id.is_air()) {
            (true, false) => {
                self.count += 1;
                self.extent.get_mut().into_iter().for_each(|b| b.add(p));
            }
            (false, true) => {
                self.count -= 1;
                if self.extent.get().is_some_and(shrinks) {
                    self.extent = OnceLock::new();
                }
            }
            _ => {}
        }
        self.version = next_version();
    }
    pub(crate) fn set_tile(&mut self, i: usize, tile: Option<Arc<Tag>>) {
        match tile {
            Some(tile) => drop(self.tiles.insert(i as u16, tile)),
            None => drop(self.tiles.remove(&(i as u16))),
        }
        self.version = next_version();
    }
    /// The same section in its smallest form, if it is not there yet.
    pub(crate) fn packed(&self) -> Option<Self> {
        let Cells::Wide(cells) = &self.cells else { return None };
        let cells = Cells::pack(cells)?;
        self.extent();
        Some(Self { cells, tiles: self.tiles.clone(), extent: self.extent.clone(), ..*self })
    }
}

/// All cells of a section, which is empty when it is missing.
pub(crate) fn cells_of(chunk: Option<&Arc<Chunk>>) -> Box<[Id; 4096]> {
    chunk.map_or_else(|| Box::new([Id::AIR; 4096]), |c| c.cells())
}

/// The sections of a world by their position. Changes made through `get_mut`, `insert`
/// and so on are safe: they only make `World::bounds` look at all sections again.
#[derive(Clone, Debug, Default)]
pub struct Chunks {
    map: Map<Arc<Chunk>>,
    bounds: OnceLock<Area>,
}
impl Deref for Chunks {
    type Target = Map<Arc<Chunk>>;
    fn deref(&self) -> &Self::Target {
        &self.map
    }
}
impl DerefMut for Chunks {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.bounds = OnceLock::new();
        &mut self.map
    }
}
impl PartialEq for Chunks {
    fn eq(&self, other: &Self) -> bool {
        let same =
            |(key, c): (&Pos, &Arc<Chunk>)| other.map.get(key).is_some_and(|d| Arc::ptr_eq(c, d) || c == d);
        self.map.len() == other.map.len() && self.map.iter().all(same)
    }
}
impl<'a> IntoIterator for &'a Chunks {
    type Item = (&'a Pos, &'a Arc<Chunk>);
    type IntoIter = std::collections::hash_map::Iter<'a, Pos, Arc<Chunk>>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}
impl FromIterator<(Pos, Arc<Chunk>)> for Chunks {
    fn from_iter<I: IntoIterator<Item = (Pos, Arc<Chunk>)>>(all: I) -> Self {
        Self { map: all.into_iter().collect(), bounds: OnceLock::new() }
    }
}
impl Chunks {
    /// Bounds of all blocks.
    pub fn bounds(&self) -> Area {
        *self.bounds.get_or_init(|| {
            self.map.iter().fold(Area::EMPTY, |mut b, (key, c)| {
                b.include(c.extent().moved(*key * 16));
                b
            })
        })
    }
    /// Put a section in or take it out, and give back what was there.
    pub(crate) fn replace(&mut self, key: Pos, new: Option<Arc<Chunk>>) -> Option<Arc<Chunk>> {
        let extent = |c: &Arc<Chunk>| c.extent().moved(key * 16);
        let grown = new.as_ref().map_or(Area::EMPTY, extent);
        let old = match new {
            Some(new) => self.map.insert(key, new),
            None => self.map.remove(&key),
        };
        if let Some(mut b) = self.bounds.take() {
            let covers = |e: Area| grown.contains(e) || (e.lo.cmpgt(b.lo).all() && e.hi.cmplt(b.hi).all());
            if old.as_ref().map(extent).is_none_or(covers) {
                b.include(grown);
                self.bounds = b.into();
            }
        }
        old
    }
    /// Change cells of one section that follow each other along X. Returns how many
    /// more blocks there are now.
    pub(crate) fn set(&mut self, first: Pos, row: &mut [Cell]) -> i64 {
        let (key, start) = (crate::section(first), crate::offset(first));
        let chunk = Arc::make_mut(self.map.entry(key).or_default());
        let before = chunk.count as i64;
        for (i, (id, tile)) in row.iter_mut().enumerate() {
            let (p, i) = (first.with_x(first.x + i as i32), start + i);
            if chunk.at(i) != *id {
                chunk.set(i, *id);
            } else if tile.is_none() {
                continue;
            }
            if tile.is_some() || !chunk.tiles.is_empty() && chunk.tiles.contains_key(&(i as u16)) {
                chunk.set_tile(i, tile.take().filter(|_| !id.is_air()));
            }
            let shrinks = |b: &Area| p.cmpeq(b.lo).any() || p.cmpeq(b.hi).any();
            if !id.is_air() {
                self.bounds.get_mut().into_iter().for_each(|b| b.add(p));
            } else if self.bounds.get().is_some_and(shrinks) {
                self.bounds = OnceLock::new();
            }
        }
        let more = chunk.count as i64 - before;
        if chunk.count == 0 {
            self.map.remove(&key);
        }
        more
    }
    /// Bring sections into their smallest form after an edit.
    pub(crate) fn pack(&mut self, keys: impl Iterator<Item = Pos>) {
        use rayon::prelude::*;
        let wide: Vec<(Pos, &Arc<Chunk>)> = keys.filter_map(|k| Some((k, self.map.get(&k)?))).collect();
        let packed = |(key, chunk): (Pos, &Arc<Chunk>)| Some((key, chunk.packed()?));
        // One section is faster than waking another thread.
        let packed: Vec<_> = if wide.len() < 8 {
            wide.into_iter().filter_map(packed).collect()
        } else {
            wide.into_par_iter().filter_map(packed).collect()
        };
        for (key, chunk) in packed {
            self.map.insert(key, Arc::new(chunk));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    /// Cells with a number of states, some of them empty.
    fn cells(states: usize, air: bool) -> [Id; 4096] {
        std::array::from_fn(|i| match i * 7919 % 4093 {
            n if air && n % 3 == 0 => Id::AIR,
            n => block(&format!("strata_check:state_{}", n / 3 % states)),
        })
    }
    #[test]
    fn every_form_holds_the_same_cells() {
        for states in [1, 2, 3, 4, 5, 15, 16, 17, 200, 255, 256, 257, 900] {
            for air in [false, true] {
                let cells = cells(states, air);
                let chunk = Chunk::from_cells(&cells);
                assert_eq!(*chunk.cells(), cells);
                assert!((0..4096).all(|i| chunk.at(i) == cells[i]));
                let blocks: Vec<_> =
                    cells.iter().copied().enumerate().filter(|(_, id)| !id.is_air()).collect();
                assert_eq!(chunk.blocks().collect::<Vec<_>>(), blocks, "{states} states");
                assert_eq!((chunk.count(), chunk.states().len()), (blocks.len(), states));
                let mut wide = chunk.clone();
                wide.cells.wide();
                assert!(wide == chunk && wide.packed().unwrap_or(wide) == chunk);
            }
        }
        for n in [1, 2, 15, 16, 17] {
            let cells =
                std::array::from_fn(|i| if i % 251 == 7 && i / 251 < n { block("dirt") } else { Id::AIR });
            let chunk = Chunk::from_cells(&cells);
            assert_eq!((chunk.count(), *chunk.cells()), (n.min(17), cells));
            assert!(chunk.blocks().all(|(i, id)| cells[i] == id && chunk.at(i) == id));
            assert_eq!((chunk.at(8), chunk.states()), (Id::AIR, vec![block("dirt")]));
            assert_eq!(
                chunk.extent(),
                chunk.blocks().fold(Area::EMPTY, |b, (i, _)| {
                    Area { lo: b.lo.min(local(i)), hi: b.hi.max(local(i)) }
                })
            );
        }
        assert_eq!(Chunk::default().blocks().count(), 0);
        assert!(size_of_val(&Chunk::from_cells(&[block("stone"); 4096])) < 150);
        assert!(Chunk::from_cells(&cells(1, true)).bytes() < 700);
    }
    #[test]
    fn extents_follow_changes() {
        let stone = block("stone");
        let mut chunk = Chunk::default();
        assert!(!chunk.extent().valid());
        let mut random = 5usize;
        for step in 0..600 {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let i = (random >> 16) % 4096;
            let before = chunk.version();
            chunk.set(i, if step % 5 < 2 && step > 60 { stone } else { Id::AIR });
            let fold = |mut b: Area, (i, _)| {
                b.add(local(i));
                b
            };
            assert_eq!(chunk.extent(), chunk.blocks().fold(Area::EMPTY, fold));
            assert_eq!(chunk.packed().unwrap().extent(), chunk.extent());
            assert!(chunk.version() > before);
        }
    }
}
