//! What a design changes on its site, and the gate that every edit passes before it
//! is kept.

use crate::chunk::cells_of;
use crate::format::digest;
use crate::intent::{Region, coverage_sections};
use crate::nbt::encode;
use crate::objects::{delivery_bounds, entity_cell, entity_footprint, entity_support, kind};
use crate::spread::{sort_cells, spread, weave};
use crate::support::{Broken, backing, dependents, first_broken, rule, supports_entity};
use crate::survey::{SURVEY, attached_survey, over_site, survey};
use crate::world::{Chunk, Edit, same_cell};
use crate::{
    Area, Error, Id, Map, Pos, Result, Set, Survey, Tag, World, amount, coords, fail, local, offset,
    reading_order, section,
};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// A fingerprint of the objects at one place. Minecraft gives pasted objects a new
/// identity, so only position and contents count, and how many there are.
pub fn object_key<'a>(objects: impl IntoIterator<Item = &'a Tag>) -> Result<[u8; 32]> {
    let mut parts = Vec::new();
    for object in objects {
        let mut object = object.clone();
        for key in ["UUID", "UUIDMost", "UUIDLeast", "uuid"] {
            object.remove(key);
        }
        if !object.has("Pos")
            && let Some(position) = object.remove("pos")
        {
            object.set("Pos", position);
        }
        parts.push(digest(&encode(&object)?));
    }
    parts.sort_unstable();
    Ok(digest(parts.as_flattened()))
}

