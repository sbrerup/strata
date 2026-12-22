//! `draw`, `pattern`, and repeating an edit of a part on its linked copies.

use super::{MAX_CELLS, check_sections, check_size, in_order, mix, text};
use crate::read::blocks::{SYMBOLS, is_drawable, valid_state};
use crate::read::{cut, flag, has, part_index, point, position};
use serde_json::{Value, json};
use std::sync::Arc;
use strata_core::block::base;
use strata_core::connect::{Partner, partner, placement_default};
use strata_core::parts::{matches_copy_state, oriented_local, oriented_state, validate_parts};
use strata_core::pattern::{Shape, line, shape};
use strata_core::survey::{Survey, site_block, survey};
use strata_core::{Area, Id, Part, Pos, Result, Set, World, coords, fail, legal, try_block};

/// The state that a drawing places for a name in a plan.
fn drawing_block(name: &str) -> Result<Id> {
    let name = valid_state(name)?;
    if !is_drawable(base(&name)) {
        let id = cut(base(&name), 80);
        fail!("Unsupported drawing block {id}. Use lookup_blocks to find a building block.");
    }
    let id = try_block(&name)?;
    Ok(if id.is_air() { id } else { placement_default(id) })
}

struct Brush {
    site: Option<Arc<Survey>>,
    overwrite: bool,
    placed: usize,
    erased: usize,
    paired: usize,
    touched: Area,
}
impl Brush {
    fn put(&mut self, w: &mut World, p: Pos, id: Id) -> Result {
        self.set(w, p, id, true)
    }
    fn set(&mut self, w: &mut World, p: Pos, id: Id, with_partner: bool) -> Result {
        if !legal(p) {
            fail!("Both halves must fit within ±30 million.");
        }
        let site = self.site.as_deref();
        let old = w.get(p);
        if id.is_air() && old.is_air() {
            if !site_block(w, site, p).is_air() {
                fail!(
                    "Air cannot erase the survey at {}. Edit site instructions in Strata.",
                    coords(p, ", ")
                );
            }
            return Ok(());
        }
        if old == id || (!old.is_air() && !id.is_air() && old.resolved() == id.resolved()) {
            return Ok(());
        }
        if w.tile(p).is_some() {
            fail!("This drawing would remove block data at {}.", coords(p, ", "));
        }
        if site.is_some_and(|s| s.protects(p)) {
            fail!("Protected cell at {}.", coords(p, ", "));
        }
        if !id.is_air() && !self.overwrite && !site_block(w, site, p).is_air() {
            fail!(
                "Occupied cell at {}. Move the drawing or set overwrite to replace blocks.",
                coords(p, ", ")
            );
        }
        if old.is_air() && site.is_some_and(|s| s.terrain.tile(p).is_some()) {
            fail!("This drawing would cover survey block data at {}.", coords(p, ", "));
        }
        // Like the tools of the editor, take the other half of a door or bed away as well,
        // unless something else stands there by now.
        if let Some(pair) = partner(old).filter(|_| with_partner) {
            let other = p + pair.offset;
            let half = w.get(other);
            if !half.is_air() && half.resolved() == pair.other.resolved() {
                self.set(w, other, Id::AIR, false)?;
                self.paired += 1;
            }
        }
        check_sections(w, p)?;
        w.put(p, id)?;
        self.touched.add(p);
        *if id.is_air() { &mut self.erased } else { &mut self.placed } += 1;
        Ok(())
    }
}

