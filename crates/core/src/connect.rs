//! How fences, panes, walls, doors and beds react to their neighbors, and which
//! faces hold things up. Works without a Minecraft installation.

use crate::block::{Options, Props, registry, state};
use crate::chunk::cells_of;
use crate::spread::{sort_cells, spread};
use crate::{DIRS, Id, Map, Pos, Result, Set, World, local, offset, section, try_block};
use rustc_hash::FxHashMap;
use serde_json::Value;
use std::sync::{LazyLock, OnceLock, RwLock};

const FACES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const SIDES: [usize; 4] = [0, 1, 4, 5];

/// Bits 0–5: a sturdy face, in the order of `DIRS`. 64 and 128: the top and
/// bottom center. 256: solid. 512: a rigid top.
fn support_mask(id: Id, path: &str, options: &Options) -> i32 {
    static DATA: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../data/support.json")).expect("bundled support data")
    });
    let whole = |v: &Value| v.as_i64().unwrap_or(0) as i32;
    let mask = whole(&DATA["faces"][path]);
    if mask >= 0 {
        return mask;
    }
    // Negative entries point at a table with one mask for each combination of properties.
    let mut index = 0;
    for (key, choices) in options {
        let Some(i) = choices.iter().position(|c| c == id.prop(key)) else { return 0 };
        index = index * choices.len() + i;
    }
    whole(&DATA["variants"][(-1 - mask) as usize][index])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Other,
    Fence,
    NetherFence,
    Pane,
    Wall,
    Gate,
    Door,
    Bed,
}
struct Rule {
    kind: Kind,
    mask: i32,
    facing: usize,
    wall_post: bool,
}
impl Rule {
    fn connects(&self) -> bool {
        matches!(self.kind, Kind::Fence | Kind::NetherFence | Kind::Pane | Kind::Wall)
    }
    fn new(id: Id) -> Self {
        let none = Self { kind: Kind::Other, mask: 0, facing: 5, wall_post: false };
        if id.is_air() {
            return none;
        }
        let path = id.base().strip_prefix("minecraft:").unwrap_or("");
        let Some(options) = registry().get(path) else {
            // Leave support for unknown blocks to the mod they come from.
            return Self { mask: 64 | 128, ..none };
        };
        let kind = match path {
            "nether_brick_fence" => Kind::NetherFence,
            _ if path.ends_with("_fence") => Kind::Fence,
            _ if path.ends_with("_pane") || path.ends_with("_bars") => Kind::Pane,
            _ if path.ends_with("_wall") => Kind::Wall,
            _ if path.ends_with("_fence_gate") => Kind::Gate,
            _ if path.ends_with("_door") => Kind::Door,
            _ if path.ends_with("_bed") => Kind::Bed,
            _ => Kind::Other,
        };
        let turned = matches!(kind, Kind::Bed | Kind::Gate);
        let facing = SIDES.into_iter().find(|i| turned && FACES[*i] == id.prop("facing")).unwrap_or(5);
        let caps = ["torch", "_sign", "_banner", "_pressure_plate"];
        let wall_post =
            caps.iter().any(|c| path.ends_with(c)) || matches!(path, "tripwire" | "cactus_flower");
        Self { kind, mask: support_mask(id, path, options), facing, wall_post }
    }
}
fn rule(id: Id) -> &'static Rule {
    static RULES: [OnceLock<Rule>; 65536] = [const { OnceLock::new() }; 65536];
    RULES[id.0 as usize].get_or_init(|| Rule::new(id))
}

