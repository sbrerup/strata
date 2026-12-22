//! `detail`: one line of a sign, or the count of one stack.

use crate::read::{has, point, position, whole};
use serde_json::{Value, json};
use std::sync::Arc;
use strata_core::objects::{editable_tile, sign_messages, storage_capacity, storage_slots};
use strata_core::survey::survey;
use strata_core::{Area, Pos, Result, Tag, World, coords, fail};
use strata_plan::materials::stack_limit;

/// Data that the steps of a plan wrote. It may differ from the project, everything else not.
pub type Reviewed = Vec<(Pos, Arc<Tag>)>;

/// Characters that a sign cannot show: controls, formats, and line and paragraph separators.
fn is_plain(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || is_format(c) || matches!(c, '\u{2028}' | '\u{2029}'))
}
/// Unicode category Cf.
fn is_format(c: char) -> bool {
    matches!(u32::from(c),
        0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x890..=0x891 | 0x8e2 | 0x180e | 0x200b..=0x200f
        | 0x202a..=0x202e | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb | 0x110bd | 0x110cd
        | 0x13430..=0x1343f | 0x1bca0..=0x1bca3 | 0x1d173..=0x1d17a | 0xe0001 | 0xe0020..=0xe007f)
}

/// Edits data that is still as it is in the project, or as an earlier step wrote it.
pub fn detail(w: &mut World, source: &World, reviewed: &mut Reviewed, step: &Value) -> Result<Value> {
    let p = position(&step["at"])?;
    let id = w.get(p);
    let known = reviewed.iter().position(|(q, _)| *q == p);
    let expected = known.map(|i| &reviewed[i].1).or_else(|| source.tile(p));
    let data = match (w.tile(p), expected) {
        (Some(now), Some(expected)) if now == expected && id == source.get(p) => Tag::clone(now),
        _ => fail!("Choose an existing, unmoved design detail. Use read_region with details=true."),
    };
    if survey(w)?.is_some_and(|s| s.protects(p)) {
        fail!("Protected cell at {}.", coords(p, ", "));
    }
    let kind = editable_tile(id);
    let stored = data.text("id");
    if kind.is_empty() || stored.strip_prefix("minecraft:").unwrap_or(stored) != kind {
        fail!("Unsupported block data. Inspect this detail in Strata.");
    }
    let mut edited = data;
    let mut out = if has(step, "text") {
        write_line(&mut edited, kind, step)?
    } else {
        write_count(&mut edited, kind, step)?
    };
    if out["before"] == out["after"] {
        fail!("The detail already has that value.");
    }
    out["at"] = point(p);
    out["block"] = id.name().into();
    let edited = Arc::new(edited);
    w.put_with(p, id, Some(edited.clone()))?;
    match known {
        Some(i) => reviewed[i].1 = edited,
        None => reviewed.push((p, edited)),
    }
    w.selection = Some(Area::at(p));
    Ok(out)
}
fn write_line(data: &mut Tag, kind: &str, step: &Value) -> Result<Value> {
    if !kind.ends_with("sign") {
        fail!("Choose a sign for a line edit.");
    }
    let side = step["side"].as_str().unwrap_or("front");
    let line = whole(&step["line"]).unwrap_or(1);
    let new = step["text"].as_str().unwrap_or("");
    if !is_plain(new) {
        fail!("Use a single line of plain text.");
    }
    let face = format!("{side}_text");
    if sign_messages(data, &face)?.is_none() {
        fail!("Choose a sign face that already has four lines.");
    }
    let messages = data.get_mut(&face).and_then(|t| t.get_mut("messages")).and_then(Tag::items_mut);
    let message = messages.and_then(|m| m.get_mut(line as usize - 1));
    // Only the words change. The style of the line stays.
    let old = match message {
        Some(plain @ Tag::Text(_)) => Some(plain),
        Some(styled) => styled.get_mut("text"),
        None => None,
    };
    let Some(Tag::Text(old)) = old else { fail!("Use the detail panel for this sign.") };
    if strata_core::parts::utf16_len(old) > 128 || !is_plain(old) {
        fail!("Use the detail panel for this sign.");
    }
    let before = std::mem::replace(old, new.into());
    Ok(json!({"side": side, "line": line, "before": before, "after": new}))
}
fn write_count(data: &mut Tag, kind: &str, step: &Value) -> Result<Value> {
    let capacity = storage_capacity(kind);
    if capacity == 0 {
        fail!("Choose a storage block for a stock edit.");
    }
    let slot = whole(&step["slot"]).unwrap_or(0);
    let count = whole(&step["quantity"]).unwrap_or(1);
    let index = storage_slots(data, capacity)?.get(&(slot as usize)).copied();
    let stack = data.get_mut("Items").and_then(Tag::items_mut).zip(index).and_then(|(all, i)| all.get_mut(i));
    let Some(stack) = stack else { fail!("Choose an occupied slot. Slots start at zero.") };
    let item = step["item"].as_str().unwrap_or("");
    let item = if item.contains(':') { item.to_owned() } else { format!("minecraft:{item}") };
    if !item.starts_with("minecraft:") || stack.text("id") != item || !stack.has("Slot") {
        fail!("The requested item does not match that slot. Check the current stock.");
    }
    let custom = |c: &Tag| c.has("minecraft:max_stack_size") || c.has("max_stack_size");
    if stack.get("components").is_some_and(custom) || stack.has("tag") {
        fail!("Use the detail panel for custom stack limits or legacy stock.");
    }
    let most = stack_limit(&item);
    if count > most {
        fail!("{item} stacks to {most}. Reduce the count.");
    }
    let before = stack.int("count", 1);
    stack.set("count", count as i32);
    Ok(json!({"item": item, "slot": slot, "before": before, "after": count}))
}
