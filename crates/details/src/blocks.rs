//! What can be written on signs and banners and put into storage blocks.

use crate::items::{shown, stack};
use std::collections::BTreeMap;
use strata_core::objects::{kind, sign_messages, storage_capacity, storage_slots};
use strata_core::{Result, Tag, fail};

/// Dyes with their colors as red, green and blue.
pub const DYES: [(&str, [u8; 3]); 16] = [
    ("white", [0xf9, 0xff, 0xfe]),
    ("orange", [0xf9, 0x80, 0x1d]),
    ("magenta", [0xc7, 0x4e, 0xbd]),
    ("light_blue", [0x3a, 0xb3, 0xda]),
    ("yellow", [0xfe, 0xd8, 0x3d]),
    ("lime", [0x80, 0xc7, 0x1f]),
    ("pink", [0xf3, 0x8b, 0xaa]),
    ("gray", [0x47, 0x4f, 0x52]),
    ("light_gray", [0x9d, 0x9d, 0x97]),
    ("cyan", [0x16, 0x9c, 0x9c]),
    ("purple", [0x89, 0x32, 0xb8]),
    ("blue", [0x3c, 0x44, 0xaa]),
    ("brown", [0x83, 0x54, 0x32]),
    ("green", [0x5e, 0x7c, 0x16]),
    ("red", [0xb0, 0x2e, 0x26]),
    ("black", [0x1d, 0x1d, 0x21]),
];
/// Gray for a name that is not a dye.
pub fn dye(name: &str) -> [u8; 3] {
    DYES.iter().find(|(n, _)| *n == name).map_or([0xa0, 0xa0, 0xa4], |(_, color)| *color)
}

/// Colors for one line of a sign. "Dye" stands for no color of its own.
pub const INKS: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];
pub const SIGN_NOTE: &str =
    "Choose a dye per side or override individual lines. Check widths and glyphs in the target pack.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignLine {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    /// One of `INKS`, or a color such as "#ff8800" that was there. None follows the side's dye.
    pub ink: Option<String>,
}
impl SignLine {
    pub fn plain(text: &str) -> Self {
        Self { text: text.to_owned(), ..Self::default() }
    }
    fn styled(&self) -> bool {
        self.bold || self.italic || self.ink.is_some()
    }
    fn read(line: &Tag) -> Self {
        if let Tag::Text(text) = line {
            return Self::plain(text);
        }
        let ink = Some(line.text("color")).filter(|c| !c.is_empty()).map(str::to_owned);
        Self {
            text: line.text("text").to_owned(),
            bold: line.int("bold", 0) != 0,
            italic: line.int("italic", 0) != 0,
            ink,
        }
    }
}
/// The stored lines of a side, after checking that all of it can be shown.
fn messages<'a>(tag: &'a Tag, key: &str) -> Result<&'a [Tag]> {
    if tag.get(key).is_some_and(|side| side.fields().is_none()) {
        fail!("This sign uses structured, filtered or legacy text. Its original data is protected.");
    }
    Ok(sign_messages(tag, key)?.unwrap_or_default())
}
#[derive(Clone, Debug, PartialEq)]
pub struct SignSide {
    pub lines: [SignLine; 4],
    pub dye: String,
    pub glowing: bool,
}
impl SignSide {
    fn read(tag: &Tag, key: &str) -> Result<Self> {
        let lines = messages(tag, key)?;
        let side = tag.get(key);
        let dye = side.map_or("", |s| s.text("color"));
        Ok(Self {
            lines: std::array::from_fn(|i| lines.get(i).map(SignLine::read).unwrap_or_default()),
            dye: if dye.is_empty() { "black" } else { dye }.to_owned(),
            glowing: side.is_some_and(|s| s.int("has_glowing_text", 0) != 0),
        })
    }
    fn write(&self, tag: &mut Tag, key: &str) -> Result {
        let old = messages(tag, key)?.to_vec();
        let components = old.first().is_some_and(|l| l.kind() == Tag::MAP);
        let lines = if components || self.lines.iter().any(SignLine::styled) {
            // A list holds one kind of value, so one styled line makes all four components.
            let component = |(i, line): (usize, &SignLine)| {
                let mut out = old.get(i).filter(|_| components).cloned().unwrap_or_default();
                out.set("text", line.text.as_str()).set("bold", line.bold).set("italic", line.italic);
                match &line.ink {
                    Some(ink) => drop(out.set("color", ink.as_str())),
                    None => drop(out.remove("color")),
                }
                out
            };
            self.lines.iter().enumerate().map(component).collect()
        } else {
            self.lines.iter().map(|l| l.text.as_str().into()).collect()
        };
        let mut side = tag.remove(key).unwrap_or_default();
        side.set("messages", Tag::list(lines))
            .set("color", self.dye.as_str())
            .set("has_glowing_text", self.glowing);
        tag.set(key, side);
        Ok(())
    }
}
/// Both faces of a sign or hanging sign.
#[derive(Clone, Debug, PartialEq)]
pub struct SignForm {
    pub front: SignSide,
    pub back: SignSide,
    pub waxed: bool,
}
impl SignForm {
    pub fn from_tag(tag: &Tag) -> Result<Self> {
        Ok(Self {
            front: SignSide::read(tag, "front_text")?,
            back: SignSide::read(tag, "back_text")?,
            waxed: tag.int("is_waxed", 0) != 0,
        })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        let mut tag = original.clone();
        self.front.write(&mut tag, "front_text")?;
        self.back.write(&mut tag, "back_text")?;
        tag.set("is_waxed", self.waxed);
        Ok(tag)
    }
}

