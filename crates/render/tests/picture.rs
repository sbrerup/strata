//! Draws real pictures and looks at their pixels. Skipped without a graphics card.

use glam::{DVec3, Vec3};
use std::sync::Arc;
use strata_assets::Assets;
use strata_core::format::Picture;
use strata_core::{Area, Pos, Set, World, block};
use strata_render::{Backdrop, Gpu, Loose, LooseVertex, Mode, Scene, View};

fn view(eye: DVec3, target: DVec3) -> View {
    let forward = (target - eye).as_vec3().normalize();
    let right = forward.cross(Vec3::Y).normalize();
    View {
        size: (640, 400),
        eye,
        target,
        right,
        up: right.cross(forward),
        forward,
        half_span: 0.5,
        distance: eye.distance(target),
        ortho: false,
        free: false,
        playing: false,
        grid: false,
        shadows: true,
        night: false,
        plane_axis: 1,
        plane_depth: 0,
        mirror_x: None,
        mirror_z: None,
        ceiling: None,
    }
}
fn at(p: &Picture, x: u32, y: u32) -> [i32; 3] {
    let i = ((y * p.width + x) * 4) as usize;
    [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2]].map(i32::from)
}
fn differing(a: &Picture, b: &Picture) -> usize {
    let far = |(x, y): (&[u8; 4], &[u8; 4])| (0..3).any(|c| x[c].abs_diff(y[c]) > 6);
    a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0).filter(|p| far(*p)).count()
}
/// Optionally keep the pictures, to look at them.
fn keep(name: &str, p: &Picture) {
    let Some(dir) = std::env::var_os("STRATA_KEEP_PICTURES") else { return };
    let file = std::fs::File::create(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, p.width, p.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&p.rgba).unwrap();
}
fn draw(gpu: &Gpu, w: &World, view: &View, backdrop: &Backdrop, loose: &[Loose]) -> Picture {
    let mut scene = Scene::new(gpu, Assets::without_client(), Arc::new(|| ()));
    let mut dirty: Set = w.chunks.keys().copied().collect();
    scene.update(gpu, w, &mut dirty, backdrop, view.eye);
    scene.finish(gpu, w, backdrop);
    scene.picture(gpu, view, loose)
}
fn tower(at: Pos) -> World {
    let mut w = World::default();
    let mut fill = |lo: Pos, hi: Pos, id: &str| {
        for p in Area::new(at + lo, at + hi).cells() {
            w.put(p, block(id)).unwrap();
        }
    };
    fill(Pos::new(-12, 0, -12), Pos::new(11, 0, 11), "stone");
    fill(Pos::new(-2, 1, -2), Pos::new(1, 9, 1), "oak_planks");
    w
}

#[test]
fn a_build_looks_the_same_everywhere_and_in_every_view() {
    let Some(gpu) = Gpu::headless() else { return };
    let eye = DVec3::new(18.0, 16.0, 22.0);
    let target = DVec3::new(0.0, 3.0, 0.0);
    let near = view(eye, target);
    let w = tower(Pos::ZERO);
    let plain = draw(&gpu, &w, &near, &Backdrop::default(), &[]);
    keep("near", &plain);
    let empty = draw(&gpu, &World::default(), &near, &Backdrop::default(), &[]);
    assert!(differing(&plain, &empty) > 40_000, "the build is visible");

    // Thirty million blocks out, nothing may shake or shift.
    let far = Pos::new(29_999_984, 64, -29_999_984);
    let away = far.as_dvec3();
    let mut there = view(eye + away, target + away);
    (there.right, there.up, there.forward) = (near.right, near.up, near.forward);
    there.plane_depth = 64;
    let distant = draw(&gpu, &tower(far), &there, &Backdrop::default(), &[]);
    keep("far", &distant);
    let changed = differing(&plain, &distant);
    assert!(changed < 400, "{changed} pixels differ far from the origin");

    // The tower's shadow falls away from the sun.
    let unlit = draw(&gpu, &w, &View { shadows: false, ..near.clone() }, &Backdrop::default(), &[]);
    assert!(differing(&plain, &unlit) > 2_000, "shadows are visible");
    let cut = Backdrop { ceiling: Some(4), ..Backdrop::default() };
    let short = draw(&gpu, &w, &View { ceiling: Some(4), ..near.clone() }, &cut, &[]);
    keep("cut", &short);
    assert!(differing(&plain, &short) > 1_000, "the ceiling hides the top");

    let mut flat = near.clone();
    flat.ortho = true;
    flat.eye = target - flat.forward.as_dvec3() * flat.distance * 3.0;
    let flat = draw(&gpu, &w, &flat, &Backdrop::default(), &[]);
    keep("ortho", &flat);
    let (a, b) = (at(&plain, 320, 200), at(&flat, 320, 200));
    assert!((0..3).all(|c| (a[c] - b[c]).abs() < 30), "the target stays in the middle: {a:?} {b:?}");
}

