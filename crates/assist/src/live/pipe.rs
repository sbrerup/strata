//! A named pipe on Windows that only this user can open. Every wait has an end: a time
//! limit, or the listener that is closed.

#![allow(unsafe_code)]

use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree,
    WAIT_FAILED, WAIT_OBJECT_0, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, OpenProcessToken, SetEvent, WaitForMultipleObjects,
};
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Instances that wait for clients at any time, so that a client never finds all of them taken.
const SPARE: usize = 8;
const BUFFER: u32 = 64 * 1024;

fn path(name: &str) -> HSTRING {
    HSTRING::from(format!(r"\\.\pipe\{name}"))
}
fn io_error(e: windows::core::Error) -> io::Error {
    WIN32_ERROR::from_error(&e).map_or_else(|| e.into(), |code| io::Error::from_raw_os_error(code.0 as i32))
}
fn is(e: &windows::core::Error, code: WIN32_ERROR) -> bool {
    WIN32_ERROR::from_error(e) == Some(code)
}
fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Stays set once it is set.
struct Event(OwnedHandle);
impl Event {
    fn new() -> io::Result<Self> {
        // SAFETY: The new handle belongs to nobody else.
        unsafe {
            let event = CreateEventW(None, true, false, PCWSTR::null()).map_err(io_error)?;
            Ok(Self(OwnedHandle::from_raw_handle(event.0)))
        }
    }
    fn set(&self) {
        // SAFETY: The handle is open as long as `self`. Setting an open event cannot fail.
        let _ = unsafe { SetEvent(raw(&self.0)) };
    }
}

/// One read, write or connection that Windows may finish later. Until then Windows writes
/// to `state`, so it has a fixed place and is only freed once nothing is under way.
struct Operation {
    event: Event,
    state: *mut OVERLAPPED,
    /// The pipe, while Windows works on it.
    running: Option<HANDLE>,
}
// SAFETY: Neither an event nor an overlapped operation belongs to one thread.
unsafe impl Send for Operation {}
impl Operation {
    fn new() -> io::Result<Self> {
        let event = Event::new()?;
        let state = Box::new(OVERLAPPED { hEvent: raw(&event.0), ..OVERLAPPED::default() });
        Ok(Self { event, state: Box::into_raw(state), running: None })
    }
    /// The pipe and everything given to `start` must stay until `finish`, or until this is dropped.
    fn begin(
        &mut self,
        pipe: HANDLE,
        start: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> windows::core::Result<()> {
        match start(self.state) {
            Err(e) if !is(&e, ERROR_IO_PENDING) => Err(e),
            _ => {
                self.running = Some(pipe);
                Ok(())
            }
        }
    }
    /// Waits until it is done. Returns the bytes that were moved.
    fn finish(&mut self) -> io::Result<usize> {
        let Some(pipe) = self.running.take() else { return Ok(0) };
        let mut moved = 0;
        // SAFETY: `state` was given to an operation on this pipe, and both still exist.
        unsafe { GetOverlappedResult(pipe, self.state, &mut moved, true) }.map_err(io_error)?;
        Ok(moved as usize)
    }
    /// The same, but gives up at a time or when `stop` is set.
    fn finish_by(&mut self, until: Instant, stop: Option<&Event>) -> io::Result<usize> {
        let mut events = vec![raw(&self.event.0)];
        events.extend(stop.map(|s| raw(&s.0)));
        let left = until.saturating_duration_since(Instant::now()).as_millis().min(3_600_000) as u32;
        // SAFETY: Both events are open.
        let woken = unsafe { WaitForMultipleObjects(&events, false, left) };
        if woken == WAIT_OBJECT_0 {
            return self.finish();
        }
        self.cancel();
        // It may have been done just before that. Whoever gave up no longer needs it.
        let _ = self.finish();
        let late = woken.0 != WAIT_OBJECT_0.0 + 1;
        Err(if late { io::ErrorKind::TimedOut } else { io::ErrorKind::ConnectionAborted }.into())
    }
    fn cancel(&self) {
        if let Some(pipe) = self.running {
            // SAFETY: As in `finish`. It fails when nothing is left to cancel.
            let _ = unsafe { CancelIoEx(pipe, Some(self.state)) };
        }
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        self.cancel();
        let _ = self.finish();
        // SAFETY: It came from a box, and Windows is done with it.
        drop(unsafe { Box::from_raw(self.state) });
    }
}

/// Allows this user everything and nobody else anything.
struct Access(PSECURITY_DESCRIPTOR);
// SAFETY: Plain memory that nothing changes.
unsafe impl Send for Access {}
impl Access {
    fn only_me() -> io::Result<Self> {
        let sid = my_sid().map_err(io_error)?;
        let rule = HSTRING::from(format!("O:{sid}D:P(A;;FA;;;{sid})"));
        let mut access = PSECURITY_DESCRIPTOR::default();
        // SAFETY: On success this points to a new descriptor, which `drop` frees.
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&rule, 1, &mut access, None) }
            .map_err(io_error)?;
        Ok(Self(access))
    }
}
impl Drop for Access {
    fn drop(&mut self) {
        // SAFETY: Allocated by the conversion above.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}
fn my_sid() -> windows::core::Result<String> {
    // SAFETY: Each pointer is valid for the call that gets it. The buffer is aligned for
    // TOKEN_USER and as large as Windows asks for, and holds the SID while it is read.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let mut size = 0;
        let _ = GetTokenInformation(raw(&token), TokenUser, None, 0, &mut size);
        let mut user = vec![0u64; (size as usize).div_ceil(8).max(size_of::<TOKEN_USER>().div_ceil(8))];
        let room = user.len() as u32 * 8;
        GetTokenInformation(raw(&token), TokenUser, Some(user.as_mut_ptr().cast()), room, &mut size)?;
        let user = &*user.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid?)
    }
}

