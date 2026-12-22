//! Work that must not hold up a frame: long calculations, files and system dialogs.

use super::editor::Editor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use strata_core::{Error, Result};

/// Asks the window for another frame, from any thread.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// How much work is under way, and whom to tell when it is done.
#[derive(Clone)]
pub struct Workers {
    pub wake: Waker,
    running: Arc<AtomicUsize>,
}
impl Default for Workers {
    fn default() -> Self {
        Self { wake: Arc::new(|| ()), running: Arc::default() }
    }
}
impl Workers {
    pub fn busy(&self) -> bool {
        self.running.load(SeqCst) > 0
    }
    pub fn start<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T> + Send + 'static) -> Task<T> {
        struct Done(Workers);
        impl Drop for Done {
            fn drop(&mut self) {
                self.0.running.fetch_sub(1, SeqCst);
                (self.0.wake)();
            }
        }
        self.running.fetch_add(1, SeqCst);
        let done = Done(self.clone());
        let (send, receive) = channel();
        let run = move || {
            // The window is told last, also when the work breaks off.
            let (_done, send) = (done, send);
            let _ = send.send(work());
        };
        let started = std::thread::Builder::new().name("work".into()).spawn(run);
        Task(started.ok().map(|_| receive))
    }
}
/// The result of work on another thread. Dropping it forgets the result.
pub struct Task<T>(Option<Receiver<Result<T>>>);
impl<T> Default for Task<T> {
    fn default() -> Self {
        Self(None)
    }
}
impl<T> Task<T> {
    pub fn running(&self) -> bool {
        self.0.is_some()
    }
    /// Once, when it is done.
    pub fn poll(&mut self) -> Option<Result<T>> {
        let result = match self.0.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(Error("The work stopped unexpectedly. Try again.".into())),
        };
        self.0 = None;
        Some(result)
    }
}
/// Looked at in every frame. True when it is done.
pub type Job = Box<dyn FnMut(&mut Editor) -> bool>;

impl Editor {
    /// Work on another thread whose result a dialog or panel polls.
    pub fn task<T: Send + 'static>(&self, work: impl FnOnce() -> Result<T> + Send + 'static) -> Task<T> {
        self.workers.start(work)
    }
    /// Work on another thread, and what to do with its result.
    pub fn later<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Editor, Result<T>) + 'static,
    ) {
        let (mut task, mut done) = (self.task(work), Some(done));
        self.jobs.push(Box::new(move |ed| {
            // Without an answer there was never a thread.
            let result = match task.poll() {
                None if task.running() => return false,
                result => result.unwrap_or_else(|| Err(Error("The computer is too busy. Try again.".into()))),
            };
            if let Some(done) = done.take() {
                done(ed, result);
            }
            true
        }));
    }
    /// Like `later`, for work that writes a file. The program does not end before it is done.
    pub fn write<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Editor, Result<T>) + 'static,
    ) {
        let writing = self.writing.clone();
        self.later(
            move || {
                let _writing = writing;
                work()
            },
            done,
        );
    }
    /// Wait for the files that are still being written, once the window is gone.
    pub fn finish_files(&self) {
        while Arc::strong_count(&self.writing) > 1 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    pub(super) fn run_jobs(&mut self) {
        let mut jobs = std::mem::take(&mut self.jobs);
        jobs.retain_mut(|job| !job(self));
        // Finished work may have started more.
        jobs.append(&mut self.jobs);
        self.jobs = jobs;
    }
    /// Let the user choose a file or folder. Nothing happens when they cancel, nor while
    /// another one is being chosen: the window takes keys until that dialog is there.
    pub fn choose_file(&mut self, files: Files, then: impl FnOnce(&mut Editor, PathBuf) + 'static) {
        if self.choosing {
            return;
        }
        let picker = self.picker.clone();
        self.choosing = true;
        self.later(
            move || Ok(picker(&files)),
            move |ed, path| {
                ed.choosing = false;
                if let Ok(Some(path)) = path {
                    then(ed, path);
                }
            },
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileKind {
    #[default]
    Open,
    Save,
    Folder,
}
/// What to ask the system's file dialog.
#[derive(Clone, Debug, Default)]
pub struct Files {
    pub kind: FileKind,
    pub title: String,
    /// A description and the extensions without a dot.
    pub filters: Vec<(String, Vec<&'static str>)>,
    pub folder: Option<PathBuf>,
    pub name: String,
}
impl Files {
    pub fn open(title: &str) -> Self {
        Self { title: title.into(), ..Self::default() }
    }
    pub fn save(title: &str, name: String) -> Self {
        Self { kind: FileKind::Save, title: title.into(), name, ..Self::default() }
    }
    pub fn folder(title: &str) -> Self {
        Self { kind: FileKind::Folder, title: title.into(), ..Self::default() }
    }
    pub fn filter(mut self, text: &str, extensions: &[&'static str]) -> Self {
        self.filters.push((text.into(), extensions.to_vec()));
        self
    }
    pub fn within(mut self, folder: Option<PathBuf>) -> Self {
        self.folder = folder.filter(|f| f.is_dir());
        self
    }
}
/// Shows a dialog and waits for it. Tests answer without one.
pub type Picker = Arc<dyn Fn(&Files) -> Option<PathBuf> + Send + Sync>;

/// The dialogs of the system, in front of `window`.
pub fn system_picker(window: Arc<winit::window::Window>) -> Picker {
    let front = window.clone();
    let dialog = move |files: &Files| {
        let mut dialog = rfd::FileDialog::new().set_title(&files.title).set_parent(&*front);
        for (text, extensions) in &files.filters {
            dialog = dialog.add_filter(text, extensions);
        }
        if let Some(folder) = &files.folder {
            dialog = dialog.set_directory(folder);
        }
        if !files.name.is_empty() {
            dialog = dialog.set_file_name(&files.name);
        }
        dialog
    };
    Arc::new(move |files| match files.kind {
        FileKind::Open => dialog(files).pick_file(),
        FileKind::Save => {
            let mut path = dialog(files).save_file()?;
            // The system asks before it replaces a file, but not once we add the extension.
            let extension = files.filters.first().and_then(|f| f.1.first());
            if let Some(extension) = extension
                && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
            {
                path.as_mut_os_string().push(format!(".{extension}"));
                if path.exists() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let asked = rfd::MessageDialog::new()
                        .set_parent(&*window)
                        .set_level(rfd::MessageLevel::Warning)
                        .set_title("Strata")
                        .set_description(format!("{name} already exists.\nDo you want to replace it?"))
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show();
                    if asked != rfd::MessageDialogResult::Yes {
                        return None;
                    }
                }
            }
            Some(path)
        }
        FileKind::Folder => dialog(files).pick_folder(),
    })
}
