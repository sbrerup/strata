//! Rules for data carried by blocks (signs, chests) and for free objects
//! (paintings, frames, displays, armor stands). Anything Strata cannot move
//! safely is refused with a reason, never changed by guesswork.

use crate::block::registry;
use crate::pattern::transformed_position;
use crate::{
    Area, DIRS, Id, Pos, Result, Set, Tag, Transform, World, fail, legal, local, offset, reading_order,
    section,
};
use glam::DVec3;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Slots of a container, or zero.
pub fn storage_capacity(name: &str) -> usize {
    match name {
        "chest" | "trapped_chest" | "barrel" => 27,
        "dropper" | "dispenser" => 9,
        "hopper" => 5,
        _ if name.ends_with("copper_chest") || name.ends_with("shulker_box") => 27,
        _ => 0,
    }
}
fn vanilla(id: Id) -> Option<&'static str> {
    id.base().strip_prefix("minecraft:").filter(|name| registry().contains_key(*name))
}
/// The kind of data the Detail panel can edit on this block, or "".
pub fn editable_tile(id: Id) -> &'static str {
    let Some(name) = vanilla(id) else { return "" };
    match name {
        _ if name.ends_with("_hanging_sign") => "hanging_sign",
        _ if name.ends_with("_sign") => "sign",
        _ if name.ends_with("_banner") => "banner",
        _ if name.ends_with("shulker_box") => "shulker_box",
        _ if name.ends_with("copper_chest") => "chest",
        _ if storage_capacity(name) > 0 => name,
        _ => "",
    }
}
/// The four lines of one sign face, or None when it has no text yet.
pub fn sign_messages<'a>(original: &'a Tag, face: &str) -> Result<Option<&'a [Tag]>> {
    const LINKS: [&str; 5] = ["extra", "click_event", "hover_event", "clickEvent", "hoverEvent"];
    let text = original.get(face);
    let lines = text.and_then(|t| t.get("messages"));
    let plain = match lines {
        None => true,
        Some(Tag::List(l)) => (l.element == Tag::TEXT || l.element == Tag::MAP) && l.items.len() == 4,
        _ => false,
    };
    if !plain || original.has("Text1") || text.is_some_and(|t| t.has("filtered_messages")) {
        fail!("This sign uses structured, filtered or legacy text. Its original data is protected.");
    }
    let lines = lines.map(Tag::items);
    for line in lines.into_iter().flatten().filter(|l| l.kind() == Tag::MAP) {
        if !matches!(line.get("text"), Some(Tag::Text(_))) || LINKS.iter().any(|k| line.has(k)) {
            fail!("This sign uses interactive or nested components. Its original data is protected.");
        }
    }
    Ok(lines)
}
/// Which item in the list fills each slot.
pub fn storage_slots(original: &Tag, size: usize) -> Result<BTreeMap<usize, usize>> {
    if ["LootTable", "loot_table", "items"].iter().any(|k| original.has(k)) {
        fail!("This container uses a loot table or another storage format. Its original data is protected.");
    }
    let mut slots = BTreeMap::new();
    for (index, item) in original.list_of("Items").iter().enumerate() {
        let slot = usize::try_from(item.int("Slot", 0)).unwrap_or(usize::MAX);
        let count = item.int("count", 1);
        let known = slot < size && !item.has("Count") && !item.text("id").is_empty();
        if !known || !(1..=99).contains(&count) || slots.insert(slot, index).is_some() {
            fail!("Unsupported item format or slot. Original contents are protected.");
        }
    }
    Ok(slots)
}

