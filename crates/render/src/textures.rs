//! Block tiles and drawn decals, as layers of two textures that grow when needed.

use glam::{Vec2, vec2};
use rayon::prelude::*;
use std::borrow::Cow;
use strata_assets::{Assets, MAX_TILES, TILE, TILE_LEVELS, halve, smaller};
use strata_core::format::Picture;

/// As wide as the longest line of text and high enough for a banner.
pub const DECAL: (u32, u32) = (264, 128);
const DECAL_MIPS: u32 = 4;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn array(device: &wgpu::Device, label: &str, size: (u32, u32), layers: u32, mips: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: layers },
        mip_level_count: mips,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}
/// The pixels of a layer that starts with a picture, and the part that the picture takes.
/// Its last column and row go on to the end, so that nothing else shines through the edge.
fn fitted(picture: &Picture) -> (Vec<u8>, Vec2) {
    let (mut w, mut h) = (picture.width as usize, picture.height as usize);
    let mut pixels = Cow::from(&picture.rgba);
    let stretch = |pixels: &[u8], from: (usize, usize), to: (usize, usize)| {
        let mut out = Vec::with_capacity(to.0 * to.1 * 4);
        for row in pixels.chunks_exact(from.0 * 4).take(from.1) {
            out.extend_from_slice(row);
            (from.0..to.0).for_each(|_| out.extend_from_slice(&row[row.len() - 4..]));
        }
        (from.1..to.1).for_each(|_| out.extend_from_within(out.len() - to.0 * 4..));
        out
    };
    while w > DECAL.0 as usize || h > DECAL.1 as usize {
        let even = (w.next_multiple_of(2), h.next_multiple_of(2));
        pixels = halve(&stretch(&pixels, (w, h), even), even.0, even.1).into();
        (w, h) = (even.0 / 2, even.1 / 2);
    }
    let part = vec2(w as f32 / DECAL.0 as f32, h as f32 / DECAL.1 as f32);
    (stretch(&pixels, (w, h), (DECAL.0 as usize, DECAL.1 as usize)), part)
}
/// Fill the layers from `first` on. Each comes in its full size and with the smaller ones,
/// one after the other.
fn upload(queue: &wgpu::Queue, texture: &wgpu::Texture, first: u32, layers: &[(&[u8], &[u8])]) {
    let (mut w, mut h) = (texture.width(), texture.height());
    let mut from = 0;
    for mip in 0..texture.mip_level_count() {
        let bytes = (w * h * 4) as usize;
        let mut level = Vec::with_capacity(bytes * layers.len());
        for (full, small) in layers {
            level.extend_from_slice(if mip == 0 { full } else { &small[from..from + bytes] });
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: wgpu::Origin3d { x: 0, y: 0, z: first },
                aspect: wgpu::TextureAspect::All,
            },
            &level,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: layers.len() as u32 },
        );
        from += if mip == 0 { 0 } else { bytes };
        (w, h) = (w / 2, h / 2);
    }
}

#[derive(Clone)]
pub struct Tiles {
    pub texture: wgpu::Texture,
    known: usize,
    missing: Vec<u16>,
}
impl Tiles {
    pub fn new(device: &wgpu::Device) -> Self {
        let side = TILE as u32;
        // The library alone brings most of them, and moving to a larger texture takes frames.
        let layers = device.limits().max_texture_array_layers.min(MAX_TILES as u32);
        Self {
            texture: array(device, "tiles", (side, side), layers, TILE_LEVELS),
            known: 0,
            missing: Vec::new(),
        }
    }
    /// Upload tiles made since the last call. One that another thread still paints can wait,
    /// because nothing that is shown has it yet.
    pub fn update(&mut self, queue: &wgpu::Queue, assets: &Assets) {
        let look = assets.look();
        let count = look.tile_count().min(self.texture.depth_or_array_layers() as usize);
        self.missing.extend(self.known as u16..count as u16);
        self.known = count;
        let new: Vec<_> = self.missing.extract_if(.., |i| look.painted(*i).is_some()).collect();
        for run in new.chunk_by(|a, b| a + 1 == *b) {
            let layers: Vec<_> = run.iter().filter_map(|i| look.painted(*i)).collect();
            upload(queue, &self.texture, run[0].into(), &layers);
        }
    }
}

