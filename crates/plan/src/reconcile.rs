//! Construction progress: a fresh survey of the site next to the last agreed one and the
//! design, a decision for every difference, and packages with only the certain work.

use crate::checks::{Around, check_build};
use crate::crew::crew_inventory;
use crate::installed::{Groups, ObjectChange, compare_installations, describe_detail};
use crate::layers::REMOVE;
use crate::materials::{amount, number};
use crate::phases::{Audit, Phase, Phases, audit_as, audit_phases};
use crate::revisions::{
    approved_design, approved_id, clear_cells, compare, embedded, revision_name, timestamp,
};
use crate::sheets::{Sheets, print_phases};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Arc;
use strata_core::format::project_bytes;
use strata_core::intent::{clear_count, coverage_sections};
use strata_core::meta::{new_uid, point};
use strata_core::nbt::{Compound, encode};
use strata_core::objects::{delivery_bounds, entity_cell, entity_footprint, stamp_entities};
use strata_core::site::{ObjectGroup, check_supports, object_key, survey_objects};
use strata_core::survey::{SURVEY, attach_survey, survey};
use strata_core::world::{Chunk, same_cell};
use strata_core::{Area, Id, Pos, Result, Set, Tag, World, block, coords, fail, local};

const KEY: &str = "Reconciliation";
const COPY: &str = "Complete site copy · Approval ";
const MAX_ROWS: usize = 8_000_000;

/// Where the site stands at one place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Completion {
    Complete,
    Outstanding,
    Different,
    Conflict,
    NewOnSite,
}
impl Completion {
    pub const ALL: [Self; 5] =
        [Self::Complete, Self::Outstanding, Self::Different, Self::Conflict, Self::NewOnSite];

    pub fn label(self) -> &'static str {
        ["Complete", "Outstanding", "Different", "Conflict", "New on site"][self as usize]
    }
    pub fn symbol(self) -> &'static str {
        ["✓", "→", "≠", "!", "+"][self as usize]
    }
    pub fn color(self) -> [u8; 3] {
        [[0x69, 0xd9, 0xa0], [0x83, 0xbb, 0xff], [0xff, 0xd6, 0x81], [0xff, 0x87, 0x8a], [0xc1, 0x9a, 0xf5]]
            [self as usize]
    }
}
/// What the builder decided for one difference. The numbers are stored in projects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Decision {
    #[default]
    Review,
    Repair,
    Preserve,
    Adopt,
    Clear,
}
impl Decision {
    pub const ALL: [Self; 5] = [Self::Review, Self::Repair, Self::Preserve, Self::Adopt, Self::Clear];

    pub fn label(self) -> &'static str {
        ["Review", "Correct", "Keep as context", "Adopted", "Clear"][self as usize]
    }
}

/// One place that needs work or a decision, or that is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difference {
    pub at: Pos,
    pub status: Completion,
    pub decision: Decision,
    /// In a protected area, or taken by an object of the site.
    pub protected: bool,
    /// About the objects at this cell, not its block.
    pub objects: bool,
    /// The objects can be added without touching the site.
    pub may_add: bool,
    /// Built for an earlier design that no longer asks for it.
    pub withdrawn: bool,
    /// Index in `SiteReview::changes`.
    pub change: Option<u32>,
}
impl Difference {
    /// Whether it goes into the next work package.
    pub fn included(&self) -> bool {
        self.change.is_none() && (self.status == Completion::Outstanding || self.decision == Decision::Repair)
    }
    pub fn may(&self, choice: Decision) -> bool {
        if self.change.is_some() {
            let wanted = if self.withdrawn { Decision::Clear } else { Decision::Repair };
            return !self.protected && choice == wanted;
        }
        if self.withdrawn {
            return choice == Decision::Preserve || (choice == Decision::Clear && !self.protected);
        }
        if self.protected || self.status == Completion::Complete {
            return false;
        }
        match choice {
            Decision::Repair => {
                (!self.objects || self.may_add)
                    && matches!(self.status, Completion::Conflict | Completion::Different)
            }
            Decision::Preserve => self.status == Completion::NewOnSite,
            Decision::Adopt => self.status != Completion::Outstanding,
            _ => false,
        }
    }
    /// It waits for the builder.
    pub fn needs_review(&self) -> bool {
        self.change.is_some()
            || (!matches!(self.status, Completion::Complete | Completion::Outstanding)
                && self.decision == Decision::Review)
    }
}

/// The comparison. Large, so make it on a worker from a snapshot and keep it.
#[derive(Default)]
pub struct SiteReview {
    /// The survey that was agreed last, and the current one.
    pub agreed: Arc<World>,
    pub incoming: Arc<World>,
    /// The id of the current survey, or "" when none was imported.
    pub snapshot: String,
    pub approval: String,
    approval_name: String,
    /// The design and its site are the approved ones.
    pub approved: bool,
    /// From the bottom up.
    pub cells: Vec<Difference>,
    /// Objects apart from changes of installed ones.
    pub groups: Groups,
    /// Changes of installed objects. Never part of a package.
    pub changes: Vec<ObjectChange>,
    /// Pairs of design and observed objects for the next baseline.
    installed: Vec<Tag>,
    /// How many places have each status.
    pub counts: [i64; 5],
    /// Places that go into the next package.
    pub work: i64,
}

