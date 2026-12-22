//! Pictures of blocks for lists that scroll. They are made on other threads and gathered
//! in a few textures, at exactly the pixels they get on this screen.

use crate::gui::jobs::{Task, Workers};
use egui::{Color32, ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;
use strata_assets::Assets;
use strata_core::Id;

/// Pictures in one texture: few for what is in sight, so several threads share them.
const NEAR: usize = 16;
const FAR: usize = 64;

#[derive(Clone)]
struct Place {
    page: TextureHandle,
    part: Rect,
}
#[derive(Default)]
pub struct Pictures {
    side: u32,
    generation: u64,
    ready: FxHashMap<Id, Place>,
    /// Of another size or resource pack, shown until the new ones are there.
    before: FxHashMap<Id, Place>,
    asked: FxHashSet<Id>,
    work: Vec<Task<(Vec<Id>, ColorImage)>>,
}
fn columns(count: usize) -> usize {
    (count as f64).sqrt().ceil().max(1.0) as usize
}
/// The pictures side by side, row by row.
fn page(assets: &Assets, ids: &[Id], side: usize) -> ColorImage {
    let across = columns(ids.len());
    let size = [across * side, ids.len().div_ceil(across) * side];
    let mut pixels = vec![Color32::TRANSPARENT; size[0] * size[1]];
    let look = assets.look();
    for (i, id) in ids.iter().enumerate() {
        let picture = look.icon(*id, side as u32);
        let corner = (i / across * side) * size[0] + i % across * side;
        for (y, row) in picture.rgba.chunks_exact(side * 4).enumerate() {
            let to = &mut pixels[corner + y * size[0]..][..side];
            for (to, c) in to.iter_mut().zip(row.as_chunks::<4>().0) {
                *to = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]);
            }
        }
    }
    ColorImage::new(size, pixels)
}
impl Pictures {
    /// Have these ready at `side` pixels as soon as possible, and then the `rest`.
    pub fn want(
        &mut self,
        ctx: &Context,
        (assets, workers): (&Arc<Assets>, &Workers),
        side: u32,
        seen: impl IntoIterator<Item = Id>,
        rest: &[Id],
    ) {
        let generation = assets.generation();
        if (self.side, self.generation) != (side, generation) {
            let before = std::mem::take(&mut self.ready);
            if !before.is_empty() {
                self.before = before;
            }
            (self.side, self.generation) = (side, generation);
            self.asked.clear();
            self.work.clear();
        }
        self.take(ctx);
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6);
        let start = |ids: Vec<Id>, work: &mut Vec<_>| {
            let assets = assets.clone();
            work.push(workers.start(move || {
                let image = page(&assets, &ids, side as usize);
                Ok((ids, image))
            }));
        };
        // Far more than fits on a screen is only passed by. It comes when it stays.
        if self.work.len() < 2 * threads {
            let new: Vec<_> = seen.into_iter().filter(|id| self.asked.insert(*id)).collect();
            new.chunks(NEAR).for_each(|ids| start(ids.to_vec(), &mut self.work));
        }
        if self.asked.len() < rest.len() || !self.before.is_empty() {
            while self.work.len() < threads {
                let more: Vec<_> =
                    rest.iter().filter(|id| !self.asked.contains(id)).take(FAR).copied().collect();
                if more.is_empty() {
                    break;
                }
                self.asked.extend(&more);
                start(more, &mut self.work);
            }
        }
        if self.work.is_empty() {
            self.before.clear();
        }
    }
    /// Give finished pictures to the graphics card.
    fn take(&mut self, ctx: &Context) {
        self.work.retain_mut(|task| {
            let Some(done) = task.poll() else { return true };
            let Ok((ids, image)) = done else { return false };
            let size = image.resolution().map(|n| n as f32);
            let side = self.side as f32;
            let across = columns(ids.len());
            let page = ctx.load_texture("blocks", image, TextureOptions::NEAREST);
            for (i, id) in ids.into_iter().enumerate() {
                let at = pos2((i % across) as f32 * side / size[0], (i / across) as f32 * side / size[1]);
                let part = Rect::from_min_size(at, vec2(side / size[0], side / size[1]));
                self.ready.insert(id, Place { page: page.clone(), part });
            }
            false
        });
    }
    /// Nothing is drawn while a picture is still being made.
    pub fn paint(&self, ui: &Ui, id: Id, center: Pos2) {
        let Some(place) = self.ready.get(&id).or_else(|| self.before.get(&id)) else { return };
        let scale = ui.ctx().pixels_per_point();
        let side = self.side as f32 / scale;
        let corner = ((center - Vec2::splat(side / 2.0)).to_vec2() * scale).round() / scale;
        let rect = Rect::from_min_size(corner.to_pos2(), Vec2::splat(side));
        ui.painter().image(place.page.id(), rect, place.part, Color32::WHITE);
    }
    pub fn has(&self, id: Id) -> bool {
        self.ready.contains_key(&id)
    }
}