fn stamp_layers(w: &mut World, brush: &mut Brush, step: &Value) -> Result<Area> {
    let items = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let letters = |v: &Value| v.as_str().unwrap_or("").chars().collect::<Vec<_>>();
    let origin = position(&step["origin"])?;
    let names = items(&step["palette"]);
    let palette =
        names.iter().map(|name| drawing_block(name.as_str().unwrap_or(""))).collect::<Result<Vec<_>>>()?;
    let layers = items(&step["layers"]);
    let depth = layers.first().map_or(0, |rows| items(rows).len());
    let width = letters(&step["layers"][0][0]).len();
    let area = Area::sized(origin, Pos::new(width as i32, layers.len() as i32, depth as i32));
    check_size(area, 1)?;
    for (y, rows) in layers.iter().enumerate() {
        let rows = items(rows);
        if rows.len() != depth {
            fail!(
                "Pattern layer {} needs {depth} rows, got {}. Pad with dots to skip cells.",
                y + 1,
                rows.len()
            );
        }
        for (z, row) in rows.iter().enumerate() {
            let row = letters(row);
            if row.len() != width {
                fail!(
                    "Pattern layer {}, row {} needs {width} columns, got {}. Pad with dots to skip cells.",
                    y + 1,
                    z + 1,
                    row.len()
                );
            }
            for (x, symbol) in row.into_iter().enumerate().filter(|(_, c)| *c != '.') {
                let p = origin + Pos::new(x as i32, y as i32, z as i32);
                let Some(id) = SYMBOLS.find(symbol).and_then(|i| palette.get(i)) else {
                    fail!(
                        "No palette entry for '{symbol}' at {}. Use A for the first, B for the second or . to \
                         skip.",
                        coords(p, ", ")
                    );
                };
                brush.put(w, p, *id)?;
            }
        }
    }
    Ok(area)
}
fn draw_shape(w: &mut World, brush: &mut Brush, scope: Area, step: &Value) -> Result<Area> {
    let id = drawing_block(step["block"].as_str().unwrap_or(""))?;
    let pair = partner(id);
    let kind = step["shape"].as_str().unwrap_or("box");
    let mut area = scope;
    let mut taken = Set::default();
    let mut put = |w: &mut World, area: &mut Area, p: Pos| {
        let Some(Partner { offset, other }) = pair else { return brush.put(w, p, id) };
        if !taken.insert(p) || !taken.insert(p + offset) {
            fail!("Doors and beds need two distinct cells each.");
        }
        brush.put(w, p, id)?;
        brush.put(w, p + offset, other)?;
        area.add(p + offset);
        Ok(())
    };
    if let Some(points) = step.get("points") {
        if ["area", "shape", "axis", "hollow"].into_iter().any(|k| has(step, k)) {
            fail!("Use points alone or draw a shape in an area.");
        }
        for p in points.as_array().into_iter().flatten() {
            let p = position(p)?;
            area.add(p);
            put(w, &mut area, p)?;
        }
        return Ok(area);
    }
    if has(step, "axis") && kind != "cylinder" {
        fail!("Only cylinder takes an axis.");
    }
    if pair.is_some() && scope.volume() != 1.0 {
        fail!("Place doors and beds at points or one cell. The other half is added automatically.");
    }
    if kind == "line" {
        if !has(step, "area") || has(step, "hollow") {
            fail!("A line needs an explicit area with its two endpoints and no hollow option.");
        }
        if scope.volume() == 1.0 {
            put(w, &mut area, scope.lo)?;
        } else {
            // The corners as written, because the box has lost their order.
            let (from, to) = (position(&step["area"][0])?, position(&step["area"][1])?);
            line(from, to)?.try_for_each(|p| put(w, &mut area, p))?;
        }
        return Ok(area);
    }
    check_size(scope, 1)?;
    let form = match kind {
        "cylinder" => Shape::Cylinder,
        "ellipsoid" => Shape::Sphere,
        _ => Shape::Box,
    };
    let axis = step["axis"].as_str().and_then(|a| "xyz".find(a)).unwrap_or(1);
    shape(scope, form, flag(step, "hollow"), axis)?.try_for_each(|p| put(w, &mut area, p))?;
    Ok(area)
}
fn draw_once(w: &mut World, area: &mut Area, step: &Value) -> Result<Value> {
    let mut brush = Brush {
        site: survey(w)?,
        overwrite: flag(step, "overwrite"),
        placed: 0,
        erased: 0,
        paired: 0,
        touched: Area::EMPTY,
    };
    *area = if step["op"] == "pattern" {
        stamp_layers(w, &mut brush, step)?
    } else {
        draw_shape(w, &mut brush, *area, step)?
    };
    area.include(brush.touched);
    if has(step, "part") {
        let source = w.parts[part_index(w, text(step, "part"))?].source;
        if !source.contains(*area) {
            fail!(
                "Keep all cells, including paired halves, inside the source part at {} to {}.",
                coords(source.lo, ", "),
                coords(source.hi, ", ")
            );
        }
    }
    let mut out = json!({"placed": brush.placed, "erased": brush.erased});
    if brush.paired > 0 {
        out["paired_erased"] = brush.paired.into();
    }
    if has(step, "name") {
        if brush.placed == 0 {
            fail!("Draw at least one new block to create a named part.");
        }
        let name = text(step, "name");
        w.parts_mut().push(Part::new(name, *area));
        validate_parts(&w.parts)?;
        out["part"] = name.into();
    }
    w.selection = Some(*area);
    Ok(out)
}
/// `draw`, `pattern` and `mix`. With `linked`, the copies of the part get the same change.
pub fn draw(w: &mut World, area: &mut Area, step: &Value) -> Result<Value> {
    let edit = |w: &mut World, area: &mut Area| {
        if step["op"] == "mix" { mix(w, *area, step) } else { draw_once(w, area, step) }
    };
    if !flag(step, "linked") {
        return edit(w, area);
    }
    let part = w.parts[part_index(w, text(step, "part"))?].clone();
    if part.copies.is_empty() {
        fail!("Choose a source part with linked copies.");
    }
    let before = w.snapshot();
    let mut out = edit(w, area)?;
    repeat(w, &before, *area, &part, &mut out)?;
    Ok(out)
}

