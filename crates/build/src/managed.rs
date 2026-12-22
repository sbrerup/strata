//! Cells that a saved generator owns. A revision takes the old version back
//! first and leaves everything that was changed by hand since.

use std::collections::BTreeMap;
use std::sync::Arc;
use strata_core::intent::{Bits, Region};
use strata_core::{
    Area, Id, Intent, Map, Pos, Result, Survey, Tag, World, fail, legal, nbt::List, reading_order, section,
    try_block,
};

const MAX_CELLS: usize = 500_000;
/// Bytes of one cell on disk.
const RECORD: usize = 17;

/// A block, or air with or without the instruction to clear the site there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    pub block: Id,
    pub clear: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditCell {
    pub before: Cell,
    pub after: Cell,
}
impl EditCell {
    /// What to put back. A site surveyed after the design was built already shows
    /// the generated block, so moving it away needs an explicit removal.
    pub fn baseline(&self, survey: Id) -> Cell {
        let surveyed = self.before.block.is_air()
            && !survey.is_air()
            && !self.after.block.is_air()
            && survey.resolved() == self.after.block.resolved();
        Cell { clear: self.before.clear || surveyed, ..self.before }
    }
}
pub type Writes = Map<Cell>;
pub type Owned = Map<EditCell>;

pub(crate) fn keep_first(first: &mut Option<Pos>, p: Pos) {
    if first.is_none_or(|q| reading_order(p) < reading_order(q)) {
        *first = Some(p);
    }
}

/// Save the cells, after a path's cross-section if it has one, as `Palette` and `Cells`.
pub fn store(record: &mut Tag, owned: &Owned, profile: &[Id]) -> Result {
    if owned.len() > MAX_CELLS {
        fail!("Limit this revision to 500,000 managed cells.");
    }
    let mut palette = Vec::new();
    let mut codes = vec![None; 1 << 16];
    let mut code = |id: Id| {
        codes[id.0 as usize]
            .get_or_insert_with(|| {
                palette.push(Tag::from(id.name()));
                (palette.len() - 1) as u16
            })
            .to_be_bytes()
    };
    let mut data = Vec::with_capacity(profile.len() * 2 + owned.len() * RECORD);
    profile.iter().for_each(|id| data.extend(code(*id)));
    let mut cells: Vec<_> = owned.iter().collect();
    cells.sort_unstable_by_key(|(p, _)| reading_order(**p));
    for (p, c) in cells {
        p.to_array().iter().for_each(|n| data.extend(n.to_be_bytes()));
        data.extend(code(c.before.block));
        data.extend(code(c.after.block));
        data.push(u8::from(c.before.clear) | u8::from(c.after.clear) << 1);
    }
    record.set("Palette", List { element: Tag::TEXT, items: palette });
    record.set("Cells", Tag::Bytes(data));
    Ok(())
}
/// Read a cross-section of `profile` cells and the managed cells.
pub fn restore(record: &Tag, profile: usize) -> Result<(Vec<Id>, Owned)> {
    const BAD: &str = "Invalid generated cell record.";
    let names = record.list_of("Palette");
    let data = match record.get("Cells") {
        Some(Tag::Bytes(b)) => b.as_slice(),
        _ => &[],
    };
    let Some((head, cells)) = data.split_at_checked(profile * 2) else { fail!("{BAD}") };
    if profile > 4096
        || names.len() > 1 << 16
        || cells.len() % RECORD != 0
        || cells.len() / RECORD > MAX_CELLS
    {
        fail!("{BAD}");
    }
    let mut palette = Vec::with_capacity(names.len());
    for name in names {
        match name.as_str() {
            Some(name) if !name.is_empty() => palette.push(try_block(name)?),
            _ => fail!("{BAD}"),
        }
    }
    let block = |b: &[u8]| palette.get(usize::from(b[0]) << 8 | usize::from(b[1])).copied();
    let Some(profile) = head.as_chunks::<2>().0.iter().map(|b| block(b)).collect() else { fail!("{BAD}") };
    let mut owned = Owned::with_capacity_and_hasher(cells.len() / RECORD, Default::default());
    for c in cells.as_chunks::<RECORD>().0 {
        let axis = |i: usize| i32::from_be_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
        let (p, flags) = (Pos::new(axis(0), axis(4), axis(8)), c[16]);
        match (block(&c[12..]), block(&c[14..])) {
            (Some(before), Some(after)) if legal(p) && flags < 4 => {
                let before = Cell { block: before, clear: flags & 1 != 0 };
                owned.insert(p, EditCell { before, after: Cell { block: after, clear: flags & 2 != 0 } });
            }
            _ => fail!("{BAD}"),
        }
    }
    Ok((profile, owned))
}

