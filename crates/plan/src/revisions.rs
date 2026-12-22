//! Named checkpoints of a project, the approved design, and comments pinned to places.

use crate::installed::changed_details;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use strata_core::format::{load_project, project_bytes};
use strata_core::intent::{Bits, Region, coverage_sections};
use strata_core::meta::{area as area_tag, new_uid, point, read_area, read_point};
use strata_core::parts::{compose_orientation, oriented_local, take_utf16, validate_parts};
use strata_core::survey::survey;
use strata_core::world::same_cell;
use strata_core::{
    Area, Id, Intent, Map, Pos, Result, Tag, World, coords, fail, local, offset, reading_order, section,
    try_block,
};

const HISTORY: &str = "History";
const NOTES: &str = "Notes";
const RECONCILIATION: &str = "Reconciliation";

/// The current time as "2026-12-17T23:42:15.176Z".
pub fn timestamp() -> String {
    iso_time(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))
}
fn iso_time(milliseconds: u64) -> String {
    let (seconds, ms) = (milliseconds / 1000, milliseconds % 1000);
    let (days, s) = (seconds / 86_400, seconds % 86_400);
    // Count years from March, so the leap day comes last.
    let z = days + 719_468;
    let (era, day) = (z / 146_097, z % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let m = (5 * rest + 2) / 153;
    let (date, month) = (rest - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let year = era * 400 + year + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}.{ms:03}Z", s / 3600, s / 60 % 60, s % 60)
}
/// The moment that `timestamp` wrote, or None for other text.
pub fn moment(iso: &str) -> Option<SystemTime> {
    let shape = iso.len() == 24 && iso.ends_with('Z') && iso.is_ascii();
    let number = |at: std::ops::Range<usize>| iso.get(at)?.parse::<u64>().ok();
    let (year, month, date) = (number(0..4)?, number(5..7)?, number(8..10)?);
    if !shape || year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&date) {
        return None;
    }
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + date - 1 - 719_468;
    let seconds = days * 86_400 + number(11..13)? * 3600 + number(14..16)? * 60 + number(17..19)?;
    Some(UNIX_EPOCH + Duration::from_millis(seconds * 1000 + number(20..23)?))
}
/// Open a project stored inside another. The last few stay decoded, since dialogs ask
/// for the same ones again and again.
pub fn embedded(bytes: &[u8]) -> Result<Arc<World>> {
    static RECENT: Mutex<Vec<(Vec<u8>, Arc<World>)>> = Mutex::new(Vec::new());
    let recent = || RECENT.lock().unwrap_or_else(|e| e.into_inner());
    {
        let mut recent = recent();
        if let Some(i) = recent.iter().position(|(b, _)| b == bytes) {
            let entry = recent.remove(i);
            recent.push(entry);
            return Ok(recent.last().map(|(_, w)| w.clone()).unwrap_or_default());
        }
    }
    let world = Arc::new(load_project(bytes)?);
    let mut recent = recent();
    if recent.len() >= 6 {
        recent.remove(0);
    }
    recent.push((bytes.to_vec(), world.clone()));
    Ok(world)
}

