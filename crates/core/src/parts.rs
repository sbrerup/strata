//! Named parts and their linked copies. Every copy is made of real blocks that can
//! be exported on their own. Copies follow the source only when the builder says so.

use crate::block::{Transform, transform_state};
use crate::connect::auto_connects;
use crate::objects::{
    capture_entities, check_tile_move, delivery_bounds, entity_inside, shifted_entity, stamp_entities,
    transform_entities, transformed_tile,
};
use crate::pattern::{Stamp, transformed_position};
use crate::world::Chunk;
use crate::{
    Area, Clip, DIRS, Id, Pos, Result, Tag, World, coords, fail, legal, offset, reading_order, section,
};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::collections::HashSet;
use std::sync::Arc;

pub fn new_uid() -> String {
    uuid::Uuid::new_v4().to_string()
}
/// "123e4567-e89b-12d3-a456-426614174000", also in braces.
pub fn is_uid(s: &str) -> bool {
    let bare = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(s);
    bare.len() == 36 && uuid::Uuid::try_parse(bare).is_ok_and(|u| !u.is_nil())
}
/// Names that differ only in case are the same name.
pub fn fold_name(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).map(|c| if c == 'ς' { 'σ' } else { c }).collect()
}
/// Name lengths are counted the way Minecraft and older projects count them.
pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}
pub fn take_utf16(s: &str, limit: usize) -> &str {
    let mut used = 0;
    let end = s.char_indices().find(|(_, c)| {
        used += c.len_utf16();
        used > limit
    });
    end.map_or(s, |(i, _)| &s[..i])
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Copy {
    pub at: Pos,
    /// Turns and mirror relative to the source, 0 to 7.
    pub orientation: u8,
    /// Regions of this copy that a refresh leaves alone, in its own cells.
    pub overrides: Vec<Area>,
    /// Set once something refers to this copy, such as a comment.
    pub uid: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub source: Area,
    pub copies: Vec<Copy>,
    pub uid: String,
    /// In half cells from the lower corner. Unset follows the center when resized.
    pub pivot_twice: Option<Pos>,
    pub basis: u8,
}
impl Part {
    pub fn new(name: &str, source: Area) -> Self {
        Self {
            name: name.to_owned(),
            source,
            copies: Vec::new(),
            uid: new_uid(),
            pivot_twice: None,
            basis: 0,
        }
    }
    pub fn pivot(&self) -> Pos {
        self.pivot_twice.unwrap_or(self.source.size() - 1)
    }
    /// The box of one copy.
    pub fn copy_area(&self, index: usize) -> Area {
        let copy = &self.copies[index];
        let size = self.source.size();
        Area::sized(copy.at, if copy.orientation & 1 == 1 { Pos::new(size.z, size.y, size.x) } else { size })
    }
    /// The source, then each copy.
    pub fn occurrences(&self) -> impl Iterator<Item = Area> + '_ {
        std::iter::once(self.source).chain((0..self.copies.len()).map(|i| self.copy_area(i)))
    }
    pub fn moved(&self, by: Pos) -> Self {
        let mut part = self.clone();
        part.source = part.source.moved(by);
        part.copies.iter_mut().for_each(|c| c.at += by);
        part
    }
    pub fn detach(&mut self, index: usize) {
        self.copies.remove(index);
    }
}

/// A mirror about X, then 0 to 3 clockwise turns. `after` follows `before`.
pub fn compose_orientation(after: u8, before: u8) -> u8 {
    let (a, b) = ((after & 3) as i8, (before & 3) as i8);
    let turns = if after & 4 != 0 { a - b } else { a + b };
    ((after ^ before) & 4) | ((turns + 4) & 3) as u8
}
pub fn oriented_local(mut p: Pos, mut size: Pos, orientation: u8) -> Pos {
    if orientation & 4 != 0 {
        p.x = size.x - 1 - p.x;
    }
    for _ in 0..orientation & 3 {
        p = transformed_position(p, size, Transform::Rotate);
        size = Pos::new(size.z, size.y, size.x);
    }
    p
}
fn steps(orientation: u8) -> impl Iterator<Item = Transform> {
    let mirror = (orientation & 4 != 0).then_some(Transform::MirrorX);
    mirror.into_iter().chain(std::iter::repeat_n(Transform::Rotate, (orientation & 3).into()))
}
pub fn oriented_state(id: Id, orientation: u8) -> Id {
    if id.is_air() { id } else { steps(orientation).fold(id, transform_state) }
}

/// The part whose source is exactly this box.
pub fn source_part(w: &World, source: Area) -> Option<usize> {
    w.parts.iter().position(|p| p.source == source)
}
/// Everything that can be selected, including empty parts.
pub fn selection_bounds(w: &World) -> Area {
    let mut b = delivery_bounds(w);
    w.parts.iter().flat_map(Part::occurrences).for_each(|area| b.include(area));
    b
}
fn check_destination(w: &World, from: Area, to: Area) -> Result {
    if !to.legal() {
        fail!("The part would leave the project limits.");
    }
    let mut taken: Option<Pos> = None;
    w.visit(to, |p, _| {
        if !from.has(p) && taken.is_none_or(|q| reading_order(p) < reading_order(q)) {
            taken = Some(p);
        }
    });
    match taken {
        Some(p) => fail!(
            "A linked region would cover existing blocks at {}. Move to empty space or detach the copy first.",
            coords(p, ", ")
        ),
        None => Ok(()),
    }
}

