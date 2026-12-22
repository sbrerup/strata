//! Project notes and unit prices, as saved in the project.

use crate::read::blocks::material;
use crate::read::cut;
use std::collections::BTreeMap;
use strata_core::parts::utf16_len;
use strata_core::{Result, Tag, World, fail};

/// The notes that a project can hold.
pub const NOTES: [&str; 4] = ["style", "palette", "brief", "decisions"];
const LONGEST: usize = 2048;

/// Keys `style`, `palette`, `brief` and `decisions`. A note that is not there is empty.
pub fn notes(w: &World) -> BTreeMap<String, String> {
    let saved = w.extensions.get("Assist");
    let text = |key: &str| saved.map_or("", |t| t.text(key));
    NOTES.iter().map(|key| ((*key).to_owned(), cut(text(key), LONGEST).to_owned())).collect()
}
/// Inside an open edit. Notes that are left out or empty go away.
pub fn set_notes(w: &mut World, notes: &BTreeMap<String, String>) -> Result {
    let mut saved = Tag::default();
    for (key, text) in notes {
        if !NOTES.contains(&key.as_str()) {
            fail!("Unknown proposal field: {}", cut(key, 64));
        }
        if utf16_len(text) > LONGEST {
            fail!("Each project note can contain up to 2,048 characters.");
        }
        let text = text.trim();
        if key == "palette" {
            text.split(',').filter(|id| !id.is_empty()).try_for_each(|id| material(id.trim()).map(drop))?;
        }
        if !text.is_empty() {
            saved.set(key, text);
        }
    }
    if saved.fields().is_some_and(|f| !f.is_empty()) {
        w.extensions_mut().insert("Assist".into(), saved);
    } else if w.extensions.contains_key("Assist") {
        w.extensions_mut().remove("Assist");
    }
    Ok(())
}
/// Full item id to price. Values that make no sense are left out.
pub fn prices(w: &World) -> BTreeMap<String, f64> {
    let saved = w.extensions.get("UnitPrices").and_then(Tag::fields).into_iter().flatten();
    let valid = saved.filter_map(|(item, price)| match price {
        Tag::Double(n) if (0.0..=1e6).contains(n) => Some((item.clone(), *n)),
        _ => None,
    });
    valid.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use strata_core::format::{load_project, project_bytes};

    #[test]
    fn notes_survive_saving() {
        let mut w = World::default();
        let set = |w: &mut World, key: &str, text: &str| {
            w.edit("Project notes", |w| set_notes(w, &[(key.to_owned(), text.to_owned())].into()))
        };
        assert_eq!(notes(&w).values().filter(|t| t.is_empty()).count(), 4);
        set(&mut w, "palette", "stone, ,").unwrap_err();
        set(&mut w, "palette", " stone, minecraft:oak_planks,,").unwrap();
        assert_eq!(notes(&w)["palette"], "stone, minecraft:oak_planks,,");
        assert_eq!(notes(&load_project(&project_bytes(&w).unwrap()).unwrap()), notes(&w));
        for (key, text, error) in [
            ("palette", "stone, tnt", "Unsupported building material: tnt"),
            ("brief", &*"é".repeat(2049), "Each project note can contain up to 2,048 characters."),
            ("author", "me", "Unknown proposal field: author"),
        ] {
            assert_eq!(set(&mut w, key, text).unwrap_err().0, error);
        }
        assert_eq!(w.history.len(), 1, "refusals change nothing");
        set(&mut w, "brief", &"é".repeat(2048)).unwrap();
        assert_eq!(notes(&w)["palette"], "", "notes are written together");
        set(&mut w, "brief", " \n").unwrap();
        assert!(w.extensions.is_empty());
    }
    #[test]
    fn only_sensible_prices() {
        let mut w = World::default();
        let saved = Tag::map([
            ("minecraft:stone", Tag::Double(2.5)),
            ("minecraft:dirt", Tag::Double(-1.0)),
            ("minecraft:glass", Tag::Double(f64::NAN)),
            ("minecraft:oak_log", Tag::Double(1e6)),
            ("minecraft:gold_block", Tag::Double(1e6 + 1.0)),
            ("minecraft:bricks", Tag::Int(3)),
        ]);
        w.extensions_mut().insert("UnitPrices".into(), saved);
        let found = prices(&w);
        assert_eq!(found, [("minecraft:oak_log".into(), 1e6), ("minecraft:stone".into(), 2.5)].into());
    }
}
