//! Drafts of one approved project: merging two of them, sharing them through a folder,
//! and the library of components.

use crate::delivery::{Refusal, validate_site};
use crate::revisions::{
    Checkpoint, Comparison, SavedView, approved_design, approved_id, clear_cells, compare, intent_differences,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};
use strata_core::format::{load_file, project_bytes, save_atomic, write_file};
use strata_core::objects::{delivery_bounds, entity_cell};
use strata_core::parts::{new_uid, source_part, validate_parts};
use strata_core::pattern::Stamp;
use strata_core::world::same_cell;
use strata_core::{Area, Map, Part, Pattern, Pos, Result, Tag, World, amount, coords, fail, local, nbt};

const MAX_CHANGES: usize = 3_000_000;
const MAX_CONFLICTS: usize = 5000;
/// Cells of peers to outline in the view.
pub const MAX_REMOTE: usize = 384;
pub const MAX_CLASHES: usize = 128;
/// Data that is never merged as a setting.
const KEPT: [&str; 3] = ["History", "Reconciliation", "Notes"];

// ---- Merging ----

/// Something that both drafts changed in different ways.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeConflict {
    pub key: String,
    pub label: String,
    pub ours: String,
    pub theirs: String,
    /// Set for a block.
    pub at: Option<Pos>,
}
/// By key of a conflict: true takes the peer's version, false keeps ours.
pub type Choices = BTreeMap<String, bool>;

#[derive(Clone, Debug)]
pub struct MergePlan {
    /// Our draft with the peer's changes. An open conflict keeps our version.
    pub result: World,
    pub conflicts: Vec<MergeConflict>,
    /// How many cells come from the peer, and the lowest of them.
    pub incoming: i64,
    pub remote: Vec<Pos>,
    /// Why the result does not fit its parts or site. Checked once no conflict is open.
    pub problem: Option<Refusal>,
}
impl MergePlan {
    pub fn ready(&self) -> bool {
        self.conflicts.is_empty() && self.problem.is_none()
    }
}

/// "minecraft:chest + data", "Clear" or "Leave untouched".
fn material(w: &World, p: Pos) -> String {
    let id = w.get(p);
    if !id.is_air() {
        return format!("{}{}", id.name(), if w.tile(p).is_some() { " + data" } else { "" });
    }
    if w.intent.clears(p) { "Clear" } else { "Leave untouched" }.into()
}
fn same(a: &World, b: &World, p: Pos) -> bool {
    same_cell(a, b, p) && (!a.get(p).is_air() || a.intent.clears(p) == b.intent.clears(p))
}
/// Cells the peer changed, from the bottom up, without those that we have too.
fn incoming_cells(base: &World, ours: &World, theirs: &World) -> Result<Vec<Pos>> {
    let mut cells = Vec::new();
    let mut add = |p: Pos| {
        if cells.len() <= MAX_CHANGES && !same(base, theirs, p) && !same(ours, theirs, p) {
            cells.push(p);
        }
    };
    let mut done: Map<()> = Map::default();
    for key in base.chunks.keys().chain(theirs.chunks.keys()) {
        let (old, new) = (base.chunks.get(key), theirs.chunks.get(key));
        let equal = matches!((old, new), (Some(a), Some(b)) if Arc::ptr_eq(a, b) || a == b);
        if !equal && done.insert(*key, ()).is_none() {
            (0..4096).for_each(|i| add(*key * 16 + local(i)));
        }
    }
    // Cleared cells can be where no version has ever had a block.
    intent_differences(
        &base.intent,
        &theirs.intent,
        |key| !done.contains_key(&key),
        |key, old, new| {
            (0..4096).filter(|i| old.get(*i) != new.get(*i)).for_each(|i| add(key * 16 + local(i)));
        },
    )?;
    if cells.len() > MAX_CHANGES {
        fail!("Review the project in smaller branches (up to three million changes).");
    }
    cells.sort_unstable_by_key(|p| (p.y, p.z, p.x));
    Ok(cells)
}

