//! Which empty cells a delivery clears. A block always wins. A covered empty cell
//! means "clear this". Everything else on the site is left alone.

use crate::block::Transform;
use crate::pattern::transformed_position;
use crate::{Area, Map, Pos, Result, World, fail, offset, reading_order, section};
use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::{Arc, PoisonError, RwLock};

/// One bit per cell in X, Z, Y order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Bits {
    len: usize,
    words: Vec<u64>,
}
impl Bits {
    pub fn new(len: usize) -> Self {
        Self { len, words: vec![0; len.div_ceil(64)] }
    }
    pub fn full(len: usize) -> Self {
        Self::from_words(len, vec![!0; len.div_ceil(64)])
    }
    /// Bits packed from the lowest up. Those past the end are dropped.
    pub fn from_words(len: usize, mut words: Vec<u64>) -> Self {
        words.resize(len.div_ceil(64), 0);
        if let (Some(last), true) = (words.last_mut(), !len.is_multiple_of(64)) {
            *last &= (1 << (len % 64)) - 1;
        }
        Self { len, words }
    }
    pub fn words(&self) -> &[u64] {
        &self.words
    }
    /// The form masks have in files: bit `i` is bit `i % 8` of byte `i / 8`.
    pub fn from_bytes(len: usize, bytes: &[u8]) -> Self {
        let word = |b: &[u8]| b.iter().rev().fold(0, |w, b| w << 8 | u64::from(*b));
        Self::from_words(len, bytes.chunks(8).map(word).collect())
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        self.words.iter().flat_map(|w| w.to_le_bytes()).take(self.len.div_ceil(8)).collect()
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn get(&self, i: usize) -> bool {
        i < self.len && self.words[i / 64] >> (i % 64) & 1 == 1
    }
    pub fn set(&mut self, i: usize, on: bool) {
        assert!(i < self.len, "bit {i} of {}", self.len);
        let bit = 1 << (i % 64);
        if on { self.words[i / 64] |= bit } else { self.words[i / 64] &= !bit }
    }
    pub fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub name: String,
    pub area: Area,
    /// None covers the whole box. Irregular Axiom sections use one bit per cell.
    pub mask: Option<Arc<Bits>>,
}
impl Region {
    pub fn covers(&self, p: Pos) -> bool {
        self.area.has(p) && self.mask.as_ref().is_none_or(|m| m.get(self.area.index(p)))
    }
}

/// Regions in their order. Digging by hand leaves thousands of them, so what they cover is
/// kept for every section that somebody asked about.
#[derive(Debug, Default)]
pub struct Regions {
    list: Vec<Region>,
    known: RwLock<Map<Option<Arc<Bits>>>>,
}
impl Regions {
    /// Looking through this many is as fast as a look at what is known.
    const FEW: usize = 16;

