//! Block positions, sections of 16 cells and inclusive areas.

use glam::{DVec3, IVec3};
use rustc_hash::{FxHashMap, FxHashSet};

pub type Pos = IVec3;
pub type Map<T> = FxHashMap<Pos, T>;
pub type Set = FxHashSet<Pos>;

/// The furthest coordinate Minecraft allows.
pub const LIMIT: i32 = 30_000_000;

/// East, west, up, down, south, north. Face numbers everywhere use this order.
pub const DIRS: [Pos; 6] = [
    Pos::new(1, 0, 0),
    Pos::new(-1, 0, 0),
    Pos::new(0, 1, 0),
    Pos::new(0, -1, 0),
    Pos::new(0, 0, 1),
    Pos::new(0, 0, -1),
];

pub fn section(p: Pos) -> Pos {
    p >> 4
}
/// Index of a cell in its section, in X, Z, Y order as Minecraft stores it.
pub fn offset(p: Pos) -> usize {
    ((p.x & 15) | ((p.z & 15) << 4) | ((p.y & 15) << 8)) as usize
}
pub fn local(i: usize) -> Pos {
    let i = i as i32;
    Pos::new(i & 15, i >> 8, (i >> 4) & 15)
}
pub fn legal(p: Pos) -> bool {
    p.cmple(Pos::splat(LIMIT)).all() && p.cmpge(Pos::splat(-LIMIT)).all()
}
/// Sorts cells from the bottom up, then north to south and west to east. Every
/// list and every "first" cell uses this order.
pub fn reading_order(p: Pos) -> (i32, i32, i32) {
    (p.y, p.z, p.x)
}
/// "1, 2, 3" with the separator given.
pub fn coords(p: Pos, separator: &str) -> String {
    format!("{}{separator}{}{separator}{}", p.x, p.y, p.z)
}
/// "3 × 4 × 5"
pub fn dims(p: Pos) -> String {
    coords(p, " × ")
}

/// "13,344"
pub fn number(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::from(if n < 0 { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
/// "1 block", "13,344 blocks"
pub fn amount(n: i64, noun: &str) -> String {
    format!("{} {noun}{}", number(n), if n == 1 { "" } else { "s" })
}
/// "oak_stairs" → "Oak stairs"
pub fn spoken(name: &str) -> String {
    let name = name.replace('_', " ");
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}
/// "1 linked copy", "3 linked copies"
pub fn copies(n: i64, which: &str) -> String {
    format!("{} {which}{}", number(n), if n == 1 { "copy" } else { "copies" })
}

/// An inclusive box of cells. `Area::EMPTY` contains nothing and grows with `add`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Area {
    pub lo: Pos,
    pub hi: Pos,
}
impl Default for Area {
    fn default() -> Self {
        Self::EMPTY
    }
}
impl Area {
    /// Far beyond every cell, also those that a mirror or a paste puts outside of the world.
    pub const EMPTY: Self = Self { lo: Pos::splat(i32::MAX / 2), hi: Pos::splat(-i32::MAX / 2) };

    /// The box between two corners in any order.
    pub fn new(p: Pos, q: Pos) -> Self {
        Self { lo: p.min(q), hi: p.max(q) }
    }
    pub fn at(p: Pos) -> Self {
        Self { lo: p, hi: p }
    }
    pub fn sized(lo: Pos, size: Pos) -> Self {
        Self { lo, hi: lo + size - 1 }
    }
    /// The cells of one section.
    pub fn of_section(key: Pos) -> Self {
        Self { lo: key * 16, hi: key * 16 + 15 }
    }
    pub fn add(&mut self, p: Pos) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    pub fn include(&mut self, other: Self) {
        if other.valid() {
            self.add(other.lo);
            self.add(other.hi);
        }
    }
    pub fn valid(&self) -> bool {
        self.lo.cmple(self.hi).all()
    }
    pub fn legal(&self) -> bool {
        legal(self.lo) && legal(self.hi)
    }
    pub fn has(&self, p: Pos) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }
    pub fn contains(&self, other: Self) -> bool {
        self.has(other.lo) && self.has(other.hi)
    }
    pub fn intersects(&self, b: Self) -> bool {
        self.lo.cmple(b.hi).all() && self.hi.cmpge(b.lo).all()
    }
    /// May be invalid when the two do not meet.
    pub fn intersection(&self, b: Self) -> Self {
        Self { lo: self.lo.max(b.lo), hi: self.hi.min(b.hi) }
    }
    pub fn moved(&self, by: Pos) -> Self {
        Self { lo: self.lo + by, hi: self.hi + by }
    }
    pub fn grown(&self, by: i32) -> Self {
        Self { lo: self.lo - by, hi: self.hi + by }
    }
    pub fn size(&self) -> Pos {
        if self.valid() { self.hi - self.lo + 1 } else { Pos::ZERO }
    }
    pub fn volume(&self) -> f64 {
        let s = self.size().as_dvec3();
        s.x * s.y * s.z
    }
    pub fn center(&self) -> DVec3 {
        (self.lo.as_dvec3() + self.hi.as_dvec3() + 1.0) * 0.5
    }
    /// Every cell, X fastest, then Z, then Y.
    pub fn cells(self) -> impl Iterator<Item = Pos> {
        let b = if self.valid() { self } else { Self { lo: Pos::ONE, hi: Pos::ZERO } };
        let range = move |axis: usize| b.lo[axis]..=b.hi[axis];
        range(1).flat_map(move |y| range(2).flat_map(move |z| range(0).map(move |x| Pos::new(x, y, z))))
    }
    /// The sections that this box touches.
    pub fn sections(&self) -> Self {
        Self { lo: section(self.lo), hi: section(self.hi) }
    }
    /// Index of a cell inside this box in the order of `cells`.
    pub fn index(&self, p: Pos) -> usize {
        let (q, s) = (p - self.lo, self.size());
        ((q.y as i64 * s.z as i64 + q.z as i64) * s.x as i64 + q.x as i64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_and_cells() {
        let p = Pos::new(-1, 17, 33);
        assert_eq!(section(p), Pos::new(-1, 1, 2));
        assert_eq!(section(p) * 16 + local(offset(p)), p);
        let area = Area::new(Pos::new(2, 1, 0), Pos::new(0, 0, 1));
        assert_eq!(area.size(), Pos::new(3, 2, 2));
        let cells: Vec<_> = area.cells().collect();
        assert_eq!(cells.len(), 12);
        assert_eq!(cells[1], Pos::new(1, 0, 0));
        assert!(cells.iter().enumerate().all(|(i, p)| area.index(*p) == i));
        assert_eq!(Area::EMPTY.cells().count(), 0);
        assert_eq!(Area::EMPTY.volume(), 0.0);
        let mut far = Area::EMPTY;
        far.add(Pos::splat(3 * LIMIT));
        assert_eq!(far, Area::at(Pos::splat(3 * LIMIT)));
    }
}
