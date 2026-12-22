//! What a stamp of the brush changes. Previews and edits both come from here, so a
//! builder always gets the blocks that were shown.

use crate::mirror::Mirror;
use crate::same_state;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use strata_core::block::replace_state;
use strata_core::connect::{Site, auto_connects, partner, preview_connections, update_connections_at};
use strata_core::intent::{Bits, Region};
use strata_core::objects::compatible_tile;
use strata_core::survey::Survey;
use strata_core::world::Cell;
use strata_core::{Area, Id, Map, Pos, Result, World, legal, offset, section};

/// The block of a stroke or shape and the rules for using it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// Air erases.
    pub id: Id,
    pub mirror: Mirror,
    /// Cells above stay as they are.
    pub ceiling: i32,
    /// Only change blocks that exist.
    pub paint: bool,
    /// Painted blocks keep their direction, half and other shared properties.
    pub keep: bool,
    /// Doors and beds come and go with their other half.
    pub pair: bool,
}

/// The cells of a single-block stamp, resolved before anything is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// From the bottom up. Air removes a block.
    pub cells: Vec<(Pos, Id)>,
    /// Why the stamp cannot be placed. Then nothing of it is.
    pub issue: Option<&'static str>,
}
/// What a stamp must respect.
pub struct Ground<'a> {
    pub visible: Site<'a>,
    /// A cell as it was before this stroke.
    pub before: Site<'a>,
    pub protected: &'a dyn Fn(Pos) -> bool,
    /// Refuse occupied cells.
    pub vacant: Option<Vacant>,
    /// Show fences and walls joined to their neighbors.
    pub connect: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vacant {
    /// A block that the stamp may replace because it merges with it, or air.
    pub merge: Id,
    /// Going back over cells of the same stroke is fine.
    pub retrace: bool,
}

impl Ink {
    /// Resolve one cell with its mirror images and other halves.
    pub fn plan(&self, p: Pos, ground: &Ground) -> Plan {
        let mut cells: Map<Id> = Map::default();
        let mut issue = None;
        let mut place = |q: Pos, id: Id, issue: &mut Option<&'static str>| {
            let found = if !legal(q) {
                "Outside project limits"
            } else if (ground.protected)(q) {
                "This cell is protected"
            } else if cells.get(&q).is_some_and(|other| *other != id) {
                "Mirrored blocks overlap. Move the mirror plane."
            } else {
                let old = (ground.visible)(q);
                match ground.vacant {
                    Some(rule) if !same_state(old, rule.merge) => {
                        // Going over an earlier stamp should feel like retracing a pencil
                        // line, even after a fence grew arms in this stroke.
                        if rule.retrace && (old == id || (auto_connects(id) && old.base() == id.base())) {
                            return;
                        }
                        if rule.merge.is_air() {
                            "Occupied. Ctrl + right-click the grid to replace."
                        } else {
                            "Merge needs a matching block"
                        }
                    }
                    _ => {
                        cells.insert(q, id);
                        return;
                    }
                }
            };
            *issue = Some(found);
        };
        let states = self.mirror.states(self.id);
        for (q, image) in self.mirror.images(p) {
            let id = states[image];
            if q.y > self.ceiling {
                continue;
            }
            let old = (ground.visible)(q);
            if self.paint {
                if !old.is_air() {
                    let id = if self.keep { replace_state((ground.before)(q), id) } else { id };
                    place(q, id, &mut issue);
                }
                continue;
            }
            if self.pair {
                if let Some(pair) = partner(id) {
                    let other = q + pair.offset;
                    let there = (ground.visible)(other);
                    if !legal(other) || other.y > self.ceiling {
                        issue = Some("Both halves must fit within visible layers");
                        continue;
                    }
                    if old == id && there == pair.other {
                        continue;
                    }
                    if !old.is_air() || !there.is_air() {
                        issue = Some("Door or bed placement needs two empty blocks");
                        continue;
                    }
                    place(other, pair.other, &mut issue);
                } else if let Some(pair) = partner(old) {
                    let other = q + pair.offset;
                    // Leave a neighbor alone that only looks like the other half.
                    if (ground.visible)(other).resolved() == pair.other {
                        if other.y > self.ceiling {
                            issue = Some("Show both halves before editing this block");
                            continue;
                        }
                        place(other, Id::AIR, &mut issue);
                    }
                }
            }
            place(q, id, &mut issue);
        }
        if ground.connect && issue.is_none() {
            join(&mut cells, ground.visible);
        }
        Plan { cells: sorted(cells), issue }
    }

    /// Every write for many cells at once. Later images win where they overlap.
    fn spread(
        &self,
        cells: impl Iterator<Item = Pos>,
        canvas: &mut impl Canvas,
        mut limit: usize,
    ) -> Result<bool> {
        let states = self.mirror.states(self.id);
        let mut painted: FxHashMap<(Id, Id), Id> = FxHashMap::default();
        let mirrored = self.mirror.is_on();
        let mut place = |q: Pos, image: usize| -> Result {
            if q.y > self.ceiling {
                return Ok(());
            }
            let mut id = states[image];
            if self.paint {
                let old = canvas.before(q);
                if old.is_air() {
                    return Ok(());
                }
                if self.keep {
                    id = *painted.entry((old, id)).or_insert_with(|| replace_state(old, id));
                }
            }
            canvas.place(q, id)
        };
        for p in cells {
            if limit == 0 {
                return Ok(false);
            }
            limit -= 1;
            if !mirrored {
                place(p, 0)?;
                continue;
            }
            for (q, image) in self.mirror.images(p) {
                place(q, image)?;
            }
        }
        Ok(true)
    }
    /// The blocks that `cells` would show, or None for more than `limit` cells. Erasing
    /// shows what would go.
    pub fn preview(
        &self,
        cells: impl Iterator<Item = Pos>,
        limit: usize,
        visible: Site,
        connect: bool,
    ) -> Option<Vec<(Pos, Id)>> {
        let mut draft = Draft { visible, erase: self.id.is_air(), cells: Vec::new() };
        if !self.spread(cells, &mut draft, limit).unwrap_or(false) {
            return None;
        }
        let erase = draft.erase;
        let mut cells = draft.cells;
        let joins = connect && !erase && auto_connects(self.id);
        if self.mirror.is_on() || joins {
            let mut merged: Map<Id> = cells.into_iter().collect();
            if joins {
                join(&mut merged, visible);
            }
            cells = sorted(merged);
        }
        Some(cells)
    }
}
/// Joining a preview cell by cell takes longer than a frame beyond this.
pub(crate) const MOST_JOINED: usize = 6000;

