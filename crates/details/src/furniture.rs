//! Frames, paintings, armor stands and displays: making them, their forms, and
//! where they fit.

use crate::items::{item_id, shown, stack};
use glam::DVec3;
use std::sync::Arc;
use strata_core::block::{Props, registry, state};
use strata_core::objects::{
    entity_cell, entity_footprint, entity_normal, entity_position, entity_support, kind, shifted_entity,
    transform_entities,
};
use strata_core::support::name_problem;
use strata_core::survey::{Survey, site_block};
use strata_core::{
    Area, DIRS, Id, LIMIT, Pos, Result, Tag, Transform, World, coords, fail, legal, try_block,
};

/// The objects that have a form. The order is that of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    ArmorStand,
    BlockDisplay,
    ItemDisplay,
    TextDisplay,
    ItemFrame,
    GlowItemFrame,
    Painting,
}
impl Kind {
    pub const ALL: [Self; 7] = [
        Self::ArmorStand,
        Self::BlockDisplay,
        Self::ItemDisplay,
        Self::TextDisplay,
        Self::ItemFrame,
        Self::GlowItemFrame,
        Self::Painting,
    ];
    /// "armor_stand"
    pub fn name(self) -> &'static str {
        match self {
            Self::ArmorStand => "armor_stand",
            Self::BlockDisplay => "block_display",
            Self::ItemDisplay => "item_display",
            Self::TextDisplay => "text_display",
            Self::ItemFrame => "item_frame",
            Self::GlowItemFrame => "glow_item_frame",
            Self::Painting => "painting",
        }
    }
    /// "armor stand"
    pub fn label(self) -> String {
        self.name().replace('_', " ")
    }
    /// None for objects that Strata keeps and moves but has no form for.
    pub fn of(object: &Tag) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == kind(object))
    }
    /// Hangs on a wall and is placed by whole cells.
    pub fn hangs(self) -> bool {
        matches!(self, Self::ItemFrame | Self::GlowItemFrame | Self::Painting)
    }
}

fn floats(values: &[f32]) -> Tag {
    Tag::list(values.iter().map(|v| Tag::Float(*v)).collect())
}
/// Exactly `N` floats.
fn read_floats<const N: usize>(tag: Option<&Tag>) -> Option<[f32; N]> {
    let items: &[Tag; N] = tag?.items().try_into().ok()?;
    let mut out = [0.0; N];
    for (v, item) in out.iter_mut().zip(items) {
        let Tag::Float(n) = item else { return None };
        *v = *n;
    }
    Some(out)
}
fn doubles(v: DVec3) -> Tag {
    Tag::list(v.to_array().map(Tag::Double).to_vec())
}
fn position_key(object: &Tag) -> &'static str {
    if object.has("Pos") { "Pos" } else { "pos" }
}
/// An angle in degrees between -180 and 180.
pub fn turn_degrees(angle: f64) -> f64 {
    angle - 360.0 * (angle / 360.0).round_ties_even()
}

pub const POSITION_NOTE: &str = "Position is measured in blocks. Yaw 0 faces south, 90 faces west. Verify poses, \
    collisions and resource-pack models in Minecraft.";
pub const HANGING_NOTE: &str = "Position is the empty cell in front of the backing wall.";

/// Refuse objects that are tied to others or stored in a way the forms do not know.
fn check_common(object: &Tag) -> Result<(DVec3, [f32; 2])> {
    if ["Passengers", "Leash", "leash"].iter().any(|k| object.has(k)) {
        fail!("This entity is linked to other objects. Edit the whole group with selection tools.");
    }
    let position = entity_position(object).filter(|_| !(object.has("Pos") && object.has("pos")));
    let rotation = match object.get("Rotation") {
        None => Some([0.0, 0.0]),
        some => read_floats(some),
    };
    let (Some(position), Some(rotation)) = (position, rotation.filter(|r| r[0].is_finite())) else {
        fail!("This object has an unsupported position or rotation format.");
    };
    Ok((position, rotation))
}

