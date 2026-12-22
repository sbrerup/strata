//! Work on many cells with all cores. A few are quicker on the calling thread, which then
//! never waits for cores that are busy drawing.

use crate::Pos;
use rayon::prelude::*;

pub(crate) fn spread<T: Sync, R: Send>(items: &[T], few: usize, work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() <= few { items.iter().map(work).collect() } else { items.par_iter().map(&work).collect() }
}
pub(crate) fn sort_cells<K: Ord>(cells: &mut [Pos], key: impl Fn(&Pos) -> K + Sync) {
    if cells.len() < 50_000 { cells.sort_unstable_by_key(key) } else { cells.par_sort_unstable_by_key(key) }
}
/// Put the cells of whole sections in reading order. The sections and the cells of each
/// are in that order already, so this goes row by row and sorts nothing.
pub(crate) fn weave(mut sections: Vec<Vec<Pos>>) -> Vec<Pos> {
    let mut out = Vec::with_capacity(sections.iter().map(Vec::len).sum());
    sections.retain(|cells| !cells.is_empty());
    for floor in sections.chunk_by(|a, b| a[0].y >> 4 == b[0].y >> 4) {
        let mut left: Vec<_> = floor.iter().map(|cells| cells.iter().copied().peekable()).collect();
        for y in 0..16 {
            let mut rest = &mut left[..];
            for row in floor.chunk_by(|a, b| a[0].z >> 4 == b[0].z >> 4) {
                let line;
                (line, rest) = rest.split_at_mut(row.len());
                for z in 0..16 {
                    let here = |p: &Pos| p.y & 15 == y && p.z & 15 == z;
                    line.iter_mut().for_each(|cells| out.extend(std::iter::from_fn(|| cells.next_if(here))));
                }
            }
        }
    }
    out
}

#[test]
fn woven_cells_are_in_reading_order() {
    use crate::{Area, local, reading_order};
    let keys = Area::new(Pos::new(-2, -1, -2), Pos::new(1, 1, 1)).cells();
    let some = |key: Pos| (0..4096).step_by(7 + (key.x & 3) as usize).map(|i| key * 16 + local(i)).collect();
    let sections: Vec<Vec<Pos>> = keys.map(|k| if k.x == k.z { Vec::new() } else { some(k) }).collect();
    let mut sorted = sections.concat();
    sorted.sort_by_key(|p| reading_order(*p));
    assert_eq!(weave(sections), sorted);
}
