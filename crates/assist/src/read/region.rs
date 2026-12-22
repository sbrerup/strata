//! The `read_region` tool: one map, list or search for each call.

use super::blocks::{Filter, SYMBOLS};
use super::{Page, Transitions, bounds, cut, flag, has, number, part_index, point, position};
use super::{scope, state_name, visible_bounds, whole};
use rustc_hash::FxHashMap;
use serde_json::{Value, json};
use std::sync::Arc;
use strata_core::parts::{compare_copies, oriented_local, utf16_len};
use strata_core::survey::{Survey, survey};
use strata_core::{Area, Id, Pos, Result, Tag, World, fail, local};
use strata_plan::manifest::furnishing_tasks;
use strata_plan::revisions::{CellChange, compare_each};

const MAX_MAP: f64 = 16_384.0;
const MAX_SIDE: i32 = 128;
/// Rows of sampled positions and boxes in one answer.
const SAMPLES: usize = 32;
const FEW: usize = 16;

/// The `read_region` tool. `baseline` is the project behind a draft, for `changes`. A
/// draft is read where it changes something unless the question names a region.
pub fn region(w: &World, baseline: Option<&World>, args: &Value) -> Result<Value> {
    let named = has(args, "area") || has(args, "part") || has(args, "points");
    let mut usual = None;
    if let (Some(before), false) = (baseline, named || whole_project(args)) {
        let mut extent = Area::EMPTY;
        compare_each(before, w, |p, _| extent.add(p))?;
        usual = Some(extent).filter(Area::valid);
    }
    region_in(w, baseline, usual, args)
}
/// Searches also have to find what lies outside a draft or a selection.
fn whole_project(args: &Value) -> bool {
    has(args, "block") || flag(args, "details")
}
/// The same when the extent of the draft is already known.
pub fn region_in(w: &World, baseline: Option<&World>, usual: Option<Area>, args: &Value) -> Result<Value> {
    let named = has(args, "area") || has(args, "part");
    let mut area = match usual {
        _ if has(args, "points") => Area::EMPTY,
        _ if whole_project(args) && !named => visible_bounds(w)?,
        Some(area) if !named && area.valid() => area,
        _ => scope(w, args)?,
    };
    let refuse = |keys: &[&str]| keys.iter().any(|k| has(args, k));
    let reader = Reader { w, site: survey(w)?, design_only: flag(args, "design_only") };
    if has(args, "transition_limit") && !flag(args, "changes") {
        fail!("Use transition_limit with changes=true.");
    }
    if has(args, "verify") && !flag(args, "copies") {
        fail!("Use verify with a part and copies=true.");
    }
    if flag(args, "details") && refuse(&["points", "copies", "block", "changes", "design_only"]) {
        fail!("Use details with an optional region, level and paging.");
    }
    let before = if flag(args, "changes") {
        let Some(before) = baseline else { fail!("Use changes=true with a proposal_id or --draft.") };
        if refuse(&["points", "copies", "block", "design_only"]) {
            fail!("Use changes with an optional region, level and paging.");
        }
        Some(before)
    } else {
        None
    };
    if let Some(points) = args.get("points") {
        if refuse(&["area", "part", "y", "copies", "block", "limit", "offset"]) {
            fail!("Use points without a region, search filter or paging.");
        }
        let cells = points.as_array().into_iter().flatten().map(|p| Ok(reader.cell(position(p)?, true)));
        return Ok(json!({ "cells": cells.collect::<Result<Vec<_>>>()? }));
    }
    if flag(args, "copies") {
        if refuse(&["y", "block", "design_only"]) {
            fail!("List copies by part without a level or block filter.");
        }
        return copies(w, args);
    }
    if let Some(y) = args.get("y") {
        let y = whole(y).unwrap_or(0).clamp(i32::MIN.into(), i32::MAX.into()) as i32;
        if named && (y < area.lo.y || y > area.hi.y) {
            fail!("The chosen Y level is outside the region.");
        }
        (area.lo.y, area.hi.y) = (y, y);
    }
    if let Some(before) = before {
        return changes(before, w, area, args);
    }
    if flag(args, "details") {
        return details(w, area, args);
    }
    if has(args, "block") {
        return reader.find(area, args);
    }
    if refuse(&["offset", "limit"]) {
        fail!("Paging requires a block search, copies, details or draft changes.");
    }
    reader.map(area)
}

