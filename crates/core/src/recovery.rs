//! Keeps a copy of unsaved work and finds it again after a crash or power cut.
//!
//! Every window owns one copy, `<id>.strata`, and locks `<id>.lock` beside it. The
//! system releases the lock when the program ends, however that happens.

use crate::format::{load_project, project_bytes, read_file, save_atomic};
use crate::{Error, Result, Tag, World, fail};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// How often to call `Recovery::tick`.
pub const CHECK: Duration = Duration::from_secs(5);
/// Shortest time between two copies.
const PAUSE: Duration = Duration::from_secs(20);
/// Nothing is still being written after this long.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Where the project was saved. Only in the copy.
const ORIGIN: &str = "Recovery";

/// The file that the unsaved work belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    /// Empty when there is none yet.
    pub path: String,
    /// SHA-256 of the file when it was last opened or saved, if that is known.
    pub digest: Option<[u8; 32]>,
}
impl From<&str> for Origin {
    fn from(path: &str) -> Self {
        Self { path: path.to_owned(), digest: None }
    }
}
impl Origin {
    fn to_tag(&self) -> Tag {
        let mut tag = Tag::map([("Path", self.path.as_str().into())]);
        if let Some(digest) = self.digest {
            tag.set("Digest", Tag::Bytes(digest.to_vec()));
        }
        tag
    }
    fn from_tag(tag: &Tag) -> Self {
        let digest = match tag.get("Digest") {
            Some(Tag::Bytes(bytes)) => bytes.as_slice().try_into().ok(),
            _ => None,
        };
        Self { path: tag.text("Path").to_owned(), digest }
    }
}

