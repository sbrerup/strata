//! What to do by hand after the blocks stand: sign text, banners, stock and objects.

use strata_core::block::{Props, state};
use strata_core::objects::entity_cell;
use strata_core::{Area, Pos, Result, Tag, World, fail, local};

/// One task at one cell.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Furnishing {
    pub at: Pos,
    /// Sign, Banner, Stock, Check, Object, Equipment or Display item.
    pub category: &'static str,
    pub item: String,
    pub instruction: String,
    pub quantity: i32,
    /// Container slot, or 0 for the front and 1 for the back of a sign, else -1.
    pub index: i32,
    /// Filled in by the phase audit.
    pub phase: Option<usize>,
    pub crew: String,
    pub phase_name: String,
}
impl Furnishing {
    /// "Stock   ·   4 × minecraft:diamond"
    pub fn label(&self) -> String {
        format!("{}   ·   {} × {}", self.category, self.quantity, self.item)
    }
}

/// A number with so many significant digits and no trailing zeros, like C's `%g`.
pub(crate) fn general(v: f64, digits: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan" } else { ["inf", "-inf"][usize::from(v < 0.0)] }.into();
    }
    let scientific = format!("{v:.*e}", digits - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => s.to_owned(),
    };
    if exponent < -4 || exponent >= digits as i32 {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", trim(mantissa), exponent.abs());
    }
    trim(&format!("{v:.*}", (digits as i32 - 1 - exponent).max(0) as usize))
}
fn vector_text(t: &Tag) -> String {
    let number = |v: &Tag| general(v.as_f64().unwrap_or(0.0), 12);
    t.items().iter().map(number).collect::<Vec<_>>().join(", ")
}
/// The words of a text, with a note of the formatting that a plain copy would lose.
fn message(t: &Tag) -> String {
    if let Some(s) = t.as_str() {
        return s.to_owned();
    }
    let mut format = Vec::new();
    for key in ["bold", "italic"] {
        if t.int(key, 0) != 0 {
            format.push(key);
        }
    }
    if !t.text("color").is_empty() {
        format.push(t.text("color"));
    }
    if t.has("extra") || !t.has("text") {
        format.push("rich text · see project");
    }
    if format.is_empty() {
        t.text("text").to_owned()
    } else {
        format!("{} [{}]", t.text("text"), format.join(", "))
    }
}
fn describe_object(e: &Tag) -> String {
    let mut info = Vec::new();
    let vector = |from: Option<&Tag>, key: &str, info: &mut Vec<String>| {
        if let Some(v) = from.and_then(|t| t.get(key)).filter(|v| !v.items().is_empty()) {
            info.push(format!("{key} {}", vector_text(v)));
        }
    };
    for key in ["Pos", "pos", "Rotation"] {
        vector(Some(e), key, &mut info);
    }
    let transform = e.get("transformation");
    for key in ["scale", "translation", "left_rotation", "right_rotation"] {
        vector(transform, key, &mut info);
    }
    if transform.is_some_and(|t| !t.items().is_empty()) {
        info.push("Transform matrix · see project".into());
    }
    info.extend(e.get("text").map(message));
    if let Some(block) = e.get("block_state") {
        let props = block.get("Properties").and_then(Tag::fields).into_iter().flatten();
        let props: Props = props.map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned())).collect();
        info.push(state(block.text("Name"), &props));
    }
    for key in ["variant", "facing", "Facing", "ItemRotation", "item_rotation"] {
        match e.get(key) {
            Some(Tag::Text(s)) => info.push(format!("{key} {s}")),
            Some(v) => info.push(format!("{key} {}", v.as_i64().unwrap_or(0))),
            None => {}
        }
    }
    for (key, v) in e.get("Pose").and_then(Tag::fields).into_iter().flatten() {
        info.push(format!("{key} {}", vector_text(v)));
    }
    for (key, name) in [("Small", "Small"), ("ShowArms", "Show arms")] {
        if e.int(key, 0) != 0 {
            info.push(name.into());
        }
    }
    info.join(" · ")
}