fn sorted(cells: Map<Id>) -> Vec<(Pos, Id)> {
    let mut cells: Vec<_> = cells.into_iter().collect();
    cells.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
    cells
}
/// Join planned fences and walls from the top layer down, because a wall follows the
/// shape of the wall above it.
fn join(cells: &mut Map<Id>, visible: Site) {
    let mut layers: Vec<i32> = cells.iter().filter(|(_, id)| auto_connects(**id)).map(|(p, _)| p.y).collect();
    layers.sort_unstable_by_key(|y| -y);
    layers.dedup();
    if let [_] = layers[..] {
        return preview_connections(cells, visible);
    }
    for y in layers {
        let mut layer: Map<Id> = cells.iter().filter(|(p, _)| p.y == y).map(|(p, id)| (*p, *id)).collect();
        preview_connections(&mut layer, &|q| cells.get(&q).copied().unwrap_or_else(|| visible(q)));
        cells.extend(layer);
    }
}

/// Where stamps land: the project, or a preview of it.
trait Canvas {
    fn before(&self, p: Pos) -> Id;
    fn place(&mut self, p: Pos, id: Id) -> Result;
}
struct Draft<'a> {
    visible: Site<'a>,
    erase: bool,
    cells: Vec<(Pos, Id)>,
}
impl Canvas for Draft<'_> {
    fn before(&self, p: Pos) -> Id {
        (self.visible)(p)
    }
    fn place(&mut self, p: Pos, id: Id) -> Result {
        let id = if self.erase { (self.visible)(p) } else { id };
        if !id.is_air() {
            self.cells.push((p, id));
        }
        Ok(())
    }
}