/// Where a free object stands and which way it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// In blocks.
    pub position: DVec3,
    /// In degrees, 0 to the south and 90 to the west.
    pub yaw: f64,
}
impl Placement {
    fn read(object: &Tag) -> Result<Self> {
        let (position, rotation) = check_common(object)?;
        Ok(Self { position, yaw: turn_degrees(rotation[0].into()) })
    }
    /// Leaves numbers that did not change exactly as they were stored.
    fn write(&self, object: &mut Tag) -> Result {
        let before = Self::read(object)?;
        let whole = DVec3::splat(LIMIT.into());
        if !self.position.is_finite() || self.position.abs().cmpgt(whole).any() {
            fail!("The object is outside the project.");
        }
        // Stored with half the digits, where a very large number becomes endless.
        if !(self.yaw as f32).is_finite() {
            fail!("Choose a yaw between -360 and 360.");
        }
        let moved = (self.position - before.position).abs().cmpgt(DVec3::splat(0.00005));
        let position = DVec3::select(moved, self.position, before.position);
        object.set(position_key(object), doubles(position));
        let mut rotation = read_floats::<2>(object.get("Rotation")).unwrap_or_default();
        if self.yaw != before.yaw {
            rotation[0] = self.yaw as f32;
        }
        object.set("Rotation", floats(&rotation));
        Ok(())
    }
}

/// The four ways a frame or painting can face, in the order of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Faces {
    #[default]
    South,
    West,
    North,
    East,
}
impl Faces {
    pub const ALL: [Self; 4] = [Self::South, Self::West, Self::North, Self::East];
    pub fn label(self) -> &'static str {
        ["South (+Z)", "West (−X)", "North (−Z)", "East (+X)"][self as usize]
    }
    pub fn normal(self) -> Pos {
        [DIRS[4], DIRS[1], DIRS[5], DIRS[0]][self as usize]
    }
    pub fn from_normal(normal: Pos) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.normal() == normal)
    }
}
fn read_hanging(object: &Tag, known: bool) -> Result<(Pos, Faces)> {
    check_common(object)?;
    let cell = entity_cell(object).filter(|_| known && entity_footprint(object).volume() == 1.0);
    let Some(cell) = cell else {
        fail!("Use a selection to move this imported hanging. Its variant and data are protected.");
    };
    let Some(faces) = Faces::from_normal(entity_normal(object)) else {
        fail!("Use selection tools to move a floor or ceiling frame.");
    };
    Ok((cell, faces))
}
/// The object at its wall, without any of the ways its facing may have been stored.
fn write_hanging(object: &Tag, cell: Pos, faces: Faces) -> Tag {
    let mut next = object.clone();
    for key in ["TileX", "TileY", "TileZ", "facing", "Facing"] {
        next.remove(key);
    }
    let center = cell.as_dvec3() + 0.5 - 0.46875 * faces.normal().as_dvec3();
    next.set("block_pos", Tag::Ints(cell.to_array().to_vec()))
        .set(position_key(object), doubles(center))
        .set("Rotation", floats(&[90.0 * faces as i32 as f32, 0.0]));
    next
}

/// An item frame or glow item frame on a wall.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameForm {
    /// The empty cell in front of the wall.
    pub cell: Pos,
    pub faces: Faces,
    /// Empty for an empty frame.
    pub item: String,
    /// Eighths of a turn, 0 to 7.
    pub turn: i32,
}
impl FrameForm {
    pub fn from_tag(object: &Tag) -> Result<Self> {
        let (cell, faces) = read_hanging(object, true)?;
        let item = object.get("Item").map_or("", |i| i.text("id"));
        let turn = object.int("ItemRotation", 0).rem_euclid(8);
        Ok(Self { cell, faces, item: shown(item).to_owned(), turn })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        read_hanging(original, true)?;
        let mut next = write_hanging(original, self.cell, self.faces);
        next.set("Facing", [3i8, 4, 2, 5][self.faces as usize])
            .set("ItemRotation", self.turn.clamp(0, 7) as i8);
        write_item(&mut next, "Item", &self.item)?;
        Ok(next)
    }
}
/// Put one item into a field. The same item keeps its custom data.
fn write_item(object: &mut Tag, key: &str, item: &str) -> Result {
    let old = object.get(key).map_or("", |t| t.text("id"));
    if item_id(old) == item_id(item) {
        return Ok(());
    }
    match stack(None, item, 1)? {
        Some(item) => drop(object.set(key, item)),
        None => drop(object.remove(key)),
    }
    Ok(())
}