fn joins(kind: Kind, neighbor: &Rule, side: usize) -> bool {
    if neighbor.kind == kind || neighbor.mask & (1 << (side ^ 1)) != 0 {
        return true;
    }
    match neighbor.kind {
        Kind::Gate => kind != Kind::Pane && neighbor.facing / 2 != side / 2,
        Kind::Wall => kind == Kind::Pane,
        Kind::Pane => kind == Kind::Wall,
        _ => false,
    }
}
fn connected_state(id: Id, arms: u32, tall: u32, post: bool) -> Id {
    static CACHE: LazyLock<RwLock<FxHashMap<(Id, u32), Id>>> = LazyLock::new(Default::default);
    let key = (id, u32::from(post) << 12 | tall << 6 | arms);
    if let Some(done) = CACHE.read().expect("connection cache").get(&key) {
        return *done;
    }
    let mut props: Props = id.props().clone();
    let wall = rule(id).kind == Kind::Wall;
    for i in SIDES {
        let (join, high) = (arms >> i & 1 == 1, tall >> i & 1 == 1);
        let value = match (wall, join) {
            (true, false) => "none",
            (true, true) => {
                if high {
                    "tall"
                } else {
                    "low"
                }
            }
            (false, true) => "true",
            (false, false) => "false",
        };
        props.insert(FACES[i].to_owned(), value.to_owned());
    }
    if wall {
        props.insert("up".to_owned(), post.to_string());
    }
    let out = if props == *id.props() { id } else { try_block(&state(id.name(), &props)).unwrap_or(id) };
    CACHE.write().expect("connection cache").insert(key, out);
    out
}
fn connected_block(p: Pos, id: Id, visible: &dyn Fn(Pos) -> Id) -> Id {
    let kind = rule(id).kind;
    let mask = |test: &dyn Fn(usize) -> bool| SIDES.iter().filter(|i| test(**i)).fold(0, |m, i| m | 1 << i);
    let arms: u32 = mask(&|i| joins(kind, rule(visible(p + DIRS[i])), i));
    if kind != Kind::Wall {
        return connected_state(id, arms, 0, false);
    }
    let above = visible(p + DIRS[2]);
    let cap = rule(above);
    let wall_above = cap.kind == Kind::Wall;
    let tall = if cap.mask & (1 << 3) != 0 {
        arms
    } else if wall_above {
        arms & mask(&|i| above.prop(FACES[i]) != "none")
    } else {
        0
    };
    const X: u32 = 1 << 0 | 1 << 1;
    const Z: u32 = 1 << 4 | 1 << 5;
    let irregular = arms != X && arms != Z && arms != X | Z;
    let tall_pair = tall & X == X || tall & Z == Z;
    let post = irregular
        || (wall_above && above.prop("up") == "true")
        || (!tall_pair && (cap.wall_post || cap.mask & 128 != 0));
    connected_state(id, arms, tall, post)
}

/// The block seen at a cell. `site` supplies the survey under the project, where
/// the project has no block and does not clear the cell.
pub type Site<'a> = &'a dyn Fn(Pos) -> Id;
pub fn no_site(_: Pos) -> Id {
    Id::AIR
}
fn seen(w: &World, site: Site, p: Pos) -> Id {
    let id = w.get(p);
    if !id.is_air() {
        return id;
    }
    let below = site(p);
    if below.is_air() || w.intent.clears(p) { Id::AIR } else { below }
}
fn update_column(w: &mut World, mut p: Pos, site: Site) -> Result {
    loop {
        let id = w.get(p);
        if !rule(id).connects() {
            return Ok(());
        }
        let updated = connected_block(p, id, &|q| seen(w, site, q));
        if id == updated {
            return Ok(());
        }
        w.put(p, updated)?;
        // Only a wall depends on the shape of the block above it.
        p.y -= 1;
        if rule(id).kind != Kind::Wall || rule(w.get(p)).kind != Kind::Wall {
            return Ok(());
        }
    }
}

