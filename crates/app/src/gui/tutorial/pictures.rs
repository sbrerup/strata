//! The pictures of the tutorial, read and scaled to exact pixels on another thread.

use crate::gui::jobs::{Task, Workers};
use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use strata_core::Error;

macro_rules! files {
    ($($name:literal)*) => {
        &[$((
            concat!("tutorial/", $name, ".png"),
            include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tutorial/", $name, ".png")),
        )),*]
    };
}
static FILES: &[(&str, &[u8])] = files! {
    "access" "bakery" "bounds" "cottage" "crews" "display" "night" "oak" "replace" "review" "room" "route"
    "shell" "shop" "stock"
};

/// How large a picture is, from the head of its file, so that its place is right at once.
pub fn natural(file: &str) -> Option<[u32; 2]> {
    let bytes = FILES.iter().find(|(name, _)| *name == file)?.1;
    let number = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    Some([number(16)?, number(20)?]).filter(|[w, h]| *w > 0 && *h > 0)
}

struct Made {
    file: &'static str,
    large: bool,
    size: [u32; 2],
    texture: Option<TextureHandle>,
    work: Task<ColorImage>,
}
#[derive(Default)]
pub struct Pictures(Vec<Made>);
impl Pictures {
    /// A picture in this many pixels. Until it is ready, the best that there is.
    pub fn get(
        &mut self,
        ctx: &Context,
        workers: &Workers,
        file: &str,
        large: bool,
        size: [u32; 2],
    ) -> Option<TextureHandle> {
        let (name, bytes) = FILES.iter().find(|(name, _)| *name == file)?;
        let at = self.0.iter().position(|m| m.file == *name && m.large == large);
        let at = at.unwrap_or_else(|| {
            let work = Task::default();
            self.0.push(Made { file: name, large, size: [0; 2], texture: None, work });
            self.0.len() - 1
        });
        let made = &mut self.0[at];
        if made.size != size && !made.work.running() {
            made.size = size;
            made.work = workers.start(move || {
                let picture = strata_assets::decode(bytes).ok_or(Error("Not a picture".into()))?;
                let scaled = picture.resized(size[0].max(1), size[1].max(1));
                let sides = [scaled.width as usize, scaled.height as usize];
                Ok(ColorImage::from_rgba_unmultiplied(sides, &scaled.rgba))
            });
        }
        if let Some(Ok(image)) = made.work.poll() {
            made.texture = Some(ctx.load_texture(*name, image, TextureOptions::LINEAR));
        }
        let ready = made.texture.clone();
        ready.or_else(|| self.0.iter().find(|m| m.file == *name)?.texture.clone())
    }
    /// Let go of the pictures that filled the window.
    pub fn forget_large(&mut self) {
        self.0.retain(|m| !m.large);
    }
}
