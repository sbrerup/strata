//! Times of large projects: `cargo run --release -p strata-core --example speed FOLDER`
//! writes three files there and measures them. With a file, it only loads that.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use strata_core::block::Transform;
use strata_core::format::{Format, export_bytes, load_bytes, load_file, project_bytes, save_atomic};
use strata_core::pattern::Stamp;
use strata_core::site::site_changes;
use strata_core::survey::{attach_survey, validate_site_edit};
use strata_core::world::Chunk;
use strata_core::*;

fn time<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    println!("{name:<34}{:>10.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    result
}
fn solid() -> World {
    let mut w = World::default();
    let (stone, dirt) = (block("stone"), block("dirt"));
    for p in Area::new(Pos::ZERO, Pos::new(207, 223, 207)).cells() {
        w.put(p, if p.y < 200 { stone } else { dirt }).unwrap();
    }
    w
}
/// Every other cell is empty, and the rest is one of ten states.
fn mixed() -> World {
    let names = ["stone", "dirt", "oak_planks", "bricks", "glass", "andesite", "tuff", "sand"];
    let mut states: Vec<Id> = names.iter().map(|n| block(n)).collect();
    states.extend([block("oak_stairs[facing=east]"), block("oak_log[axis=x]")]);
    let mut w = World::default();
    let mut random = 1u64;
    for p in Area::new(Pos::ZERO, Pos::new(255, 287, 255)).cells() {
        random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let n = (random >> 40) as usize % 20;
        if n < 10 {
            w.put(p, states[n]).unwrap();
        }
    }
    w
}
fn sparse() -> World {
    let mut w = World::default();
    for key in Area::new(Pos::ZERO, Pos::new(99, 9, 99)).cells() {
        w.put(key * 16 + 5, block("stone")).unwrap();
    }
    w
}
fn measure(name: &str, w: World, file: &Path) {
    println!("\n{name}: {} blocks, {} sections", w.count, w.chunks.len());
    let bytes = time("write project", || project_bytes(&w).unwrap());
    save_atomic(file, &bytes).unwrap();
    drop(w);
    let mut w = time("read project", || load_bytes(&bytes).unwrap());
    let area = time("bounds", || w.bounds());
    time("bounds again", || w.bounds());
    time("snapshot", || w.snapshot());
    let shared = w.snapshot();
    let mut n = 0;
    time("visit all", || w.visit(area, |p, id| n += (p.x ^ i32::from(id.0)) as i64));
    time("edit one block", || w.edit("One", |w| w.put(area.lo, block("glass"))).unwrap());
    time("undo one block", || w.undo());
    let mut clip = time("copy all", || Clip::copy(&w, area, true).unwrap());
    time("turn", || clip.transform(Transform::Rotate).unwrap());
    time("mirror", || clip.transform(Transform::MirrorX).unwrap());
    time("paste over", || w.edit("Paste", |w| clip.stamp(w, area.lo, Stamp::default())).unwrap());
    time("undo paste", || w.undo());
    assert!(w.chunks == shared.chunks);
    let axiom = time("write .bp", || export_bytes(&w, Format::Axiom, area, None).unwrap());
    time("read .bp", || load_bytes(&axiom).unwrap());
    if w.count > 200_000 {
        let small = Area::new(area.lo, area.lo + Pos::new(159, 79, 159));
        let tuff = block("tuff");
        time("replace 2 million blocks", || {
            w.edit("Fill", |w| small.cells().try_for_each(|p| w.put(p, tuff))).unwrap()
        });
    }
}
/// Edits on a survey of 8,388,608 blocks.
fn site() {
    let mut ground = World::default();
    let stone = Arc::new(Chunk::from_cells(&[block("stone"); 4096]));
    for key in Area::new(Pos::ZERO, Pos::new(15, 7, 15)).cells() {
        ground.put_section(key, Some(stone.clone())).unwrap();
    }
    println!("\nsurvey: {} blocks", ground.count);
    let mut w = World::default();
    w.edit("Attach", |w| {
        time("attach survey", || attach_survey(w, &ground, Pos::ZERO, 0))?;
        time("check the new survey", || validate_site_edit(w).unwrap());
        Ok(())
    })
    .unwrap();
    for (name, p) in [("first edit", Pos::splat(3)), ("next edit", Pos::splat(77))] {
        w.begin("One block");
        w.put(p, block("bricks")).unwrap();
        time(name, || validate_site_edit(&w).unwrap());
        w.commit();
    }
    w.begin("Large");
    let area = Area::new(Pos::ZERO, Pos::new(159, 79, 159));
    let glass = block("glass");
    area.cells().for_each(|p| w.put(p, glass).unwrap());
    time("replace 2 million site blocks", || validate_site_edit(&w).unwrap());
    w.commit();
    let bounds = w.bounds();
    time("list all site changes", || site_changes(&w, bounds).unwrap().total());
}
fn main() {
    let path = std::env::args().nth(1).expect("a folder or a file");
    let path = Path::new(&path);
    if path.is_file() {
        let w = time("load", || load_file(path).unwrap().world);
        println!("{} blocks, {} sections, {}", w.count, w.chunks.len(), dims(w.bounds().size()));
        return;
    }
    site();
    measure("solid", time("build solid", solid), &path.join("solid.strata"));
    measure("mixed", time("build mixed", mixed), &path.join("mixed.strata"));
    measure("sparse", time("build sparse", sparse), &path.join("sparse.strata"));
}
