//! Make a wall, building or roof longer, shorter or taller. The ends stay as they
//! are, the middle repeats or stretches, and linked copies stay linked.

use std::sync::Arc;
use strata_core::block::Transform;
use strata_core::intent::{Bits, Region};
use strata_core::objects::{
    check_tile_move, entity_cell, entity_inside, remove_entities, shifted_entity, stamp_entities,
    transformed_tile,
};
use strata_core::parts::{
    Copy, compose_orientation, fold_name, oriented_local, oriented_state, source_part, update_copies,
    validate_parts,
};
use strata_core::{
    Area, DIRS, Id, Part, Pos, Result, Tag, World, amount, coords, copies, dims, fail, legal, local,
    reading_order, section,
};

/// The key of the saved fields in a project's extensions.
pub const KEY: &str = "Dimensions";
/// The name of the undo step.
pub const LABEL: &str = "Resize architecture";
/// The longest side.
pub const LONGEST: i32 = 8192;
const MAX_CELLS: f64 = 8_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Whole bays repeat. Columns that do not fill a bay copy the edge.
    Repeat,
    Stretch,
    /// Change the pitch of a roof, on the Y axis only.
    Roof,
}
impl Mode {
    /// In the order of the numbers saved in projects.
    pub const ALL: [Self; 3] = [Self::Repeat, Self::Stretch, Self::Roof];
    pub fn label(self) -> &'static str {
        match self {
            Self::Repeat => "Repeat bays",
            Self::Stretch => "Stretch evenly",
            Self::Roof => "Raise roof ridge",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resize {
    pub area: Area,
    /// 0 width, 1 height, 2 depth.
    pub axis: usize,
    /// Columns at each end that keep their shape.
    pub start: i32,
    pub end: i32,
    pub bay: i32,
    /// The new size along the axis.
    pub length: i32,
    pub mode: Mode,
    /// Turn affected linked copies into ordinary blocks.
    pub detach: bool,
    /// Grow a section inside a linked part to both sides.
    pub center_linked: bool,
}
impl Default for Resize {
    fn default() -> Self {
        Self {
            area: Area::EMPTY,
            axis: 0,
            start: 1,
            end: 1,
            bay: 3,
            length: 11,
            mode: Mode::Repeat,
            detach: false,
            center_linked: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Resized {
    /// The whole project with the change.
    pub world: World,
    pub area: Area,
    /// Whole bays in the new middle, and columns left over.
    pub bays: i32,
    pub leftover: i32,
    /// The places that changed when a section of a linked part was resized.
    pub linked: Vec<Area>,
    /// What happened to links, one line each.
    pub links: Vec<String>,
    /// Exceptions of single copies that were left alone.
    pub preserved: usize,
}

impl Resized {
    /// The areas to run the build checks in.
    pub fn checked(&self) -> Vec<Area> {
        if self.linked.is_empty() { vec![self.area] } else { self.linked.clone() }
    }
    /// The areas to count materials in, in the project before and after.
    pub fn counted(&self, spec: &Resize) -> Vec<Area> {
        let mut both = spec.area;
        both.include(self.area);
        if self.linked.is_empty() { vec![both] } else { self.linked.clone() }
    }
    /// The text under the fields. `findings` counts what the build checks found in `checked`.
    pub fn summary(&self, before: &World, spec: &Resize, findings: usize) -> String {
        let (size, change) = (dims(self.area.size()), self.world.count - before.count);
        let change = match change {
            0 => "Same number of blocks".into(),
            n => format!("{} {}", amount(n.abs(), "block"), if n > 0 { "more" } else { "fewer" }),
        };
        let mut text = format!("{size}    ·    {change}");
        if spec.mode == Mode::Repeat {
            let (bays, spare) = (self.bays as i64, self.leftover as i64);
            text += &format!("\n{}   ·   {}", amount(bays, "full bay"), amount(spare, "spare column"));
        }
        if !self.linked.is_empty() {
            let (regions, kept) = (self.linked.len() as i64, self.preserved as i64);
            let kept = amount(kept, "local exception");
            text += &format!("\n{} · {kept} kept", amount(regions, "linked region"));
        }
        if spec.detach && !self.links.is_empty() {
            text += "\nReview links to detach below.";
        }
        if findings > 0 {
            text += &format!("\nReview {}", amount(findings as i64, "build finding"));
        }
        text
    }
    /// Put the result into the project it was made from. Run inside an edit.
    /// `from` is the area before, whose furnishings may appear elsewhere.
    pub fn adopt(self, w: &mut World, from: Area) -> Result {
        validate_parts(&self.world.parts)?;
        let Some(edit) = &mut w.active else { fail!("Resizing requires an edit.") };
        edit.transferred = Some(from);
        w.adopt(&self.world)?;
        w.selection = Some(self.area);
        Ok(())
    }
}

/// Refuses a project that breaks something on the surveyed site, like `validate_site`.
pub type SiteCheck<'a> = &'a dyn Fn(&World) -> Result;
/// For callers that check the site afterwards, or have none.
pub fn no_check(_: &World) -> Result {
    Ok(())
}

fn along(axis: usize, amount: i32) -> Pos {
    DIRS[2 * axis] * amount
}
/// Which old column each new column copies, and where each old column goes.
struct Columns {
    source: Vec<i32>,
    targets: Vec<Vec<i32>>,
    start: i32,
    end: i32,
    bays: i32,
    leftover: i32,
}
impl Columns {
    fn new(spec: &Resize) -> Result<Self> {
        let roof = spec.mode == Mode::Roof;
        let (start, end) = if roof { (0, 0) } else { (spec.start, spec.end) };
        let (old, new, bay) = (spec.area.size()[spec.axis], spec.length, spec.bay);
        let lengths = 1..=LONGEST;
        let ends = 0..=LONGEST;
        if !lengths.contains(&old)
            || !lengths.contains(&new)
            || !ends.contains(&start)
            || !ends.contains(&end)
            || start + end >= old.min(new)
        {
            fail!("Keep at least one editable column between the fixed ends. Maximum span is 8,192.");
        }
        let (n, m) = (old - start - end, new - start - end);
        let repeat = spec.mode == Mode::Repeat;
        if repeat && !(1..=n.min(m)).contains(&bay) {
            fail!("Choose a bay that fits between both ends.");
        }
        if roof && old.min(new) < 2 {
            fail!("Select the roof from eaves to ridge.");
        }
        let extra = m - n;
        let spare = if repeat && extra > 0 { extra % bay } else { 0 };
        let left = spare / 2;
        let source = |p: i32| {
            let j = p - start;
            if p >= new - end {
                p - extra
            } else if p < start {
                p
            } else if !repeat {
                start + (((f64::from(j) + 0.5) * f64::from(n) / f64::from(m)) as i32).min(n - 1)
            } else if extra < 0 {
                p // Shrinking takes columns from the far side of the middle.
            } else if j < left {
                start
            } else if j - left < n {
                p - left
            } else if j - left < n + extra - spare {
                start + (j - left - n) % bay
            } else {
                old - end - 1
            }
        };
        let source: Vec<_> = (0..new).map(source).collect();
        let mut targets = vec![Vec::new(); old as usize];
        for (p, from) in (0..).zip(&source) {
            targets[*from as usize].push(p);
        }
        let (bays, leftover) = if repeat { (m / bay, m % bay) } else { (0, 0) };
        Ok(Self { source, targets, start, end, bays, leftover })
    }
    fn of(&self, column: i32) -> &[i32] {
        usize::try_from(column).ok().and_then(|i| self.targets.get(i)).map_or(&[], Vec::as_slice)
    }
    /// The new place of a column that appears exactly once.
    fn only(&self, column: i32) -> Option<i32> {
        if let [one] = self.of(column) { Some(*one) } else { None }
    }
}

/// The project with a region resized. The project given stays as it is.
pub fn resize(w: &World, spec: &Resize, site: SiteCheck) -> Result<Resized> {
    let (a, area) = (spec.axis, spec.area);
    if a > 2 || !area.valid() || !area.legal() || (spec.mode == Mode::Roof && a != 1) {
        fail!("Choose a valid resize axis.");
    }
    let columns = Columns::new(spec)?;
    let mut next = area;
    next.hi[a] = next.lo[a] + spec.length - 1;
    if !legal(next.hi) || area.volume() > MAX_CELLS || next.volume() > MAX_CELLS {
        fail!("Resize a region under eight million cells.");
    }
    let mut out = Resized {
        world: w.snapshot(),
        area: next,
        bays: columns.bays,
        leftover: columns.leftover,
        linked: Vec::new(),
        links: Vec::new(),
        preserved: 0,
    };
    let section = if spec.detach { None } else { linked_section(w, area)? };
    match section {
        Some((part, occurrence)) => resize_section(w, spec, &columns, part, occurrence, &mut out)?,
        None => resize_plain(w, spec, &columns, &mut out)?,
    }
    site(&out.world)?;
    Ok(out)
}

/// The linked part that the area covers only partly, and the first of its
/// occurrences there. Zero is the source.
fn linked_section(w: &World, area: Area) -> Result<Option<(usize, usize)>> {
    let mut found = None;
    for (i, part) in w.parts.iter().enumerate().filter(|(_, p)| !p.copies.is_empty()) {
        let first = part.occurrences().position(|b| b.intersects(area));
        let Some(first) = first.filter(|_| !part.occurrences().all(|b| area.contains(b))) else { continue };
        if found.is_some() {
            fail!("Select a matching section of one linked part at a time.");
        }
        found = Some((i, first));
    }
    Ok(found)
}
/// Turn something that lies at `from` in one copy to where it lies in another.
struct Frame {
    from: Area,
    to: Pos,
    orientation: u8,
}
impl Frame {
    fn cell(&self, p: Pos) -> Pos {
        self.to + oriented_local(p - self.from.lo, self.from.size(), self.orientation)
    }
    fn area(&self, b: Area) -> Area {
        Area::new(self.cell(b.lo), self.cell(b.hi))
    }
}
fn occurrence(part: &Part, index: usize) -> (Area, u8) {
    match index.checked_sub(1) {
        None => (part.source, 0),
        Some(i) => (part.copy_area(i), part.copies[i].orientation),
    }
}
fn turned(id: Id, tile: Option<&Arc<Tag>>, orientation: u8) -> Result<(Id, Option<Arc<Tag>>)> {
    let Some(tile) = tile else { return Ok((oriented_state(id, orientation), None)) };
    check_tile_move(tile)?;
    let mut data = Tag::clone(tile);
    if orientation & 4 != 0 {
        data = transformed_tile(data, Transform::MirrorX)?;
    }
    for _ in 0..orientation & 3 {
        data = transformed_tile(data, Transform::Rotate)?;
    }
    Ok((oriented_state(id, orientation), Some(Arc::new(data))))
}

/// Resize the same section in the source and every copy. The selection can run
/// through several bays, so this works in the axes of the one that was picked.
fn resize_section(
    w: &World,
    spec: &Resize,
    columns: &Columns,
    index: usize,
    picked: usize,
    out: &mut Resized,
) -> Result {
    let part = &w.parts[index];
    let (a, name, count) = (spec.axis, &part.name, part.copies.len());
    let (frame, basis) = occurrence(part, picked);
    let from = frame.intersection(spec.area);
    let length = spec.area.size()[a];
    if from.size()[a] != length {
        fail!("Select the span within a single bay along the resize axis.");
    }
    let mut to = from;
    if spec.center_linked && a != 1 && from != frame {
        to.lo[a] -= (spec.length - length) / 2;
    }
    to.hi[a] = to.lo[a] + spec.length - 1;
    if from.volume().max(to.volume()) * (1 + count) as f64 > MAX_CELLS {
        fail!("Resize fewer than eight million cells across the linked copies.");
    }
    out.area.lo[a] = to.lo[a];
    out.area.hi[a] = to.hi[a];
    if let Some(i) = source_part(w, spec.area).filter(|i| w.parts[*i].copies.is_empty()) {
        out.world.parts_mut()[i].source = out.area;
    }
    let inverse = if basis & 4 != 0 { basis } else { (4 - basis) & 3 };
    let template = Frame { from: frame, to: part.source.lo, orientation: inverse };
    for i in 0..=count {
        let (owner, orientation) = occurrence(part, i);
        let own = Frame { from: frame, to: owner.lo, orientation: compose_orientation(orientation, inverse) };
        let (previous, next) = (own.area(from), own.area(to));
        if owner.intersects(spec.area) && previous != owner.intersection(spec.area) {
            fail!(
                "The selection crosses different sections of {name}. Select the region in one occurrence \
                 to apply it to every copy."
            );
        }
        let mut extent = if previous == owner { next } else { owner };
        extent.include(next);
        if !extent.legal() || extent.volume() * count as f64 > 32_000_000.0 {
            fail!("The resized linked part would exceed the project limits.");
        }
        let blocked = |p: &Pos| !owner.has(*p) && (!w.get(*p).is_air() || w.intent.clears(*p));
        if extent != owner
            && let Some(p) = extent.cells().find(blocked)
        {
            fail!("Extending {name} would cover a neighbor at {}.", coords(p, ", "));
        }
        let offset = owner.lo - extent.lo;
        let resized = &mut out.world.parts_mut()[index];
        if i == 0 {
            resized.source = extent;
            resized.pivot_twice = part.pivot_twice.map(|pivot| pivot + 2 * offset);
        } else {
            let copy = &mut resized.copies[i - 1];
            copy.at = extent.lo;
            copy.overrides.iter_mut().for_each(|b| *b = b.moved(offset));
        }
        let mut affected = previous;
        affected.include(next);
        out.linked.push(affected);
        let exceptions: Vec<_> = match i.checked_sub(1) {
            Some(i) => part.copies[i].overrides.iter().map(|b| b.moved(owner.lo)).collect(),
            None => Vec::new(),
        };
        let kept = |p: Pos| exceptions.iter().any(|b| b.has(p));
        let origin = own.cell(from.lo);
        let step = own.cell(from.lo + along(a, 1)) - origin;
        let column = |p: Pos| (p - origin).dot(step);

        // Furnishings move once. Repeating one would copy its contents.
        if !w.entities.is_empty() {
            for object in out.world.entities_mut() {
                let Some(p) = entity_cell(object) else { continue };
                if !(extent.has(p) || previous.has(p)) || kept(p) {
                    continue;
                }
                if !owner.has(p) || next.has(p) && !previous.has(p) {
                    fail!("An existing object occupies {}.", coords(p, ", "));
                }
                if !previous.has(p) {
                    continue;
                }
                let Some(target) = columns.only(column(p)) else {
                    fail!("Keep the column with a furnishing at {} fixed.", coords(p, ", "));
                };
                let by = step * (to.lo[a] - from.lo[a] + target - column(p));
                if kept(p + by) {
                    fail!("A moved furnishing would enter a local exception.");
                }
                *object = shifted_entity(object, by)?;
            }
        }
        let world = &mut out.world;
        world.intent.mark(affected, false, "")?;
        for local in exceptions.iter().map(|b| b.intersection(affected)).filter(Area::valid) {
            out.preserved += 1;
            world.intent.append(&w.intent.clipped(local, Pos::ZERO))?;
        }
        for p in affected.cells().filter(|p| !kept(*p)) {
            if w.tile(p).is_some() && (!previous.has(p) || columns.only(column(p)).is_none()) {
                fail!("Keep the furnished block at {} fixed.", coords(p, ", "));
            }
            world.put(p, Id::AIR)?;
        }
        // Fill from the source alone. An exception stays where it is and never
        // becomes the pattern for a new column.
        let mut clears = Bits::new(next.volume() as usize);
        for target in to.cells() {
            let at = own.cell(target);
            if kept(at) {
                continue;
            }
            let mut cell = target;
            cell[a] = from.lo[a] + columns.source[(target[a] - to.lo[a]) as usize];
            let source = template.cell(cell);
            let id = w.get(source);
            if !id.is_air() {
                let (id, tile) = turned(id, w.tile(source), orientation)?;
                world.put_with(at, id, tile)?;
            } else if w.intent.clears(source) {
                clears.set(next.index(at), true);
            }
        }
        if clears.count() > 0 {
            let region = Region { name: String::new(), area: next, mask: Some(Arc::new(clears)) };
            world.intent.add(region);
        }
    }
    out.links
        .push(format!("{name} · Source and {}. Independent sections stay fixed.", copies(count as i64, "")));
    validate_parts(&out.world.parts)
}

struct Plain<'a> {
    spec: &'a Resize,
    columns: &'a Columns,
}
impl Plain<'_> {
    fn column(&self, p: Pos) -> i32 {
        p[self.spec.axis] - self.spec.area.lo[self.spec.axis]
    }
    fn shift(&self, by: i32) -> Pos {
        along(self.spec.axis, by)
    }
    fn area(&self, old: Area) -> Result<Area> {
        let (l, r) = (self.column(old.lo), self.column(old.hi));
        let (Some(first), Some(last)) = (self.columns.of(l).first(), self.columns.of(r).last()) else {
            fail!("A saved component would be cropped. Reduce the fixed ends or detach it.");
        };
        Ok(Area { lo: old.lo + self.shift(first - l), hi: old.hi + self.shift(last - r) })
    }
    /// A run of one-column profiles grows by adding profiles. Stretching each one
    /// would make them overlap. The result has only the new copies.
    fn profiles(&self, part: &mut Part, links: &mut Vec<String>) -> Result<Option<Part>> {
        let old = part.clone();
        let mut added = old.clone();
        added.copies.clear();
        let all: Vec<_> = old.occurrences().enumerate().collect();
        for (i, b) in all.into_iter().filter(|(_, b)| self.spec.area.contains(*b)) {
            let column = self.column(b.lo);
            let Some((first, more)) = self.columns.of(column).split_first() else {
                fail!("The edit removes a linked profile of {}. Keep it fixed or detach.", part.name);
            };
            let at = |target: &i32| b.lo + self.shift(target - column);
            let orientation = match i.checked_sub(1) {
                None => {
                    part.source = Area::sized(at(first), b.size());
                    added.source = part.source;
                    0
                }
                Some(i) => {
                    part.copies[i].at = at(first);
                    old.copies[i].orientation
                }
            };
            added.copies.extend(more.iter().map(|t| Copy { at: at(t), orientation, ..Copy::default() }));
        }
        part.copies.extend(added.copies.iter().cloned());
        links.push(format!(
            "{} · {} kept, {}",
            part.name,
            amount(old.copies.len() as i64, "link"),
            amount(added.copies.len() as i64, "new profile")
        ));
        Ok((!added.copies.is_empty()).then_some(added))
    }
    /// Move the boxes of a part along with its columns.
    fn part(&self, part: &mut Part, links: &mut Vec<String>) -> Result {
        let (area, a, detach) = (self.spec.area, self.spec.axis, self.spec.detach);
        let old = part.clone();
        let mut moved = false;
        for (i, b) in old.occurrences().enumerate().filter(|(_, b)| b.intersects(area)) {
            if !area.contains(b) {
                if !old.copies.is_empty() && !detach {
                    fail!(
                        "The selection cuts through {}. Include the complete part or detach links.",
                        part.name
                    );
                }
                continue;
            }
            if detach && i > 0 {
                continue;
            }
            let next = self.area(b)?;
            if i > 0 {
                let copy = &mut part.copies[i - 1];
                copy.at = next.lo;
                for exception in &mut copy.overrides {
                    *exception = self.area(exception.moved(b.lo))?.moved(-next.lo);
                }
            } else {
                part.source = next;
                if let Some(mut pivot) = old.pivot_twice {
                    let Some(column) = self.columns.of(self.column(b.lo) + pivot[a] / 2).first() else {
                        fail!("The pivot is in a removed column.");
                    };
                    pivot[a] = 2 * (area.lo[a] + column - next.lo[a]) + (pivot[a] & 1);
                    part.pivot_twice = Some(pivot);
                }
            }
            moved = true;
        }
        if detach {
            if !old.copies.is_empty() && old.occurrences().any(|b| b.intersects(area)) {
                let custom = old.copies.iter().filter(|c| !c.overrides.is_empty()).count();
                links.push(format!(
                    "Detach {} · {}, {}",
                    part.name,
                    amount(old.copies.len() as i64, "link"),
                    copies(custom as i64, "custom ")
                ));
                part.copies.clear();
            }
        } else if moved {
            for (before, now) in old.occurrences().zip(part.occurrences()).skip(1) {
                let expected = if before.intersects(area) { self.area(before)? } else { before };
                if now != expected {
                    fail!(
                        "The new span changes the spacing of {}. Keep its bays fixed or detach the \
                         relationships.",
                        part.name
                    );
                }
            }
        }
        Ok(())
    }
}

fn resize_plain(w: &World, spec: &Resize, columns: &Columns, out: &mut Resized) -> Result {
    let (a, area, next) = (spec.axis, spec.area, out.area);
    let map = Plain { spec, columns };
    let world = &mut out.world;
    let mut added = Vec::new();
    for part in world.parts_mut() {
        let thin = |b: Area| b.size()[a] == 1;
        if !spec.detach
            && !part.copies.is_empty()
            && area.contains(part.source)
            && part.occurrences().all(thin)
        {
            added.extend(map.profiles(part, &mut out.links)?);
        } else {
            map.part(part, &mut out.links)?;
        }
    }
    let own = source_part(w, area).unwrap_or_else(|| {
        let taken = |name: &str| world.parts.iter().any(|p| fold_name(&p.name) == fold_name(name));
        let mut n = 1;
        while taken(&format!("Span {n}")) {
            n += 1;
        }
        world.parts_mut().push(Part::new(&format!("Span {n}"), next));
        world.parts.len() - 1
    });
    validate_parts(&world.parts)?;

    // Block data can stop the resize. Look at it first, from the bottom up, so that the
    // blocks themselves need no order.
    let mut furnished = Vec::new();
    for (key, chunk) in w.sections_in(area) {
        let tiles = chunk.tiles.iter().map(|(i, tile)| (usize::from(*i), tile));
        let tiles =
            tiles.filter(|(i, _)| !chunk.at(*i).is_air()).map(|(i, tile)| (key * 16 + local(i), tile));
        furnished.extend(tiles.filter(|(p, _)| area.has(*p)));
    }
    furnished.sort_unstable_by_key(|(p, _)| reading_order(*p));
    for (p, tile) in furnished {
        check_tile_move(tile)?;
        if columns.only(map.column(p)).is_none() {
            fail!(
                "The changed columns contain a furnished block at {}. Keep this column fixed.",
                coords(p, ", ")
            );
        }
    }

    world.intent.mark(area, false, "")?;
    remove_entities(world, area);
    let whole = |key: Pos| area.contains(Area::of_section(key));
    for (key, _) in w.sections_in(area).into_iter().filter(|(key, _)| whole(*key)) {
        world.put_section(key, None)?;
    }
    let mut cells = Vec::new();
    w.visit(area, |p, id| cells.push((p, id)));
    cells.iter().filter(|(p, _)| !whole(section(*p))).try_for_each(|(p, _)| world.put(*p, Id::AIR))?;
    if !w.intent.is_empty() {
        for (target, source) in (0..).zip(&columns.source) {
            let mut slice = area;
            slice.lo[a] += source;
            slice.hi[a] = slice.lo[a];
            world.intent.append(&w.intent.clipped(slice, map.shift(target - source)))?;
        }
    }
    let mut blocked: Option<Pos> = None;
    let mut put = |world: &mut World, p: Pos, id: Id, tile: Option<Arc<Tag>>| {
        if !area.has(p) && (!w.get(p).is_air() || w.intent.clears(p)) {
            blocked = blocked.into_iter().chain([p]).min_by_key(|p| reading_order(*p));
        }
        world.put_with(p, id, tile)
    };
    for (p, id) in cells {
        let column = map.column(p);
        let targets = columns.of(column);
        let tile = w.tile(p).cloned();
        if spec.mode == Mode::Roof && targets.is_empty() {
            // A lower roof has fewer rows. Keep the slope closed.
            let share = f64::from(column) * f64::from(spec.length - 1) / f64::from(area.size()[a] - 1);
            let at = p + map.shift(share.round() as i32 - column);
            if world.get(at).is_air() {
                put(world, at, id, None)?;
            }
        }
        for target in targets {
            put(world, p + map.shift(target - column), id, tile.clone())?;
        }
    }
    if let Some(p) = blocked {
        fail!("A neighboring design occupies {}. Move it before extending.", coords(p, ", "));
    }
    for object in w.entities.iter().filter(|e| entity_inside(e, area)) {
        let Some(at) = entity_cell(object) else { fail!("Unlocatable object inside span.") };
        let Some(target) = columns.only(map.column(at)) else {
            fail!("A furnishing falls inside a repeated or removed column. Mark its location fixed.");
        };
        stamp_entities(world, std::slice::from_ref(object), map.shift(target - map.column(at)), false)?;
    }
    // New profiles copy the source, never an exception of the profile beside them.
    added.iter().try_for_each(|part| update_copies(world, part, false))?;

    let uid = world.parts[own].uid.clone();
    let inside = |p: &&Part| p.uid != uid && next.contains(p.source);
    let children: Vec<Tag> = world.parts.iter().filter(inside).map(|p| p.uid.as_str().into()).collect();
    let children = strata_core::nbt::List { element: Tag::TEXT, items: children };
    let record = Tag::map([
        ("Axis", (a as i32).into()),
        ("Start", columns.start.into()),
        ("End", columns.end.into()),
        ("Bay", spec.bay.into()),
        ("Mode", (spec.mode as i32).into()),
        ("Children", children.into()),
    ]);
    world.extensions_mut().entry(KEY.to_owned()).or_default().set(&uid, record);
    Ok(())
}

/// Whether the area covers only a section of a linked part. Then the dialog offers
/// to center the section, and starts on the axis that stays inside it.
pub fn is_linked_section(w: &World, area: Area) -> bool {
    first_section(w, area).is_some()
}
fn first_section(w: &World, area: Area) -> Option<Area> {
    let partial = |part: &&Part| {
        let covered = part.occurrences().all(|b| area.contains(b));
        !part.copies.is_empty() && !covered && part.occurrences().any(|b| b.intersects(area))
    };
    let part = w.parts.iter().find(partial)?;
    part.occurrences().find(|b| b.intersects(area)).map(|b| b.intersection(area))
}
fn saved(w: &World, area: Area) -> Option<&Tag> {
    w.extensions.get(KEY)?.get(&w.parts[source_part(w, area)?].uid)
}
/// What the dialog shows first for a selection.
pub fn opening(w: &World, area: Area) -> Resize {
    let size = area.size();
    let mut axis = if size.x >= size.z { 0 } else { 2 };
    if first_section(w, area).is_some_and(|section| section.size()[axis] != size[axis]) {
        axis = 2 - axis;
    }
    if let Some(record) = saved(w, area) {
        axis = record.int("Axis", axis as i32).clamp(0, 2) as usize;
    }
    let mut spec = Resize { area, ..Resize::default() };
    spec.choose_axis(w, axis);
    spec
}
impl Resize {
    /// Whether there is anything to apply.
    pub fn changes(&self) -> bool {
        self.detach || self.length != self.area.size()[self.axis]
    }
    /// Start again on another axis, with the fields saved for this part if there are
    /// any. The method stays unless one was saved.
    pub fn choose_axis(&mut self, w: &World, axis: usize) {
        let length = self.area.size()[axis];
        let ends = match length {
            _ if axis != 1 && is_linked_section(w, self.area) => (length - 1) / 2,
            1 | 2 => 0,
            _ => 1,
        };
        (self.axis, self.length) = (axis, length);
        (self.start, self.end, self.bay) = (ends, ends, (length - 2 * ends).clamp(1, 3));
        if let Some(record) = saved(w, self.area).filter(|r| r.int("Axis", 0) == axis as i32) {
            self.start = record.int("Start", 0).clamp(0, LONGEST);
            self.end = record.int("End", 0).clamp(0, LONGEST);
            self.bay = record.int("Bay", 0).clamp(1, LONGEST);
            self.mode = Mode::ALL[record.int("Mode", 0).clamp(0, 2) as usize];
        }
    }
    /// A roof ridge only goes up and down, so that method changes the axis too.
    pub fn choose_mode(&mut self, w: &World, mode: Mode) {
        if mode == Mode::Roof && self.axis != 1 {
            self.choose_axis(w, 1);
        }
        self.mode = mode;
    }
    /// Mark the columns between two picked ones as the middle, one bay wide.
    pub fn mark_middle(&mut self, first: i32, last: i32) {
        let length = self.area.size()[self.axis];
        if self.length == length && self.mode != Mode::Roof {
            self.start = first.min(last);
            self.end = length - 1 - first.max(last);
            self.bay = (last - first).abs() + 1;
        }
    }
}
/// The length after dragging the handle by `drag` pixels, when one block along the
/// axis is `block` pixels on screen. None when the axis is seen from its end.
pub fn dragged_length(length: i32, drag: glam::DVec2, block: glam::DVec2) -> Option<i32> {
    let scale = block.length_squared();
    (scale > 0.25).then(|| (length + (drag.dot(block) / scale).round() as i32).clamp(1, LONGEST))
}
