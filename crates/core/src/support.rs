//! What blocks and objects need around them to stay in place: supports, matching
//! halves and logs for leaves.

use crate::block::{base, properties, registry};
use crate::connect::{rigid_top, solid_support, supports_center, supports_face};
use crate::objects::{entity_cell, entity_footprint, entity_normal, entity_support, kind};
use crate::{DIRS, Id, Map, Pos, Set, Tag, reading_order};
use std::borrow::Cow;
use std::sync::OnceLock;

const UP: Pos = DIRS[2];
const DOWN: Pos = DIRS[3];

/// Reads a cell as it was or as it will be.
pub type Read<'a> = &'a dyn Fn(Pos) -> Id;

/// Why Java 26.3 would not know a state, or None when it does. Works on text, so
/// checking what somebody types registers nothing. Names include their namespace.
pub fn name_problem(name: &str) -> Option<String> {
    let Some(path) = base(name).strip_prefix("minecraft:") else {
        return Some("Custom block. Verify the target mod is installed".into());
    };
    let Some(options) = registry().get(path) else { return Some("Unknown block in Java 26.3".into()) };
    properties(name).iter().find_map(|(key, value)| match options.get(key) {
        None => Some(format!("Unknown property {key}")),
        Some(values) if !values.contains(value) => Some(format!("Invalid value for {key} = {value}")),
        _ => None,
    })
}
pub fn state_problem(id: Id) -> Option<&'static str> {
    static KNOWN: [OnceLock<Option<String>>; 65536] = [const { OnceLock::new() }; 65536];
    KNOWN[id.0 as usize].get_or_init(|| name_problem(id.name())).as_deref()
}

