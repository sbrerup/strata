//! Whether a person can walk from one place to another. Positions are the cell
//! that holds the feet. They stand on supported floors and ladder rungs, climb
//! straight stairs and need two clear cells. Nobody jumps.

use rustc_hash::{FxHashMap, FxHashSet};
use std::cell::RefCell;
use std::collections::VecDeque;
use strata_core::amount;
use strata_core::connect::supports_face;
use strata_core::{Area, DIRS, Id, Map, Pos, Result, Set, coords, fail};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkOptions {
    /// Closed wooden doors can be opened. Iron doors stay closed.
    pub open_doors: bool,
    pub ladders: bool,
}
impl Default for WalkOptions {
    fn default() -> Self {
        Self { open_doors: true, ladders: true }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walk {
    /// Cells to stand on, and how many of them are under a roof.
    pub floors: usize,
    pub interior: usize,
    pub stairs: usize,
    /// Stairs without headroom.
    pub blocked: usize,
    /// Occupied columns, and how many repeat an earlier one exactly.
    pub columns: usize,
    pub repeated: usize,
    /// Steps that move sideways. None when there is no way through.
    pub length: Option<usize>,
    /// Ladder steps.
    pub vertical: usize,
    /// The way, or the way up to the obstacle.
    pub path: Vec<Pos>,
    /// Partial blocks next to the way that need a look in the game.
    pub uncertain: Vec<Pos>,
    pub obstacle: Option<Pos>,
    pub reason: String,
}
impl Walk {
    pub fn found(&self) -> bool {
        self.length.is_some()
    }
    /// The box to show, unless there is nothing to look at.
    pub fn frame(&self) -> Option<Area> {
        let mut frame = Area::EMPTY;
        self.path.iter().chain(&self.obstacle).for_each(|p| frame.add(*p));
        frame.valid().then_some(frame)
    }
    /// The result in words, without the light check.
    pub fn summary(&self) -> String {
        let mut text = match self.length {
            Some(n) => {
                let ladder = amount(self.vertical as i64, "ladder step");
                format!("Route found in {} and {ladder}.", amount(n as i64, "horizontal step"))
            }
            None => self.reason.clone(),
        };
        if let Some(p) = self.uncertain.first() {
            text += &format!(
                "\nInspect {}, first at {}.",
                amount(self.uncertain.len() as i64, "partial block"),
                coords(*p, ", ")
            );
        }
        text + &format!(
            "\n\n{} usable floor cells, including {} under cover.\n{} straight stairs, {} with blocked \
             headroom.\n{} of {} occupied columns repeat a previous column exactly.",
            self.floors, self.interior, self.stairs, self.blocked, self.repeated, self.columns
        )
    }
}

#[derive(Clone, Copy, Default)]
struct Block {
    clear: bool,
    floor: bool,
    stair: bool,
    ladder: bool,
    door: bool,
    partial: bool,
    facing: Pos,
}
impl Block {
    fn new(id: Id, options: WalkOptions) -> Self {
        let name = id.short();
        let ends = |list: &[&str]| list.iter().any(|e| name.ends_with(e));
        let (door, ladder) = (name.ends_with("_door"), name == "ladder");
        let stair =
            name.ends_with("_stairs") && id.prop("half") == "bottom" && id.prop("shape") == "straight";
        let open = id.prop("open") == "true" || (options.open_doors && name != "iron_door");
        Self {
            clear: id.is_air()
                || matches!(name, "light" | "cave_air" | "torch" | "wall_torch")
                || name.ends_with("rail")
                || (door && open)
                || (ladder && options.ladders),
            floor: stair || supports_face(id, Pos::Y),
            stair,
            ladder,
            door,
            partial: ends(&["_stairs", "_slab", "_trapdoor", "_carpet", "_pane", "_fence", "_wall", "rail"])
                || matches!(name, "snow" | "chain"),
            facing: match id.prop("facing") {
                "north" => DIRS[5],
                "south" => DIRS[4],
                "east" => DIRS[0],
                _ => DIRS[1],
            },
        }
    }
}
struct Ground<'a> {
    read: &'a dyn Fn(Pos) -> Id,
    options: WalkOptions,
    seen: RefCell<FxHashMap<Id, Block>>,
}
impl Ground<'_> {
    fn block(&self, id: Id) -> Block {
        *self.seen.borrow_mut().entry(id).or_insert_with(|| Block::new(id, self.options))
    }
    fn at(&self, p: Pos) -> Block {
        self.block((self.read)(p))
    }
    /// Whether part of a body fits here.
    fn clear(&self, p: Pos) -> bool {
        let id = (self.read)(p);
        let b = self.block(id);
        if !b.clear {
            return false;
        }
        if b.ladder {
            return supports_face((self.read)(p - b.facing), b.facing);
        }
        if b.door {
            let (step, half) =
                if id.prop("half") == "upper" { (-Pos::Y, "lower") } else { (Pos::Y, "upper") };
            let other = (self.read)(p + step);
            return other.base() == id.base() && self.block(other).clear && other.prop("half") == half;
        }
        true
    }
    /// The cell that keeps a person from standing here.
    fn issue(&self, p: Pos) -> Pos {
        if !self.clear(p) {
            p
        } else if !self.clear(p + Pos::Y) {
            p + Pos::Y
        } else {
            p - Pos::Y
        }
    }
}