/// Paintings of one block, which have a form. Larger ones move with a selection.
pub const PAINTINGS: [&str; 8] =
    ["alban", "aztec", "aztec2", "bomb", "kebab", "meditative", "plant", "wasteland"];

#[derive(Clone, Debug, PartialEq)]
pub struct PaintingForm {
    /// The empty cell in front of the wall.
    pub cell: Pos,
    pub faces: Faces,
    /// One of `PAINTINGS`.
    pub variant: String,
}
impl PaintingForm {
    pub fn from_tag(object: &Tag) -> Result<Self> {
        let variant = shown(object.text("variant"));
        let (cell, faces) = read_hanging(object, PAINTINGS.contains(&variant))?;
        Ok(Self { cell, faces, variant: variant.to_owned() })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        Self::from_tag(original)?;
        if !PAINTINGS.contains(&self.variant.as_str()) {
            fail!("Choose a painting from the list.");
        }
        let mut next = write_hanging(original, self.cell, self.faces);
        next.set("facing", self.faces as i8).set("variant", format!("minecraft:{}", self.variant));
        Ok(next)
    }
}

/// The joints of an armor stand and the angles they rest at when nothing is stored.
pub const LIMBS: [(&str, [f32; 3]); 6] = [
    ("Head", [0.0, 0.0, 0.0]),
    ("Body", [0.0, 0.0, 0.0]),
    ("LeftArm", [-10.0, 0.0, -10.0]),
    ("RightArm", [-15.0, 0.0, 10.0]),
    ("LeftLeg", [-1.0, 0.0, -1.0]),
    ("RightLeg", [1.0, 0.0, 1.0]),
];
#[derive(Clone, Debug, PartialEq)]
pub struct StandForm {
    pub placement: Placement,
    pub head: String,
    pub hand: String,
    pub arms: bool,
    pub small: bool,
    pub plate: bool,
    /// Degrees around x, y and z for each of `LIMBS`.
    pub pose: [[f32; 3]; 6],
}
impl StandForm {
    pub fn from_tag(object: &Tag) -> Result<Self> {
        let placement = Placement::read(object)?;
        let equipment = object.get("equipment");
        let unknown = equipment.is_some_and(|t| t.fields().is_none());
        if object.has("ArmorItems") || object.has("HandItems") || unknown {
            fail!("This stand uses legacy equipment slots. Its contents are protected.");
        }
        let stored = object.get("Pose");
        let mut pose = LIMBS.map(|(_, rest)| rest);
        for (angles, (limb, _)) in pose.iter_mut().zip(LIMBS) {
            let Some(tag) = stored.and_then(|p| p.get(limb)) else { continue };
            let Some(known) = read_floats(Some(tag)).filter(|angles| angles.iter().all(|a| a.is_finite()))
            else {
                fail!("This imported pose has an unknown format.");
            };
            *angles = known;
        }
        if stored.is_some_and(|p| p.fields().is_none()) {
            fail!("This imported pose has an unknown format.");
        }
        let item = |slot| shown(equipment.and_then(|e| e.get(slot)).map_or("", |i| i.text("id"))).to_owned();
        Ok(Self {
            placement,
            head: item("head"),
            hand: item("mainhand"),
            arms: object.int("ShowArms", 0) != 0,
            small: object.int("Small", 0) != 0,
            plate: object.int("NoBasePlate", 0) == 0,
            pose,
        })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        let before = Self::from_tag(original)?;
        let mut next = original.clone();
        self.placement.write(&mut next)?;
        next.set("Small", self.small).set("ShowArms", self.arms).set("NoBasePlate", !self.plate);
        for (i, (limb, _)) in LIMBS.into_iter().enumerate().filter(|(i, _)| self.pose[*i] != before.pose[*i])
        {
            if self.pose[i].iter().any(|a| !a.is_finite()) {
                fail!("Choose angles between -360 and 360.");
            }
            let mut pose = next.remove("Pose").unwrap_or_default();
            pose.set(limb, floats(&self.pose[i]));
            next.set("Pose", pose);
        }
        for (slot, item, old) in [("head", &self.head, &before.head), ("mainhand", &self.hand, &before.hand)]
        {
            if item_id(item) != item_id(old) {
                let mut equipment = next.remove("equipment").unwrap_or_default();
                write_item(&mut equipment, slot, item)?;
                next.set("equipment", equipment);
            }
        }
        Ok(next)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shown {
    /// "oak_stairs[facing=west]"
    Block(String),
    Item(String),
    Text(String),
}
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayForm {
    pub placement: Placement,
    /// None when the stored scale differs between axes or belongs to a matrix.
    pub scale: Option<f32>,
    pub shown: Shown,
}
pub const SCALE: std::ops::RangeInclusive<f32> = 0.05..=16.0;
pub const SCALE_NOTE: &str = "Existing display scale and local transforms are preserved.";

impl DisplayForm {
    pub fn from_tag(object: &Tag) -> Result<Self> {
        let placement = Placement::read(object)?;
        let shown = match Kind::of(object) {
            Some(Kind::BlockDisplay) => Shown::Block(shown(&stored_state(object)).to_owned()),
            Some(Kind::ItemDisplay) => {
                Shown::Item(shown(object.get("item").map_or("", |i| i.text("id"))).to_owned())
            }
            _ => match object.get("text") {
                None => Shown::Text(String::new()),
                Some(Tag::Text(text)) => Shown::Text(text.clone()),
                Some(_) => fail!("Formatted display text is protected."),
            },
        };
        Ok(Self { placement, scale: uniform_scale(object), shown })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        let before = Self::from_tag(original)?;
        let mut next = original.clone();
        self.placement.write(&mut next)?;
        match &self.shown {
            Shown::Block(name) => {
                let name = item_id(name);
                if name.is_empty() || name != stored_state(original) {
                    let like = original.get("block_state").is_some_and(new_layout);
                    next.set("block_state", visible_state(&name, like)?);
                }
            }
            Shown::Item(item) => {
                if item.trim().is_empty() {
                    fail!("Choose an item.");
                }
                write_item(&mut next, "item", item)?;
            }
            Shown::Text(text) => {
                if text.trim().is_empty() {
                    fail!("Enter display text.");
                }
                next.set("text", text.as_str());
            }
        }
        if let (Some(old), Some(new)) = (before.scale, self.scale)
            && old != new
        {
            if !new.is_finite() {
                fail!("Choose a scale between 0.05 and 16.");
            }
            let new = new.clamp(*SCALE.start(), *SCALE.end());
            let mut transformation = next.remove("transformation").unwrap_or_default();
            let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.0001);
            // Keep an offset that somebody chose. Only the usual one follows the size.
            let usual = rest_offset(&self.shown, old);
            if read_floats(transformation.get("translation")).is_some_and(|t| near(t, usual)) {
                transformation.set("translation", floats(&rest_offset(&self.shown, new)));
            }
            transformation.set("scale", floats(&[new; 3]));
            next.set("transformation", transformation);
        }
        Ok(next)
    }
}
/// Centers a block over its position, and puts an item on it.
fn rest_offset(shown: &Shown, scale: f32) -> [f32; 3] {
    match shown {
        Shown::Block(_) => [-0.5 * scale, 0.0, -0.5 * scale],
        Shown::Item(_) => [0.0, 0.5 * scale, 0.0],
        Shown::Text(_) => [0.0; 3],
    }
}
fn uniform_scale(object: &Tag) -> Option<f32> {
    let [x, y, z] = read_floats(object.get("transformation")?.get("scale"))?;
    (x == y && y == z).then_some(x)
}
/// Java 26.3 stores the block of a display as "id" and "properties", or as just the name
/// of a block in its usual state. Everything before it wrote "Name" and "Properties".
fn new_layout(state: &Tag) -> bool {
    state.as_str().is_some() || state.has("id")
}
/// The full state of a block display, or "" without one.
fn stored_state(object: &Tag) -> String {
    let Some(stored) = object.get("block_state") else { return String::new() };
    let (name, props) = if new_layout(stored) { ("id", "properties") } else { ("Name", "Properties") };
    let name = stored.as_str().unwrap_or_else(|| stored.text(name));
    if name.is_empty() {
        return String::new();
    }
    let props = stored.get(props).and_then(Tag::fields).into_iter().flatten();
    let props: Props = props.map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned())).collect();
    state(name, &props)
}
fn visible_state(name: &str, new_layout: bool) -> Result<Tag> {
    let vanilla = strata_core::block::base(name).strip_prefix("minecraft:");
    if !vanilla.is_some_and(|n| registry().contains_key(n)) {
        fail!("Choose a vanilla block.");
    }
    if let Some(problem) = name_problem(name) {
        fail!("{problem}");
    }
    let id = try_block(name)?;
    if id.is_air() {
        fail!("Choose a visible block.");
    }
    let (name, properties) = if new_layout { ("id", "properties") } else { ("Name", "Properties") };
    let mut tag = Tag::map([(name, id.base().into())]);
    if !id.props().is_empty() {
        let props = id.props().iter().map(|(k, v)| (k.clone(), Tag::Text(v.clone())));
        tag.set(properties, Tag::Map(props.collect()));
    }
    Ok(tag)
}