/// Banner patterns without "minecraft:". "None" comes before them in a menu.
pub const PATTERNS: [&str; 42] = [
    "border",
    "bricks",
    "circle",
    "creeper",
    "cross",
    "curly_border",
    "diagonal_left",
    "diagonal_right",
    "diagonal_up_left",
    "diagonal_up_right",
    "flow",
    "flower",
    "globe",
    "gradient",
    "gradient_up",
    "guster",
    "half_horizontal",
    "half_horizontal_bottom",
    "half_vertical",
    "half_vertical_right",
    "mojang",
    "piglin",
    "rhombus",
    "skull",
    "small_stripes",
    "square_bottom_left",
    "square_bottom_right",
    "square_top_left",
    "square_top_right",
    "straight_cross",
    "stripe_bottom",
    "stripe_center",
    "stripe_downleft",
    "stripe_downright",
    "stripe_left",
    "stripe_middle",
    "stripe_right",
    "stripe_top",
    "triangle_bottom",
    "triangle_top",
    "triangles_bottom",
    "triangles_top",
];
pub const BANNER_NOTE: &str = "Later layers cover earlier layers. Choose None to remove a layer.";
pub const BANNER_NOTE_NO_CLIENT: &str =
    "Install a local Minecraft client to preview the pattern masks. Only the base color is shown.";

#[derive(Clone, Debug, PartialEq)]
pub struct BannerLayer {
    /// One of `PATTERNS`, or None for no layer in this row.
    pub pattern: Option<String>,
    pub dye: String,
}
/// Up to six layers, the lowest first.
#[derive(Clone, Debug, PartialEq)]
pub struct BannerForm {
    pub layers: [BannerLayer; 6],
}
impl BannerForm {
    pub fn from_tag(tag: &Tag) -> Result<Self> {
        let layers = tag.list_of("patterns");
        let listed = matches!(tag.get("patterns"), None | Some(Tag::List(_)));
        if layers.len() > 6 || tag.has("Patterns") || !listed {
            fail!("This banner uses legacy or extended layers. Its original data is protected.");
        }
        let known = |layer: &Tag| {
            PATTERNS.contains(&shown(layer.text("pattern")))
                && DYES.iter().any(|(name, _)| *name == layer.text("color"))
        };
        if !layers.iter().all(known) {
            fail!("This banner uses custom patterns. Its original data is protected.");
        }
        let row = |i: usize| match layers.get(i) {
            Some(layer) => BannerLayer {
                pattern: Some(shown(layer.text("pattern")).to_owned()),
                dye: layer.text("color").to_owned(),
            },
            None => BannerLayer { pattern: None, dye: "white".to_owned() },
        };
        Ok(Self { layers: std::array::from_fn(row) })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        let old = original.list_of("patterns");
        let mut layers = Vec::new();
        for (i, row) in self.layers.iter().enumerate() {
            let Some(pattern) = &row.pattern else { continue };
            if !PATTERNS.contains(&pattern.as_str()) || !DYES.iter().any(|(name, _)| *name == row.dye) {
                fail!("Choose a pattern and a dye from the list for layer {}.", i + 1);
            }
            let mut layer = old.get(i).cloned().unwrap_or_default();
            layer.set("pattern", format!("minecraft:{pattern}")).set("color", row.dye.as_str());
            layers.push(layer);
        }
        let mut tag = original.clone();
        tag.set("patterns", Tag::list(layers));
        Ok(tag)
    }
}