pub fn validate_parts(parts: &[Part]) -> Result {
    if parts.len() > 1024 {
        fail!("A project can have up to 1,024 named parts");
    }
    let (mut names, mut ids) = (HashSet::new(), HashSet::new());
    let mut linked: Vec<Area> = Vec::new();
    for part in parts {
        let key = fold_name(part.name.trim());
        if key.is_empty() || utf16_len(&part.name) > 80 || !names.insert(key) {
            fail!("Choose a unique part name of 1–80 characters");
        }
        if !is_uid(&part.uid) || !ids.insert(part.uid.as_str()) {
            fail!("Invalid or duplicate part identifier");
        }
        if part.basis > 7 {
            fail!("Invalid part orientation");
        }
        if !part.source.valid() || !part.source.legal() {
            fail!("Part bounds are outside the project limits");
        }
        if !Area::new(Pos::ZERO, 2 * (part.source.size() - 1)).has(part.pivot()) {
            fail!("The pivot must lie within its part.");
        }
        let mut copy_ids = HashSet::new();
        if part.copies.iter().flat_map(|c| &c.uid).any(|id| !is_uid(id) || !copy_ids.insert(id)) {
            fail!("Invalid copy identifier");
        }
        if part.copies.iter().any(|c| c.orientation > 7) {
            fail!("Invalid copy orientation");
        }
        // Before anything adds a size to these positions.
        if part.copies.iter().any(|c| !legal(c.at)) {
            fail!("A linked copy is outside the project limits");
        }
        for (i, copy) in part.copies.iter().enumerate() {
            if copy.overrides.len() > 1024 {
                fail!("Invalid copy exceptions");
            }
            let bounds = Area::sized(Pos::ZERO, part.copy_area(i).size());
            if copy.overrides.iter().any(|b| !b.valid() || !bounds.contains(*b)) {
                fail!("Protected region is outside the copy");
            }
        }
        if part.copies.is_empty() {
            continue; // Named selections may contain other parts.
        }
        if part.copies.len() > 1024
            || linked.len() + part.copies.len() + 1 > 4096
            || part.source.volume() * part.copies.len() as f64 > 32_000_000.0
        {
            fail!("Use fewer linked copies or a smaller source");
        }
        for b in part.occurrences() {
            if !b.legal() {
                fail!("A linked copy is outside the project limits");
            }
            if linked.iter().any(|other| b.intersects(*other)) {
                fail!("Linked parts and their copies cannot overlap. Change the gap or detach a copy.");
            }
            linked.push(b);
        }
    }
    Ok(())
}

/// Move the frames of every part and copy that lies inside the area.
pub fn move_parts(w: &mut World, area: Area, by: Pos) -> Result {
    let mut parts = Vec::clone(&w.parts);
    for part in &mut parts {
        let areas: Vec<_> = part.occurrences().collect();
        for (i, b) in areas.into_iter().enumerate().filter(|(_, b)| area.contains(*b)) {
            if !part.copies.is_empty() {
                check_destination(w, area, b.moved(by))?;
            }
            if i == 0 { part.source = b.moved(by) } else { part.copies[i - 1].at += by }
        }
    }
    validate_parts(&parts)?;
    if parts != *w.parts {
        w.parts = Arc::new(parts);
    }
    Ok(())
}
/// How far a turn about the part's own pivot moves its box.
pub fn transform_offset(w: &World, area: Area, t: Transform, part: Option<usize>) -> Result<Pos> {
    let Some(part) = part.and_then(|i| w.parts.get(i)).filter(|p| p.pivot_twice.is_some()) else {
        return Ok(Pos::ZERO);
    };
    let delta = part.pivot() - transformed_position(part.pivot(), 2 * area.size() - 1, t);
    if delta.x % 2 != 0 || delta.z % 2 != 0 {
        fail!("Move the pivot onto a block center or a grid corner before rotating.");
    }
    Ok(delta / 2)
}
/// Turn the frames of every part and copy that lies inside the area.
pub fn transform_parts(w: &mut World, area: Area, t: Transform, by: Pos) -> Result {
    let shift = |p| area.lo + by + transformed_position(p - area.lo, area.size(), t);
    let turn = match t {
        Transform::Rotate => 1,
        Transform::MirrorX => 4,
        Transform::MirrorZ => 6,
    };
    let inverse = if turn == 1 { 3 } else { turn };
    let mut parts = Vec::clone(&w.parts);
    for part in &mut parts {
        let original = part.clone();
        let source_turns = area.contains(original.source);
        for (i, b) in original.occurrences().enumerate() {
            let turns = area.contains(b);
            if turns {
                let next = Area::new(shift(b.lo), shift(b.hi));
                if !original.copies.is_empty() {
                    check_destination(w, area, next)?;
                }
                if i == 0 {
                    part.source = next;
                    part.basis = compose_orientation(turn, original.basis);
                    if part.pivot_twice.is_some() {
                        let frame = 2 * b.size() - 1;
                        part.pivot_twice = Some(transformed_position(original.pivot(), frame, t));
                    }
                } else {
                    let copy = &mut part.copies[i - 1];
                    copy.at = next.lo;
                    for region in &mut copy.overrides {
                        let corner = |p| oriented_local(p, b.size(), turn);
                        *region = Area::new(corner(region.lo), corner(region.hi));
                    }
                }
            }
            if i > 0 && (turns || source_turns) {
                // Measure each copy against the new source frame. Turning the
                // source alone must leave the other copies in place.
                let before = original.copies[i - 1].orientation;
                let relative = compose_orientation(before, if source_turns { inverse } else { 0 });
                part.copies[i - 1].orientation = compose_orientation(if turns { turn } else { 0 }, relative);
            }
        }
    }
    validate_parts(&parts)?;
    if parts != *w.parts {
        w.parts = Arc::new(parts);
    }
    Ok(())
}