/// The form for one object.
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectForm {
    Frame(FrameForm),
    Painting(PaintingForm),
    Stand(StandForm),
    Display(DisplayForm),
}
impl ObjectForm {
    pub fn from_tag(object: &Tag) -> Result<Self> {
        Ok(match Kind::of(object) {
            Some(Kind::ItemFrame | Kind::GlowItemFrame) => Self::Frame(FrameForm::from_tag(object)?),
            Some(Kind::Painting) => Self::Painting(PaintingForm::from_tag(object)?),
            Some(Kind::ArmorStand) => Self::Stand(StandForm::from_tag(object)?),
            Some(_) => Self::Display(DisplayForm::from_tag(object)?),
            None => fail!("This object has no form. Move it with selection tools."),
        })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        match self {
            Self::Frame(form) => form.write(original),
            Self::Painting(form) => form.write(original),
            Self::Stand(form) => form.write(original),
            Self::Display(form) => form.write(original),
        }
    }
}

/// A new object with an identity of its own, ready for its form. A hanging one faces
/// along `normal`, or south when that points up or down. `material` is for a block display.
pub fn create(what: Kind, at: Pos, normal: Pos, material: Id) -> Tag {
    let (most, least) = uuid::Uuid::new_v4().as_u64_pair();
    let uuid = [most >> 32, most, least >> 32, least].map(|n| n as u32 as i32);
    let mut object = Tag::map([
        ("id", format!("minecraft:{}", what.name()).into()),
        ("UUID", Tag::Ints(uuid.to_vec())),
        ("Pos", doubles(at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5))),
        ("Rotation", floats(&[0.0, 0.0])),
    ]);
    let faces = Faces::from_normal(normal).unwrap_or_default();
    match what {
        Kind::ArmorStand => {
            object.set("ShowArms", true).set("Small", false).set("NoBasePlate", false);
        }
        Kind::ItemFrame | Kind::GlowItemFrame => {
            object = write_hanging(&object, at, faces);
            object.set("Facing", [3i8, 4, 2, 5][faces as usize]).set("ItemRotation", 0i8);
        }
        Kind::Painting => {
            object = write_hanging(&object, at, faces);
            object.set("facing", faces as i8).set("variant", "minecraft:alban");
        }
        Kind::BlockDisplay | Kind::ItemDisplay | Kind::TextDisplay => {
            let shown = match what {
                Kind::BlockDisplay => Shown::Block(String::new()),
                Kind::ItemDisplay => Shown::Item(String::new()),
                _ => Shown::Text(String::new()),
            };
            let still = floats(&[0.0, 0.0, 0.0, 1.0]);
            let transformation = Tag::map([
                ("scale", floats(&[1.0; 3])),
                ("translation", floats(&rest_offset(&shown, 1.0))),
                ("left_rotation", still.clone()),
                ("right_rotation", still),
            ]);
            object.set("transformation", transformation);
            if what == Kind::ItemDisplay {
                object.set("item_display", "fixed");
            }
            if let (Kind::BlockDisplay, Ok(state)) = (what, visible_state(material.name(), false)) {
                object.set("block_state", state);
            }
        }
    }
    object
}

