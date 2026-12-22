//! Block states by name. Every distinct state gets a small number for the life of the program.

use crate::{Result, fail};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::{LazyLock, OnceLock, RwLock};

pub type Props = BTreeMap<String, String>;
/// The values each property allows, default first.
pub type Options = BTreeMap<String, Vec<String>>;

/// One block state. Air is zero.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[repr(transparent)]
pub struct Id(pub u16);

struct Info {
    name: &'static str,
    base: &'static str,
    given: Props,
    options: Option<&'static Options>,
    /// Given properties with Minecraft's defaults filled in.
    all: OnceLock<Props>,
    resolved: OnceLock<Id>,
}

// A slot never changes once set, so any thread can read names without a lock
// while another adds new ones.
static INFO: [OnceLock<Info>; 65536] = [const { OnceLock::new() }; 65536];
static IDS: LazyLock<RwLock<FxHashMap<&'static str, Id>>> = LazyLock::new(|| {
    let air = "minecraft:air";
    INFO[0].get_or_init(|| Info::new(air));
    RwLock::new(FxHashMap::from_iter([(air, Id::AIR)]))
});

/// Vanilla blocks without the "minecraft:" prefix, sorted by name.
pub fn registry() -> &'static BTreeMap<String, Options> {
    static REGISTRY: LazyLock<BTreeMap<String, Options>> = LazyLock::new(|| {
        let json: BTreeMap<String, serde_json::Value> =
            serde_json::from_str(include_str!("../data/registry.json")).expect("bundled block registry");
        let text = |v: &serde_json::Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        let values = |v: &serde_json::Value| v.as_array().into_iter().flatten().map(text).collect();
        let options = |v: serde_json::Value| {
            v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), values(v))).collect()
        };
        json.into_iter().map(|(name, v)| (name, options(v))).collect()
    });
    &REGISTRY
}

/// "minecraft:oak_stairs[facing=east]" → "minecraft:oak_stairs"
pub fn base(name: &str) -> &str {
    name.split('[').next().unwrap_or(name)
}
pub fn properties(name: &str) -> Props {
    let inside = name.split_once('[').map_or("", |(_, rest)| rest);
    let inside = inside.split(']').next().unwrap_or("");
    let pair = |kv: &str| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (k.to_owned(), v.to_owned())
    };
    inside.split(',').filter(|kv| !kv.is_empty()).map(pair).collect()
}
/// "oak_stairs" → "Oak Stairs"
pub fn title(path: &str) -> String {
    let word = |w: &str| {
        let mut letters = w.chars();
        letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
    };
    path.split('_').map(word).collect::<Vec<_>>().join(" ")
}
/// Join a name and its properties in the one order used for comparison.
pub fn state(name: &str, props: &Props) -> String {
    let name = base(name);
    let mut out = if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") };
    for (i, (k, v)) in props.iter().enumerate() {
        out.push(if i == 0 { '[' } else { ',' });
        out.push_str(k);
        out.push('=');
        out.push_str(v);
    }
    if !props.is_empty() {
        out.push(']');
    }
    out
}

impl Info {
    fn new(name: &'static str) -> Self {
        let base = base(name);
        let options = base.strip_prefix("minecraft:").and_then(|b| registry().get(b));
        Self { name, base, given: properties(name), options, all: OnceLock::new(), resolved: OnceLock::new() }
    }
}

/// Numbers that only `block` hands out, so that a file full of states leaves room for
/// those this program needs.
const RESERVED: usize = 4096;

/// The number for a state. The prefix is optional and property order does not matter.
pub fn try_block(name: &str) -> Result<Id> {
    find(name, 65536 - RESERVED)
}
fn find(name: &str, limit: usize) -> Result<Id> {
    let known = |name: &str| IDS.read().expect("block table").get(name).copied();
    if let Some(id) = known(name) {
        return Ok(id);
    }
    let full = if name.contains('[') {
        state(name, &properties(name))
    } else if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    if let Some(id) = known(&full) {
        return Ok(id);
    }
    let mut ids = IDS.write().expect("block table");
    if let Some(id) = ids.get(full.as_str()) {
        return Ok(*id);
    }
    if ids.len() >= limit {
        fail!("Too many distinct block states");
    }
    let next = ids.len() as u16;
    let name: &'static str = full.leak();
    INFO[next as usize].get_or_init(|| Info::new(name));
    ids.insert(name, Id(next));
    Ok(Id(next))
}
/// For names in this program and its bundled data. Files go through `try_block`.
pub fn block(name: &str) -> Id {
    find(name, 65536).expect("room for a known block")
}
/// A state made from one that is there. It stays as it was when there are too many.
fn derived(from: Id, name: &str, props: &Props) -> Id {
    try_block(&state(name, props)).unwrap_or(from)
}
/// How many states have been seen, including air.
pub fn state_count() -> usize {
    IDS.read().expect("block table").len()
}