#[test]
fn edits_arrive_in_the_same_frame() {
    let Some(gpu) = Gpu::headless() else { return };
    let v = view(DVec3::new(10.0, 14.0, 16.0), DVec3::ZERO);
    let mut w = tower(Pos::ZERO);
    let backdrop = Backdrop::default();
    let mut scene = Scene::new(&gpu, Assets::without_client(), Arc::new(|| ()));
    let mut dirty: Set = w.chunks.keys().copied().collect();
    scene.update(&gpu, &w, &mut dirty, &backdrop, v.eye);
    scene.finish(&gpu, &w, &backdrop);
    let before = scene.picture(&gpu, &v, &[]);
    w.begin("Place");
    w.put(Pos::new(5, 1, 5), block("bricks")).unwrap();
    assert!(w.commit());
    let mut dirty = std::mem::take(&mut w.dirty);
    scene.update(&gpu, &w, &mut dirty, &backdrop, v.eye);
    assert_eq!(scene.stats().waiting, 0, "one block never waits for another thread");
    assert!(differing(&before, &scene.picture(&gpu, &v, &[])) > 300);
    w.undo();
    let mut dirty = std::mem::take(&mut w.dirty);
    scene.update(&gpu, &w, &mut dirty, &backdrop, v.eye);
    assert_eq!(differing(&before, &scene.picture(&gpu, &v, &[])), 0);
}

/// Another project opens while other threads still prepare the last one.
#[test]
fn nothing_of_the_last_project_stays() {
    let Some(gpu) = Gpu::headless() else { return };
    let v = view(DVec3::new(10.0, 14.0, 16.0), DVec3::ZERO);
    let backdrop = Backdrop::default();
    let mut large = World::default();
    large.fill(Area::new(Pos::new(-96, 0, -96), Pos::new(95, 0, 95)), block("stone")).unwrap();
    let mut small = World::default();
    small.put(Pos::ZERO, block("oak_planks")).unwrap();
    let mut scene = Scene::new(&gpu, Assets::without_client(), Arc::new(|| ()));
    scene.update(&gpu, &large, &mut large.chunks.keys().copied().collect(), &backdrop, v.eye);
    assert!(scene.stats().waiting > 0);
    scene.clear();
    scene.update(&gpu, &small, &mut small.chunks.keys().copied().collect(), &backdrop, v.eye);
    scene.finish(&gpu, &small, &backdrop);
    let shown = scene.picture(&gpu, &v, &[]);
    assert_eq!(differing(&shown, &draw(&gpu, &small, &v, &backdrop, &[])), 0);
}

