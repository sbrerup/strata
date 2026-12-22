//! `replace`, `optimize` and `mix`: other materials in the same shape.

use super::{edit_source, in_order, text};
use crate::notes::prices;
use crate::read::blocks::{Filter, material, shape_class};
use crate::read::{flag, has, number, whole};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use strata_core::block::{replace_state, state};
use strata_core::connect::solid_support;
use strata_core::mix::{Mix, apply_mix};
use strata_core::parts::{matches_copy_state, oriented_local, oriented_state};
use strata_core::survey::survey;
use strata_core::{Area, DIRS, Id, Pos, Result, World, coords, fail, try_block};
use strata_plan::materials::{Counts, Materials};

/// Items without a price cost one unit.
pub fn cost(items: &Counts, prices: &BTreeMap<String, f64>) -> f64 {
    // A sum of nothing would be minus zero, and be shown as "-0.00".
    items.iter().fold(0.0, |all, (item, n)| all + *n as f64 * prices.get(item).copied().unwrap_or(1.0))
}

pub fn replace(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let filter = Filter::new(text(step, "from"))?;
    swap(w, area, step, &filter, text(step, "to"))
}
fn swap(w: &mut World, area: Area, step: &Value, filter: &Filter, to: &str) -> Result<Value> {
    let (from, to) = (material(&filter.id)?, material(to)?);
    if from == to || shape_class(&from) != shape_class(&to) {
        fail!("Use different materials with matching shapes, such as spruce stairs and oak stairs.");
    }
    let part = if flag(step, "linked") {
        match edit_source(w, area, step)?.map(|i| w.parts[i].clone()) {
            Some(part) if !part.copies.is_empty() => Some(part),
            _ => fail!("Select a linked source in Parts to include copies."),
        }
    } else {
        None
    };
    let target = try_block(&to)?;
    let from = state(&from, &filter.required);
    let mut found = Vec::new();
    w.visit(area, |p, id| {
        if filter.matches(id) {
            found.push(p);
        }
    });
    if found.is_empty() {
        fail!("No {from} in the chosen region.");
    }
    let found = in_order(found);
    let (mut linked, mut skipped) = (0, 0);
    for p in &found {
        let old = w.get(*p);
        if w.tile(*p).is_some() {
            fail!("This replacement would remove block data at {}", coords(*p, ", "));
        }
        let new = replace_state(old, target);
        w.put(*p, new)?;
        // Carry over only this material, and only where the copy still looks like its source.
        for copy in part.iter().flat_map(|part| &part.copies) {
            let local = oriented_local(*p - area.lo, area.size(), copy.orientation);
            let q = copy.at + local;
            let expected = oriented_state(old, copy.orientation).resolved();
            if copy.overrides.iter().any(|b| b.has(local))
                || w.tile(q).is_some()
                || !matches_copy_state(w.get(q).resolved(), expected, true)
            {
                skipped += 1;
                continue;
            }
            // Replace first, then turn, as a refresh of the part does. The other way round
            // loses defaults that were written out, and the copy counts as out of date.
            w.put(q, oriented_state(new, copy.orientation))?;
            linked += 1;
        }
    }
    Ok(json!({"from": from, "to": to, "source": found.len(), "linked": linked, "skipped": skipped}))
}