/// The shortest way inside an area on foot. `read` gives what stands at a cell. Without
/// a way the result names the obstacle nearest to the end.
pub fn trace_route(
    read: impl Fn(Pos) -> Id,
    area: Area,
    start: Pos,
    finish: Pos,
    options: WalkOptions,
) -> Result<Walk> {
    trace(&read, area, start, finish, options)
}
fn trace(
    read: &dyn Fn(Pos) -> Id,
    area: Area,
    start: Pos,
    finish: Pos,
    options: WalkOptions,
) -> Result<Walk> {
    if !area.valid() || !area.legal() || area.volume() > 1_000_000.0 {
        fail!("Select a route area of up to one million blocks.");
    }
    let ground = Ground { read, options, seen: RefCell::default() };
    let mut walk = Walk::default();
    let nodes = standing(&ground, area, &mut walk);
    let allowed = Area { lo: area.lo, hi: area.hi + Pos::Y };
    if !allowed.has(start) || !allowed.has(finish) {
        walk.reason = "Choose feet positions inside the selected footprint and height range.".into();
        return Ok(walk);
    }
    if nodes.contains(&start) {
        search(&ground, &nodes, allowed, start, finish, &mut walk);
    } else {
        walk.obstacle = Some(ground.issue(start));
        walk.reason = "Start needs a supported floor or ladder and two clear cells.".into();
    }
    // When a closed door or ladder is the reason, follow the permitted way up to
    // it instead of pointing at a neighboring wall.
    if walk.length.is_none() && options != WalkOptions::default() {
        let open = trace(read, area, start, finish, WalkOptions::default())?;
        let closed = |p: &Pos| !ground.clear(*p) || !ground.clear(*p + Pos::Y);
        if let (Some(_), Some(i)) = (open.length, open.path.iter().position(closed)) {
            let obstacle = ground.issue(open.path[i]);
            walk.path = open.path[..i].to_vec();
            walk.obstacle = Some(obstacle);
            let door = ground.at(obstacle).door;
            walk.reason =
                format!("This route requires {}.", if door { "opening a door" } else { "climbing a ladder" });
        }
    }
    let mut near = Vec::new();
    if let Some(p) = walk.obstacle {
        let id = read(p);
        let name = id.base().rsplit(':').next().filter(|_| !id.is_air()).unwrap_or("missing support");
        walk.reason += &format!(" Inspect {} · {name}.", coords(p, ", "));
        near.push(p);
    }
    near.extend(walk.path.iter().flat_map(|p| [*p - Pos::Y, *p, *p + Pos::Y]));
    let mut seen = Set::default();
    walk.uncertain = near.into_iter().filter(|p| ground.at(*p).partial && seen.insert(*p)).collect();
    Ok(walk)
}
/// Every place to stand, with the numbers about floors and columns.
fn standing(ground: &Ground, area: Area, walk: &mut Walk) -> Set {
    let mut nodes = Set::default();
    let mut signatures = FxHashSet::default();
    for (x, z) in (area.lo.x..=area.hi.x).flat_map(|x| (area.lo.z..=area.hi.z).map(move |z| (x, z))) {
        let mut column = Vec::new();
        let mut covered = false;
        for y in (area.lo.y - 1..=area.hi.y).rev() {
            let p = Pos::new(x, y, z);
            let id = (ground.read)(p);
            if id.is_air() {
                continue;
            }
            let b = ground.block(id);
            if y >= area.lo.y {
                column.push((id, y));
                if b.ladder && ground.clear(p) && ground.clear(p + Pos::Y) {
                    nodes.insert(p);
                }
            }
            walk.stairs += usize::from(b.stair);
            if !b.floor {
                continue;
            }
            if ground.clear(p + Pos::Y) && ground.clear(p + 2 * Pos::Y) {
                nodes.insert(p + Pos::Y);
                walk.floors += 1;
                walk.interior += usize::from(covered);
            } else {
                walk.blocked += usize::from(b.stair);
            }
            covered = true;
        }
        if !column.is_empty() {
            walk.columns += 1;
            walk.repeated += usize::from(!signatures.insert(column));
        }
    }
    nodes
}
fn search(ground: &Ground, nodes: &Set, allowed: Area, start: Pos, finish: Pos, walk: &mut Walk) {
    let mut queue = VecDeque::from([start]);
    let mut previous = Map::from_iter([(start, start)]);
    let mut last = start;
    // Remember the blocked step closest to the destination while following every
    // detour, so a failed route still shows the approach.
    let mut closest = f64::INFINITY;
    while let Some(p) = queue.pop_front() {
        if p == finish {
            last = p;
            walk.obstacle = None;
            walk.length = Some(0);
            break;
        }
        let mut step = |to: Pos, problem: Option<Pos>| {
            if let Some(problem) = problem {
                let distance = (to - finish).as_dvec3().length_squared();
                if allowed.has(to) && distance < closest {
                    closest = distance;
                    last = p;
                    walk.obstacle = Some(problem);
                }
            } else {
                previous.entry(to).or_insert_with(|| {
                    queue.push_back(to);
                    p
                });
            }
        };
        let missing = |q: Pos| (!nodes.contains(&q)).then(|| ground.issue(q));
        for d in DIRS {
            let q = p + d;
            if d.y != 0 {
                if ground.at(if d.y > 0 { p } else { q }).ladder {
                    step(q, missing(q));
                }
                continue;
            }
            step(q, missing(q));
            for dy in [-1, 1] {
                let next = q + dy * Pos::Y;
                let (lower, higher) = if dy < 0 { (next, p) } else { (p, next) };
                let stair = ground.at(higher - Pos::Y);
                if stair.stair && stair.facing == dy * d {
                    let head = lower + 2 * Pos::Y;
                    step(next, if ground.clear(head) { missing(next) } else { Some(head) });
                }
            }
        }
    }
    if walk.length.is_none() {
        walk.reason = "No continuous walking route found inside this area.".into();
    }
    walk.path.push(last);
    while last != start {
        let from = previous[&last];
        if from.x == last.x && from.z == last.z {
            walk.vertical += 1;
        } else if let Some(n) = &mut walk.length {
            *n += 1;
        }
        last = from;
        walk.path.push(last);
    }
    walk.path.reverse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::{World, block};

    fn p(x: i32, y: i32, z: i32) -> Pos {
        Pos::new(x, y, z)
    }
    fn fill(w: &mut World, a: Pos, b: Pos, name: &str) {
        Area::new(a, b).cells().for_each(|p| w.put(p, block(name)).unwrap());
    }
    fn walk(w: &World, area: Area, start: Pos, finish: Pos, options: WalkOptions) -> Walk {
        trace_route(|p| w.get(p), area, start, finish, options).unwrap()
    }

    #[test]
    fn floors_and_stairs() {
        let mut w = World::default();
        fill(&mut w, Pos::ZERO, p(6, 0, 4), "diamond_block");
        let floor = Area::new(Pos::ZERO, p(6, 0, 4));
        let open = walk(&w, floor, p(0, 1, 0), p(6, 1, 4), WalkOptions::default());
        assert_eq!((open.length, open.floors, open.repeated, open.columns), (Some(10), 35, 34, 35));
        assert!(open.summary().starts_with("Route found in 10 horizontal steps and 0 ladder steps."));

        fill(&mut w, p(3, 1, 0), p(3, 1, 4), "stone");
        let area = Area::new(Pos::ZERO, p(6, 3, 4));
        let wall = walk(&w, area, p(0, 1, 0), p(6, 1, 4), WalkOptions::default());
        assert!(!wall.found() && wall.obstacle.is_some_and(|q| q.x == 3));
        assert!(wall.reason.ends_with("· stone."), "{}", wall.reason);

        w.put(p(3, 1, 2), block("oak_stairs[facing=east]")).unwrap();
        fill(&mut w, p(4, 1, 2), p(6, 1, 2), "stone");
        let up = walk(&w, area, p(0, 1, 0), p(6, 2, 2), WalkOptions::default());
        assert!(up.found() && up.uncertain == [p(3, 1, 2)]);
        w.put(p(3, 3, 2), block("stone")).unwrap();
        let low = walk(&w, area, p(0, 1, 0), p(6, 2, 2), WalkOptions::default());
        assert!(!low.found() && low.blocked == 1);

        let outside = walk(&w, area, p(0, 9, 0), p(6, 2, 2), WalkOptions::default());
        assert!(outside.path.is_empty() && outside.reason.starts_with("Choose feet positions"));
        let buried = walk(&w, area, p(3, 0, 0), p(6, 2, 2), WalkOptions::default());
        assert_eq!(buried.obstacle, Some(p(3, 0, 0)));
        for area in [Area::new(Pos::ZERO, Pos::splat(100)), Area::at(Pos::splat(i32::MAX))] {
            let error = trace_route(|_| Id::AIR, area, Pos::ZERO, Pos::ZERO, WalkOptions::default());
            assert_eq!(error.unwrap_err().0, "Select a route area of up to one million blocks.");
        }
    }
    #[test]
    fn doors_and_ladders() {
        let mut w = World::default();
        fill(&mut w, Pos::ZERO, p(6, 0, 0), "stone");
        w.put(p(2, 1, 0), block("oak_door[facing=east,half=lower]")).unwrap();
        w.put(p(2, 2, 0), block("oak_door[facing=east,half=upper]")).unwrap();
        fill(&mut w, p(5, 1, 0), p(5, 4, 0), "stone");
        fill(&mut w, p(4, 1, 0), p(4, 4, 0), "ladder[facing=west]");
        let area = Area::new(Pos::ZERO, p(6, 6, 0));
        let (start, top) = (p(0, 1, 0), p(5, 5, 0));
        let all = walk(&w, area, start, top, WalkOptions::default());
        // The top rung needs the cell above it. From there a step leads onto the wall.
        assert!(!all.found(), "a ladder ends one below the floor it leads to");
        w.put(p(4, 5, 0), block("ladder[facing=west]")).unwrap();
        w.put(p(5, 5, 0), block("stone")).unwrap();
        let all = walk(&w, area, start, p(4, 5, 0), WalkOptions::default());
        assert_eq!((all.length, all.vertical), (Some(4), 4));
        let shut = walk(&w, area, start, p(4, 5, 0), WalkOptions { open_doors: false, ladders: true });
        assert_eq!((shut.length, shut.obstacle, shut.path.len()), (None, Some(p(2, 1, 0)), 2));
        assert_eq!(shut.reason, "This route requires opening a door. Inspect 2, 1, 0 · oak_door.");
        let flat = walk(&w, area, start, p(4, 5, 0), WalkOptions { open_doors: true, ladders: false });
        assert!(flat.reason.starts_with("This route requires climbing a ladder."));
        w.put(p(2, 2, 0), Id::AIR).unwrap();
        assert!(!walk(&w, area, start, p(4, 5, 0), WalkOptions::default()).found(), "half a door");
    }
}
