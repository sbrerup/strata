//! Sign and display text drawn with the client's own letters, and banner patterns.

use crate::draw::{Ink, blank, dab, letter};
use crate::furnish::Warnings;
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::borrow::Cow;
use strata_assets::{Look, dye};
use strata_core::format::Picture;
use strata_core::{Id, Tag};

/// Columns to the next letter, and how strongly each pixel is covered.
#[derive(Clone)]
struct Glyph {
    advance: i32,
    /// Rows above the usual top of a line.
    rise: i32,
    width: usize,
    cover: Vec<u8>,
}
/// The bitmap letters of the client or resource pack.
#[derive(Default)]
pub struct Glyphs(FxHashMap<char, Glyph>);

impl Glyphs {
    pub fn load(look: &Look) -> Self {
        let mut out = Self::default();
        for path in ["minecraft/font/include/default.json", "minecraft/font/default.json"] {
            let font = look.json(path);
            for sheet in font["providers"].as_array().into_iter().flatten() {
                out.add_sheet(look, sheet);
            }
        }
        if out.0.is_empty() {
            let row = |r: u8| (r * 16..r * 16 + 16).map(char::from).collect::<String>();
            let rows: Vec<_> = (0..16).map(|r| if r < 8 { row(r) } else { "\0".repeat(16) }).collect();
            out.add_sheet(
                look,
                &serde_json::json!({ "type": "bitmap", "file": "font/ascii.png", "ascent": 7, "chars": rows }),
            );
        }
        out
    }
    fn add_sheet(&mut self, look: &Look, sheet: &Value) {
        let (Some("bitmap"), Some(file)) = (sheet["type"].as_str(), sheet["file"].as_str()) else { return };
        let (space, path) = file.split_once(':').unwrap_or(("minecraft", file));
        let Some(image) = look.image(&format!("{space}/textures/{path}")) else { return };
        let rows: Vec<&str> =
            sheet["chars"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let columns = rows.first().map_or(0, |r| r.chars().count());
        if columns == 0 {
            return;
        }
        let (cw, ch) = (image.width as usize / columns, image.height as usize / rows.len());
        let height = sheet["height"].as_u64().unwrap_or(8).clamp(1, 32) as usize;
        let rise = sheet["ascent"].as_i64().unwrap_or(7).clamp(-16, 32) as i32 - 7;
        if cw == 0 || ch == 0 {
            return;
        }
        let width = (cw * height).div_ceil(ch);
        // Letters as wide as a long sign are a mistake, and could fill the memory.
        if width > 256 {
            return;
        }
        for (r, row) in rows.iter().enumerate() {
            for (c, ch_) in row.chars().enumerate().take(columns) {
                if ch_ == '\0' || ch_ == ' ' || self.0.contains_key(&ch_) {
                    continue;
                }
                let alpha = |x: usize, y: usize| {
                    let (x, y) = ((2 * x + 1) * ch / (2 * height), (2 * y + 1) * ch / (2 * height));
                    let at = (r * ch + y) * image.width as usize + c * cw + x.min(cw - 1);
                    image.rgba[at * 4 + 3]
                };
                let cover: Vec<u8> = (0..width * height).map(|i| alpha(i % width, i / width)).collect();
                let last = (0..width).rev().find(|x| cover.iter().skip(*x).step_by(width).any(|a| *a > 0));
                let advance = last.map_or(4, |x| x as i32 + 2);
                self.0.insert(ch_, Glyph { advance, rise, width, cover });
            }
        }
    }
    fn get(&self, c: char) -> Cow<'_, Glyph> {
        if let Some(g) = self.0.get(&c) {
            return Cow::Borrowed(g);
        }
        // Anything the client's bitmap font lacks takes six columns.
        let drawn = letter(c, 8.0, 500.0, 7, 5.4);
        let (width, cover) = drawn.map_or((1, Vec::new()), |l| (l.width, l.cover));
        Cow::Owned(Glyph { advance: 6, rise: 0, width, cover })
    }
    fn advance(&self, c: char) -> i32 {
        if c == ' ' { 4 } else { self.0.get(&c).map_or(6, |g| g.advance) }
    }
}

