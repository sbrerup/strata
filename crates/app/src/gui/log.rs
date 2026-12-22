//! Proof of how evenly frames reach the screen. Off unless `STRATA_FRAME_LOG` names a file.

use glam::DVec3;
use std::fmt::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use strata_platform::Shown;

struct Row {
    at: f64,
    dt: f64,
    work: f64,
    blocked: f64,
    shown: Option<Shown>,
    eye: DVec3,
}
pub struct FrameLog {
    path: Option<PathBuf>,
    start: Instant,
    rows: Vec<Row>,
}
impl FrameLog {
    pub fn from_environment() -> Self {
        let path = std::env::var_os("STRATA_FRAME_LOG").map(PathBuf::from);
        Self { path, start: Instant::now(), rows: Vec::new() }
    }
    pub fn add(&mut self, dt: f64, work: Duration, blocked: Duration, shown: Option<Shown>, eye: DVec3) {
        if self.path.is_some() {
            let at = self.start.elapsed().as_secs_f64();
            self.rows.push(Row {
                at,
                dt,
                work: work.as_secs_f64(),
                blocked: blocked.as_secs_f64(),
                shown,
                eye,
            });
        }
    }
    pub fn finish(&mut self) {
        let Some(path) = self.path.take() else { return };
        let mut text = String::from("at_ms,dt_ms,work_ms,blocked_ms,frames,refreshes,x,y,z\n");
        for r in &self.rows {
            let s = r.shown.unwrap_or_default();
            let [at, dt, work, blocked] = [r.at, r.dt, r.work, r.blocked].map(|n| n * 1000.0);
            let (x, y, z) = (r.eye.x, r.eye.y, r.eye.z);
            let _ = writeln!(
                text,
                "{at:.3},{dt:.3},{work:.3},{blocked:.3},{},{},{x:.5},{y:.5},{z:.5}",
                s.frames, s.refreshes
            );
        }
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("Cannot write {}. {e}", path.display());
        }
    }
}