/// Data moves only between vanilla blocks that store it the same way. A mod's
/// "example:oak_sign" may use an entirely different layout.
fn tile_kind(id: Id) -> &'static str {
    let Some(name) = vanilla(id) else { return "" };
    match name {
        _ if name.ends_with("_hanging_sign") => "hanging_sign",
        _ if name.ends_with("_sign") => "sign",
        _ if name.ends_with("_banner") => "banner",
        _ if name.ends_with("_bed") => "bed",
        "piston_head" => "",
        _ if name.ends_with("_skull") || name.ends_with("_head") => "skull",
        "shulker_box" => "shulker_box",
        _ if name.ends_with("_shulker_box") => "shulker_box",
        "chest" => "chest",
        _ if name.ends_with("copper_chest") => "chest",
        "trapped_chest" | "barrel" => name,
        "bee_nest" | "beehive" => "beehive",
        _ => "",
    }
}
fn data_bearing(tile: &Tag) -> bool {
    tile.fields().into_iter().flatten().any(|(key, value)| {
        !matches!(key.as_str(), "id" | "x" | "y" | "z" | "keepPacked")
            && !(matches!(key.as_str(), "Items" | "items")
                && matches!(value, Tag::List(l) if l.items.is_empty()))
    })
}
/// The object's name without "minecraft:".
pub fn kind(t: &Tag) -> &str {
    let id = t.text("id");
    id.strip_prefix("minecraft:").unwrap_or(id)
}
fn unsupported<T>(e: &Tag, what: &str) -> Result<T> {
    let name = if e.text("id").is_empty() { "object data" } else { e.text("id") };
    fail!("Cannot safely transform {name} ({what}). Exclude it from this operation.")
}

/// Carry the data of one block over to another, when both store the same thing.
pub fn compatible_tile(from: Id, to: Id, existing: Option<&Tag>) -> Option<Tag> {
    let existing = existing?;
    if from.is_air() || to.is_air() {
        return None;
    }
    if from.base() == to.base() {
        return Some(existing.clone());
    }
    let (a, b) = (tile_kind(from), tile_kind(to));
    if a.is_empty() || b.is_empty() || (!kind(existing).is_empty() && kind(existing) != a) {
        return None;
    }
    let family = |k: &'static str| match k {
        "hanging_sign" => "sign",
        "trapped_chest" | "barrel" => "chest",
        _ => k,
    };
    if family(a) != family(b) {
        return None;
    }
    let mut result = existing.clone();
    if a != b || result.text("id").is_empty() {
        result.set("id", format!("minecraft:{b}"));
    }
    Some(result)
}
/// Refuse data that points at other positions, which a move would break.
pub fn check_tile_move(data: &Tag) -> Result {
    let id = kind(data);
    let refers = ["ExitPortal", "exit_portal", "flower_pos", "FlowerPos"].iter().any(|k| data.has(k));
    if data_bearing(data) && (id.contains(':') || id == "command_block" || refers) {
        return unsupported(data, "references to other positions");
    }
    Ok(())
}
fn set_whole(tag: &mut Tag, n: i64) {
    match tag {
        Tag::Byte(v) => *v = n as i8,
        Tag::Short(v) => *v = n as i16,
        Tag::Int(v) => *v = n as i32,
        Tag::Long(v) => *v = n,
        _ => *tag = Tag::Int(n as i32),
    }
}
pub fn transformed_tile(mut data: Tag, t: Transform) -> Result<Tag> {
    check_tile_move(&data)?;
    if matches!(kind(&data), "structure_block" | "jigsaw" | "piston") {
        return unsupported(&data, "directional block entity data");
    }
    if kind(&data) == "skull" && data.has("Rot") {
        let a = data.int("Rot", 0);
        if !(0..16).contains(&a) {
            return unsupported(&data, "invalid skull angle");
        }
        let turned = match t {
            Transform::Rotate => a + 4,
            Transform::MirrorX => 16 - a,
            Transform::MirrorZ => 24 - a,
        } % 16;
        if let Some(rot) = data.get_mut("Rot") {
            set_whole(rot, turned.into());
        }
    }
    Ok(data)
}

