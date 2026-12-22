//! Small images made in memory: PNG files, blending and letters.

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use damascene_fonts_inter::INTER_VARIABLE;
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use std::sync::LazyLock;
use strata_core::fonts::{Face, faces};
use strata_core::format::Picture;
use strata_core::{Error, Result};

pub type Ink = [u8; 3];

pub fn blank(width: usize, height: usize, rgba: [u8; 4]) -> Picture {
    Picture { width: width as u32, height: height as u32, rgba: rgba.repeat(width * height) }
}
/// Paint over one pixel. Nothing happens outside the picture.
pub fn dab(to: &mut Picture, x: i32, y: i32, ink: Ink, alpha: u8) {
    let inside = x >= 0 && y >= 0 && x < to.width as i32 && y < to.height as i32;
    if !inside || alpha == 0 {
        return;
    }
    let at = (y as usize * to.width as usize + x as usize) * 4;
    let px = &mut to.rgba[at..at + 4];
    let (over, under) = (u32::from(alpha) * 255, u32::from(px[3]) * (255 - u32::from(alpha)));
    let sum = over + under;
    for (c, new) in px.iter_mut().zip(ink) {
        *c = ((u32::from(new) * over + u32::from(*c) * under + sum / 2) / sum) as u8;
    }
    px[3] = ((sum + 127) / 255) as u8;
}
/// A picture as a PNG file. The same picture always gives the same bytes.
pub fn png(picture: &Picture) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let failed = |_| Error("Unable to encode the preview.".into());
    let mut encoder = png::Encoder::new(&mut out, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(&picture.rgba).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

/// How much of each pixel a letter covers.
pub struct Letter {
    pub advance: f32,
    pub width: usize,
    pub cover: Vec<u8>,
}
struct Pen {
    to: Rasterizer,
    base: f32,
    /// Squeezes letters that are wider than their place.
    narrow: f32,
    start: Point,
    at: Point,
}
impl Pen {
    fn place(&self, x: f32, y: f32) -> Point {
        point(x * self.narrow, self.base - y)
    }
}
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = self.place(x, y);
        self.at = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.place(x, y);
        self.to.draw_line(self.at, p);
        self.at = p;
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p = self.place(x, y);
        self.to.draw_quad(self.at, self.place(cx, cy), p);
        self.at = p;
    }
    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let p = self.place(x, y);
        self.to.draw_cubic(self.at, self.place(ax, ay), self.place(bx, by), p);
        self.at = p;
    }
    fn close(&mut self) {
        if self.at != self.start {
            self.to.draw_line(self.at, self.start);
            self.at = self.start;
        }
    }
}
/// The font of this computer that has a letter which Inter lacks. It may have to be read first.
pub fn face_with(c: char) -> Option<Face> {
    faces().find(|f| FontRef::from_index(f.data, f.index).is_ok_and(|f| f.charmap().map(c).is_some()))
}
/// One letter with its left edge at 0 and its baseline `base` rows down.
pub fn letter(c: char, size: f32, weight: f32, base: usize, widest: f32) -> Option<Letter> {
    static INTER: LazyLock<Option<FontRef>> = LazyLock::new(|| FontRef::new(INTER_VARIABLE).ok());
    let has = |f: &&FontRef| f.charmap().map(c).is_some();
    let other;
    let font = match INTER.as_ref().filter(has) {
        Some(inter) => inter,
        None => {
            let face = face_with(c)?;
            other = FontRef::from_index(face.data, face.index).ok()?;
            &other
        }
    };
    let place: Location = font.axes().location([("wght", weight), ("opsz", size)]);
    let glyph = font.charmap().map(c)?;
    let advance = font.glyph_metrics(Size::new(size), &place).advance_width(glyph)?;
    let narrow = (widest / advance.max(0.01)).min(1.0);
    let (width, height) = (advance.min(widest).ceil() as usize + 2, base + size.ceil() as usize / 2 + 1);
    let zero = point(0.0, 0.0);
    let to = Rasterizer::new(width, height);
    let mut pen = Pen { to, base: base as f32, narrow, start: zero, at: zero };
    let outline = font.outline_glyphs().get(glyph)?;
    outline.draw(DrawSettings::unhinted(Size::new(size), &place), &mut pen).ok()?;
    pen.close();
    let mut cover = vec![0; width * height];
    pen.to.for_each_pixel(|i, a| cover[i] = (a.clamp(0.0, 1.0) * 255.0).round() as u8);
    Some(Letter { advance: advance * narrow, width, cover })
}
/// Write a line of text with its baseline at `y`.
pub fn caption(to: &mut Picture, x: i32, y: i32, text: &str, size: f32, weight: f32, ink: Ink) {
    let base = size.ceil() as usize;
    let mut left = x as f32;
    for letter in text.chars().filter_map(|c| letter(c, size, weight, base, f32::MAX)) {
        for (i, a) in letter.cover.iter().enumerate() {
            let (dx, dy) = ((i % letter.width) as i32, (i / letter.width) as i32);
            dab(to, left.round() as i32 + dx, y - base as i32 + dy, ink, *a);
        }
        left += letter.advance;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_assets::decode;

    #[test]
    fn png_round_trip() {
        let mut p = blank(3, 2, [10, 20, 30, 255]);
        dab(&mut p, 1, 1, [255, 0, 0], 128);
        dab(&mut p, 7, 1, [255, 0, 0], 255);
        assert_eq!(p.rgba[16..20], [133, 10, 15, 255]);
        let bytes = png(&p).unwrap();
        assert_eq!(decode(&bytes), Some(p.clone()));
        assert_eq!(bytes, png(&p).unwrap());
        assert_eq!(decode(b"nothing"), None);
    }
    #[test]
    fn blending_over_nothing_keeps_the_ink() {
        let mut p = blank(1, 1, [0; 4]);
        dab(&mut p, 0, 0, [200, 100, 50], 64);
        assert_eq!(p.rgba, [200, 100, 50, 64]);
    }
    #[test]
    fn letters_have_shape() {
        let l = letter('l', 13.0, 600.0, 13, f32::MAX).unwrap();
        let w = letter('W', 13.0, 600.0, 13, f32::MAX).unwrap();
        assert!(l.advance < w.advance && w.advance < 20.0 && w.cover.len() > 13 * w.width);
        let sum = |l: &Letter| l.cover.iter().map(|a| u32::from(*a)).sum::<u32>();
        assert!(sum(&l) > 255 * 8 && sum(&w) > sum(&l));
        assert!(letter('W', 8.0, 400.0, 7, 5.5).unwrap().advance <= 5.51);
        let mut p = blank(60, 20, [0, 0, 0, 255]);
        caption(&mut p, 2, 15, "90°", 13.0, 600.0, [255; 3]);
        assert!(p.rgba.as_chunks::<4>().0.iter().filter(|c| c[0] > 128).count() > 30);
    }
}