/// `%LOCALAPPDATA%\Strata\Strata\recovery`, where the versions before 2.0 kept theirs too.
pub fn recovery_folder() -> Option<PathBuf> {
    let folder = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = if cfg!(windows) {
        folder("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        folder("HOME").map(|p| p.join("Library/Application Support"))
    } else {
        folder("XDG_DATA_HOME").or_else(|| folder("HOME").map(|p| p.join(".local/share")))
    };
    Some(data?.join("Strata").join("Strata").join("recovery"))
}

/// The files of one copy, for as long as this program holds their lock.
#[derive(Debug)]
struct Claim {
    copy: PathBuf,
    lock: PathBuf,
    _held: File,
}
impl Claim {
    fn new(folder: &Path, id: &str) -> Option<Self> {
        let (copy, lock) = (folder.join(format!("{id}.strata")), folder.join(format!("{id}.lock")));
        // Versions before 2.0 keep others from opening their lock file.
        let held = OpenOptions::new().write(true).create(true).truncate(false).open(&lock).ok()?;
        held.try_lock().ok()?;
        Some(Self { copy, lock, _held: held })
    }
    fn delete(self) {
        std::fs::remove_file(&self.copy).ok();
    }
}
impl Drop for Claim {
    fn drop(&mut self) {
        std::fs::remove_file(&self.lock).ok();
    }
}

#[derive(Clone, Debug, PartialEq)]
struct State {
    revision: i64,
    title: String,
    author: String,
    description: String,
    origin: Origin,
    data_version: i32,
}
impl State {
    fn of(w: &World, origin: &Origin) -> Self {
        Self {
            revision: w.revision,
            title: w.title.clone(),
            author: w.author.clone(),
            description: w.description.clone(),
            origin: origin.clone(),
            data_version: w.data_version,
        }
    }
}

struct Written {
    result: Result,
    took: Duration,
    finished: Instant,
}
struct Writing {
    thread: JoinHandle<Written>,
    state: State,
    /// The work was saved or discarded meanwhile, so the copy must not stay.
    discard: Arc<AtomicBool>,
}

/// A copy that another run left behind.
#[derive(Debug)]
pub struct Offer {
    /// The project as it was, to load and to mark as modified.
    pub world: World,
    pub origin: Origin,
    pub written: SystemTime,
    pub copy: Held,
}
/// Dropping this leaves the copy for the next start.
#[derive(Debug)]
pub struct Held(Claim);
impl Held {
    pub fn delete(self) {
        self.0.delete();
    }
}

/// The copy of the work in one window. Dropping it waits for a copy being written.
pub struct Recovery {
    folder: PathBuf,
    claim: Option<Claim>,
    kept: Option<State>,
    writing: Option<Writing>,
    warned: bool,
    /// When the last copy was finished, and how long it took.
    last: Option<(Instant, Duration)>,
}
impl Recovery {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into(), claim: None, kept: None, writing: None, warned: false, last: None }
    }
    /// Call this every `CHECK`. The result is a message to show.
    pub fn tick(&mut self, w: &World, origin: &Origin, modified: bool) -> Option<String> {
        let message = self.poll();
        // Leave the disk alone most of the time, even when a project is slow to write.
        let due = |(end, took): (Instant, Duration)| end.elapsed() >= PAUSE.max(took * 10);
        if !self.last.is_none_or(due) {
            return message;
        }
        self.update(w, origin, modified).or(message)
    }
    /// Keep a copy now if there is something new to keep. Returns before it is written.
    pub fn update(&mut self, w: &World, origin: &Origin, modified: bool) -> Option<String> {
        let message = self.poll();
        if self.writing.is_some() {
            return message;
        }
        if !modified {
            self.clear();
            return message;
        }
        // An edit may wait for an answer for hours. Keep what was there before it.
        let before = w.active.is_some().then(|| w.snapshot_before_edit());
        let w = before.as_ref().unwrap_or(w);
        let state = State::of(w, origin);
        if self.kept.as_ref() == Some(&state) {
            return message;
        }
        match self.start(w, state) {
            Ok(writing) => self.writing = Some(writing),
            Err(e) => {
                self.last = Some((Instant::now(), Duration::ZERO));
                return self.warn(Err(e)).or(message);
            }
        }
        message
    }
    fn start(&mut self, w: &World, state: State) -> Result<Writing> {
        if self.claim.is_none() {
            std::fs::create_dir_all(&self.folder).ok();
            self.claim = Claim::new(&self.folder, &uuid::Uuid::new_v4().to_string());
        }
        let Some(claim) = &self.claim else { fail!("Cannot write to {}", self.folder.display()) };
        let mut project = w.snapshot();
        project.extensions_mut().insert(ORIGIN.into(), state.origin.to_tag());
        let file = claim.copy.clone();
        let discard = Arc::new(AtomicBool::new(false));
        let stop = discard.clone();
        let write = move || {
            let start = Instant::now();
            // Few and quiet threads, so that drawing goes on undisturbed.
            let quiet =
                || drop(thread_priority::set_current_thread_priority(thread_priority::ThreadPriority::Min));
            quiet();
            let pool = rayon::ThreadPoolBuilder::new().num_threads(2).start_handler(move |_| quiet()).build();
            let bytes = match pool {
                Ok(pool) => pool.install(|| project_bytes(&project)),
                Err(e) => Err(Error(e.to_string())),
            };
            let result =
                bytes.and_then(|b| if stop.load(Ordering::SeqCst) { Ok(()) } else { save_atomic(&file, &b) });
            Written { result, took: start.elapsed(), finished: Instant::now() }
        };
        let thread = std::thread::Builder::new().name("recovery copy".into()).spawn(write)?;
        Ok(Writing { thread, state, discard })
    }
    /// Show a problem once, until a copy succeeds again.
    fn warn(&mut self, result: Result) -> Option<String> {
        let known = std::mem::replace(&mut self.warned, result.is_err());
        let error = result.err().filter(|_| !known)?;
        Some(format!("Cannot keep a recovery copy    ·    {error}"))
    }
    /// Take in a copy that was finished meanwhile. `tick` and `update` do this too.
    pub fn poll(&mut self) -> Option<String> {
        if self.writing.as_ref()?.thread.is_finished() { self.wait() } else { None }
    }
    /// Wait for a copy that is being written.
    pub fn wait(&mut self) -> Option<String> {
        let Writing { thread, state, discard } = self.writing.take()?;
        let done = thread.join().unwrap_or_else(|_| Written {
            result: Err(Error("The project could not be written.".into())),
            took: Duration::ZERO,
            finished: Instant::now(),
        });
        self.last = Some((done.finished, done.took));
        if discard.load(Ordering::SeqCst) {
            self.remove();
            return None;
        }
        if done.result.is_ok() {
            self.kept = Some(state);
        }
        self.warn(done.result)
    }
    /// The next start will find the work as it was at the last `update`.
    pub fn kept(&self) -> bool {
        self.kept.is_some() && !self.warned
    }
    pub fn busy(&self) -> bool {
        self.writing.is_some()
    }
    /// The work was saved, replaced or discarded, or the window closes normally.
    pub fn clear(&mut self) {
        self.kept = None;
        match &self.writing {
            Some(writing) => writing.discard.store(true, Ordering::SeqCst),
            None => self.remove(),
        }
    }
    fn remove(&mut self) {
        if let Some(claim) = self.claim.take() {
            claim.delete();
        }
    }

    /// The newest copy that no running window owns, and a message about copies that
    /// cannot be opened. After deleting a copy, ask again for the next one.
    pub fn offer(&self) -> (Option<Offer>, Option<String>) {
        self.tidy();
        let mut message = None;
        let entries = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut found: Vec<_> = entries
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("strata")))
            .filter_map(|e| Some((e.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, e.path())))
            .collect();
        found.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.cmp(y)));
        for (written, file) in found {
            let Some(id) = file.file_stem().and_then(|s| s.to_str()) else { continue };
            let Some(claim) = Claim::new(&self.folder, id) else { continue };
            // Its window may have closed since we looked.
            if !file.exists() {
                continue;
            }
            let project = match read_file(&file) {
                // Keep the only copy, but stop offering what cannot be opened.
                Ok(bytes) => load_project(&bytes)
                    .inspect_err(|_| drop(std::fs::rename(&file, file.with_extension("unreadable")))),
                // Another program may hold it for a moment. The next start tries again.
                Err(e) => Err(e),
            };
            match project {
                Ok(mut world) => {
                    let origin = world.extensions_mut().remove(ORIGIN);
                    let origin = origin.as_ref().map(Origin::from_tag).unwrap_or_default();
                    return (Some(Offer { world, origin, written, copy: Held(claim) }), message);
                }
                Err(_) => {
                    let folder = self.folder.display();
                    message = Some(format!("A recovery copy cannot be opened    ·    Kept in {folder}"));
                }
            }
        }
        (None, message)
    }
    /// Remove what programs leave behind that are ended in the middle of a copy.
    fn tidy(&self) {
        for entry in std::fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            let age = entry.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default());
            if !age.is_ok_and(|age| age > DAY) {
                continue;
            }
            if name.starts_with(".strata-") {
                std::fs::remove_file(&path).ok();
            } else if let Some(id) = name.strip_suffix(".lock")
                && !path.with_extension("strata").exists()
            {
                drop(Claim::new(&self.folder, id));
            }
        }
    }
    /// Take over a copy after loading its project, so that the work stays protected
    /// until it is saved. Load first: that clears the copy of the work it replaces.
    pub fn adopt(&mut self, copy: Held, w: &World, origin: &Origin) {
        self.wait();
        self.remove();
        self.claim = Some(copy.0);
        self.kept = Some(State::of(w, origin));
    }
}
impl Drop for Recovery {
    fn drop(&mut self) {
        self.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pos, block};