/// Objects that share an attachment cell.
#[derive(Clone, Debug)]
pub struct ObjectGroup<'a> {
    pub at: Pos,
    /// At the last agreed survey, if one was given.
    pub agreed: Vec<&'a Tag>,
    pub site: Vec<&'a Tag>,
    pub design: Vec<&'a Tag>,
}
#[derive(Clone, Debug, Default)]
pub struct SurveyObjects<'a> {
    /// In reading order.
    pub groups: Vec<ObjectGroup<'a>>,
    /// Cells that surveyed objects fill, and blocks they would lose as support.
    pub occupied: Set,
    /// Attachment cells whose objects can be added without touching the site.
    pub additions: Set,
}
impl<'a> SurveyObjects<'a> {
    pub fn at(&self, p: Pos) -> Option<&ObjectGroup<'a>> {
        let i = self.groups.binary_search_by_key(&reading_order(p), |g| reading_order(g.at)).ok()?;
        self.groups.get(i)
    }
}
/// Put the objects of a site and a design side by side. The design counts only inside
/// `scope`, and the site everywhere else.
pub fn survey_objects<'a>(
    site: &'a World,
    design: &'a World,
    scope: Area,
    agreed: Option<&'a World>,
) -> Result<SurveyObjects<'a>> {
    let identity = |object: &Tag| match object.get("UUID") {
        Some(uuid) => encode(&Tag::map([("UUID", uuid.clone())])).map(Some),
        None => Ok(None),
    };
    let mut groups: BTreeMap<_, ObjectGroup> = BTreeMap::new();
    let mut out = SurveyObjects::default();
    let mut present = HashSet::new();
    for (column, world) in [(0, agreed), (1, Some(site)), (2, Some(design))] {
        for object in world.into_iter().flat_map(|w| w.entities.iter()) {
            let Some(at) = entity_cell(object) else {
                fail!(
                    "An entity has no usable coordinates. Check the survey and proposal before issuing work."
                );
            };
            let empty = || ObjectGroup { at, agreed: vec![], site: vec![], design: vec![] };
            let group = groups.entry(reading_order(at)).or_insert_with(empty);
            [&mut group.agreed, &mut group.site, &mut group.design][column].push(object);
            if column == 1 {
                present.extend(identity(object)?);
                out.occupied.extend(entity_footprint(object).cells());
                let lost = |p: &Pos| {
                    let planned = design.get(*p);
                    scope.has(*p)
                        && supports_entity(object, site.get(*p))
                        && (!planned.is_air() || design.intent.clears(*p))
                        && !supports_entity(object, planned)
                };
                out.occupied.extend(backing(object).into_iter().filter(lost));
            }
        }
    }
    out.groups = groups.into_values().collect();
    let read = |p: Pos| if scope.has(p) { over_site(design, site, p) } else { site.get(p) };
    for group in &out.groups {
        if group.design.is_empty() || !scope.has(group.at) || out.occupied.contains(&group.at) {
            continue;
        }
        let mut safe = true;
        for object in &group.design {
            let furniture = matches!(
                object.text("id"),
                "minecraft:armor_stand"
                    | "minecraft:item_frame"
                    | "minecraft:glow_item_frame"
                    | "minecraft:painting"
                    | "minecraft:block_display"
                    | "minecraft:item_display"
                    | "minecraft:text_display"
            );
            safe &= furniture
                && !["Passengers", "Leash", "leash"].iter().any(|k| object.has(k))
                && !identity(object)?.is_some_and(|id| present.contains(&id));
            if entity_support(object).is_some() || kind(object) == "armor_stand" {
                let free = |p: Pos| read(p).is_air() && !out.occupied.contains(&p);
                safe &= entity_footprint(object).cells().all(free)
                    && backing(object).into_iter().all(|p| supports_entity(object, read(p)));
            }
        }
        if safe {
            out.additions.insert(group.at);
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Operation {
    Add,
    /// Add soil, sand, gravel or stone.
    Earth,
    Replace,
    Excavate,
    Object,
    /// Protected, or taken by an object of the site. Never delivered.
    Blocked,
}
impl Operation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Add => "Add",
            Self::Earth => "Add earth material",
            Self::Replace => "Replace",
            Self::Excavate => "Excavate",
            Self::Object => "Place object",
            Self::Blocked => "Blocked",
        }
    }
    /// Existing blocks of the site disappear.
    pub fn conflicts(self) -> bool {
        matches!(self, Self::Replace | Self::Excavate)
    }
    fn placing(now: Id, existing: Id) -> Self {
        let name = now.base().rsplit(':').next().unwrap_or("");
        let earth = matches!(
            name,
            "dirt"
                | "coarse_dirt"
                | "stone"
                | "grass_block"
                | "mud"
                | "gravel"
                | "sand"
                | "red_sand"
                | "podzol"
                | "packed_mud"
                | "clay"
                | "rooted_dirt"
                | "dirt_path"
        );
        match (existing.is_air(), earth) {
            (false, _) => Self::Replace,
            (true, true) => Self::Earth,
            (true, false) => Self::Add,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: Pos,
    pub operation: Operation,
}
/// Everything a design does to its site.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub additions: i64,
    pub replacements: i64,
    pub excavation: i64,
    /// Added earth materials.
    pub fill: i64,
    pub entities: i64,
    /// Placements that are there already and are left out.
    pub same: i64,
    /// In reading order. `Operation::Object` stands for all objects at a cell.
    pub list: Vec<Change>,
}
impl Changes {
    pub fn total(&self) -> i64 {
        self.additions + self.replacements + self.excavation + self.fill + self.entities
    }
    fn add(&mut self, at: Pos, operation: Operation) {
        match operation {
            Operation::Add => self.additions += 1,
            Operation::Earth => self.fill += 1,
            Operation::Replace => self.replacements += 1,
            Operation::Excavate => self.excavation += 1,
            Operation::Object | Operation::Blocked => {}
        }
        self.list.push(Change { at, operation });
    }
    fn cells(&self, wanted: impl Fn(Operation) -> bool) -> impl Iterator<Item = Pos> {
        self.list.iter().filter(move |c| wanted(c.operation)).map(|c| c.at)
    }
    /// Cells that cannot be delivered.
    pub fn blocked(&self) -> impl Iterator<Item = Pos> {
        self.cells(|o| o == Operation::Blocked)
    }
    /// Existing blocks that are replaced or removed.
    pub fn conflicts(&self) -> impl Iterator<Item = Pos> {
        self.cells(Operation::conflicts)
    }
    pub fn summary(&self) -> String {
        format!(
            "{}   ·   {}   ·   {}   ·   {}\n{}   ·   {} excluded",
            amount(self.additions, "addition"),
            amount(self.fill, "new earth-material cell"),
            amount(self.replacements, "replacement"),
            amount(self.excavation, "excavation"),
            amount(self.entities, "object"),
            amount(self.same, "unchanged placement")
        )
    }
    /// The operations that occur, with how many cells each has.
    pub fn operations(&self) -> Vec<(Operation, usize)> {
        let mut counts = BTreeMap::new();
        self.list.iter().for_each(|c| *counts.entry(c.operation).or_default() += 1);
        counts.into_iter().collect()
    }
    /// The sections where an operation occurs, by X, Z and Y, with how many cells each has.
    pub fn sections(&self, operation: Option<Operation>) -> Vec<(Pos, usize)> {
        let mut counts: Map<usize> = Map::default();
        let wanted = |c: &&Change| operation.is_none_or(|o| o == c.operation);
        self.list.iter().filter(wanted).for_each(|c| *counts.entry(section(c.at)).or_default() += 1);
        let mut all: Vec<_> = counts.into_iter().collect();
        all.sort_unstable_by_key(|(k, _)| (k.x, k.z, k.y));
        all
    }
    /// Positions in `list` that pass both filters.
    pub fn rows(&self, operation: Option<Operation>, key: Option<Pos>) -> Vec<usize> {
        let wanted =
            |c: &Change| operation.is_none_or(|o| o == c.operation) && key.is_none_or(|k| k == section(c.at));
        self.list.iter().enumerate().filter(|(_, c)| wanted(c)).map(|(i, _)| i).collect()
    }
}
/// "minecraft:chest  ·  4 × diamond", or "Air".
pub fn describe_cell(w: &World, p: Pos) -> String {
    let id = w.get(p);
    if id.is_air() {
        return "Air".into();
    }
    let Some(tile) = w.tile(p) else { return id.name().into() };
    let items = tile.get("Items").or_else(|| tile.get("items"));
    let stack = |item: &Tag| {
        let name = item.text("id");
        let count = item.int("count", item.int("Count", 1));
        format!("{count} × {}", name.rsplit(':').next().unwrap_or(name))
    };
    let contents = match items.map(Tag::items) {
        Some([]) => "Empty".into(),
        Some(items) => items.iter().map(stack).collect::<Vec<_>>().join(", "),
        None => "Block data".into(),
    };
    format!("{}  ·  {contents}", id.name())
}
/// What the design wants at a changed cell.
pub fn describe_proposal(w: &World, change: Change) -> String {
    match change.operation {
        Operation::Object => "Place object".into(),
        _ if w.get(change.at).is_air() => "Clear".into(),
        _ => describe_cell(w, change.at),
    }
}