    pub fn clears(&self, p: Pos) -> bool {
        if self.list.len() <= Self::FEW {
            return self.list.iter().any(|r| r.covers(p));
        }
        let key = section(p);
        let has = |bits: &Option<Arc<Bits>>| bits.as_ref().is_some_and(|b| b.get(offset(p)));
        if let Some(bits) = self.known.read().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return has(bits);
        }
        let all = Area::of_section(key);
        let mut found = None;
        for r in self.list.iter().filter(|r| r.area.intersects(all)) {
            let bits = found.get_or_insert_with(|| Bits::new(4096));
            let cells = r.area.intersection(all).cells().filter(|p| r.covers(*p));
            cells.for_each(|p| bits.set(offset(p), true));
        }
        let found = found.map(Arc::new);
        let is = has(&found);
        self.known.write().unwrap_or_else(PoisonError::into_inner).insert(key, found);
        is
    }
    /// Memory of this list, about. The masks are shared with others.
    pub(crate) fn bytes(&self) -> usize {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner).capacity();
        self.list.capacity() * size_of::<Region>() + known * size_of::<(Pos, Option<Arc<Bits>>)>()
    }
    fn known(&mut self) -> &mut Map<Option<Arc<Bits>>> {
        self.known.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
    fn add(&mut self, region: Region) {
        let area = region.area.sections();
        let known = self.known();
        if area.volume() < known.len() as f64 {
            area.cells().for_each(|key| drop(known.remove(&key)));
        } else {
            known.retain(|key, _| !area.has(*key));
        }
        self.list.push(region);
    }
    fn change(&mut self) -> &mut Vec<Region> {
        self.known().clear();
        &mut self.list
    }
}
impl Clone for Regions {
    fn clone(&self) -> Self {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner).clone();
        Self { list: self.list.clone(), known: RwLock::new(known) }
    }
}
impl PartialEq for Regions {
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}
impl Eq for Regions {}
impl Deref for Regions {
    type Target = [Region];
    fn deref(&self) -> &[Region] {
        &self.list
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Intent {
    pub regions: Arc<Regions>,
}
impl From<Vec<Region>> for Intent {
    fn from(list: Vec<Region>) -> Self {
        Self { regions: Arc::new(Regions { list, known: RwLock::default() }) }
    }
}

fn add_slice(dest: &mut Vec<Region>, src: &Region, slice: Area) {
    if slice == src.area {
        dest.push(src.clone());
        return;
    }
    let mask = src.mask.is_some().then(|| {
        let mut bits = Bits::new(slice.volume() as usize);
        for (i, p) in slice.cells().enumerate() {
            bits.set(i, src.covers(p));
        }
        bits
    });
    if mask.as_ref().is_some_and(|m| m.count() == 0) {
        return;
    }
    dest.push(Region { name: src.name.clone(), area: slice, mask: mask.map(Arc::new) });
}

/// Keep what a region covers outside of a box, and give back the box that is left inside.
fn cut(dest: &mut Vec<Region>, r: &Region, area: Area) -> Option<Area> {
    let mut b = r.area;
    if !area.intersects(b) {
        dest.push(r.clone());
        return None;
    }
    // Peel off up to six boxes around the cut, so a single cut in a wide
    // clear area never needs a mask or a scan of all its cells.
    for a in 0..3 {
        if b.lo[a] < area.lo[a] {
            let mut piece = b;
            piece.hi[a] = area.lo[a] - 1;
            add_slice(dest, r, piece);
            b.lo[a] = area.lo[a];
        }
        if b.hi[a] > area.hi[a] {
            let mut piece = b;
            piece.lo[a] = area.hi[a] + 1;
            add_slice(dest, r, piece);
            b.hi[a] = area.hi[a];
        }
    }
    Some(b)
}

impl Intent {
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }
    pub fn bounds(&self) -> Area {
        self.regions.iter().fold(Area::EMPTY, |mut b, r| {
            b.include(r.area);
            b
        })
    }
    pub fn clears(&self, p: Pos) -> bool {
        self.regions.clears(p)
    }
    /// Clear what a region covers as well. Without a second owner of the list, it does not
    /// have to be copied.
    pub fn add(&mut self, region: Region) {
        Arc::make_mut(&mut self.regions).add(region);
    }
    /// Mark a box as cleared or as left alone.
    pub fn mark(&mut self, area: Area, clear: bool, name: &str) -> Result {
        if !area.valid() {
            return Ok(());
        }
        if !area.legal() {
            fail!("Placement region exceeds the project limits.");
        }
        if clear && area.volume() > 600_000_000.0 {
            fail!("Mark a smaller region (up to 600 million cells).");
        }
        if !clear && self.is_empty() {
            return Ok(());
        }
        let mut next = Vec::with_capacity(self.regions.len() + 1);
        for r in self.regions.iter() {
            cut(&mut next, r, area);
        }
        if clear {
            next.push(Region { name: name.to_owned(), area, mask: None });
        }
        *self = next.into();
        Ok(())
    }
    /// Mark many single cells in one step, without a region for each of them.
    pub fn mark_cells(&mut self, cells: &[Pos], clear: bool) -> Result {
        let mut area = Area::EMPTY;
        cells.iter().for_each(|p| area.add(*p));
        if cells.is_empty() || (!clear && self.is_empty()) {
            return Ok(());
        }
        if !area.legal() {
            fail!("Placement region exceeds the project limits.");
        }
        if area.volume() > 32_000_000.0 {
            let mut sections: BTreeMap<_, Vec<Pos>> = BTreeMap::new();
            cells.iter().for_each(|p| sections.entry(reading_order(section(*p))).or_default().push(*p));
            return sections.values().try_for_each(|cells| self.mark_cells(cells, clear));
        }
        let mut bits = Bits::new(area.volume() as usize);
        cells.iter().for_each(|p| bits.set(area.index(*p), true));
        let region = |name: &str, area, bits: Bits| {
            let mask = (bits.count() < bits.len()).then(|| Arc::new(bits));
            Region { name: name.to_owned(), area, mask }
        };
        if clear {
            self.add(region("", area, bits));
            return Ok(());
        }
        let mut next = Vec::with_capacity(self.regions.len() + 1);
        for r in self.regions.iter() {
            let Some(inside) = cut(&mut next, r, area) else { continue };
            let mut left = Bits::new(inside.volume() as usize);
            for (i, p) in inside.cells().enumerate() {
                left.set(i, r.covers(p) && !bits.get(area.index(p)));
            }
            if left.count() > 0 {
                next.push(region(&r.name, inside, left));
            }
        }
        *self = next.into();
        Ok(())
    }
    /// The part inside `area`, moved by `by`.
    pub fn clipped(&self, area: Area, by: Pos) -> Self {
        let mut regions = Vec::new();
        for r in self.regions.iter().filter(|r| area.intersects(r.area)) {
            add_slice(&mut regions, r, area.intersection(r.area));
        }
        let mut result = Self::from(regions);
        result.translate(by);
        result
    }
    pub fn translate(&mut self, by: Pos) {
        if by != Pos::ZERO && !self.is_empty() {
            Arc::make_mut(&mut self.regions).change().iter_mut().for_each(|r| r.area = r.area.moved(by));
        }
    }
    /// Turn or mirror inside a pattern of the given size.
    pub fn transform(&mut self, size: Pos, t: Transform) {
        if self.is_empty() {
            return;
        }
        let turn = |p| transformed_position(p, size, t);
        for r in Arc::make_mut(&mut self.regions).change() {
            let b = Area::new(turn(r.area.lo), turn(r.area.hi));
            if let Some(old) = &r.mask {
                let mut mask = Bits::new(old.len());
                for (i, p) in r.area.cells().enumerate() {
                    mask.set(b.index(turn(p)), old.get(i));
                }
                r.mask = Some(Arc::new(mask));
            }
            r.area = b;
        }
    }
    pub fn append(&mut self, other: &Self) -> Result {
        if other.regions.iter().any(|r| !r.area.legal()) {
            fail!("Placement region exceeds the project limits.");
        }
        if !other.is_empty() {
            Arc::make_mut(&mut self.regions).change().extend(other.regions.iter().cloned());
        }
        Ok(())
    }
}

/// Cleared cells by section, 4,096 bits each.
pub fn coverage_sections(intent: &Intent, area: Area) -> Result<Map<Bits>> {
    let mut sections: Map<Bits> = Map::default();
    for r in intent.regions.iter().filter(|r| r.area.intersects(area)) {
        let b = area.intersection(r.area);
        if b.sections().volume() > 150_001.0 {
            fail!("Placement spans too many sections. Export a smaller selection.");
        }
        for key in b.sections().cells() {
            if sections.len() >= 150_001 && !sections.contains_key(&key) {
                fail!("Placement spans too many sections. Export a smaller selection.");
            }
            let part = b.intersection(Area::of_section(key));
            let bits = sections.entry(key).or_insert_with(|| Bits::new(4096));
            if part.volume() == 4096.0 && r.mask.is_none() {
                *bits = Bits::full(4096);
            } else {
                part.cells().filter(|p| r.covers(*p)).for_each(|p| bits.set(offset(p), true));
            }
        }
    }
    Ok(sections)
}

fn count_union(w: &World, mut pending: Intent) -> Result<i64> {
    // Count large clear boxes arithmetically and cut them out of the others. That
    // avoids both counting twice and a mask of an entire site.
    let mut total = 0;
    while let Some(r) = pending.regions.last().cloned() {
        if pending.regions.len() > 1 && (r.mask.is_some() || pending.regions.len() > 64) {
            break;
        }
        total += r.mask.as_ref().map_or_else(|| r.area.volume() as i64, |m| m.count() as i64);
        w.visit(r.area, |p, _| total -= i64::from(r.covers(p)));
        Arc::make_mut(&mut pending.regions).change().pop();
        pending.mark(r.area, false, "")?;
    }
    if pending.is_empty() {
        return Ok(total);
    }
    // Bound the memory even for sparse masks spread across distant sites.
    let b = pending.bounds();
    let cost: f64 = pending.regions.iter().map(|r| r.area.sections().volume()).sum();
    if cost > 8192.0 && b.sections().volume() > 8192.0 {
        let size = b.size();
        let mut axis = if size.x > size.z { 0 } else { 2 };
        if size.y > size[axis] {
            axis = 1;
        }
        let (mut left, mut right) = (b, b);
        left.hi[axis] = b.lo[axis] + size[axis] / 2 - 1;
        right.lo[axis] = left.hi[axis] + 1;
        let left = count_union(w, pending.clipped(left, Pos::ZERO))?;
        return Ok(total + left + count_union(w, pending.clipped(right, Pos::ZERO))?);
    }
    for (key, bits) in coverage_sections(&pending, b)? {
        total += bits.count() as i64;
        if let Some(c) = w.chunks.get(&key) {
            total -= c.blocks().filter(|(i, _)| bits.get(*i)).count() as i64;
        }
    }
    Ok(total)
}
/// Cells in `area` that the delivery will clear.
pub fn clear_count(w: &World, area: Area) -> Result<i64> {
    if w.intent.is_empty() || !area.valid() {
        Ok(0)
    } else {
        count_union(w, w.intent.clipped(area, Pos::ZERO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    fn area(a: [i32; 3], b: [i32; 3]) -> Area {
        Area::new(a.into(), b.into())
    }

    #[test]
    fn many_regions_are_looked_up_like_a_few() {
        let mut intent = Intent::default();
        let mut random = 5u32;
        let mut next = |n: u32| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 16) as i32 % n as i32
        };
        let slow = |i: &Intent, p| i.regions.iter().any(|r| r.covers(p));
        for i in 0..90 {
            let lo = Pos::new(next(50) - 25, next(40) - 20, next(50) - 25);
            let cells = Area::sized(lo, Pos::new(next(20), next(4), next(9)) + 1);
            let mut bits = Bits::new(cells.volume() as usize);
            (0..bits.len()).for_each(|i| bits.set(i, next(3) == 0));
            let before = intent.clone();
            intent.add(Region {
                name: String::new(),
                area: cells,
                mask: (i % 3 > 0).then(|| Arc::new(bits)),
            });
            for p in (0..200).map(|_| Pos::new(next(60) - 30, next(50) - 25, next(60) - 30)) {
                assert_eq!((intent.clears(p), before.clears(p)), (slow(&intent, p), slow(&before, p)), "{p}");
            }
        }
        let same = |i: &Intent| i.bounds().grown(3).cells().all(|p| i.clears(p) == slow(i, p));
        assert!(same(&intent) && intent.regions.known.read().unwrap().len() > 20);
        let mut moved = intent.clone();
        moved.translate(Pos::new(5, 1, -3));
        assert!(moved.clears(intent.regions[0].area.lo + Pos::new(5, 1, -3)) && same(&moved));
        moved.mark(area([-9, -9, -9], [9, 9, 9]), false, "").unwrap();
        assert!(!moved.clears(Pos::ZERO) && same(&moved));
        moved.append(&intent).unwrap();
        assert!(same(&moved));
    }
    #[test]
    fn cut_and_count() {
        let mut w = World::default();
        w.put(Pos::new(1, 1, 1), block("stone")).unwrap();
        w.intent.mark(area([0, 0, 0], [9, 9, 9]), true, "Site").unwrap();
        w.intent.mark(area([5, 5, 5], [14, 14, 14]), true, "").unwrap();
        // The later mark replaces the overlap, so nothing is counted twice.
        assert_eq!(clear_count(&w, w.intent.bounds()).unwrap(), 1000 + 1000 - 125 - 1);
        w.intent.mark(area([2, 2, 2], [3, 3, 3]), false, "").unwrap();
        assert!(!w.intent.clears(Pos::splat(2)) && w.intent.clears(Pos::splat(4)));
        assert_eq!(clear_count(&w, w.intent.bounds()).unwrap(), 1874 - 8);
        assert_eq!(clear_count(&w, area([2, 2, 2], [4, 4, 4])).unwrap(), 27 - 8);
    }
    #[test]
    fn a_cut_in_400_million_cells_stays_compact() {
        let mut w = World::default();
        let all = area([0, 0, 0], [9999, 3, 9999]);
        w.edit("Clear", |w| w.intent.mark(all, true, "")).unwrap();
        w.edit("Cut", |w| w.intent.mark(area([1, 1, 1], [9998, 2, 9998]), false, "")).unwrap();
        assert!(w.intent.regions.len() == 6 && w.intent.regions.iter().all(|r| r.mask.is_none()));
        assert!(!w.intent.clears(Pos::new(2, 1, 3)) && w.intent.clears(Pos::new(2, 0, 3)));
        let left = 400_000_000 - 9998 * 2 * 9998;
        assert_eq!(clear_count(&w, all).unwrap(), left);
        w.undo();
        assert_eq!(clear_count(&w, all).unwrap(), 400_000_000);
        w.redo();
        assert_eq!(clear_count(&w, all).unwrap(), left);
        w.begin("Cancel");
        w.intent.mark(area([2, 1, 3], [2, 1, 3]), true, "").unwrap();
        w.cancel();
        assert!(!w.intent.clears(Pos::new(2, 1, 3)));
    }
    #[test]
    fn many_single_cells() {
        let mut start = Intent::default();
        start.mark(area([0, 0, 0], [40, 9, 40]), true, "Site").unwrap();
        start.mark(area([3, 3, 3], [30, 5, 30]), false, "").unwrap();
        let near = area([-2, 0, 5], [35, 6, 38]);
        for (clear, far) in
            [(true, None), (false, None), (true, Some(Pos::splat(900))), (false, Some(Pos::ONE))]
        {
            let mixed = |p: &Pos| (p.x * 5 + p.y * 3 + p.z * 7).rem_euclid(4) == 0;
            let cells: Vec<Pos> = near.cells().filter(mixed).chain(far).collect();
            let (mut one, mut all) = (start.clone(), start.clone());
            cells.iter().for_each(|p| one.mark(Area::at(*p), clear, "").unwrap());
            all.mark_cells(&cells, clear).unwrap();
            assert!(all.regions.len() < 200, "{}", all.regions.len());
            let everywhere = near.grown(20).cells().chain(far);
            everywhere.for_each(|p| assert_eq!(all.clears(p), one.clears(p), "{p}"));
        }
        assert!(start.mark_cells(&[Pos::splat(i32::MAX)], true).is_err());
    }
    #[test]
    fn bits_as_bytes() {
        let mut bits = Bits::new(77);
        [0, 9, 63, 64, 76].into_iter().for_each(|i| bits.set(i, true));
        let bytes = bits.to_bytes();
        assert_eq!((bytes.len(), bytes[0], bytes[1], bytes[9]), (10, 1, 2, 1 << 4));
        assert_eq!(Bits::from_bytes(77, &bytes), bits);
        assert_eq!(Bits::from_bytes(3, &[255]), Bits::full(3));
    }
    #[test]
    fn masks_survive_turns() {
        let mut bits = Bits::new(6);
        bits.set(0, true);
        bits.set(5, true);
        let region =
            Region { name: "L".into(), area: area([0, 0, 0], [2, 0, 1]), mask: Some(Arc::new(bits)) };
        let original = Intent::from(vec![region]);
        let mut turned = original.clone();
        turned.transform(Pos::new(3, 1, 2), Transform::Rotate);
        assert!(turned.clears(Pos::new(1, 0, 0)) && turned.clears(Pos::new(0, 0, 2)));
        for size in [Pos::new(2, 1, 3), Pos::new(3, 1, 2), Pos::new(2, 1, 3)] {
            turned.transform(size, Transform::Rotate);
        }
        assert_eq!(turned, original);
    }
}