pub const STORAGE_NOTE: &str =
    "Clear the item ID to empty a slot. Replacing an item also replaces its custom components.";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    /// "diamond", a full id from a mod, or empty.
    pub item: String,
    /// 1 to 99.
    pub count: i32,
}
/// Which entry fills each slot, after checking that all of it can be shown.
fn filled_slots(tag: &Tag, capacity: usize) -> Result<BTreeMap<usize, usize>> {
    if !matches!(tag.get("Items"), None | Some(Tag::List(_))) {
        fail!("This container uses a loot table or another storage format. Its original data is protected.");
    }
    storage_slots(tag, capacity)
}
/// Every slot of a chest, hopper or similar, counted from zero as Minecraft does.
#[derive(Clone, Debug, PartialEq)]
pub struct StorageForm {
    pub slots: Vec<Slot>,
}
impl StorageForm {
    pub fn from_tag(tag: &Tag) -> Result<Self> {
        let capacity = storage_capacity(kind(tag));
        if capacity == 0 {
            fail!("This block has an unsupported data type. Its data is protected.");
        }
        let filled = filled_slots(tag, capacity)?;
        let items = tag.list_of("Items");
        let slot = |i: usize| match filled.get(&i).and_then(|index| items.get(*index)) {
            Some(entry) => Slot { item: shown(entry.text("id")).to_owned(), count: entry.int("count", 1) },
            None => Slot { item: String::new(), count: 1 },
        };
        Ok(Self { slots: (0..capacity).map(slot).collect() })
    }
    /// Slots per row and rows, as the game shows them.
    pub fn grid(&self) -> (usize, usize) {
        match self.slots.len() {
            5 => (5, 1),
            9 => (3, 3),
            n => (9, n.div_ceil(9)),
        }
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        let filled = filled_slots(original, self.slots.len())?;
        let old = original.list_of("Items");
        let mut items = Vec::new();
        for (i, slot) in self.slots.iter().enumerate() {
            let before = filled.get(&i).and_then(|index| old.get(*index));
            let Some(mut entry) = stack(before, &slot.item, slot.count)? else { continue };
            if !entry.has("Slot") {
                entry.set("Slot", i as i8);
            }
            items.push(entry);
        }
        let mut tag = original.clone();
        tag.set("Items", Tag::list(items));
        Ok(tag)
    }
}

/// The form for the data of one block.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // Only the one on screen exists.
pub enum BlockForm {
    Sign(SignForm),
    Banner(BannerForm),
    Storage(StorageForm),
}
impl BlockForm {
    /// The `id` in the data decides which form it gets.
    pub fn from_tag(tag: &Tag) -> Result<Self> {
        Ok(match kind(tag) {
            "sign" | "hanging_sign" => Self::Sign(SignForm::from_tag(tag)?),
            "banner" => Self::Banner(BannerForm::from_tag(tag)?),
            _ => Self::Storage(StorageForm::from_tag(tag)?),
        })
    }
    pub fn write(&self, original: &Tag) -> Result<Tag> {
        match self {
            Self::Sign(form) => form.write(original),
            Self::Banner(form) => form.write(original),
            Self::Storage(form) => form.write(original),
        }
    }
}

/// A few words for a label over the block: the first line of a sign, or how much it holds.
pub fn caption(tile: &Tag) -> Option<String> {
    let counted = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if tile.has("patterns") {
        return Some(counted(tile.list_of("patterns").len(), "layer"));
    }
    if tile.has("Items") {
        return Some(counted(tile.list_of("Items").len(), "stack"));
    }
    let lines = tile.get("front_text")?.list_of("messages");
    lines.iter().map(|line| SignLine::read(line).text).find(|text| !text.trim().is_empty())
}