/// Camera, plane, hotbar and lighting saved with a checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedView {
    pub target: [f64; 3],
    pub yaw: f64,
    pub pitch: f64,
    pub distance: f64,
    pub ortho: bool,
    /// The layers above the plane are hidden.
    pub clip: bool,
    pub shadows: bool,
    pub grid: bool,
    /// The survey is shown.
    pub terrain: bool,
    pub night: bool,
    pub plane: Pos,
    pub axis: usize,
    /// The nine blocks of the hotbar and the active one.
    pub palette: Vec<Id>,
    pub slot: usize,
    pub selection: Option<Area>,
    /// What the builder saw it with. Older checkpoints do not say.
    pub client: Option<Client>,
}
/// Where the textures came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Client {
    /// Java version, or "" without a client.
    pub version: String,
    /// File name of the resource pack, or "".
    pub pack: String,
    /// SHA-256 of the pack in hexadecimal, or "".
    pub pack_hash: String,
}
impl SavedView {
    pub fn to_tag(&self) -> Tag {
        let mut t = Tag::map([
            ("X", self.target[0].into()),
            ("Y", self.target[1].into()),
            ("Z", self.target[2].into()),
            ("Yaw", self.yaw.into()),
            ("Pitch", self.pitch.into()),
            ("Distance", self.distance.into()),
            ("Ortho", i32::from(self.ortho).into()),
            ("Clip", i32::from(self.clip).into()),
            ("Shadows", i32::from(self.shadows).into()),
            ("Grid", i32::from(self.grid).into()),
            ("Terrain", i32::from(self.terrain).into()),
            ("Night", i32::from(self.night).into()),
            ("Plane", point(self.plane)),
            ("Axis", (self.axis as i32).into()),
            ("Slot", (self.slot as i32).into()),
            ("Palette", Tag::list(self.palette.iter().map(|id| id.name().into()).collect())),
        ]);
        if let Some(client) = &self.client {
            t.set("Client", client.version.as_str());
            t.set("Pack", client.pack.as_str());
            t.set("PackSHA256", client.pack_hash.as_str());
        }
        if let Some(area) = self.selection {
            t.set("Selection", area_tag(area));
        }
        t
    }
    /// Checks everything before it returns, so a damaged view changes nothing.
    pub fn from_tag(tag: &Tag) -> Result<Self> {
        let number = |key, limit: f64| match tag.get(key) {
            Some(Tag::Double(v)) if v.is_finite() && v.abs() <= limit => Ok(*v),
            _ => fail!("Invalid saved view."),
        };
        let far = 1e8;
        let target = [number("X", far)?, number("Y", far)?, number("Z", far)?];
        let distance = number("Distance", 2e8)?;
        let (yaw, pitch) = (number("Yaw", 1e6)?, number("Pitch", 1.58)?);
        let plane = read_point(tag.get("Plane"))?;
        let (axis, palette) = (tag.int("Axis", 0), tag.list_of("Palette"));
        if !(0..=2).contains(&axis) || distance <= 0.0 || palette.len() != 9 {
            fail!("Invalid checkpoint camera or palette");
        }
        let on = |key, fallback| tag.int(key, fallback) != 0;
        let text = |key| tag.text(key).to_owned();
        Ok(Self {
            target,
            yaw,
            pitch,
            distance,
            ortho: on("Ortho", 0),
            clip: on("Clip", 0),
            shadows: on("Shadows", 0),
            grid: on("Grid", 0),
            terrain: on("Terrain", 1),
            night: on("Night", 0),
            plane,
            axis: axis as usize,
            palette: palette.iter().map(|t| try_block(t.as_str().unwrap_or(""))).collect::<Result<_>>()?,
            slot: tag.int("Slot", 0).clamp(0, 8) as usize,
            selection: tag.get("Selection").map(|t| read_area(Some(t))).transpose()?,
            client: tag.has("Client").then(|| Client {
                version: text("Client"),
                pack: text("Pack"),
                pack_hash: text("PackSHA256"),
            }),
        })
    }
    fn differs(&self, now: &Client) -> bool {
        self.client.as_ref().is_some_and(|c| c.version != now.version || c.pack_hash != now.pack_hash)
    }
    /// A message after recalling a view that was made with other textures.
    pub fn client_warning(&self, now: &Client) -> Option<String> {
        let saved = self.client.as_ref().filter(|_| self.differs(now))?;
        let pack = if saved.pack_hash.is_empty() { "default resources" } else { &saved.pack };
        Some(format!(
            "Client preview differs · Check Java {} and {pack} in View → Client preview",
            saved.version
        ))
    }
    /// "Saved view · Day · Java 26.3 · Default", or None for older checkpoints.
    pub fn summary(&self, now: &Client) -> Option<String> {
        let saved = self.client.as_ref()?;
        let version = if saved.version.is_empty() { "unavailable" } else { &saved.version };
        let pack = if saved.pack_hash.is_empty() { "Default" } else { &saved.pack };
        let light = if self.night { "Night" } else { "Day" };
        let other = if self.differs(now) { " · Local resources differ" } else { "" };
        Some(format!("Saved view · {light} · Java {version} · {pack}{other}"))
    }
}