fn position_key(e: &Tag) -> &'static str {
    if e.has("Pos") { "Pos" } else { "pos" }
}
fn vector(tag: Option<&Tag>) -> Option<DVec3> {
    let Some(Tag::List(l)) = tag else { return None };
    let [Tag::Double(x), Tag::Double(y), Tag::Double(z)] = l.items.as_slice() else { return None };
    let v = DVec3::new(*x, *y, *z);
    v.is_finite().then_some(v)
}
fn vector_tag(v: DVec3) -> Tag {
    Tag::list(v.to_array().map(Tag::Double).to_vec())
}
/// Exact position of an object's origin.
pub fn entity_position(e: &Tag) -> Option<DVec3> {
    vector(e.get(position_key(e)))
}
/// The block cell a hanging object is attached to.
fn anchor(e: &Tag) -> Option<Pos> {
    let out = match e.get("block_pos") {
        Some(Tag::Ints(v)) => Pos::from_array(v.as_slice().try_into().ok()?),
        Some(Tag::List(l)) => match l.items.as_slice() {
            [Tag::Int(x), Tag::Int(y), Tag::Int(z)] => Pos::new(*x, *y, *z),
            _ => return None,
        },
        Some(_) => return None,
        None => match ["TileX", "TileY", "TileZ"].map(|k| e.get(k)) {
            [Some(Tag::Int(x)), Some(Tag::Int(y)), Some(Tag::Int(z))] => Pos::new(*x, *y, *z),
            _ => return None,
        },
    };
    let limit = Pos::splat(120_000_000);
    (out.cmple(limit).all() && out.cmpge(-limit).all()).then_some(out)
}
fn attached(e: &Tag) -> bool {
    e.has("block_pos") || e.has("TileX")
}
fn set_anchor(e: &mut Tag, p: Pos) {
    match e.get_mut("block_pos") {
        Some(Tag::Ints(v)) => *v = p.to_array().to_vec(),
        Some(Tag::List(l)) => l.items = p.to_array().map(Tag::Int).to_vec(),
        _ => {}
    }
    if e.has("TileX") {
        e.set("TileX", p.x).set("TileY", p.y).set("TileZ", p.z);
    }
}

fn check_entity(e: &Tag) -> Result {
    let position = e.get(position_key(e));
    let placed = vector(position).is_some() || (position.is_none() && anchor(e).is_some());
    if !placed || (e.has("Pos") && e.has("pos")) {
        return unsupported(e, "invalid position");
    }
    if attached(e) && anchor(e).is_none() {
        return unsupported(e, "invalid attachment");
    }
    let outside = [
        "Leash",
        "leash",
        "SleepingX",
        "sleeping_pos",
        "PatrolTarget",
        "BoundX",
        "HomePosX",
        "HivePos",
        "FlowerPos",
        "TreasurePosX",
        "attachment_pos",
        "Attach",
        "TravelPosX",
        "Command",
    ];
    if let Some(key) = outside.iter().find(|k| e.has(k)) {
        return unsupported(e, &format!("external reference {key}"));
    }
    if kind(e).contains(':') {
        return unsupported(e, "unknown mod coordinates");
    }
    e.list_of("Passengers").iter().try_for_each(check_entity)
}
/// A copy must not share the original's identity in the game.
fn renew_identity(e: &mut Tag) -> Result {
    let id = uuid::Uuid::new_v4();
    let (most, least) = id.as_u64_pair();
    match e.get_mut("UUID") {
        None => {}
        Some(Tag::Ints(v)) => {
            *v = [most >> 32, most, least >> 32, least].map(|n| n as u32 as i32).to_vec();
        }
        Some(Tag::Text(s)) => *s = id.to_string(),
        Some(_) => return unsupported(e, "unknown UUID representation"),
    }
    if e.has("UUIDMost") || e.has("UUIDLeast") {
        e.set("UUIDMost", most as i64).set("UUIDLeast", least as i64);
    }
    match e.get_mut("Passengers").and_then(Tag::items_mut) {
        Some(children) => children.iter_mut().try_for_each(renew_identity),
        None => Ok(()),
    }
}

const FACING: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
const NORMALS: [Pos; 6] = [DIRS[3], DIRS[2], DIRS[5], DIRS[4], DIRS[1], DIRS[0]];
/// Paintings count south, west, north, east. Frames use all six directions.
const PAINTING: [usize; 4] = [3, 4, 2, 5];

