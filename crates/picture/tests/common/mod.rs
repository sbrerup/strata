//! Helpers for tests. Nothing here reads the player's settings.
#![allow(dead_code)]

use std::io::Write;
use std::sync::{Arc, LazyLock};
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_core::{Area, Id, Pos, Tag, World, block};
use strata_picture::Furnisher;
use strata_picture::render::{Pick, View, pick, render};

pub const SOUTH: View = View::Side(4);

pub fn bare() -> Furnisher {
    Furnisher::new(&Assets::without_client())
}
/// The newest client on this computer.
pub fn client() -> Option<Furnisher> {
    static ASSETS: LazyLock<Arc<Assets>> = LazyLock::new(Assets::open);
    if !ASSETS.has_client() {
        eprintln!("Skipped: no Minecraft client was found.");
        return None;
    }
    Some(Furnisher::new(&ASSETS))
}
/// A resource pack without a client below it.
pub fn pack(files: &[(&str, Vec<u8>)]) -> Furnisher {
    let assets = Assets::without_client();
    dress(&assets, files);
    Furnisher::new(&assets)
}
pub fn dress(assets: &Assets, files: &[(&str, Vec<u8>)]) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("pack.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in [("pack.mcmeta", b"{}".to_vec())].iter().chain(files) {
        zip.start_file(*name, plain).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
    assets.set_pack(Some(&path)).unwrap();
}
pub fn plain_png(size: u32, rgba: [u8; 4]) -> Vec<u8> {
    let picture = Picture { width: size, height: size, rgba: rgba.repeat((size * size) as usize) };
    strata_picture::png(&picture).unwrap()
}

pub fn world(blocks: &[(Pos, &str)]) -> World {
    let mut w = World::default();
    w.begin("Test");
    for (p, id) in blocks {
        w.put(*p, block(id)).unwrap();
    }
    w.commit();
    w
}
pub fn put(w: &mut World, p: Pos, id: Id, tile: Option<Tag>) {
    w.begin("Test");
    w.put_with(p, id, tile.map(Arc::new)).unwrap();
    w.commit();
}
pub fn see(f: &Furnisher, w: &World, area: Area, view: View, size: u32) -> Picture {
    render(f, w, area, view, (size, size)).unwrap().picture
}
pub fn hit(f: &Furnisher, w: &World, area: Area, view: View, pixel: [u32; 2]) -> Pick {
    pick(f, w, area, view, (160, 160), &[pixel]).unwrap().0[0]
}
pub fn rgb(p: &Picture, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * p.width + x) * 4) as usize;
    [p.rgba[at], p.rgba[at + 1], p.rgba[at + 2]]
}
/// How many pixels differ.
pub fn changed(a: &Picture, b: &Picture) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(a, b)| a != b).count()
}
pub fn floats(list: &[f64]) -> Tag {
    Tag::list(list.iter().map(|n| Tag::Float(*n as f32)).collect())
}
pub fn doubles(list: &[f64]) -> Tag {
    Tag::list(list.iter().map(|n| Tag::Double(*n)).collect())
}
pub fn object(id: &str, at: [f64; 3]) -> Tag {
    Tag::map([("id", format!("minecraft:{id}").into()), ("Pos", doubles(&at))])
}