    fn files(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).unwrap().map(|e| e.unwrap());
        let mut names: Vec<_> =
            entries.filter(|e| e.path().is_file()).map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
    fn copy(folder: &Path) -> World {
        let names: Vec<_> = files(folder).into_iter().filter(|n| n.ends_with(".strata")).collect();
        assert_eq!(names.len(), 1);
        load_project(&read_file(&folder.join(&names[0])).unwrap()).unwrap()
    }
    fn edit(w: &mut World, p: Pos, name: &str) {
        w.edit("Edit", |w| w.put(p, block(name))).unwrap();
    }

    #[test]
    fn keeps_unsaved_work() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path().join("made/when needed");
        let path = folder.join("saved/house.strata").to_str().unwrap().to_owned();
        let path = Origin { path, digest: Some([7; 32]) };
        let mut r = Recovery::new(&folder);
        let mut w = World::default();
        assert_eq!(r.update(&w, &path, false), None);
        assert!(!r.busy() && !folder.exists(), "nothing to keep without changes");
        edit(&mut w, Pos::ZERO, "stone");
        assert_eq!(r.tick(&w, &path, true), None);
        assert!(r.busy());
        assert_eq!(r.wait(), None);
        let saved = copy(&folder);
        assert_eq!((files(&folder).len(), saved.get(Pos::ZERO)), (2, block("stone")));
        assert_eq!(Origin::from_tag(&saved.extensions[ORIGIN]), path);
        assert!(w.extensions.is_empty(), "only the copy says where the project was");
        assert!(r.offer().0.is_none(), "never offer a copy that another window is using");
        w.title = "Renamed".into();
        assert!(r.tick(&w, &path, true).is_none() && !r.busy(), "20 seconds between copies");
        r.last = Some((Instant::now().checked_sub(PAUSE).unwrap(), Duration::ZERO));
        r.tick(&w, &path, true);
        r.wait();
        assert_eq!(copy(&folder).title, "Renamed");
        r.last = Some((Instant::now().checked_sub(PAUSE).unwrap(), Duration::from_secs(3)));
        w.title = "Again".into();
        assert!(r.tick(&w, &path, true).is_none() && !r.busy(), "longer for a slow project");
        r.update(&w, &path, true);
        r.wait();
        r.update(&w, &path, true);
        assert!(!r.busy(), "nothing new");
        w.begin("Drag");
        w.put(Pos::X, block("dirt")).unwrap();
        r.update(&w, &path, true);
        assert!(!r.busy(), "nothing new in the middle of an edit");
        w.title = "Meanwhile".into();
        r.update(&w, &path, true);
        r.wait();
        assert_eq!((copy(&folder).title.as_str(), copy(&folder).count), ("Meanwhile", 1), "without the edit");
        w.cancel();
        r.update(&w, &path, false);
        assert!(files(&folder).is_empty(), "undoing every change leaves nothing to recover");
    }
    #[test]
    fn a_copy_holds_one_moment() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let mut r = Recovery::new(folder);
        let mut w = World::default();
        for p in crate::Area::new(Pos::splat(-20), Pos::splat(20)).cells() {
            w.put(p, block("stone")).unwrap();
        }
        for i in 0..6 {
            edit(&mut w, Pos::new(i, 90, 0), &format!("strata_check:before_{i}"));
            let expected = w.snapshot();
            r.update(&w, &Origin::default(), true);
            for j in 0..40 {
                edit(&mut w, Pos::new(j, 91, i), &format!("strata_check:during_{i}_{j}"));
            }
            assert_eq!(r.wait(), None);
            assert_eq!(copy(folder).chunks, expected.chunks);
        }
        r.update(&w, &Origin::default(), true);
        r.clear();
        r.wait();
        assert!(files(folder).is_empty(), "discard a copy that is still being written");
        w.title = "Closed".into();
        r.update(&w, &Origin::default(), true);
        r.clear();
        drop(r);
        assert!(files(folder).is_empty(), "also when the program ends");
    }
    #[test]
    fn leftovers() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path();
        let mut r = Recovery::new(folder);
        assert!(matches!(Recovery::new(folder.join("none")).offer(), (None, None)));
        let mut w = World { title: "Lighthouse".into(), ..World::default() };
        w.put(Pos::ONE, block("gold_block")).unwrap();
        std::fs::write(folder.join("b.strata"), project_bytes(&w).unwrap()).unwrap();
        std::fs::write(folder.join("b.lock"), "1234\nstrata\nold\n").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(folder.join("a.strata"), "not a project").unwrap();
        let (offer, message) = r.offer();
        let offer = offer.unwrap();
        assert_eq!(
            message.unwrap(),
            format!("A recovery copy cannot be opened    ·    Kept in {}", folder.display())
        );
        assert_eq!((offer.world.title.as_str(), &offer.origin), ("Lighthouse", &Origin::default()));
        assert!(r.offer().0.is_none(), "held while the question is open");
        drop(offer);
        assert_eq!(files(folder), ["a.unreadable", "b.strata"], "kept for later");
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = OpenOptions::new().read(true).share_mode(4).open(folder.join("b.strata")).unwrap();
            let (offer, message) = r.offer();
            assert!(offer.is_none() && message.is_some());
            drop(held);
        }
        r.offer().0.unwrap().copy.delete();
        assert_eq!(files(folder), ["a.unreadable"]);
        assert!(matches!(r.offer(), (None, None)));

        // Only old leftovers of a copy that was never finished go away.
        let put = |name: &str, hours: u64| {
            let file = File::create(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
        };
        for (name, hours) in [("c.lock", 30), (".strata-c", 30), ("d.lock", 1), (".strata-d", 1)] {
            put(name, hours);
        }
        r.offer();
        assert_eq!(files(folder), [".strata-d", "a.unreadable", "d.lock"]);

        // A file is in the way of the folder.
        let mut blocked = Recovery::new(folder.join("a.unreadable"));
        let message = blocked.tick(&w, &Origin::default(), true).unwrap();
        assert!(message.starts_with("Cannot keep a recovery copy    ·    Cannot write to "));
        assert_eq!(blocked.update(&w, &Origin::default(), true), None, "said once");
        assert!(blocked.last.is_some() && r.poll().is_none());
    }
    /// Not a test by itself: the program that the next one ends.
    #[test]
    fn unsaved_work_of_another_program() {
        let Some(folder) = std::env::var_os("STRATA_TEST_RECOVERY") else { return };
        let mut r = Recovery::new(&folder);
        let mut w = World { title: "Lighthouse".into(), ..World::default() };
        edit(&mut w, Pos::new(1, 2, 3), "gold_block");
        r.update(&w, &"saved/Lighthouse.strata".into(), true);
        assert_eq!(r.wait(), None);
        std::fs::write(Path::new(&folder).join("ready"), "").unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }
    #[test]
    fn a_program_that_never_got_to_close() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("copies");
        std::fs::create_dir(&folder).unwrap();
        let mut other = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "recovery::tests::unsaved_work_of_another_program"])
            .env("STRATA_TEST_RECOVERY", &folder)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while !folder.join("ready").exists() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut r = Recovery::new(&folder);
        let running = r.offer().0;
        other.kill().unwrap();
        other.wait().unwrap();
        assert!(running.is_none(), "leave a running program's copy alone");
        std::fs::remove_file(folder.join("ready")).unwrap();
        assert_eq!(files(&folder).len(), 2, "the copy outlives its program");
        // This window already keeps a copy of something else.
        let mut w = World::default();
        edit(&mut w, Pos::ZERO, "stone");
        r.update(&w, &Origin::default(), true);
        r.wait();
        let offer = r.offer().0.unwrap();
        assert!(offer.written.elapsed().unwrap() < Duration::from_secs(60));
        r.clear();
        w = offer.world;
        r.adopt(offer.copy, &w, &offer.origin);
        assert_eq!(
            (w.title.as_str(), w.count, w.get(Pos::new(1, 2, 3))),
            ("Lighthouse", 1, block("gold_block"))
        );
        assert_eq!((&offer.origin, w.extensions.len()), (&"saved/Lighthouse.strata".into(), 0));
        r.update(&w, &offer.origin, true);
        assert!(!r.busy() && files(&folder).len() == 2, "protected until it is saved");
        r.clear();
        assert!(files(&folder).is_empty());
    }
}
