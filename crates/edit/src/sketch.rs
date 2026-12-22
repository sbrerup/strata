//! Previews of large brushes and shapes. They are worked out on a grid instead of cell
//! by cell, because they change with every cell that the pointer crosses.

use crate::mirror::Mirror;
use crate::show::GhostCell;
use crate::stamp::Ink;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use strata_core::block::replace_state;
use strata_core::connect::supports_face;
use strata_core::survey::Survey;
use strata_core::world::Chunk;
use strata_core::{Area, DIRS, Id, Pos, World, offset, reading_order};

/// Cells next to each other along X: the first, and how many.
pub(crate) type Run = (Pos, i32);

pub(crate) fn runs(cells: impl Iterator<Item = Pos>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for p in cells {
        match runs.last_mut() {
            Some((first, n)) if *first + Pos::X * *n == p => *n += 1,
            _ => runs.push((p, 1)),
        }
    }
    runs
}
/// Whether a block fills its cell, so that nothing shows between two of them.
pub(crate) fn fills(id: Id) -> bool {
    const FULL: u8 = 2;
    static KNOWN: [AtomicU8; 65536] = [const { AtomicU8::new(0) }; 65536];
    let known = &KNOWN[id.0 as usize];
    match known.load(Ordering::Relaxed) {
        0 => {
            let full = DIRS.iter().all(|d| supports_face(id, *d));
            known.store(if full { FULL } else { 1 }, Ordering::Relaxed);
            full
        }
        found => found == FULL,
    }
}

pub(crate) fn cells((first, n): Run) -> impl Iterator<Item = Pos> {
    (0..n).map(move |x| first + Pos::X * x)
}

/// One mirror image of a drawing.
struct Image {
    /// As in `Mirror::images`: 1 across Z, 2 across X and 3 across both.
    index: usize,
    runs: Vec<Run>,
    area: Area,
}
/// Where a cell of an image comes from.
fn source(mirror: &Mirror, q: Pos, index: usize) -> Pos {
    let x = if index & 2 != 0 { mirror.twice.x - q.x } else { q.x };
    Pos::new(x, q.y, if index & 1 != 0 { mirror.twice.z - q.z } else { q.z })
}
fn image(ink: &Ink, runs: &[Run], index: usize) -> Option<Image> {
    let mirror = &ink.mirror;
    if (index & 1 != 0 && !mirror.z) || (index & 2 != 0 && !mirror.x) {
        return None;
    }
    let mut image = Image { index, runs: Vec::with_capacity(runs.len()), area: Area::EMPTY };
    for (first, n) in runs.iter().filter(|(p, _)| p.y <= ink.ceiling) {
        let last = first.with_x(first.x + n - 1);
        // A mirror is its own opposite.
        let (a, b) = (source(mirror, *first, index), source(mirror, last, index));
        image.runs.push((a.min(b), *n));
        image.area.add(a);
        image.area.add(b);
    }
    image.area.valid().then_some(image)
}

