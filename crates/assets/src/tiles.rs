//! Texture tiles: pictures from the client, tinted, or plain patterns in their place.

use crate::TILE;
use std::sync::LazyLock;
use strata_core::format::Picture;

/// The 16 dyes, in the order of the game's menus.
pub const DYES: [(&str, [u8; 3]); 16] = [
    ("white", [0xf9, 0xff, 0xfe]),
    ("orange", [0xf9, 0x80, 0x1d]),
    ("magenta", [0xc7, 0x4e, 0xbd]),
    ("light_blue", [0x3a, 0xb3, 0xda]),
    ("yellow", [0xfe, 0xd8, 0x3d]),
    ("lime", [0x80, 0xc7, 0x1f]),
    ("pink", [0xf3, 0x8b, 0xaa]),
    ("gray", [0x47, 0x4f, 0x52]),
    ("light_gray", [0x9d, 0x9d, 0x97]),
    ("cyan", [0x16, 0x9c, 0x9c]),
    ("purple", [0x89, 0x32, 0xb8]),
    ("blue", [0x3c, 0x44, 0xaa]),
    ("brown", [0x83, 0x54, 0x32]),
    ("green", [0x5e, 0x7c, 0x16]),
    ("red", [0xb0, 0x2e, 0x26]),
    ("black", [0x1d, 0x1d, 0x21]),
];
/// The color of a dye, or gray for an unknown name.
pub fn dye(name: &str) -> [u8; 3] {
    DYES.iter().find(|(n, _)| *n == name).map_or([0xa0, 0xa0, 0xa4], |(_, c)| *c)
}

/// Read a PNG of any kind as RGBA.
pub fn decode(bytes: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut raw = vec![0; reader.output_buffer_size().filter(|n| *n <= 1 << 26)?];
    let info = reader.next_frame(&mut raw).ok()?;
    raw.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw,
        png::ColorType::Rgb => raw.as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => {
            raw.as_chunks::<2>().0.iter().flat_map(|c| [c[0], c[0], c[0], c[1]]).collect()
        }
        _ => raw.iter().flat_map(|c| [*c, *c, *c, 255]).collect(),
    };
    let (width, height) = (info.width, info.height);
    (width > 0 && height > 0).then_some(Picture { width, height, rgba })
}

/// Colors for missing textures by a part of their name. Specific names come first,
/// such as dark oak before oak.
const SWATCHES: &str = "cherry_leaves f3aec4 leaves 659947 pale_oak e9e1d4 dark_oak 654128 oak c39560 \
    spruce 92613a birch f4de9f acacia c66741 cherry f1b6b5 mangrove 9b483b jungle b7825b warped 2d8879 \
    crimson 953c58 bamboo d3c558 barrel 956637 chest c78842 ladder ba884d bookshelf 995d37 \
    crafting 976331 oxidized 54b49a weathered 73a586 exposed a68065 copper d37c52 sea_lantern c3ebd9 \
    soul_ 5cf5ed lantern ffb439 torch ffc965 glowstone eac079 lava ff7b0b water_still f1faff \
    granite b9806e quartz eee8df calcite e8e8e4 snow fbfcff iron c3c6c8 gold ffdb44 diamond 52dfdd \
    emerald 2ac580 coal 343338 lapis 295ab5 obsidian 36304c amethyst a17bc3 dark_prismarine 32605b \
    prismarine 76baae purpur c38cc3 mossy 84916f grass 88af50 moss 6a9241 fern 579353 mud 8c6653 \
    dirt 8c5f3d red_sand d67538 sand f0dda0 nether 663240 blackstone 40394a deepslate 535363 \
    basalt 585664 end_stone e6e1ab stone 949696 andesite 969da4 diorite d0d0d2 gravel 988d8b \
    tuff 717e72 brick b8644f terracotta b56746 ender 36304c wither_skeleton 3c3c3e skeleton c4c4c4 \
    zombie 5a8a48 creeper 62b254 steve b98a6c piglin e8a48c dragon# 262329 decorated_pot a4553d \
    conduit a48f74 bell_body f2c84b shulker 976997 end_portal# 173b3f barrier c83c3c";