/// An instance of the pipe that no client has yet. Fields drop in this order: the wait
/// ends before the pipe closes.
struct Waiting {
    client: Operation,
    pipe: OwnedHandle,
}
impl Waiting {
    fn new(path: &HSTRING, access: &Access, first: bool) -> io::Result<Self> {
        let once = if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
        let access = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: access.0.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: The descriptor outlives the call, and the new handle belongs to nobody else.
        let pipe = unsafe {
            let pipe = CreateNamedPipeW(
                path,
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | once,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                Some(&access),
            );
            if pipe.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(pipe.0)
        };
        let mut client = Operation::new()?;
        // SAFETY: Both the pipe and the state stay until the client is there or gave up.
        match client.begin(raw(&pipe), |state| unsafe { ConnectNamedPipe(raw(&pipe), Some(state)) }) {
            // It came before we asked.
            Err(e) if is(&e, ERROR_PIPE_CONNECTED) => client.event.set(),
            other => other.map_err(io_error)?,
        }
        Ok(Self { client, pipe })
    }
}

pub struct Listener {
    path: HSTRING,
    access: Access,
    waiting: Vec<Waiting>,
    stop: Arc<Event>,
}
/// Ends a listener and all its connections, from any thread.
#[derive(Clone)]
pub struct Closer(Arc<Event>);
impl Closer {
    pub fn close(&self) {
        self.0.set();
    }
}
impl Listener {
    /// Fails if anybody already has a pipe of this name.
    pub fn bind(name: &str) -> io::Result<Self> {
        let (path, access) = (path(name), Access::only_me()?);
        let waiting = vec![Waiting::new(&path, &access, true)?];
        let mut listener = Self { path, access, waiting, stop: Arc::new(Event::new()?) };
        listener.fill()?;
        Ok(listener)
    }
    fn fill(&mut self) -> io::Result<()> {
        while self.waiting.len() < SPARE {
            match Waiting::new(&self.path, &self.access, false) {
                Ok(spare) => self.waiting.push(spare),
                Err(e) if self.waiting.is_empty() => return Err(e),
                Err(_) => break,
            }
        }
        Ok(())
    }
    pub fn closer(&self) -> Closer {
        Closer(self.stop.clone())
    }
    /// The next client, or None once closed.
    pub fn accept(&mut self) -> io::Result<Option<Stream>> {
        loop {
            self.fill()?;
            let mut events = vec![raw(&self.stop.0)];
            events.extend(self.waiting.iter().map(|w| raw(&w.client.event.0)));
            // SAFETY: All events are open.
            let woken = unsafe { WaitForMultipleObjects(&events, false, INFINITE) };
            if woken == WAIT_FAILED {
                return Err(io::Error::last_os_error());
            }
            let Some(i) = (woken.0 - WAIT_OBJECT_0.0).checked_sub(1) else { return Ok(None) };
            let mut taken = self.waiting.remove(i as usize);
            if taken.client.finish().is_ok() {
                return Ok(Some(Stream {
                    io: taken.client,
                    pipe: taken.pipe,
                    stop: Some(self.stop.clone()),
                }));
            }
        }
    }
}