/// What an object covers and rests on, and why it cannot be there.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Invalid when the object has no usable position.
    pub footprint: Area,
    pub support: Option<Pos>,
    pub problem: Option<String>,
}
/// Look at the cells an object would use. `own` is its place in `World::entities` if it is
/// there already, `clip` the highest visible layer, if there is one.
pub fn spot(w: &World, survey: Option<&Survey>, object: &Tag, own: Option<usize>, clip: Option<i32>) -> Spot {
    let (footprint, support) = (entity_footprint(object), entity_support(object));
    let problem = match entity_cell(object).filter(|_| footprint.valid() && footprint.legal()) {
        None => Some("Move the object inside the project.".to_owned()),
        Some(_) if clip.is_some_and(|y| footprint.hi.y > y) => {
            Some("Raise Clip Y to show the full object.".to_owned())
        }
        Some(cell) => {
            let stand = kind(object) == "armor_stand";
            let empty = |p| site_block(w, survey, p).is_air();
            let blocked = |p: Pos| {
                if survey.is_some_and(|s| s.protects(p)) {
                    return Some(format!("Protected cell at {}", coords(p, ", ")));
                }
                if (support.is_some() || stand) && !empty(p) {
                    return Some(format!("Occupied cell at {}", coords(p, ", ")));
                }
                let backing = support.filter(|_| !stand || p == cell)? + (p - cell);
                empty(backing).then(|| format!("Missing support at {}", coords(backing, ", ")))
            };
            footprint.cells().find_map(blocked).or_else(|| hung_over(w, object, footprint, own))
        }
    };
    Spot { footprint, support, problem }
}
/// Minecraft drops one of two objects that hang on the same piece of wall.
fn hung_over(w: &World, object: &Tag, footprint: Area, own: Option<usize>) -> Option<String> {
    let hangs = |object| Kind::of(object).filter(|k| k.hangs());
    hangs(object)?;
    let normal = entity_normal(object);
    w.entities.iter().enumerate().filter(|(i, _)| Some(*i) != own).find_map(|(_, other)| {
        let kind = hangs(other).filter(|_| entity_normal(other) == normal)?;
        let shared = entity_footprint(other).intersection(footprint);
        shared
            .valid()
            .then(|| format!("Already taken by the {} at {}", kind.label(), coords(shared.lo, ", ")))
    })
}