/// Objects by identity, or by kind, place and order when they have none.
fn objects(w: &World) -> Result<BTreeMap<String, &Tag>> {
    let mut found = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for e in w.entities.iter() {
        let mut id = Tag::default();
        for name in ["UUID", "uuid", "UUIDMost", "UUIDLeast"] {
            if let Some(part) = e.get(name) {
                id.set(name, part.clone());
            }
        }
        let key = if id.fields().is_none_or(|f| f.is_empty()) {
            let place = entity_cell(e).map_or("unknown".into(), |p| coords(p, "  "));
            let stem = format!("{} {place}", e.text("id"));
            let n = seen.entry(stem.clone()).or_default();
            *n += 1;
            format!("{stem} {n}")
        } else {
            let hash = Sha256::digest(nbt::encode(&id)?);
            hash.iter().map(|b| format!("{b:02x}")).collect()
        };
        if found.insert(key, e).is_some() {
            fail!("An entity UUID occurs more than once. Resolve the duplicate first.");
        }
    }
    Ok(found)
}

struct Merger<'a> {
    choices: &'a Choices,
    conflicts: Vec<MergeConflict>,
}
impl Merger<'_> {
    /// Whether to take the peer's version. Without a choice this is a conflict.
    fn take(&mut self, key: String, conflict: impl FnOnce(String) -> MergeConflict) -> bool {
        self.choices.get(&key).copied().unwrap_or_else(|| {
            self.conflicts.push(conflict(key));
            false
        })
    }
    /// Merge named things as whole units.
    fn combine<'a, T: PartialEq>(
        &mut self,
        category: &str,
        base: &BTreeMap<String, &'a T>,
        ours: &BTreeMap<String, &'a T>,
        theirs: &BTreeMap<String, &'a T>,
    ) -> BTreeMap<String, &'a T> {
        let mut merged = ours.clone();
        for name in base.keys().chain(theirs.keys()).collect::<BTreeSet<_>>() {
            let (old, mine, new) = (base.get(name), ours.get(name), theirs.get(name));
            if new == old || new == mine {
                continue;
            }
            let version = |there: bool, text: &str| if there { text } else { "Removed" }.to_owned();
            let take = mine == old
                || self.take(format!("{category}/{name}"), |key| MergeConflict {
                    key,
                    label: format!("{category}   ·   {name}"),
                    ours: version(mine.is_some(), "Local version"),
                    theirs: version(new.is_some(), "Peer version"),
                    at: None,
                });
            match new {
                Some(new) if take => drop(merged.insert(name.clone(), new)),
                None if take => drop(merged.remove(name)),
                _ => {}
            }
        }
        merged
    }
}

/// Bring the changes of a peer into our draft. Both start from the same approved design.
/// What only one side changed is taken. What both changed needs a choice.
pub fn merge_drafts(ours: &World, theirs: &World, choices: &Choices) -> Result<MergePlan> {
    if approved_id(ours).is_none() || approved_id(ours) != approved_id(theirs) {
        fail!("Both drafts need the same approved checkpoint. Fork the approved project before editing.");
    }
    let Some(base) = approved_design(ours)? else { fail!("The common revision is missing.") };
    let mut merger = Merger { choices, conflicts: vec![] };
    let mut out = ours.snapshot();
    let (mut incoming, mut remote, mut changed) = (0, vec![], vec![]);
    // The peer's list of cleared regions can only be used as it is while nothing of ours is in it.
    let mut whole_mask = ours.intent == base.intent;
    for p in incoming_cells(&base, ours, theirs)? {
        let differs = ours.intent.clears(p) != theirs.intent.clears(p);
        let take = same(&base, ours, p)
            || merger.take(format!("block/{}", coords(p, "  ")), |key| MergeConflict {
                key,
                label: coords(p, ", "),
                ours: material(ours, p),
                theirs: material(theirs, p),
                at: Some(p),
            });
        if !take {
            whole_mask &= !differs;
            continue;
        }
        if remote.len() < MAX_REMOTE {
            remote.push(p);
        }
        incoming += 1;
        let (id, tile) = (theirs.get(p), theirs.tile(p));
        if tile.is_none() && out.tile(p).is_some() {
            out.put(p, strata_core::Id::AIR)?; // The same state would keep its data.
        }
        out.put_with(p, id, tile.cloned())?;
        if differs {
            changed.push(p);
        }
    }
    if whole_mask {
        out.intent = theirs.intent.clone();
    } else {
        // Named regions that nobody touched stay whole. Neighbors along X are cut out together.
        let (cleared, left): (Vec<_>, Vec<_>) = changed.into_iter().partition(|p| theirs.intent.clears(*p));
        for run in left.chunk_by(|a, b| *b == *a + Pos::X) {
            out.intent.mark(Area::new(run[0], run[run.len() - 1]), false, "")?;
        }
        clear_cells(&mut out.intent, cleared)?;
    }

    fn parts(w: &World) -> BTreeMap<String, &Part> {
        w.parts.iter().map(|p| (p.uid.clone(), p)).collect()
    }
    let mut merged = merger.combine("Part", &parts(&base), &parts(ours), &parts(theirs));
    let order = ours.parts.iter().chain(theirs.parts.iter());
    let list: Vec<Part> = order.filter_map(|p| merged.remove(&p.uid)).cloned().collect();
    out.parts = Arc::new(list);

    if theirs.entities != base.entities && ours.entities != theirs.entities {
        let list = merger.combine("Object", &objects(&base)?, &objects(ours)?, &objects(theirs)?);
        out.entities = Arc::new(list.into_values().cloned().collect());
    }

    fn settings(w: &World) -> BTreeMap<String, &Tag> {
        let own = w.extensions.iter().filter(|(name, _)| !KEPT.contains(&name.as_str()));
        own.map(|(name, value)| (name.clone(), value)).collect()
    }
    let merged = merger.combine("Settings", &settings(&base), &settings(ours), &settings(theirs));
    let mut extensions: BTreeMap<String, Tag> = merged.into_iter().map(|(k, v)| (k, v.clone())).collect();
    for name in KEPT {
        if let Some(value) = ours.extensions.get(name) {
            extensions.insert(name.into(), value.clone());
        }
    }
    if let Some(theirs) = theirs.extensions.get("Notes").and_then(Tag::fields) {
        let notes = extensions.entry("Notes".into()).or_default().fields_mut();
        for (id, note) in theirs {
            if !notes.contains_key(id) {
                notes.insert(id.clone(), note.clone());
            }
        }
    }
    out.extensions = Arc::new(extensions);

    let mut problem = None;
    if merger.conflicts.is_empty() {
        problem = validate_parts(&out.parts).map_err(Refusal::from).and_then(|()| validate_site(&out)).err();
    }
    Ok(MergePlan { result: out, conflicts: merger.conflicts, incoming, remote, problem })
}