fn facing_key(e: &Tag) -> &'static str {
    if e.has("Facing") { "Facing" } else { "facing" }
}
fn facing(e: &Tag) -> Option<usize> {
    match e.get(facing_key(e))? {
        Tag::Text(s) => FACING.iter().position(|f| f == s),
        n @ (Tag::Byte(_) | Tag::Short(_) | Tag::Int(_)) => {
            let n = usize::try_from(n.as_i64()?).ok()?;
            if kind(e) == "painting" { PAINTING.get(n).copied() } else { Some(n).filter(|n| *n < 6) }
        }
        _ => None,
    }
}
fn turn_facing(e: &mut Tag, t: Transform) -> Result {
    let Some(dir) = facing(e) else { return unsupported(e, "unknown facing") };
    if dir < 2 {
        if e.has("ItemRotation") || e.has("Item") {
            return unsupported(e, "floor or ceiling frame with contents");
        }
        return Ok(());
    }
    let old = PAINTING.iter().position(|d| *d == dir).unwrap_or(0);
    let turned = match t {
        Transform::Rotate => old + 1,
        Transform::MirrorX => 4 - old,
        Transform::MirrorZ => 6 - old,
    } % 4;
    let painting = kind(e) == "painting";
    match e.get_mut(facing_key(e)) {
        Some(Tag::Text(s)) => *s = FACING[PAINTING[turned]].into(),
        Some(n) => set_whole(n, if painting { turned } else { PAINTING[turned] } as i64),
        None => {}
    }
    if t != Transform::Rotate && e.has("ItemRotation") {
        let turned = (8 - e.int("ItemRotation", 0) % 8) % 8;
        if let Some(n) = e.get_mut("ItemRotation") {
            set_whole(n, turned.into());
        }
    }
    Ok(())
}
fn mirror_pose(e: &mut Tag) -> Result {
    let Some(pose) = e.get("Pose") else { return Ok(()) };
    let mut reflected = pose.clone();
    let pairs = [
        ("Head", "Head"),
        ("Body", "Body"),
        ("LeftArm", "RightArm"),
        ("LeftLeg", "RightLeg"),
        ("RightArm", "LeftArm"),
        ("RightLeg", "LeftLeg"),
    ];
    for (from, to) in pairs {
        match pose.get(from) {
            None => drop(reflected.remove(to)),
            Some(Tag::List(l)) if matches!(l.items[..], [Tag::Float(_), Tag::Float(_), Tag::Float(_)]) => {
                let mut angles = l.clone();
                for i in [1, 2] {
                    if let Tag::Float(a) = &mut angles.items[i] {
                        *a = -*a;
                    }
                }
                reflected.set(to, angles);
            }
            Some(_) => return unsupported(e, "unknown armor stand pose"),
        }
    }
    e.set("Pose", reflected);
    Ok(())
}
/// What is left after the nearest multiple of `b`, with the sign of `a` when that is zero.
fn remainder(a: f64, b: f64) -> f64 {
    let left = a - b * (a / b).round_ties_even();
    if left == 0.0 { 0f64.copysign(a) } else { left }
}
fn transform_entity(e: &mut Tag, size: Pos, t: Transform) -> Result {
    let mirrored = t != Transform::Rotate;
    if mirrored && kind(e).ends_with("_display") {
        return unsupported(e, "mirroring a display can reverse its local axes");
    }
    if mirrored && kind(e) == "painting" {
        return unsupported(e, "mirror depends on painting width");
    }
    if let Some(p) = anchor(e) {
        set_anchor(e, transformed_position(p, size, t));
    } else if attached(e) {
        return unsupported(e, "invalid attachment");
    }
    for key in [position_key(e), "Motion"] {
        if !e.has(key) {
            continue;
        }
        let Some(v) = vector(e.get(key)) else { return unsupported(e, &format!("invalid {key}")) };
        let extent = if key == "Motion" { DVec3::ZERO } else { size.as_dvec3() };
        let turned = match t {
            Transform::Rotate => DVec3::new(extent.z - v.z, v.y, v.x),
            Transform::MirrorX => DVec3::new(extent.x - v.x, v.y, v.z),
            Transform::MirrorZ => DVec3::new(v.x, v.y, extent.z - v.z),
        };
        e.set(key, vector_tag(turned));
    }
    if !e.has("Rotation") {
        e.set("Rotation", Tag::list(vec![0f32.into(), 0f32.into()]));
    }
    match e.get_mut("Rotation").and_then(Tag::items_mut).map(Vec::as_mut_slice) {
        Some([Tag::Float(yaw), Tag::Float(_)]) if yaw.is_finite() => {
            let turned = match t {
                Transform::Rotate => *yaw + 90.0,
                Transform::MirrorX => -*yaw,
                Transform::MirrorZ => 180.0 - *yaw,
            };
            *yaw = remainder(turned.into(), 360.0) as f32;
        }
        _ => return unsupported(e, "invalid Rotation"),
    }
    if e.has("Facing") || e.has("facing") {
        turn_facing(e, t)?;
    }
    if mirrored && kind(e) == "armor_stand" {
        mirror_pose(e)?;
    }
    match e.get_mut("Passengers").and_then(Tag::items_mut) {
        Some(children) => children.iter_mut().try_for_each(|c| transform_entity(c, size, t)),
        None => Ok(()),
    }
}

