//! Pictures in the panel and over the build: small ones of items, blocks and banners, and the
//! larger one of what is being edited. They are drawn on another thread and appear a moment
//! later, so nothing waits for them.

use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::Name;
use egui::{
    Align2, Color32, ColorImage, Painter, Pos2, Rect, Response, Sense, TextureHandle, TextureOptions, Ui,
    Vec2,
};
use glam::DVec3;
use rustc_hash::{FxHashMap, FxHasher};
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use strata_assets::Face;
use strata_core::block::registry;
use strata_core::format::Picture;
use strata_core::objects::entity_normal;
use strata_core::{Area, DIRS, Id, Pos, Result, Tag, World, fail, try_block};
use strata_details::Kind;
use strata_details::items::item_id;
use strata_picture::Furnisher;
use strata_picture::render::{BACKGROUND, View, render};

/// What a small picture shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    Block(Id),
    /// As it looks in an inventory, by the name in its field.
    Item(String),
    /// A banner with the patterns and dyes of its layers.
    Cloth(Id, Vec<(String, String)>),
    /// A painting of one block.
    Painting(&'static str),
}
type Key = (Thing, u32);

#[derive(Default)]
struct Shelf {
    generation: u64,
    made: FxHashMap<Key, TextureHandle>,
    wanted: Vec<Key>,
    task: Task<Vec<(Picture, Key)>>,
}
/// Pictures that were drawn before.
#[derive(Default)]
pub struct Art {
    shelf: RefCell<Shelf>,
    furnisher: RefCell<Option<(u64, Arc<Furnisher>)>>,
}
impl Art {
    /// The one for the client and resource pack in use now.
    fn furnisher(&self, ed: &Editor) -> Arc<Furnisher> {
        let now = ed.assets.generation();
        let mut kept = self.furnisher.borrow_mut();
        match &*kept {
            Some((generation, furnisher)) if *generation == now => furnisher.clone(),
            _ => kept.insert((now, Arc::new(Furnisher::new(&ed.assets)))).1.clone(),
        }
    }
    /// Paint a picture so many points high around `center`, or nothing until it is ready.
    pub fn paint(&self, painter: &Painter, thing: Thing, center: Pos2, side: f32) {
        let key = (thing, (side * painter.pixels_per_point()).round().max(1.0) as u32);
        let mut shelf = self.shelf.borrow_mut();
        match shelf.made.get(&key) {
            Some(texture) => place(painter, texture, center),
            None if shelf.wanted.contains(&key) => {}
            None => shelf.wanted.push(key),
        }
    }
    /// Take what is ready and draw what was missing in this frame.
    pub fn work(&self, ed: &Editor, ctx: &egui::Context) {
        let mut shelf = self.shelf.borrow_mut();
        let now = ed.assets.generation();
        if shelf.generation != now {
            *shelf = Shelf { generation: now, ..Shelf::default() };
        }
        if let Some(Ok(pictures)) = shelf.task.poll() {
            for (picture, key) in pictures {
                shelf.made.insert(key, texture(ctx, &picture));
            }
            ctx.request_repaint();
        }
        if !shelf.wanted.is_empty() && !shelf.task.running() {
            let (wanted, furnisher) = (std::mem::take(&mut shelf.wanted), self.furnisher(ed));
            let draw = move |key: Key| (small(&furnisher, &key.0, key.1), key);
            let work = move || Ok(wanted.into_iter().map(draw).collect());
            shelf.task = ed.task(work);
        }
    }
}
fn texture(ctx: &egui::Context, picture: &Picture) -> TextureHandle {
    let size = [picture.width as usize, picture.height as usize];
    let image = ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
    ctx.load_texture("details", image, TextureOptions::NEAREST)
}
/// At its own size, on whole pixels of the screen.
fn place(painter: &Painter, texture: &TextureHandle, center: Pos2) {
    let scale = painter.pixels_per_point();
    let size = texture.resolution_vec2() / scale;
    let corner = ((center - size / 2.0).to_vec2() * scale).round() / scale;
    let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(texture.id(), Rect::from_min_size(corner.to_pos2(), size), whole, Color32::WHITE);
}

