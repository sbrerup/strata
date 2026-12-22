//! A level with its key as a picture to print or share.

use super::*;
use damascene_fonts_inter::INTER_VARIABLE;
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use strata_core::{amount, number};
use tiny_skia::{FillRule, Paint, Path, PathBuilder, Pixmap, Transform};

const LIMIT: i32 = 4096;
const KEY_WIDTH: i32 = 415;
const INK: Rgb = [0xec, 0xf1, 0xf5];
const MUTED: Rgb = [0xb1, 0xbd, 0xcd];
const ACCENT: Rgb = [0x6d, 0xe5, 0xc1];

struct Face {
    font: FontRef<'static>,
    location: Location,
    /// Of one em.
    ascent: f32,
    line: f32,
}
impl Face {
    fn new(bytes: &'static [u8], index: u32, weight: f32) -> Option<Self> {
        let font = FontRef::from_index(bytes, index).ok()?;
        let location = font.axes().location([("wght", weight)]);
        let metrics = font.metrics(Size::new(1.0), &location);
        let line = metrics.ascent - metrics.descent;
        Some(Self { font, location, ascent: metrics.ascent, line })
    }
}
/// Inter, and the computer's own fonts for a title in another script.
struct Fonts {
    faces: Vec<Face>,
    glyphs: FxHashMap<(char, u8, bool), Glyph>,
}
#[derive(Clone)]
struct Glyph {
    shape: Option<Path>,
    width: f32,
}
#[derive(Clone, Copy)]
struct Style {
    size: u8,
    bold: bool,
}
const fn plain(size: u8) -> Style {
    Style { size, bold: false }
}
const fn bold(size: u8) -> Style {
    Style { size, bold: true }
}
struct Pen(PathBuilder);
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(a, -b, x, -y);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.cubic_to(a, -b, c, -d, x, -y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}
impl Fonts {
    fn new(title: &str) -> Result<Self> {
        let faces: Vec<_> =
            [400.0, 700.0].into_iter().filter_map(|w| Face::new(INTER_VARIABLE, 0, w)).collect();
        let [regular, _] = &faces[..] else { fail!("Could not start the picture.") };
        let missing = title.chars().any(|c| !c.is_control() && regular.font.charmap().map(c).is_none());
        let mut fonts = Self { faces, glyphs: FxHashMap::default() };
        if missing {
            fonts.faces.extend(strata_core::fonts::faces().filter_map(|f| Face::new(f.data, f.index, 400.0)));
        }
        Ok(fonts)
    }
    fn glyph(&mut self, c: char, s: Style) -> &Glyph {
        let c = if c.is_control() { ' ' } else { c };
        let faces = &self.faces;
        self.glyphs.entry((c, s.size, s.bold)).or_insert_with(|| {
            let order = std::iter::once(&faces[usize::from(s.bold)]).chain(faces.iter().skip(2));
            let size = Size::new(f32::from(s.size));
            for face in order {
                let Some(id) = face.font.charmap().map(c) else { continue };
                let width = face.font.glyph_metrics(size, &face.location).advance_width(id);
                let mut pen = Pen(PathBuilder::new());
                let settings = DrawSettings::unhinted(size, &face.location);
                let drawn = face.font.outline_glyphs().get(id).map(|g| g.draw(settings, &mut pen));
                let shape = if matches!(drawn, Some(Ok(_))) { pen.0.finish() } else { None };
                return Glyph { shape, width: width.unwrap_or(0.0) };
            }
            Glyph { shape: None, width: 0.6 * f32::from(s.size) }
        })
    }
    fn width(&mut self, text: &str, s: Style) -> f32 {
        text.chars().map(|c| self.glyph(c, s).width).sum()
    }
    fn elide(&mut self, text: &str, s: Style, width: f32) -> String {
        if self.width(text, s) <= width {
            return text.to_owned();
        }
        let mut room = width - self.width("…", s);
        let mut kept = String::new();
        for c in text.chars() {
            room -= self.glyph(c, s).width;
            if room < 0.0 {
                break;
            }
            kept.push(c);
        }
        format!("{}…", kept.trim_end())
    }
    /// Lines that fit, broken after a space where there is one.
    fn wrap(&mut self, text: &str, s: Style, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_inclusive(' ') {
            if !line.is_empty() && self.width(&line, s) + self.width(word.trim_end(), s) > width {
                lines.push(std::mem::take(&mut line));
            }
            for c in word.chars() {
                if c != ' ' && !line.is_empty() && self.width(&line, s) + self.glyph(c, s).width > width {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
        lines
    }
    fn line(&self, s: Style) -> f32 {
        self.faces[usize::from(s.bold)].line * f32::from(s.size)
    }
    fn ascent(&self, s: Style) -> f32 {
        self.faces[usize::from(s.bold)].ascent * f32::from(s.size)
    }
}

#[derive(Clone, Copy)]
enum Align {
    Center,
    Right,
}
struct Canvas {
    pixels: Pixmap,
    fonts: Fonts,
}
impl Canvas {
    fn fill(&mut self, [x, y, w, h]: [i32; 4], color: Rgb, alpha: u32) {
        let (width, height) = (self.pixels.width() as i32, self.pixels.height() as i32);
        let columns = x.clamp(0, width) as usize * 4..(x + w).clamp(0, width) as usize * 4;
        let data = self.pixels.data_mut();
        for row in y.clamp(0, height)..(y + h).clamp(0, height) {
            let start = (row * width) as usize * 4;
            for pixel in data[start + columns.start..start + columns.end].as_chunks_mut::<4>().0 {
                for (old, new) in pixel.iter_mut().zip(color) {
                    *old = ((u32::from(new) * alpha + u32::from(*old) * (255 - alpha) + 127) / 255) as u8;
                }
            }
        }
    }
    fn text(&mut self, mut x: f32, baseline: f32, text: &str, s: Style, color: Rgb) {
        let mut paint = Paint::default();
        paint.set_color_rgba8(color[0], color[1], color[2], 255);
        for c in text.chars() {
            let glyph = self.fonts.glyph(c, s);
            if let Some(shape) = &glyph.shape {
                let at = Transform::from_translate(x, baseline);
                self.pixels.fill_path(shape, &paint, FillRule::Winding, at, None);
            }
            x += glyph.width;
        }
    }
    /// One line in the middle of a box.
    fn label(&mut self, at: [i32; 4], align: Align, text: &str, s: Style, color: Rgb) {
        let [x, y, w, h] = at.map(|v| v as f32);
        let free = w - self.fonts.width(text, s);
        let shift = match align {
            Align::Center => free / 2.0,
            Align::Right => free,
        };
        let baseline = y + (h - self.fonts.line(s)) / 2.0 + self.fonts.ascent(s);
        self.text(x + shift, baseline, text, s, color);
    }
}

fn paint_map(c: &mut Canvas, sheet: &LayerSheet, index: &LayerIndex, cell: i32, corner: (i32, i32)) {
    let (area, size) = (sheet.area, sheet.area.size());
    let [left, top, right, _] = MARGIN;
    let (x0, y0) = (corner.0 + left, corner.1 + top);
    let (width, height) = (size.x * cell, size.z * cell);
    c.fill([x0, y0, width, height], GRID, 255);
    let across = [corner.0, corner.1, width + left + right, 20];
    c.label(across, Align::Center, "North ↑     X →", bold(12), ACCENT);
    c.label([corner.0, y0 - 24, left - 12, 20], Align::Center, "Z ↓", bold(12), ACCENT);
    for (i, id) in sheet.cells.iter().enumerate() {
        let (x, z) = (i as i32 % size.x, i as i32 / size.x);
        let square = [x0 + x * cell, y0 + z * cell, cell, cell];
        if !id.is_air() {
            let symbol = index.symbol(*id);
            c.fill(square, color(symbol), 255);
            c.label(square, Align::Center, &letters(symbol), plain(11), LETTER);
        } else if sheet.below.get(i).is_some_and(|b| !b.is_air()) {
            c.fill(square, REFERENCE, 255);
        }
    }
    let shade = |v: i32| if v % 5 == 0 { 145 } else { 60 };
    let line = [7, 11, 16];
    for i in 0..=size.x {
        c.fill([x0 + i * cell, y0, 1, height + 1], line, shade(area.lo.x + i));
    }
    for i in 0..=size.z {
        c.fill([x0, y0 + i * cell, width + 1, 1], line, shade(area.lo.z + i));
    }
    for i in axis_labels(area.lo.x, size.x, label_space(area), cell) {
        let at = [x0 + i * cell + cell / 2 - 36, y0 - 24, 72, 20];
        c.label(at, Align::Center, &(area.lo.x + i).to_string(), plain(11), MUTED);
    }
    for i in axis_labels(area.lo.z, size.z, 15, cell) {
        let at = [corner.0, y0 + i * cell + cell / 2 - 9, left - 9, 18];
        c.label(at, Align::Right, &(area.lo.z + i).to_string(), plain(11), MUTED);
    }
}

fn paint(sheet: &LayerSheet, index: &LayerIndex, title: &str) -> Result<Pixmap> {
    if sheet.cells.is_empty() {
        fail!("{TOO_LARGE}");
    }
    let mut fonts = Fonts::new(title)?;
    let (area, size) = (sheet.area, sheet.area.size());
    let [left, top, right, bottom] = MARGIN;
    let header = if sheet.below.is_empty() { 86 } else { 105 };
    let across = (LIMIT - left - right - KEY_WIDTH) / size.x;
    let cell = across.min((LIMIT - top - bottom - header) / size.z).min(30);
    let widest = sheet.types.iter().map(|(id, _)| letters(index.symbol(*id)));
    if cell < 14 || widest.into_iter().any(|text| fonts.width(&text, plain(11)) >= cell as f32) {
        fail!("The full layer would make the cell labels unreadable. Select a smaller area to save a PNG.");
    }
    let (map_width, map_height) = (size.x * cell + left + right, size.z * cell + top + bottom);
    let key = map_width.max(310);

    // The key decides how high the picture has to be.
    let (state, line) = (plain(13), fonts.line(plain(13)));
    let mut y = header + 30;
    let mut rows = Vec::new();
    for (id, count) in &sheet.types {
        let lines = fonts.wrap(&layer_label(*id), state, (KEY_WIDTH - 132) as f32);
        let height = ((lines.len() as f32 * line).ceil() as i32 + 8).max(30);
        rows.push((y, height, index.symbol(*id), lines, *count));
        y += height;
        if y + 16 > LIMIT {
            fail!("The key exceeds the PNG height. Select a region with fewer block states.");
        }
    }
    let (width, height) = (key + KEY_WIDTH, (header + map_height).max(y + 16));
    let Some(pixels) = Pixmap::new(width as u32, height as u32) else {
        fail!("Not enough memory to create the layer image.");
    };
    let mut c = Canvas { pixels, fonts };
    c.pixels.fill(tiny_skia::Color::from_rgba8(BACKGROUND[0], BACKGROUND[1], BACKGROUND[2], 255));

    let heading = format!("Y = {}    ·    {title}", area.lo.y);
    let heading = c.fonts.elide(&heading, bold(21), (width - 48) as f32);
    c.text(24.0, 33.0, &heading, bold(21), INK);
    let Area { lo, hi } = area;
    let blocks = amount(sheet.count, "block");
    let range = format!("X  {} to {}     ·     Z  {} to {}     ·     {blocks}", lo.x, hi.x, lo.z, hi.z);
    c.text(24.0, 60.0, &range, plain(14), MUTED);
    if !sheet.below.is_empty() {
        c.fill([24, 74, 13, 13], REFERENCE, 255);
        let note = format!("Reference only    ·    Y = {}    ·    Excluded from counts", lo.y - 1);
        c.text(46.0, 86.0, &note, plain(14), MUTED);
    }
    paint_map(&mut c, sheet, index, cell, ((key - map_width) / 2, header));

    c.text(key as f32, (header + 16) as f32, "Block state", bold(13), ACCENT);
    c.text((key + KEY_WIDTH - 63) as f32, (header + 16) as f32, "Count", bold(13), ACCENT);
    for (y, height, symbol, lines, count) in rows {
        let chip = [key, y + (height - 1) / 2 - 11, 44, 23];
        c.fill(chip, color(symbol), 255);
        c.label(chip, Align::Center, &letters(symbol), bold(12), BACKGROUND);
        let first = y as f32 + (height as f32 - lines.len() as f32 * line) / 2.0 + c.fonts.ascent(state);
        for (i, text) in lines.iter().enumerate() {
            c.text((key + 52) as f32, first + i as f32 * line, text, state, INK);
        }
        c.label([key + 338, y, 54, height], Align::Right, &number(count), state, INK);
    }
    Ok(c.pixels)
}
/// The whole level with its key as a PNG file. At most 4,096 pixels on each side.
pub fn layer_png(sheet: &LayerSheet, index: &LayerIndex, title: &str) -> Result<Vec<u8>> {
    let pixels = paint(sheet, index, title)?;
    let rgb: Vec<u8> = pixels.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, pixels.width(), pixels.height());
    encoder.set_color(png::ColorType::Rgb);
    let done = encoder.write_header().and_then(|mut w| w.write_image_data(&rgb));
    done.map_err(|e| strata_core::Error(e.to_string()))?;
    Ok(file)
}
