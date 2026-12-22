//! A socket file that only this user can open, with the same functions as the Windows pipe.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a wait may go on after the listener was closed.
const SLICE: Duration = Duration::from_millis(100);

/// Versions before 2.0 look here too.
fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

pub struct Listener {
    socket: UnixListener,
    path: PathBuf,
    stop: Arc<AtomicBool>,
}
/// Ends a listener and all its connections, from any thread.
#[derive(Clone)]
pub struct Closer(Arc<AtomicBool>, PathBuf);
impl Closer {
    pub fn close(&self) {
        self.0.store(true, Ordering::Release);
        // Wakes `accept`.
        let _ = UnixStream::connect(&self.1);
    }
}
impl Listener {
    /// Fails if anybody already has a socket of this name.
    pub fn bind(name: &str) -> io::Result<Self> {
        let path = path(name);
        if path.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        // Until its rights are set, the socket lies in a folder that nobody else can enter.
        let private = path.with_extension("new");
        fs::DirBuilder::new().mode(0o700).create(&private)?;
        let inside = private.join("s");
        let socket = UnixListener::bind(&inside).and_then(|socket| {
            fs::set_permissions(&inside, fs::Permissions::from_mode(0o600))?;
            fs::rename(&inside, &path)?;
            Ok(socket)
        });
        let _ = fs::remove_file(&inside);
        let _ = fs::remove_dir(&private);
        Ok(Self { socket: socket?, path, stop: Arc::default() })
    }
    pub fn closer(&self) -> Closer {
        Closer(self.stop.clone(), self.path.clone())
    }
    /// The next client, or None once closed.
    pub fn accept(&mut self) -> io::Result<Option<Stream>> {
        let client = self.socket.accept();
        if self.stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        Ok(Some(Stream { socket: client?.0, stop: Some(self.stop.clone()) }))
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct Stream {
    socket: UnixStream,
    stop: Option<Arc<AtomicBool>>,
}
impl Stream {
    /// A socket answers at once, or not at all.
    pub fn connect(name: &str, _wait: Duration) -> io::Result<Self> {
        Ok(Self { socket: UnixStream::connect(path(name))?, stop: None })
    }
    /// The time for the next attempt.
    fn slice(&self, until: Instant) -> io::Result<Option<Duration>> {
        if self.stop.as_ref().is_some_and(|s| s.load(Ordering::Acquire)) {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(Some(left.min(SLICE))) }
    }
    /// Some bytes, or 0 when the other end is closed.
    pub fn read(&mut self, into: &mut [u8], until: Instant) -> io::Result<usize> {
        loop {
            let slice = self.slice(until)?;
            // macOS refuses this once the other end has closed, but its last words are still there.
            let _ = self.socket.set_read_timeout(slice);
            match self.socket.read(into) {
                Err(e) if again(&e) => {}
                other => return other,
            }
        }
    }
    pub fn write_all(&mut self, mut bytes: &[u8], until: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            let slice = self.slice(until)?;
            let _ = self.socket.set_write_timeout(slice);
            match self.socket.write(bytes) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if again(&e) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}
fn again(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted)
}

/// A socket without a listener stays behind after a crash.
pub fn forget(name: &str) {
    let _ = fs::remove_file(path(name));
}

pub fn data_folder() -> Option<PathBuf> {
    let folder = |key| std::env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(target_os = "macos") {
        folder("HOME").map(|p| p.join("Library/Application Support"))
    } else {
        folder("XDG_DATA_HOME").or_else(|| folder("HOME").map(|p| p.join(".local/share")))
    }
}