fn small(by: &Furnisher, thing: &Thing, side: u32) -> Picture {
    let look = by.look();
    match thing {
        Thing::Block(id) => look.icon(*id, side).as_ref().clone(),
        Thing::Item(name) => item(by, name, side),
        Thing::Cloth(id, layers) => shrunk(&by.banner(*id, &cloth(layers)).picture, side),
        Thing::Painting(name) => {
            let art = look.image(&format!("minecraft/textures/painting/{name}.png"));
            art.map_or_else(|| Picture::new(1, 1), |p| sprite(&p, side))
        }
    }
}
/// The data of a banner with these patterns and dyes.
pub fn cloth(layers: &[(String, String)]) -> Tag {
    let layer = |(pattern, dye): &(String, String)| {
        Tag::map([("pattern", item_id(pattern).into()), ("color", dye.as_str().into())])
    };
    Tag::map([("patterns", Tag::list(layers.iter().map(layer).collect()))])
}
fn item(by: &Furnisher, name: &str, side: u32) -> Picture {
    let (look, full) = (by.look(), item_id(name));
    let (space, path) = full.split_once(':').unwrap_or(("minecraft", &full));
    // Colored items are put together from several pictures.
    let plain = look.json(&format!("{space}/items/{path}.json"))["model"]["tints"].is_null();
    if let Some(p) = look.image(&format!("{space}/textures/item/{path}.png")).filter(|_| plain) {
        return sprite(&p, side);
    }
    if registry().contains_key(path)
        && let Ok(id) = try_block(&full)
    {
        return look.icon(id, side).as_ref().clone();
    }
    let mut w = World::default();
    w.entities_mut().push(Tag::map([
        ("id", "minecraft:item_display".into()),
        ("Pos", Tag::list(vec![Tag::Double(0.5); 3])),
        ("item", Tag::map([("id", full.as_str().into()), ("count", 1.into())])),
    ]));
    let Ok(drawn) = render(by, &w, Area::at(Pos::ZERO), View::Side(4), (side, side)) else {
        return Picture::new(1, 1);
    };
    let mut picture = drawn.picture;
    for pixel in picture.rgba.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[..3] == BACKGROUND) {
        pixel[3] = 0;
    }
    picture
}
/// The first picture of a strip, in whole steps larger or else smaller.
fn sprite(p: &Picture, side: u32) -> Picture {
    let square = p.width.min(p.height);
    let first = part(p, 0, 0, square, square);
    if square > side { shrunk(&first, side) } else { grown(&first, side / square.max(1)) }
}
fn part(p: &Picture, x: u32, y: u32, width: u32, height: u32) -> Picture {
    let (x, y) = (x.min(p.width), y.min(p.height));
    let (width, height) = (width.min(p.width - x), height.min(p.height - y));
    let row = |y: u32| {
        let start = (y * p.width + x) as usize * 4;
        &p.rgba[start..start + width as usize * 4]
    };
    Picture { width, height, rgba: (y..y + height).flat_map(row).copied().collect() }
}
/// Every pixel as a square of so many.
fn grown(p: &Picture, by: u32) -> Picture {
    let mut out = Picture::new(p.width * by, p.height * by);
    for (i, pixel) in out.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % (p.width * by), i as u32 / (p.width * by));
        let from = ((y / by) * p.width + x / by) as usize * 4;
        pixel.copy_from_slice(&p.rgba[from..from + 4]);
    }
    out
}
/// Each pixel the average of those it covers.
fn shrunk(p: &Picture, height: u32) -> Picture {
    if height >= p.height || height == 0 {
        return p.clone();
    }
    let width = (p.width * height / p.height).max(1);
    let mut out = Picture::new(width, height);
    let span = |i: u32, new: u32, old: u32| i * old / new..((i + 1) * old).div_ceil(new);
    for (i, pixel) in out.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % width, i as u32 / width);
        let (mut sum, mut count) = ([0u32; 4], 0);
        for from_y in span(y, height, p.height) {
            for from_x in span(x, width, p.width) {
                let at = (from_y * p.width + from_x) as usize * 4;
                let alpha = u32::from(p.rgba[at + 3]);
                (0..3).for_each(|c| sum[c] += u32::from(p.rgba[at + c]) * alpha);
                sum[3] += alpha;
                count += 1;
            }
        }
        (0..3).for_each(|c| pixel[c] = (sum[c] / sum[3].max(1)) as u8);
        pixel[3] = (sum[3] / count) as u8;
    }
    out
}

