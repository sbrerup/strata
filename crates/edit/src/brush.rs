//! Cubes and balls of odd size around a cell.

use strata_core::Pos;

pub const MAX_RADIUS: i32 = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Brush {
    /// Cells on each side of the middle one, up to 24.
    pub radius: i32,
    pub round: bool,
}
impl Brush {
    /// Half the run of cells along X at an offset from the center, or None outside. A
    /// ball reaches the cells whose centers lie within its radius and a half.
    pub fn half_span(&self, dy: i32, dz: i32) -> Option<i32> {
        let r = self.radius;
        if dy.abs() > r || dz.abs() > r {
            return None;
        }
        if !self.round {
            return Some(r);
        }
        let left = r * (r + 1) - dy * dy - dz * dz;
        (left >= 0).then(|| left.isqrt())
    }
    pub fn has(&self, offset: Pos) -> bool {
        self.half_span(offset.y, offset.z).is_some_and(|x| offset.x.abs() <= x)
    }
    fn rows(self) -> impl Iterator<Item = (i32, i32, i32)> {
        let r = self.radius;
        (-r..=r)
            .flat_map(move |y| (-r..=r).map(move |z| (y, z)))
            .filter_map(move |(y, z)| self.half_span(y, z).map(|x| (y, z, x)))
    }
    /// Every cell around `center`, row by row from the bottom.
    pub fn cells(self, center: Pos) -> impl Iterator<Item = Pos> {
        self.rows().flat_map(move |(y, z, x)| (-x..=x).map(move |x| center + Pos::new(x, y, z)))
    }
    /// The same cells as runs along X, each with its first cell and length.
    pub(crate) fn runs(self, center: Pos) -> impl Iterator<Item = (Pos, i32)> {
        self.rows().map(move |(y, z, x)| (center + Pos::new(-x, y, z), 2 * x + 1))
    }
    /// Only the cells that a brush at `previous` did not cover. One step of a large
    /// brush touches a slice instead of the whole block.
    pub fn new_cells(self, center: Pos, previous: Pos) -> impl Iterator<Item = Pos> {
        self.rows().flat_map(move |(y, z, x)| {
            let row = center + Pos::new(0, y, z);
            let from = row - previous;
            // Before and after the old run, which splits the new one at most once.
            let (lo, hi) = (row.x - x, row.x + x);
            let (skip_lo, skip_hi) = match self.half_span(from.y, from.z) {
                Some(old) => (previous.x - old, previous.x + old),
                None => (hi + 1, hi),
            };
            (lo..=hi.min(skip_lo - 1))
                .chain(lo.max(skip_hi + 1).max(skip_lo)..=hi)
                .map(move |x| row.with_x(x))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use strata_core::Area;
    use strata_core::pattern::{Shape, shape};

    #[test]
    fn same_cells_as_the_shapes() {
        for radius in [0, 1, 2, 5, 8] {
            for (round, kind) in [(false, Shape::Box), (true, Shape::Sphere)] {
                let c = Pos::new(-3, 7, 11);
                let cells: Vec<_> = Brush { radius, round }.cells(c).collect();
                let area = Area::at(c).grown(radius);
                assert_eq!(cells, shape(area, kind, false, 1).unwrap().collect::<Vec<_>>());
            }
        }
    }
    #[test]
    fn slices_complete_the_union() {
        for round in [false, true] {
            let brush = Brush { radius: 4, round };
            for step in [[1, 0, 0], [0, -1, 0], [1, 1, -1], [5, 0, 2], [0, 0, 0], [-20, 3, 1], [9, 0, 0]] {
                let to = Pos::from(step);
                let old: HashSet<_> = brush.cells(Pos::ZERO).collect();
                let fresh: Vec<_> = brush.new_cells(to, Pos::ZERO).collect();
                let expected: Vec<_> = brush.cells(to).filter(|p| !old.contains(p)).collect();
                assert_eq!(fresh, expected, "{step:?}");
            }
        }
        assert_eq!(Brush { radius: 24, round: false }.new_cells(Pos::X, Pos::ZERO).count(), 49 * 49);
    }
}