/// Fences, panes and walls, which reach for their neighbors.
pub fn auto_connects(id: Id) -> bool {
    rule(id).connects()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Partner {
    pub offset: Pos,
    pub other: Id,
}
/// The other half of a door or bed. None also when no more block states fit in memory.
pub fn partner(id: Id) -> Option<Partner> {
    let r = rule(id);
    match r.kind {
        Kind::Door => {
            let lower = id.prop("half") == "lower";
            let half = if lower { "upper" } else { "lower" };
            Some(Partner { offset: if lower { DIRS[2] } else { DIRS[3] }, other: whole(id, "half", half)? })
        }
        Kind::Bed => {
            let foot = id.prop("part") == "foot";
            let offset = if foot { DIRS[r.facing] } else { -DIRS[r.facing] };
            Some(Partner { offset, other: whole(id, "part", if foot { "head" } else { "foot" })? })
        }
        _ => None,
    }
}
fn whole(id: Id, key: &str, value: &str) -> Option<Id> {
    let mut props = id.props().clone();
    props.insert(key.to_owned(), value.to_owned());
    try_block(&state(id.name(), &props)).ok()
}
/// Join cells that are about to be placed to each other and to what is there.
pub fn preview_connections(cells: &mut Map<Id>, visible: Site) {
    let mut keys: Vec<Pos> = cells.iter().filter(|(_, id)| auto_connects(**id)).map(|(p, _)| *p).collect();
    // From the top, so a wall sees the final shape of the wall above it.
    keys.sort_unstable_by_key(|p| (-p.y, p.z, p.x));
    for p in keys {
        let id = connected_block(p, cells[&p], &|q| cells.get(&q).copied().unwrap_or_else(|| visible(q)));
        cells.insert(p, id);
    }
}
/// The state to use for a freshly placed block. Placed leaves must not decay.
pub fn placement_default(id: Id) -> Id {
    let leaves = id.given().is_empty() && id.base().ends_with("_leaves");
    if leaves && id.options().is_some_and(|o| o.contains_key("persistent")) {
        return id.with("persistent", "true");
    }
    id
}
/// Whether the face toward `outward` holds a torch, ladder or similar.
pub fn supports_face(id: Id, outward: Pos) -> bool {
    let mask = rule(id).mask;
    if DIRS.iter().position(|d| *d == outward).is_some_and(|i| mask >> i & 1 == 1) {
        return true;
    }
    // Fences do not join these full blocks, so their side bits are unset. They
    // still hold ordinary attachments.
    let n = id.short();
    outward.y == 0
        && mask & (1 << 2) != 0
        && (n.ends_with("_leaves")
            || n.ends_with("shulker_box")
            || matches!(n, "pumpkin" | "carved_pumpkin" | "jack_o_lantern" | "melon" | "barrier"))
}
pub fn supports_center(id: Id, underside: bool) -> bool {
    rule(id).mask & if underside { 128 } else { 64 } != 0
}
pub fn solid_support(id: Id) -> bool {
    rule(id).mask & 256 != 0
}
pub fn rigid_top(id: Id) -> bool {
    rule(id).mask & 512 != 0
}

/// Join a changed cell and its neighbors.
pub fn update_connections_at(w: &mut World, p: Pos, site: Site) -> Result {
    update_column(w, p, site)?;
    for i in SIDES {
        update_column(w, p + DIRS[i], site)?;
    }
    let below = p + DIRS[3];
    if rule(w.get(below)).kind == Kind::Wall {
        update_column(w, below, site)?;
    }
    Ok(())
}
/// Join everything next to the active edit, up to a cut height.
pub fn reconcile_edit_connections(w: &mut World, site: Site, ceiling: i32) -> Result {
    let Some(edit) = &w.active else { return Ok(()) };
    // Freeze the footprint before adding neighbors to this undo step, and look
    // only at touched sections and their borders.
    type Bits = Box<[u64; 64]>;
    let sections: Vec<_> = edit.changes.iter().collect();
    let changed = |(key, old): &(&Pos, &Option<_>)| {
        let (was, is) = (cells_of(old.as_ref()), cells_of(w.chunks.get(*key)));
        let mut bits: Bits = Box::new([0; 64]);
        for i in (0..4096).filter(|i| was[*i] != is[*i]) {
            bits[i / 64] |= 1 << (i % 64);
        }
        bits.iter().any(|b| *b != 0).then_some((**key, bits))
    };
    let edited: Map<Bits> = spread(&sections, 8, changed).into_iter().flatten().collect();
    let is_edited = |p: Pos| {
        let i = offset(p);
        edited.get(&section(p)).is_some_and(|bits| bits[i / 64] >> (i % 64) & 1 == 1)
    };
    let around = |key: &Pos| [Pos::ZERO, DIRS[0], DIRS[1], DIRS[3], DIRS[4], DIRS[5]].map(|d| *key + d);
    let scan: Set = edited.keys().flat_map(around).collect();
    let scan: Vec<Pos> = scan.into_iter().collect();
    let find = |key: &Pos| {
        let chunk = w.chunks.get(key).filter(|c| c.states().iter().any(|id| rule(*id).connects()));
        let connecting = chunk.into_iter().flat_map(|c| c.blocks()).filter(|(_, id)| rule(*id).connects());
        let near = |p: Pos, id| {
            is_edited(p)
                || SIDES.iter().any(|s| is_edited(p + DIRS[*s]))
                || (rule(id).kind == Kind::Wall && is_edited(p + DIRS[2]))
        };
        let found = connecting.map(|(i, id)| (*key * 16 + local(i), id));
        found.filter(|(p, id)| p.y <= ceiling && near(*p, *id)).map(|(p, _)| p).collect::<Vec<_>>()
    };
    let mut targets = spread(&scan, 16, find).concat();
    // From the top, so a wall sees the final shape of the wall above it.
    sort_cells(&mut targets, |p| (-p.y, p.z, p.x));
    targets.into_iter().try_for_each(|p| update_column(w, p, site))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    #[test]
    fn fences_walls_and_doors() {
        let mut w = World::default();
        w.edit("Fence", |w| {
            for x in 0..3 {
                w.put(Pos::new(x, 0, 0), block("oak_fence"))?;
                w.put(Pos::new(x, 0, 5), block("cobblestone_wall"))?;
            }
            w.put(Pos::new(1, 1, 5), block("stone"))?;
            reconcile_edit_connections(w, &no_site, 100)
        })
        .unwrap();
        let middle = w.get(Pos::X);
        assert_eq!(
            (middle.prop("east"), middle.prop("west"), middle.prop("north")),
            ("true", "true", "false")
        );
        let wall = w.get(Pos::new(1, 0, 5));
        assert_eq!((wall.prop("east"), wall.prop("up")), ("tall", "false"));
        assert_eq!(w.get(Pos::new(0, 0, 5)).prop("up"), "true", "an end keeps its post");
        let door = partner(block("oak_door[facing=west]")).unwrap();
        assert_eq!((door.offset, door.other.prop("half")), (Pos::Y, "upper"));
        assert_eq!(placement_default(block("oak_leaves")).prop("persistent"), "true");
        assert!(supports_face(block("stone"), Pos::X) && !supports_face(block("oak_fence"), Pos::X));
        assert!(supports_face(block("melon"), Pos::X) && supports_center(block("oak_fence"), false));
    }
    #[test]
    fn a_preview_shows_what_will_be_placed() {
        let mut w = World::default();
        let mut cells = Map::default();
        w.edit("Wall", |w| {
            for p in crate::Area::new(Pos::ZERO, Pos::new(5, 7, 2)).cells() {
                let side = p.x == 0 || p.z == 0;
                let id = block(if side && p != Pos::new(0, 7, 1) { "cobblestone_wall" } else { "air" });
                cells.insert(p, id);
                w.put(p, id)?;
            }
            reconcile_edit_connections(w, &no_site, 100)
        })
        .unwrap();
        preview_connections(&mut cells, &no_site);
        cells.iter().for_each(|(p, id)| assert_eq!(*id, w.get(*p), "{p}"));
    }
}