/// The dialog "Compare drafts": every conflict and which side to use.
#[derive(Clone, Debug)]
pub struct DraftReview {
    ours: World,
    theirs: Arc<World>,
    /// Every conflict, also after it has a choice.
    pub rows: Vec<MergeConflict>,
    pub choices: Choices,
    pub plan: MergePlan,
    /// What merging would change in our draft.
    pub comparison: Comparison,
}
impl DraftReview {
    pub const COLUMNS: [&'static str; 4] = ["Conflict", "This draft", "Peer draft", "Use"];
    pub const USES: [&'static str; 3] = ["Choose…", "This draft", "Peer draft"];

    pub fn new(ours: &World, theirs: Arc<World>) -> Result<Self> {
        let plan = merge_drafts(ours, &theirs, &Choices::new())?;
        if plan.conflicts.len() > MAX_CONFLICTS {
            fail!("Resolve the large overlapping regions in smaller branches before merging.");
        }
        let comparison = compare(ours, &plan.result)?;
        let (ours, rows) = (ours.snapshot(), plan.conflicts.clone());
        Ok(Self { ours, theirs, rows, choices: Choices::new(), plan, comparison })
    }
    /// Use the peer's version (true) or ours for some rows, or None to decide later.
    pub fn choose(&mut self, rows: impl IntoIterator<Item = usize>, take: Option<bool>) -> Result {
        for row in rows.into_iter().filter_map(|i| self.rows.get(i)) {
            match take {
                Some(take) => self.choices.insert(row.key.clone(), take),
                None => self.choices.remove(&row.key),
            };
        }
        self.plan = merge_drafts(&self.ours, &self.theirs, &self.choices)?;
        self.comparison = compare(&self.ours, &self.plan.result)?;
        Ok(())
    }
    pub fn heading(&self) -> String {
        if let Some(problem) = &self.plan.problem {
            return problem.message.clone();
        }
        format!(
            "{}    ·    {}\nDouble-click a block to frame it. The approved revision and \
             peer branch will remain unchanged.",
            amount(self.plan.conflicts.len() as i64, "unresolved conflict"),
            self.comparison.summary()
        )
    }
    /// The line for one of `plan.remote`.
    pub fn incoming_line(&self, p: Pos) -> String {
        format!("{}    {} → {}", coords(p, ", "), material(&self.ours, p), material(&self.plan.result, p))
    }
    /// Get everything ready that takes time. Then `Merge::apply` changes the project.
    pub fn merge(&self, view: &SavedView) -> Result<Merge> {
        if !self.plan.conflicts.is_empty() {
            fail!("Resolve all conflicts before merging.");
        }
        if let Some(problem) = &self.plan.problem {
            return Err(problem.clone().into());
        }
        // A branch to return to, even after closing the project.
        let checkpoint = Checkpoint::new(&self.ours, "Before merge", false, view)?;
        Ok(Merge { ours: self.ours.clone(), result: self.plan.result.clone(), checkpoint })
    }
}

/// A finished merge.
#[derive(Clone, Debug)]
pub struct Merge {
    ours: World,
    result: World,
    checkpoint: Checkpoint,
}
impl Merge {
    /// The name of the edit. Automatic connections are off in it.
    pub const EDIT: &str = "Merge peer draft";

    /// Run inside the edit. Refuses when the project is no longer the one that was compared.
    pub fn apply(self, w: &mut World) -> Result {
        let (a, b) = (&self.ours, &*w);
        let chunk = |(key, chunk)| b.chunks.get(key).is_some_and(|c| Arc::ptr_eq(c, chunk) || c == chunk);
        let same = a.chunks.len() == b.chunks.len()
            && a.chunks.iter().all(chunk)
            && a.parts == b.parts
            && a.entities == b.entities
            && a.intent == b.intent
            && a.extensions == b.extensions;
        if !same {
            fail!("The draft changed. Compare the drafts again before merging.");
        }
        self.checkpoint.add(w);
        let mut result = self.result;
        if let Some(history) = w.extensions.get("History") {
            result.extensions_mut().insert("History".into(), history.clone());
        }
        crate::revisions::adopt(w, &result)
    }
}

// ---- Sharing through a folder ----

/// How often to look at the shared folder.
pub const INTERVAL: Duration = Duration::from_millis(1250);
/// Failures in a row that may still pass. Windows cannot replace a draft while someone
/// reads it, or open one that is being replaced.
const PATIENCE: u32 = 5;
const SUFFIX: &str = ".draft.strata";

fn file_stem(name: &str) -> Result<String> {
    let mut stem = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            stem.push(c);
        } else if !stem.ends_with('\0') {
            stem.push('\0'); // A run of other characters becomes one dash.
        }
    }
    let mut stem = stem.replace('\0', "-");
    stem.truncate(64);
    if stem.is_empty() || stem == "-" {
        fail!("Name the branch or component using letters or numbers.");
    }
    Ok(stem)
}