fn swatch(path: &str) -> [u8; 3] {
    let name = path.rsplit('/').next().unwrap_or(path);
    static COLORS: LazyLock<Vec<(&str, [u8; 3])>> = LazyLock::new(|| {
        let words: Vec<_> = SWATCHES.split_whitespace().collect();
        let color = |hex| u32::from_str_radix(hex, 16).expect("a color").to_be_bytes();
        words
            .as_chunks::<2>()
            .0
            .iter()
            .map(|w| (w[0], color(w[1])))
            .map(|(n, [_, r, g, b])| (n, [r, g, b]))
            .collect()
    });
    if name.contains("glass") {
        return name.split_once("_stained_glass").map_or([0xa8, 0xe8, 0xf4], |(color, _)| dye(color));
    }
    let dyed = ["_wool", "_carpet", "_concrete", "_concrete_powder", "_terracotta", "_bed"];
    if let Some((suffix, color)) = dyed.iter().find_map(|s| Some((*s, dye(name.strip_suffix(s)?)))) {
        // Fired clay mutes the dye.
        let [r, g, b] = color.map(u16::from);
        let muted = [(2 * r + 170) / 3, (2 * g + 95) / 3, (2 * b + 65) / 3].map(|c| c as u8);
        return if suffix == "_terracotta" { muted } else { color };
    }
    if let Some(color) = name.strip_prefix("shulker_") {
        return dye(color);
    }
    // The plain chest is "entity/chest/normal".
    let known = |text: &str| COLORS.iter().find(|(part, _)| text.contains(part));
    if let Some((_, color)) = known(name).or_else(|| known(path)) {
        return *color;
    }
    // Any other name keeps one color of its own.
    let hash = name.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    let hue = (hash % 360) as f32 / 60.0;
    let (value, saturation) = (182.0, 75.0 / 255.0);
    [5.0, 3.0, 1.0].map(|n| {
        let k = (n + hue) % 6.0;
        (value * (1.0 - saturation * k.min(4.0 - k).clamp(0.0, 1.0))).round() as u8
    })
}
/// A pattern of 16 by 16 pixels that keeps families of blocks recognizable.
fn stand_in(path: &str) -> Picture {
    let name = path.rsplit('/').next().unwrap_or(path);
    let color = swatch(path);
    let glass = path.starts_with("block/") && path.contains("glass");
    let (brick, planks) = (name.contains("brick"), name.ends_with("_planks"));
    let log = name.ends_with("_log") || name.ends_with("_wood");
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let mut c = color;
            let border = x == 0 || y == 0 || x == 15 || y == 15;
            let alpha = if !glass {
                255
            } else if border {
                200
            } else {
                56
            };
            let mut shade = 100 + (x * 19 + y * 11 + x * y * 3) % 14;
            if (brick || planks) && y % 4 == 0 {
                shade += 25;
            }
            if brick && (x + y / 4 * 4) % 8 == 0 {
                shade += 25;
            }
            if log {
                shade += if name.starts_with("stripped_") { 0 } else { 25 } + (x * 7) % 15;
            }
            if name.starts_with("flowering_") && (x * 17 + y * 5) % 11 < 2 {
                c = [0xe9, 0x94, 0xc5];
            }
            rgba.extend(c.map(|c| (f32::from(c) * 100.0 / shade as f32).round() as u8));
            rgba.push(alpha);
        }
    }
    Picture { width: 16, height: 16, rgba }
}

/// The finished tile for a texture path such as "block/stone".
pub fn tile(path: &str, png: Option<&[u8]>, tint: Option<[u8; 3]>) -> Vec<u8> {
    let picture = png.and_then(decode).unwrap_or_else(|| stand_in(path));
    let (w, mut h) = (picture.width as usize, picture.height as usize);
    // Tall blocks and items are animations. Show the first frame.
    if h > w && (path.starts_with("block/") || path.starts_with("item/")) {
        h = w;
    }
    // A quarter of a large sheet each way, from the corner that the name gives.
    let corner = path.split_once('#').and_then(|(_, at)| at.split_once(','));
    let part = |n: &str| n.parse::<usize>().ok().filter(|n| *n < 512);
    let corner = corner.and_then(|(x, y)| Some((part(x)?, part(y)?)));
    let (glass, water) = (path == "block/glass", path == "block/water_still");
    let mut out = Vec::with_capacity(TILE * TILE * 4);
    for y in 0..TILE {
        for x in 0..TILE {
            let spot = |at: usize, first: usize, full: usize| match corner {
                Some(_) => (2 * (first + at) + 1) * full / 512 % full,
                None => (2 * at + 1) * full / (2 * TILE),
            };
            let (left, top) = corner.unwrap_or_default();
            let at = 4 * (spot(y, top, h) * w + spot(x, left, w));
            let mut c = [picture.rgba[at], picture.rgba[at + 1], picture.rgba[at + 2], picture.rgba[at + 3]];
            if glass && c[3] == 0 {
                c = [0xa8, 0xe8, 0xf4, 44];
            }
            if water {
                c[3] = 205;
            }
            for (c, t) in c.iter_mut().zip(tint.into_iter().flatten()) {
                *c = (u16::from(*c) * u16::from(t) / 255) as u8;
            }
            out.extend(c);
        }
    }
    out
}

