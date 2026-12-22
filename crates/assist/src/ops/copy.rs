//! `copy`, `transform` and `radial`: the same blocks at other places.

use super::{MAX_SECTIONS, check_empty, check_size, edit_source, edited_sections, in_order, is_edited, text};
use crate::read::{bounds, flag, has, position, whole};
use serde_json::{Value, json};
use strata_core::block::Transform;
use strata_core::connect::partner;
use strata_core::objects::entity_footprint;
use strata_core::parts::{
    Copy, compose_orientation, move_parts, transform_offset, transform_parts, validate_parts,
};
use strata_core::pattern::Stamp;
use strata_core::survey::survey;
use strata_core::{Area, Id, LIMIT, Part, Pattern, Pos, Result, Set, World, coords, fail, section};
use strata_edit::radial::{Options, plan};

/// Copies repeat plain blocks. They never duplicate contents or objects.
fn check_source(w: &World, area: Area, copies: usize) -> Result {
    check_size(area, copies)?;
    if w.entities.iter().any(|e| entity_footprint(e).intersects(area)) {
        fail!("Exclude furnishings from the copy source.");
    }
    let mut cells = Vec::new();
    w.visit(area, |p, id| {
        if w.tile(p).is_some() || partner(id).is_some_and(|pair| !area.has(p + pair.offset)) {
            cells.push(p);
        }
    });
    let Some(first) = in_order(cells).first().copied() else { return Ok(()) };
    if w.tile(first).is_some() {
        fail!("Exclude block data at {} from the copy source.", coords(first, ", "));
    }
    fail!("Include both halves of the door or bed at {}.", coords(first, ", "));
}
fn cells(pattern: &Pattern) -> Vec<Pos> {
    in_order(pattern.blocks.keys().copied().collect())
}

pub fn copy(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let relative = has(step, "offset");
    let count = whole(&step["count"]).unwrap_or(1) as usize;
    if relative == has(step, "origin") || (!relative && count != 1) {
        fail!("Give one destination origin or a repeat offset and optional count.");
    }
    let linked = flag(step, "linked");
    let source = edit_source(w, area, step)?;
    if has(step, "name") && (!linked || source.is_some()) {
        fail!("Use name only to create a new linked source. Existing parts keep their names.");
    }
    check_source(w, area, count)?;
    let mut pattern = Pattern::copy(w, area, false)?;
    if pattern.blocks.is_empty() {
        fail!("Select some design blocks to copy.");
    }
    if linked && !pattern.intent.is_empty() {
        fail!("Exclude placement instructions from a linked copy.");
    }
    pattern.intent = Default::default();
    let mirror = match step["mirror"].as_str() {
        Some("x") => 4,
        Some("z") => 6,
        _ => 0,
    };
    let orientation = compose_orientation(whole(&step["turns"]).unwrap_or(0) as u8, mirror);
    // Make a mirror along Z from one along X and turns, as a refresh of the part does. Then
    // the states match, down to the defaults that are written out.
    if orientation & 4 != 0 {
        pattern.transform(Transform::MirrorX)?;
    }
    for _ in 0..orientation & 3 {
        pattern.transform(Transform::Rotate)?;
    }
    let index = source.unwrap_or(w.parts.len());
    if linked && source.is_none() {
        let name = format!("Part {}", index + 1);
        let name = if has(step, "name") { text(step, "name") } else { &name };
        w.parts_mut().push(Part::new(name, area));
    }
    let site = survey(w)?;
    let offset = if relative { position(&step["offset"])? } else { position(&step["origin"])? - area.lo };
    let local = cells(&pattern);
    let mut extent = Area::EMPTY;
    for i in 1..=count as i64 {
        let to = area.lo.as_i64vec3() + offset.as_i64vec3() * i;
        if to.abs().max_element() > i64::from(LIMIT) {
            fail!("Copy exceeds the project limits.");
        }
        let to = to.as_ivec3();
        let target = Area::sized(to, pattern.size);
        check_size(target, 1)?;
        if linked {
            // A linked copy owns its whole box, holes included.
            target.cells().try_for_each(|p| check_empty(w, site.as_deref(), p))?;
            w.parts_mut()[index].copies.push(Copy { at: to, orientation, ..Copy::default() });
        } else {
            local.iter().try_for_each(|p| check_empty(w, site.as_deref(), to + *p))?;
        }
        if edited_sections(w) + local.len() >= MAX_SECTIONS {
            let new: Set = local.iter().map(|p| section(to + *p)).filter(|key| !is_edited(w, *key)).collect();
            if edited_sections(w) + new.len() > MAX_SECTIONS {
                fail!("Copy is too spread out. Choose fewer copies or a smaller region.");
            }
        }
        pattern.stamp(w, to, Stamp::default())?;
        extent.include(target);
    }
    let mut out = json!({"count": count, "destination": bounds(extent), "linked": linked});
    if linked {
        validate_parts(&w.parts)?;
        out["part"] = w.parts[index].name.as_str().into();
    }
    w.selection = Some(extent);
    Ok(out)
}

