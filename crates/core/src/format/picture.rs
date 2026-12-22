//! Pictures inside blueprints and litematics.

use crate::{Error, Result};

/// Pixels from top left, red, green, blue and alpha, not premultiplied.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
impl Picture {
    /// Transparent.
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, rgba: vec![0; width as usize * height as usize * 4] }
    }
    /// Smoothly scaled: averages when smaller, blends when larger.
    pub fn resized(&self, width: u32, height: u32) -> Self {
        let (w, h) = (self.width as usize, self.height as usize);
        if (width, height) == (self.width, self.height) || w * h == 0 || self.rgba.len() < w * h * 4 {
            return if (width, height) == (self.width, self.height) {
                self.clone()
            } else {
                Self::new(width, height)
            };
        }
        // Weigh colors by their alpha, or transparent pixels would bleed in.
        let source: Vec<[f32; 4]> = self
            .rgba
            .as_chunks()
            .0
            .iter()
            .map(|[r, g, b, a]| {
                let alpha = f32::from(*a) / 255.0;
                [f32::from(*r) * alpha, f32::from(*g) * alpha, f32::from(*b) * alpha, f32::from(*a)]
            })
            .collect();
        let mix = |parts: &[(usize, f32)], pixel: &dyn Fn(usize) -> [f32; 4]| {
            parts.iter().fold([0.0; 4], |mut sum, (i, weight)| {
                sum.iter_mut().zip(pixel(*i)).for_each(|(s, v)| *s += v * weight);
                sum
            })
        };
        let columns = weights(w, width as usize);
        let rows = weights(h, height as usize);
        let mut wide = Vec::with_capacity(columns.len() * h);
        for y in 0..h {
            wide.extend(columns.iter().map(|c| mix(c, &|x| source[y * w + x])));
        }
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in &rows {
            for x in 0..columns.len() {
                let [r, g, b, a] = mix(row, &|y| wide[y * columns.len() + x]);
                let color = |c: f32| if a > 0.0 { (c * 255.0 / a).round() as u8 } else { 0 };
                rgba.extend([color(r), color(g), color(b), a.round() as u8]);
            }
        }
        Self { width, height, rgba }
    }
    /// The middle square, scaled so that it fills `size` × `size`.
    pub fn thumbnail(&self, size: u32) -> Self {
        let (w, h, s) = (u64::from(self.width), u64::from(self.height), u64::from(size));
        if w * h == 0 {
            return Self::new(size, size);
        }
        let (wide, high) =
            if s * w / h >= s { ((s * w / h) as u32, size) } else { (size, (s * h / w) as u32) };
        let scaled = self.resized(wide, high.max(size));
        let (left, top) = ((scaled.width - size) / 2, (scaled.height - size) / 2);
        let mut out = Self { width: size, height: size, rgba: Vec::new() };
        for y in top..top + size {
            let start = (y as usize * scaled.width as usize + left as usize) * 4;
            out.rgba.extend(&scaled.rgba[start..start + size as usize * 4]);
        }
        out
    }
    pub fn png(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let write = |e: png::EncodingError| Error(e.to_string());
        let mut writer = encoder.write_header().map_err(write)?;
        writer.write_image_data(&self.rgba).map_err(write)?;
        writer.finish().map_err(write)?;
        Ok(out)
    }
}

/// For each new pixel, the old ones it is made of and their share.
fn weights(from: usize, to: usize) -> Vec<Vec<(usize, f32)>> {
    let step = from as f64 / to as f64;
    let blend = |i: usize| {
        let at = ((i as f64 + 0.5) * step - 0.5).clamp(0.0, (from - 1) as f64);
        let (low, part) = (at.floor() as usize, at.fract() as f32);
        vec![(low, 1.0 - part), ((low + 1).min(from - 1), part)]
    };
    let average = |i: usize| {
        let (start, end) = (i as f64 * step, ((i + 1) as f64 * step).min(from as f64));
        let share = |p: usize| ((end.min(p as f64 + 1.0) - start.max(p as f64)) / (end - start)) as f32;
        (start as usize..(end.ceil() as usize).min(from)).map(|p| (p, share(p))).collect()
    };
    (0..to).map(|i| if to < from { average(i) } else { blend(i) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_fill_a_square() {
        let mut p = Picture::new(300, 200);
        for (i, pixel) in p.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *pixel = [if i % 300 < 150 { 200 } else { 40 }, 90, 30, 255];
        }
        for size in [96, 140, 250] {
            let t = p.thumbnail(size);
            assert_eq!((t.width, t.height, t.rgba.len()), (size, size, (size * size * 4) as usize));
            assert_eq!(t.rgba[..4], [200, 90, 30, 255]);
            assert_eq!(t.rgba[t.rgba.len() - 4..], [40, 90, 30, 255]);
        }
        assert_eq!(Picture::new(5, 1).thumbnail(96), Picture::new(96, 96));
        assert_eq!(p.resized(300, 200), p);
        // A clear pixel must not darken its neighbor.
        let edge = Picture { width: 2, height: 1, rgba: vec![250, 100, 0, 255, 0, 0, 0, 0] };
        assert_eq!(edge.resized(1, 1).rgba, [250, 100, 0, 128]);
    }
    #[test]
    fn png_round_trip() {
        let p = Picture { width: 2, height: 1, rgba: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let bytes = p.png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().unwrap();
        let mut rgba = vec![0; 8];
        reader.next_frame(&mut rgba).unwrap();
        assert_eq!(rgba, p.rgba);
    }
}