/// Text of signs, patterns of banners and maps.
pub struct Decals {
    pub texture: wgpu::Texture,
    used: Vec<bool>,
}
impl Decals {
    pub fn new(device: &wgpu::Device) -> Self {
        Self { texture: array(device, "decals", DECAL, 16, DECAL_MIPS), used: Vec::new() }
    }
    /// Store pictures at the top left of a layer each, smaller if they do not fit. Gives the
    /// layers and the parts of them that the pictures take, or None where all layers are
    /// taken, and whether the texture was replaced.
    pub fn add(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pictures: &[&Picture],
    ) -> (Vec<Option<(u32, Vec2)>>, bool) {
        let most = device.limits().max_texture_array_layers;
        let mut from = 0;
        let mut free = || {
            let i = self.used.iter().skip(from).position(|u| !u).map_or(self.used.len(), |i| from + i);
            from = i + 1;
            self.used.resize(self.used.len().max(from.min(most as usize)), true);
            *self.used.get_mut(i)? = true;
            Some(i as u32)
        };
        let made: Vec<_> = pictures.iter().map(|p| (p, free())).collect();
        let known = self.texture.depth_or_array_layers();
        let grown = self.used.len() > known as usize;
        if grown {
            let more = (self.used.len().next_power_of_two() as u32).min(most);
            let larger = array(device, "decals", DECAL, more, DECAL_MIPS);
            let mut commands = device.create_command_encoder(&Default::default());
            for mip_level in 0..DECAL_MIPS {
                let level = |t| wgpu::TexelCopyTextureInfo { mip_level, ..wgpu::Texture::as_image_copy(t) };
                let size = wgpu::Extent3d {
                    width: DECAL.0 >> mip_level,
                    height: DECAL.1 >> mip_level,
                    depth_or_array_layers: known,
                };
                commands.copy_texture_to_texture(level(&self.texture), level(&larger), size);
            }
            queue.submit([commands.finish()]);
            self.texture = larger;
        }
        let made: Vec<_> = made
            .into_par_iter()
            .map(|(picture, i)| {
                let i = i?;
                let (pixels, part) = fitted(picture);
                let small = smaller(&pixels, DECAL.0 as usize, DECAL.1 as usize, DECAL_MIPS);
                Some((i, part, pixels, small))
            })
            .collect();
        let new: Vec<_> = made.iter().flatten().collect();
        for run in new.chunk_by(|a, b| a.0 + 1 == b.0) {
            let layers: Vec<_> = run.iter().map(|(_, _, full, small)| (&**full, &**small)).collect();
            upload(queue, &self.texture, run[0].0, &layers);
        }
        (made.into_iter().map(|m| m.map(|(i, part, ..)| (i, part))).collect(), grown)
    }
    pub fn remove(&mut self, layer: u32) {
        if let Some(used) = self.used.get_mut(layer as usize) {
            *used = false;
        }
    }
    pub fn clear(&mut self) {
        self.used.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_pixels_unless_it_is_too_big() {
        let row = |y: u32| (0..40).flat_map(move |x| [x, y as u8, 0, 255]);
        let picture = Picture { width: 40, height: 80, rgba: (0..80).flat_map(row).collect() };
        let (layer, part) = fitted(&picture);
        let at = |layer: &[u8], x: usize, y: usize| layer[(y * DECAL.0 as usize + x) * 4..][..4].to_vec();
        assert_eq!((part.x * DECAL.0 as f32, part.y * DECAL.1 as f32), (40.0, 80.0));
        assert_eq!([at(&layer, 39, 79), at(&layer, 40, 90)], [[39, 79, 0, 255], [39, 79, 0, 255]]);
        let tall = Picture { width: 41, height: 160, rgba: [9, 9, 9, 255].repeat(41 * 160) };
        let (layer, part) = fitted(&tall);
        assert_eq!((part.x * DECAL.0 as f32, part.y * DECAL.1 as f32), (21.0, 80.0));
        assert_eq!(at(&layer, 20, 79), [9, 9, 9, 255]);
    }
}
