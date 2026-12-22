//! What only the open window can tell an agent: its tools, its picture, and what is there.

use super::server::Hub;
use super::{Request, Snapshot, Viewport};
use crate::picture::to_base64;
use crate::read::{self, point};
use glam::DVec2;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, PoisonError};
use strata_core::survey::survey;
use strata_core::{DIRS, Pos, Result, fail};
use strata_edit::pick::{Hit, Scene, Sheet};

/// The largest picture an agent gets.
const WIDEST: (u32, u32) = (1280, 900);
const UNAVAILABLE: &str =
    "The 3D viewport is unavailable. Use render_view without viewport for a model view.";
/// The parts of the `editor` answer that change the picture.
const LOOK: [&str; 4] = ["plane", "cut_y", "night", "terrain_visible"];

/// The picture that the agent saw last.
struct Shot {
    id: String,
    picture: Viewport,
    look: [Value; 4],
    generation: u64,
}
/// Belongs to one snapshot. A new snapshot starts without a picture.
pub(super) struct Eyes {
    hub: Arc<Hub>,
    /// As of the current request.
    now: Arc<Mutex<Snapshot>>,
    shot: Option<Shot>,
}
impl Eyes {
    pub fn new(hub: Arc<Hub>, now: Arc<Mutex<Snapshot>>) -> Self {
        Self { hub, now, shot: None }
    }
    /// Answers `session::Window` questions.
    pub fn answer(&mut self, args: &Value) -> Result<Value> {
        let now = self.now.clone();
        let now = now.lock().unwrap_or_else(PoisonError::into_inner);
        if args["viewport"] == true {
            self.look(&now)
        } else if args.get("pixels").is_some() {
            self.pick(&now, args)
        } else {
            let mut editor = now.editor.clone();
            if let Some(last) = self.hub.last_review() {
                editor["last_review"] = last;
            }
            Ok(editor)
        }
    }
    fn look(&mut self, now: &Snapshot) -> Result<Value> {
        let picture = fitted(self.hub.ask(Request::Viewport)?.1?)?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let answer = json!({
            "viewport": true,
            "width": picture.width,
            "height": picture.height,
            "png_base64": to_base64(&picture.png),
            "view_id": id,
        });
        let (look, generation) = (look(now), now.assets.generation());
        self.shot = Some(Shot { id, picture, look, generation });
        Ok(answer)
    }
    fn pick(&self, now: &Snapshot, args: &Value) -> Result<Value> {
        let Some(view) = now.view else { fail!("{UNAVAILABLE}") };
        let current = self.shot.as_ref().filter(|shot| {
            args["view_id"] == shot.id.as_str()
                && view == shot.picture.view
                && look(now) == shot.look
                && now.assets.generation() == shot.generation
        });
        let Some(Shot { picture, .. }) = current else {
            fail!("The editor view changed or expired. Request render_view with viewport=true again.")
        };
        let mut cells = Vec::new();
        for pixel in args["pixels"].as_array().into_iter().flatten() {
            let at =
                [0, 1].map(|i| pixel[i].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(u32::MAX));
            if at[0] >= picture.width || at[1] >= picture.height {
                fail!("Pixel outside the {}×{} viewport PNG.", picture.width, picture.height);
            }
            let mut cell = json!({});
            match trace(now, picture, at) {
                Some(hit) if hit.on_block() => {
                    let query = json!({"points": [point(hit.cell)], "design_only": !picture.show_site});
                    cell = read::region(&now.world, None, &query)?["cells"][0].take();
                    cell["normal"] = point(hit.normal);
                }
                Some(hit) => cell["plane"] = point(hit.cell),
                None => {}
            }
            cell["pixel"] = pixel.clone();
            cells.push(cell);
        }
        Ok(json!({"cells": cells}))
    }
}
fn look(now: &Snapshot) -> [Value; 4] {
    LOOK.map(|key| now.editor[key].clone())
}
/// The window may send its picture in full size.
fn fitted(mut picture: Viewport) -> Result<Viewport> {
    let (w, h) = (f64::from(picture.width), f64::from(picture.height));
    let scale = (f64::from(WIDEST.0) / w).min(f64::from(WIDEST.1) / h);
    if w * h == 0.0 {
        fail!("{UNAVAILABLE}");
    }
    if scale < 1.0 {
        let Some(full) = strata_assets::decode(&picture.png) else { fail!("{UNAVAILABLE}") };
        let size = |n: f64| ((n * scale).round() as u32).max(1);
        let small = full.resized(size(w), size(h));
        (picture.width, picture.height) = (small.width, small.height);
        picture.png = small.png()?;
    }
    Ok(picture)
}

/// The block under a pixel of a viewport picture and the side that shows, by the editor's
/// own rules.
pub fn block_at(snapshot: &Snapshot, viewport: &Viewport, pixel: [u32; 2]) -> Option<(Pos, Pos)> {
    trace(snapshot, viewport, pixel).filter(Hit::on_block).map(|hit| (hit.cell, hit.normal))
}
/// The first block under the pixel, or else the work plane.
fn trace(snapshot: &Snapshot, viewport: &Viewport, pixel: [u32; 2]) -> Option<Hit> {
    let view = &viewport.view;
    // The picture may be smaller than the view, which picks by the middle of its own pixels.
    let picture = DVec2::new(f64::from(viewport.width), f64::from(viewport.height));
    let middle = DVec2::new(f64::from(pixel[0]) + 0.5, f64::from(pixel[1]) + 0.5);
    let ray = view.ray((middle * view.size / picture).floor());
    let reach = view.reach(&ray);
    let site = if viewport.show_site { survey(&snapshot.world).ok().flatten() } else { None };
    let look = snapshot.assets.look();
    let scene = Scene {
        world: &snapshot.world,
        site: site.as_deref(),
        boxes: &|id, show| show(&look.model(id).pick),
    };
    let (axis, depth) = viewport.plane;
    let plane = Sheet { normal: DIRS[axis.min(2) * 2], height: f64::from(depth), layer: depth };
    let block = scene.trace(&ray, reach, scene.bounds(), viewport.ceiling);
    block.or_else(|| plane.trace(&ray, reach, viewport.ceiling))
}