/// One record of the archive, without its design.
#[derive(Clone, Debug, PartialEq)]
pub struct Revision {
    pub id: String,
    pub name: String,
    /// UTC, "2026-12-17T23:42:15.176Z".
    pub created: String,
    /// The revision that was approved when this one was made, or "".
    pub parent: String,
    /// It is the approved design now.
    pub approved: bool,
    /// It was saved as an approval, though another may have followed.
    pub was_approved: bool,
}
impl Revision {
    /// The line in the list of revisions.
    pub fn label(&self) -> String {
        let state = match self {
            Self { approved: true, .. } => "    ✓ Approved",
            Self { was_approved: true, .. } => "    Previously approved",
            _ => "",
        };
        format!("{}    {}{state}", self.created, self.name)
    }
}
fn record<'a>(w: &'a World, id: &str) -> Option<&'a Tag> {
    w.extensions.get(HISTORY)?.get("Records")?.get(id)
}
/// Newest first.
pub fn revisions(w: &World) -> Vec<Revision> {
    let current = approved_id(w);
    let records = w.extensions.get(HISTORY).and_then(|h| h.get("Records")).and_then(Tag::fields);
    let mut all: Vec<_> = records
        .into_iter()
        .flatten()
        .map(|(id, r)| Revision {
            id: id.clone(),
            name: r.text("Name").to_owned(),
            created: r.text("Created").to_owned(),
            parent: r.text("Parent").to_owned(),
            approved: Some(id.as_str()) == current,
            was_approved: r.int("Approved", 0) != 0,
        })
        .collect();
    all.sort_by(|a, b| (&b.created, &b.name, &b.id).cmp(&(&a.created, &a.name, &a.id)));
    all
}
/// The name of a revision, or the start of its id when it is gone.
pub fn revision_name(w: &World, id: &str) -> String {
    let name = record(w, id).map_or("", |r| r.text("Name"));
    if name.is_empty() { id.chars().take(8).collect() } else { name.to_owned() }
}
/// The id of the approved revision.
pub fn approved_id(w: &World) -> Option<&str> {
    w.extensions.get(HISTORY).map(|h| h.text("Approved")).filter(|id| !id.is_empty())
}
/// The design of a revision. Decoding a large one takes time, so ask from a worker.
pub fn revision_design(w: &World, id: &str) -> Result<Option<Arc<World>>> {
    match record(w, id).and_then(|r| r.get("Design")) {
        Some(Tag::Bytes(bytes)) => embedded(bytes).map(Some),
        _ => Ok(None),
    }
}
pub fn approved_design(w: &World) -> Result<Option<Arc<World>>> {
    approved_id(w).map_or(Ok(None), |id| revision_design(w, id))
}
pub fn revision_view(w: &World, id: &str) -> Result<SavedView> {
    match record(w, id).and_then(|r| r.get("View")) {
        Some(view) => SavedView::from_tag(view),
        None => fail!("Invalid saved view."),
    }
}

/// A finished record, made on a worker and then added to the project in an instant.
#[derive(Clone, Debug)]
pub struct Checkpoint {
    pub id: String,
    approve: bool,
    record: Tag,
}
impl Checkpoint {
    /// Encode a snapshot of the project. Slow for large builds. `approve` also makes it
    /// the design that later work is measured against.
    pub fn new(w: &World, name: &str, approve: bool, view: &SavedView) -> Result<Self> {
        let name = name.trim();
        if name.is_empty() {
            fail!("Give this revision a name.");
        }
        let mut picture = w.snapshot();
        let extensions = picture.extensions_mut();
        extensions.remove(HISTORY);
        extensions.remove(RECONCILIATION);
        let record = Tag::map([
            ("Name", take_utf16(name, 160).into()),
            ("Created", timestamp().into()),
            ("Parent", approved_id(w).unwrap_or("").into()),
            ("Design", Tag::Bytes(project_bytes(&picture)?)),
            ("View", view.to_tag()),
            ("Approved", i32::from(approve).into()),
        ]);
        let checkpoint = Self { id: new_uid(), approve, record };
        // The whole archive has to fit into a project that opens again.
        let mut complete = w.snapshot();
        checkpoint.clone().add(&mut complete);
        project_bytes(&complete)?;
        Ok(checkpoint)
    }
    /// Run inside an edit named "Checkpoint" or "Approve revision", while the project is
    /// still the one this was made from.
    pub fn add(self, w: &mut World) {
        let history = w.extensions_mut().entry(HISTORY.into()).or_default();
        if self.approve {
            history.set("Approved", self.id.as_str());
        }
        history.fields_mut().field("Records").set(&self.id, self.record);
    }
}
/// Make and add a checkpoint in one go, and return its id.
pub fn checkpoint(w: &mut World, name: &str, approve: bool, view: &SavedView) -> Result<String> {
    let made = Checkpoint::new(w, name, approve, view)?;
    let id = made.id.clone();
    made.add(w);
    Ok(id)
}