/// Half the size. Clear pixels do not bleed their color into the edges of leaves.
pub fn halve(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 4);
    for rows in pixels[..width * height * 4].chunks_exact(width * 8) {
        let (upper, lower) = rows.split_at(width * 4);
        for (a, b) in upper.as_chunks::<8>().0.iter().zip(lower.as_chunks::<8>().0) {
            let four = [&a[..4], &a[4..], &b[..4], &b[4..]].map(|p| [p[0], p[1], p[2], p[3]].map(u32::from));
            let alpha: u32 = four.iter().map(|p| p[3]).sum();
            if alpha == 0 && four == [[0; 4]; 4] {
                out.extend([0; 4]);
                continue;
            }
            for c in 0..3 {
                let sum: u32 = four.iter().map(|p| p[c] * p[3]).sum();
                let plain: u32 = four.iter().map(|p| p[c]).sum();
                out.push(sum.checked_div(alpha).unwrap_or(plain / 4) as u8);
            }
            out.push((alpha / 4) as u8);
        }
    }
    out
}
/// The levels below a picture, each half as large as the one before, one after the other.
/// `levels` counts the picture itself.
pub fn smaller(pixels: &[u8], width: usize, height: usize, levels: u32) -> Vec<u8> {
    let (mut out, mut last) = (Vec::with_capacity(pixels.len() / 3), 0..0);
    for level in 1..levels {
        let before = if level == 1 { pixels } else { &out[last] };
        let next = halve(before, width >> (level - 1), height >> (level - 1));
        last = out.len()..out.len() + next.len();
        out.extend(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_pixels_do_not_darken_edges() {
        let green = [10, 200, 30, 255];
        let clear = [0, 0, 0, 0];
        let pixels = [green, clear, clear, green].concat();
        assert_eq!(halve(&pixels, 2, 2), [10, 200, 30, 127]);
        assert_eq!(halve(&[clear; 4].concat(), 2, 2), clear);
        let four = smaller(&green.repeat(8 * 4), 8, 4, 3);
        assert_eq!(four.len(), (4 * 2 + 2) * 4);
        assert!(four.chunks(4).all(|c| c == green));
    }
    #[test]
    fn stand_in_colors() {
        assert_eq!(swatch("dark_oak_planks"), [0x65, 0x41, 0x28]);
        assert_eq!(swatch("blackstone"), [0x40, 0x39, 0x4a]);
        assert_eq!(swatch("red_stained_glass"), dye("red"));
        assert_eq!(swatch("light_blue_concrete_powder"), dye("light_blue"));
        assert_eq!(swatch("white_terracotta"), [222, 201, 191]);
        assert_eq!(swatch("terracotta"), [0xb5, 0x67, 0x46]);
        let odd = swatch("sponge");
        assert_eq!((odd.iter().max(), odd.iter().min()), (Some(&182), Some(&128)));
        assert_eq!(swatch("block/sponge"), odd);
        assert_eq!(swatch("entity/chest/normal"), [0xc7, 0x88, 0x42]);
        assert_eq!(swatch("entity/chest/ender_left"), [0x36, 0x30, 0x4c]);
        assert_eq!(swatch("entity/chest/copper_oxidized"), [0x54, 0xb4, 0x9a]);
    }
    #[test]
    fn tiles_from_pictures() {
        let png = |w: u32, h: u32, rgba: &[u8]| {
            let mut out = Vec::new();
            let mut e = png::Encoder::new(&mut out, w, h);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(rgba).unwrap();
            out
        };
        // Two frames: red, then green.
        let film = png(1, 2, &[200, 0, 0, 255, 0, 200, 0, 255]);
        let block = tile("block/film", Some(&film), None);
        assert_eq!(block.len(), TILE * TILE * 4);
        assert!(block.chunks(4).all(|c| c == [200, 0, 0, 255]));
        let skin = tile("entity/film", Some(&film), Some([255, 100, 0]));
        assert_eq!(skin[..4], [200, 0, 0, 255]);
        assert_eq!(skin[skin.len() - 4..], [0, 78, 0, 255]);
        let clear = png(1, 1, &[0, 0, 0, 0]);
        assert_eq!(tile("block/glass", Some(&clear), None)[..4], [0xa8, 0xe8, 0xf4, 44]);
        assert_eq!(tile("block/stone", Some(&clear), None)[3], 0);
        assert_eq!(tile("block/water_still", Some(&clear), None)[3], 205);
        assert_eq!(tile("block/stone", Some(b"not a picture"), None), tile("block/stone", None, None));
        assert!(decode(&film[..film.len() / 2]).is_none());
        // A corner that no sheet has, from the model of a pack.
        assert_eq!(tile("block/film#18446744073709551615,0", Some(&film), None).len(), TILE * TILE * 4);
    }
}