fn cell(chunk: Option<&Arc<Chunk>>, i: usize) -> Id {
    chunk.map_or(Id::AIR, |c| c.at(i))
}
/// Protected boxes near a section, so most cells need no test at all.
fn protected_near(protected: &[Area], key: Pos) -> Vec<Area> {
    let cells = Area::of_section(key);
    protected.iter().copied().filter(|b| b.intersects(cells)).collect()
}
/// What the design changes in an area of its site. Looks at everything there, so run
/// it on a snapshot when the design is large.
pub fn site_changes(w: &World, area: Area) -> Result<Changes> {
    changes_on(w, &*attached_survey(w)?, area)
}
fn changes_on(w: &World, site: &Survey, area: Area) -> Result<Changes> {
    let mut out = Changes::default();
    if !area.valid() {
        return Ok(out);
    }
    let terrain = &site.terrain;
    let objects = survey_objects(terrain, w, area, None)?;
    let coverage = coverage_sections(&w.intent, area)?;
    let mut refused = Set::default();
    let keys: Set =
        w.chunks.keys().chain(coverage.keys()).copied().filter(|k| area.sections().has(*k)).collect();
    for key in keys {
        let (ours, theirs) = (w.chunks.get(&key), terrain.chunks.get(&key));
        let clears = coverage.get(&key);
        let locked = protected_near(&site.protected, key);
        for p in area.intersection(Area::of_section(key)).cells() {
            let i = offset(p);
            let (now, existing) = (cell(ours, i), cell(theirs, i));
            if now.is_air() && (existing.is_air() || !clears.is_some_and(|c| c.get(i))) {
                continue;
            }
            if !now.is_air() && !existing.is_air() && same_cell(w, terrain, p) {
                out.same += 1;
            } else if locked.iter().any(|b| b.has(p)) || objects.occupied.contains(&p) {
                refused.insert(p);
                out.add(p, Operation::Blocked);
            } else if now.is_air() {
                out.add(p, Operation::Excavate);
            } else {
                out.add(p, Operation::placing(now, existing));
            }
        }
    }
    for group in objects.groups.iter().filter(|g| area.has(g.at) && !g.design.is_empty()) {
        let p = group.at;
        if !group.site.is_empty()
            && object_key(group.design.iter().copied())? == object_key(group.site.iter().copied())?
        {
            out.same += group.design.len() as i64;
        } else if !objects.additions.contains(&p) || site.protects(p) {
            if refused.insert(p) {
                out.add(p, Operation::Blocked);
            }
        } else {
            out.entities += group.design.len() as i64;
            out.add(p, Operation::Object);
        }
    }
    out.list.sort_by_key(|c| reading_order(c.at));
    Ok(out)
}