fn blob(bytes: impl Into<Vec<u8>>) -> Tag {
    Tag::Bytes(bytes.into())
}
fn bytes<'a>(tag: Option<&'a Tag>, key: &str) -> &'a [u8] {
    match tag.and_then(|t| t.get(key)) {
        Some(Tag::Bytes(b)) => b,
        _ => &[],
    }
}
/// The entry of a compound, made when it is missing.
fn entry<'a>(tag: &'a mut Tag, key: &str) -> &'a mut Tag {
    tag.fields_mut().field(key)
}
fn text<'a>(tag: Option<&'a Tag>, key: &str) -> &'a str {
    tag.map_or("", |t| t.text(key))
}
pub(crate) fn archive(w: &World) -> Result<Option<&Tag>> {
    let saved = w.extensions.get(KEY);
    if saved.is_some_and(|t| t.int("Version", 0) != 1) {
        fail!("Unknown reconciliation format.");
    }
    Ok(saved)
}
fn archive_mut(w: &mut World) -> &mut Tag {
    w.extensions_mut().entry(KEY.into()).or_default()
}
fn record<'a>(archive: Option<&'a Tag>, group: &str, id: &str) -> Option<&'a Tag> {
    archive?.get(group)?.get(id)
}
/// A survey belongs to one site in fixed coordinates. Decisions never carry over to a
/// site that was attached somewhere else.
fn site_key(w: &World) -> Result<[u8; 32]> {
    if survey(w)?.is_none() {
        fail!("Attach the original survey in Site before comparing construction.");
    }
    Ok(Sha256::digest(bytes(w.extensions.get(SURVEY), "Terrain")).into())
}
fn snapshot(record: Option<&Tag>) -> Result<Arc<World>> {
    match bytes(record, "Data") {
        [] => fail!("Missing saved construction snapshot."),
        data => embedded(data),
    }
}

/// Two blocks that could stand in for each other. Anything else is in the way.
fn comparable(design: Id, actual: Id) -> bool {
    if design.is_air() || actual.is_air() {
        return false;
    }
    let (a, b) = (design.base(), actual.base());
    if a == b {
        return true;
    }
    if !a.starts_with("minecraft:") || !b.starts_with("minecraft:") {
        return false;
    }
    const FORMS: [&str; 19] = [
        "_slab",
        "_planks",
        "_stairs",
        "_wall",
        "_fence",
        "_gate",
        "_wool",
        "_log",
        "_door",
        "_trapdoor",
        "_glass",
        "_pane",
        "_leaves",
        "_terracotta",
        "_concrete",
        "_bricks",
        "_tiles",
        "_sign",
        "_wood",
    ];
    const MASONRY: [&str; 11] = [
        "stone",
        "bricks",
        "tiles",
        "terracotta",
        "concrete",
        "cobblestone",
        "granite",
        "andesite",
        "diorite",
        "tuff",
        "deepslate",
    ];
    let masonry = |name: &str| MASONRY.iter().any(|end| name.ends_with(end));
    FORMS.iter().any(|end| a.ends_with(end) && b.ends_with(end)) || (masonry(a) && masonry(b))
}

impl SiteReview {
    fn key(&self, d: &Difference) -> String {
        match d.change {
            Some(i) => format!("installed/{}", self.changes[i as usize].index),
            None => format!("{}{}", coords(d.at, ","), if d.objects { "/entities" } else { "" }),
        }
    }
    /// A fingerprint of what a decision is about. It lapses when that changes.
    fn target(&self, w: &World, d: &Difference, adopt: bool) -> Result<[u8; 32]> {
        if let Some(i) = d.change {
            return self.changes[i as usize].fingerprint();
        }
        if d.objects {
            return object_key(self.groups.get(&d.at).map_or(&[][..], |g| &g[if adopt { 1 } else { 2 }]));
        }
        let (id, tile) = (w.get(d.at), w.tile(d.at));
        let planned = !id.is_air() || w.intent.clears(d.at);
        let mut t = Tag::map([("State", id.name().into()), ("Planned", i32::from(planned).into())]);
        if let Some(tile) = tile {
            let mut detail = Tag::clone(tile);
            ["x", "y", "z"].iter().for_each(|k| drop(detail.remove(k)));
            t.set("Detail", detail);
        }
        Ok(Sha256::digest(encode(&t)?).into())
    }
}