pub fn optimize(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let percent = whole(&step["percent"]).unwrap_or(25);
    if step["metric"] == "items" {
        if has(step, "from") || has(step, "to") || flag(step, "linked") {
            fail!("Item reduction only hollows unlinked solids. Use cost for substitutions.");
        }
        return hollow(w, area, percent);
    }
    let prices = prices(w);
    if prices.is_empty() {
        fail!("Set item prices in Project notes first.");
    }
    let before = Materials::of(w, area);
    let start = cost(&before.inventory, &prices);
    if start <= 0.0 {
        fail!("The selected area has no material cost to reduce.");
    }
    let Some((from, to)) = cheaper(&before, &prices, step)? else {
        fail!("No cheaper compatible material found with these prices.");
    };
    let mut out = swap(w, area, step, &Filter::new(&from)?, &to)?;
    let after = cost(&Materials::of(w, area).inventory, &prices);
    out["metric"] = "cost".into();
    out["beforeCost"] = number(start);
    out["afterCost"] = number(after);
    out["savingsPercent"] = number(100.0 * (start - after) / start);
    out["targetPercent"] = percent.into();
    out["targetMet"] = (after <= start * (1.0 - percent as f64 / 100.0)).into();
    Ok(out)
}
/// The one substitution that saves most.
fn cheaper(
    before: &Materials,
    prices: &BTreeMap<String, f64>,
    step: &Value,
) -> Result<Option<(String, String)>> {
    const USUAL: [&str; 7] =
        ["stone", "oak_planks", "oak_stairs", "oak_slab", "oak_log", "oak_fence", "cobblestone_wall"];
    let options: Vec<String> = match step["to"].as_str() {
        Some(to) => vec![material(to)?],
        None => prices.keys().cloned().chain(USUAL.into_iter().filter_map(|id| material(id).ok())).collect(),
    };
    let only = step["from"].as_str().map(material).transpose()?;
    let price = |id: &str| prices.get(id).copied().unwrap_or(1.0);
    let (mut best, mut found) = (0.0, None);
    for (id, n) in &before.inventory {
        // Only items that are placed as the block of the same name.
        let usable = before.blocks.contains_key(id) && material(id).is_ok();
        if !usable || only.as_ref().is_some_and(|only| only != id) {
            continue;
        }
        for option in options.iter().filter(|o| *o != id && shape_class(o) == shape_class(id)) {
            let saving = (price(id) - price(option)) * *n as f64;
            if saving > best && material(option).is_ok() {
                (best, found) = (saving, Some((id.clone(), option.clone())));
            }
        }
    }
    Ok(found)
}
/// Remove blocks that nobody can see. Every cavity stays behind a shell of full, opaque
/// building blocks, away from attachments and changes of the site.
fn hollow(w: &mut World, area: Area, percent: i64) -> Result<Value> {
    if area.volume() > super::MAX_CELLS as f64 {
        fail!("Choose a region under two million cells to hollow.");
    }
    let linked = w.parts.iter().filter(|p| !p.copies.is_empty());
    if linked.flat_map(|p| p.occurrences()).any(|b| b.intersects(area)) {
        fail!("Exclude linked parts before hollowing a solid.");
    }
    let site = survey(w)?;
    let mut known: FxHashMap<Id, bool> = FxHashMap::default();
    let mut full = |id: Id| {
        *known.entry(id).or_insert_with(|| {
            material(id.base()).is_ok()
                && shape_class(id.base()) == "solid"
                && !["glass", "lantern", "glowstone"].iter().any(|word| id.base().contains(word))
                && id.options().is_none_or(|o| o.is_empty())
                && solid_support(id)
        })
    };
    let mut solid = |p: Pos| {
        let id = w.get(p);
        !id.is_air()
            && area.has(p)
            && w.tile(p).is_none()
            && !site.as_ref().is_some_and(|s| s.protects(p) || !s.terrain.get(p).is_air())
            && !w.intent.clears(p)
            && full(id)
    };
    let before: i64 = Materials::of(w, area).inventory.values().sum();
    let target = (before * percent + 99) / 100;
    let inside = area.cells().filter(|p| solid(*p) && DIRS.iter().all(|d| solid(*p + *d)));
    let remove: Vec<Pos> = inside.take(target.max(0) as usize).collect();
    if remove.is_empty() {
        fail!("No fully enclosed structural blocks can be removed here.");
    }
    remove.iter().try_for_each(|p| w.put(*p, Id::AIR))?;
    let removed = remove.len() as i64;
    Ok(json!({
        "metric": "items",
        "targetPercent": percent,
        "targetMet": removed >= target,
        "beforeItems": before,
        "afterItems": before - removed,
        "savingsPercent": number(100.0 * removed as f64 / before as f64),
    }))
}

pub fn mix(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let none = Vec::new();
    let palette = step["palette"].as_array().unwrap_or(&none);
    let weights = step["weights"].as_array().unwrap_or(&none);
    if palette.len() > 9 || (!weights.is_empty() && weights.len() != palette.len()) {
        fail!("Choose 1–9 palette entries with one weight each or omit weights.");
    }
    let from = material(step["from"].as_str().unwrap_or(""))?;
    let seed = whole(&step["seed"]).unwrap_or(1) as u32;
    let mut mix = Mix { source: try_block(&from)?, seed, ..Mix::default() };
    for (i, name) in palette.iter().enumerate() {
        let name = material(name.as_str().unwrap_or(""))?;
        if shape_class(&from) != shape_class(&name) {
            fail!("Match the source block shape in every material mix entry.");
        }
        mix.items[i] = try_block(&name)?;
        mix.weights[i] = weights.get(i).and_then(whole).unwrap_or(1) as i32;
    }
    let done = apply_mix(w, area, &mix)?;
    if done.changed == 0 {
        fail!("The mix changes no cells. Check the source material, region and weights.");
    }
    w.selection = Some(area);
    Ok(json!({"changed": done.changed, "skipped": done.protected, "counts": done.counts[..palette.len()]}))
}
