//! Everything that is drawn with the graphics card: the build, what stands in it, and the
//! panels. The window and the tests use the same.

use super::editor::Editor;
use super::fixtures::Fixtures;
use super::fonts::Letters;
use super::jobs::{Waker, Workers};
use super::second::Second;
use egui::epaint::ImageDelta;
use egui::{ClippedPrimitive, ImageData, TextureId};
use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_core::intent::Bits;
use strata_core::survey::survey;
use strata_core::{Area, Pos, Set, World};
use strata_picture::Furnisher;
use strata_render::{Backdrop, Gpu, Loose, Scene, View};

/// What a picture was drawn from. While this stays the same it is used again.
#[derive(PartialEq)]
struct Drawn {
    view: View,
    loose: Vec<(Pos, usize, f32, bool, strata_render::Mode, Option<glam::Mat4>)>,
    content: u64,
}
fn traits(loose: &[Loose]) -> Vec<(Pos, usize, f32, bool, strata_render::Mode, Option<glam::Mat4>)> {
    let one = |l: &Loose| (l.anchor, Arc::as_ptr(&l.vertices) as usize, l.opacity, l.through, l.mode, l.held);
    loose.iter().map(one).collect()
}
struct Show {
    scene: Scene,
    fixtures: Fixtures,
    drawn: Option<Drawn>,
    /// Holds on to the geometry, so that another one never gets the same address.
    kept: Vec<Loose>,
    content: u64,
    /// Cells of the site that are drawn as cleared. Not the list itself: with a second owner,
    /// every block that is dug would copy it.
    cleared: Vec<(Area, Option<Arc<Bits>>)>,
}
impl Show {
    fn new(scene: Scene) -> Self {
        Self {
            scene,
            fixtures: Fixtures::default(),
            drawn: None,
            kept: Vec::new(),
            content: 0,
            cleared: Vec::new(),
        }
    }
    fn clear(&mut self) {
        self.scene.clear();
        self.fixtures.clear();
        self.drawn = None;
    }
    /// Bring it up to date with the build. `dirty` keeps what is still to come.
    #[expect(clippy::too_many_arguments)]
    fn update(
        &mut self,
        gpu: &Gpu,
        furnisher: &Arc<Furnisher>,
        workers: &Workers,
        w: &World,
        dirty: &mut Set,
        backdrop: &Backdrop,
        dragged: Option<(usize, Pos)>,
        eye: glam::DVec3,
    ) {
        let site = backdrop.survey.as_ref();
        if let Some(site) = site {
            let now = &w.intent.regions;
            let both = self.cleared.iter().zip(now.iter());
            let same = both.take_while(|((area, mask), r)| *area == r.area && *mask == r.mask).count();
            let new = now[same..].iter().map(|r| (r.area, r.mask.clone()));
            let old = self.cleared.split_off(same);
            self.cleared.extend(new);
            for (area, _) in old.iter().chain(&self.cleared[same..]) {
                let near = area.grown(1).sections();
                if near.volume() < 1000.0 {
                    dirty.extend(near.cells());
                } else {
                    let all = w.chunks.keys().chain(site.terrain.chunks.keys());
                    dirty.extend(all.filter(|key| near.has(**key)));
                }
            }
        }
        let (ceiling, scene) = (backdrop.ceiling, &mut self.scene);
        self.fixtures.update(gpu, scene, furnisher, workers, w, site, dirty, ceiling, dragged);
        self.content += u64::from(scene.update(gpu, w, dirty, backdrop, eye));
    }
    fn draw(&mut self, gpu: &Gpu, commands: &mut wgpu::CommandEncoder, view: &View, loose: Vec<Loose>) {
        let now = Drawn { view: view.clone(), loose: traits(&loose), content: self.content };
        if self.drawn.as_ref() != Some(&now) {
            self.scene.draw(gpu, commands, view, &loose);
            (self.drawn, self.kept) = (Some(now), loose);
        }
    }
}
/// The letters and icons of the panels as egui sent them, for the next card when one fails.
#[derive(Default)]
pub struct Sheets {
    sent: FxHashMap<TextureId, ImageDelta>,
    /// The fonts that egui still has.
    letters: Letters,
}
impl Sheets {
    fn keep(&mut self, id: TextureId, new: &ImageDelta) {
        let Some([x, y]) = new.pos else {
            self.sent.insert(id, new.clone());
            return;
        };
        let Some(sheet) = self.sent.get_mut(&id) else { return };
        let (ImageData::Color(sheet), ImageData::Color(part)) = (&mut sheet.image, &new.image);
        let sheet = Arc::make_mut(sheet);
        for (row, pixels) in part.pixels().chunks_exact(part.width().max(1)).enumerate() {
            let at = (y + row) * sheet.width() + x;
            sheet.pixels_mut()[at..at + pixels.len()].copy_from_slice(pixels);
        }
    }
}
/// A frame that only has to be painted.
pub struct Ready {
    pub commands: wgpu::CommandEncoder,
    shapes: Vec<ClippedPrimitive>,
    screen: ScreenDescriptor,
    corner: (u32, u32),
    free: Vec<TextureId>,
}
pub struct Stage {
    pub gpu: Gpu,
    main: Show,
    second: Option<Show>,
    furnisher: Arc<Furnisher>,
    generation: u64,
    painter: Renderer,
    /// Shows the second picture inside a dialog.
    texture: Option<TextureId>,
    sheets: Sheets,
    /// Nothing of the build is on the card yet.
    empty: bool,
}
impl Stage {
    /// `wake` is called from other threads when there is more to show. `sheets` come from
    /// the stage before this one.
    pub fn new(gpu: Gpu, assets: &Arc<Assets>, wake: Waker, sheets: Sheets) -> Self {
        let options = RendererOptions { dithering: false, ..Default::default() };
        // Both wait for the driver, which is most of the time until the first picture.
        let (mut painter, scene) = std::thread::scope(|s| {
            let painter = s.spawn(|| Renderer::new(&gpu.device, strata_render::FORMAT, options));
            let scene = Scene::new(&gpu, assets.clone(), wake);
            (painter.join().unwrap_or_else(|e| std::panic::resume_unwind(e)), scene)
        });
        for (id, sheet) in &sheets.sent {
            painter.update_texture(&gpu.device, &gpu.queue, *id, sheet);
        }
        Self {
            main: Show::new(scene),
            second: None,
            furnisher: Arc::new(Furnisher::new(assets)),
            generation: assets.generation(),
            painter,
            gpu,
            texture: None,
            sheets,
            empty: true,
        }
    }
    pub fn into_sheets(self) -> Sheets {
        self.sheets
    }
    /// Draw everything up to the last step. `size` is that of the window in pixels.
    pub fn prepare(
        &mut self,
        ed: &mut Editor,
        egui: &egui::Context,
        out: &mut egui::FullOutput,
        size: (u32, u32),
    ) -> Ready {
        if self.generation != ed.assets.generation() {
            self.generation = ed.assets.generation();
            self.furnisher = Arc::new(Furnisher::new(&ed.assets));
            self.main.fixtures.clear();
            self.second = None;
            ed.redraw = true;
        }
        if std::mem::take(&mut ed.redraw) | std::mem::take(&mut self.empty) {
            self.main.clear();
            ed.world.dirty.extend(ed.world.chunks.keys().copied().collect::<Vec<_>>());
        }
        let look = ed.look();
        let mut dirty = ed.take_dirty();
        let (gpu, show) = (&self.gpu, &mut self.main);
        show.scene.keep_room(size);
        let (dragged, eye) = (ed.dragged(), look.view.eye);
        show.update(gpu, &self.furnisher, &ed.workers, &ed.world, &mut dirty, &look.backdrop, dragged, eye);
        ed.world.dirty.extend(dirty);
        ed.warnings.clone_from(&show.fixtures.warnings);
        for then in std::mem::take(&mut ed.pictures) {
            let picture = Self::clean(gpu, show, ed, &look.view, &look.backdrop);
            // Nothing comes back from a card that is gone.
            then(ed, Some(picture).filter(|p| !p.rgba.is_empty()));
        }
        let mut commands = gpu.device.create_command_encoder(&Default::default());
        show.draw(gpu, &mut commands, &look.view, look.loose);
        ed.stats = show.scene.stats();
        if ed.second.is_some() {
            self.draw_second(ed, &mut commands, &look.view);
        }

        self.sheets.letters.watch(ed, egui, &out.shapes);
        let shapes = egui.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                self.painter.update_texture(&self.gpu.device, &self.gpu.queue, *id, delta);
                self.sheets.keep(*id, delta);
            }
        }
        let screen =
            ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point: out.pixels_per_point };
        self.painter.update_buffers(&self.gpu.device, &self.gpu.queue, &mut commands, &shapes, &screen);
        let mut free: Vec<_> = out.textures_delta.free.iter().copied().collect();
        if ed.second.is_none() {
            free.extend(self.texture.take());
        }
        out.textures_delta.clear();
        Ready { commands, shapes, screen, corner: look.corner, free }
    }
    /// The build alone, as large as the view.
    fn clean(gpu: &Gpu, show: &mut Show, ed: &Editor, view: &View, backdrop: &Backdrop) -> Picture {
        show.scene.finish(gpu, &ed.world, backdrop);
        let view = View { grid: false, mirror_x: None, mirror_z: None, ..view.clone() };
        show.drawn = None;
        show.scene.picture(gpu, &view, &[])
    }
    fn draw_second(&mut self, ed: &mut Editor, commands: &mut wgpu::CommandEncoder, like: &View) {
        let gpu = &self.gpu;
        let Some(Second { world, dirty, texture, size, .. }) = &mut ed.second else { return };
        let Some(show) = &mut self.second else {
            // Room for its shadows takes most of a frame, so the rest comes with the next.
            self.second = Some(Show::new(self.main.scene.beside(gpu)));
            *texture = None;
            return;
        };
        if *size == (0, 0) {
            return;
        }
        // So do the pictures it draws into.
        if show.scene.make_room(gpu, *size) && texture.is_none() {
            return;
        }
        if texture.is_none() {
            // Another dialog showed something else here.
            show.clear();
            dirty.extend(world.chunks.keys().copied());
        }
        let found = survey(world).unwrap_or_default();
        let (found, view) = {
            let s = ed.second.as_ref().expect("the second picture");
            (found.filter(|_| s.show_site), s.view(like))
        };
        let backdrop = Backdrop { survey: found, ceiling: view.ceiling };
        let Some(s) = &mut ed.second else { return };
        show.update(gpu, &self.furnisher, &ed.workers, &s.world, &mut s.dirty, &backdrop, None, view.eye);
        show.draw(gpu, commands, &view, s.loose.clone());
        let Some((picture, part)) = show.scene.picture_view() else { return };
        let filter = wgpu::FilterMode::Nearest;
        if let Some(id) = self.texture {
            self.painter.update_egui_texture_from_wgpu_texture(&gpu.device, &picture, filter, id);
        } else {
            self.texture = Some(self.painter.register_native_texture(&gpu.device, &picture, filter));
        }
        s.texture = self.texture.map(|id| (id, part.into()));
    }
    /// Copy the finished picture and draw the panels over it.
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'static>, ready: &Ready) {
        let [w, h] = ready.screen.size_in_pixels;
        self.main.scene.present(pass, ready.corner, (w, h));
        self.painter.render(pass, &ready.shapes, &ready.screen);
    }
    /// After the frame was handed to the card.
    pub fn finish(&mut self, free: &[TextureId]) {
        for id in free {
            self.painter.free_texture(id);
            self.sheets.sent.remove(id);
        }
    }
    /// Wait for everything that other threads still prepare. For tests and pictures.
    pub fn settle(&mut self, ed: &mut Editor) -> bool {
        let look = ed.look();
        self.main.scene.finish(&self.gpu, &ed.world, &look.backdrop);
        self.main.content += 1;
        self.main.fixtures.busy() || self.second.as_ref().is_some_and(|s| s.fixtures.busy())
    }
}
impl Ready {
    /// The commands to hand over, and what can be freed afterwards.
    pub fn take(self) -> (wgpu::CommandEncoder, Vec<TextureId>) {
        (self.commands, self.free)
    }
    /// Paint into a picture instead of a window.
    pub fn draw(self, stage: &Stage, size: (u32, u32)) -> (Picture, Vec<TextureId>) {
        let Self { commands, shapes, screen, corner, free } = self;
        let picture = stage.gpu.draw_picture(commands, size, |pass| {
            stage.main.scene.present(pass, corner, size);
            stage.painter.render(pass, &shapes, &screen);
        });
        (picture, free)
    }
}