/// Compare the site, the agreed baseline and the design.
pub fn reconcile_site(w: &World) -> Result<SiteReview> {
    let Some(site) = survey(w)? else { fail!("Attach an original survey first.") };
    let archive = archive(w)?;
    let mut out = SiteReview { snapshot: text(archive, "Current").into(), ..SiteReview::default() };
    if out.snapshot.is_empty() {
        return Ok(out);
    }
    let current = record(archive, "Surveys", &out.snapshot);
    let key = site_key(w)?;
    if bytes(current, "Site") != key {
        fail!("The original survey changed. Import a fresh complete snapshot for this site.");
    }
    let agreed = match text(archive, "Agreed") {
        id if id == out.snapshot => id,
        _ => text(current, "Previous"),
    };
    let baseline = record(archive, "Surveys", agreed);
    out.agreed = if agreed.is_empty() { Arc::new(site.terrain.snapshot()) } else { snapshot(baseline)? };
    out.incoming = snapshot(current)?;
    // Only blocks that were built for an agreed design can be withdrawn. The land and
    // whatever was kept as context stay out of it.
    let built = match bytes(baseline, "Placed") {
        [] => Arc::default(),
        data => embedded(data)?,
    };
    out.approval = approved_id(w).unwrap_or("").into();
    out.approval_name = revision_name(w, &out.approval);
    if let Some(approved) = approved_design(w)? {
        out.approved = approved.data_version == w.data_version
            && survey(&approved)?.is_some()
            && site_key(&approved)? == key
            && compare(w, &approved)?.is_same_build();
    }
    let decisions = record(archive, "Decisions", &out.snapshot).and_then(Tag::fields);
    let decisions = decisions.filter(|d| !d.is_empty());

    let (before, now) = (out.agreed.clone(), out.incoming.clone());
    let furniture = survey_objects(&now, w, delivery_bounds(w), None)?;
    let installed = baseline.map_or(&[][..], |b| b.list_of("Installed"));
    let objects = compare_installations(w, installed, &before, &now)?;
    (out.changes, out.installed, out.groups) = (objects.changes, objects.installed, objects.groups);

    let mut rows: Vec<Difference> = Vec::new();
    let mut add = |out: &mut SiteReview, mut d: Difference, same: bool| -> Result {
        let saved = decisions.and_then(|saved| saved.get(&out.key(&d)));
        if let Some(saved) = saved.filter(|_| decisions.is_some()) {
            let action = usize::try_from(saved.int("Action", 0)).ok();
            let choice = action.and_then(|i| Decision::ALL.get(i)).copied().unwrap_or_default();
            let valid = d.may(choice) || (choice == Decision::Adopt && same);
            if valid && bytes(Some(saved), "Target") == out.target(w, &d, false)? {
                d.decision = choice;
            }
        }
        out.counts[d.status as usize] += 1;
        out.work += i64::from(d.included());
        if rows.len() >= MAX_ROWS {
            fail!("A single comparison supports up to eight million changes and placements.");
        }
        rows.push(d);
        Ok(())
    };

    let guarded = |e: &Tag| {
        let footprint = entity_footprint(e);
        site.protected.iter().any(|b| b.intersects(footprint))
    };
    let mut removals: Vec<String> = Vec::new();
    for i in 0..out.changes.len() {
        let change = &out.changes[i];
        let protected = guarded(&change.incoming) || change.proposed.as_ref().is_some_and(guarded);
        let conflict = protected || change.removal() || change.ambiguous;
        if change.removal() {
            removals.push(change.incoming.text("id").into());
        }
        let d = Difference {
            at: entity_cell(&change.incoming).unwrap_or_default(),
            status: if conflict { Completion::Conflict } else { Completion::Different },
            decision: Decision::Review,
            protected,
            objects: true,
            may_add: false,
            withdrawn: change.removal(),
            change: Some(i as u32),
        };
        add(&mut out, d, false)?;
    }
    let mut places: Vec<Pos> = out.groups.keys().copied().collect();
    places.sort_unstable_by_key(|p| (p.y, p.z, p.x));
    for at in places {
        let [old, seen, wanted] = &out.groups[&at];
        let (planned, seen_key) = (!wanted.is_empty(), object_key(seen)?);
        let changed = objects.missing.contains(&at) || object_key(old)? != seen_key;
        if !planned && !changed {
            continue;
        }
        let same = object_key(wanted)? == seen_key;
        let protected = site.protects(at) || wanted.iter().chain(seen).any(guarded);
        // An object that waits for removal could be the other end of a move, so its new
        // place is not delivered ahead of it.
        let waits = |e: &Tag| removals.iter().any(|id| id == e.text("id"));
        let may_add = furniture.additions.contains(&at) && !wanted.iter().any(waits);
        let status = if protected && (changed || (planned && !same)) {
            Completion::Conflict
        } else if !planned {
            Completion::NewOnSite
        } else if same {
            Completion::Complete
        } else if may_add && !changed {
            Completion::Outstanding
        } else if !seen.is_empty() && object_names(seen) == object_names(wanted) {
            Completion::Different
        } else {
            Completion::Conflict
        };
        let d = Difference {
            at,
            status,
            decision: Decision::Review,
            protected,
            objects: true,
            may_add,
            withdrawn: false,
            change: None,
        };
        add(&mut out, d, same)?;
    }

    let masks = coverage_sections(&w.intent, w.intent.bounds())?;
    let mut keys: Set = masks.keys().copied().collect();
    for from in [w, &*before, &*now] {
        keys.extend(from.chunks.keys());
    }
    let mut keys: Vec<Pos> = keys.into_iter().collect();
    keys.sort_unstable_by_key(|k| (k.y, k.z, k.x));
    for key in keys {
        let mask = masks.get(&key);
        let [design, old, seen, placed] = [w, &*before, &*now, &*built].map(|from| from.chunks.get(&key));
        let at = |chunk: Option<&Arc<Chunk>>, i: usize| chunk.map_or(Id::AIR, |c| c.at(i));
        // The two surveys mostly share their ground.
        let still = match (old, seen) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if still && design.is_none() && mask.is_none() && placed.is_none() {
            continue;
        }
        let tiles = [design, old, seen].iter().any(|c| c.is_some_and(|c| !c.tiles.is_empty()));
        for i in 0..4096 {
            let (wanted, was, is) = (at(design, i), at(old, i), at(seen, i));
            let planned = !wanted.is_air() || mask.is_some_and(|m| m.get(i));
            let withdrawn = !planned && !is.is_air() && !at(placed, i).is_air();
            if !planned && !withdrawn && (still || (was == is && !tiles)) {
                continue;
            }
            let p = key * 16 + local(i);
            let equal = |a: &World, b: &World, x: Id, y: Id| (x == y && !tiles) || same_cell(a, b, p);
            let changed = !still && !equal(&now, &before, is, was);
            if !planned && !changed && !withdrawn {
                continue;
            }
            let same = equal(w, &now, wanted, is);
            let open = planned && !same;
            let protected = site.protects(p) || ((withdrawn || open) && furniture.occupied.contains(&p));
            let status = if withdrawn || (protected && (changed || open)) {
                Completion::Conflict
            } else if !planned {
                Completion::NewOnSite
            } else if same {
                Completion::Complete
            } else if !changed {
                Completion::Outstanding
            } else if comparable(wanted, is) {
                Completion::Different
            } else {
                Completion::Conflict
            };
            let d = Difference {
                at: p,
                status,
                decision: Decision::Review,
                protected,
                objects: false,
                may_add: false,
                withdrawn,
                change: None,
            };
            add(&mut out, d, same)?;
        }
    }
    rows.sort_unstable_by_key(|d| (d.at.y, d.at.z, d.at.x, d.change, d.objects));
    out.cells = rows;
    Ok(out)
}
fn object_names(objects: &[Tag]) -> String {
    match objects {
        [] => "No object".into(),
        _ => objects.iter().map(|o| o.text("id")).collect::<Vec<_>>().join(", "),
    }
}