struct Row {
    text: String,
    ink: Ink,
    bold: bool,
    italic: bool,
    width: i32,
}
fn darker(ink: Ink, percent: u32) -> Ink {
    ink.map(|c| (u32::from(c) * 100 / percent) as u8)
}
fn ink(name: &str, fallback: Ink) -> Ink {
    let rgb: u32 = match name {
        "black" => 0,
        "dark_blue" => 0x0000aa,
        "dark_green" => 0x00aa00,
        "dark_aqua" => 0x00aaaa,
        "dark_red" => 0xaa0000,
        "dark_purple" => 0xaa00aa,
        "gold" => 0xffaa00,
        "gray" => 0xaaaaaa,
        "dark_gray" => 0x555555,
        "blue" => 0x5555ff,
        "green" => 0x55ff55,
        "aqua" => 0x55ffff,
        "red" => 0xff5555,
        "light_purple" => 0xff55ff,
        "yellow" => 0xffff55,
        "white" => 0xffffff,
        _ => {
            let digits = name.strip_prefix('#').filter(|d| d.len() == 6);
            match digits.and_then(|d| u32::from_str_radix(d, 16).ok()) {
                Some(rgb) => rgb,
                None => return fallback,
            }
        }
    };
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}
/// Before Java 1.21.5 every line was JSON inside a string, even a blank one.
pub fn legacy(lines: &[Tag]) -> Option<Vec<Tag>> {
    let parse = |line: &Tag| match serde_json::from_str(line.as_str()?).ok()? {
        Value::String(text) => Some(Tag::from(text)),
        Value::Object(fields) => {
            let mut out = Tag::default();
            for (key, value) in fields {
                match value {
                    Value::String(s) => out.set(&key, s),
                    Value::Bool(b) => out.set(&key, b),
                    _ => out.set(&key, Tag::list(Vec::new())),
                };
            }
            Some(out)
        }
        Value::Array(_) => Some(Tag::list(Vec::new())),
        _ => None,
    };
    if lines.is_empty() { None } else { lines.iter().map(parse).collect() }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Board {
    Sign,
    HangingSign,
    Display,
}
/// Break a line where Minecraft does: at the last space that fits, or inside a word that is
/// wider than the limit. The space goes away.
fn wrapped<'a>(glyphs: &Glyphs, line: &'a str, bold: bool, limit: i32) -> Vec<&'a str> {
    let (mut rows, mut from) = (Vec::new(), 0);
    let (mut width, mut space) = (0, None);
    let mut at = 0;
    while let Some(c) = line[at..].chars().next() {
        if c == ' ' {
            space = Some(at);
        }
        width += glyphs.advance(c) + i32::from(bold);
        if width > limit && at > from {
            let end = space.unwrap_or(at);
            rows.push(&line[from..end]);
            from = end + usize::from(space.is_some());
            (width, space, at) = (0, None, from);
            continue;
        }
        at += c.len_utf8();
    }
    rows.push(&line[from..]);
    rows
}
/// The text of one side of a sign, or of a text display. None when it is blank.
pub fn board(glyphs: &Glyphs, data: &Tag, kind: Board, warnings: &mut Warnings) -> Option<Picture> {
    let sign = kind != Board::Display;
    let glow = sign && data.int("has_glowing_text", 0) != 0;
    let base = match (sign, glow) {
        (false, _) => [255; 3],
        (true, _) => {
            let name = data.text("color");
            let dye = dye(if name.is_empty() { "black" } else { name });
            if glow { dye } else { darker(dye, 250) }
        }
    };
    let blank_text = Tag::from("");
    let old;
    let lines = if sign {
        let lines = data.list_of("messages");
        old = legacy(lines);
        old.as_deref().unwrap_or(lines)
    } else {
        std::slice::from_ref(data.get("text").unwrap_or(&blank_text))
    };
    let limit = match kind {
        Board::Sign => 90,
        Board::HangingSign => 60,
        Board::Display => data.int("line_width", 200).max(1),
    };
    const WIDEST: i32 = 256;
    let mut rows: Vec<Row> = Vec::new();
    for line in lines {
        if line.has("extra") || line.has("translate") || line.kind() == Tag::LIST {
            warnings.add("Complex text components may be incomplete.");
        }
        let value = line.as_str().unwrap_or_else(|| line.text("text"));
        let value: String = value.chars().take(4096).collect();
        let (bold, italic) = (line.int("bold", 0) != 0, line.int("italic", 0) != 0);
        let parts = value.split('\n').flat_map(|part| {
            let mut parts = wrapped(glyphs, part, bold, limit);
            // A sign shows only what fits in the line.
            if sign && parts.len() > 1 {
                warnings.add("Signs show only the part of a line that fits.");
                parts.truncate(1);
            }
            parts
        });
        for part in parts.collect::<Vec<_>>() {
            if rows.len() >= if sign { 4 } else { 32 } {
                warnings.add("Long text is shortened in this preview.");
                break;
            }
            let width = part.chars().map(|c| glyphs.advance(c) + i32::from(bold)).sum();
            rows.push(Row { text: part.to_owned(), ink: ink(line.text("color"), base), bold, italic, width });
        }
    }
    if rows.iter().all(|r| r.text.is_empty()) {
        return None;
    }
    let widest = rows.iter().map(|r| r.width).max().unwrap_or(0);
    if widest > WIDEST {
        warnings.add("Long text is shortened in this preview.");
    }
    let step = if sign { 10 } else { 9 };
    let (width, height) = match kind {
        Board::Sign => (96, 48),
        Board::HangingSign => (72, 52),
        Board::Display => (widest.min(WIDEST) + 2, rows.len() as i32 * step + 2),
    };
    // Accents on the first line of a display stand above its background.
    let rises = rows.iter().take(1).flat_map(|r| r.text.chars()).map(|c| glyphs.get(c).rise);
    let above = if sign { 0 } else { rises.max().unwrap_or(0).max(1) - 1 };
    let ground = if sign { 0 } else { data.int("background", 0x4000_0000) as u32 };
    let [a, r, g, b] = ground.to_be_bytes();
    let mut out = blank(width as usize, (above + height) as usize, [r, g, b, a]);
    out.rgba[..(above * width) as usize * 4].fill(0);
    let shadow = !sign && data.int("shadow", 0) != 0;
    let mut top = if sign { (height - 40) / 2 + 1 } else { above + 1 };
    for row in &rows {
        let mut x = match data.text("alignment") {
            "left" if !sign => 1,
            "right" if !sign => width - row.width - 1,
            _ => (width - row.width) / 2,
        };
        for c in row.text.chars() {
            if c == ' ' {
                x += 4 + i32::from(row.bold);
                continue;
            }
            let glyph = glyphs.get(c);
            let mut stamp = |ink: Ink, dx: i32, dy: i32| {
                for (i, a) in glyph.cover.iter().enumerate() {
                    let (gx, gy) = ((i % glyph.width) as i32, (i / glyph.width) as i32 - glyph.rise + dy);
                    let lean = if row.italic { (-0.2 * (gy as f32 + 0.5)).round() as i32 } else { 0 };
                    dab(&mut out, x + gx + dx + lean, top + gy, ink, *a);
                }
            };
            if glow {
                let light = row.ink.iter().max().zip(row.ink.iter().min());
                let near_black = light.is_some_and(|(hi, lo)| u32::from(*hi) + u32::from(*lo) < 80);
                let outline = if near_black { [255; 3] } else { darker(row.ink, 240) };
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    stamp(outline, dx, dy);
                }
            }
            if shadow {
                stamp(darker(row.ink, 300), 1, 1);
            }
            stamp(row.ink, 0, 0);
            if row.bold {
                stamp(row.ink, 1, 0);
            }
            x += glyph.advance + i32::from(row.bold);
        }
        top += step;
    }
    Some(out)
}