pub struct StackLayout {
    pub extent: Area,
    pub copies: Vec<Pos>,
}
/// Where copies land when a box repeats along one of the six directions.
pub fn stack_layout(source: Area, direction: usize, count: usize, gap: i32) -> Result<StackLayout> {
    let known = source.valid() && source.legal() && direction < 6;
    if !known || !(1..=1024).contains(&count) || !(0..=10_000).contains(&gap) {
        fail!("Invalid stack parameters");
    }
    let step = DIRS[direction] * (source.size() + gap);
    let last = step.as_i64vec3() * count as i64;
    if last.abs().max_element() > 60_000_000 || !source.moved(last.as_ivec3()).legal() {
        fail!("Copies exceed coordinate limits");
    }
    let mut extent = source;
    extent.include(source.moved(last.as_ivec3()));
    Ok(StackLayout { extent, copies: (1..=count as i32).map(|i| source.lo + i * step).collect() })
}
/// Repeat a region, linked under a name if one is given.
pub fn stack_copies(
    w: &mut World,
    source: Area,
    direction: usize,
    count: usize,
    gap: i32,
    link: Option<&str>,
) -> Result {
    let layout = stack_layout(source, direction, count, gap)?;
    if source.volume() > 32_000_000.0 && w.count > 8_000_000 {
        fail!("Stack a smaller region");
    }
    let clip = Clip::copy(w, source, false)?;
    if clip.world.count == 0 {
        fail!("Select some blocks to repeat");
    }
    if clip.world.count * count as i64 > 32_000_000 {
        fail!("Stack fewer than 32 million blocks");
    }
    if let Some(name) = link.filter(|name| !name.is_empty()) {
        let index = source_part(w, source).unwrap_or_else(|| {
            w.parts_mut().push(Part::new(name.trim(), source));
            w.parts.len() - 1
        });
        let copies = layout.copies.iter().map(|at| Copy { at: *at, ..Copy::default() });
        w.parts_mut()[index].copies.extend(copies);
        validate_parts(&w.parts)?;
        // A linked copy owns its whole box, holes included. Never let existing
        // scenery become part of a later refresh.
        let mut taken = false;
        layout.copies.iter().for_each(|at| w.visit(Area::sized(*at, clip.size), |_, _| taken = true));
        if taken {
            fail!(
                "A linked copy would overlap existing blocks. Adjust the spacing or use an unlinked stack."
            );
        }
    }
    for at in &layout.copies {
        clip.stamp(w, *at, Stamp::default())?;
    }
    w.selection = Some(layout.extent);
    Ok(())
}