impl Id {
    pub const AIR: Self = Self(0);

    fn info(self) -> &'static Info {
        LazyLock::force(&IDS);
        INFO[self.0 as usize].get().expect("a state from the block table")
    }
    pub fn is_air(self) -> bool {
        self.0 == 0
    }
    /// "minecraft:oak_stairs[facing=east]" with only the properties that were given.
    pub fn name(self) -> &'static str {
        self.info().name
    }
    /// "minecraft:oak_stairs"
    pub fn base(self) -> &'static str {
        self.info().base
    }
    /// "oak_stairs", or the full name for a block from a mod.
    pub fn short(self) -> &'static str {
        self.base().strip_prefix("minecraft:").unwrap_or(self.base())
    }
    /// "Oak Stairs", also for a block from a mod.
    pub fn title(self) -> String {
        title(self.base().rsplit(':').next().unwrap_or(""))
    }
    /// Only the properties given in the name.
    pub fn given(self) -> &'static Props {
        &self.info().given
    }
    /// All properties, with Minecraft's defaults where the name omits them.
    pub fn props(self) -> &'static Props {
        let info = self.info();
        info.all.get_or_init(|| {
            let mut props = info.given.clone();
            for (key, values) in info.options.into_iter().flatten() {
                if let (false, Some(first)) = (props.contains_key(key), values.first()) {
                    props.insert(key.clone(), first.clone());
                }
            }
            props
        })
    }
    /// One property with its default, or an empty string.
    pub fn prop(self, key: &str) -> &'static str {
        self.props().get(key).map_or("", String::as_str)
    }
    /// Values Minecraft allows, or none for a block from a mod.
    pub fn options(self) -> Option<&'static Options> {
        self.info().options
    }
    /// The same state with every property written out.
    pub fn resolved(self) -> Self {
        *self.info().resolved.get_or_init(|| derived(self, self.name(), self.props()))
    }
    pub fn with(self, key: &str, value: &str) -> Self {
        let mut props = self.given().clone();
        props.insert(key.to_owned(), value.to_owned());
        derived(self, self.name(), &props)
    }
}
impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Swap one block for another and keep the properties both have, such as a stair's facing.
pub fn replace_state(from: Id, to: Id) -> Id {
    // Replacing a block with itself is a deliberate change of state.
    if from.is_air() || to.is_air() || from.base() == to.base() {
        return to;
    }
    let (Some(source), Some(target)) = (from.options(), to.options()) else { return to };
    if source.is_empty() || target.is_empty() {
        return to;
    }
    let mut after = to.given().clone();
    for (key, value) in from.props() {
        let Some(values) = target.get(key).filter(|v| v.contains(value)) else { continue };
        if !source.get(key).is_some_and(|v| v.contains(value)) {
            continue;
        }
        if values.first() == Some(value) {
            after.remove(key);
        } else {
            after.insert(key.clone(), value.clone());
        }
    }
    derived(to, to.name(), &after)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Transform {
    /// A quarter turn clockwise seen from above.
    Rotate,
    MirrorX,
    MirrorZ,
}

/// Turn a compass word. Anything else is returned as it is.
pub fn turn_direction(dir: &str, t: Transform) -> &str {
    const COMPASS: [&str; 4] = ["north", "east", "south", "west"];
    let Some(i) = COMPASS.iter().position(|d| *d == dir) else { return dir };
    COMPASS[match t {
        Transform::Rotate => i + 1,
        Transform::MirrorX => 4 - i,
        Transform::MirrorZ => 6 - i,
    } % 4]
}

pub fn transform_state(id: Id, t: Transform) -> Id {
    static CACHE: LazyLock<RwLock<FxHashMap<(Id, Transform), Id>>> = LazyLock::new(Default::default);
    if let Some(done) = CACHE.read().expect("transform cache").get(&(id, t)) {
        return *done;
    }
    let result = transformed(id, t);
    CACHE.write().expect("transform cache").insert((id, t), result);
    result
}
fn transformed(id: Id, t: Transform) -> Id {
    let Some(options) = id.options().filter(|o| !o.is_empty()) else { return id };
    let kind = id.short();
    let mirrored = t != Transform::Rotate;
    if kind == "fire" || kind == "chorus_plant" || (mirrored && (kind == "anvil" || kind.ends_with("_anvil")))
    {
        return id;
    }
    let props = id.props();
    let turn = |dir: &str| turn_direction(dir, t).to_owned();
    let mut out = Props::new();
    for (key, old) in props {
        let Some(allowed) = options.get(key) else {
            out.insert(key.clone(), old.clone());
            continue;
        };
        let mut v = old.clone();
        if !allowed.contains(old) {
            out.insert(turn(key), v);
            continue;
        }
        let halves = |v: &str| v.split_once('_').map(|(a, b)| (a.to_owned(), b.to_owned()));
        match key.as_str() {
            "facing" => v = turn(&v),
            "orientation" => {
                if let Some((a, b)) = halves(&v) {
                    v = format!("{}_{}", turn(&a), turn(&b));
                }
            }
            "axis" if !mirrored && v != "y" => v = if v == "x" { "z" } else { "x" }.into(),
            "rotation" => {
                let n: i32 = v.parse().unwrap_or(0);
                let turned = match t {
                    Transform::Rotate => n + 4,
                    Transform::MirrorX => 16 - n,
                    Transform::MirrorZ => 24 - n,
                };
                v = (turned % 16).to_string();
            }
            _ => {}
        }
        // Mirror whole assemblies. Minecraft's own single-block mirror can leave
        // double chests reversed and inner stairs facing the wrong corner.
        if mirrored && matches!(key.as_str(), "shape" | "hinge" | "type") {
            if v.ends_with("left") {
                v = v.replace("left", "right");
            } else if v.ends_with("right") {
                v = v.replace("right", "left");
            }
        }
        if key == "shape" && kind.ends_with("rail") {
            if let Some(dir) = v.strip_prefix("ascending_") {
                v = format!("ascending_{}", turn(dir));
            } else if let Some((a, b)) = halves(&v) {
                let (mut a, mut b) = (turn(&a), turn(&b));
                if a == "east" || a == "west" {
                    std::mem::swap(&mut a, &mut b);
                }
                v = match (a.as_str(), b.as_str()) {
                    ("south", "north") => "north_south".into(),
                    ("west", "east") => "east_west".into(),
                    _ => format!("{a}_{b}"),
                };
            }
        }
        out.insert(turn(key), v);
    }
    if out == *props {
        return id;
    }
    // Keep properties that were written, and leave out defaults that did not change.
    let given = id.given();
    for (key, value) in props {
        if !given.contains_key(key) && out.get(key) == Some(value) {
            out.remove(key);
        }
    }
    derived(id, id.name(), &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        let stairs = block("oak_stairs[half=top,facing=east]");
        assert_eq!(stairs.name(), "minecraft:oak_stairs[facing=east,half=top]");
        assert_eq!(stairs, block("minecraft:oak_stairs[facing=east,half=top]"));
        assert_eq!((stairs.short(), stairs.prop("shape")), ("oak_stairs", "straight"));
        assert_eq!(stairs.resolved().given().len(), 4);
        assert_eq!(block("air"), Id::AIR);
        assert_eq!(block("mod:lamp").options(), None);
        assert_eq!(block("stone").resolved(), block("stone"));
        assert_eq!(block("stone[]"), block("stone"));
        assert_eq!(block("oak_stairs[facing=east]").title(), "Oak Stairs");
        assert_eq!(block("some_mod:big_lamp").title(), "Big Lamp");
        // What a file says stays, however odd it is.
        let same = |odd: &str| assert_eq!(block(odd).name(), odd);
        same("custom:thing[a=b]");
        same("custom:thing[a=b=c[d,e=]");
        same("minecraft:oak_stairs[facing=sideways]");
        same("minecraft:");
        assert_eq!(
            block("oak_stairs[,facing=west,,facing=east]x]").name(),
            "minecraft:oak_stairs[facing=east]"
        );
        assert_eq!(block("oak_stairs[facing=sideways]").prop("half"), "bottom");
        assert_eq!(block("stone[note=a:b]").name(), "minecraft:stone[note=a:b]");
    }
    #[test]
    fn swapping_keeps_shared_properties() {
        let becomes = |from: &str, to: &str, expected: &str| {
            let made = replace_state(block(from), block(to));
            assert_eq!(made.resolved(), block(expected).resolved(), "{from} to {to}");
        };
        let roof = "oak_stairs[facing=south,half=top,shape=outer_left,waterlogged=true]";
        let spruce = "spruce_stairs[facing=south,half=top,shape=outer_left,waterlogged=true]";
        becomes(roof, "spruce_stairs[facing=west]", spruce);
        becomes(roof, "spruce_slab[type=top]", "spruce_slab[type=top,waterlogged=true]");
        becomes(roof, "oak_stairs[facing=west]", "oak_stairs[facing=west]");
        becomes(roof, "stone", "stone");
        becomes(roof, "custom:oak_stairs[detail=left]", "custom:oak_stairs[detail=left]");
        becomes("oak_stairs", "spruce_stairs[half=top]", "spruce_stairs");
        becomes("piston[facing=down]", "oak_stairs[facing=west]", "oak_stairs[facing=west]");
        assert_eq!(
            replace_state(block("oak_stairs"), block("spruce_stairs[half=top]")).name(),
            "minecraft:spruce_stairs"
        );
    }
    #[test]
    fn turning_every_block() {
        let turned = |from: &str, t, expected: &str| {
            assert_eq!(transform_state(block(from), t).resolved(), block(expected).resolved(), "{from}");
        };
        turned("oak_stairs", Transform::Rotate, "oak_stairs[facing=east]");
        turned("oak_door[half=upper]", Transform::MirrorZ, "oak_door[half=upper,facing=south,hinge=right]");
        turned("oak_stairs[shape=inner_left]", Transform::MirrorX, "oak_stairs[shape=inner_right]");
        turned("chest[type=right]", Transform::MirrorX, "chest[type=left]");
        turned("rail", Transform::Rotate, "rail[shape=east_west]");
        turned("rail[shape=ascending_north]", Transform::MirrorZ, "rail[shape=ascending_south]");
        turned("oak_sign", Transform::Rotate, "oak_sign[rotation=12]");
        turned("oak_fence[north=true]", Transform::Rotate, "oak_fence[east=true]");
        turned("oak_fence[north=maybe]", Transform::Rotate, "oak_fence[east=maybe,north=false]");
        turned("crafter", Transform::Rotate, "crafter[orientation=east_up]");
        turned("jigsaw[orientation=down_west]", Transform::MirrorX, "jigsaw[orientation=down_east]");
        turned("anvil[facing=east]", Transform::MirrorX, "anvil[facing=east]");
        turned("fire[north=true]", Transform::Rotate, "fire[north=true]");
        turned("custom:stairs[facing=east]", Transform::Rotate, "custom:stairs[facing=east]");
        // Counts for the default states of Java 26.3.
        let hidden = ["air", "cave_air", "void_air", "moving_piston"];
        let all: Vec<Id> =
            registry().keys().filter(|k| !hidden.contains(&k.as_str())).map(|k| block(k)).collect();
        let changes = |t| all.iter().filter(|id| transform_state(**id, t).props() != id.props()).count();
        assert_eq!(all.len(), 1282);
        assert_eq!(
            [changes(Transform::Rotate), changes(Transform::MirrorX), changes(Transform::MirrorZ)],
            [401, 22, 393]
        );
        for id in all {
            if id.prop("facing") == "north" {
                assert_eq!(transform_state(id, Transform::Rotate).prop("facing"), "east");
            }
            for t in [Transform::MirrorX, Transform::MirrorZ] {
                assert_eq!(transform_state(transform_state(id, t), t).props(), id.props(), "{id:?}");
            }
        }
    }
    #[test]
    fn turning() {
        let turned = |name: &str, t| transform_state(block(name), t).name();
        assert_eq!(
            turned("oak_stairs[facing=east]", Transform::Rotate),
            "minecraft:oak_stairs[facing=south]"
        );
        assert_eq!(turned("oak_log[axis=x]", Transform::Rotate), "minecraft:oak_log[axis=z]");
        assert_eq!(turned("rail[shape=south_east]", Transform::Rotate), "minecraft:rail[shape=south_west]");
        assert_eq!(turned("oak_sign[rotation=4]", Transform::MirrorX), "minecraft:oak_sign[rotation=12]");
        let chest = turned("chest[facing=north,type=left]", Transform::MirrorX);
        assert_eq!(chest, "minecraft:chest[facing=north,type=right]");
        for name in registry().keys() {
            let id = block(name);
            let four = (0..4).fold(id, |id, _| transform_state(id, Transform::Rotate));
            assert_eq!(four.resolved(), id.resolved(), "{name}");
        }
    }
}
