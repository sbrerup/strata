//! What Strata remembers for the user: one readable file, never part of a project.

use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use strata_core::Result;
use strata_core::format::save_atomic;

/// Changes that follow each other quickly are written together.
const PAUSE: Duration = Duration::from_millis(500);

/// A setting that has the wrong type or is out of range counts as missing. Unknown ones
/// stay in the file.
#[derive(Debug, Default)]
pub struct Store {
    /// None keeps everything in memory, for tests.
    file: Option<PathBuf>,
    values: Map<String, Value>,
    changed: BTreeSet<String>,
    since: Option<Instant>,
    /// A disk can take longer than a frame, so another thread writes. It gives back what it
    /// could not write.
    writing: Option<JoinHandle<BTreeSet<String>>>,
}
/// `%APPDATA%\Strata\settings.json`, or `~/.config/strata/settings.json`.
fn place() -> Option<PathBuf> {
    let folder = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        return Some(folder("APPDATA")?.join("Strata").join("settings.json"));
    }
    let config = folder("XDG_CONFIG_HOME").or_else(|| Some(folder("HOME")?.join(".config")));
    Some(config?.join("strata").join("settings.json"))
}
fn parse(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice(bytes).ok()? {
        Value::Object(values) => Some(values),
        _ => None,
    }
}
fn read(file: &Path) -> Option<Map<String, Value>> {
    parse(&std::fs::read(file).ok()?)
}
/// Another window may have written meanwhile, and only what changed here is ours. A file
/// that cannot be read right now must not cost the other settings.
fn save(file: &Path, values: &Map<String, Value>, changed: &BTreeSet<String>) -> Result {
    if let Some(folder) = file.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    // One window at a time, or the last one to write would undo what the other just wrote.
    let turn = std::fs::File::create(file.with_extension("lock"));
    let _turn = turn.and_then(|t| t.lock().map(|()| t));
    let mut all = match std::fs::read(file) {
        Ok(bytes) => parse(&bytes).unwrap_or_else(|| {
            // A comma too many, typed by hand, must not cost the palettes in it.
            let _ = std::fs::write(file.with_extension("damaged.json"), bytes);
            values.clone()
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => values.clone(),
        Err(e) => return Err(e.into()),
    };
    for key in changed {
        if let Some(value) = values.get(key) {
            all.insert(key.clone(), value.clone());
        }
    }
    let mut text = serde_json::to_vec_pretty(&Value::Object(all)).expect("plain values");
    text.push(b'\n');
    save_atomic(file, &text)
}
impl Store {
    /// The user's own settings.
    pub fn open() -> Self {
        let Some(file) = place() else { return Self::default() };
        if file.exists() {
            return Self::at(file);
        }
        let mut new = Self::at(file);
        // Once: what the versions before 2.0 remembered.
        for (key, value) in strata_platform::old_settings() {
            new.set(&key, value);
        }
        new
    }
    pub fn at(file: PathBuf) -> Self {
        let values = read(&file).unwrap_or_default();
        Self { file: Some(file), values, changed: BTreeSet::new(), since: None, writing: None }
    }

    pub fn flag(&self, key: &str, otherwise: bool) -> bool {
        self.values.get(key).and_then(Value::as_bool).unwrap_or(otherwise)
    }
    pub fn number(&self, key: &str, range: RangeInclusive<i32>, otherwise: i32) -> i32 {
        let n = self.values.get(key).and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok());
        n.filter(|n| range.contains(n)).unwrap_or(otherwise)
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::as_str)
    }
    pub fn list(&self, key: &str) -> Option<Vec<String>> {
        let items = self.values.get(key)?.as_array()?;
        items.iter().map(|v| v.as_str().map(str::to_owned)).collect()
    }
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }
    pub fn folder(&self, key: &str) -> Option<PathBuf> {
        self.text(key).map(PathBuf::from).filter(|p| p.is_dir())
    }
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        let value = value.into();
        if self.values.get(key) != Some(&value) {
            self.values.insert(key.to_owned(), value);
            self.changed.insert(key.to_owned());
            self.since = Some(Instant::now());
        }
    }
    /// Another window may have changed a collection that is about to grow here.
    pub fn refresh(&mut self, key: &str) {
        self.settle();
        let Some(file) = self.file.as_ref().filter(|_| !self.changed.contains(key)) else { return };
        if let Some(value) = read(file).and_then(|mut all| all.remove(key)) {
            self.values.insert(key.to_owned(), value);
        }
    }
    /// When the next write is due.
    pub fn due(&self) -> Option<Duration> {
        self.file.as_ref().and(self.since).map(|t| (t + PAUSE).saturating_duration_since(Instant::now()))
    }
    /// Write if it is time to. Losing a setting is no reason to stop anyone from building.
    pub fn tick(&mut self) {
        if self.due() != Some(Duration::ZERO) {
            return;
        }
        if self.writing.as_ref().is_some_and(|w| !w.is_finished()) {
            self.since = Some(Instant::now());
            return;
        }
        self.settle();
        self.since = None;
        let Some(file) = self.file.clone() else { return };
        let (values, changed) = (self.values.clone(), self.changed.clone());
        let write = move || if save(&file, &values, &changed).is_ok() { BTreeSet::new() } else { changed };
        if let Ok(thread) = std::thread::Builder::new().name("settings".into()).spawn(write) {
            self.changed.clear();
            self.writing = Some(thread);
        }
    }
    fn settle(&mut self) {
        let left = self.writing.take().and_then(|w| w.join().ok());
        self.changed.extend(left.unwrap_or_default());
    }
    /// Write now what is not written yet, such as before closing. What cannot be written is
    /// tried again with the next change.
    pub fn write(&mut self) -> Result {
        self.settle();
        self.since = None;
        let Some(file) = self.file.as_ref().filter(|_| !self.changed.is_empty()) else { return Ok(()) };
        save(file, &self.values, &self.changed)?;
        self.changed.clear();
        Ok(())
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.write();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_that_write_at_the_same_time() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        std::thread::scope(|scope| {
            for window in 0..6 {
                let mut store = Store::at(file.clone());
                scope.spawn(move || {
                    for n in 0..15 {
                        store.set(&format!("{window}/{n}"), n);
                        store.write().unwrap();
                    }
                });
            }
        });
        assert_eq!(read(&file).unwrap().len(), 90);
    }
    #[test]
    fn a_file_that_cannot_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        let broken = r#"{"hotbarPalettes": {"Barn": []},, "sound": false}"#;
        std::fs::write(&file, broken).unwrap();
        let mut store = Store::at(file.clone());
        store.set("camera/flightSpeed", 12);
        store.write().unwrap();
        assert_eq!(read(&file).unwrap().len(), 1);
        let kept = std::fs::read_to_string(folder.path().join("settings.damaged.json")).unwrap();
        assert_eq!(kept, broken);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new().read(true).share_mode(4).open(&file).unwrap();
            store.set("sound", false);
            assert!(store.write().is_err());
            drop(held);
            store.write().unwrap();
            assert_eq!(read(&file).unwrap().len(), 2, "nothing was forgotten meanwhile");
        }
    }
    #[test]
    fn two_windows_keep_each_others_changes_and_unknown_keys() {
        let folder = std::env::temp_dir().join(format!("strata-settings-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("settings.json");
        std::fs::write(&file, r#"{"new thing": [1], "camera/flightSpeed": 900, "sound": "loud"}"#).unwrap();
        let (mut a, mut b) = (Store::at(file.clone()), Store::at(file.clone()));
        assert_eq!(a.number("camera/flightSpeed", 1..=64, 8), 8);
        assert!(a.flag("sound", true));
        a.set("camera/flightSpeed", 12);
        b.set("hotbar", vec!["minecraft:stone"]);
        assert!(a.due().is_some());
        a.write().unwrap();
        b.write().unwrap();
        assert!(a.due().is_none());
        let now = Store::at(file);
        assert_eq!(now.number("camera/flightSpeed", 1..=64, 8), 12);
        assert_eq!(now.list("hotbar").unwrap(), ["minecraft:stone"]);
        assert_eq!(now.value("new thing").unwrap()[0], 1);
        // While building, a thread of its own writes. Closing waits for it.
        let shown = || Store::at(folder.join("settings.json")).number("camera/flightSpeed", 1..=64, 8);
        a.set("camera/flightSpeed", 20);
        a.tick();
        assert_eq!(shown(), 12);
        a.since = Instant::now().checked_sub(PAUSE);
        a.tick();
        assert!(a.changed.is_empty() && a.writing.is_some());
        a.settle();
        assert_eq!(shown(), 20);
        a.set("camera/flightSpeed", 21);
        a.write().unwrap();
        assert_eq!(shown(), 21);
        // A window that grows a list first takes over what the other one added.
        a.set("favorites", vec!["stone"]);
        a.write().unwrap();
        b.refresh("favorites");
        assert_eq!(b.list("favorites").unwrap(), ["stone"]);
        b.set("favorites", vec!["dirt"]);
        b.refresh("favorites");
        assert_eq!(b.list("favorites").unwrap(), ["dirt"], "not yet written");
        drop((a, b, now));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
