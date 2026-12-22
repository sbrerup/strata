//! Draws the window without showing it: `look OUT.png [WIDTH HEIGHT SCALE] [PROJECT] [STEP…]`.
//! Sizes are in pixels. Steps are `key:Ctrl+F`, `click:NAME`, `right:NAME`, `run:COMMAND`,
//! `move:X,Y` in parts of the view, `at:X,Y,Z` onto a place in the build, `build` a right click
//! there, `wait` for a moment, `draw:X,Y,Z` a drag to another place, `text:WORDS`, `wheel:N`,
//! `only:NAME` a picture of that dialog or control alone, `fill:NAME=TEXT`, `camera` and `names`.

use std::time::Instant;
use strata::gui::Robot;
use strata_core::format::Picture;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: f32| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (width, height, scale) = (number(1, 2560.0), number(2, 1400.0), number(3, 1.25));
    let start = Instant::now();
    let assets = strata_assets::Assets::open();
    println!("assets {} in {:?}", assets.version(), start.elapsed());
    let start = Instant::now();
    let mut robot = Robot::new(assets, width / scale, height / scale, scale);
    if let Some(project) = args.get(4).filter(|p| std::path::Path::new(p).exists()) {
        robot.ed.open_path(project.into(), false);
        robot.wait();
    }
    println!("project in {:?}", start.elapsed());
    let mut only = None;
    for step in args.iter().skip(4) {
        let Some((what, how)) = step.split_once(':') else {
            match step.as_str() {
                "camera" => println!("{:?} {:?}", robot.ed.tools.camera, robot.ed.tools.planes),
                "names" => println!("{}", robot.names().join(" ")),
                "wait" => robot.steps(60),
                "build" => robot.click_at(robot.pointer, egui::PointerButton::Secondary),
                _ => {}
            }
            continue;
        };
        match what {
            "key" => robot.key(how),
            "click" => robot.click(how),
            "right" => robot.right_click(how),
            "run" => robot.run_command(how),
            "text" => robot.text(how),
            "fill" => {
                let (name, text) = how.split_once('=').expect("NAME=TEXT");
                robot.fill(name, text);
            }
            "only" => only = Some(robot.place(how) * scale),
            "wheel" => robot.wheel(how.parse().expect("a number")),
            "move" => {
                let (x, y) = how.split_once(',').expect("X,Y");
                let part = |t: &str| t.parse::<f32>().expect("a number");
                let view = robot.view();
                robot.move_to(view.min + view.size() * egui::vec2(part(x), part(y)));
            }
            "at" => robot.move_to(on_screen(&robot, how)),
            "draw" => {
                robot.drag(robot.pointer, on_screen(&robot, how), egui::PointerButton::Secondary);
            }
            _ => {}
        }
        robot.wait();
    }
    let start = Instant::now();
    let mut picture = robot.picture().expect("a graphics card");
    println!("picture in {:?}", start.elapsed());
    if let Some(part) = only {
        picture = cut(&picture, part);
    }
    std::fs::write(&args[0], picture.png().expect("a picture")).expect("a file");
}

/// Where a place in the build is seen.
fn on_screen(robot: &Robot, place: &str) -> egui::Pos2 {
    let p: Vec<f64> = place.split(',').map(|n| n.parse().expect("a number")).collect();
    let tools = &robot.ed.tools;
    let pixel = tools.camera.view(&tools.planes).project([p[0], p[1], p[2]].into()).expect("in view");
    let at = pixel / robot.ed.view_size().1;
    robot.view().min + egui::vec2(at.x as f32, at.y as f32)
}

fn cut(picture: &Picture, part: egui::Rect) -> Picture {
    let all = egui::vec2(picture.width as f32, picture.height as f32);
    let part = part.intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, all)).round();
    let (left, width) = (part.left() as usize * 4, part.width() as usize * 4);
    let rows = picture.rgba.chunks(picture.width as usize * 4);
    let rows = rows.skip(part.top() as usize).take(part.height() as usize);
    let rgba = rows.flat_map(|row| &row[left..left + width]).copied().collect();
    Picture { width: part.width() as u32, height: part.height() as u32, rgba }
}