/// Why an edit or export cannot go ahead.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub message: String,
    /// The detail of the site that would break. Shown in blue.
    pub detail: Option<Pos>,
    /// The cell that causes it. Shown in red.
    pub edit: Option<Pos>,
}
impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        Self { message: e.0, detail: None, edit: None }
    }
}
impl From<Refusal> for Error {
    fn from(r: Refusal) -> Self {
        Self(r.message)
    }
}
impl Refusal {
    fn at(p: Pos, message: String) -> Self {
        Self { message, detail: None, edit: Some(p) }
    }
    fn lost(broken: Broken, object: bool, protected: &[Area]) -> Self {
        let Broken { detail, edit, problem } = broken;
        let locked = protected.iter().any(|b| b.has(detail));
        let message = format!(
            "{} site {} at {}. {problem} Edit at {}. Keep the support or revise the detail first.",
            if locked { "Protected" } else { "Retained" },
            if object { "object" } else { "block" },
            coords(detail, ", "),
            coords(edit, ", ")
        );
        Self { message, detail: Some(detail), edit: Some(edit) }
    }
    fn object(p: Pos) -> Self {
        let at = coords(p, ", ");
        Self::at(
            p,
            format!(
                "This edit affects an existing site object at {at}. Move the edit or revise the site first."
            ),
        )
    }
    fn protected(p: Pos) -> Self {
        let at = coords(p, ", ");
        Self::at(
            p,
            format!("This edit affects a protected site cell at {at}. Move it or revise the protected area."),
        )
    }
}
pub type Verdict<T = ()> = std::result::Result<T, Refusal>;