/// One end of a connection. The other end can still read what was written after this one closed.
pub struct Stream {
    io: Operation,
    pipe: OwnedHandle,
    stop: Option<Arc<Event>>,
}
impl Stream {
    pub fn connect(name: &str, wait: Duration) -> io::Result<Self> {
        let (path, until) = (path(name), Instant::now() + wait);
        loop {
            let access = (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0;
            // The server may see who we are, but not act in our name.
            let flags = FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
            // SAFETY: The new handle belongs to nobody else.
            match unsafe { CreateFileW(&path, access, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) } {
                Ok(pipe) => {
                    // SAFETY: As above.
                    let pipe = unsafe { OwnedHandle::from_raw_handle(pipe.0) };
                    return Ok(Self { io: Operation::new()?, pipe, stop: None });
                }
                Err(e) if is(&e, ERROR_PIPE_BUSY) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    // A failed wait shows in the next attempt.
                    // SAFETY: The path ends with a zero.
                    let _ = unsafe { WaitNamedPipeW(&path, left.as_millis().max(1) as u32) };
                }
                Err(e) => return Err(io_error(e)),
            }
        }
    }
    fn run(
        &mut self,
        until: Instant,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<usize> {
        let pipe = raw(&self.pipe);
        self.io.begin(pipe, |state| start(pipe, state)).map_err(io_error)?;
        self.io.finish_by(until, self.stop.as_deref())
    }
    /// Some bytes, or 0 when the other end is closed.
    pub fn read(&mut self, into: &mut [u8], until: Instant) -> io::Result<usize> {
        // SAFETY: `run` returns only when Windows no longer uses the buffer.
        match self.run(until, |pipe, state| unsafe { ReadFile(pipe, Some(into), None, Some(state)) }) {
            Err(e) if e.raw_os_error() == Some(ERROR_BROKEN_PIPE.0 as i32) => Ok(0),
            other => other,
        }
    }
    pub fn write_all(&mut self, bytes: &[u8], until: Instant) -> io::Result<()> {
        for part in bytes.chunks(BUFFER as usize) {
            // SAFETY: As in `read`. A write to a pipe that waits moves all bytes or fails.
            self.run(until, |pipe, state| unsafe { WriteFile(pipe, Some(part), None, Some(state)) })?;
        }
        Ok(())
    }
}

/// A pipe is gone with its program.
pub fn forget(_name: &str) {}

/// `%LOCALAPPDATA%`, also for an agent that starts its servers without that variable.
pub fn data_folder() -> Option<PathBuf> {
    // SAFETY: Windows allocates the text, which is copied before it is freed.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DONT_VERIFY, None).ok()?;
        let folder = OsString::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        Some(folder.into())
    }
}