/// Record a decision for some rows of a comparison. Run inside an edit named "Review site
/// changes", with automatic connections off.
pub fn resolve_site(w: &mut World, review: &SiteReview, rows: &[usize], choice: Decision) -> Result {
    if review.snapshot.is_empty() || text(archive(w)?, "Current") != review.snapshot {
        fail!("Reload the current survey before deciding.");
    }
    let Some(rows) = rows.iter().map(|i| review.cells.get(*i)).collect::<Option<Vec<_>>>() else {
        fail!("Choose unprotected cells that support this action.")
    };
    if !rows.iter().all(|d| d.may(choice)) {
        fail!("Choose unprotected cells that support this action.");
    }
    if rows.len() != 1 && rows.iter().any(|d| d.change.is_some()) {
        fail!("Confirm each installed object separately.");
    }
    let mut cleared = Vec::new();
    for d in &rows {
        let p = d.at;
        if d.change.is_none() && choice == Decision::Clear {
            if !w.get(p).is_air() || w.intent.clears(p) {
                fail!("The draft changed. Review the withdrawn block again.");
            }
            cleared.push(p);
        } else if choice == Decision::Adopt && d.objects {
            let [_, seen, wanted] = review.groups.get(&p).cloned().unwrap_or_default();
            for e in &wanted {
                let Some(i) = w.entities.iter().position(|other| other == e) else {
                    fail!("The draft changed. Review these furnishings again.")
                };
                w.entities_mut().remove(i);
            }
            stamp_entities(w, &seen, Pos::ZERO, false)?;
        } else if choice == Decision::Adopt {
            let id = review.incoming.get(p);
            w.put(p, Id::AIR)?;
            if id.is_air() {
                cleared.push(p);
            } else {
                w.put_with(p, id, review.incoming.tile(p).cloned())?;
            }
        }
    }
    clear_cells(&mut w.intent, cleared)?;
    let time = timestamp();
    for d in rows {
        let decision = Tag::map([
            ("Action", (choice as i32).into()),
            ("Target", blob(review.target(w, d, choice == Decision::Adopt)?)),
            ("Time", time.as_str().into()),
        ]);
        let all = entry(entry(archive_mut(w), "Decisions"), &review.snapshot);
        all.set(&review.key(d), decision);
    }
    Ok(())
}

/// Try a record on a copy, so an archive that has grown too large is refused before the
/// project changes.
fn rehearse(w: &World, add: impl FnOnce(&mut World)) -> Result {
    let mut complete = w.snapshot();
    add(&mut complete);
    project_bytes(&complete).map(drop)
}

/// "Mirror X then 90°"
pub fn orientation_label(orientation: u8) -> String {
    format!(
        "{}{}°",
        if orientation & 4 != 0 { "Mirror X then " } else { "" },
        90 * i32::from(orientation & 3)
    )
}
/// "0, 60, 0   to   15, 70, 15"
pub fn extent(area: Area) -> String {
    format!("{}   to   {}", coords(area.lo, ", "), coords(area.hi, ", "))
}
/// Where a new survey goes. The builder checks it before the import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alignment {
    pub site: Area,
    /// The survey in its own coordinates.
    pub incoming: Area,
    pub orientation: u8,
    /// The lower corner after turning.
    pub origin: Pos,
}
impl Alignment {
    pub fn suggested(w: &World, incoming: &World) -> Result<Self> {
        let Some(site) = survey(w)? else { fail!("Attach the original site before importing progress.") };
        if incoming.count == 0 {
            fail!("Choose a survey that contains the complete terrain.");
        }
        let bounds = delivery_bounds(incoming);
        // A corrected copy that Strata saved is in place already.
        let orientation = if incoming.description.starts_with(COPY) { 0 } else { site.orientation };
        let origin = if orientation == 0 { bounds.lo } else { site.anchor };
        Ok(Self { site: site.terrain.bounds(), incoming: bounds, orientation, origin })
    }
    /// The box of the survey once it is imported.
    pub fn aligned(&self) -> Area {
        let s = self.incoming.size();
        Area::sized(self.origin, if self.orientation & 1 == 0 { s } else { Pos::new(s.z, s.y, s.x) })
    }
}

/// A survey of the site as it is now, made on a worker and then added in an instant.
#[derive(Clone, Debug)]
pub struct SurveyRecord {
    pub id: String,
    record: Tag,
}
impl SurveyRecord {
    pub fn new(w: &World, incoming: &World, anchor: Pos, orientation: u8) -> Result<Self> {
        let key = site_key(w)?;
        let archive = archive(w)?;
        let agreed = text(archive, "Agreed");
        let same_site = bytes(record(archive, "Surveys", agreed), "Site") == key;
        // Turned and moved the same way as the first survey.
        let mut aligned = World::default();
        attach_survey(&mut aligned, incoming, anchor, orientation)?;
        let data = bytes(aligned.extensions.get(SURVEY), "Terrain");
        let record = Tag::map([
            ("Name", incoming.title.as_str().into()),
            ("Time", timestamp().into()),
            ("Anchor", point(anchor)),
            ("Orientation", i32::from(orientation).into()),
            ("Previous", if same_site { agreed } else { "" }.into()),
            ("Site", blob(key)),
            ("Data", blob(data)),
        ]);
        let made = Self { id: new_uid(), record };
        rehearse(w, |w| made.clone().add(w))?;
        Ok(made)
    }
    /// Run inside an edit named "Import construction survey".
    pub fn add(self, w: &mut World) {
        let archive = archive_mut(w);
        archive.set("Version", 1).set("Current", self.id.as_str());
        entry(archive, "Surveys").set(&self.id, self.record);
    }
}
/// Make and add a survey record in one go, and return its id.
pub fn record_survey(w: &mut World, incoming: &World, anchor: Pos, orientation: u8) -> Result<String> {
    let made = SurveyRecord::new(w, incoming, anchor, orientation)?;
    let id = made.id.clone();
    made.add(w);
    Ok(id)
}

