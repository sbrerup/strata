//! Copies of a selection around a pivot, such as the arms of a windmill or the wings of
//! a courtyard.

use crate::same_state;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use strata_core::block::{Transform, state, transform_state};
use strata_core::connect::supports_center;
use strata_core::objects::{
    capture_entities, shifted_entity, stamp_entities, transform_entities, transformed_tile,
};
use strata_core::parts::{Copy, Part, source_part, validate_parts};
use strata_core::{
    Area, Id, Intent, LIMIT, Map, Pos, Props, Result, Tag, World, block, coords, dims, fail, legal, number,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub source: Area,
    /// Twice the pivot. Cell centers are whole coordinates, so odd values lie between two.
    pub pivot_twice: Pos,
    /// The axis to turn around: 1 for the XZ plane.
    pub axis: usize,
    /// Positions with the original, 2 or 4.
    pub total: i32,
    pub ceiling: i32,
    /// Keep the copies tied to the source as a named part.
    pub linked: bool,
    /// The part to add them to, when several share the same bounds.
    pub part: Option<usize>,
}
/// Where the dialog offers to put the pivot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pivot {
    BesideSelection,
    SelectionCenter,
    Origin,
}
impl Options {
    /// Four positions beside the selection.
    pub fn new(source: Area, axis: usize) -> Self {
        let mut options = Self {
            source,
            pivot_twice: Pos::ZERO,
            axis,
            total: 4,
            ceiling: LIMIT,
            linked: false,
            part: None,
        };
        options.set_pivot(Pivot::BesideSelection);
        options
    }
    pub fn set_pivot(&mut self, choice: Pivot) {
        self.pivot_twice = match choice {
            Pivot::Origin => Pos::ZERO,
            Pivot::SelectionCenter => self.source.lo + self.source.hi,
            Pivot::BesideSelection => {
                let (mut a, mut b) = in_plane(self.axis);
                let size = self.source.size();
                if size[a] > size[b] {
                    (a, b) = (b, a);
                }
                let mut twice = self.source.lo + self.source.hi;
                twice[b] = 2 * self.source.lo[b] - size[a] - 1;
                twice
            }
        }
    }
    fn turned(&self, p: Pos, turns: i32) -> Pos {
        let (a, b) = in_plane(self.axis);
        let mut d = 2 * p - self.pivot_twice;
        for _ in 0..turns {
            (d[a], d[b]) = (-d[b], d[a]);
        }
        (d + self.pivot_twice) / 2
    }
}
fn in_plane(axis: usize) -> (usize, usize) {
    (usize::from(axis == 0), if axis == 2 { 1 } else { 2 })
}
fn turned_state(id: Id, axis: usize, turns: i32) -> Result<Id> {
    if axis == 1 {
        return Ok((0..turns).fold(id, |id, _| transform_state(id, Transform::Rotate)));
    }
    let upright = || {
        let options = id.options()?;
        let props = id.props();
        if props.is_empty() {
            return (supports_center(id, false) && supports_center(id, true)).then_some(id);
        }
        let dir = ["x", "y", "z"].iter().position(|name| *name == id.prop("axis"))?;
        if props.len() != 1 {
            return None;
        }
        if turns % 2 == 0 || dir == axis {
            return Some(id);
        }
        let (a, b) = in_plane(axis);
        let to = ["x", "y", "z"][if dir == a { b } else { a }];
        let known = options.get("axis")?.iter().any(|v| v == to);
        known.then(|| block(&state(id.base(), &Props::from([("axis".into(), to.into())]))))
    };
    match upright() {
        Some(id) => Ok(id),
        None => fail!(
            "{} cannot be rotated vertically. Use full blocks or logs, or choose the XZ plane.",
            id.title()
        ),
    }
}
/// Everything that copying would change, worked out before any of it happens.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Bounds of the source and all copies.
    pub extent: Area,
    pub originals: usize,
    /// Occupied cells that copies would replace.
    pub collisions: usize,
    pub first_collision: Option<Pos>,
    /// Cells that already match.
    pub shared: usize,
    pub writes: Vec<(Pos, Id)>,
    pub tiles: Map<Arc<Tag>>,
    pub entities: Vec<Tag>,
    pub intent: Intent,
    /// The new or extended part, and its place in the project if it exists already.
    pub linked: Option<(Part, Option<usize>)>,
}