/// Neighbor-dependent arms may differ between otherwise matching copies.
pub fn matches_copy_state(actual: Id, expected: Id, auto_join: bool) -> bool {
    if actual == expected {
        return true;
    }
    if !auto_join || !auto_connects(actual) || !auto_connects(expected) || actual.base() != expected.base() {
        return false;
    }
    let arm = |k: &str| matches!(k, "north" | "south" | "east" | "west" | "up");
    let fixed = |id: Id| id.props().iter().filter(|(k, _)| !arm(k)).collect::<Vec<_>>();
    fixed(actual) == fixed(expected)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartChanges {
    pub added: usize,
    pub replaced: usize,
    pub removed: usize,
    pub objects: usize,
    pub per_copy: Vec<usize>,
    /// The first places that differ, for highlighting.
    pub sample: Vec<Pos>,
}
impl PartChanges {
    pub fn total(&self) -> usize {
        self.added + self.replaced + self.removed + self.objects
    }
}
struct Difference {
    at: Pos,
    before: Id,
    after: Id,
    tile: Option<Arc<Tag>>,
    /// Whether the empty cell needs a new clear instruction, and which.
    clear: Option<bool>,
}
fn same_data(a: Option<&Arc<Tag>>, b: Option<&Arc<Tag>>) -> bool {
    let unplaced = |t: &Tag| {
        let mut t = t.clone();
        ["x", "y", "z"].iter().for_each(|k| drop(t.remove(k)));
        t
    };
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || unplaced(a) == unplaced(b),
        _ => false,
    }
}
/// Reads neighboring cells without looking their section up again.
struct Reader<'a> {
    w: &'a World,
    key: Pos,
    chunk: Option<&'a Arc<Chunk>>,
}
impl<'a> Reader<'a> {
    fn new(w: &'a World) -> Self {
        Self { w, key: Pos::ZERO, chunk: w.chunks.get(&Pos::ZERO) }
    }
    fn get(&mut self, p: Pos) -> Id {
        if section(p) != self.key {
            self.key = section(p);
            self.chunk = self.w.chunks.get(&self.key);
        }
        self.chunk.map_or(Id::AIR, |c| c.at(offset(p)))
    }
}
/// The cells of one copy that differ, for one layer of the source. Preview and apply
/// walk the same cells. All source and copy boxes are disjoint.
fn differences(w: &World, part: &Part, copy: usize, layer: i32, auto_join: bool) -> Result<Vec<Difference>> {
    let mut found = Vec::new();
    let (target, size) = (&part.copies[copy], part.source.size());
    let mut cells = part.source;
    (cells.lo.y, cells.hi.y) = (layer, layer);
    let there = part.copy_area(copy);
    let regions = w.intent.regions.iter().filter(|r| r.area.intersects(cells) || r.area.intersects(there));
    let regions: Vec<_> = regions.collect();
    let clears = |p| regions.iter().any(|r| r.covers(p));
    let (mut from, mut to) = (Reader::new(w), Reader::new(w));
    let mut turned: FxHashMap<Id, Id> = FxHashMap::default();
    for src in cells.cells() {
        let local = oriented_local(src - part.source.lo, size, target.orientation);
        if target.overrides.iter().any(|b| b.has(local)) {
            continue;
        }
        let at = target.at + local;
        let (before, mut after) = (to.get(at), from.get(src));
        if before.is_air() && after.is_air() && regions.is_empty() {
            continue;
        }
        let mut tile = if after.is_air() { None } else { w.tile(src).cloned() };
        if target.orientation != 0 && !after.is_air() {
            after = *turned.entry(after).or_insert_with(|| oriented_state(after, target.orientation));
        }
        if let Some(data) = &mut tile {
            check_tile_move(data)?;
            if target.orientation != 0 {
                *data = Arc::new(steps(target.orientation).try_fold(Tag::clone(data), transformed_tile)?);
            }
        }
        let clear = Some(clears(src)).filter(|clear| after.is_air() && *clear != clears(at));
        if !matches_copy_state(before, after, auto_join)
            || (!after.is_air() && !same_data(tile.as_ref(), w.tile(at)))
            || clear.is_some()
        {
            found.push(Difference { at, before, after, tile, clear });
        }
    }
    Ok(found)
}
/// Every layer of every copy, the unit of work for a comparison.
fn layers(part: &Part) -> Vec<(usize, i32)> {
    let heights = part.source.lo.y..=part.source.hi.y;
    (0..part.copies.len()).flat_map(|copy| heights.clone().map(move |y| (copy, y))).collect()
}
struct ObjectDifference {
    copy: usize,
    area: Area,
    expected: Vec<Tag>,
    count: usize,
}
fn object_differences(w: &World, part: &Part) -> Result<Vec<ObjectDifference>> {
    let mut found = Vec::new();
    if w.entities.is_empty() {
        return Ok(found);
    }
    let signatures = |objects: &[Tag]| {
        let mut all: Vec<_> = objects
            .iter()
            .map(|e| {
                let mut e = e.clone();
                ["UUID", "uuid", "UUIDMost", "UUIDLeast"].iter().for_each(|k| drop(e.remove(k)));
                crate::nbt::encode(&e).unwrap_or_default()
            })
            .collect();
        all.sort_unstable();
        all
    };
    let source = capture_entities(w, part.source)?;
    for (copy, target) in part.copies.iter().enumerate() {
        let area = part.copy_area(copy);
        let (mut expected, mut size) = (source.clone(), part.source.size());
        for t in steps(target.orientation) {
            expected = transform_entities(&expected, size, t)?;
            if t == Transform::Rotate {
                size = Pos::new(size.z, size.y, size.x);
            }
        }
        let mut original = capture_entities(w, area)?;
        let kept = |e: &Tag| !target.overrides.iter().any(|b| entity_inside(e, *b));
        expected.retain(kept);
        original.retain(kept);
        if signatures(&original) != signatures(&expected) {
            let count = original.len().max(expected.len());
            found.push(ObjectDifference { copy, area, expected, count });
        }
    }
    Ok(found)
}
/// What a refresh of the copies would change.
pub fn compare_copies(w: &World, part: &Part, auto_join: bool) -> Result<PartChanges> {
    let mut result = PartChanges { per_copy: vec![0; part.copies.len()], ..PartChanges::default() };
    let layers = layers(part);
    let review = |(copy, y): &(usize, i32)| {
        let mut layer = PartChanges::default();
        let found = differences(w, part, *copy, *y, auto_join)?;
        for d in &found {
            *match (d.before.is_air(), d.after.is_air()) {
                (true, false) => &mut layer.added,
                (false, true) => &mut layer.removed,
                _ => &mut layer.replaced,
            } += 1;
        }
        layer.sample = found.iter().take(256).map(|d| d.at).collect();
        Ok((*copy, layer))
    };
    for (copy, layer) in layers.par_iter().map(review).collect::<Result<Vec<_>>>()? {
        result.per_copy[copy] += layer.total();
        result.added += layer.added;
        result.removed += layer.removed;
        result.replaced += layer.replaced;
        let room = 256 - result.sample.len();
        result.sample.extend(layer.sample.into_iter().take(room));
    }
    for d in object_differences(w, part)? {
        result.objects += d.count;
        result.per_copy[d.copy] += d.count;
        result.sample.push(d.area.lo);
        result.sample.truncate(256);
    }
    Ok(result)
}
/// Bring every copy up to date with its source. Run inside an edit.
pub fn update_copies(w: &mut World, part: &Part, auto_join: bool) -> Result {
    let mut marks = vec![[Vec::new(), Vec::new()]; part.copies.len()];
    // Linked boxes never overlap, so a finished batch cannot change what the next one reads.
    for batch in layers(part).chunks(256) {
        let find = |(copy, y): &(usize, i32)| differences(w, part, *copy, *y, auto_join);
        let found = batch.par_iter().map(find).collect::<Result<Vec<_>>>()?;
        let found =
            batch.iter().zip(found).flat_map(|((copy, _), found)| found.into_iter().map(|d| (*copy, d)));
        for (copy, d) in found {
            if d.before == d.after && d.tile.is_none() {
                w.put(d.at, Id::AIR)?; // Drops data that the source does not have.
            }
            w.put_with(d.at, d.after, d.tile)?;
            if let Some(clear) = d.clear {
                marks[copy][usize::from(clear)].push(d.at);
            }
        }
    }
    for [keep, clear] in &marks {
        w.intent.mark_cells(keep, false)?;
        w.intent.mark_cells(clear, true)?;
    }
    for d in object_differences(w, part)? {
        let overrides = &part.copies[d.copy].overrides;
        let kept = |e: &Tag| {
            let local = shifted_entity(e, -d.area.lo);
            local.is_ok_and(|e| overrides.iter().any(|b| entity_inside(&e, *b)))
        };
        w.entities_mut().retain(|e| !entity_inside(e, d.area) || kept(e));
        stamp_entities(w, &d.expected, d.area.lo, true)?;
    }
    Ok(())
}