pub fn entity_inside(e: &Tag, area: Area) -> bool {
    if let Some(p) = anchor(e) {
        return area.has(p);
    }
    entity_position(e)
        .is_some_and(|v| v.cmpge(area.lo.as_dvec3()).all() && v.cmplt(area.hi.as_dvec3() + 1.0).all())
}
pub fn shifted_entity(e: &Tag, by: Pos) -> Result<Tag> {
    let mut e = e.clone();
    if by == Pos::ZERO {
        return Ok(e);
    }
    for key in ["Pos", "pos"] {
        if e.has(key) {
            let Some(v) = vector(e.get(key)) else { return unsupported(&e, "invalid position") };
            e.set(key, vector_tag(v + by.as_dvec3()));
        }
    }
    if let Some(p) = anchor(&e) {
        set_anchor(&mut e, p + by);
    } else if attached(&e) {
        return unsupported(&e, "invalid attachment");
    }
    if let Some(children) = e.get_mut("Passengers").and_then(Tag::items_mut) {
        for child in children {
            *child = shifted_entity(child, by)?;
        }
    }
    Ok(e)
}
/// Objects inside the area, relative to its lower corner.
pub fn capture_entities(w: &World, area: Area) -> Result<Vec<Tag>> {
    w.entities.iter().filter(|e| entity_inside(e, area)).map(|e| shifted_entity(e, -area.lo)).collect()
}
pub fn remove_entities(w: &mut World, area: Area) {
    if w.entities.iter().any(|e| entity_inside(e, area)) {
        w.entities_mut().retain(|e| !entity_inside(e, area));
    }
}
/// Add objects at an origin. Duplicates get an identity of their own.
pub fn stamp_entities(w: &mut World, entities: &[Tag], origin: Pos, duplicate: bool) -> Result {
    if entities.is_empty() {
        return Ok(());
    }
    let world = Area::new(Pos::splat(-crate::LIMIT), Pos::splat(crate::LIMIT));
    let mut added = Vec::with_capacity(entities.len());
    for e in entities {
        check_entity(e)?;
        let mut copy = shifted_entity(e, origin)?;
        if !entity_inside(&copy, world) {
            return unsupported(e, "destination outside the coordinate limits");
        }
        if duplicate {
            renew_identity(&mut copy)?;
        }
        added.push(copy);
    }
    w.entities_mut().extend(added);
    Ok(())
}
pub fn transform_entities(entities: &[Tag], size: Pos, t: Transform) -> Result<Vec<Tag>> {
    let extent = if t == Transform::Rotate { size.zyx() } else { size };
    let turn = |e: &Tag| {
        let mut e = e.clone();
        check_entity(&e)?;
        transform_entity(&mut e, size, t)?;
        // A pivot exactly on the lower face can land on the excluded upper face.
        // Never let the next copy or turn silently leave it behind.
        if !entity_inside(&e, Area::new(Pos::ZERO, extent - 1)) {
            return unsupported(&e, "pivot would leave the selection. Include a one-block margin");
        }
        Ok(e)
    };
    entities.iter().map(turn).collect()
}
trait Zyx {
    fn zyx(self) -> Self;
}
impl Zyx for Pos {
    fn zyx(self) -> Self {
        Self::new(self.z, self.y, self.x)
    }
}

