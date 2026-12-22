//! Windows has no process groups. npm starts Codex through a command file and Node, and a
//! job is the only way to end all of them, also when Strata itself is ended.
#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle;
use std::process::Child;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};

pub struct Job(HANDLE);
impl Job {
    /// None if Windows refuses. Then only the first process can be ended.
    pub fn of(child: &Child) -> Option<Self> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the job was just made and belongs to the new value, `limits` is the
        // structure that this class of information asks for, with its own size, and the
        // handle of the process is open for as long as `child` is borrowed.
        unsafe {
            let job = Self(CreateJobObjectW(None, None).ok()?);
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .ok()?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
            Some(job)
        }
    }
    pub fn end(&self) {
        // SAFETY: the job is open until this value is dropped.
        let _ = unsafe { TerminateJobObject(self.0, 1) };
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: nobody else has this handle, and it is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
// SAFETY: a job handle may be used from any thread.
unsafe impl Send for Job {}