struct Tasks {
    list: Vec<Furnishing>,
    limit: usize,
}
impl Tasks {
    fn add(
        &mut self,
        at: Pos,
        category: &'static str,
        item: &str,
        instruction: String,
        quantity: i32,
        index: i32,
    ) -> Result {
        if self.limit > 0 && self.list.len() >= self.limit {
            fail!("Too many furnishing tasks. Choose a smaller region.");
        }
        let item = item.to_owned();
        self.list.push(Furnishing { at, category, item, instruction, quantity, index, ..Default::default() });
        Ok(())
    }
    fn stock(
        &mut self,
        at: Pos,
        category: &'static str,
        item: Option<&Tag>,
        mut place: String,
        slot: i32,
    ) -> Result {
        let Some(item) = item.filter(|i| !i.text("id").is_empty()) else { return Ok(()) };
        if item.has("components") || item.has("tag") {
            place += " · copy custom components from project";
        }
        self.add(at, category, item.text("id"), place, item.int("count", item.int("Count", 1)), slot)
    }
    fn block(&mut self, at: Pos, name: &str, tile: &Tag) -> Result {
        for (index, (key, side)) in [("front_text", "Front"), ("back_text", "Back")].into_iter().enumerate() {
            let Some(text) = tile.get(key).filter(|t| t.has("messages")) else { continue };
            let line = |(i, t)| format!("{} “{}”", i + 1, message(t));
            let lines: Vec<_> = text.list_of("messages").iter().enumerate().map(line).collect();
            let glowing = if text.int("has_glowing_text", 0) != 0 { " glowing" } else { "" };
            let waxed = if tile.int("is_waxed", 0) != 0 { " waxed" } else { "" };
            let note = format!("{side} {}{glowing}{waxed} · {}", text.text("color"), lines.join("  "));
            self.add(at, "Sign", name, note, 1, index as i32)?;
        }
        let patterns = tile.list_of("patterns");
        if !patterns.is_empty() {
            let layer = |t: &Tag| format!("{} {}", t.text("color"), t.text("pattern"));
            let layers: Vec<_> = patterns.iter().map(layer).collect();
            self.add(at, "Banner", name, layers.join(" → "), 1, -1)?;
        }
        let items = tile.get("Items").or_else(|| tile.get("items")).map_or(&[][..], Tag::items);
        for item in items {
            let slot = item.int("Slot", item.int("slot", 0));
            self.stock(at, "Stock", Some(item), format!("{name} · slot {slot}"), slot)?;
        }
        if tile.has("LootTable") || tile.has("loot_table") {
            self.add(at, "Check", name, "Loot table · verify contents on site".into(), 1, -1)?;
        }
        Ok(())
    }
    fn object(&mut self, at: Pos, e: &Tag) -> Result {
        let id = e.text("id");
        self.add(at, "Object", id, describe_object(e), 1, -1)?;
        if let Some(equipment) = e.get("equipment") {
            for (slot, item) in equipment.fields().into_iter().flatten() {
                self.stock(at, "Equipment", Some(item), format!("{id} · {slot}"), -1)?;
            }
        } else {
            let armor = ["feet", "legs", "chest", "head"];
            for (key, slots) in [("ArmorItems", &armor[..]), ("HandItems", &["mainhand", "offhand"])] {
                for (i, item) in e.list_of(key).iter().enumerate() {
                    let slot = slots.get(i).unwrap_or(&key);
                    self.stock(at, "Equipment", Some(item), format!("{id} · {slot}"), -1)?;
                }
            }
        }
        for key in ["Item", "item"] {
            self.stock(at, "Display item", e.get(key), id.to_owned(), -1)?;
        }
        Ok(())
    }
}