/// Writes stamps into the edit in progress.
pub struct Writer<'a> {
    pub world: &'a mut World,
    /// Only while the site is shown.
    pub site: Option<&'a Survey>,
    /// Cells of the site that were erased and are not marked as cleared yet.
    cleared: Vec<Pos>,
    /// The first of some cells along X in one section, and what goes there next.
    row: (Pos, Vec<Cell>),
}
impl<'a> Writer<'a> {
    pub fn new(world: &'a mut World, site: Option<&'a Survey>) -> Self {
        Self { world, site, cleared: Vec::new(), row: Default::default() }
    }
    /// Put down a single-block stamp. With `connect`, neighbors join at once.
    pub fn write(&mut self, plan: &Plan, connect: bool) -> Result {
        for (p, id) in &plan.cells {
            self.place(*p, *id)?;
            self.finish_row()?;
            self.clear_site();
            if connect {
                let site = self.site;
                update_connections_at(self.world, *p, &|q| site.map_or(Id::AIR, |s| s.terrain.get(q)))?;
            }
        }
        Ok(())
    }
    /// Put down many cells: a large brush, a line or a shape.
    pub fn fill(&mut self, ink: &Ink, cells: impl Iterator<Item = Pos>) -> Result {
        ink.spread(cells, self, usize::MAX)?;
        self.finish_row()?;
        self.clear_site();
        Ok(())
    }
    /// Rows are written at once, because a large brush has 100,000 cells.
    fn finish_row(&mut self) -> Result {
        let (first, row) = &mut self.row;
        if row.is_empty() {
            return Ok(());
        }
        let done = self.world.put_row(*first, row);
        row.clear();
        done
    }
    /// Erased cells of the site are delivered as cleared. One region covers a stamp.
    fn clear_site(&mut self) {
        let mut area = Area::EMPTY;
        self.cleared.iter().for_each(|p| area.add(*p));
        if !area.valid() {
            return;
        }
        let mut bits = Bits::new(area.volume() as usize);
        for p in self.cleared.drain(..) {
            bits.set(area.index(p), true);
            self.world.dirty.extend(Area::new(p - 1, p + 1).sections().cells());
        }
        let whole = bits.count() == bits.len();
        let region = Region { name: String::new(), area, mask: (!whole).then(|| Arc::new(bits)) };
        self.world.intent.add(region);
    }
}
impl Canvas for Writer<'_> {
    fn before(&self, p: Pos) -> Id {
        let id = design_before(self.world, p);
        let intent = self.world.active.as_ref().map_or(&self.world.intent, |e| &e.intent);
        match self.site {
            Some(site) if id.is_air() && !intent.clears(p) => site.terrain.get(p),
            _ => id,
        }
    }
    fn place(&mut self, p: Pos, id: Id) -> Result {
        let (first, row) = &self.row;
        // Before a look at what is there: images of a mirror come back to cells that still
        // wait, and the last one wins.
        if p != first.with_x(first.x + row.len() as i32) || section(p) != section(*first) {
            self.finish_row()?;
            self.row.0 = p;
        }
        let w = &mut *self.world;
        let chunk = w.chunks.get(&section(p));
        let mut old = chunk.map_or(Id::AIR, |c| c.at(offset(p)));
        if old == id && !old.is_air() {
            return Ok(());
        }
        let mut tile = chunk.and_then(|c| c.tiles.get(&(offset(p) as u16)));
        if old.is_air()
            && let Some(site) = self.site
            && !w.intent.clears(p)
        {
            old = site.terrain.get(p);
            if id.is_air() && !old.is_air() {
                // One stroke takes away what it started on, not also the site below that.
                if design_before(w, p).is_air() {
                    self.cleared.push(p);
                }
                return Ok(());
            }
            tile = site.terrain.tile(p);
        }
        let tile = match tile {
            Some(tile) if old.base() == id.base() => Some(tile.clone()),
            Some(tile) => compatible_tile(old, id, Some(tile)).map(Arc::new),
            None => None,
        };
        self.row.1.push((id, tile));
        Ok(())
    }
}
fn design_before(w: &World, p: Pos) -> Id {
    match w.active.as_ref().and_then(|e| e.changes.get(&section(p))) {
        Some(chunk) => chunk.as_ref().map_or(Id::AIR, |c| c.at(offset(p))),
        None => w.get(p),
    }
}
/// What could be seen at a cell when the edit in progress began.
pub fn before_edit(w: &World, site: Option<&Survey>, p: Pos) -> Id {
    let id = design_before(w, p);
    let intent = w.active.as_ref().map_or(&w.intent, |e| &e.intent);
    match site {
        Some(site) if id.is_air() && !intent.clears(p) => site.terrain.get(p),
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Brush;
    use strata_core::connect::{no_site, reconcile_edit_connections};
    use strata_core::pattern::{Shape, line, shape};
    use strata_core::{LIMIT, Tag, block};

    fn ink(id: Id) -> Ink {
        Ink { id, mirror: Mirror::default(), ceiling: LIMIT, paint: false, keep: true, pair: true }
    }
    /// Plan and write one stamp as an edit of its own.
    fn put(w: &mut World, p: Pos, ink: Ink) -> Option<&'static str> {
        let plan = {
            let see = |q| w.get(q);
            let ground =
                Ground { visible: &see, before: &see, protected: &|_| false, vacant: None, connect: true };
            ink.plan(p, &ground)
        };
        if plan.issue.is_none() {
            w.edit("Brush", |w| Writer::new(w, None).write(&plan, true)).unwrap();
        }
        plan.issue
    }
    const LOWER: Pos = Pos::ZERO;
    const UPPER: Pos = Pos::Y;

    #[test]
    fn doors_come_in_pairs() {
        let mut w = World::default();
        let door = block("oak_door[facing=west,hinge=right]");
        let stone = block("stone");
        assert_eq!(put(&mut w, LOWER, ink(door)), None);
        let top = w.get(UPPER);
        assert_eq!(
            (w.count, top.prop("half"), top.prop("hinge"), top.prop("facing")),
            (2, "upper", "right", "west")
        );
        let cut = |id| Ink { ceiling: 0, ..ink(id) };
        assert_eq!(put(&mut w, LOWER, cut(Id::AIR)), Some("Show both halves before editing this block"));
        assert_eq!(w.count, 2);
        put(&mut w, UPPER, ink(Id::AIR));
        assert_eq!(w.count, 0);
        w.undo();
        assert_eq!(w.count, 2, "undo restores both halves");
        w.undo();
        put(&mut w, UPPER, ink(stone));
        assert_eq!(put(&mut w, LOWER, ink(door)), Some("Door or bed placement needs two empty blocks"));
        assert_eq!((w.count, w.get(UPPER)), (1, stone));
        put(&mut w, UPPER, ink(Id::AIR));
        assert_eq!(put(&mut w, LOWER, cut(door)), Some("Both halves must fit within visible layers"));
        assert_eq!(w.count, 0);
        put(&mut w, LOWER, Ink { pair: false, ..ink(door) });
        assert_eq!(w.count, 1, "single halves on request");
    }
    #[test]
    fn rows_change_nothing() {
        let ids = ["stone", "oak_stairs[facing=east]", "chest", "air"].map(block);
        for (i, twice) in [Pos::ZERO, Pos::new(1, 0, 3), Pos::new(-7, 0, 2)].into_iter().enumerate() {
            let (mut rows, mut cells) = (World::default(), World::default());
            let brush = Brush { radius: 5, round: i == 1 };
            for (step, id) in ids.iter().chain(&ids).enumerate() {
                let mirror = Mirror { x: step % 2 == 0, z: step % 3 == 0, twice };
                let ink = Ink { mirror, paint: step == 5, ..ink(*id) };
                let at = Pos::new(step as i32 * 3 - 9, step as i32 % 4, 14);
                rows.edit("Rows", |w| Writer::new(w, None).fill(&ink, brush.cells(at))).unwrap();
                let one = |w: &mut World| {
                    brush.cells(at).try_for_each(|p| Writer::new(w, None).fill(&ink, std::iter::once(p)))
                };
                cells.edit("Cells", one).unwrap();
                assert!(rows.chunks == cells.chunks && rows.count == cells.count, "{twice} {step}");
            }
        }
    }
    /// Images meet at the plane, also where the same blocks lie already.
    #[test]
    fn mirrored_blocks_are_as_shown() {
        let brush = Brush { radius: 1, round: false };
        for twice in [Pos::ZERO, Pos::X] {
            let mirror = Mirror { x: true, z: false, twice };
            let ink = Ink { mirror, ..ink(block("oak_stairs[facing=east]")) };
            let mut w = World::default();
            for z in [0, 0, 0, 1, 2, 2] {
                let cells = || brush.cells(Pos::new(0, 0, z));
                let shown = ink.preview(cells(), 999, &|p| w.get(p), true).unwrap();
                w.edit("Stairs", |w| Writer::new(w, None).fill(&ink, cells())).unwrap();
                for (p, id) in shown {
                    assert_eq!(w.get(p), id, "{p} of {z}, plane {twice}");
                }
            }
        }
    }
    #[test]
    fn beds_and_paint() {
        let mut w = World::default();
        let foot = -Pos::X;
        let head = block("red_bed[part=head,facing=east]");
        put(&mut w, LOWER, ink(head));
        assert_eq!((w.count, w.get(foot).prop("part"), w.get(foot).prop("facing")), (2, "foot", "east"));
        put(&mut w, foot, ink(Id::AIR));
        assert_eq!(w.count, 0);
        w.put(foot, block("stone")).unwrap();
        w.put(LOWER, head).unwrap();
        put(&mut w, LOWER, ink(Id::AIR));
        assert_eq!((w.count, w.get(foot)), (1, block("stone")), "a mismatched neighbor stays");
        put(&mut w, LOWER, ink(block("oak_stairs[half=top,facing=west,waterlogged=true]")));
        let paint = |id: &str, keep| Ink { paint: true, keep, pair: false, ..ink(block(id)) };
        put(&mut w, LOWER, paint("spruce_stairs", true));
        let painted = w.get(LOWER);
        assert_eq!(
            (painted.short(), painted.prop("half"), painted.prop("facing"), painted.prop("waterlogged")),
            ("spruce_stairs", "top", "west", "true")
        );
        put(&mut w, LOWER, paint("oak_stairs", false));
        assert_eq!(w.get(LOWER), block("oak_stairs"));
        put(&mut w, Pos::new(9, 9, 9), paint("oak_stairs", true));
        assert_eq!(w.count, 2, "paint never adds blocks");
    }
    #[test]
    fn mirrored_paint_keeps_every_direction() {
        // The brush overlaps its own image, and each step paints most cells again.
        let mut w = World::default();
        let old = block("oak_stairs[facing=west,half=top]");
        for p in Area::new(Pos::new(-9, 0, -4), Pos::new(9, 0, 4)).cells() {
            w.put(p, old).unwrap();
        }
        let mirror = Mirror { x: true, z: true, twice: Pos::ZERO };
        let ink = Ink { mirror, paint: true, pair: false, ..ink(block("spruce_stairs")) };
        let brush = Brush { radius: 2, round: false };
        let shown = ink.preview(brush.cells(Pos::ZERO), 999, &|p| w.get(p), true).unwrap();
        w.edit("Paint", |w| {
            (0..4).try_for_each(|x| Writer::new(w, None).fill(&ink, brush.cells(Pos::new(x, 0, 0))))
        })
        .unwrap();
        for p in Area::new(Pos::new(-5, 0, -2), Pos::new(5, 0, 2)).cells() {
            assert_eq!(w.get(p), block("spruce_stairs[facing=west,half=top]"), "{p}");
        }
        assert!(shown.iter().all(|(p, id)| w.get(*p) == *id) && shown.len() == 25);
    }
    #[test]
    fn shapes_match_their_preview() {
        let area = Area::new(Pos::new(1, 0, 2), Pos::new(9, 3, 8));
        let mirror = Mirror { x: true, z: true, twice: Pos::new(3, 0, 1) };
        for name in ["cobblestone_wall", "oak_fence", "oak_stairs[facing=east]"] {
            for mirror in [Mirror::default(), mirror] {
                let ink = Ink { mirror, ceiling: 2, pair: false, ..ink(block(name)) };
                let mut w = World::default();
                w.put(Pos::new(4, 3, 2), block("stone")).unwrap();
                w.put(Pos::new(10, 1, 4), block("stone")).unwrap();
                let cells = || shape(area, Shape::Box, true, 1).unwrap();
                let shown = ink.preview(cells(), 9999, &|p| w.get(p), true).unwrap();
                w.edit("Shape", |w| {
                    Writer::new(w, None).fill(&ink, cells())?;
                    reconcile_edit_connections(w, &no_site, 2)
                })
                .unwrap();
                assert!(!shown.is_empty());
                for (p, id) in shown {
                    assert_eq!(w.get(p).resolved(), id.resolved(), "{name} {p}");
                }
            }
        }
        let fence = ink(block("oak_fence"));
        let row = || line(Pos::new(14, 0, 0), Pos::new(16, 0, 0)).unwrap();
        let shown = fence.preview(row(), 99, &no_site, true).unwrap();
        assert_eq!((shown[1].1.prop("west"), shown[1].1.prop("east")), ("true", "true"));
        assert_eq!(fence.preview(row(), 2, &no_site, true), None, "too many cells");
    }
    #[test]
    fn erasing_the_site_clears_it() {
        let mut site = Survey::default();
        let brush = Brush { radius: 1, round: true };
        for p in Area::at(Pos::ZERO).grown(3).cells() {
            site.terrain.put(p, block("dirt")).unwrap();
        }
        let mut w = World::default();
        w.put(Pos::X, block("stone")).unwrap();
        let erase = Ink { pair: false, ..ink(Id::AIR) };
        w.edit("Erase", |w| Writer::new(w, Some(&site)).fill(&erase, brush.cells(Pos::ZERO))).unwrap();
        assert_eq!((w.count, w.intent.regions.len()), (0, 1));
        for p in Area::at(Pos::ZERO).grown(2).cells() {
            // The design block goes first and shows the site under it.
            assert_eq!(w.intent.clears(p), brush.has(p) && p != Pos::X, "{p}");
        }
        w.undo();
        assert!(w.intent.is_empty() && w.count == 1);
        // Going over the same cells again in one stroke digs no deeper.
        w.edit("Erase", |w| {
            Writer::new(w, Some(&site)).fill(&erase, brush.cells(Pos::ZERO))?;
            Writer::new(w, Some(&site)).fill(&erase, brush.cells(Pos::ZERO))
        })
        .unwrap();
        assert!(!w.intent.clears(Pos::X) && w.count == 0);
        w.undo();
        // Painting takes over the block of the site with its data.
        let chest = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
        site.terrain.put_with(Pos::ZERO, block("chest[facing=east]"), Some(chest.clone())).unwrap();
        let paint = Ink { paint: true, ..erase };
        w.edit("Paint", |w| {
            Writer::new(w, Some(&site))
                .fill(&Ink { id: block("barrel"), ..paint }, [Pos::ZERO, Pos::new(9, 9, 9)].into_iter())
        })
        .unwrap();
        assert_eq!(w.get(Pos::ZERO), block("barrel[facing=east]"));
        assert_eq!(w.tile(Pos::ZERO).unwrap().text("id"), "minecraft:barrel");
        assert_eq!(w.count, 2);
    }
    #[test]
    fn protection_overlap_and_occupied_cells() {
        let w = std::cell::RefCell::new(World::default());
        let see = |p| w.borrow().get(p);
        let locked = |p: Pos| p.x == 7;
        let plan = |ink: Ink, p: Pos, vacant| {
            let ground = Ground { visible: &see, before: &see, protected: &locked, vacant, connect: true };
            ink.plan(p, &ground)
        };
        let empty = Some(Vacant { merge: Id::AIR, retrace: false });
        let stairs = block("oak_stairs[facing=east]");
        let mirror = Mirror { x: true, z: false, twice: Pos::new(1, 0, 0) };
        assert_eq!(plan(ink(stairs), Pos::new(7, 0, 0), empty).issue, Some("This cell is protected"));
        assert_eq!(plan(ink(stairs), Pos::new(LIMIT + 1, 0, 0), empty).issue, Some("Outside project limits"));
        assert_eq!(plan(Ink { mirror, ..ink(stairs) }, Pos::ZERO, empty).cells.len(), 2);
        w.borrow_mut().put(Pos::X, stairs).unwrap();
        let blocked = plan(Ink { mirror, ..ink(stairs) }, Pos::ZERO, empty);
        assert_eq!(blocked.issue, Some("Occupied. Ctrl + right-click the grid to replace."));
        assert_eq!(plan(Ink { mirror, ..ink(stairs) }, Pos::ZERO, None).issue, None);
        let retrace = Some(Vacant { merge: Id::AIR, retrace: true });
        assert_eq!(plan(ink(stairs), Pos::X, retrace), Plan::default());
        let merge = Some(Vacant { merge: block("oak_slab"), retrace: false });
        assert_eq!(plan(ink(stairs), Pos::X, merge).issue, Some("Merge needs a matching block"));
        // A bed across the mirror plane meets its own image.
        let bed = Ink { mirror, ..ink(block("red_bed[part=foot,facing=east]")) };
        w.borrow_mut().put(Pos::X, Id::AIR).unwrap();
        assert_eq!(
            plan(bed, Pos::ZERO, empty).issue,
            Some("Mirrored blocks overlap. Move the mirror plane.")
        );
    }
}
