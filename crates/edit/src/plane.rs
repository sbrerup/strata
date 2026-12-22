//! The three work planes, and the height above which everything is hidden.

use strata_core::{DIRS, LIMIT, Pos};

/// One work plane across X, Y or Z. Every direction remembers its own depth, and
/// Clip Y shares the depth of the Y plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planes {
    /// 0 for YZ, 1 for XZ and 2 for XY.
    pub axis: usize,
    pub origin: Pos,
    /// Hide and protect everything above `origin.y`.
    pub cut: bool,
}
impl Default for Planes {
    fn default() -> Self {
        Self { axis: 1, origin: Pos::ZERO, cut: false }
    }
}
impl Planes {
    pub fn depth(&self) -> i32 {
        self.origin[self.axis]
    }
    pub fn set_depth(&mut self, value: i32) {
        self.origin[self.axis] = value.clamp(-LIMIT, LIMIT);
    }
    /// The highest layer that can be seen and edited.
    pub fn ceiling(&self) -> i32 {
        if self.cut { self.origin.y } else { LIMIT }
    }
    pub fn hides(&self, p: Pos) -> bool {
        self.cut && p.y > self.origin.y
    }
    pub fn normal(&self) -> Pos {
        DIRS[self.axis * 2]
    }
    /// "Y 0"
    pub fn label(&self) -> String {
        format!("{} {}", self.letter(), self.depth())
    }
    pub fn letter(&self) -> char {
        ['X', 'Y', 'Z'][self.axis]
    }
    /// Yaw and pitch of the view straight at a plane: Right, Top and Front.
    pub fn facing(axis: usize) -> (f64, f64) {
        use std::f64::consts::FRAC_PI_2;
        match axis {
            0 => (FRAC_PI_2, 0.0),
            1 => (0.0, FRAC_PI_2),
            _ => (0.0, 0.0),
        }
    }
}