/// The cells of every object, ready for the pointer. Worked out again only when an
/// object changed.
#[derive(Clone, Debug, Default)]
pub struct Footprints {
    objects: Arc<Vec<Tag>>,
    areas: Vec<Area>,
}
impl Footprints {
    pub fn refresh(&mut self, w: &World) {
        // The kept reference makes every later change use a new list.
        if !Arc::ptr_eq(&self.objects, &w.entities) {
            self.objects = w.entities.clone();
            self.areas = self.objects.iter().map(entity_footprint).collect();
        }
    }
    /// In the order of `World::entities`. Invalid for an object without a usable position.
    pub fn areas(&self) -> &[Area] {
        &self.areas
    }
    /// The object whose cells a ray meets first, if that is nearer than `block`, the
    /// cell that the pointer rests on. Nothing above `clip` counts.
    pub fn pick(&self, origin: DVec3, dir: DVec3, clip: Option<i32>, block: Option<Pos>) -> Option<usize> {
        let dir = DVec3::select(dir.abs().cmplt(DVec3::splat(1e-8)), DVec3::splat(1e-8), dir);
        let distance = |area: Area| {
            let a = (area.lo.as_dvec3() - origin) / dir;
            let b = (area.hi.as_dvec3() + 1.0 - origin) / dir;
            let start = a.min(b).max_element().max(0.0);
            if start <= a.max(b).min_element() { start } else { f64::INFINITY }
        };
        let mut best = (block.map_or(f64::INFINITY, |p| distance(Area::at(p)) + 0.001), None);
        for (i, area) in self.areas.iter().enumerate() {
            if area.valid() && clip.is_none_or(|y| area.lo.y <= y) && distance(*area) < best.0 {
                best = (distance(*area), Some(i));
            }
        }
        best.1
    }
}
/// Whole blocks that a drag moves an object, along the floor through its middle.
/// `press` and `now` are rays from the eye. `across` is the movement on screen as a
/// distance to the right, for a view that is too level to meet the floor.
pub fn drag_along_floor(pivot: DVec3, press: (DVec3, DVec3), now: (DVec3, DVec3), across: DVec3) -> Pos {
    let steep = press.1.y.abs() > 0.04 && now.1.y.abs() > 0.04 && press.1.y * now.1.y > 0.0;
    let meet = |(origin, dir): (DVec3, DVec3)| origin + dir * ((pivot.y - origin.y) / dir.y);
    let by = if steep { meet(now) - meet(press) } else { across };
    if by.is_finite() { by.with_y(0.0).round().as_ivec3() } else { Pos::ZERO }
}
/// The same object some blocks away, with its place inside the cell unchanged.
pub fn moved(object: &Tag, by: Pos) -> Result<Tag> {
    let next = shifted_entity(object, by)?;
    if !entity_cell(&next).is_some_and(legal) {
        fail!("Move the object inside the project.");
    }
    Ok(next)
}
/// A quarter turn clockwise in place, seen from above. Objects on a wall turn to the
/// next wall of the same cell.
pub fn turned(object: &Tag) -> Result<Tag> {
    let Some(cell) = entity_cell(object) else { fail!("Move the object inside the project.") };
    let mut local = shifted_entity(object, -cell)?;
    let key = position_key(object);
    let free = !["block_pos", "TileX", "Passengers"].iter().any(|k| object.has(k));
    let spot = entity_position(&local).filter(|_| free);
    if let Some(spot) = spot {
        // Turn around its own middle, wherever that is in the cell.
        local.set(key, doubles(DVec3::new(0.5, spot.y, 0.5)));
    }
    let mut next = transform_entities(&[local], Pos::ONE, Transform::Rotate)?.remove(0);
    if let Some(spot) = spot {
        next.set(key, doubles(spot));
    }
    shifted_entity(&next, cell)
}
/// The nearest multiple of a step, such as a quarter block or 45 degrees. No step leaves it alone.
pub fn snap(value: f64, step: f64) -> f64 {
    if step > 0.0 { (value / step).round() * step } else { value }
}

/// A few words for a label at the object.
pub fn caption(object: &Tag) -> String {
    let name = |id: &str| id.rsplit(':').next().unwrap_or(id).replace('_', " ");
    match Kind::of(object) {
        Some(Kind::TextDisplay) => object.text("text").to_owned(),
        Some(Kind::ItemDisplay) => name(object.get("item").map_or("", |i| i.text("id"))),
        Some(Kind::BlockDisplay) => name(strata_core::block::base(&stored_state(object))),
        _ => name(object.text("id")),
    }
}