pub fn entity_cell(e: &Tag) -> Option<Pos> {
    if let Some(p) = anchor(e) {
        return Some(p).filter(|p| legal(*p));
    }
    let v = entity_position(e)?.floor();
    v.abs().cmple(DVec3::splat(crate::LIMIT.into())).all().then(|| v.as_ivec3())
}
/// The way a hanging object faces, or zero.
pub fn entity_normal(e: &Tag) -> Pos {
    if let Some(d) = facing(e) {
        return NORMALS[d];
    }
    if e.has("Facing") || e.has("facing") {
        return Pos::ZERO;
    }
    // What Java 26.3 assumes when the direction is missing.
    match kind(e) {
        "painting" => NORMALS[3],
        "item_frame" | "glow_item_frame" => NORMALS[0],
        _ => Pos::ZERO,
    }
}
/// Width and height in blocks of a painting from the 26.3 registry.
pub fn painting_size(variant: &str) -> (i32, i32) {
    match variant.strip_prefix("minecraft:").unwrap_or(variant) {
        "graham" | "prairie_ride" | "wanderer" => (1, 2),
        "courbet" | "creebet" | "pool" | "sea" | "sunset" => (2, 1),
        "baroque" | "bust" | "earth" | "fire" | "humble" | "match" | "skull_and_roses" | "stage" | "void"
        | "water" | "wind" | "wither" => (2, 2),
        "bouquet" | "cavebird" | "cotan" | "dennis" | "endboss" | "fern" | "owlemons" | "sunflowers"
        | "tides" => (3, 3),
        "backyard" | "pond" => (3, 4),
        "changing" | "fighters" | "finding" | "lowmist" | "passage" => (4, 2),
        "donkey_kong" | "skeleton" => (4, 3),
        "burning_skull" | "orb" | "pigscene" | "pointer" | "unpacked" => (4, 4),
        _ => (1, 1),
    }
}
/// The cells an object covers. Invalid when it has no usable position.
pub fn entity_footprint(e: &Tag) -> Area {
    let Some(p) = entity_cell(e) else { return Area::EMPTY };
    match kind(e) {
        "armor_stand" if e.int("Small", 0) == 0 && e.int("Marker", 0) == 0 => Area::new(p, p + DIRS[2]),
        "painting" => {
            // The attachment cell sits half a block toward the lower edge for even sizes.
            let (w, h) = painting_size(e.text("variant"));
            let n = entity_normal(e);
            let side = Pos::new(n.z, 0, -n.x);
            let lo = p - side * ((w - 1) / 2) - DIRS[2] * ((h - 1) / 2);
            Area::new(lo, lo + side * (w - 1) + DIRS[2] * (h - 1))
        }
        _ => Area::at(p),
    }
}
/// The block that holds an object up, if it needs one.
pub fn entity_support(e: &Tag) -> Option<Pos> {
    let p = entity_cell(e)?;
    match kind(e) {
        "armor_stand" if e.int("Marker", 0) == 0 && e.int("NoGravity", 0) == 0 => Some(p + DIRS[3]),
        "painting" => Some(p - entity_normal(e)).filter(|q| *q != p),
        "item_frame" | "glow_item_frame" if e.int("Fixed", 0) == 0 => {
            Some(p - entity_normal(e)).filter(|q| *q != p)
        }
        _ => None,
    }
}
pub fn entity_bounds(entities: &[Tag]) -> Area {
    let mut result = Area::EMPTY;
    for e in entities {
        if let Some(p) = entity_cell(e) {
            result.add(p);
        }
        result.include(entity_bounds(e.list_of("Passengers")));
    }
    result
}
/// Everything a delivery holds: blocks, cleared regions and objects.
pub fn delivery_bounds(w: &World) -> Area {
    let mut b = w.bounds();
    b.include(w.intent.bounds());
    b.include(entity_bounds(&w.entities));
    b
}

