//! The boxes of a Litematica file. Litematica empties every cell of a region that
//! holds no block, so a region may only span cells that the builder filled or
//! marked as clear.

use crate::intent::{Region, coverage_sections};
use crate::{Area, Intent, Map, Pos, Result, World, fail, local, offset};
use rayon::prelude::*;

const TOO_MANY: &str = "Too many separate regions to export without clearing gaps. \
                        Use an Axiom .bp blueprint or select a smaller area.";

/// Merge boxes that touch along an axis and agree on the other two.
fn join(runs: &mut Vec<Area>, axis: usize) {
    let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
    let sides = |r: &Area| (r.lo[a], r.hi[a], r.lo[b], r.hi[b]);
    runs.par_sort_unstable_by_key(|r| (sides(r), r.lo[axis]));
    runs.dedup_by(|next, kept| {
        let joins = sides(kept) == sides(next) && kept.hi[axis] + 1 == next.lo[axis];
        if joins {
            kept.hi[axis] = next.hi[axis];
        }
        joins
    });
}

/// Disjoint regions that address exactly the blocks and cleared cells of an area.
pub fn export_regions(w: &World, area: Area) -> Result<Vec<Region>> {
    if w.intent.is_empty() && w.count > 0 && area.volume() == w.count as f64 && area == w.bounds() {
        return Ok(vec![Region { name: String::new(), area, mask: None }]);
    }
    // Two pasted regions can overlap. Each cell goes to at most one region, even if
    // the second paste cleared an earlier block. Named footprints stay as they are
    // where they do not overlap, and the rest is packed into boxes.
    let mut regions: Vec<Region> = Vec::new();
    let mut sparse = Vec::new();
    let mut owners: Map<Vec<usize>> = Map::default();
    for r in w.intent.clipped(area, Pos::ZERO).regions.iter() {
        if r.name.is_empty() && r.mask.is_some() {
            sparse.push(r.clone());
            continue;
        }
        let keys = r.area.sections();
        if keys.volume() > 150_001.0 {
            fail!("Placement spans too many sections. Export a smaller selection.");
        }
        let taken = |i: &usize| regions[*i].area.intersects(r.area);
        if keys.cells().any(|key| owners.get(&key).is_some_and(|there| there.iter().any(taken))) {
            sparse.push(r.clone());
            continue;
        }
        keys.cells().for_each(|key| owners.entry(key).or_default().push(regions.len()));
        regions.push(r.clone());
    }
    let mut remaining = coverage_sections(&Intent::from(sparse), area)?;
    for (key, chunk) in &w.chunks {
        let section = Area::of_section(*key);
        if !area.intersects(section) {
            continue;
        }
        let bits = remaining.entry(*key).or_insert_with(|| crate::intent::Bits::new(4096));
        let whole = area.contains(section);
        let inside = |i: &usize| whole || area.has(section.lo + local(*i));
        chunk.blocks().map(|(i, _)| i).filter(inside).for_each(|i| bits.set(i, true));
    }
    // Take away what the named footprints write themselves.
    for (key, bits) in &mut remaining {
        let section = Area::of_section(*key);
        for r in owners.get(key).into_iter().flatten().map(|i| &regions[*i]) {
            for p in r.area.intersection(section).cells() {
                if r.covers(p) || !w.get(p).is_air() {
                    bits.set(offset(p), false);
                }
            }
        }
    }

    let mut runs = Vec::new();
    for (key, bits) in &remaining {
        if bits.count() == 4096 {
            runs.push(Area::of_section(*key));
            continue;
        }
        for row in 0..256 {
            let mut left = bits.words()[row / 4] >> (row % 4 * 16) & 0xffff;
            while left != 0 {
                let start = left.trailing_zeros();
                let length = (!(left >> start)).trailing_zeros();
                left &= !(((1 << length) - 1) << start);
                let first = *key * 16 + local(row * 16 + start as usize);
                runs.push(Area { lo: first, hi: first + Pos::new(length as i32 - 1, 0, 0) });
            }
        }
        if runs.len() > 2_000_000 {
            fail!("{TOO_MANY}");
        }
    }
    [0, 2, 1].into_iter().for_each(|axis| join(&mut runs, axis));
    if runs.len() + regions.len() > 65536 {
        fail!("{TOO_MANY}");
    }
    regions.extend(runs.into_iter().map(|area| Region { name: String::new(), area, mask: None }));
    Ok(regions)
}