/// What the larger picture shows.
pub enum Subject {
    /// One face of a sign.
    Board { id: Id, data: Tag, back: bool },
    /// A banner, laid flat.
    Cloth { id: Id, data: Tag },
    /// An object, with the block behind it when it hangs.
    Object { object: Tag, wall: Id, turn: u8 },
}
fn large(by: &Furnisher, subject: &Subject, size: (u32, u32)) -> Result<Picture> {
    match subject {
        Subject::Board { id, data, back } => board(by, *id, data, *back, size),
        Subject::Cloth { id, data } => {
            let cloth = &by.banner(*id, data).picture;
            let steps = (size.0 / cloth.width.max(1)).min(size.1 / cloth.height.max(1));
            Ok(if steps == 0 { shrunk(cloth, size.1) } else { grown(cloth, steps) })
        }
        Subject::Object { object, wall, turn } => standing(by, object, *wall, *turn, size),
    }
}
/// Only the board, from straight in front, without its post.
fn board(by: &Furnisher, id: Id, data: &Tag, back: bool, (width, height): (u32, u32)) -> Result<Picture> {
    let id = id.with("facing", "south").with("rotation", "0");
    let model = by.look().model(id);
    let size = |f: &Face| (f.p[1] - f.p[0]).cross(f.p[3] - f.p[0]).length();
    let fronts = model.faces.iter().filter(|f| f.normal.z > 0.95);
    let Some(face) = fronts.max_by(|a, b| size(a).total_cmp(&size(b))) else {
        fail!("This block has no board.");
    };
    let (lo, hi) = face.p.iter().fold((face.p[0], face.p[0]), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let wide = (hi - lo).truncate().max(glam::Vec2::splat(0.01));
    // Pixels for one block. The picture leaves a small margin around its cells. A sign on a post
    // reaches into the cell above.
    let zoom = (width as f32 / wide.x).min(height as f32 / wide.y);
    let whole = (zoom / 0.93).ceil().clamp(1.0, 2048.0);
    let mut w = World::default();
    w.put_with(Pos::ZERO, id, Some(Arc::new(data.clone())))?;
    let view = View::Side(if back { 5 } else { 4 });
    let drawn = render(by, &w, Area::new(Pos::ZERO, Pos::Y), view, (whole as u32, 2 * whole as u32))?.picture;
    let left = if back { 1.0 - hi.x } else { lo.x };
    let across = |x: f32| (whole * (0.5 + 0.93 * (x - 0.5))).max(0.0);
    let down = |y: f32| (whole * (1.0 + 0.93 * (1.0 - y))).max(0.0);
    let (x, y) = (across(left).ceil(), down(hi.y).ceil());
    let (right, bottom) = (across(left + wide.x).floor(), down(lo.y).floor());
    Ok(part(&drawn, x as u32, y as u32, (right - x).max(1.0) as u32, (bottom - y).max(1.0) as u32))
}
fn yaw(object: &Tag) -> f64 {
    object.list_of("Rotation").first().and_then(Tag::as_f64).filter(|y| y.is_finite()).unwrap_or(0.0)
}
/// Straight at what hangs or is written, and from above a corner at everything else.
fn view(object: &Tag, turn: u8) -> View {
    let kind = Kind::of(object);
    if kind.is_some_and(Kind::hangs) {
        let normal = entity_normal(object);
        return View::Side(DIRS.iter().position(|d| *d == normal).unwrap_or(4) as u8);
    }
    if kind == Some(Kind::TextDisplay) {
        let quarter = (yaw(object) / 90.0).round().rem_euclid(4.0) as u8 + turn;
        return View::Side([4, 1, 5, 0][usize::from(quarter % 4)]);
    }
    View::Turn(turn % 4)
}
fn standing(by: &Furnisher, object: &Tag, wall: Id, turn: u8, size: (u32, u32)) -> Result<Picture> {
    let Some((cell, piece)) = by.object(object) else {
        fail!("The object is outside the project.");
    };
    let mut area = Area::at(cell);
    if let Some((lo, hi)) = piece.bounds() {
        let near = |v: glam::Vec3| v.as_dvec3().clamp(DVec3::splat(-24.0), DVec3::splat(24.0));
        // A corner that sticks out a little has room beside the cells.
        area.add(cell + (near(lo) + 0.25).floor().as_ivec3());
        area.add(cell + (near(hi) - 0.25).ceil().as_ivec3() - 1);
    }
    let mut w = World::default();
    w.entities_mut().push(object.clone());
    if !wall.is_air()
        && let Some(behind) = strata_core::objects::entity_support(object)
    {
        let normal = cell - behind;
        for p in area.cells().filter(|p| (*p - cell).dot(normal) == 0) {
            w.put(p - normal, wall)?;
        }
        area.include(area.moved(-normal));
    }
    let picture = render(by, &w, area, view(object, turn), size)?.picture;
    if picture.rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == BACKGROUND) {
        fail!("There is nothing to see.");
    }
    Ok(picture)
}

