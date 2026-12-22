//! Mirror planes: everything drawn on one side also appears on the other.

use strata_core::block::{Transform, transform_state};
use strata_core::{Area, Id, Pos};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mirror {
    pub x: bool,
    pub z: bool,
    /// Twice the coordinates of the planes. Odd values lie between two blocks.
    pub twice: Pos,
}
impl Mirror {
    pub fn is_on(&self) -> bool {
        self.x || self.z
    }
    /// How many copies a cell away from the planes gets, with the original.
    pub fn copies(&self) -> usize {
        (1 + usize::from(self.x)) * (1 + usize::from(self.z))
    }
    /// A block as drawn, across Z, across X, and across both.
    pub fn states(&self, id: Id) -> [Id; 4] {
        let across = |on: bool, id, t| if on { transform_state(id, t) } else { id };
        let x = across(self.x, id, Transform::MirrorX);
        [id, across(self.z, id, Transform::MirrorZ), x, across(self.z, x, Transform::MirrorZ)]
    }
    /// The cell and its images, each with the index of its state. A cell on a plane is
    /// its own image and comes once.
    pub fn images(&self, p: Pos) -> impl Iterator<Item = (Pos, usize)> + use<> {
        let across_x = self.x && 2 * p.x != self.twice.x;
        let across_z = self.z && 2 * p.z != self.twice.z;
        let q = self.twice - p;
        [
            Some((p, 0)),
            across_z.then_some((p.with_z(q.z), 1)),
            across_x.then_some((p.with_x(q.x), 2)),
            (across_x && across_z).then_some((Pos::new(q.x, p.y, q.z), 3)),
        ]
        .into_iter()
        .flatten()
    }
    /// The different boxes that a box appears as, for outlines.
    pub fn areas(&self, area: Area) -> Vec<Area> {
        let mut areas = vec![area];
        for i in 1..4 {
            if (i & 1 != 0 && !self.x) || (i & 2 != 0 && !self.z) {
                continue;
            }
            let image = |p| self.image(p, i);
            let copy = Area::new(image(area.lo), image(area.hi));
            if !areas.contains(&copy) {
                areas.push(copy);
            }
        }
        areas
    }
    /// Whether images of a box meet without agreeing about the state of the block there.
    pub(crate) fn tangles(&self, id: Id, area: Area) -> bool {
        let areas = self.areas(area);
        let meets = |i: usize| areas[..i].iter().any(|a| a.intersects(areas[i]));
        self.states(id).iter().any(|state| *state != id)
            && (areas.len() < self.copies() || (1..areas.len()).any(meets))
    }
    /// One image of a cell: 1 across X, 2 across Z, 3 across both.
    pub(crate) fn image(&self, mut p: Pos, index: usize) -> Pos {
        if index & 1 != 0 {
            p.x = self.twice.x - p.x;
        }
        if index & 2 != 0 {
            p.z = self.twice.z - p.z;
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::block;

    #[test]
    fn images_and_states() {
        let m = Mirror { x: true, z: true, twice: Pos::new(1, 0, -1) };
        let cells: Vec<_> = m.images(Pos::ZERO).map(|(p, _)| p).collect();
        assert_eq!(cells, [[0, 0, 0], [0, 0, -1], [1, 0, 0], [1, 0, -1]].map(Pos::from));
        let states = m.states(block("oak_stairs[facing=east]"));
        assert_eq!(states.map(|id| id.prop("facing")), ["east", "east", "west", "west"]);
        let m = Mirror { twice: Pos::ZERO, ..m };
        assert_eq!(m.images(Pos::ZERO).count(), 1, "a cell on both planes comes once");
        assert_eq!(m.images(Pos::new(0, 0, 3)).count(), 2);
        assert_eq!(m.images(Pos::new(1, 0, 3)).count(), 4);
        assert_eq!(m.copies(), 4);
        let area = Area::new(Pos::new(-1, 0, 2), Pos::new(1, 0, 2));
        assert_eq!(m.areas(area), [area, area.moved(Pos::new(0, 0, -4))], "symmetric across X");
    }
}
