//! Times, for a release build: cargo test --release -p strata-edit --test speed -- --ignored --nocapture

use glam::{DVec2, DVec3};
use std::time::Instant;
use strata_core::pattern::{Shape, shape};
use strata_core::{Area, Pos, World, block};
use strata_edit::pick::no_boxes;
use strata_edit::{Button, Context, Event, Mods, Tool, ToolState, Verdict};

fn timed(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
    println!("{name:<44} median {:8.4} ms   p99 {:8.4} ms", at(0.5), at(0.99));
}
fn send(s: &mut ToolState, w: &mut World, event: Event) -> f64 {
    let start = Instant::now();
    s.event(
        &mut Context { world: w, boxes: &no_boxes, review: &mut |_| Verdict::Keep },
        Mods::default(),
        event,
    );
    s.refresh(w, &no_boxes);
    start.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "prints times"]
fn hover_and_strokes() {
    for (name, side) in [("9,248 blocks", 34), ("2,048,000 blocks", 506)] {
        let mut w = World::default();
        for p in shape(Area::sized(Pos::ZERO, Pos::new(side, 8, side)), Shape::Box, false, 1).unwrap() {
            w.put(p, block("stone")).unwrap();
        }
        let mut s = ToolState::default();
        s.camera.size = DVec2::new(1920.0, 1080.0);
        s.open(&mut w, &no_boxes);
        s.camera.target = DVec3::new(f64::from(side) / 2.0, 8.0, f64::from(side) / 2.0);
        s.camera.distance = 30.0;
        let at = |i: i32| Event::Move(DVec2::new(700.0 + f64::from(i % 500), 500.0 + f64::from(i % 37)));
        s.equip(block("oak_stairs"));
        timed(&format!("{name}: hover"), (0..2000).map(|i| send(&mut s, &mut w, at(i))).collect());
        timed(&format!("{name}: rest"), (0..2000).map(|_| send(&mut s, &mut w, at(1))).collect());
        s.equip(block("stone"));
        for tool in [Tool::Build, Tool::Erase, Tool::Paint] {
            s.choose_tool(&mut w, tool);
            s.settings.brush.radius = 24;
            let times = (0..60).map(|i| send(&mut s, &mut w, at(i * 9))).collect();
            timed(&format!("{name}: hover 49³ {}", tool.name()), times);
        }
        s.choose_tool(&mut w, Tool::Build);
        send(&mut s, &mut w, at(0));
        let DVec2 { x, y } = s.pointer().unwrap();
        let press = send(&mut s, &mut w, Event::Press(Button::Right, DVec2::new(x, y)));
        println!("{name}: first 49³ stamp {press:.2} ms");
        let steps =
            (0..100).map(|i| send(&mut s, &mut w, Event::Move(DVec2::new(x + f64::from(i) * 5.0, y))));
        timed(&format!("{name}: 49³ step"), steps.collect());
        let end = DVec2::new(x + 500.0, y);
        println!("{name}: release {:.2} ms", send(&mut s, &mut w, Event::Release(Button::Right, end)));
    }
}