/// The first object in reading order that something no longer holds.
fn fallen<'a>(objects: impl Iterator<Item = &'a Tag>, falls: impl Fn(&Tag, Pos) -> bool) -> Option<Broken> {
    let broken = objects.filter_map(|object| {
        let detail = entity_cell(object)?;
        let edit = backing(object).into_iter().find(|p| falls(object, *p))?;
        Some(Broken { detail, edit, problem: format!("{} needs support.", object.text("id")) })
    });
    broken.min_by_key(|b| reading_order(b.detail))
}
/// Blocks with a rule in and next to some sections.
fn details_near(sections: &Set, worlds: [&World; 2]) -> Vec<Pos> {
    let around: Set = sections.iter().flat_map(|k| Area::new(*k - 1, *k + 1).cells()).collect();
    let mut found = Vec::new();
    for w in worlds {
        for (key, chunk) in around.iter().filter_map(|k| Some((*k, w.chunks.get(k)?))) {
            let ruled = chunk.blocks().filter(|(_, id)| rule(*id).is_some());
            found.extend(ruled.map(|(i, _)| key * 16 + local(i)));
        }
    }
    found
}
/// Make sure a complete design keeps everything on the site standing, and that its own
/// objects have a support. What was broken before does not count.
pub fn check_supports(site: &World, design: &World, protected: &[Area]) -> Verdict {
    let before = |p: Pos| site.get(p);
    let after = |p: Pos| over_site(design, site, p);
    let surveyed = fallen(site.entities.iter(), |object, p| {
        !supports_entity(object, after(p)) && supports_entity(object, before(p))
    });
    let added = || fallen(design.entities.iter(), |object, p| !supports_entity(object, after(p)));
    if let Some(broken) = surveyed.or_else(added) {
        return Err(Refusal::lost(broken, true, protected));
    }
    let mut sections: Set = design.chunks.keys().copied().collect();
    for r in design.intent.regions.iter() {
        sections.extend(site_sections(site, r.area));
    }
    match first_broken(&before, &after, &mut details_near(&sections, [site, site])) {
        Some(broken) => Err(Refusal::lost(broken, false, protected)),
        None => Ok(()),
    }
}
/// The sections of an area that hold blocks.
fn site_sections(site: &World, area: Area) -> Vec<Pos> {
    let keys = area.sections();
    if keys.volume() < site.chunks.len() as f64 {
        keys.cells().filter(|k| site.chunks.contains_key(k)).collect()
    } else {
        site.chunks.keys().copied().filter(|k| keys.has(*k)).collect()
    }
}
/// The design has something else to say about a cell than the site.
fn overrides(w: &World, site: &World, p: Pos) -> bool {
    (!w.get(p).is_air() || w.intent.clears(p)) && !same_cell(w, site, p)
}
fn lowest(cells: impl Iterator<Item = Pos>) -> Option<Pos> {
    cells.min_by_key(|p| reading_order(*p))
}
/// Objects of the design must fit between those of the site.
fn check_objects(w: &World, site: &Survey) -> Verdict {
    if site.terrain.entities.is_empty() && w.entities.is_empty() {
        return Ok(());
    }
    let objects = survey_objects(&site.terrain, w, delivery_bounds(w), None)?;
    let affected = objects.occupied.iter().copied().filter(|p| overrides(w, &site.terrain, *p));
    if let Some(p) = lowest(affected) {
        return Err(Refusal::object(p));
    }
    for group in objects.groups.iter().filter(|g| !g.design.is_empty()) {
        let taken = site.protects(group.at) || objects.occupied.contains(&group.at);
        let key = |list: &[&Tag]| object_key(list.iter().copied());
        if taken && key(&group.design)? != key(&group.site)? {
            let at = coords(group.at, ", ");
            let text = format!("An existing object or protected area blocks placement at {at}.");
            return Err(Refusal::at(group.at, text));
        }
    }
    Ok(())
}
fn validate(w: &World, site: &Survey) -> Verdict {
    check_supports(&site.terrain, w, &site.protected)?;
    check_objects(w, site)?;
    let mut worst: Option<Pos> = None;
    let mut check = |p: Pos| {
        if worst.is_none_or(|q| reading_order(p) < reading_order(q)) && overrides(w, &site.terrain, p) {
            worst = Some(p);
        }
    };
    for area in &site.protected {
        w.visit(*area, |p, _| check(p));
        if !w.intent.is_empty() {
            site.terrain.visit(*area, |p, _| check(p));
        }
    }
    worst.map_or(Ok(()), |p| Err(Refusal::protected(p)))
}
/// Check a complete project against its survey. Without one everything is fine.
pub fn validate_site(w: &World) -> Verdict {
    match survey(w)? {
        Some(site) => validate(w, &site),
        None => Ok(()),
    }
}