pub fn plan(w: &World, o: &Options) -> Result<Plan> {
    let known = o.source.valid() && o.source.legal() && o.axis < 3 && matches!(o.total, 2 | 4);
    if !known || !legal(o.pivot_twice / 2) {
        fail!("Invalid selection or rotation settings");
    }
    let (a, b) = in_plane(o.axis);
    if o.total == 4 && (o.pivot_twice[a] ^ o.pivot_twice[b]) & 1 == 1 {
        fail!("For quarter turns, use two whole coordinates or two half coordinates.");
    }
    let mut plan = Plan { extent: o.source, ..Plan::default() };
    let objects = capture_entities(w, o.source)?;
    let coverage = w.intent.clipped(o.source, -o.source.lo);
    if o.linked || !objects.is_empty() || !coverage.is_empty() {
        if o.axis != 1 {
            fail!("Use the XZ plane to copy entities, clear cells or linked regions.");
        }
        plan.add_wings(w, o, objects, coverage)?;
    }
    plan.add_blocks(w, o)?;
    Ok(plan)
}

impl Plan {
    fn collide(&mut self, p: Pos) {
        self.collisions += 1;
        let key = |p: Pos| (p.y, p.z, p.x);
        self.first_collision = Some(self.first_collision.map_or(p, |q| if key(p) < key(q) { p } else { q }));
    }
    /// Objects, cleared cells and links, which turn as a whole.
    fn add_wings(&mut self, w: &World, o: &Options, mut objects: Vec<Tag>, mut coverage: Intent) -> Result {
        let mut linked = None;
        if o.linked {
            let index = o.part.or_else(|| source_part(w, o.source));
            linked = Some(match index {
                Some(i) => match w.parts.get(i) {
                    Some(part) if part.source == o.source => (part.clone(), index),
                    _ => fail!("Choose a part matching the radial source."),
                },
                None => (Part::new(&format!("Radial {}", w.parts.len() + 1), o.source), None),
            });
        }
        let mut size = o.source.size();
        for turn in 1..=3 {
            coverage.transform(size, Transform::Rotate);
            objects = transform_entities(&objects, size, Transform::Rotate)?;
            size = Pos::new(size.z, size.y, size.x);
            if turn % (4 / o.total) != 0 {
                continue;
            }
            let target = Area::new(o.turned(o.source.lo, turn), o.turned(o.source.hi, turn));
            if !target.legal() || target.hi.y > o.ceiling {
                fail!("Copy exceeds visible limits.");
            }
            self.extent.include(target);
            let gap = |q| w.get(o.turned(q, 4 - turn)).is_air();
            if let Some((part, _)) = &mut linked {
                part.copies.push(Copy { orientation: turn as u8, at: target.lo, ..Copy::default() });
                let mut inside = false;
                w.visit(target, |q, _| inside |= gap(q));
                if inside {
                    fail!("An existing block would be inside a linked gap.");
                }
            }
            if !objects.is_empty() && target.intersects(o.source) {
                fail!("Move the pivot to prevent overlapping furnishings.");
            }
            for e in &objects {
                self.entities.push(shifted_entity(e, target.lo)?);
            }
            if !coverage.is_empty() {
                let mut copy = coverage.clone();
                copy.translate(target.lo);
                let mut cleared = Vec::new();
                w.visit(target, |q, _| {
                    if copy.clears(q) && gap(q) {
                        cleared.push(q);
                    }
                });
                if cleared.iter().any(|q| o.source.has(*q)) {
                    fail!("Clear cells would overlap the original.");
                }
                cleared.into_iter().for_each(|q| self.collide(q));
                self.intent.append(&copy)?;
            }
        }
        if let Some((part, index)) = &linked {
            let mut parts = Vec::clone(&w.parts);
            match index {
                Some(i) => parts[*i] = part.clone(),
                None => parts.push(part.clone()),
            }
            validate_parts(&parts)?;
        }
        self.linked = linked;
        Ok(())
    }
    fn add_blocks(&mut self, w: &World, o: &Options) -> Result {
        let step = 4 / o.total;
        let mut source = Vec::new();
        let most = 32_000_000 / (o.total as usize - 1);
        w.visit(o.source, |p, id| {
            self.originals += 1;
            if self.originals <= most {
                source.push((p, id));
            }
        });
        if self.originals > most {
            fail!("Choose a smaller selection to copy at most 32 million blocks.");
        }
        if source.is_empty() {
            fail!("Select some blocks to repeat.");
        }
        source.sort_unstable_by_key(|(p, _)| (p.y, p.z, p.x));
        let mut states: FxHashMap<(Id, i32), Id> = FxHashMap::default();
        let mut turned = |id: Id, turns: i32| -> Result<Id> {
            if turns == 0 {
                return Ok(id);
            }
            if let Some(id) = states.get(&(id, turns)) {
                return Ok(*id);
            }
            let next = turned_state(id, o.axis, turns)?;
            states.insert((id, turns), next);
            Ok(next)
        };
        for (p, id) in source {
            let tile = w.tile(p);
            if tile.is_some() && o.axis != 1 {
                fail!("Vertical copies cannot rotate block entity data. Use the XZ plane.");
            }
            for turn in (step..4).step_by(step as usize) {
                let q = o.turned(p, turn);
                if !legal(q) {
                    fail!("Copies exceed the project coordinate limits.");
                }
                if p.y.max(q.y) > o.ceiling {
                    fail!(
                        "The selection or a copy is above Clip Y. Raise the cut or press Y to show all layers."
                    );
                }
                let next = turned(id, turn)?;
                self.extent.add(q);
                // Look back at what the source and earlier arms put here, so the result
                // does not depend on the order and no arm overwrites another.
                let mut shared = false;
                for earlier in (0..turn).step_by(step as usize) {
                    let prior = o.turned(q, (4 - earlier) % 4);
                    let there = if o.source.has(prior) { w.get(prior) } else { Id::AIR };
                    if there.is_air() {
                        continue;
                    }
                    let data = prior != p && (tile.is_some() || w.tile(prior).is_some());
                    if data || !same_state(next, turned(there, earlier)?) {
                        fail!(
                            "Different blocks overlap at {}. Move the pivot or reduce the selection.",
                            coords(q, ", ")
                        );
                    }
                    shared = true;
                    break;
                }
                let existing = w.get(q);
                let matches = same_state(existing, next) && tile.is_none() && w.tile(q).is_none();
                if shared || matches {
                    self.shared += 1;
                    continue;
                }
                if !existing.is_air() {
                    self.collide(q);
                }
                self.writes.push((q, next));
                if let Some(tile) = tile {
                    let data = (0..turn)
                        .try_fold(Tag::clone(tile), |data, _| transformed_tile(data, Transform::Rotate))?;
                    self.tiles.insert(q, Arc::new(data));
                }
            }
        }
        Ok(())
    }
    /// The live summary of the dialog.
    pub fn summary(&self) -> String {
        let new = self.writes.len() as i64 - self.collisions as i64;
        let mut text = format!(
            "{} selected   ·   {} new   ·   {} shared\n{} overall",
            number(self.originals as i64),
            number(new),
            number(self.shared as i64),
            dims(self.extent.size())
        );
        if let Some(first) = self.first_collision {
            text += &format!(
                "\n{} occupied   ·   First at {}",
                number(self.collisions as i64),
                coords(first, ", ")
            );
        }
        if !self.tiles.is_empty() {
            text += "\nAttached data rotates with each copy.";
        }
        if self.writes.is_empty() {
            text += "\nAll positions already match.";
        }
        text
    }
    /// Make the copies inside an edit, such as "Radial copies".
    pub fn stamp(&self, w: &mut World, overwrite: bool) -> Result {
        if !overwrite {
            // The project may have changed since the summary was shown.
            if self.writes.iter().any(|(p, _)| !w.get(*p).is_air()) {
                fail!("A copy would replace existing blocks. Adjust the pivot or enable replacement.");
            }
            if self.collisions > 0 {
                fail!("Review the existing blocks before copying.");
            }
        }
        if !self.intent.is_empty() {
            let mut remove = Vec::new();
            w.visit(self.extent, |q, _| {
                if self.intent.clears(q) {
                    remove.push(q);
                }
            });
            remove.into_iter().try_for_each(|q| w.put(q, Id::AIR))?;
            w.intent.append(&self.intent)?;
        }
        if let Some((part, index)) = &self.linked {
            match index.and_then(|i| w.parts_mut().get_mut(i)) {
                Some(old) => *old = part.clone(),
                None => w.parts_mut().push(part.clone()),
            }
            validate_parts(&w.parts)?;
        }
        stamp_entities(w, &self.entities, Pos::ZERO, true)?;
        for (p, id) in &self.writes {
            let tile = self.tiles.get(p).cloned();
            if tile.is_none() && w.tile(*p).is_some() {
                w.put(*p, Id::AIR)?;
            }
            w.put_with(*p, *id, tile)?;
        }
        if !self.writes.is_empty() {
            w.selection = Some(self.extent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::format::{load_bytes, project_bytes};
    use strata_core::parts::{compare_copies, update_copies};

    fn at(source: Area, twice: [i32; 3], axis: usize, total: i32) -> Options {
        Options { pivot_twice: twice.into(), total, ..Options::new(source, axis) }
    }
    fn error(w: &World, o: &Options) -> String {
        plan(w, o).unwrap_err().to_string()
    }
    fn copy(w: &mut World, o: &Options) -> Plan {
        let plan = plan(w, o).unwrap();
        w.edit("Radial copies", |w| plan.stamp(w, false)).unwrap();
        plan
    }

    #[test]
    fn windmill() {
        let mut w = World::default();
        let (wood, sail, stone) = (block("oak_log[axis=x]"), block("white_wool"), block("stone"));
        let tip = Pos::new(2, 0, 0);
        w.put(Pos::X, wood).unwrap();
        w.put(tip, sail).unwrap();
        w.selection = Some(w.bounds());
        let mut front = at(w.bounds(), [0; 3], 2, 4);
        let first = copy(&mut w, &front);
        assert_eq!((first.originals, first.writes.len(), first.collisions), (2, 6, 0));
        assert_eq!(first.summary(), "2 selected   ·   6 new   ·   0 shared\n5 × 5 × 1 overall");
        assert_eq!(w.count, 8);
        for p in [[0, 2, 0], [0, -2, 0], [-2, 0, 0], [2, 0, 0]] {
            assert_eq!(w.get(p.into()), sail);
        }
        assert_eq!((w.get(Pos::Y).prop("axis"), w.get(-Pos::X)), ("y", wood), "logs follow the arms");
        assert_eq!(w.selection, Some(Area::new(Pos::new(-2, -2, 0), Pos::new(2, 2, 0))));
        w.undo();
        assert_eq!((w.count, w.selection), (2, Some(front.source)));
        w.put(Pos::new(0, 2, 0), stone).unwrap();
        let blocked = plan(&w, &front).unwrap();
        assert_eq!((blocked.collisions, blocked.first_collision), (1, Some(Pos::new(0, 2, 0))));
        assert_eq!(
            blocked.summary(),
            "2 selected   ·   5 new   ·   0 shared\n5 × 5 × 1 overall\n1 occupied   ·   First at 0, 2, 0"
        );
        let refused = blocked.stamp(&mut w, false).unwrap_err().to_string();
        assert_eq!(refused, "A copy would replace existing blocks. Adjust the pivot or enable replacement.");
        assert_eq!((w.count, w.get(Pos::new(0, 2, 0))), (3, stone), "nothing was written");
        blocked.stamp(&mut w, true).unwrap();
        assert_eq!(w.get(Pos::new(0, 2, 0)), sail);
        let again = plan(&w, &front).unwrap();
        assert!(again.writes.is_empty() && again.summary().ends_with("\nAll positions already match."));
        front.ceiling = 1;
        assert!(error(&w, &front).contains("above Clip Y"));
    }
    #[test]
    fn turned_states() {
        let mut roof = World::default();
        roof.put(Pos::new(2, 0, 0), block("oak_stairs")).unwrap();
        let top = at(roof.bounds(), [0; 3], 1, 4);
        copy(&mut roof, &top);
        let facing = |x, z| roof.get(Pos::new(x, 0, z)).prop("facing");
        assert_eq!((facing(0, 2), facing(-2, 0), facing(0, -2)), ("east", "south", "west"));
        assert_eq!(
            error(&roof, &Options { axis: 2, ..top }),
            "Oak Stairs cannot be rotated vertically. Use full blocks or logs, or choose the XZ plane."
        );
        let mut side = World::default();
        side.put(Pos::new(3, 1, 0), block("oak_log")).unwrap();
        let right = at(side.bounds(), [0; 3], 0, 4);
        copy(&mut side, &right);
        assert_eq!(side.get(Pos::new(3, 0, 1)).prop("axis"), "z");
    }
    #[test]
    fn pivots() {
        let stone = block("stone");
        let mut w = World::default();
        w.put(Pos::new(3, 1, 0), stone).unwrap();
        let one = w.bounds();
        copy(&mut w, &at(one, [1, 0, 0], 2, 2));
        assert_eq!(w.get(Pos::new(-2, -1, 0)), stone, "between two cells");
        assert_eq!(
            error(&w, &at(one, [1, 0, 0], 2, 4)),
            "For quarter turns, use two whole coordinates or two half coordinates."
        );
        copy(&mut w, &at(one, [1, 1, 0], 2, 4));
        assert_eq!(w.get(Pos::new(0, 3, 0)), stone);
        assert_eq!(
            error(&w, &at(one, [-60_000_000, 0, 0], 2, 4)),
            "Copies exceed the project coordinate limits."
        );
        assert_eq!(error(&w, &at(one, [0; 3], 2, 3)), "Invalid selection or rotation settings");
        let mut o = Options::new(Area::new(Pos::new(3, 0, -1), Pos::new(6, 3, 1)), 1);
        assert_eq!(o.pivot_twice, Pos::new(3 * 2 - 3 - 1, 3, 0), "beside the short side");
        o.set_pivot(Pivot::SelectionCenter);
        assert_eq!(o.pivot_twice, Pos::new(9, 3, 0));
        o.set_pivot(Pivot::Origin);
        assert_eq!(o.pivot_twice, Pos::ZERO);
    }
    #[test]
    fn overlaps() {
        let (stone, sail) = (block("stone"), block("white_wool"));
        let mut w = World::default();
        w.put(Pos::X, stone).unwrap();
        w.put(-Pos::X, sail).unwrap();
        let o = at(w.bounds(), [0; 3], 1, 4);
        assert_eq!(
            error(&w, &o),
            "Different blocks overlap at 1, 0, 0. Move the pivot or reduce the selection."
        );
        w.put(-Pos::X, stone).unwrap();
        let shared = plan(&w, &o).unwrap();
        assert_eq!((shared.writes.len(), shared.shared), (2, 4));
        let empty = at(Area::at(Pos::new(9, 9, 9)), [0; 3], 1, 4);
        assert_eq!(error(&w, &empty), "Select some blocks to repeat.");
    }
    #[test]
    fn attached_data_turns() {
        let mut w = World::default();
        let chest = Arc::new(Tag::map([("id", "minecraft:chest".into())]));
        w.put_with(Pos::new(2, 0, 0), block("chest"), Some(chest.clone())).unwrap();
        let o = at(w.bounds(), [0; 3], 1, 2);
        assert!(copy(&mut w, &o).summary().ends_with("\nAttached data rotates with each copy."));
        assert_eq!(w.tile(Pos::new(-2, 0, 0)), Some(&chest));
        assert_eq!(
            error(&w, &Options { axis: 2, ..o }),
            "Vertical copies cannot rotate block entity data. Use the XZ plane."
        );
        // Cleared cells travel with the arms and take away what stands in them.
        let mut w = World::default();
        w.put(Pos::new(2, 0, 0), block("stone")).unwrap();
        w.put(Pos::new(-3, 0, 0), block("dirt")).unwrap();
        w.intent.mark(Area::at(Pos::new(3, 0, 0)), true, "").unwrap();
        let o = at(Area::new(Pos::new(2, 0, 0), Pos::new(3, 0, 0)), [0; 3], 1, 2);
        let cleared = plan(&w, &o).unwrap();
        assert_eq!((cleared.collisions, cleared.first_collision), (1, Some(Pos::new(-3, 0, 0))));
        assert_eq!(
            cleared.stamp(&mut w, false).unwrap_err().to_string(),
            "Review the existing blocks before copying."
        );
        cleared.stamp(&mut w, true).unwrap();
        assert!(w.get(Pos::new(-3, 0, 0)).is_air() && w.intent.clears(Pos::new(-3, 0, 0)));
    }
    #[test]
    fn linked_courtyard() {
        let mut court = World::default();
        let (stone, window, trim) = (block("stone"), block("glass_pane"), block("gold_block"));
        let wing = Area::new(Pos::new(3, 0, -1), Pos::new(6, 3, 1));
        for p in wing.cells() {
            court.put(p, if p == Pos::new(4, 2, 0) { window } else { stone }).unwrap();
        }
        let place = Tag::list(vec![Tag::Double(3.5), Tag::Double(2.0), Tag::Double(0.5)]);
        court.entities_mut().push(Tag::map([("id", "minecraft:armor_stand".into()), ("Pos", place)]));
        copy(&mut court, &Options { linked: true, ..at(wing, [0; 3], 1, 4) });
        let differences = |w: &World| compare_copies(w, &w.parts[0], true).unwrap();
        assert_eq!(court.parts[0].name, "Radial 1");
        assert_eq!(court.parts[0].copies.iter().map(|c| c.orientation).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!((court.entities.len(), differences(&court).total()), (4, 0));
        let corner = court.parts[0].copies[0].at;
        court.parts_mut()[0].copies[0].overrides.push(Area::at(Pos::ZERO));
        court.put(corner, trim).unwrap();
        court.put(Pos::new(5, 2, 0), window).unwrap();
        court.entities_mut()[0].set("CustomName", "Sentinel");
        let review = differences(&court);
        assert_eq!((review.total(), review.objects), (6, 3));
        let part = court.parts[0].clone();
        court.edit("Revise courtyard", |w| update_copies(w, &part, true)).unwrap();
        court.undo();
        assert_eq!(differences(&court).total(), 6);
        court.redo();
        let again = load_bytes(&project_bytes(&court).unwrap()).unwrap();
        assert_eq!((again.get(corner), again.entities.len(), differences(&again).total()), (trim, 4, 0));
        assert_eq!(
            error(&court, &Options { linked: true, part: Some(7), ..at(wing, [0; 3], 1, 4) }),
            "Choose a part matching the radial source."
        );
    }
}