/// The current survey as the baseline for the next comparison.
#[derive(Clone, Debug)]
pub struct Agreement {
    survey: String,
    fields: Compound,
}
impl Agreement {
    pub const QUESTION: &str = "Use this survey as the agreed baseline for the next comparison? Prior \
                                snapshots stay in the archive.";

    pub fn new(w: &World) -> Result<Self> {
        let review = reconcile_site(w)?;
        if review.snapshot.is_empty() {
            fail!("Import the current site first.");
        }
        if let Some(change) = review.changes.first() {
            fail!(
                "Import a fresh survey showing the corrected objects before agreeing a baseline.\n{}",
                change.instructions()
            );
        }
        if !review.installed.is_empty() && !review.approved {
            fail!("Approve the design before recording its installed objects.");
        }
        let Some(site) = survey(w)? else { fail!("Attach an original survey first.") };
        let mut built = World::default();
        for d in review.cells.iter().filter(|d| d.decision != Decision::Preserve) {
            if !matches!(d.status, Completion::Complete | Completion::Outstanding) {
                fail!("Resolve the remaining site differences before adopting a new baseline.");
            }
            let id = w.get(d.at);
            let placed = !d.objects && d.status == Completion::Complete && !id.is_air();
            if placed && !same_cell(&site.terrain, w, d.at) {
                built.put(d.at, id)?;
            }
        }
        let placed = if built.count > 0 { project_bytes(&built)? } else { Vec::new() };
        let Tag::Map(fields) = Tag::map([
            ("Installed", Tag::list(review.installed)),
            ("ApprovalId", review.approval.as_str().into()),
            ("Placed", blob(placed)),
        ]) else {
            return Ok(Self { survey: review.snapshot, fields: Compound::new() });
        };
        let made = Self { survey: review.snapshot, fields };
        rehearse(w, |w| made.clone().add(w))?;
        Ok(made)
    }
    /// Run inside an edit named "Agree site survey".
    pub fn add(self, w: &mut World) {
        let archive = archive_mut(w);
        archive.set("Agreed", self.survey.as_str());
        entry(entry(archive, "Surveys"), &self.survey).fields_mut().extend(self.fields);
    }
}
/// Agree the current survey in one go.
pub fn agree_survey(w: &mut World) -> Result {
    Agreement::new(w)?.add(w);
    Ok(())
}

/// The approved work that is still open, as a project of its own.
pub fn remaining_work(w: &World) -> Result<World> {
    reconcile_site(w)?.remaining_work(w)
}
impl SiteReview {
    /// The approved work of this comparison that is still open.
    pub fn remaining_work(&self, w: &World) -> Result<World> {
        if !self.approved {
            fail!("Approve this design and its site before issuing work.");
        }
        let mut out = World {
            title: format!("{} · Remaining work", w.title),
            author: w.author.clone(),
            data_version: w.data_version,
            description: format!("Approval {} · Survey {}", self.approval, self.snapshot),
            ..World::default()
        };
        let mut package = Tag::map([
            ("Approval", self.approval.as_str().into()),
            ("Survey", self.snapshot.as_str().into()),
        ]);
        Phases::read(w)?.save(&mut out)?;
        let blocked = self.changes.len();
        if blocked > 0 {
            package.set("BlockedObjects", blocked as i32);
            out.description += &format!(" · {blocked} installed object changes excluded. Resurvey required.");
        }
        out.extensions_mut().insert("WorkPackage".into(), package);
        let mut clears = Vec::new();
        for d in self.cells.iter().filter(|d| d.included()) {
            let p = d.at;
            if d.objects {
                let wanted = self.groups.get(&p).map_or(&[][..], |g| &g[2]);
                stamp_entities(&mut out, wanted, Pos::ZERO, false)?;
            } else if w.get(p).is_air() {
                clears.push(p);
            } else {
                out.put_with(p, w.get(p), w.tile(p).cloned())?;
            }
        }
        clear_cells(&mut out.intent, clears)?;
        let Some(site) = survey(w)? else { fail!("Attach an original survey first.") };
        check_supports(&self.incoming, &out, &site.protected)?;
        // What should hold an object up may itself be unresolved and missing here.
        let objects = survey_objects(&self.incoming, &out, delivery_bounds(&out), None)?;
        let open = |g: &&ObjectGroup| !g.design.is_empty() && !objects.additions.contains(&g.at);
        if let Some(group) = objects.groups.iter().find(open) {
            let at = coords(group.at, ", ");
            fail!("Resolve the placement and support at {at} before issuing this object.");
        }
        Ok(out)
    }
    /// The question before a package goes into the archive.
    pub fn issue_question(&self, package: &World) -> Result<String> {
        let area = delivery_bounds(package);
        let mut out = format!(
            "Archive {}, {} and {} for the approved design? Unresolved cells are \
             excluded.",
            amount(package.count, "block"),
            amount(clear_count(package, area)?, "removal"),
            match package.entities.len() {
                1 => "1 entity".into(),
                n => format!("{n} entities"),
            }
        );
        if let Some(change) = self.changes.first() {
            out += &format!(
                "\n\n{} installed object changes still block sign-off.\n{}",
                self.changes.len(),
                change.instructions()
            );
        }
        let checks = check_build(package, area, Around::Site(&self.incoming), 0);
        if let Some(issue) = checks.issues.first() {
            out += &format!(
                "\n\n{} build checks need attention. First finding at {}\n{}",
                checks.count,
                coords(issue.at, ", "),
                issue.reason
            );
        }
        Ok(out)
    }
    /// The whole incoming survey with only the confirmed corrections. For changes that no
    /// paste can make.
    pub fn corrected_copy(&self, w: &World) -> Result<World> {
        if !self.approved || self.changes.is_empty() {
            fail!("Approve the revised design and review the installed objects first.");
        }
        let Some(site) = survey(w)? else { fail!("Attach an original survey first.") };
        let mut entities: Vec<Option<Tag>> = self.incoming.entities.iter().cloned().map(Some).collect();
        let mut replacements = World::default();
        for d in &self.cells {
            let Some(change) = d.change.and_then(|i| self.changes.get(i as usize)) else { continue };
            if d.protected || d.decision == Decision::Review {
                fail!("Confirm every installed object change first.\n{}", change.instructions());
            }
            let slot = &mut entities[change.index];
            let Some(to) = &change.proposed else {
                *slot = None;
                continue;
            };
            // New words leave the display where it is, with its identity, even when
            // another one shares its cell.
            if let (Some(words), "minecraft:text_display") = (to.get("text"), change.incoming.text("id")) {
                let mut edited = change.incoming.clone();
                edited.set("text", words.clone());
                if object_key([&edited])? == object_key([to])? {
                    *slot = Some(edited);
                    continue;
                }
            }
            *slot = None;
            replacements.entities_mut().push(to.clone());
        }
        let mut copy = self.incoming.snapshot();
        *copy.entities_mut() = entities.into_iter().flatten().collect();
        let checked = survey_objects(&copy, &replacements, delivery_bounds(&replacements), None)?;
        let open = |g: &&ObjectGroup| !g.design.is_empty() && !checked.additions.contains(&g.at);
        if let Some(group) = checked.groups.iter().find(open) {
            fail!("Check for an occupied or unsupported replacement at {}.", coords(group.at, ", "));
        }
        check_supports(&copy, &replacements, &site.protected)?;
        let added = replacements.entities.clone();
        drop(checked);
        stamp_entities(&mut copy, &added, Pos::ZERO, false)?;
        copy.title += " · Corrected copy";
        copy.description = format!("{COPY}{} · Survey {}", self.approval, self.snapshot);
        Ok(copy)
    }
}
/// The corrected copy of the current survey.
pub fn corrected_survey_copy(w: &World) -> Result<World> {
    reconcile_site(w)?.corrected_copy(w)
}
/// A corrected copy always goes to a new file in a complete format.
pub fn check_copy_path(path: &Path) -> Result {
    if path.exists() {
        fail!("Choose a new file to keep the survey and previous copies intact.");
    }
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !["strata", "bp", "litematic"].contains(&&*extension) {
        fail!("Use a .strata, .bp or .litematic file for the corrected copy.");
    }
    Ok(())
}
/// Shown after a corrected copy was saved, under "Saved complete site copy".
pub const COPY_NOTICE: &str = "This file contains the entire incoming survey with the confirmed object \
                               corrections. Open it separately. Pasting over an existing site would \
                               duplicate objects. Verify placement and import a fresh survey before sign-off.";