/// The project before the active edit.
struct Before<'a> {
    w: &'a World,
    edit: &'a Edit,
    site: &'a World,
}
impl Before<'_> {
    fn design(&self, p: Pos) -> Id {
        match self.edit.changes.get(&section(p)) {
            Some(old) => cell(old.as_ref(), offset(p)),
            None => self.w.get(p),
        }
    }
    fn get(&self, p: Pos) -> Id {
        let id = self.design(p);
        if !id.is_air() {
            return id;
        }
        let ground = self.site.get(p);
        if ground.is_air() || self.edit.intent.clears(p) { Id::AIR } else { ground }
    }
    /// Cells whose block, contents or clear instruction the edit changed, in reading
    /// order. An instruction counts only where the site has a block and the design
    /// has none.
    fn changed(&self) -> Vec<Pos> {
        fn tile(c: Option<&Arc<Chunk>>, i: usize) -> Option<&Arc<Tag>> {
            c?.tiles.get(&(i as u16))
        }
        let mut sections: Vec<_> = self.edit.changes.iter().collect();
        sections.sort_unstable_by_key(|(key, _)| reading_order(**key));
        let mut found = weave(spread(&sections, 8, |(key, old)| {
            let (old, now) = (old.as_ref(), self.w.chunks.get(key));
            let data = old.into_iter().chain(now).any(|c| !c.tiles.is_empty());
            let (was, is) = (cells_of(old), cells_of(now));
            let differ = |i: &usize| was[*i] != is[*i] || (data && tile(old, *i) != tile(now, *i));
            (0..4096).filter(differ).map(|i| **key * 16 + local(i)).collect::<Vec<Pos>>()
        }));
        let (was, is) = (&self.edit.intent.regions, &self.w.intent.regions);
        if !Arc::ptr_eq(was, is) {
            // The same regions on both sides cannot make a difference. Digging adds a few at the
            // end of thousands.
            let same = was.iter().zip(is.iter()).take_while(|(a, b)| a == b).count();
            let only = |a: &[Region], b: &[Region]| -> Vec<Area> {
                a.iter().filter(|r| !b.contains(r)).map(|r| r.area).collect()
            };
            let (old, new) = (&was[same..], &is[same..]);
            let areas = [only(old, new), only(new, old)].concat();
            let sections: Set = areas.iter().flat_map(|a| site_sections(self.site, *a)).collect();
            for key in sections {
                let cells = Area::of_section(key);
                let near = |all: &[Region]| -> Vec<Region> {
                    all.iter().filter(|r| r.area.intersects(cells)).cloned().collect()
                };
                let (was, is) = (near(was), near(is));
                let clears = |near: &[Region], p| near.iter().any(|r| r.covers(p));
                for (i, _) in self.site.chunks[&key].blocks() {
                    let p = cells.lo + local(i);
                    if clears(&was, p) != clears(&is, p) && self.w.get(p).is_air() {
                        found.push(p);
                    }
                }
            }
            sort_cells(&mut found, |p| reading_order(*p));
            found.dedup();
        }
        found
    }
    /// The checks of `validate`, only for what the edit touches.
    fn check(&self, site: &Survey, changed: &[Pos]) -> Verdict {
        let Self { w, edit, site: terrain } = *self;
        let original = |p: Pos| terrain.get(p);
        let before = |p: Pos| self.get(p);
        let after = |p: Pos| over_site(w, terrain, p);
        let touched = |p: Pos| changed.binary_search_by_key(&reading_order(p), |p| reading_order(*p)).is_ok();
        let new_objects = !Arc::ptr_eq(&w.entities, &edit.entities) && w.entities != edit.entities;
        let same = |a: &Pos, b: &Pos| section(*a) == section(*b);
        let sections: Set = changed.chunk_by(same).map(|row| section(row[0])).collect();

        // Objects standing on the site.
        let near: BTreeSet<usize> = match terrain.entities.is_empty() {
            true => BTreeSet::new(),
            false => sections.iter().flat_map(|k| site.objects_in(*k)).copied().collect(),
        };
        let near: Vec<&Tag> = near.into_iter().map(|i| &terrain.entities[i]).collect();
        let mut broken = fallen(near.iter().copied(), |object, p| {
            touched(p)
                && !supports_entity(object, after(p))
                && (supports_entity(object, original(p)) || supports_entity(object, before(p)))
        });
        // New objects need a support. Existing ones must not lose theirs.
        if broken.is_none() && !w.entities.is_empty() && (new_objects || !changed.is_empty()) {
            let mut old = HashSet::new();
            if new_objects {
                for e in edit.entities.iter() {
                    old.insert(encode(e)?);
                }
            }
            let is_new = |e: &Tag| new_objects && encode(e).is_ok_and(|e| !old.contains(&e));
            broken = fallen(w.entities.iter(), |object, p| {
                !supports_entity(object, after(p))
                    && ((touched(p) && supports_entity(object, before(p))) || is_new(object))
            });
        }
        if let Some(broken) = broken {
            return Err(Refusal::lost(broken, true, &site.protected));
        }

        // Blocks that lean on something the edit changed.
        let mut candidates = if changed.len() <= MANY {
            dependents(&before, &after, changed)
        } else {
            details_near(&sections, [w, terrain])
        };
        // A block that shows again after the edit is measured against the survey.
        let mut returned: Vec<Pos> = candidates.iter().copied().filter(|p| before(*p) != after(*p)).collect();
        let broken = first_broken(&before, &after, &mut candidates)
            .or_else(|| first_broken(&original, &after, &mut returned));
        if let Some(broken) = broken {
            return Err(Refusal::lost(broken, false, &site.protected));
        }

        if new_objects {
            check_objects(w, site)?;
        } else {
            let cells = near.iter().flat_map(|object| entity_footprint(object).cells());
            if let Some(p) = lowest(cells.filter(|p| touched(*p) && overrides(w, terrain, *p))) {
                return Err(Refusal::object(p));
            }
        }
        if !site.protected.is_empty() {
            let near = |key: &Pos| (*key, protected_near(&site.protected, *key));
            let locked: Map<Vec<Area>> = sections.iter().map(near).filter(|(_, b)| !b.is_empty()).collect();
            let inside = |p: &Pos| locked.get(&section(*p)).is_some_and(|all| all.iter().any(|b| b.has(*p)));
            let parts: Vec<_> = changed.chunks(4096).collect();
            let hit = |part: &&[Pos]| part.iter().copied().find(|p| inside(p) && overrides(w, terrain, *p));
            if let Some(p) = spread(&parts, 4, hit).into_iter().flatten().next() {
                return Err(Refusal::protected(p));
            }
        }
        Ok(())
    }
    /// Count what the edit newly changes on the site. Cells that were already
    /// replaced or cleared do not count again.
    fn changes(&self, changed: &[Pos]) -> Changes {
        let Self { w, edit, site } = *self;
        let change = |p: &Pos| {
            let (now, existing) = (w.get(*p), site.get(*p));
            if now.is_air() {
                let cleared = || self.design(*p).is_air() && edit.intent.clears(*p);
                let new = !existing.is_air() && w.intent.clears(*p) && !cleared();
                return new.then_some((*p, Operation::Excavate));
            }
            (!same_cell(w, site, *p)).then(|| (*p, Operation::placing(now, existing)))
        };
        let mut out = Changes::default();
        let parts: Vec<_> = changed.chunks(4096).collect();
        let found = spread(&parts, 4, |part| part.iter().filter_map(change).collect::<Vec<_>>());
        found.into_iter().flatten().for_each(|(p, operation)| out.add(p, operation));
        out
    }
}
/// Above this many changed cells, look at whole sections instead of single neighbors.
const MANY: usize = 20_000;

