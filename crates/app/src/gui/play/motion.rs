//! Moving through the build, the same at every rate of frames.
//!
//! The body moves in whole steps of a fixed length, and stops exactly where a key goes down
//! or up. What a frame shows is a copy moved on by the rest of the time, so the picture is
//! never behind and never uneven.

use glam::{DVec2, DVec3};
use std::f64::consts::TAU;
use strata_core::connect::Site;
use strata_edit::camera::{Fly, Held, PLAY_RATE, STEEPEST};
use strata_edit::player::{Input, Player};

/// Nanoseconds.
const STEP: u64 = 5_000_000;
/// Radians per second with the arrow keys.
const TURN: f64 = 1.8;
/// How fast the eye follows the body up a stair or into a crouch.
const FOLLOW: f64 = 24.0;

pub fn nanoseconds(seconds: f64) -> u64 {
    (seconds.max(0.0) * 1e9).round() as u64
}
pub fn seconds(nanoseconds: u64) -> f64 {
    nanoseconds as f64 * 1e-9
}

/// What is held down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keys {
    pub held: Held,
    pub sneak: bool,
    pub sprint: bool,
    /// Space went down. A tap can end before the body moved at all.
    pub jump: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walker {
    pub player: Player,
    pub yaw: f64,
    /// Positive looks down.
    pub pitch: f64,
    /// How far the eye still has to go to its height, in blocks.
    lag: f64,
    /// Place in the rhythm of walking, and how strongly it shows.
    pub stride: f64,
    pub sway: f64,
}
impl Walker {
    pub fn new(player: Player, yaw: f64, pitch: f64) -> Self {
        Self { player, yaw, pitch, ..Self::default() }
    }
    pub fn eye(&self) -> DVec3 {
        self.player.eye() + DVec3::Y * self.lag
    }
    pub fn forward(&self) -> DVec3 {
        let (sin, cos) = self.yaw.sin_cos();
        let (down, level) = self.pitch.sin_cos();
        DVec3::new(-sin * level, -down, -cos * level)
    }
    fn turn(&mut self, yaw: f64, pitch: f64) {
        self.yaw += yaw;
        self.pitch = (self.pitch + pitch).clamp(-STEEPEST, STEEPEST);
    }
    fn step(&mut self, seconds: f64, keys: &Keys, at: Site) {
        let down = |key| f64::from(u8::from(keys.held.has(key)));
        let turn = TURN * seconds;
        self.turn((down(Fly::Left) - down(Fly::Right)) * turn, (down(Fly::Down) - down(Fly::Up)) * turn);
        let ahead = (down(Fly::W) - down(Fly::S)) as f32;
        let right = (down(Fly::D) - down(Fly::A)) as f32;
        let input = Input {
            wish: Input::toward((self.yaw % TAU) as f32, ahead, right),
            jump: keys.jump || keys.held.has(Fly::Space),
            sneak: keys.sneak,
            sprint: keys.sprint,
        };
        let before = self.player;
        self.player.step(seconds, input, at);
        let after = &self.player;
        let moved = after.feet - before.feet;

        // On stairs the body rises at once, and crouching takes no time either.
        let height = |p: &Player| p.eye().y - p.feet.y;
        let climbed = if before.grounded && after.grounded { moved.y.max(0.0) } else { 0.0 };
        self.lag *= (-FOLLOW * seconds).exp();
        self.lag -= climbed + height(after) - height(&before);
        if self.lag.abs() < 0.001 {
            self.lag = 0.0;
        }

        let travel = moved.with_y(0.0).length();
        let walks = after.grounded && !after.flying && travel > 0.006 * seconds;
        if walks {
            self.stride = (self.stride + 4.1 * travel) % TAU;
        }
        let goal = f64::from(u8::from(walks));
        self.sway = goal + (self.sway - goal) * (-18.0 * seconds).exp();
        if !walks && self.sway < 0.01 {
            self.sway = 0.0;
        }
    }
}