/// Replace blocks, parts, objects, cleared cells and project data inside the active edit.
pub fn adopt(w: &mut World, replacement: &World) -> Result {
    validate_parts(&replacement.parts)?;
    survey(replacement)?;
    if w.active.is_none() {
        fail!("Restoring a revision requires an edit.");
    }
    w.adopt(replacement)
}
/// Bring back the design of a revision inside an edit named "Restore revision", with
/// automatic connections off. The archive stays, and so do the current comments.
pub fn restore(w: &mut World, id: &str) -> Result {
    if w.active.is_none() {
        fail!("Restore a checkpoint inside a project edit.");
    }
    let Some(design) = revision_design(w, id)? else { fail!("Unable to find the chosen revision.") };
    let mut restored = design.snapshot();
    for key in [HISTORY, RECONCILIATION, NOTES] {
        if let Some(kept) = w.extensions.get(key) {
            restored.extensions_mut().insert(key.into(), kept.clone());
        }
    }
    if let Some(edit) = &mut w.active {
        edit.allow_detail_change = true;
    }
    adopt(w, &restored)
}

/// How a cell differs between two designs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellChange {
    Added,
    Removed,
    /// Another state or other contents.
    Updated,
    /// Empty in both, but only one of them clears the site there.
    Clear,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub added: i64,
    pub removed: i64,
    pub updated: i64,
    pub changed_intent: i64,
    /// Any difference in the lists of objects or parts.
    pub objects: bool,
    pub parts: bool,
    /// The first `SAMPLES` changed cells from the bottom up.
    pub samples: Vec<Pos>,
}
pub const SAMPLES: usize = 512;