/// The phases of a package, or one for everything.
fn package_plan(package: &World) -> Result<Phases> {
    let mut plan = Phases::read(package)?;
    if plan.rows.is_empty() {
        plan.rows.push(Phase::new("Remaining work", "Remaining work", Vec::new()));
    }
    Ok(plan)
}
/// Put a marker block in every cell to clear. Only for lists and paper.
fn mark_removals(package: &World, paper: &mut World) -> Result {
    let marker = block(REMOVE[0]);
    let masks = coverage_sections(&package.intent, package.intent.bounds())?;
    let mut keys: Vec<Pos> = masks.keys().copied().collect();
    keys.sort_unstable_by_key(|k| (k.y, k.z, k.x));
    for key in keys {
        for i in (0..4096).filter(|i| masks[&key].get(*i)) {
            let p = key * 16 + local(i);
            if package.get(p).is_air() {
                paper.put(p, marker)?;
            }
        }
    }
    Ok(())
}
fn assigned_work(package: &World) -> Result<Audit> {
    let plan = package_plan(package)?;
    let ready = |audit: Audit| -> Result<Audit> {
        if let (false, Some(p)) = (audit.ready(), audit.gap.or(audit.conflict)) {
            fail!(
                "Assign each placement, furnishing and excavation once in Construction phases. Check {}.",
                coords(p, ", ")
            );
        }
        Ok(audit)
    };
    let mut audit = ready(audit_phases(package, &plan)?)?;
    if package.extensions.get("WorkPackage").is_some_and(|p| p.int("BlockedObjects", 0) != 0) {
        audit.revision = package.description.clone();
    }
    if !package.intent.is_empty() {
        let mut removals = World::default();
        mark_removals(package, &mut removals)?;
        let removed = ready(audit_as(&removals, &plan, String::new())?)?;
        for (phase, n) in plan.rows.iter().zip(removed.assigned).filter(|(_, n)| *n > 0) {
            let actions = &mut audit.crews.entry(phase.crew.clone()).or_default().actions;
            *actions.entry(REMOVE[1].into()).or_default() += n;
        }
    }
    Ok(audit)
}
/// "Materials CSV…" of a package.
pub fn work_inventory(package: &World) -> Result<String> {
    crew_inventory(&assigned_work(package)?)
}
/// "Sheets PDF…" of a package, with the cells to clear.
pub fn work_sheets(package: &World) -> Result<Sheets> {
    let mut paper = package.snapshot();
    mark_removals(package, &mut paper)?;
    print_phases(&paper, &package_plan(package)?)
}