#[derive(Debug, Default)]
pub struct Motion {
    /// The body at the moment `at`.
    body: Walker,
    at: u64,
    pub keys: Keys,
    /// As seen at the moment `now`.
    pub shown: Walker,
    /// Nanoseconds of play.
    pub now: u64,
    /// Nothing changed during the last frame.
    pub rests: bool,
}
impl Motion {
    pub fn place(&mut self, body: Walker) {
        (self.body, self.shown, self.at) = (body, body, self.now);
        (self.keys.jump, self.rests) = (false, false);
    }
    /// Bring the body to a moment where something changes.
    pub fn reach(&mut self, to: u64, at: Site) {
        while self.at < to {
            let next = ((self.at / STEP + 1) * STEP).min(to);
            self.body.step(seconds(next - self.at), &self.keys, at);
            self.keys.jump = false;
            self.at = next;
        }
        self.shown = self.body;
        self.now = self.now.max(to);
    }
    /// The end of a frame. The body stays on its even steps.
    pub fn show(&mut self, to: u64, before: &Walker, at: Site) {
        self.reach((to / STEP * STEP).max(self.at), at);
        if to > self.at {
            self.shown.step(seconds(to - self.at), &self.keys, at);
        }
        self.now = to;
        self.rests = self.shown == *before;
    }
    /// Raw movement of the mouse, in its own counts.
    pub fn look(&mut self, counts: DVec2, sensitivity: i32, at: Site) {
        self.reach(self.now, at);
        let rate = PLAY_RATE * f64::from(sensitivity) / 100.0;
        self.body.turn(-counts.x * rate, counts.y * rate);
        self.shown = self.body;
    }
    /// Change the body itself, such as from walking to flight.
    pub fn change<T>(&mut self, change: impl FnOnce(&mut Player) -> T) -> T {
        let result = change(&mut self.body.player);
        self.shown = self.body;
        result
    }
    /// Stand still and let go of every key.
    pub fn stop(&mut self) {
        // Exactly where the last frame showed it, which may be a little after the last step.
        let mut body = self.shown;
        (body.stride, body.sway, body.player.velocity) = (0.0, 0.0, DVec3::ZERO);
        self.place(body);
        self.keys = Keys::default();
    }
    pub fn moving(&self) -> bool {
        !self.rests || !self.keys.held.is_empty() || self.keys.jump
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{Id, Pos, block};

    /// A key goes down or up at a moment in milliseconds.
    type Script<'a> = &'a [(u64, Fly, bool)];

    /// Toward the north: two steps of half a block, then a wall one block high.
    fn ground(p: Pos) -> Id {
        match (p.y, p.z) {
            (..0, _) => block("stone"),
            (0, -5..=-2) => block("stone_slab"),
            (0, ..-5) | (1, ..-6) => block("stone"),
            _ => Id::AIR,
        }
    }
    fn start() -> Motion {
        let mut m = Motion::default();
        let player = Player { feet: DVec3::new(0.5, 0.0, 0.5), flying: false, ..Player::default() };
        m.place(Walker { player, ..Walker::default() });
        m
    }
    /// Play a script at so many frames a second. Gives every shown moment.
    fn replay(rate: f64, script: Script, length: f64) -> Vec<(f64, Walker)> {
        let (mut m, mut seen, mut next) = (start(), Vec::new(), script.iter().peekable());
        for frame in 1.. {
            let end = nanoseconds(f64::from(frame) / rate);
            let before = m.shown;
            while let Some((at, key, down)) = next.next_if(|e| e.0 * 1_000_000 <= end) {
                m.reach(at * 1_000_000, &ground);
                if *down {
                    m.keys.held.insert(*key)
                } else {
                    m.keys.held.remove(*key)
                }
                m.keys.jump |= *down && *key == Fly::Space;
            }
            m.show(end, &before, &ground);
            seen.push((seconds(end), m.shown));
            if seconds(end) >= length {
                break;
            }
        }
        m.reach(nanoseconds(length + 0.1), &ground);
        seen.push((length + 0.1, m.shown));
        seen
    }

    #[test]
    fn every_rate_of_frames_walks_and_jumps_alike() {
        let script: Script = &[
            (3, Fly::W, true),
            (411, Fly::D, true),
            (702, Fly::D, false),
            (1201, Fly::Space, true),
            (1203, Fly::Space, false),
            (1650, Fly::Left, true),
            (1903, Fly::Left, false),
            (2407, Fly::W, false),
        ];
        let runs = [60.0, 144.0, 155.0, 240.0].map(|rate| replay(rate, script, 3.0));
        let highest = |run: &[(f64, Walker)]| run.iter().map(|(_, w)| w.player.feet.y).fold(0.0, f64::max);
        for run in &runs {
            // Not one bit differs, because the keys went down at the same moments.
            assert_eq!(run.last(), runs[0].last());
            assert!((highest(run) - highest(&runs[0])).abs() < 0.02);
        }
        let end = runs[0].last().unwrap().1;
        assert!((end.player.feet.z + 5.7).abs() < 1e-3 && end.player.feet.y == 1.0, "{end:?}");
        assert!((end.yaw - 0.253 * TURN).abs() < 1e-9);
    }
    #[test]
    fn the_eye_never_jumps() {
        for rate in [60.0, 240.0] {
            let run =
                replay(rate, &[(0, Fly::W, true), (900, Fly::Space, true), (1500, Fly::Space, false)], 3.0);
            for pair in run[..run.len() - 1].windows(2) {
                let (time, way) = (pair[1].0 - pair[0].0, pair[1].1.eye() - pair[0].1.eye());
                // The fastest is the push of a jump, then the eye catching up on a step.
                assert!(way.length() < 13.0 * time + 1e-6, "{way} at {}", pair[1].0);
                assert!(way.with_y(0.0).length() < 4.31 * time);
            }
        }
    }
    #[test]
    fn counts_of_the_mouse_add_up_exactly() {
        let mut m = start();
        for _ in 0..100_000 {
            m.look(DVec2::new(1.0, 0.0), 50, &ground);
        }
        assert!((m.shown.yaw + 100_000.0 * 0.0014).abs() < 1e-4);
        m.look(DVec2::new(0.0, 1e9), 50, &ground);
        assert_eq!(m.shown.pitch, STEEPEST);
        assert!(m.shown.forward().y < -0.999_999);
    }
    #[test]
    fn standing_still_needs_no_frames() {
        let mut m = start();
        for i in 1..40 {
            let before = m.shown;
            m.show(i * 7_000_000, &before, &ground);
        }
        assert!(!m.moving());
        m.keys.held.insert(Fly::W);
        assert!(m.moving());
    }
}