/// Another draft in the shared folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerFile {
    pub path: PathBuf,
    /// Why it cannot be shown, or "".
    pub problem: String,
}
impl PeerFile {
    pub fn label(&self) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        if self.problem.is_empty() { name.into_owned() } else { format!("{name}    ·    {}", self.problem) }
    }
}
/// The changes of all peers compared with one state of our draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerView {
    /// `World::revision` of that state.
    pub revision: i64,
    pub peers: Vec<PeerFile>,
    /// Cells to outline in blue and in red.
    pub changed: Vec<Pos>,
    pub clashes: Vec<Pos>,
}
impl PeerView {
    pub const TOAST: &str = "Team updates    ·    Plan → Team review";
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// Replaces the earlier view. The flag asks for `PeerView::TOAST`.
    Peers(PeerView, bool),
    /// Sharing is over, with the text to show. Remove the outlines.
    Ended(String),
}

struct Peer {
    stamp: (SystemTime, u64),
    /// The last version that could be read.
    world: Option<Arc<World>>,
    failures: u32,
    problem: String,
}
/// One shared draft. Everything here reads and writes files, so it belongs on a worker.
/// `Sharing` runs one.
pub struct Session {
    folder: PathBuf,
    file: PathBuf,
    base: String,
    published: Option<i64>,
    failures: u32,
    peers: BTreeMap<PathBuf, Peer>,
    /// Compare again, whether or not a file changed.
    stale: bool,
    last: PeerView,
}
impl Session {
    /// Choose a new file for this draft. It is written by the first `tick`.
    pub fn new(w: &World, folder: &Path, name: &str) -> Result<Self> {
        let Some(base) = approved_id(w) else {
            fail!("Approve a common revision before sharing.");
        };
        if !folder.is_dir() {
            fail!("Select a shared project folder.");
        }
        let folder = std::path::absolute(folder)?;
        let file = folder.join(format!("{}-{}{SUFFIX}", file_stem(name)?, &new_uid()[..10]));
        Ok(Self {
            folder,
            file,
            base: base.into(),
            published: None,
            failures: 0,
            peers: BTreeMap::new(),
            stale: true,
            last: PeerView::default(),
        })
    }
    pub fn file(&self) -> &Path {
        &self.file
    }
    pub fn folder(&self) -> &Path {
        &self.folder
    }
    /// Write our draft if it changed, read the peers that changed, and compare. `revision` is that
    /// of the project `w` was copied from. None means that nothing is new.
    pub fn tick(&mut self, revision: i64, w: &World) -> Option<News> {
        if approved_id(w) != Some(&self.base) {
            return Some(News::Ended("Approval changed    ·    Rejoin to share the new revision".into()));
        }
        let first = self.published.is_none();
        match self.exchange(revision, w) {
            Ok(()) => self.failures = 0,
            // The folder has to work once before sharing starts.
            Err(e) if first => return Some(News::Ended(e.0)),
            Err(e) => {
                self.failures += 1;
                let text = format!("Sharing stopped    ·    {}", e.0);
                return (self.failures >= PATIENCE).then_some(News::Ended(text));
            }
        }
        if !self.stale {
            return None;
        }
        self.stale = false;
        let view = self.compare(revision, w);
        let known = |old: &[Pos], new: &[Pos]| {
            let old: HashSet<&Pos> = old.iter().collect();
            new.iter().all(|p| old.contains(p))
        };
        let toast = !known(&self.last.changed, &view.changed) || !known(&self.last.clashes, &view.clashes);
        self.last = view.clone();
        Some(News::Peers(view, toast))
    }
    fn publish(&mut self, revision: i64, w: &World) -> Result {
        if self.published != Some(revision) {
            save_atomic(&self.file, &project_bytes(w)?)?;
            self.published = Some(revision);
            self.stale = true;
        }
        Ok(())
    }
    fn exchange(&mut self, revision: i64, w: &World) -> Result {
        self.publish(revision, w)?;
        let mut stamps = BTreeMap::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let draft = entry.file_name().to_string_lossy().to_lowercase().ends_with(SUFFIX);
            if !draft || !entry.file_type().is_ok_and(|t| t.is_file()) || entry.path() == self.file {
                continue;
            }
            if let Ok(data) = fs::metadata(entry.path()) {
                stamps.insert(entry.path(), (data.modified()?, data.len()));
            }
        }
        let before = self.peers.len();
        self.peers.retain(|path, _| stamps.contains_key(path));
        self.stale |= self.peers.len() != before;
        for (path, stamp) in stamps {
            let start = || Peer { stamp, world: None, failures: 1, problem: String::new() };
            let new = !self.peers.contains_key(&path);
            let peer = self.peers.entry(path.clone()).or_insert_with(start);
            if peer.stamp != stamp {
                (peer.stamp, peer.failures) = (stamp, 1);
            } else if !new && (peer.failures == 0 || peer.failures > PATIENCE) {
                continue; // Read before, or given up on until it changes.
            }
            match load_file(&path) {
                Ok(file) => {
                    (peer.world, peer.failures) = (Some(Arc::new(file.world)), 0);
                    peer.problem.clear();
                    self.stale = true;
                }
                // A peer that cannot be read is named after a while. It never ends sharing.
                Err(e) => {
                    peer.failures += 1;
                    if peer.failures > PATIENCE {
                        (peer.world, peer.problem) = (None, e.0);
                        self.stale = true;
                    }
                }
            }
        }
        Ok(())
    }
    fn compare(&self, revision: i64, w: &World) -> PeerView {
        let mut view = PeerView { revision, ..PeerView::default() };
        for (path, peer) in &self.peers {
            let mut problem = peer.problem.clone();
            if let Some(world) = peer.world.as_ref().filter(|p| approved_id(p) == Some(&self.base)) {
                match merge_drafts(w, world, &Choices::new()) {
                    Ok(plan) => {
                        view.changed.extend(plan.remote.iter().take(MAX_REMOTE - view.changed.len()));
                        let clashes = plan.conflicts.iter().filter_map(|c| c.at);
                        view.clashes.extend(clashes.take(MAX_CLASHES - view.clashes.len()));
                    }
                    Err(e) => problem = e.0,
                }
            }
            view.peers.push(PeerFile { path: path.clone(), problem });
        }
        view
    }
}