impl Comparison {
    /// The same design. Phases, prices, comments and protected areas do not count.
    pub fn is_same(&self) -> bool {
        self.is_same_build() && !self.parts
    }
    /// The same blocks, cleared cells and objects, whatever the parts are.
    pub fn is_same_build(&self) -> bool {
        self.added + self.removed + self.updated + self.changed_intent == 0 && !self.objects
    }
    pub fn summary(&self) -> String {
        let mut text = format!(
            "{} added   ·   {} changed   ·   {} removed   ·   {} clear instructions changed",
            self.added, self.updated, self.removed, self.changed_intent
        );
        if self.objects {
            text += "\nEntity data changed";
        }
        if self.parts {
            text += "\nPart layout or settings changed";
        }
        text
    }
}
/// Compare two designs. Sections they share cost nothing.
pub fn compare(from: &World, to: &World) -> Result<Comparison> {
    compare_each(from, to, |_, _| {})
}
/// The same, and show every changed cell, section by section from the bottom up.
pub fn compare_each(from: &World, to: &World, mut each: impl FnMut(Pos, CellChange)) -> Result<Comparison> {
    let mut out = Comparison {
        objects: !Arc::ptr_eq(&from.entities, &to.entities) && from.entities != to.entities,
        parts: !Arc::ptr_eq(&from.parts, &to.parts) && from.parts != to.parts,
        ..Comparison::default()
    };
    // The highest sample is on top, so a lower one can take its place.
    let mut samples: BinaryHeap<(i32, i32, i32)> = BinaryHeap::with_capacity(SAMPLES + 1);
    let mut found = |p: Pos, change: CellChange| {
        *match change {
            CellChange::Added => &mut out.added,
            CellChange::Removed => &mut out.removed,
            CellChange::Updated => &mut out.updated,
            CellChange::Clear => &mut out.changed_intent,
        } += 1;
        let key = reading_order(p);
        if samples.len() < SAMPLES {
            samples.push(key);
        } else if samples.peek().is_some_and(|top| key < *top) {
            samples.pop();
            samples.push(key);
        }
        each(p, change);
    };
    let mut keys = from.sorted_sections();
    keys.extend(to.chunks.keys().filter(|k| !from.chunks.contains_key(*k)));
    keys.sort_unstable_by_key(|k| reading_order(*k));
    for key in keys {
        let (a, b) = (from.chunks.get(&key), to.chunks.get(&key));
        if let (Some(a), Some(b)) = (a, b)
            && Arc::ptr_eq(a, b)
        {
            continue;
        }
        for i in 0..4096 {
            let (old, new) = (a.map_or(Id::AIR, |c| c.at(i)), b.map_or(Id::AIR, |c| c.at(i)));
            let p = key * 16 + local(i);
            match (old.is_air(), new.is_air()) {
                (true, true) => {}
                (true, false) => found(p, CellChange::Added),
                (false, true) => found(p, CellChange::Removed),
                _ => {
                    let data = |c: Option<&Arc<_>>| {
                        c.is_some_and(|c: &Arc<strata_core::world::Chunk>| !c.tiles.is_empty())
                    };
                    let same = old == new && !data(a) && !data(b);
                    if !same && !same_cell(from, to, p) {
                        found(p, CellChange::Updated);
                    }
                }
            }
        }
    }
    intent_differences(
        &from.intent,
        &to.intent,
        |_| true,
        |key, old, new| {
            let (a, b) = (from.chunks.get(&key), to.chunks.get(&key));
            let empty = |i: usize| [a, b].iter().all(|c| c.is_none_or(|c| c.at(i).is_air()));
            for i in (0..4096).filter(|i| old.get(*i) != new.get(*i) && empty(*i)) {
                found(key * 16 + local(i), CellChange::Clear);
            }
        },
    )?;
    let cells = samples.into_sorted_vec();
    out.samples = cells.into_iter().map(|(y, z, x)| Pos::new(x, y, z)).collect();
    Ok(out)
}
/// Sections whose cleared cells differ, from the bottom up, with one bit for each cell. `relevant`
/// leaves out sections that do not matter.
pub(crate) fn intent_differences(
    from: &Intent,
    to: &Intent,
    relevant: impl Fn(Pos) -> bool,
    mut each: impl FnMut(Pos, &Bits, &Bits),
) -> Result {
    if Arc::ptr_eq(&from.regions, &to.regions) {
        return Ok(());
    }
    // Regions that both have cannot change a cell, so only look where another one is.
    let mut keys = BTreeMap::new();
    for (own, other) in [(from, to), (to, from)] {
        let mut known: Map<Vec<&Region>> = Map::default();
        other.regions.iter().for_each(|r| known.entry(r.area.lo).or_default().push(r));
        let shared = |r: &&Region| known.get(&r.area.lo).is_some_and(|there| there.contains(r));
        for region in own.regions.iter().filter(|r| !shared(r)) {
            if region.area.sections().volume() > 150_001.0 {
                fail!("Placement spans too many sections. Export a smaller selection.");
            }
            keys.extend(
                region.area.sections().cells().filter(|k| relevant(*k)).map(|k| (reading_order(k), k)),
            );
        }
    }
    let none = Bits::new(4096);
    for key in keys.into_values() {
        let cells = Area::of_section(key);
        let (old, new) = (coverage_sections(from, cells)?, coverage_sections(to, cells)?);
        let (old, new) = (old.get(&key).unwrap_or(&none), new.get(&key).unwrap_or(&none));
        if old != new {
            each(key, old, new);
        }
    }
    Ok(())
}
/// Clear single cells, with one region for each section. Everything that reads the regions
/// goes through all of them, so thousands of one cell each would make a project slow.
pub(crate) fn clear_cells(intent: &mut Intent, cells: impl IntoIterator<Item = Pos>) -> Result {
    let mut found: Vec<(Pos, Bits, Area)> = Vec::new();
    let mut sections: Map<usize> = Map::default();
    for p in cells {
        let i = *sections.entry(section(p)).or_insert_with(|| {
            found.push((section(p), Bits::new(4096), Area::EMPTY));
            found.len() - 1
        });
        let (_, bits, area) = &mut found[i];
        bits.set(offset(p), true);
        area.add(p);
    }
    for (key, bits, area) in found {
        let whole = bits.count() as f64 == area.volume();
        let mask = (!whole).then(|| Arc::new(bits));
        let region = Region { name: String::new(), area: Area::of_section(key), mask };
        intent.append(&Intent::from(vec![region]).clipped(area, Pos::ZERO))?;
    }
    Ok(())
}
/// The line for a changed cell: "1, 2, 3    minecraft:stone → minecraft:bricks", or what
/// changed inside a block that stayed.
pub fn cell_line(from: &World, to: &World, p: Pos) -> String {
    let (old, new) = (from.get(p), to.get(p));
    let what = if old == new {
        let data = |w: &World| w.tile(p).map_or_else(Tag::default, |t| (**t).clone());
        let id = new.name().split('[').next().unwrap_or_default();
        format!("{id}    {}", changed_details(&data(from), &data(to)).replace('\n', "    "))
    } else {
        format!("{} → {}", old.name(), new.name())
    };
    format!("{}    {what}", coords(p, ", "))
}