/// Text, stock and objects, in the order of the furnishing manifest. Shows only what a
/// builder can see, never raw data or click events.
fn details(w: &World, area: Area, args: &Value) -> Result<Value> {
    let page = Page::of(args, 32);
    let tasks = furnishing_tasks(w, Some(area), 32_768)?;
    let mut rows = Vec::new();
    for task in tasks.iter().skip(page.offset).take(page.limit) {
        let mut row = json!({ "at": point(task.at), "kind": task.category, "item": cut(&task.item, 120) });
        let mut note = true;
        let mut short = false;
        match task.category {
            "Stock" => {
                row["slot"] = task.index.into();
                row["quantity"] = task.quantity.into();
            }
            "Sign" => {
                let none = Arc::default();
                let tile = w.tile(task.at).unwrap_or(&none);
                let (side, key) =
                    if task.index == 0 { ("front", "front_text") } else { ("back", "back_text") };
                let nothing = Tag::default();
                let face = tile.get(key).unwrap_or(&nothing);
                let lines = face.list_of("messages");
                note = lines.iter().any(|l| l.kind() == Tag::MAP);
                row["side"] = side.into();
                if tile.int("is_waxed", 0) != 0 {
                    row["waxed"] = true.into();
                }
                if face.int("has_glowing_text", 0) != 0 {
                    row["glowing"] = true.into();
                }
                row["color"] = cut(face.text("color"), 32).into();
                let words = |l: &'_ Tag| l.as_str().unwrap_or(l.text("text")).to_owned();
                let lines: Vec<String> = lines.iter().map(words).collect();
                short = lines.len() > 4 || lines.iter().take(4).any(|l| utf16_len(l) > 128);
                row["lines"] = lines.iter().take(4).map(|l| cut(l, 128)).collect();
            }
            _ if task.quantity != 1 => row["quantity"] = task.quantity.into(),
            _ => {}
        }
        if note {
            row["note"] = cut(&task.instruction, 512).into();
            short |= utf16_len(&task.instruction) > 512;
        }
        if short {
            row["truncated"] = true.into();
        }
        rows.push(row);
    }
    let shown = rows.len();
    let mut out = json!({ "scope": bounds(area), "details": rows });
    page.close(&mut out, shown, tasks.len());
    Ok(out)
}
/// The copies of one part, and with `verify` how far each one is behind its source.
fn copies(w: &World, args: &Value) -> Result<Value> {
    let name = args["part"].as_str().unwrap_or("");
    if name.is_empty() {
        fail!("Give a source part name or UID to list copies.");
    }
    let part = &w.parts[part_index(w, name)?];
    let behind = if flag(args, "verify") { Some(compare_copies(w, part, true)?) } else { None };
    let page = Page::of(args, FEW);
    let mut rows = Vec::new();
    for (i, copy) in part.copies.iter().enumerate().skip(page.offset).take(page.limit) {
        let mut row = json!({ "index": i, "area": bounds(part.copy_area(i)) });
        if let Some(behind) = &behind {
            row["pending_updates"] = behind.per_copy[i].into();
        }
        orientation(&mut row, copy.orientation);
        if !copy.overrides.is_empty() {
            let kept = copy.overrides.iter().take(FEW).map(|b| bounds(b.moved(copy.at)));
            row["exceptions"] = kept.collect();
            row["exception_count"] = copy.overrides.len().into();
        }
        rows.push(row);
    }
    let shown = rows.len();
    let mut out = json!({ "part": part.name, "source": bounds(part.source), "copies": rows });
    if let Some(pivot) = part.pivot_twice {
        let middle = part.source.lo.as_dvec3() + pivot.as_dvec3() * 0.5;
        out["pivot"] = middle.to_array().map(number).to_vec().into();
    }
    if let Some(behind) = behind {
        out["exception_count"] = part.copies.iter().map(|c| c.overrides.len()).sum::<usize>().into();
        out["pending_updates"] = behind.total().into();
        out["update_sample"] = behind.sample.iter().take(FEW).map(|p| point(*p)).collect();
    }
    page.close(&mut out, shown, part.copies.len());
    Ok(out)
}
fn orientation(row: &mut Value, o: u8) {
    if o & 4 != 0 {
        row["mirror"] = "x".into();
    }
    if o & 3 != 0 {
        row["turns"] = (o & 3).into();
    }
}
/// What a draft changes in the design. The kinds of change cover the whole region, not
/// only the rows shown.
fn changes(before: &World, after: &World, area: Area, args: &Value) -> Result<Value> {
    let page = Page::of(args, FEW);
    let kinds = whole(&args["transition_limit"]).map_or(FEW, |n| n.max(0) as usize);
    let (mut cells, mut transitions) = (Vec::new(), Transitions::new(kinds));
    let (mut total, mut data_only) = (0, 0);
    compare_each(before, after, |p, change| {
        if change == CellChange::Clear || !area.has(p) {
            return;
        }
        let (from, to) = (before.get(p), after.get(p));
        transitions.add(from, to);
        data_only += usize::from(from == to);
        if page.holds(total) {
            let mut cell = json!({ "at": point(p), "before": state_name(from), "after": state_name(to) });
            if from == to {
                cell["data_only"] = true.into();
            }
            cells.push(cell);
        }
        total += 1;
    })?;
    let shown = cells.len();
    let mut out = json!({ "scope": bounds(area), "layer": "design", "cells": cells });
    if data_only > 0 {
        out["data_only"] = data_only.into();
    }
    transitions.write(&mut out);
    page.close(&mut out, shown, total);
    Ok(out)
}