#[derive(Default)]
struct Mail {
    draft: Option<(i64, World)>,
    news: Vec<News>,
    closed: bool,
}
type Post = (Mutex<Mail>, Condvar);
fn open(post: &Post) -> MutexGuard<'_, Mail> {
    post.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sharing in the background. The window only hands over copies and picks up news.
/// Dropping it stops sharing. The last file remains in the folder.
pub struct Sharing {
    pub folder: PathBuf,
    pub file: PathBuf,
    post: Arc<Post>,
    sent: i64,
    thread: Option<JoinHandle<()>>,
}
impl Sharing {
    pub const NOTICE: &str = "Every saved edit, survey and review in this project will be visible in the selected \
        folder.\nSharing stops when you leave this project. The last file remains.\n\nBranch name";

    /// `wake` runs on the worker whenever there is news. The first news also tells whether the
    /// folder could be written.
    pub fn start(w: &World, folder: &Path, name: &str, wake: impl Fn() + Send + 'static) -> Result<Self> {
        let mut session = Session::new(w, folder, name)?;
        let post = Arc::new(Post::default());
        let (theirs, mut draft) = (post.clone(), (w.revision, w.snapshot()));
        let (folder, file) = (session.folder.clone(), session.file.clone());
        let work = move || {
            loop {
                let next = Instant::now() + INTERVAL;
                if let Some(news) = session.tick(draft.0, &draft.1) {
                    let ended = matches!(news, News::Ended(_));
                    open(&theirs).news.push(news);
                    wake();
                    if ended {
                        return;
                    }
                }
                let mut mail = open(&theirs);
                while !mail.closed {
                    let wait = next.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        break;
                    }
                    let woken = theirs.1.wait_timeout(mail, wait);
                    mail = woken.unwrap_or_else(PoisonError::into_inner).0;
                }
                if mail.closed {
                    // The others see the very last edits too.
                    let last = mail.draft.take();
                    drop(mail);
                    if let Some((revision, w)) = last.filter(|(_, w)| approved_id(w) == Some(&session.base)) {
                        let _ = session.publish(revision, &w);
                    }
                    return;
                }
                draft = mail.draft.take().unwrap_or(draft);
            }
        };
        let thread = std::thread::Builder::new().name("team".into()).spawn(work)?;
        Ok(Self { folder, file, post, sent: w.revision, thread: Some(thread) })
    }
    /// Hand over the project if it changed. Costs next to nothing, so call it at any time.
    pub fn update(&mut self, w: &World) {
        if w.active.is_none() && w.revision != self.sent {
            self.sent = w.revision;
            open(&self.post).draft = Some((w.revision, w.snapshot()));
        }
    }
    /// What happened since the last call, oldest first.
    pub fn news(&mut self) -> Vec<News> {
        std::mem::take(&mut open(&self.post).news)
    }
    /// Stop and wait for a write in progress, before the program closes.
    pub fn finish(mut self) {
        self.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
    fn close(&self) {
        open(&self.post).closed = true;
        self.post.1.notify_all();
    }
}
impl Drop for Sharing {
    fn drop(&mut self) {
        self.close();
    }
}

