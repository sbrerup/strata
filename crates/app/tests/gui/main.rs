//! Strata used as a person uses it, without a screen. One file for each area.

mod anything;
mod assist;
mod blocks;
mod building;
mod delivery;
mod details;
mod feel;
mod files;
mod guides;
mod help;
mod parts;
mod planning;
mod play;
mod shapes;
mod trouble;
mod window;

use egui::{Pos2, Vec2};
use std::sync::Arc;
use strata::gui::Robot;
use strata_assets::Assets;
use strata_core::{Pos, World, block};

pub fn assets() -> Arc<Assets> {
    static ONE: std::sync::OnceLock<Arc<Assets>> = std::sync::OnceLock::new();
    ONE.get_or_init(Assets::open).clone()
}
pub fn robot() -> Robot {
    Robot::new(assets(), 1366.0, 768.0, 1.25)
}
/// A stone floor of 17 × 17 blocks, seen as a whole.
pub fn floor() -> Robot {
    let mut robot = robot();
    let mut w = World { title: "Floor".into(), ..World::default() };
    w.begin("Floor");
    for x in -8..=8 {
        for z in -8..=8 {
            w.put(Pos::new(x, 0, z), block("minecraft:stone")).expect("a block");
        }
    }
    assert!(w.commit());
    robot.ed.load(w, None).expect("a project");
    robot.steps(3);
    robot
}
pub fn part(robot: &Robot, x: f32, y: f32) -> Pos2 {
    let view = robot.view();
    view.min + view.size() * Vec2::new(x, y)
}
/// Draws the window. With `STRATA_PICTURES=<folder>` the picture is kept there to look at.
/// None on a computer without a graphics card.
pub fn picture(robot: &mut Robot, name: &str) -> Option<strata_core::format::Picture> {
    let picture = robot.picture()?;
    if let Some(folder) = std::env::var_os("STRATA_PICTURES") {
        let file = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(file, picture.png().expect("a picture")).expect("a file");
    }
    Some(picture)
}