/// The grid under a preview. Kept between previews, so that no memory has to be found
/// for the next one.
#[derive(Debug, Default)]
pub(crate) struct Sketch {
    /// With an empty border, so that every cell has neighbors.
    area: Area,
    ids: Vec<Id>,
    seen: Vec<Id>,
    /// For every row along X, whether it may hold blocks that do not fill their cell.
    thin: Vec<bool>,
    /// What painting makes of every other block, or air while that is not known.
    paint: (Id, bool),
    painted: Vec<Id>,
    /// Room for the next preview, from the last one.
    pub spare: Vec<GhostCell>,
}
impl Sketch {
    /// The preview of `runs`, which come from the bottom up, and of their mirror images.
    pub fn draw(
        &mut self,
        ink: &Ink,
        runs: &[Run],
        (w, site): (&World, Option<&Survey>),
        anchor: Pos,
    ) -> Vec<GhostCell> {
        let mut out = std::mem::take(&mut self.spare);
        out.clear();
        let mut images: Vec<_> = (0..4).filter_map(|i| image(ink, runs, i)).collect();
        while !images.is_empty() {
            // Images that touch cover each other's sides. The others are drawn on their own.
            let mut area = images[0].area;
            while let Some(more) =
                images.iter().find(|i| i.area.grown(1).intersects(area) && !area.contains(i.area))
            {
                area.include(more.area);
            }
            let (mut near, far): (Vec<_>, _) = images.into_iter().partition(|i| area.contains(i.area));
            images = far;
            self.area = area.grown(1);
            self.ids.clear();
            self.ids.resize(self.area.volume() as usize, Id::AIR);
            // Paint that keeps the shape of a slab may or may not fill its cell.
            let thin = !ink.id.is_air() && (!fills(ink.id) || (ink.paint && !ink.id.props().is_empty()));
            self.thin.clear();
            self.thin.resize((area.size().y + 2) as usize * (area.size().z + 2) as usize, thin);
            if ink.paint || ink.id.is_air() {
                self.look(w, site);
            }
            self.untangle(ink, &mut near);
            self.fill(ink, &near);
            self.emit(anchor, &mut out);
        }
        if ink.mirror.is_on() {
            out.sort_unstable_by_key(|c| (c.at.y, c.at.z, c.at.x));
        }
        out
    }
    /// What can be seen in the area, a section at a time.
    fn look(&mut self, w: &World, site: Option<&Survey>) {
        let (inside, row) = (self.area.grown(-1), self.area.size().x as usize);
        self.seen.resize(self.ids.len(), Id::AIR);
        // Digging in a site by hand leaves thousands of regions.
        let regions = site.map_or(&[][..], |_| &w.intent.regions);
        let cleared: Vec<_> = regions.iter().filter(|r| r.area.intersects(inside)).collect();
        for key in inside.sections().cells() {
            let part = Area::of_section(key).intersection(inside);
            let wide = part.size().x as usize;
            let design = w.chunks.get(&key);
            let below = site.and_then(|s| s.terrain.chunks.get(&key));
            let odd = |c: &Arc<Chunk>| c.states().iter().any(|id| !fills(*id));
            let thin = design.is_some_and(odd) || below.is_some_and(odd);
            let mut cells = design.map_or_else(|| Box::new([Id::AIR; 4096]), |c| c.cells());
            if let Some(below) = below {
                let mut below = below.cells();
                for r in cleared.iter().filter(|r| r.area.intersects(part)) {
                    let gone = r.area.intersection(part).cells().filter(|p| r.covers(*p));
                    gone.for_each(|p| below[offset(p)] = Id::AIR);
                }
                for (id, below) in cells.iter_mut().zip(below.iter()).filter(|(id, _)| id.is_air()) {
                    *id = *below;
                }
            }
            for y in part.lo.y..=part.hi.y {
                let first = part.lo.with_y(y);
                let (from, to) = (offset(first), self.area.index(first));
                for z in 0..part.size().z as usize {
                    let (from, to) = (from + z * 16, to + z * row);
                    self.seen[to..to + wide].copy_from_slice(&cells[from..from + wide]);
                    self.thin[to / row] |= thin;
                }
            }
        }
    }
    /// Where images of a turned block overlap, the cell that was drawn last wins.
    fn untangle(&self, ink: &Ink, images: &mut [Image]) {
        let states = ink.mirror.states(ink.id);
        let same = images.iter().all(|i| states[i.index] == states[0]);
        let meets = |i: usize| images[..i].iter().any(|b| images[i].area.intersects(b.area));
        if same || !(1..images.len()).any(meets) {
            return;
        }
        const NONE: u8 = 4;
        let order = |q, index| reading_order(source(&ink.mirror, q, index));
        let mut who = vec![NONE; self.ids.len()];
        for image in images.iter() {
            for q in image.runs.iter().copied().flat_map(cells) {
                let there = &mut who[self.area.index(q)];
                if *there == NONE || order(q, image.index) > order(q, *there as usize) {
                    *there = image.index as u8;
                }
            }
        }
        for image in images {
            let own = |q: &Pos| who[self.area.index(*q)] as usize == image.index;
            image.runs = runs(image.runs.iter().copied().flat_map(cells).filter(own));
        }
    }
    /// Draw the images into the grid.
    fn fill(&mut self, ink: &Ink, images: &[Image]) {
        let states = ink.mirror.states(ink.id);
        self.painted.resize(65536, Id::AIR);
        for image in images {
            let state = states[image.index];
            if ink.paint && self.paint != (state, ink.keep) {
                self.paint = (state, ink.keep);
                self.painted.fill(Id::AIR);
            }
            for (first, n) in &image.runs {
                let from = self.area.index(*first);
                let row = from..from + *n as usize;
                let to = &mut self.ids[row.clone()];
                if state.is_air() {
                    to.copy_from_slice(&self.seen[row]);
                    continue;
                }
                if !ink.paint {
                    to.fill(state);
                    continue;
                }
                for (to, old) in to.iter_mut().zip(&self.seen[row]) {
                    let known = &mut self.painted[old.0 as usize];
                    if known.is_air() && !old.is_air() {
                        *known = if ink.keep { replace_state(*old, state) } else { state };
                    }
                    *to = *known;
                }
            }
        }
    }
    /// The cells that show, from the bottom up.
    fn emit(&self, anchor: Pos, out: &mut Vec<GhostCell>) {
        let (inside, size) = (self.area.grown(-1), self.area.size());
        let (row, layer) = (size.x as usize, (size.x * size.z) as usize);
        let wide = row - 2;
        let (mut open, mut shown) = (vec![0u8; wide], vec![0; wide]);
        for y in inside.lo.y..=inside.hi.y {
            for z in inside.lo.z..=inside.hi.z {
                let first = Pos::new(inside.lo.x, y, z);
                let i = self.area.index(first);
                let from = |i: usize| &self.ids[i..i + wide];
                let ids = from(i);
                if ids.iter().fold(0, |all, id| all | id.0) == 0 {
                    continue;
                }
                // In the order of `DIRS`.
                let (east, west, up, down) = (from(i + 1), from(i - 1), from(i + layer), from(i - layer));
                let (south, north) = (from(i + row), from(i - row));
                let open = &mut open[..wide];
                for x in 0..wide {
                    let bit = |side: &[Id], bit: u8| u8::from(side[x].is_air()) << bit;
                    open[x] = bit(east, 0)
                        | bit(west, 1)
                        | bit(up, 2)
                        | bit(down, 3)
                        | bit(south, 4)
                        | bit(north, 5);
                }
                // A full block with others on all sides has no face that could be seen.
                // Which ones do follows no pattern, so this counts instead of branching.
                let (thin, mut count) = (self.thin[i / row], 0);
                let mut x = 0;
                while x < wide {
                    if !thin && open[x..].first_chunk() == Some(&[0u8; 8]) {
                        x += 8;
                        continue;
                    }
                    let hidden = (open[x] == 0) & (!thin || fills(ids[x]));
                    shown[count] = x;
                    count += usize::from(!ids[x].is_air() & !hidden);
                    x += 1;
                }
                out.extend(shown[..count].iter().map(|x| {
                    let at = first.with_x(first.x + *x as i32) - anchor;
                    GhostCell { at, id: self.ids[i + x], open: open[*x] }
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;
    use crate::pick::{Scene, no_boxes};
    use crate::show::{open_sides, sorted};
    use strata_core::pattern::{Shape, shape};
    use strata_core::{LIMIT, block};

    #[test]
    fn a_mirror_image_outside_of_the_world() {
        let mirror = Mirror { z: true, twice: Pos::new(0, 0, 2 * LIMIT), ..Mirror::default() };
        let ink = Ink { id: block("stone"), mirror, ceiling: LIMIT, paint: false, keep: false, pair: false };
        let runs: Vec<_> = Brush { radius: 1, round: false }.runs(Pos::ZERO).collect();
        let mut sketch = Sketch::default();
        assert_eq!(sketch.draw(&ink, &runs, (&World::default(), None), Pos::ZERO).len(), 2 * 26);
        assert_eq!(sketch.ids.len(), 125);
    }
    /// The grid gives what the edit itself writes, cell for cell.
    #[test]
    fn same_as_cell_by_cell() {
        let mut random = 5u64;
        let mut next = |n: i32| {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (random >> 33) as i32 % n
        };
        let names =
            ["stone", "oak_stairs[facing=east]", "oak_log[axis=x]", "glass", "oak_slab", "custom:thing"];
        let blocks = names.map(block);
        let mut sketch = Sketch::default();
        for round in 0..300 {
            // Around zero, over section edges, and at the edge of the world.
            let middle = [Pos::ZERO, Pos::new(-17, 14, 31), Pos::new(LIMIT - 5, 3, 5 - LIMIT)][round % 3];
            let (mut w, mut site) = (World::default(), Survey::default());
            let ground = Area::at(middle).grown(13);
            for p in ground.cells().filter(|p| strata_core::legal(*p)) {
                if next(5) > 0 {
                    let to = if p.y < middle.y && next(3) == 0 { &mut site.terrain } else { &mut w };
                    to.put(p, blocks[next(6) as usize]).unwrap();
                }
            }
            let cleared = Area::at(middle - 3).grown(4).intersection(Area::at(Pos::ZERO).grown(LIMIT));
            w.intent.mark(cleared, true, "").unwrap();
            let site = (next(2) == 0).then_some(&site);
            let focus = middle + Pos::new(next(9) - 4, next(9) - 4, next(9) - 4);
            let mirror = Mirror {
                x: next(2) == 0,
                z: next(2) == 0,
                twice: 2 * middle + Pos::new(next(25) - 12, 0, next(25) - 12),
            };
            let paint = next(3) == 0;
            let ink = Ink {
                id: if !paint && next(2) == 0 { Id::AIR } else { blocks[next(6) as usize] },
                mirror,
                ceiling: if next(2) == 0 { focus.y + next(4) - 1 } else { LIMIT },
                paint,
                keep: next(2) == 0,
                pair: false,
            };
            let runs: Vec<Run> = if next(2) == 0 {
                Brush { radius: next(6), round: next(2) == 0 }.runs(focus).collect()
            } else {
                let area = Area::new(focus, focus + Pos::new(next(12) - 5, next(8) - 3, next(12) - 5));
                let kind = [Shape::Box, Shape::Cylinder, Shape::Sphere][next(3) as usize];
                runs(shape(area, kind, next(2) == 0, next(3) as usize).unwrap())
            };
            let cells = runs.iter().copied().flat_map(cells);
            let scene = Scene { world: &w, site, boxes: &no_boxes };
            let expected = ink.preview(cells, usize::MAX, &|p| scene.block(p), false).unwrap();
            let expected = open_sides(sorted(expected), focus);
            let drawn = sketch.draw(&ink, &runs, (&w, site), focus);
            assert!(drawn == expected, "round {round}: {ink:?}, {} of {}", drawn.len(), expected.len());
        }
    }
}