/// The same work, however the file was compressed or ordered.
fn same_package(a: &World, b: &World) -> Result<bool> {
    let chunks = || {
        let same = |(key, c): (&Pos, &Arc<Chunk>)| b.chunks.get(key).is_some_and(|d| c == d);
        a.chunks.len() == b.chunks.len() && a.chunks.iter().all(same)
    };
    Ok(a.title == b.title
        && a.author == b.author
        && a.description == b.description
        && a.data_version == b.data_version
        && a.entities == b.entities
        && a.parts == b.parts
        && a.extensions == b.extensions
        && chunks()
        && a.intent.bounds() == b.intent.bounds()
        && coverage_sections(&a.intent, a.intent.bounds())?
            == coverage_sections(&b.intent, b.intent.bounds())?)
}
/// A package made on a worker and then added to the archive in an instant.
#[derive(Clone, Debug)]
pub struct WorkPackage {
    pub id: String,
    pub world: Arc<World>,
    /// None when the archive has the same package already.
    record: Option<Tag>,
}
impl WorkPackage {
    pub fn new(w: &World) -> Result<Self> {
        let review = reconcile_site(w)?;
        let work = review.remaining_work(w)?;
        if work.count == 0 && work.intent.is_empty() && work.entities.is_empty() {
            if let Some(change) = review.changes.first() {
                fail!(
                    "A paste cannot remove installed objects. Use Save corrected copy and import a fresh \
                     survey.\n{}",
                    change.instructions()
                );
            }
            fail!("There is no approved work to issue.");
        }
        if !Phases::read(&work)?.rows.is_empty() {
            assigned_work(&work)?;
        }
        let data = project_bytes(&work)?;
        let world = embedded(&data)?;
        let saved = archive(w)?.and_then(|a| a.get("Packages")).and_then(Tag::fields);
        for (id, record) in saved.into_iter().flatten() {
            // A damaged old package does not stop a new one.
            if snapshot(Some(record)).is_ok_and(|old| same_package(&old, &world).unwrap_or(false)) {
                return Ok(Self { id: id.clone(), world, record: None });
            }
        }
        let record = Tag::map([
            ("Time", timestamp().into()),
            ("Survey", review.snapshot.as_str().into()),
            ("Approval", review.approval.as_str().into()),
            ("Data", blob(data)),
        ]);
        let made = Self { id: new_uid(), world, record: Some(record) };
        rehearse(w, |w| made.clone().add(w))?;
        Ok(made)
    }
    /// Run inside an edit named "Issue work package".
    pub fn add(self, w: &mut World) {
        if let Some(record) = self.record {
            entry(archive_mut(w), "Packages").set(&self.id, record);
        }
    }
}
/// Issue the remaining work in one go, and return the package's id.
pub fn issue_work(w: &mut World) -> Result<String> {
    let made = WorkPackage::new(w)?;
    let id = made.id.clone();
    made.add(w);
    Ok(id)
}

/// A line of the "Survey and work package archive".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveItem {
    pub id: String,
    /// A work package, or a survey.
    pub package: bool,
    pub label: String,
}
/// Newest first.
pub fn archive_items(w: &World) -> Result<Vec<ArchiveItem>> {
    let archive = archive(w)?;
    let agreed = text(archive, "Agreed");
    let mut out = Vec::new();
    for (group, package) in [("Surveys", false), ("Packages", true)] {
        let records = archive.and_then(|a| a.get(group)).and_then(Tag::fields);
        for (id, record) in records.into_iter().flatten() {
            let mut label = format!("{}    ", record.text("Time"));
            if package {
                label += &format!("Package   ·   {}", revision_name(w, record.text("Approval")));
            } else {
                label += &format!("Survey   ·   {}", record.text("Name"));
            }
            if !package && id == agreed {
                label += "   ·   Agreed";
            }
            out.push(ArchiveItem { id: id.clone(), package, label });
        }
    }
    out.sort_by(|a, b| b.label.cmp(&a.label));
    Ok(out)
}
/// A record of the archive, opened.
#[derive(Clone, Debug)]
pub struct ArchiveData {
    pub world: Arc<World>,
    pub note: String,
    /// The package is what would be issued now, so every format can be saved. Other
    /// records only go into a project file.
    pub current: bool,
}
/// Open a record. This compares the site again, so ask from a worker.
pub fn open_archive(w: &World, item: &ArchiveItem) -> Result<ArchiveData> {
    let archive = archive(w)?;
    let named = |id| record(archive, "Surveys", id).map_or("", |r| r.text("Name"));
    let record = record(archive, if item.package { "Packages" } else { "Surveys" }, &item.id);
    let world = snapshot(record)?;
    let current = item.package
        && text(record, "Survey") == text(archive, "Current")
        && text(record, "Approval") == approved_id(w).unwrap_or("")
        && remaining_work(w)
            .and_then(|now| embedded(&project_bytes(&now)?))
            .and_then(|now| same_package(&world, &now))
            .unwrap_or(false);
    let area = delivery_bounds(&world);
    let name = match item.package {
        true => format!(
            "Approved {}   ·   Survey {}",
            revision_name(w, text(record, "Approval")),
            named(text(record, "Survey"))
        ),
        false => format!("Read-only survey {}", named(&item.id)),
    };
    let mut note = format!(
        "{}   ·   {}   ·   {}   ·   {}\n{}",
        name,
        amount(world.count, "block"),
        amount(clear_count(&world, area)?, "removal"),
        amount(world.entities.len() as i64, "object"),
        extent(area)
    );
    if item.package && !current {
        note += "\nHistorical package. Check the latest survey and issue remaining work before placement.";
    }
    Ok(ArchiveData { world, note, current })
}

