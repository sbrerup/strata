//! A readable list of what an edit changes in the stored data.

use std::collections::BTreeSet;
use strata_core::nbt::Compound;
use strata_core::{Tag, spoken};

/// A number with so many significant digits and without trailing zeros.
fn number(n: f64, digits: usize) -> String {
    if n == 0.0 || !n.is_finite() {
        return if n == 0.0 { "0".into() } else { n.to_string() };
    }
    let trimmed = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => s.to_owned(),
    };
    let scientific = format!("{n:.*e}", digits - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..digits as i32).contains(&exponent) {
        return trimmed(&format!("{n:.*}", (digits as i32 - 1 - exponent) as usize));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", trimmed(mantissa), exponent.abs())
}
fn list(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(", "))
}
/// A stored value on one line.
pub fn value_text(tag: &Tag) -> String {
    match tag {
        Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) => {
            tag.as_i64().map_or_else(String::new, |n| n.to_string())
        }
        Tag::Float(n) => number((*n).into(), 8),
        Tag::Double(n) => number(*n, 15),
        Tag::Text(s) => s.clone(),
        Tag::List(l) => list(l.items.iter().map(value_text)),
        Tag::Map(m) => m.iter().map(|(k, v)| format!("{k}={}", value_text(v))).collect::<Vec<_>>().join("  "),
        Tag::Bytes(b) => b.iter().map(|b| format!("{b:02x}")).collect(),
        Tag::Ints(v) => list(v.iter().map(i32::to_string)),
        Tag::Longs(v) => list(v.iter().map(i64::to_string)),
    }
}
/// Plain text and a component that only spells out the defaults mean the same line.
fn line_meaning(line: &Tag) -> Tag {
    let Tag::Map(_) = line else { return line.clone() };
    let mut line = line.clone();
    for style in ["bold", "italic"] {
        if line.int(style, 1) == 0 {
            line.remove(style);
        }
    }
    match (line.get("text"), line.fields().map_or(0, Compound::len)) {
        (Some(text @ Tag::Text(_)), 1) => text.clone(),
        _ => line,
    }
}

struct Changes(Vec<String>);
impl Changes {
    fn compare(&mut self, field: &str, old: Option<&Tag>, now: Option<&Tag>) {
        if old != now {
            let show = |tag: Option<&Tag>| {
                let text = tag.map(value_text).filter(|text| !text.is_empty());
                text.unwrap_or_else(|| "Empty".to_owned())
            };
            self.0.push(format!("{field}    {}  →  {}", show(old), show(now)));
        }
    }
    fn walk(&mut self, prefix: &str, old: &Tag, now: &Tag) {
        let fields = [old, now].into_iter().filter_map(Tag::fields);
        let keys: BTreeSet<&String> = fields.flat_map(Compound::keys).collect();
        for key in keys {
            let (a, b) = (old.get(key), now.get(key));
            if a == b || key == "UUID" {
                continue;
            }
            let name = if prefix.is_empty() { spoken(key) } else { key.replace('_', " ") };
            let both = (a.map_or(&[][..], Tag::items), b.map_or(&[][..], Tag::items));
            match (a, b) {
                // Adding an item can move every later entry, so follow the slot numbers.
                _ if key == "Items" => {
                    let by_slot = |items: &[Tag]| {
                        let named = |item: &Tag| (format!("Slot {}", item.int("Slot", 0)), item.clone());
                        Tag::Map(items.iter().map(named).collect())
                    };
                    self.walk(prefix, &by_slot(both.0), &by_slot(both.1));
                }
                _ if key == "messages" && both.0.len() == both.1.len() => {
                    for (i, (a, b)) in both.0.iter().zip(both.1).enumerate() {
                        let (a, b) = (line_meaning(a), line_meaning(b));
                        self.compare(&format!("{prefix}line {}", i + 1), Some(&a), Some(&b));
                    }
                }
                (Some(a @ Tag::Map(_)), Some(b @ Tag::Map(_))) => {
                    self.walk(&format!("{prefix}{name} · "), a, b);
                }
                _ => self.compare(&format!("{prefix}{name}"), a, b),
            }
        }
    }
}
/// One line for each changed field, such as "Slot 8 · count    12  →  8". Empty when nothing changed.
pub fn changed_details(before: &Tag, after: &Tag) -> String {
    let mut changes = Changes(Vec::new());
    changes.walk("", before, after);
    changes.0.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        for (tag, text) in [
            (Tag::Byte(-3), "-3"),
            (Tag::Float(0.1), "0.1"),
            (Tag::Float(-45.0), "-45"),
            (Tag::Double(1.0 / 3.0), "0.333333333333333"),
            (Tag::Double(3e20), "3e+20"),
            (Tag::Double(0.00001), "1e-05"),
            (Tag::Double(1_234_567.0), "1234567"),
            (Tag::Double(1000.0), "1000"),
            (Tag::list(vec![Tag::Int(1), Tag::Int(2)]), "[1, 2]"),
            (Tag::map([("b", 1.into()), ("a", "x".into())]), "a=x  b=1"),
            (Tag::Bytes(vec![1, 255]), "01ff"),
            (Tag::Ints(vec![1, -2]), "[1, -2]"),
        ] {
            assert_eq!(value_text(&tag), text);
        }
    }
    #[test]
    fn slots_and_nested_fields() {
        let item = |slot: i8, count: i32| {
            Tag::map([("Slot", slot.into()), ("id", "minecraft:diamond".into()), ("count", count.into())])
        };
        let chest = |items: Vec<Tag>| Tag::map([("Items", Tag::list(items)), ("UUID", Tag::Ints(vec![1]))]);
        let mut after = chest(vec![item(0, 3), item(8, 8)]);
        after.set("UUID", Tag::Ints(vec![2]));
        assert_eq!(
            changed_details(&chest(vec![item(8, 12)]), &after),
            "Slot 0    Empty  →  Slot=0  count=3  id=minecraft:diamond\nSlot 8 · count    12  →  8"
        );
        let old = Tag::map([("equipment", Tag::map([("head", 1.into())])), ("Small", false.into())]);
        let new = Tag::map([("equipment", Tag::default()), ("Small", false.into()), ("text", "Hi".into())]);
        assert_eq!(changed_details(&old, &new), "Equipment · head    1  →  Empty\nText    Empty  →  Hi");
        assert_eq!(changed_details(&old, &old), "");
    }
}