/// What stands at each cell before an edit, for planners that read it many times.
pub(crate) struct Scene<'a> {
    pub world: &'a World,
    pub survey: Option<&'a Survey>,
}
impl<'a> Scene<'a> {
    pub fn new(world: &'a World, survey: Option<&'a Survey>) -> Self {
        Self { world, survey }
    }
    /// The surveyed block under the project.
    pub fn site(&self, p: Pos) -> Id {
        self.survey.map_or(Id::AIR, |s| s.terrain.get(p))
    }
    pub fn clears(&self, p: Pos) -> bool {
        self.world.intent.clears(p)
    }
    pub fn current(&self, p: Pos) -> Cell {
        Cell { block: self.world.get(p), clear: self.clears(p) }
    }
    /// The block that a cell of the project leaves visible.
    pub fn effective(&self, p: Pos, c: Cell) -> Id {
        if self.survey.is_none() || !c.block.is_air() || c.clear { c.block } else { self.site(p) }
    }
    pub fn read(&self, p: Pos) -> Id {
        let id = self.world.get(p);
        if self.survey.is_none() || !id.is_air() || self.clears(p) { id } else { self.site(p) }
    }
    /// Protected by the survey, or holding data such as chest contents.
    pub fn blocked(&self, p: Pos) -> bool {
        self.world.tile(p).is_some()
            || self.survey.is_some_and(|s| s.protects(p) || s.terrain.tile(p).is_some())
    }
    /// The cell after putting a block over `before`. Air over the site is a removal.
    pub fn placed(&self, p: Pos, before: Cell, id: Id) -> Cell {
        let clear =
            if id.is_air() { before.clear || !self.site(p).is_air() } else { before.clear && self.clears(p) };
        Cell { block: id, clear }
    }
}

/// Put every cell in the project and change what the delivery clears to match.
pub fn write(w: &mut World, writes: &Writes) -> Result {
    let before = w.intent.clone();
    let mut cut: BTreeMap<(i32, i32, i32), Area> = BTreeMap::new();
    let mut back = Vec::new();
    for (p, cell) in writes {
        w.put(*p, cell.block)?;
        if cell.clear == before.clears(*p) {
            continue;
        }
        if cell.clear {
            cut.entry(reading_order(section(*p))).or_default().add(*p);
        } else {
            back.push(*p);
        }
    }
    if !back.is_empty() {
        give_back(&mut w.intent, back)?;
    }
    // One region for each section. A region per block would make wide cuts slow
    // to look through and enlarge what is exported.
    let mut regions = Vec::with_capacity(cut.len());
    for area in cut.into_values() {
        let mut mask = Bits::new(area.volume() as usize);
        for (i, p) in area.cells().enumerate() {
            mask.set(i, writes.get(&p).is_some_and(|c| c.clear) && !before.clears(p));
        }
        regions.push(Region { name: "Grade".into(), area, mask: Some(Arc::new(mask)) });
    }
    regions.into_iter().for_each(|r| w.intent.add(r));
    Ok(())
}
/// Stop clearing these cells.
fn give_back(intent: &mut Intent, mut cells: Vec<Pos>) -> Result {
    const SMALL: f64 = 4096.0;
    cells.sort_unstable_by_key(|p| reading_order(*p));
    let mut regions = intent.regions.to_vec();
    // The regions that touch the section of the last cell.
    let mut near = (None, Vec::new());
    // Cut wide regions around the cells of one section at a time. Cutting out
    // single cells would leave thousands of thin boxes.
    let mut holes: BTreeMap<(usize, (i32, i32, i32)), (Area, Vec<Pos>)> = BTreeMap::new();
    for p in cells {
        let key = section(p);
        if near.0 != Some(key) {
            let area = Area::of_section(key);
            near = (Some(key), (0..regions.len()).filter(|i| regions[*i].area.intersects(area)).collect());
        }
        for i in near.1.iter().copied() {
            let r = &mut regions[i];
            if !r.covers(p) {
                continue;
            }
            if r.area.volume() > SMALL {
                let (area, cells) = holes.entry((i, reading_order(key))).or_default();
                area.add(p);
                cells.push(p);
            } else {
                let (at, len) = (r.area.index(p), r.area.volume() as usize);
                let mask = r.mask.get_or_insert_with(|| Arc::new(Bits::full(len)));
                Arc::make_mut(mask).set(at, false);
            }
        }
    }
    let mut split: BTreeMap<usize, Intent> = BTreeMap::new();
    for ((i, _), (area, cells)) in holes {
        let region = &regions[i];
        let mut mask = Bits::new(area.volume() as usize);
        area.cells().enumerate().for_each(|(at, p)| mask.set(at, region.covers(p)));
        cells.iter().for_each(|p| mask.set(area.index(*p), false));
        let pieces = split.entry(i).or_insert_with(|| Intent::from(vec![region.clone()]));
        pieces.mark(area, false, "")?;
        if mask.count() > 0 {
            let rest = Region { name: region.name.clone(), area, mask: Some(Arc::new(mask)) };
            pieces.add(rest);
        }
    }
    let mut kept = Vec::with_capacity(regions.len());
    for (i, r) in regions.into_iter().enumerate() {
        if let Some(pieces) = split.remove(&i) {
            kept.extend(pieces.regions.iter().cloned());
        } else if r.mask.as_ref().is_none_or(|m| m.count() > 0) {
            kept.push(r);
        }
    }
    *intent = kept.into();
    Ok(())
}