/// Which rows the table shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    NeedsReview,
    All,
    Status(Completion),
}
impl Filter {
    pub const ALL: [Self; 7] = [
        Self::NeedsReview,
        Self::All,
        Self::Status(Completion::Complete),
        Self::Status(Completion::Outstanding),
        Self::Status(Completion::Different),
        Self::Status(Completion::Conflict),
        Self::Status(Completion::NewOnSite),
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsReview => "Needs review",
            Self::All => "All cells",
            Self::Status(status) => status.label(),
        }
    }
}
fn cell_text(w: &World, p: Pos) -> String {
    let data = w.tile(p).map_or(String::new(), |t| format!("  ·  {}", describe_detail(Some(t))));
    format!("{}{data}", w.get(p).name())
}
fn object_text(objects: &[Tag]) -> String {
    match objects {
        [] => "No object".into(),
        _ => objects.iter().map(|o| describe_detail(Some(o))).collect::<Vec<_>>().join(", "),
    }
}
/// What the "Construction progress" window shows.
impl SiteReview {
    pub const COLUMNS: [&'static str; 6] =
        ["Status", "X, Y, Z", "Last agreed", "Incoming site", "Current design", "Action"];

    /// A survey was imported.
    pub fn ready(&self) -> bool {
        !self.snapshot.is_empty()
    }
    /// Rows of `cells` that a filter shows.
    pub fn matching(&self, filter: Filter) -> Vec<usize> {
        let shown = |d: &Difference| match filter {
            Filter::NeedsReview => d.needs_review(),
            Filter::All => true,
            Filter::Status(status) => d.status == status,
        };
        self.cells.iter().enumerate().filter(|(_, d)| shown(d)).map(|(i, _)| i).collect()
    }
    /// "✓  Complete   1,234"
    pub fn total(&self, status: Completion) -> String {
        format!("{}  {}   {}", status.symbol(), status.label(), number(self.counts[status as usize]))
    }
    pub fn heading(&self) -> String {
        if !self.ready() {
            return "Import a complete, aligned survey to compare the site with the design.".into();
        }
        let state = match self.approved {
            true => format!("Approved {}", self.approval_name),
            false => "Draft changes".into(),
        };
        format!("Agreed   {}     ·     Survey   {}     ·     {state}", self.agreed.title, self.incoming.title)
    }
    pub fn note(&self) -> String {
        if !self.ready() {
            "The original site and approved revisions stay unchanged.".into()
        } else if self.changes.is_empty() {
            format!(
                "{} ready. Select rows to decide. Unresolved cells stay out of packages.",
                amount(self.work, "location")
            )
        } else {
            format!(
                "{}. Axiom and Litematica cannot remove an existing object by \
                 pasting. Confirm each identity, save a complete corrected copy and import a fresh survey. \
                 These changes stay out of placement packages.",
                amount(self.changes.len() as i64, "blocking object change")
            )
        }
    }
    /// Shown instead of an empty table.
    pub fn empty_text(&self, filter: Filter) -> &'static str {
        if !self.ready() {
            "Import a survey to check construction progress."
        } else if self.cells.is_empty() {
            "No cells to compare in this survey."
        } else if filter == Filter::NeedsReview {
            "No locations need review."
        } else {
            "No cells match this filter."
        }
    }
    /// The six columns of a row. `w` is the project that was compared.
    pub fn row(&self, w: &World, i: usize) -> [String; 6] {
        let Some(d) = self.cells.get(i) else { return Default::default() };
        let p = d.at;
        let mut action = if d.protected {
            "Protected"
        } else if d.included() {
            "Include"
        } else if d.status == Completion::Complete {
            "Done"
        } else {
            d.decision.label()
        };
        let [agreed, site, design] = if let Some(change) = self.change(d) {
            action = if d.protected {
                "Protected · blocked"
            } else if d.decision != Decision::Review {
                "Await fresh survey"
            } else if change.ambiguous {
                "Check identity"
            } else if change.removal() {
                "Remove from copy"
            } else {
                "Replace in copy"
            };
            [Some(&change.agreed), Some(&change.incoming), change.proposed.as_ref()].map(describe_detail)
        } else if d.objects {
            let settled = matches!(d.status, Completion::Complete | Completion::NewOnSite);
            if !d.may_add && !d.protected && !settled {
                action = "Review in place";
            }
            self.groups.get(&p).map_or_else(Default::default, |g| g.each_ref().map(|list| object_text(list)))
        } else {
            let design = if d.withdrawn {
                action = if d.decision == Decision::Preserve {
                    "Keep as context"
                } else if d.protected {
                    "Protected · keep"
                } else {
                    "Keep or mark for removal"
                };
                "Withdrawn from design".into()
            } else if !w.get(p).is_air() {
                cell_text(w, p)
            } else if w.intent.clears(p) {
                "Clear".into()
            } else {
                "Leave untouched".into()
            };
            [cell_text(&self.agreed, p), cell_text(&self.incoming, p), design]
        };
        let status = format!("{}  {}", d.status.symbol(), d.status.label());
        [status, coords(p, ", "), agreed, site, design, action.into()]
    }
    /// The installed object that a row is about.
    pub fn change(&self, d: &Difference) -> Option<&ObjectChange> {
        self.changes.get(d.change? as usize)
    }
    /// The box under the table when one row is selected.
    pub fn details(&self, w: &World, i: usize) -> String {
        let [_, _, agreed, site, design, _] = self.row(w, i);
        match self.cells.get(i).and_then(|d| self.change(d)) {
            Some(change) => format!("Agreed    {agreed}\n{}", change.instructions()),
            None => format!("Agreed    {agreed}\nIncoming    {site}\nDesign    {design}"),
        }
    }
    /// Whether an action is available for these rows. Installed objects go one by one.
    pub fn available(&self, rows: &[usize], choice: Decision) -> bool {
        let rows: Vec<_> = rows.iter().filter_map(|i| self.cells.get(*i)).collect();
        !rows.is_empty()
            && (rows.len() == 1 || rows.iter().all(|d| d.change.is_none()))
            && rows.iter().all(|d| d.may(choice))
    }
    pub fn can_agree(&self) -> bool {
        self.ready() && self.changes.is_empty()
    }
    pub fn can_approve(&self) -> bool {
        self.ready() && !self.approved
    }
    pub fn can_issue(&self) -> bool {
        self.ready() && self.approved && self.work > 0
    }
    pub fn can_save_copy(&self) -> bool {
        let open = |d: &Difference| d.change.is_some() && d.decision == Decision::Review;
        self.approved && !self.changes.is_empty() && !self.cells.iter().any(open)
    }
}