/// A comment on a place. On a part it moves, turns and mirrors with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub id: String,
    pub area: Area,
    pub text: String,
    /// The revision that was approved when it was written, or "".
    pub revision: String,
}
impl Pin {
    /// The caption in the view.
    pub fn caption(&self) -> String {
        let words = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("Review   ·   {}", take_utf16(&words, 52))
    }
    /// The line in the list of comments.
    pub fn label(&self) -> String {
        format!("{}    {}", coords(self.area.lo, ", "), self.text)
    }
}
/// Pin a comment inside an edit named "Pin comment".
pub fn pin(w: &mut World, area: Option<Area>, text: &str) -> Result {
    let Some(area) = area.filter(|a| a.valid() && !text.trim().is_empty()) else {
        fail!("Select a location and enter a comment.");
    };
    let mut note = Tag::map([
        ("Area", area_tag(area)),
        ("Text", take_utf16(text.trim(), 2000).into()),
        ("Revision", approved_id(w).unwrap_or("").into()),
    ]);
    let home = w.parts.iter().enumerate().find_map(|(part, p)| {
        p.occurrences().enumerate().find(|(_, b)| b.contains(area)).map(|(i, frame)| (part, i, frame))
    });
    if let Some((index, occurrence, frame)) = home {
        let part = &w.parts[index];
        let mut orientation = 0;
        note.set("Part", part.uid.as_str());
        if let Some(i) = occurrence.checked_sub(1) {
            orientation = part.copies[i].orientation;
            let uid = part.copies[i].uid.clone().unwrap_or_else(new_uid);
            note.set("CopyId", uid.as_str());
            if part.copies[i].uid.is_none() {
                w.parts_mut()[index].copies[i].uid = Some(uid);
            }
        }
        let basis = compose_orientation(orientation, w.parts[index].basis);
        note.set("Source", point(frame.lo));
        note.set("Size", point(frame.size()));
        note.set("Basis", i32::from(basis));
    }
    w.extensions_mut().entry(NOTES.into()).or_default().set(&new_uid(), note);
    Ok(())
}
fn inverse_orientation(o: u8) -> u8 {
    if o & 4 != 0 { o } else { (4 - o) & 3 }
}
fn read_pin(w: &World, id: &str, note: &Tag) -> Result<Pin> {
    let mut area = read_area(note.get("Area"))?;
    let part = w.parts.iter().find(|p| p.uid == note.text("Part"));
    // The source, or the copy with this id wherever it is in the list now.
    let frame = part.and_then(|part| match note.get("CopyId") {
        None => Some((part.source, compose_orientation(0, part.basis))),
        Some(uid) => {
            let uid = uid.as_str()?;
            let i = part.copies.iter().position(|c| c.uid.as_deref() == Some(uid))?;
            Some((part.copy_area(i), compose_orientation(part.copies[i].orientation, part.basis)))
        }
    });
    if let Some((frame, now)) = frame {
        let (from, size) = (read_point(note.get("Source"))?, read_point(note.get("Size"))?);
        let then = (note.int("Basis", 0) & 7) as u8;
        let turn = compose_orientation(now, inverse_orientation(then));
        let moved = |p: Pos| frame.lo + oriented_local(p - from, size, turn);
        area = Area::new(moved(area.lo), moved(area.hi));
    }
    if !area.valid() || !area.legal() {
        fail!("Invalid project coordinate");
    }
    let text = |key| note.text(key).to_owned();
    Ok(Pin { id: id.to_owned(), area, text: text("Text"), revision: text("Revision") })
}
/// All comments where they are now. Damaged ones are left out.
pub fn pins(w: &World) -> Vec<Pin> {
    let notes = w.extensions.get(NOTES).and_then(Tag::fields);
    notes.into_iter().flatten().filter_map(|(id, note)| read_pin(w, id, note).ok()).collect()
}