#[test]
fn previews_are_tinted_and_can_show_through() {
    let Some(gpu) = Gpu::headless() else { return };
    let v = view(DVec3::new(0.5, 6.0, 20.0), DVec3::new(0.5, 4.0, 0.0));
    let w = tower(Pos::ZERO);
    // A square two blocks wide behind the tower.
    let corner =
        |x: f32, y: f32| LooseVertex { position: [x, y, 0.0], uv: [0.5, 0.5], light: [1.0, 0.0], layer: 0 };
    let mut quad = vec![
        corner(0.0, 0.0),
        corner(0.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, 1.0),
        corner(1.0, 0.0),
        corner(0.0, 0.0),
    ];
    let hidden = Loose {
        anchor: Pos::new(0, 4, -5),
        vertices: quad.clone().into(),
        mode: Mode::Removing,
        opacity: 1.0,
        ..Loose::default()
    };
    let backdrop = Backdrop::default();
    let plain = draw(&gpu, &w, &v, &backdrop, &[]);
    assert_eq!(differing(&plain, &draw(&gpu, &w, &v, &backdrop, std::slice::from_ref(&hidden))), 0);
    let through = draw(&gpu, &w, &v, &backdrop, &[Loose { through: true, ..hidden.clone() }]);
    keep("through", &through);
    assert!(differing(&plain, &through) > 100);
    quad.reverse();
    let behind = Loose { through: true, vertices: quad.into(), ..hidden };
    assert_eq!(differing(&plain, &draw(&gpu, &w, &v, &backdrop, &[behind])), 0, "seen from behind");
}
#[test]
fn a_banner_shows_its_whole_cloth_wherever_its_section_begins() {
    let Some(gpu) = Gpu::headless() else { return };
    let mut scene = Scene::new(&gpu, Assets::without_client(), Arc::new(|| ()));
    // Red, green, blue and thin white quarters, one block wide and two blocks high.
    let quarter = |i: u32| match (i % 40 < 20, i / 40 < 40) {
        (true, true) => [250, 0, 0, 255],
        (false, true) => [0, 250, 0, 255],
        (true, false) => [0, 0, 250, 255],
        (false, false) => [250, 250, 250, 120],
    };
    let cloth = Picture { width: 40, height: 80, rgba: (0..40 * 80).flat_map(quarter).collect() };
    let (layer, part) = scene.add_decals(&gpu, &[&cloth])[0].expect("room");
    let corner = |(x, y): (f32, f32)| LooseVertex {
        position: [14.0 + x, 16.0 - y, 14.0],
        uv: [x * part.x, y * part.y / 2.0],
        light: [1.0, 0.0],
        layer,
    };
    let quad = [(0.0, 0.0), (1.0, 0.0), (1.0, 2.0), (1.0, 2.0), (0.0, 2.0), (0.0, 0.0)].map(corner);
    scene.set_fixture(&gpu, 1, Pos::ZERO, &quad, &[]);
    let view = view(DVec3::new(14.5, 15.0, 17.0), DVec3::new(14.5, 15.0, 14.0));
    let shown = scene.picture(&gpu, &view, &[]);
    keep("banner", &shown);
    assert!(shown.rgba.iter().skip(3).step_by(4).all(|a| *a == 255), "nothing shows through a picture");
    // More pictures than the first texture holds.
    let small = Picture::new(4, 4);
    assert!(scene.add_decals(&gpu, &[&small; 40]).iter().all(Option::is_some));
    assert_eq!(differing(&shown, &scene.picture(&gpu, &view, &[])), 0);
    let quarters = [(300, 170), (340, 170), (300, 230), (340, 230)].map(|(x, y)| at(&shown, x, y));
    let bright = quarters.map(|c| c.map(|v| v > 120));
    assert_eq!(bright, [[true, false, false], [false, true, false], [false, false, true], [true; 3]]);
}

/// Dialogs with a picture of their own come and go all day.
#[test]
fn a_cleared_scene_has_all_its_room_for_texts() {
    let Some(gpu) = Gpu::headless() else { return };
    let mut scene = Scene::new(&gpu, Assets::without_client(), Arc::new(|| ()));
    let small = Picture::new(4, 4);
    let first = scene.add_decals(&gpu, &[&small; 12]);
    scene.clear();
    assert_eq!(scene.add_decals(&gpu, &[&small; 12]), first);
}

/// Nothing stops the program when the card is gone or has no room.
#[test]
fn a_card_that_fails() {
    let Ok(gpu) = Gpu::new(&Gpu::instance(), None) else { return };
    let large = |size| {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    assert!(!gpu.lost() && !gpu.ran_out());
    large(u64::MAX / 2);
    gpu.device.destroy();
    large(64);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    assert!(gpu.lost());
}