pub fn transform(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let turns = whole(&step["turns"]).unwrap_or(0);
    if has(step, "origin") && has(step, "offset") {
        fail!("Move by offset or to an origin, not both.");
    }
    if !["origin", "offset", "mirror"].into_iter().any(|k| has(step, k)) && turns == 0 {
        fail!("Supply a move, mirror or quarter turns.");
    }
    check_source(w, area, 1)?;
    for part in w.parts.iter().filter(|p| !p.copies.is_empty()) {
        if part.occurrences().any(|b| area.intersects(b) && !area.contains(b)) {
            fail!("Include the entire linked region of {} to move it.", part.name);
        }
    }
    let mut pattern = Pattern::copy(w, area, false)?;
    if pattern.blocks.is_empty() {
        fail!("Select some design blocks to move.");
    }
    if !pattern.intent.is_empty() {
        fail!("Exclude placement instructions from the region to move.");
    }
    // Clear the source first, so that a move can overlap it.
    cells(&pattern).into_iter().try_for_each(|p| w.put(area.lo + p, Id::AIR))?;
    let source = edit_source(w, area, step)?;
    let original = w.parts.clone();
    // On its way the box may cover a part that was never in it. Do not carry that along.
    let check_members = |w: &World, now: Area| -> Result {
        for (part, before) in w.parts.iter().zip(original.iter()) {
            let mut boxes = part.occurrences().zip(before.occurrences());
            if boxes.any(|(b, before)| now.contains(b) && !area.contains(before)) {
                fail!("The transform would also move {}. Move to clear space first.", part.name);
            }
        }
        Ok(())
    };
    let mirror = step["mirror"].as_str().map(|m| match m {
        "x" => Transform::MirrorX,
        _ => Transform::MirrorZ,
    });
    let mut now = area;
    for t in mirror.into_iter().chain((0..turns).map(|_| Transform::Rotate)) {
        check_members(w, now)?;
        let shift = transform_offset(w, now, t, source)?;
        transform_parts(w, now, t, shift)?;
        pattern.transform(t)?;
        now = Area::sized(now.lo + shift, pattern.size);
        check_size(now, 1)?;
    }
    let to = match (step.get("origin"), step.get("offset")) {
        (Some(origin), _) => position(origin)?,
        (_, Some(offset)) => now.lo + position(offset)?,
        _ => now.lo,
    };
    let target = Area::sized(to, pattern.size);
    check_size(target, 1)?;
    if to != now.lo {
        check_members(w, now)?;
        move_parts(w, now, to - now.lo)?;
    }
    let site = survey(w)?;
    cells(&pattern).into_iter().try_for_each(|p| check_empty(w, site.as_deref(), to + p))?;
    pattern.stamp(w, to, Stamp { duplicate: false, ..Stamp::default() })?;
    w.selection = Some(target);
    Ok(json!({"moved": pattern.blocks.len(), "destination": bounds(target)}))
}

pub fn radial(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let axis = step["axis"].as_str().and_then(|a| "xyz".find(a)).unwrap_or(1);
    let total = whole(&step["count"]).unwrap_or(4);
    if total != 2 && total != 4 {
        fail!("Use a radial count of 2 or 4 including the original.");
    }
    let linked = flag(step, "linked");
    let twice = |i: usize| (2.0 * step["pivot"][i].as_f64().unwrap_or(0.0)) as i32;
    let options = Options {
        pivot_twice: Pos::new(twice(0), twice(1), twice(2)),
        total: total as i32,
        linked,
        part: if linked { edit_source(w, area, step)? } else { None },
        ..Options::new(area, axis)
    };
    check_source(w, area, total as usize - 1)?;
    let plan = plan(w, &options)?;
    if !plan.intent.is_empty() {
        fail!("Exclude placement instructions from a radial copy.");
    }
    if let Some(site) = survey(w)? {
        let written = in_order(plan.writes.iter().map(|(p, _)| *p).collect());
        written.into_iter().try_for_each(|p| check_empty(w, Some(&site), p))?;
    }
    plan.stamp(w, false)?;
    let mut out = json!({"count": total, "destination": bounds(plan.extent), "shared": plan.shared});
    if let Some((part, _)) = &plan.linked {
        out["part"] = part.name.as_str().into();
    }
    Ok(out)
}