/// A question before an edit that touches existing blocks of the site.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteReview {
    pub changes: Changes,
    /// "This edit affects 2 existing site blocks."
    pub text: String,
    pub details: String,
}
/// The gate for every edit on a site, run between the change and `commit`. Nothing to
/// ask gives None. On a refusal, or when the builder declines the question, cancel the
/// edit. Without an active edit it checks the complete project and asks nothing.
pub fn validate_site_edit(w: &World) -> Verdict<Option<SiteReview>> {
    let Some(edit) = &w.active else { return validate_site(w).map(|()| None) };
    let (old, new) = (edit.extensions.get(SURVEY), w.extensions.get(SURVEY));
    if new.is_none() {
        return Ok(None);
    }
    let same_site = Arc::ptr_eq(&w.extensions, &edit.extensions) || old == new;
    let same_design = edit.changes.is_empty()
        && w.intent == edit.intent
        && (Arc::ptr_eq(&w.entities, &edit.entities) || w.entities == edit.entities);
    if same_site && same_design {
        return Ok(None);
    }
    let Some(site) = survey(w)? else { return Ok(None) };
    let new_terrain = || old.is_none_or(|old| old.get("Terrain") != new.and_then(|new| new.get("Terrain")));
    let changes = if !same_site && new_terrain() {
        validate(w, &site)?;
        changes_on(w, &site, delivery_bounds(w))?
    } else {
        let before = Before { w, edit, site: &site.terrain };
        let changed = before.changed();
        if same_site {
            before.check(&site, &changed)?;
        } else {
            validate(w, &site)?;
        }
        before.changes(&changed)
    };
    let Some(first) = changes.list.iter().copied().find(|c| c.operation.conflicts()) else { return Ok(None) };
    Ok(Some(SiteReview {
        text: format!(
            "This edit affects {}.",
            amount(changes.excavation + changes.replacements, "existing site block")
        ),
        details: format!(
            "{}\nFirst change    {}\n{} → {}",
            changes.summary(),
            coords(first.at, ", "),
            describe_cell(&site.terrain, first.at),
            describe_proposal(w, first)
        ),
        changes,
    }))
}