struct Reader<'a> {
    w: &'a World,
    site: Option<Arc<Survey>>,
    design_only: bool,
}
impl Reader<'_> {
    /// The survey at a cell, whatever covers it.
    fn ground(&self, p: Pos) -> Id {
        self.site.as_ref().map_or(Id::AIR, |s| s.terrain.get(p))
    }
    /// The block that shows at a cell, and whether it belongs to the survey.
    fn at(&self, p: Pos) -> (Id, bool) {
        let id = self.w.get(p);
        if !id.is_air() || self.design_only {
            return (id, false);
        }
        let ground = self.ground(p);
        if ground.is_air() || self.w.intent.clears(p) { (Id::AIR, false) } else { (ground, true) }
    }
    fn has_data(&self, p: Pos, terrain: bool) -> bool {
        let layer = self.site.as_ref().filter(|_| terrain).map_or(self.w, |s| &s.terrain);
        layer.tile(p).is_some()
    }
    fn cell(&self, p: Pos, with_link: bool) -> Value {
        let (id, terrain) = self.at(p);
        let source = match (id.is_air(), terrain) {
            (false, true) => "survey",
            (false, false) => "design",
            _ if self.w.intent.clears(p) => "clear",
            _ => "empty",
        };
        let mut cell = json!({ "at": point(p), "state": state_name(id), "source": source });
        if self.site.as_ref().is_some_and(|s| s.protects(p)) {
            cell["protected"] = true.into();
        }
        if self.has_data(p, terrain) {
            cell["block_data"] = true.into();
        }
        let ground = self.ground(p);
        if !ground.is_air() && !terrain {
            cell["underlying_survey"] = state_name(ground).into();
        }
        if with_link && let Some(link) = self.link(p, id) {
            cell["link"] = link;
        }
        cell
    }
    /// The linked part that a cell belongs to, and the cell of the source it repeats.
    fn link(&self, p: Pos, id: Id) -> Option<Value> {
        // Linked regions cannot overlap, so the first one is the only one.
        let linked = self.w.parts.iter().filter(|part| !part.copies.is_empty());
        let (part, i) = linked
            .flat_map(|part| part.occurrences().enumerate().map(move |(i, b)| (part, i, b)))
            .find_map(|(part, i, b)| b.has(p).then_some((part, i)))?;
        let mut link = json!({ "part": part.name, "source_at": point(p) });
        let Some(i) = i.checked_sub(1) else { return Some(link) };
        let (copy, area) = (&part.copies[i], part.copy_area(i));
        let o = copy.orientation;
        // A mirrored copy undoes itself. Only a plain turn has to go the other way.
        let back = if o & 4 != 0 { o } else { (4 - (o & 3)) & 3 };
        let inside = p - area.lo;
        let source = part.source.lo + oriented_local(inside, area.size(), back);
        link["copy_index"] = i.into();
        link["source_at"] = point(source);
        if o != 0 || self.w.get(source) != id {
            link["source_state"] = state_name(self.w.get(source)).into();
        }
        orientation(&mut link, o);
        if copy.overrides.iter().any(|b| b.has(inside)) {
            link["exception"] = true.into();
        }
        Some(link)
    }
    /// Layers of letters, in the same shape that a `pattern` step takes.
    fn map(&self, area: Area) -> Result<Value> {
        if !area.valid() || area.size().max_element() > MAX_SIDE || area.volume() > MAX_MAP {
            fail!(
                "Map at most 16,384 cells and 128 per axis. Give a smaller area, one y level, a block filter \
                 or points."
            );
        }
        let (mut palette, mut survey_keys, mut data) = (Vec::new(), Vec::new(), Vec::new());
        let (mut occupied, mut any_clear) = (0, false);
        let mut mask = String::with_capacity(area.volume() as usize);
        // The survey gets its own letters, also for a state that the design has too.
        let mut letters: FxHashMap<(Id, bool), char> = FxHashMap::default();
        let mut layers = Vec::new();
        for y in area.lo.y..=area.hi.y {
            let mut rows = Vec::new();
            for z in area.lo.z..=area.hi.z {
                let mut row = String::new();
                for x in area.lo.x..=area.hi.x {
                    let p = Pos::new(x, y, z);
                    let (id, terrain) = self.at(p);
                    if id.is_air() {
                        let clear = self.w.intent.clears(p);
                        any_clear |= clear;
                        mask.push(if clear { '1' } else { '0' });
                        row.push('.');
                        continue;
                    }
                    occupied += 1;
                    mask.push('0');
                    let letter = match letters.get(&(id, terrain)) {
                        Some(letter) => *letter,
                        None => {
                            let Some(letter) = SYMBOLS.chars().nth(palette.len()) else {
                                fail!(
                                    "Map fewer than 63 distinct states. Reduce the region or request points."
                                );
                            };
                            if terrain {
                                survey_keys.push(letter.to_string());
                            }
                            palette.push(state_name(id));
                            letters.insert((id, terrain), letter);
                            letter
                        }
                    };
                    row.push(letter);
                    if data.len() < SAMPLES && self.has_data(p, terrain) {
                        data.push(point(p));
                    }
                }
                rows.push(row);
            }
            layers.push(rows);
        }
        let mut out = json!({
            "origin": point(area.lo),
            "dimensions": point(area.size()),
            "occupied": occupied,
            "key": &SYMBOLS[..palette.len()],
            "palette": palette,
            "layers": layers,
            "order": "layers +Y, rows +Z, columns +X, . empty",
        });
        if !survey_keys.is_empty() {
            out["survey_keys"] = survey_keys.into();
        }
        if !data.is_empty() {
            out["block_data_sample"] = data.into();
        }
        if any_clear {
            out["clear_mask_yzx"] = mask.into();
        }
        let boxes = self.site.iter().flat_map(|s| &s.protected).filter(|b| b.intersects(area));
        let boxes: Vec<_> = boxes.map(|b| bounds(*b)).collect();
        if !boxes.is_empty() {
            out["protected"] = boxes.into();
        }
        Ok(out)
    }
    /// Every place of one block, the design before the survey.
    fn find(&self, area: Area, args: &Value) -> Result<Value> {
        let filter = Filter::new(args["block"].as_str().unwrap_or("").trim())?;
        if filter.id == "minecraft:air" {
            fail!("Use a map or points to inspect empty cells.");
        }
        let page = Page::of(args, FEW);
        let (mut cells, mut total) = (Vec::new(), 0);
        let mut search = |layer: &World, terrain: bool| {
            // Sorted sections keep the pages in order without a list of every match.
            let meets = |key: &Pos| area.intersects(Area::of_section(*key));
            for key in layer.sorted_sections().into_iter().filter(meets) {
                for (i, _) in layer.chunks[&key].blocks().filter(|(_, id)| filter.matches(*id)) {
                    let p = key * 16 + local(i);
                    if !area.has(p) || (terrain && (!self.w.get(p).is_air() || self.w.intent.clears(p))) {
                        continue;
                    }
                    if page.holds(total) {
                        cells.push(self.cell(p, false));
                    }
                    total += 1;
                }
            }
        };
        search(self.w, false);
        if let Some(site) = self.site.as_ref().filter(|_| !self.design_only) {
            search(&site.terrain, true);
        }
        let shown = cells.len();
        let mut out = json!({ "scope": bounds(area), "cells": cells });
        page.close(&mut out, shown, total);
        Ok(out)
    }
}