/// The cloth of a banner, 40 by 80 pixels. The first layer lies at the bottom.
pub fn banner(look: &Look, id: Id, data: &Tag) -> Picture {
    let name = id.short();
    let color = name.strip_suffix("_wall_banner").or(name.strip_suffix("_banner")).unwrap_or(name);
    let [r, g, b] = dye(color);
    let mut out = blank(40, 80, [r, g, b, 255]);
    for layer in data.list_of("patterns").iter().take(6) {
        let ink = dye(layer.text("color"));
        let pattern = layer.text("pattern");
        let (space, name) = pattern.split_once(':').unwrap_or(("minecraft", pattern));
        let file = format!("{space}/textures/entity/banner/{name}.png");
        match look.image(&file) {
            Some(mask) => {
                // The front of the cloth is 20 by 40 at (1, 1) of a 64 by 64 sheet.
                let (w, h) = (mask.width as usize, mask.height as usize);
                for i in 0..40 * 80 {
                    let (x, y) = (i % 40, i / 40);
                    let (u, v) = ((2 * x + 5) * w / 256, (2 * y + 5) * h / 256);
                    dab(&mut out, x as i32, y as i32, ink, mask.rgba[(v * w + u) * 4 + 3]);
                }
            }
            None if name == "cross" => {
                // Two bars of eight pixels from corner to corner.
                let half = 4.0 * (40f32 * 40.0 + 80.0 * 80.0).sqrt() / 40.0;
                for i in 0..40 * 80 {
                    let (x, y) = ((i % 40) as f32 + 0.5, (i / 40) as f32 + 0.5);
                    if (y - 2.0 * x).abs() <= half || (80.0 - y - 2.0 * x).abs() <= half {
                        dab(&mut out, x as i32, y as i32, ink, 255);
                    }
                }
            }
            None => {}
        }
    }
    out
}