// ---- Components ----

/// A selection with its complete parts as a project of its own.
pub fn component(w: &World, area: Area, title: &str) -> Result<World> {
    let pattern = Pattern::copy(w, area, true)?;
    let mut kit = World { title: title.into(), ..World::default() };
    pattern.stamp(&mut kit, Pos::ZERO, Stamp::default())?;
    let whole = Area::sized(Pos::ZERO, pattern.size);
    if source_part(&kit, whole).is_none() {
        kit.parts_mut().push(Part::new(title, whole));
    }
    validate_parts(&kit.parts)?;
    Ok(kit)
}
/// The file for a name that the builder typed, and whether to ask "Replace component?" because
/// the file dialog could not.
pub fn component_path(chosen: &Path) -> (PathBuf, bool) {
    if chosen.extension().is_some_and(|e| e.eq_ignore_ascii_case("strata")) {
        return (chosen.into(), false);
    }
    let mut name = chosen.as_os_str().to_owned();
    name.push(".strata");
    let path = PathBuf::from(name);
    let ask = path.exists();
    (path, ask)
}
/// Save a selection to the component library, named after the file.
pub fn save_component(w: &World, area: Area, path: &Path) -> Result {
    let title = path.file_stem().unwrap_or_default().to_string_lossy();
    let kit = component(w, area, &title)?;
    write_file(&kit, path, delivery_bounds(&kit), None)
}