/// The larger picture. It keeps the last one until the next is ready, so nothing flickers.
#[derive(Default)]
pub struct Preview {
    shown: Option<TextureHandle>,
    /// What it belongs to, and the exact content.
    thing: u64,
    done: u64,
    doing: (u64, u64),
    task: Task<Picture>,
}
impl Preview {
    /// `thing` changes when something else is opened, and `version` with every change of it.
    /// `make` gives nothing while the input cannot be shown.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ed: &Editor,
        name: &str,
        size: Vec2,
        (thing, version): (u64, u64),
        make: impl FnOnce() -> Option<Subject>,
    ) -> Response {
        let (rect, response) = ui.allocate_exact_size(size, Sense::CLICK);
        let scale = ui.ctx().pixels_per_point();
        let pixels = ((size.x * scale) as u32, (size.y * scale) as u32);
        let mut hash = FxHasher::default();
        (thing, version, pixels, ed.assets.generation()).hash(&mut hash);
        let key = hash.finish();
        if let Some(result) = self.task.poll() {
            (self.thing, self.done) = self.doing;
            self.shown = result.ok().map(|picture| texture(ui.ctx(), &picture));
        }
        if pixels.0.min(pixels.1) > 0 && self.done != key && !self.task.running() {
            if let Some(subject) = make() {
                let furnisher = ed.details.art.furnisher(ed);
                self.doing = (thing, key);
                self.task = ed.task(move || large(&furnisher, &subject, pixels));
            } else if self.thing != thing {
                (self.thing, self.done, self.shown) = (thing, 0, None);
            }
        }
        let [r, g, b] = BACKGROUND;
        ui.painter().rect_filled(rect, 6.0, Color32::from_rgb(r, g, b));
        if let Some(texture) = &self.shown {
            place(&ui.painter().with_clip_rect(rect), texture, rect.center());
        } else if !self.task.running() {
            let quiet = font(13.0, 400);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "No picture", quiet, theme::MUTED);
        }
        let line = egui::Stroke::new(1.0, theme::LINE);
        ui.painter().rect_stroke(rect, 6.0, line, egui::StrokeKind::Inside);
        response.named(name)
    }
}