pub(crate) fn corner_tag(p: Pos) -> Tag {
    Tag::map([("x", p.x.into()), ("y", p.y.into()), ("z", p.z.into())])
}
pub(crate) fn corner(t: Option<&Tag>) -> Result<Pos> {
    let axis = |k| match t.and_then(|t| t.get(k)) {
        Some(Tag::Int(n)) => Ok(*n),
        _ => fail!("Missing part coordinate"),
    };
    Ok(Pos::new(axis("x")?, axis("y")?, axis("z")?))
}
/// Add the fields that a saved part and its "Copies" entries carry beyond their positions.
pub fn write_part_fields(entry: &mut Tag, part: &Part) {
    entry.set("UID", part.uid.as_str()).set("Basis", i32::from(part.basis));
    if let Some(pivot) = part.pivot_twice {
        entry.set("LocalPivot2", corner_tag(pivot));
    }
    let saved = entry.get_mut("Copies").and_then(Tag::items_mut);
    for (copy, tag) in part.copies.iter().zip(saved.into_iter().flatten()) {
        if let Some(uid) = &copy.uid {
            tag.set("UID", uid.as_str());
        }
        if copy.orientation != 0 {
            tag.set("Orientation", i32::from(copy.orientation));
        }
        if !copy.overrides.is_empty() {
            let area = |b: &Area| Tag::map([("Lo", corner_tag(b.lo)), ("Hi", corner_tag(b.hi))]);
            tag.set("Exceptions", Tag::list(copy.overrides.iter().map(area).collect()));
        }
    }
}
/// Read them back into a part whose copies already have positions.
pub fn read_part_fields(entry: &Tag, part: &mut Part) -> Result {
    let orientation = |t: &Tag, key, error| match u8::try_from(t.int(key, 0)) {
        Ok(o) => Ok(o),
        Err(_) => fail!("{error}"),
    };
    if entry.has("UID") {
        part.uid = entry.text("UID").to_owned();
    }
    part.basis = orientation(entry, "Basis", "Invalid part orientation")?;
    if entry.has("LocalPivot2") {
        part.pivot_twice = Some(corner(entry.get("LocalPivot2"))?);
    }
    for (copy, tag) in part.copies.iter_mut().zip(entry.list_of("Copies")) {
        copy.uid = tag.has("UID").then(|| tag.text("UID").to_owned());
        copy.orientation = orientation(tag, "Orientation", "Invalid copy orientation")?;
        let areas = tag.list_of("Exceptions");
        if areas.len() > 1024 {
            fail!("Too many protected regions in a copy");
        }
        for area in areas {
            copy.overrides.push(Area::new(corner(area.get("Lo"))?, corner(area.get("Hi"))?));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    #[test]
    fn orientations_compose_like_positions() {
        let size = Pos::new(3, 1, 2);
        for before in 0..8 {
            for after in 0..8 {
                for p in Area::sized(Pos::ZERO, size).cells() {
                    let turned = if before & 1 == 1 { Pos::new(2, 1, 3) } else { size };
                    let twice = oriented_local(oriented_local(p, size, before), turned, after);
                    assert_eq!(twice, oriented_local(p, size, compose_orientation(after, before)));
                }
            }
        }
    }
    #[test]
    fn copies_refresh_only_what_differs() {
        let mut w = World::default();
        for x in 0..3 {
            w.put(Pos::new(x, 0, 0), block("oak_stairs[facing=east]")).unwrap();
        }
        let source = Area::new(Pos::ZERO, Pos::new(2, 1, 1));
        w.edit("Stack", |w| stack_copies(w, source, 0, 2, 1, Some("Row"))).unwrap();
        assert_eq!((w.count, w.parts[0].copies[1].at), (9, Pos::new(8, 0, 0)));
        w.edit("Turn", |w| {
            let area = w.parts[0].copy_area(1);
            let mut p = crate::Pattern::copy(w, area, false)?;
            p.transform(Transform::Rotate)?;
            area.cells().try_for_each(|q| w.put(q, Id::AIR))?;
            transform_parts(w, area, Transform::Rotate, Pos::ZERO)?;
            p.stamp(w, area.lo, Stamp::default())
        })
        .unwrap();
        assert_eq!(w.parts[0].copies[1].orientation, 1);
        assert_eq!(compare_copies(&w, &w.parts[0], true).unwrap().total(), 0);
        w.put(Pos::ZERO, block("stone")).unwrap();
        w.parts_mut()[0].copies[0].overrides = vec![Area::at(Pos::ZERO)];
        let part = w.parts[0].clone();
        assert_eq!(compare_copies(&w, &part, true).unwrap().per_copy, [0, 1]);
        update_copies(&mut w, &part, true).unwrap();
        assert_eq!(w.get(Pos::new(4, 0, 0)), block("oak_stairs[facing=east]"));
        assert_eq!(compare_copies(&w, &part, true).unwrap().total(), 0);
        let blocked = w.edit("Again", |w| stack_copies(w, source, 0, 1, 1, Some("Row")));
        assert!(blocked.unwrap_err().0.contains("cannot overlap"));
        assert_eq!(w.parts[0].copies.len(), 2);
    }
    #[test]
    fn saved_fields() {
        let mut part = Part::new("Tower", Area::new(Pos::ZERO, Pos::ONE));
        part.pivot_twice = Some(Pos::ZERO);
        part.copies = vec![Copy {
            at: Pos::new(5, 0, 0),
            orientation: 6,
            overrides: vec![Area::at(Pos::X)],
            uid: Some(new_uid()),
        }];
        let mut entry = Tag::map([("Copies", Tag::list(vec![Tag::default()]))]);
        write_part_fields(&mut entry, &part);
        let mut read = Part::new("Tower", part.source);
        read.copies = vec![Copy { at: Pos::new(5, 0, 0), ..Copy::default() }];
        read_part_fields(&entry, &mut read).unwrap();
        assert_eq!(read, part);
        assert_eq!(take_utf16("a🏠b", 2), "a");
    }
    /// The old suite for turned copies, exceptions, identity and saving.
    #[test]
    fn components() {
        let size = Pos::new(4, 2, 3);
        let stair = block("oak_stairs[facing=north,half=bottom,shape=outer_left]");
        for (a, b) in (0..64).map(|n| (n / 8, n % 8)) {
            let twice = oriented_state(oriented_state(stair, b), a);
            assert_eq!(twice, oriented_state(stair, compose_orientation(a, b)));
        }
        let mut w = World::default();
        let mut wing = Part::new("Wing", Area::sized(Pos::ZERO, size));
        let copy = |x, orientation| Copy { at: Pos::new(x, 0, 0), orientation, ..Copy::default() };
        wing.copies = vec![copy(10, 1), copy(20, 4), copy(30, 7)];
        wing.copies[0].overrides.push(Area::at(Pos::ZERO));
        wing.pivot_twice = Some(Pos::new(2, 0, 2));
        w.parts_mut().push(wing.clone());
        w.put(Pos::ZERO, stair).unwrap();
        w.put(Pos::new(10, 0, 0), block("gold_block")).unwrap();
        w.intent.mark(Area::at(Pos::ONE), true, "Niche").unwrap();
        let changes = compare_copies(&w, &wing, true).unwrap();
        assert_eq!((changes.total(), &changes.per_copy[..]), (6, &[2, 2, 2][..]));
        w.edit("Review", |w| update_copies(w, &wing, true)).unwrap();
        assert_eq!(w.get(Pos::new(10, 0, 0)), block("gold_block"));
        assert_eq!(compare_copies(&w, &wing, true).unwrap().total(), 0);
        assert_eq!(w.get(Pos::new(12, 0, 0)), oriented_state(stair, 1));
        w.undo();
        assert_eq!((w.count, w.intent.regions.len()), (2, 1));
        w.redo();
        w.extensions_mut().insert("Example".into(), Tag::map([("Value", 37.into())]));
        let bytes = crate::format::project_bytes(&w).unwrap();
        let reopened = crate::format::load_project(&bytes).unwrap();
        assert!(reopened.parts == w.parts && reopened.intent == w.intent);
        assert_eq!(reopened.extensions, w.extensions);
        let mut clip = Clip::copy(&reopened, selection_bounds(&reopened), true).unwrap();
        clip.transform(Transform::MirrorZ).unwrap();
        clip.transform(Transform::Rotate).unwrap();
        let mut scene = World::default();
        clip.stamp(&mut scene, Pos::new(-25, 61, 0), Stamp::default()).unwrap();
        assert_eq!(scene.parts[0].uid, wing.uid);
        assert_eq!(compare_copies(&scene, &scene.parts[0], true).unwrap().total(), 0);
        clip.stamp(&mut scene, Pos::new(75, 61, 0), Stamp::default()).unwrap();
        assert_eq!((scene.parts.len(), scene.parts[1].name.as_str()), (2, "Wing 2"));
        assert_ne!(scene.parts[0].uid, scene.parts[1].uid);
        wing.detach(0);
        assert_eq!((wing.copies[0].orientation, wing.copies[0].overrides.len()), (4, 0));
    }
    #[test]
    fn copies_far_away() {
        let mut part = Part::new("Far", Area::new(Pos::ZERO, Pos::ONE));
        for x in [i32::MAX, i32::MIN, 30_000_000] {
            part.copies = vec![Copy { at: Pos::new(x, 0, 0), ..Copy::default() }];
            part.copies[0].overrides.push(Area::at(Pos::ZERO));
            let refused = validate_parts(std::slice::from_ref(&part)).unwrap_err();
            assert_eq!(refused.0, "A linked copy is outside the project limits");
        }
    }
    #[test]
    fn stacks_in_six_directions() {
        for (axis, step) in DIRS.into_iter().enumerate() {
            let mut w = World::default();
            for i in 0..5 {
                w.put(step.abs() * i, block("stone")).unwrap();
            }
            let source = w.bounds();
            w.put(step * 21, block("gold_block")).unwrap();
            w.edit("Stack", |w| stack_copies(w, source, axis, 3, 0, None)).unwrap();
            let all = w.selection.unwrap();
            assert!(all.volume() == 20.0 && all.has(source.lo + step * 15) && !all.has(step * 21));
            w.undo();
            assert_eq!((w.count, w.get(step * 21)), (6, block("gold_block")));
            w.redo();
            assert_eq!(w.count, 21);
        }
        let edge = Area::new(Pos::new(29_999_999, 0, 0), Pos::new(30_000_000, 0, 0));
        assert!(stack_layout(edge, 0, 1, 0).is_err() && stack_layout(edge, 1, 1, 0).is_ok());
    }
    #[test]
    fn twelve_bays() {
        let (stone, gold) = (block("stone"), block("gold_block"));
        let source = Area::new(Pos::new(-1, 0, 0), Pos::new(1, 2, 0));
        let mut w = World::default();
        source.cells().filter(|p| *p != Pos::Y).for_each(|p| w.put(p, stone).unwrap());
        w.edit("Link", |w| stack_copies(w, source, 0, 11, 1, Some("Bay"))).unwrap();
        let total = |w: &World| compare_copies(w, &w.parts[0], true).unwrap().total();
        assert_eq!((w.parts[0].copies.len(), w.count, total(&w)), (11, 96, 0));
        assert_eq!(w.selection.unwrap().size().x, 47);
        w.undo();
        assert!(w.parts.is_empty() && w.count == 8);
        w.redo();
        w.edit("Detach", |w| {
            w.parts_mut()[0].detach(10);
            Ok(())
        })
        .unwrap();
        w.edit("Window", |w| {
            w.put(Pos::new(-1, 0, 0), gold)?;
            w.put(Pos::Y, block("glass"))?;
            w.put(Pos::new(1, 2, 0), Id::AIR)
        })
        .unwrap();
        let changes = compare_copies(&w, &w.parts[0], true).unwrap();
        assert_eq!((changes.added, changes.replaced, changes.removed), (10, 10, 10));
        assert_eq!((changes.sample[0], changes.sample[3]), (Pos::new(3, 0, 0), Pos::new(7, 0, 0)));
        let part = w.parts[0].clone();
        w.edit("Refresh", |w| update_copies(w, &part, true)).unwrap();
        assert_eq!((total(&w), w.get(Pos::new(39, 0, 0)), w.get(Pos::new(43, 0, 0))), (0, gold, stone));
        w.undo();
        assert_eq!(total(&w), 30);
        w.redo();
        let area = w.selection.unwrap();
        w.begin("Rotate");
        transform_parts(&mut w, area, Transform::Rotate, Pos::ZERO).unwrap();
        assert_eq!(
            (w.parts[0].source.size(), w.parts[0].copies[0].at),
            (Pos::new(1, 3, 3), Pos::new(-1, 0, 4))
        );
        w.cancel();
        w.begin("Move");
        move_parts(&mut w, area, Pos::new(0, 20, 0)).unwrap();
        assert_eq!((w.parts[0].source.lo.y, w.parts[0].copies[9].at.y), (20, 20));
        w.cancel();
        let overlap = w.edit("Invalid", |w| stack_copies(w, source, 0, 1, 1, Some("Bay")));
        let covers = w.edit("Invalid", |w| move_parts(w, source, Pos::new(4, 0, 0)));
        assert!(overlap.is_err() && w.parts.len() == 1 && w.count == 96);
        assert_eq!(
            covers.unwrap_err().0,
            "A linked region would cover existing blocks at 3, 0, 0. Move to empty space or detach the copy \
             first."
        );
        w.begin("Turn the source alone");
        transform_parts(&mut w, source, Transform::Rotate, Pos::ZERO).unwrap();
        assert_eq!((w.parts[0].copies[0].orientation, w.parts[0].copy_area(0).size()), (3, source.size()));
        w.cancel();
        use crate::format::{Format, export_bytes, load_bytes};
        for format in [Format::Strata, Format::Litematica, Format::Axiom] {
            let back = load_bytes(&export_bytes(&w, format, w.bounds(), None).unwrap()).unwrap();
            assert_eq!((back.count, back.get(Pos::new(39, 0, 0))), (w.count, gold));
            assert_eq!(back.parts.len(), usize::from(format == Format::Strata), "parts stay in the project");
        }
    }
    #[test]
    fn arms_of_fences_are_local() {
        let mut w = World::default();
        w.put(Pos::X, block("oak_fence[east=true]")).unwrap();
        w.put(Pos::new(4, 0, 0), block("oak_fence[west=true]")).unwrap();
        let mut part = Part::new("Fence", Area::new(Pos::ZERO, Pos::new(2, 0, 0)));
        part.copies.push(Copy { at: Pos::new(3, 0, 0), ..Copy::default() });
        w.parts_mut().push(part.clone());
        assert_eq!(selection_bounds(&w), Area::new(Pos::ZERO, Pos::new(5, 0, 0)));
        assert_eq!(compare_copies(&w, &part, true).unwrap().total(), 0);
        assert_eq!(compare_copies(&w, &part, false).unwrap().replaced, 1);
        w.put(Pos::new(4, 0, 0), block("oak_fence[west=true,waterlogged=true]")).unwrap();
        assert_eq!(compare_copies(&w, &part, true).unwrap().replaced, 1);
        w.put(Pos::new(8, 0, 0), block("gold_block")).unwrap();
        let copy = Area::new(Pos::new(3, 0, 0), Pos::new(5, 0, 0));
        assert!(move_parts(&mut w, copy, Pos::new(3, 0, 0)).is_err(), "holes belong to the copy");
    }
    #[test]
    fn invalid_parts() {
        let part = |name: &str| Part::new(name, Area::new(Pos::ZERO, Pos::ONE));
        let error = |parts: &[Part]| validate_parts(parts).unwrap_err().0;
        let named = "Choose a unique part name of 1–80 characters";
        assert_eq!(error(&[part("  ")]), named);
        assert_eq!(error(&[part("ΣΑΣ"), part(" σας ")]), named);
        assert_eq!(error(&[part(&"🏠".repeat(41))]), named);
        assert!(validate_parts(&[part(&"🏠".repeat(40)), part("a"), part("b")]).is_ok());
        let mut p = part("Hall");
        p.uid = p.uid.replace('-', "");
        assert_eq!(error(&[p.clone()]), "Invalid or duplicate part identifier");
        p.uid = format!("{{{}}}", new_uid());
        assert_eq!(validate_parts(&[p.clone()]), Ok(()));
        p.pivot_twice = Some(Pos::splat(3));
        assert_eq!(error(&[p.clone()]), "The pivot must lie within its part.");
        p.pivot_twice = None;
        let copy = |x| Copy { at: Pos::new(x, 0, 0), ..Copy::default() };
        p.copies = vec![copy(5), copy(8)];
        assert_eq!(validate_parts(&[p.clone(), part("Covers it")]), Ok(()));
        p.copies[0].orientation = 9;
        p.copies[1].uid = Some("?".into());
        assert_eq!(error(&[p.clone()]), "Invalid copy identifier", "all identifiers come first");
        p.copies[1].uid = None;
        assert_eq!(error(&[p.clone()]), "Invalid copy orientation");
        p.copies[0].orientation = 1;
        p.copies[0].overrides = vec![Area::at(Pos::splat(2))];
        assert_eq!(error(&[p.clone()]), "Protected region is outside the copy");
        p.copies = vec![copy(1), copy(crate::LIMIT)];
        assert!(error(&[p.clone()]).starts_with("Linked parts and their copies cannot overlap."));
        p.copies.remove(0);
        assert_eq!(error(&[p]), "A linked copy is outside the project limits");
    }
}