/// Repeat only this change on the copies. Bringing the whole part up to date could overwrite
/// other work by hand. A copy takes all of it or nothing, so that an exception never splits a
/// door or a motif. Earlier steps of the plan belong to the state before.
fn repeat(w: &mut World, before: &World, area: Area, part: &Part, out: &mut Value) -> Result {
    let mut changed = Vec::new();
    before.visit(area, |p, id| {
        if w.get(p) != id {
            changed.push(p);
        }
    });
    w.visit(area, |p, _| {
        if before.get(p).is_air() {
            changed.push(p);
        }
    });
    if changed.len() * (part.copies.len() + 1) > MAX_CELLS {
        fail!("Edit at most two million cells including linked copies.");
    }
    let changed = in_order(changed);
    let site = survey(w)?;
    let (mut updated, mut skipped) = (0, 0);
    let mut conflicts = Vec::new();
    for (i, copy) in part.copies.iter().enumerate() {
        let target =
            |p: Pos| copy.at + oriented_local(p - part.source.lo, part.source.size(), copy.orientation);
        let conflict = |p: Pos| {
            let q = target(p);
            let actual = w.get(q);
            let expected = oriented_state(before.get(p), copy.orientation);
            if copy.overrides.iter().any(|b| b.has(q - copy.at)) {
                Some("exception")
            } else if site.as_ref().is_some_and(|s| s.protects(q)) {
                Some("protected")
            } else if w.tile(q).is_some() {
                Some("block data")
            } else if actual.is_air() && site.as_ref().is_some_and(|s| !s.terrain.get(q).is_air()) {
                Some("survey")
            } else if w.intent.clears(q) {
                Some("clear instruction")
            } else if !matches_copy_state(actual.resolved(), expected.resolved(), true) {
                Some("different block")
            } else {
                None
            }
        };
        if let Some((p, reason)) = changed.iter().find_map(|p| Some((*p, conflict(*p)?))) {
            skipped += 1;
            if conflicts.len() < 8 {
                conflicts.push(json!({"copy_index": i, "at": point(target(p)), "reason": reason}));
            }
            continue;
        }
        for p in &changed {
            let q = target(*p);
            check_sections(w, q)?;
            w.put(q, oriented_state(w.get(*p), copy.orientation))?;
            updated += 1;
        }
    }
    out["source"] = changed.len().into();
    out["linked"] = updated.into();
    out["skipped"] = (out["skipped"].as_u64().unwrap_or(0) + (skipped * changed.len()) as u64).into();
    if skipped > 0 {
        out["skipped_copies"] = skipped.into();
        out["conflicts"] = conflicts.into();
    }
    Ok(())
}