/// Every furnishing task in the area or the whole project, from the bottom up.
/// A limit of zero lists them all.
pub fn furnishing_tasks(w: &World, area: Option<Area>, limit: usize) -> Result<Vec<Furnishing>> {
    let mut tasks = Tasks { list: Vec::new(), limit };
    let inside = |p| area.is_none_or(|a| a.has(p));
    for key in w.sorted_sections() {
        let chunk = &w.chunks[&key];
        for (i, tile) in &chunk.tiles {
            let at = key * 16 + local(usize::from(*i));
            if inside(at) {
                tasks.block(at, chunk.at(usize::from(*i)).base(), tile)?;
            }
        }
    }
    for e in w.entities.iter() {
        let Some(at) = entity_cell(e) else {
            fail!("A furnishing has no valid position. Check the imported entities before assigning phases.")
        };
        if inside(at) {
            tasks.object(at, e)?;
        }
    }
    // Stable, so the tasks of one cell keep the order they are done in.
    tasks.list.sort_by_key(|t| (t.at.y, t.at.z, t.at.x));
    Ok(tasks.list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use strata_core::block;

    #[test]
    fn numbers_read_like_the_old_program() {
        for (v, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (4.5, "4.5"),
            (90.0, "90"),
            (f64::from(0.1f32), "0.10000000149"),
            (1e-5, "1e-05"),
            (0.0001, "0.0001"),
            (123456789012.0, "123456789012"),
            (1234567890123.0, "1.23456789012e+12"),
            (0.5_f64.sqrt(), "0.707106781187"),
            (-17.5, "-17.5"),
        ] {
            assert_eq!(general(v, 12), text);
        }
    }
    #[test]
    fn signs_stock_and_objects() {
        let mut w = World::default();
        let lines = ["Open", "", "", ""].map(Tag::from).to_vec();
        let bold = Tag::map([("text", "Hi".into()), ("bold", true.into()), ("color", "red".into())]);
        let mut back =
            Tag::map([("messages", Tag::list(vec![bold, Tag::default()])), ("color", "blue".into())]);
        back.set("has_glowing_text", true);
        let sign = Tag::map([
            ("front_text", Tag::map([("messages", Tag::list(lines)), ("color", "black".into())])),
            ("back_text", back),
            ("is_waxed", true.into()),
        ]);
        w.put_with(Pos::Y, block("oak_sign"), Some(Arc::new(sign))).unwrap();
        let mut diamond = Tag::map([("id", "minecraft:diamond".into()), ("count", 4.into())]);
        diamond.set("Slot", Tag::Byte(3)).set("components", Tag::default());
        let empty = Tag::map([("Slot", Tag::Byte(4))]);
        let chest = Tag::map([("Items", Tag::list(vec![diamond, empty])), ("LootTable", "x".into())]);
        w.put_with(Pos::ZERO, block("chest[facing=east]"), Some(Arc::new(chest))).unwrap();
        let mut stand = Tag::map([("id", "minecraft:armor_stand".into()), ("Small", true.into())]);
        stand.set("Pos", Tag::list([0.5, 0.0, 0.5].map(Tag::Double).to_vec()));
        stand.set(
            "HandItems",
            Tag::list(vec![Tag::map([("id", "minecraft:torch".into()), ("Count", Tag::Byte(2))])]),
        );
        w.entities_mut().push(stand);

        let tasks = furnishing_tasks(&w, None, 0).unwrap();
        let text: Vec<_> = tasks.iter().map(|t| format!("{} | {}", t.label(), t.instruction)).collect();
        assert_eq!(
            text,
            [
                "Stock   ·   4 × minecraft:diamond | minecraft:chest · slot 3 · copy custom components from project",
                "Check   ·   1 × minecraft:chest | Loot table · verify contents on site",
                "Object   ·   1 × minecraft:armor_stand | Pos 0.5, 0, 0.5 · Small",
                "Equipment   ·   2 × minecraft:torch | minecraft:armor_stand · mainhand",
                "Sign   ·   1 × minecraft:oak_sign | Front black waxed · 1 “Open”  2 “”  3 “”  4 “”",
                "Sign   ·   1 × minecraft:oak_sign | Back blue glowing waxed · 1 “Hi [bold, red]”  2 “ [rich text · see project]”",
            ]
        );
        assert_eq!((tasks[0].index, tasks[4].index, tasks[5].index), (3, 0, 1));
        assert_eq!(furnishing_tasks(&w, Some(Area::at(Pos::Y)), 0).unwrap().len(), 2);
        assert!(furnishing_tasks(&w, None, 5).unwrap_err().0.starts_with("Too many furnishing tasks"));
        w.entities_mut()[0].remove("Pos");
        assert!(furnishing_tasks(&w, None, 0).unwrap_err().0.contains("no valid position"));
    }
}