/// What the edit in progress would destroy.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DetailLoss {
    pub cells: Vec<Pos>,
    /// Index of each removed object before the edit.
    pub removed: Vec<usize>,
    pub reason: String,
}
impl DetailLoss {
    pub fn count(&self) -> usize {
        self.cells.len() + self.removed.len()
    }
}
fn preserves_tile(w: &World, p: Pos, from: Id, old: &Tag) -> bool {
    let Some(now) = w.tile(p) else { return false };
    if **now == *old && w.get(p) == from {
        return true;
    }
    let Some(mut expected) = compatible_tile(from, w.get(p), Some(old)) else { return false };
    // Formats may leave out or rewrite the position stored in the data.
    let mut actual = Tag::clone(now);
    for key in ["x", "y", "z"] {
        actual.remove(key);
        expected.remove(key);
    }
    actual == expected
}
/// Contents and attachments that the active edit would lose, apart from those it moved.
pub fn detail_loss(w: &World, transferred: Option<Area>) -> DetailLoss {
    let mut out = DetailLoss::default();
    let Some(edit) = &w.active else { return out };
    let transferred = transferred.or(edit.transferred);
    let moved = |p| transferred.is_some_and(|t| t.has(p));
    let mut seen = Set::default();
    let mut protect = |p, cells: &mut Vec<Pos>| {
        if seen.insert(p) {
            cells.push(p);
        }
    };
    let tiles = edit.changes.iter().filter_map(|(key, chunk)| Some((*key, chunk.as_ref()?)));
    let mut tiles: Vec<_> = tiles
        .flat_map(|(key, c)| c.tiles.iter().map(move |(i, t)| (key * 16 + local(*i as usize), c, *i, t)))
        .collect();
    tiles.sort_unstable_by_key(|(p, ..)| reading_order(*p));
    for (p, before, i, tile) in tiles {
        if !moved(p) && data_bearing(tile) && !preserves_tile(w, p, before.at(i as usize), tile) {
            protect(p, &mut out.cells);
        }
    }
    let mut reasons = Vec::new();
    if !out.cells.is_empty() {
        reasons.push("discard block data such as text or inventory");
    }
    // Compare as a multiset. Some objects arrive without an identity, and several
    // can share a cell.
    let bytes = |e: &Tag| crate::nbt::encode(e).unwrap_or_default();
    let changed = !Arc::ptr_eq(&edit.entities, &w.entities) && edit.entities != w.entities;
    let mut remaining: FxHashMap<Vec<u8>, i32> = FxHashMap::default();
    if changed && !edit.entities.is_empty() {
        w.entities.iter().for_each(|e| *remaining.entry(bytes(e)).or_default() += 1);
    }
    let mut stranded = false;
    for (index, e) in edit.entities.iter().enumerate() {
        let transfers = transferred.is_some_and(|t| entity_inside(e, t));
        if changed {
            let left = remaining.entry(bytes(e)).or_default();
            *left -= 1;
            if *left < 0 && !transfers {
                out.removed.push(index);
            }
        }
        let (false, Some(cell)) = (transfers, entity_cell(e)) else { continue };
        let mut check = |p: Pos, support: bool| {
            let Some(before) = edit.changes.get(&section(p)) else { return };
            let old = before.as_ref().map_or(Id::AIR, |c| c.at(offset(p)));
            let now = w.get(p);
            if if support { !old.is_air() && now.is_air() } else { old.is_air() && !now.is_air() } {
                stranded = true;
                protect(p, &mut out.cells);
            }
        };
        let support = entity_support(e);
        let stand = kind(e) == "armor_stand";
        if (stand && e.int("Marker", 0) == 0) || support.is_some() {
            for p in entity_footprint(e).cells() {
                check(p, false);
                if let Some(s) = support.filter(|_| !stand || p == cell) {
                    check(s + (p - cell), true);
                }
            }
        }
    }
    if !out.removed.is_empty() {
        reasons.push("remove entities");
    }
    if stranded {
        reasons.push("obstruct an entity or remove its support");
    }
    out.reason = reasons.join(" or ");
    out
}
/// Put back the cells and objects that would be lost, and keep the rest of the edit.
pub fn skip_detail_loss(w: &mut World, loss: &DetailLoss) -> Result {
    let Some(edit) = &w.active else { return Ok(()) };
    let entities = edit.entities.clone();
    let mut restore = Vec::with_capacity(loss.cells.len());
    for p in &loss.cells {
        let old = edit.changes.get(&section(*p)).and_then(Option::as_ref);
        let i = offset(*p);
        let tile = old.and_then(|c| c.tiles.get(&(i as u16))).cloned();
        restore.push((*p, old.map_or(Id::AIR, |c| c.at(i)), tile));
    }
    for (p, id, tile) in restore {
        w.put_with(p, id, tile)?;
    }
    // A replacement may carry the removed object's identity. Restore the complete
    // set so identities and attachments stay as they were.
    if !loss.removed.is_empty() {
        w.entities = entities;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block;

    fn frame(facing: i8) -> Tag {
        Tag::map([
            ("id", "minecraft:item_frame".into()),
            ("Pos", vector_tag(DVec3::new(1.5, 2.5, 0.03))),
            ("block_pos", Tag::Ints(vec![1, 2, 0])),
            ("Facing", Tag::Byte(facing)),
            ("Rotation", Tag::list(vec![180f32.into(), 0f32.into()])),
        ])
    }

    #[test]
    fn four_turns_return_an_object() {
        let size = Pos::new(3, 4, 2);
        let mut objects = vec![frame(3)];
        for step in 0..4 {
            let s = if step % 2 == 0 { size } else { size.zyx() };
            objects = transform_entities(&objects, s, Transform::Rotate).unwrap();
        }
        assert_eq!(anchor(&objects[0]), Some(Pos::new(1, 2, 0)));
        assert_eq!(facing(&objects[0]), Some(3));
        assert_eq!(entity_support(&frame(3)), Some(Pos::new(1, 2, -1)));
    }
    #[test]
    fn a_piston_head_is_no_skull() {
        let owner = Tag::map([("id", "minecraft:skull".into()), ("profile", "Alex".into())]);
        let [skull, head, piston] = ["skeleton_skull", "player_head", "piston_head"].map(block);
        assert_eq!(compatible_tile(skull, head, Some(&owner)).as_ref(), Some(&owner));
        assert_eq!(compatible_tile(skull, piston, Some(&owner)), None);
        assert_eq!(compatible_tile(piston, head, Some(&owner)), None);
    }
    #[test]
    fn copies_get_their_own_identity() {
        let mut stand = Tag::map([
            ("id", "minecraft:armor_stand".into()),
            ("Pos", vector_tag(DVec3::splat(0.5))),
            ("UUID", Tag::Ints(vec![1, 2, 3, 4])),
        ]);
        let mut w = World::default();
        stamp_entities(&mut w, &[stand.clone()], Pos::X, true).unwrap();
        assert_ne!(w.entities[0].get("UUID"), stand.get("UUID"));
        assert_eq!(entity_footprint(&w.entities[0]).size(), Pos::new(1, 2, 1));
        stand.set("Leash", 1);
        let refused = stamp_entities(&mut w, &[stand], Pos::X, true).unwrap_err().0;
        assert!(refused.contains("external reference Leash") && w.entities.len() == 1);
    }
    #[test]
    fn losing_contents_is_noticed_and_reversible() {
        let mut w = World::default();
        let item = Tag::map([("Slot", Tag::Byte(3)), ("id", "minecraft:bread".into())]);
        let full = Arc::new(Tag::map([("id", "minecraft:chest".into()), ("Items", Tag::list(vec![item]))]));
        w.put_with(Pos::ZERO, block("chest"), Some(full.clone())).unwrap();
        assert_eq!(storage_slots(&full, 27).unwrap(), BTreeMap::from([(3, 0)]));
        w.begin("Barrel");
        let barrel = compatible_tile(block("chest"), block("barrel"), Some(&full)).map(Arc::new);
        w.put_with(Pos::ZERO, block("barrel"), barrel).unwrap();
        assert_eq!(detail_loss(&w, None).count(), 0, "a barrel keeps the bread");
        w.put(Pos::ZERO, block("stone")).unwrap();
        w.put(Pos::X, block("stone")).unwrap();
        let loss = detail_loss(&w, None);
        assert_eq!((loss.count(), loss.reason.as_str()), (1, "discard block data such as text or inventory"));
        skip_detail_loss(&mut w, &loss).unwrap();
        w.commit();
        assert_eq!((w.get(Pos::ZERO), w.tile(Pos::ZERO)), (block("chest"), Some(&full)));
        assert_eq!(w.get(Pos::X), block("stone"));
    }
}