/// The way a `facing` value points. Anything unknown is north, as in Minecraft.
pub fn facing(dir: &str) -> Pos {
    match dir {
        "west" => DIRS[1],
        "east" => DIRS[0],
        "south" => DIRS[4],
        _ => DIRS[5],
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Support {
    /// Any block but a fluid.
    Block,
    Center,
    Face,
    Solid,
    Rigid,
    Wire,
    NotAir,
}
enum Need {
    Nothing,
    /// The other half of a door, bed, tall plant or chest.
    Pair {
        block: &'static str,
        /// The property that tells the halves apart.
        key: &'static str,
        expected: Vec<(&'static str, String)>,
    },
    Support(Support, &'static str),
}
/// What one state asks of the cells around it.
pub struct Rule {
    /// The state itself is wrong, so nothing else is known about it.
    pub problem: Option<&'static str>,
    /// Where the needed neighbor is, or zero.
    pub offset: Pos,
    need: Need,
    /// A lower door half, which also stands on something.
    pub floor: bool,
    /// Leaves that can decay.
    pub decay: bool,
    /// Where the raised end of a sloping rail rests, or zero.
    pub rise: Pos,
}
/// The rule of a state, or None for blocks that need nothing.
pub fn rule(id: Id) -> Option<&'static Rule> {
    static RULES: [OnceLock<Option<Box<Rule>>>; 65536] = [const { OnceLock::new() }; 65536];
    RULES[id.0 as usize].get_or_init(|| Rule::new(id).map(Box::new)).as_deref()
}
impl Rule {
    fn new(id: Id) -> Option<Self> {
        let plain =
            |offset, need| Self { problem: None, offset, need, floor: false, decay: false, rise: Pos::ZERO };
        if id.is_air() {
            return None;
        }
        let problem = state_problem(id);
        if problem.is_some() {
            return Some(Self { problem, ..plain(Pos::ZERO, Need::Nothing) });
        }
        let name = id.short();
        let front = facing(id.prop("facing"));
        let pair = |offset, key, other: &str, same: &[&'static str]| {
            let mut expected: Vec<_> = same.iter().map(|k| (*k, id.prop(k).to_owned())).collect();
            expected.push((key, other.to_owned()));
            expected.sort_unstable();
            plain(offset, Need::Pair { block: id.base(), key, expected })
        };
        let below = |kind, text| plain(DOWN, Need::Support(kind, text));
        let behind = |kind| plain(-front, Need::Support(kind, "Missing support behind block"));
        let half = id.prop("half");
        let side = Pos::new(-front.z, 0, front.x);
        Some(match name {
            _ if id.prop("type") == "left" => pair(side, "type", "right", &["facing"]),
            _ if id.prop("type") == "right" => pair(-side, "type", "left", &["facing"]),
            _ if id.props().contains_key("part") => match id.prop("part") {
                "foot" => pair(front, "part", "head", &["facing"]),
                _ => pair(-front, "part", "foot", &["facing"]),
            },
            // A pitcher plant grows its upper half late.
            _ if half == "upper"
                || (half == "lower" && (name != "pitcher_crop" || matches!(id.prop("age"), "3" | "4"))) =>
            {
                let door = name.ends_with("_door");
                let same: &[_] = if door { &["facing", "hinge", "open", "powered"] } else { &[] };
                let lower = half == "lower";
                let (offset, other) = if lower { (UP, "upper") } else { (DOWN, "lower") };
                Self { floor: door && lower, ..pair(offset, "half", other, same) }
            }
            _ if name.ends_with("_leaves") => {
                Self { decay: id.prop("persistent") == "false", ..plain(Pos::ZERO, Need::Nothing) }
            }
            _ if name.ends_with("lantern") && id.prop("hanging") == "true" => {
                plain(UP, Need::Support(Support::Center, "Missing support above hanging lantern"))
            }
            _ if name.ends_with("lantern") && id.props().contains_key("hanging") => {
                below(Support::Center, "Missing support below standing lantern")
            }
            "ladder" => behind(Support::Face),
            _ if name.ends_with("wall_torch") => behind(Support::Face),
            _ if name.ends_with("_wall_sign") || name.ends_with("_wall_banner") => behind(Support::Solid),
            _ if name.ends_with("_banner")
                || (name.ends_with("_sign") && !name.ends_with("_hanging_sign")) =>
            {
                below(Support::Solid, "Needs a solid block below")
            }
            _ if name == "rail" || name.ends_with("_rail") => {
                let rise = id.prop("shape").strip_prefix("ascending_").map_or(Pos::ZERO, facing);
                Self { rise, ..below(Support::Rigid, "Rail needs rigid support below") }
            }
            "redstone_wire" => below(Support::Wire, "Redstone wire needs a sturdy top face or hopper below"),
            _ if name.ends_with("_carpet") => below(Support::NotAir, "Carpet needs a non-air block below"),
            _ if name.ends_with("torch") => below(Support::Center, "Missing support below block"),
            "sand" | "red_sand" | "gravel" | "anvil" => below(Support::Block, "Missing support below block"),
            _ if name.ends_with("_concrete_powder") || name.ends_with("_anvil") => {
                below(Support::Block, "Missing support below block")
            }
            _ => return None,
        })
    }
    /// What is wrong with the block at `offset`.
    pub fn neighbor_issue(&self, other: Id) -> Option<Cow<'static, str>> {
        match &self.need {
            Need::Nothing => None,
            Need::Support(kind, text) => {
                let name = other.base();
                let fine = !other.is_air()
                    && match kind {
                        Support::Block => name != "minecraft:water" && name != "minecraft:lava",
                        Support::Center => supports_center(other, self.offset == UP),
                        Support::Face => supports_face(other, -self.offset),
                        Support::Solid => solid_support(other),
                        Support::Rigid => rigid_top(other),
                        Support::Wire => supports_face(other, UP) || name == "minecraft:hopper",
                        Support::NotAir => true,
                    };
                (!fine).then_some(Cow::Borrowed(*text))
            }
            Need::Pair { block, key, expected } => {
                if other.base() != *block {
                    let half = expected.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v);
                    return Some(format!("Missing matching {half} block").into());
                }
                let (key, value) = expected.iter().find(|(k, v)| other.prop(k) != v)?;
                Some(format!("Expected {key}={value} on matching block").into())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wood {
    Other,
    Leaf,
    Log,
}
pub fn wood(id: Id) -> Wood {
    static KINDS: [OnceLock<Wood>; 65536] = [const { OnceLock::new() }; 65536];
    *KINDS[id.0 as usize].get_or_init(|| {
        let name = id.short();
        // Minecraft's own list of logs, with stripped logs, wood, nether stems and hyphae.
        const LOGS: [&str; 5] = ["_log", "_wood", "_hyphae", "crimson_stem", "warped_stem"];
        match id.options() {
            None => Wood::Other,
            Some(_) if name.ends_with("_leaves") => Wood::Leaf,
            Some(_) if LOGS.iter().any(|end| name.ends_with(end)) => Wood::Log,
            Some(_) => Wood::Other,
        }
    })
}
/// The furthest that leaves can be from a log.
const REACH: u8 = 6;
/// Steps from each of these leaves to the nearest log through other leaves. Leaves that
/// are too far from one are left out. The saved `distance` of a state may be stale, and
/// only faces count.
pub fn log_distances(read: Read, leaves: impl IntoIterator<Item = Pos>) -> Map<u8> {
    let wanted: Set = leaves.into_iter().collect();
    let mut near = Vec::new();
    let mut known = wanted.clone();
    let mut edge: Vec<Pos> = wanted.iter().copied().collect();
    // Gather the leaves a path could use, then walk back from the ones beside a log.
    for step in 1..=REACH {
        let mut next = Vec::new();
        for p in edge {
            let mut log = false;
            for q in DIRS.map(|d| p + d) {
                match wood(read(q)) {
                    Wood::Log => log = true,
                    Wood::Leaf if step < REACH && known.insert(q) => next.push(q),
                    _ => {}
                }
            }
            if log {
                near.push(p);
            }
        }
        edge = next;
    }
    let mut distances: Map<u8> = near.iter().map(|p| (*p, 1)).collect();
    for step in 2..=REACH {
        let mut next = Vec::new();
        for q in near.iter().flat_map(|p| DIRS.map(|d| *p + d)) {
            if known.contains(&q) && !distances.contains_key(&q) {
                distances.insert(q, step);
                next.push(q);
            }
        }
        near = next;
    }
    distances.retain(|p, _| wanted.contains(p));
    distances
}

/// Something that would lose what holds it up.
#[derive(Clone, Debug, PartialEq)]
pub struct Broken {
    pub detail: Pos,
    /// The cell that causes it.
    pub edit: Pos,
    pub problem: String,
}
/// The first of these blocks that stands in `before` and would fall in `after`.
/// Something already broken never counts. Sorts and thins out the candidates.
pub fn first_broken(before: Read, after: Read, candidates: &mut Vec<Pos>) -> Option<Broken> {
    candidates.retain(|p| {
        let id = after(*p);
        rule(id).is_some() && before(*p) == id
    });
    candidates.sort_unstable_by_key(|p| reading_order(*p));
    candidates.dedup();
    let leaves = || candidates.iter().copied().filter(|p| rule(after(*p)).is_some_and(|r| r.decay));
    let (was, now) = (log_distances(before, leaves()), log_distances(after, leaves()));
    candidates.iter().find_map(|p| {
        let rule = rule(after(*p))?;
        let broken = |edit, problem: String| Some(Broken { detail: *p, edit, problem });
        if was.contains_key(p) && !now.contains_key(p) {
            let edit = lost_link(before, after, *p);
            return broken(edit, "The last log supporting these leaves would be lost.".into());
        }
        let other = *p + rule.offset;
        let (old, new) = (before(other), after(other));
        if rule.offset != Pos::ZERO
            && old != new
            && rule.neighbor_issue(old).is_none()
            && let Some(issue) = rule.neighbor_issue(new)
        {
            return broken(other, format!("{issue}."));
        }
        let floor = *p + DOWN;
        if rule.floor && supports_face(before(floor), UP) && !supports_face(after(floor), UP) {
            return broken(floor, "Door would lose its floor support.".into());
        }
        let end = *p + rule.rise;
        if rule.rise != Pos::ZERO && rigid_top(before(end)) && !rigid_top(after(end)) {
            return broken(end, "Ascending rail would lose support at the raised end.".into());
        }
        None
    })
}
/// Follow an old way from leaves to a log and return the first cell that changed. It
/// may be several cells away from the leaves.
fn lost_link(before: Read, after: Read, leaf: Pos) -> Pos {
    let mut p = leaf;
    for left in (0..REACH).rev() {
        let around = DIRS.map(|d| p + d);
        let leaves = around.iter().copied().filter(|q| wood(before(*q)) == Wood::Leaf);
        let distances = log_distances(before, leaves);
        let leads = |q: &Pos| match wood(before(*q)) {
            Wood::Log => true,
            _ => distances.get(q).is_some_and(|d| *d <= left),
        };
        let Some(next) = around.into_iter().find(leads) else { break };
        p = next;
        if wood(before(p)) != wood(after(p)) || wood(before(p)) == Wood::Log {
            break;
        }
    }
    p
}
/// Blocks that may depend on a cell whose state changed, in no particular order.
pub fn dependents(before: Read, after: Read, changed: &[Pos]) -> Vec<Pos> {
    let mut found = Set::default();
    let mut canopy = Vec::new();
    for c in changed {
        let (old, new) = (before(*c), after(*c));
        if old == new {
            continue;
        }
        found.extend(DIRS.map(|d| *c + d));
        found.insert(*c);
        if wood(old) != Wood::Other && wood(old) != wood(new) {
            canopy.push(*c);
        }
    }
    // Leaves that could reach a log through one of these cells.
    let mut seen: Set = canopy.iter().copied().collect();
    for _ in 0..REACH {
        let mut next = Vec::new();
        for q in canopy.iter().flat_map(|p| DIRS.map(|d| *p + d)) {
            if wood(before(q)) == Wood::Leaf && seen.insert(q) {
                next.push(q);
            }
        }
        found.extend(&next);
        canopy = next;
    }
    found.into_iter().collect()
}

/// Whether a block holds an armor stand, a frame or a painting.
pub fn supports_entity(object: &Tag, id: Id) -> bool {
    if kind(object) == "armor_stand" {
        return !id.is_air();
    }
    // Java accepts a repeater or comparator behind a frame or painting on a wall.
    let diode = matches!(id.base(), "minecraft:repeater" | "minecraft:comparator");
    solid_support(id) || (diode && entity_normal(object).y == 0)
}
/// The cells that hold an object up. A large painting has several.
pub fn backing(object: &Tag) -> Vec<Pos> {
    let (Some(p), Some(support)) = (entity_cell(object), entity_support(object)) else { return Vec::new() };
    if kind(object) == "armor_stand" {
        return vec![support];
    }
    entity_footprint(object).cells().map(|cell| support + (cell - p)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{World, block};

    #[test]
    fn states() {
        assert_eq!(name_problem("minecraft:oak_stairs[facing=north,half=top]"), None);
        assert_eq!(name_problem("create:shaft").unwrap(), "Custom block. Verify the target mod is installed");
        assert_eq!(name_problem("minecraft:oak_stair").unwrap(), "Unknown block in Java 26.3");
        assert_eq!(name_problem("minecraft:stone[lit=true]").unwrap(), "Unknown property lit");
        assert_eq!(name_problem("minecraft:oak_stairs[facing=up]").unwrap(), "Invalid value for facing = up");
        assert_eq!(state_problem(block("minecraft:stone")), None);
    }
    #[test]
    fn neighbors() {
        let issue = |name: &str, other: &str| {
            let rule = rule(block(name)).unwrap();
            rule.neighbor_issue(block(other)).map(Cow::into_owned)
        };
        let missing = |text: &str| Some(text.to_owned());
        assert_eq!(rule(block("stone")).map(|r| r.offset), None);
        assert_eq!(rule(block("oak_door[half=lower]")).unwrap().offset, UP);
        assert_eq!(issue("oak_door[half=lower]", "oak_door[half=upper]"), None);
        assert_eq!(issue("oak_door[half=lower]", "air"), missing("Missing matching upper block"));
        assert_eq!(
            issue("oak_door[half=lower]", "oak_door[half=upper,hinge=right]"),
            missing("Expected hinge=left on matching block")
        );
        assert_eq!(rule(block("red_bed[part=head,facing=east]")).unwrap().offset, DIRS[1]);
        assert_eq!(rule(block("chest[type=left,facing=north]")).unwrap().offset, DIRS[0]);
        assert!(rule(block("pitcher_crop[half=lower,age=2]")).is_none());
        assert_eq!(issue("lantern", "oak_fence"), None);
        assert_eq!(issue("sand", "water"), missing("Missing support below block"));
        assert_eq!(issue("white_carpet", "water"), None);
        assert_eq!(issue("redstone_wire", "hopper"), None);
        assert_eq!(issue("oak_wall_sign", "oak_fence"), None);
        assert_eq!(issue("ladder", "oak_fence"), missing("Missing support behind block"));
        assert_eq!(rule(block("rail[shape=ascending_east]")).unwrap().rise, DIRS[0]);
        assert!(rule(block("flower_pot")).is_none() && rule(block("oak_wall_hanging_sign")).is_none());
        let frame = |name: &str, facing: i8| {
            Tag::map([
                ("id", name.into()),
                ("Facing", facing.into()),
                ("block_pos", Tag::Ints(vec![0, 0, 0])),
            ])
        };
        assert!(supports_entity(&frame("minecraft:item_frame", 2), block("repeater")));
        assert!(!supports_entity(&frame("minecraft:item_frame", 1), block("repeater")));
        assert!(supports_entity(&frame("minecraft:armor_stand", 1), block("torch")));
    }
    #[test]
    fn leaves_and_logs() {
        let mut w = World::default();
        w.put(Pos::ZERO, block("oak_log")).unwrap();
        (1..=8).for_each(|x| w.put(Pos::new(x, 0, 0), block("oak_leaves")).unwrap());
        let found = log_distances(&|p| w.get(p), (1..=8).map(|x| Pos::new(x, 0, 0)));
        assert_eq!(
            (1..=8).map(|x| found.get(&Pos::new(x, 0, 0)).copied()).collect::<Vec<_>>(),
            [Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), None, None]
        );
        assert_eq!(wood(block("mushroom_stem")), Wood::Other);
        assert_eq!(wood(block("stripped_warped_stem")), Wood::Log);
    }
}
