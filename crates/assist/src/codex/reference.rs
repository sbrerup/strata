//! A picture of what the user has in mind.

use image::{DynamicImage, ImageDecoder, ImageReader};
use std::collections::BTreeMap;
use std::io::Cursor;
use strata_assets::Assets;
use strata_core::block::{block, registry};
use strata_core::format::Picture;
use strata_core::{Result, fail};

/// The longest side that is sent.
const SIDE: u32 = 1024;
const MAX_PIXELS: u64 = 64_000_000;
/// Building blocks to recognize in a picture, besides every concrete and terracotta.
const BLOCKS: &str = "stone stone_bricks oak_planks spruce_planks birch_planks dark_oak_planks \
    cherry_planks acacia_planks mangrove_planks bricks sandstone deepslate_bricks quartz_block \
    prismarine dark_prismarine polished_andesite calcite terracotta";

/// Reads a PNG, JPEG or WebP the right way up and makes it fit into 1024 × 1024.
pub fn open(bytes: &[u8]) -> Result<Picture> {
    let decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map(ImageReader::into_decoder);
    let Ok(Ok(mut decoder)) = decoder else { fail!("The reference image could not be opened.") };
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        fail!("Choose an image of up to 64 megapixels.");
    }
    if decoder.total_bytes() > 4 * MAX_PIXELS {
        fail!("Choose an image with fewer pixels.");
    }
    let turn = decoder.orientation();
    let Ok(mut image) = DynamicImage::from_decoder(decoder) else {
        fail!("The reference image could not be opened.")
    };
    if let Ok(turn) = turn {
        image.apply_orientation(turn);
    }
    let rgba = image.into_rgba8();
    let picture = Picture { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
    let (width, height) = fit(picture.width, picture.height, SIDE);
    Ok(if width < picture.width || height < picture.height {
        picture.resized(width, height)
    } else {
        picture
    })
}
/// The size that touches the square and keeps the shape.
fn fit(width: u32, height: u32, side: u32) -> (u32, u32) {
    let (w, h, s) = (u64::from(width.max(1)), u64::from(height.max(1)), u64::from(side));
    let (w, h) = if w >= h { (s, s * h / w) } else { (s * w / h, s) };
    (w.max(1) as u32, h.max(1) as u32)
}
/// On white, as it is sent.
pub fn flat(mut picture: Picture) -> Picture {
    for pixel in picture.rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for c in &mut pixel[..3] {
            *c = ((u32::from(*c) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
    picture
}

/// The three building blocks that a picture shows most, by color. For
/// `Request::palette` and the `referencePalette` of the offline planner.
pub fn palette(picture: &Picture, assets: &Assets) -> Vec<String> {
    let colored = registry().keys().filter(|k| k.ends_with("_concrete") || k.ends_with("_terracotta"));
    let mut swatches = BTreeMap::new();
    for id in BLOCKS.split_whitespace().chain(colored.map(AsRef::as_ref)) {
        if let [r, g, b, alpha] = assets.icon(block(id), 48).resized(1, 1).rgba[..]
            && alpha > 0
        {
            swatches.insert(id, [r, g, b]);
        }
    }
    let (width, height) = fit(picture.width, picture.height, 48);
    let mut seen = BTreeMap::<&str, usize>::new();
    for [r, g, b, a] in picture.resized(width, height).rgba.as_chunks().0 {
        let far = |c: &[u8; 3]| -> i32 {
            c.iter().zip([r, g, b]).map(|(a, b)| (i32::from(*a) - i32::from(*b)).pow(2)).sum()
        };
        if *a >= 100
            && let Some((id, _)) = swatches.iter().min_by_key(|(_, color)| far(color))
        {
            *seen.entry(id).or_default() += 1;
        }
    }
    let mut found: Vec<_> = seen.into_iter().collect();
    found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    found.into_iter().take(3).map(|(id, _)| id.to_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(fit(2048, 780, SIDE), (1024, 390));
        assert_eq!(fit(1000, 4000, SIDE), (256, 1024));
        assert_eq!(fit(90_000, 1, SIDE), (1024, 1));
        let small = Picture { width: 3, height: 1, rgba: vec![0, 0, 0, 0, 200, 0, 0, 255, 0, 0, 0, 128] };
        let read = open(&small.png().unwrap()).unwrap();
        assert_eq!(read, small);
        assert_eq!(flat(read).rgba, [255, 255, 255, 255, 200, 0, 0, 255, 127, 127, 127, 255]);
        let wide = open(&Picture::new(3000, 30).png().unwrap()).unwrap();
        assert_eq!((wide.width, wide.height), (1024, 10));
    }
    #[test]
    fn other_formats() {
        let red = image::RgbImage::from_pixel(1500, 750, image::Rgb([200, 30, 30]));
        let mut turned = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut turned);
        // One field: orientation 6, a quarter turn.
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        image::ImageEncoder::set_exif_metadata(&mut encoder, exif.to_vec()).unwrap();
        encoder.encode_image(&red).unwrap();
        let mut webp = Vec::new();
        red.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(&mut webp)).unwrap();
        for (bytes, size) in [(turned, (512, 1024)), (webp, (1024, 512))] {
            let picture = open(&bytes).unwrap();
            assert_eq!((picture.width, picture.height), size);
            assert!(picture.rgba[0].abs_diff(200) < 5 && picture.rgba[1].abs_diff(30) < 5);
        }
    }
    #[test]
    fn unreadable() {
        for bytes in [&b""[..], b"\x89PNG\r\n\x1a\n", b"GIF89a", &[0; 100]] {
            assert_eq!(open(bytes).unwrap_err().0, "The reference image could not be opened.");
        }
        // Only the header is read before the size is refused.
        let sides = [
            (0x40, 8, "Choose an image of up to 64 megapixels."),
            (0x1f, 16, "Choose an image with fewer pixels."),
        ];
        for (side, depth, message) in sides {
            let mut huge = Picture::new(1, 1).png().unwrap();
            huge[16..25].copy_from_slice(&[0, 0, side, 0, 0, 0, side, 0, depth]);
            let crc = crc32(&huge[12..29]);
            huge[29..33].copy_from_slice(&crc.to_be_bytes());
            assert_eq!(open(&huge).unwrap_err().0, message);
        }
    }
    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0, |crc, byte| {
            (0..8)
                .fold(crc ^ u32::from(*byte), |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })
        })
    }
    #[test]
    fn main_blocks() {
        let assets = Assets::without_client();
        let color =
            |id: &str| -> [u8; 4] { assets.icon(block(id), 48).resized(1, 1).rgba[..].try_into().unwrap() };
        let mut rgba = Vec::new();
        for (id, rows) in [("bricks", 24), ("quartz_block", 14), ("dark_prismarine", 8), ("stone", 2)] {
            let [r, g, b, _] = color(id);
            rgba.extend([r, g, b, 255].repeat(48 * rows));
        }
        let picture = Picture { width: 48, height: 48, rgba };
        assert_eq!(palette(&picture, &assets), ["bricks", "quartz_block", "dark_prismarine"]);
        assert!(palette(&Picture::new(9, 9), &assets).is_empty());
    }
}
