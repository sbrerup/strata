//! Bounded answers about a project: cells, materials, checks and routes.
//!
//! Reads name states without "minecraft:". Checks, materials and inventories keep it.

pub mod blocks;
mod region;

pub use blocks::lookup;
pub use region::{region, region_in};

use crate::notes;
use rustc_hash::FxHashMap;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BinaryHeap};
use strata_build::district::{self, Settings};
use strata_core::objects::delivery_bounds;
use strata_core::parts::{fold_name, take_utf16};
use strata_core::survey::{Survey, site_block, survey};
use strata_core::{Area, Id, LIMIT, Pos, Result, World, fail, reading_order};
use strata_plan::checks::check_project;
use strata_plan::materials::Materials;
use strata_plan::revisions::compare_each;
use strata_plan::routes::{WalkOptions, WalkRoute, trace_route};

/// `[x, y, z]`
pub fn point(p: Pos) -> Value {
    json!([p.x, p.y, p.z])
}
/// `[[x, y, z], [x, y, z]]`, or `[]` when there is nothing.
pub fn bounds(a: Area) -> Value {
    if a.valid() { json!([point(a.lo), point(a.hi)]) } else { json!([]) }
}
/// A whole number, also when it is written as `5.0`.
pub fn whole(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 9e15).map(|n| n as i64))
}
/// A number without a decimal point when it is whole.
pub fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 { json!(n as i64) } else { json!(n) }
}
pub fn position(v: &Value) -> Result<Pos> {
    let Some([x, y, z]) = v.as_array().map(Vec::as_slice) else {
        fail!("Use three coordinates [x, y, z].");
    };
    let axis = |v| match whole(v) {
        Some(n) if n.abs() <= i64::from(LIMIT) => Ok(n as i32),
        _ => fail!("Use an integer from -30000000 to 30000000 for each coordinate."),
    };
    Ok(Pos::new(axis(x)?, axis(y)?, axis(z)?))
}
/// The box between two corners in any order.
pub fn read_area(v: &Value) -> Result<Area> {
    let Some([a, b]) = v.as_array().map(Vec::as_slice) else { fail!("Use two corners for the area.") };
    Ok(Area::new(position(a)?, position(b)?))
}
pub(crate) fn flag(args: &Value, key: &str) -> bool {
    args[key].as_bool().unwrap_or(false)
}
pub(crate) fn has(args: &Value, key: &str) -> bool {
    args.get(key).is_some()
}
/// The start of a text, no longer than `limit` UTF-16 units.
pub(crate) fn cut(text: &str, limit: usize) -> &str {
    take_utf16(text, limit)
}
/// Which rows of a long answer to give.
pub(crate) struct Page {
    pub offset: usize,
    pub limit: usize,
}
impl Page {
    pub fn of(args: &Value, usual: usize) -> Self {
        let count = |key: &str, usual| whole(&args[key]).map_or(usual, |n| n.max(0) as usize);
        Self { offset: count("offset", 0), limit: count("limit", usual) }
    }
    pub fn holds(&self, i: usize) -> bool {
        i >= self.offset && i - self.offset < self.limit
    }
    /// Say how many rows there are, and where the next page starts.
    pub fn close(&self, out: &mut Value, shown: usize, total: usize) {
        out["total"] = total.into();
        if self.offset + shown < total {
            out["next_offset"] = (self.offset + shown).into();
        }
    }
}

/// Everything a project holds: blocks, clear instructions, objects and its survey.
pub fn visible_bounds(w: &World) -> Result<Area> {
    let mut all = delivery_bounds(w);
    if let Some(site) = survey(w)? {
        all.include(site.terrain.bounds());
    }
    Ok(all)
}
/// The part that a uid or a name stands for.
pub fn part_index(w: &World, name: &str) -> Result<usize> {
    let name = name.trim();
    let wanted = fold_name(name);
    let found = w.parts.iter().position(|p| p.uid == name);
    if let Some(i) = found.or_else(|| w.parts.iter().position(|p| fold_name(&p.name) == wanted)) {
        return Ok(i);
    }
    let mut near: Vec<&str> = Vec::new();
    for part in w.parts.iter() {
        if near.len() < 6 || fold_name(&part.name).contains(&wanted) {
            near.push(&part.name);
        }
    }
    near.truncate(8);
    let hint = match near.as_slice() {
        [] => "Give an explicit area.".into(),
        names => format!("Available parts include {}.", names.join(", ")),
    };
    fail!("No part named {}. {hint}", cut(name, 80))
}
/// The region that `area`, `part`, the selection or the whole project stands for.
pub fn scope(w: &World, args: &Value) -> Result<Area> {
    if let Some(area) = args.get("area") {
        return read_area(area);
    }
    if let Some(part) = args.get("part") {
        return Ok(w.parts[part_index(w, part.as_str().unwrap_or(""))?].source);
    }
    match w.selection {
        Some(area) => Ok(area),
        None => visible_bounds(w),
    }
}

/// The settings of the waterfront, without the cells it owns.
fn settings(w: &World) -> Result<Option<Settings>> {
    w.extensions.get("Waterfront").map(Settings::load).transpose()
}
/// Keys `district` and `routes`, or nothing without a waterfront.
fn district_context(w: &World) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    let Some(s) = settings(w)? else { return Ok(out) };
    let way = |a: district::Access| {
        json!({
            "name": a.name, "start": point(a.start), "finish": point(a.finish), "area": bounds(a.area),
        })
    };
    out.insert("routes".into(), district::accesses(&s).into_iter().map(way).collect());
    let roof = usize::try_from(s.roof).ok().and_then(|i| district::ROOF_BLOCKS.get(i));
    out.insert(
        "district".into(),
        json!({ "raise": s.raise, "street": s.street(), "floors": s.floors, "roof": roof }),
    );
    Ok(out)
}
fn protected(site: Option<&Survey>) -> Value {
    site.into_iter().flat_map(|s| &s.protected).map(|a| bounds(*a)).collect()
}

/// The answer of `inspect_project` with `summary`.
pub fn summary(w: &World) -> Result<Value> {
    const PARTS: usize = 32;
    let part = |p: &strata_core::Part| {
        let mut row = json!({ "name": p.name, "area": bounds(p.source) });
        if !p.copies.is_empty() {
            row["copies"] = p.copies.len().into();
        }
        row
    };
    let mut out = json!({
        "title": cut(&w.title, 200),
        "blocks": w.count,
        "bounds": bounds(visible_bounds(w)?),
        "selection": w.selection.map(bounds),
        "parts": w.parts.iter().take(PARTS).map(part).collect::<Value>(),
    });
    if !w.entities.is_empty() {
        out["objects"] = w.entities.len().into();
    }
    if w.parts.len() > PARTS {
        out["part_count"] = w.parts.len().into();
    }
    if let Some(site) = survey(w)? {
        out["survey"] = true.into();
        out["protected"] = protected(Some(&site));
    }
    let mut district = district_context(w)?;
    if let (Some(settings), Some(Value::Array(routes))) =
        (district.remove("district"), district.remove("routes"))
    {
        out["district"] = settings;
        out["route_names"] = routes.into_iter().map(|mut r| r["name"].take()).collect();
    }
    Ok(out)
}
/// Title, sizes, selection, parts, materials, prices and notes for whoever writes a plan.
/// The materials are those of the area, else of the selection, else of everything.
pub fn context(w: &World, area: Option<Area>) -> Result<Value> {
    let visible = visible_bounds(w)?;
    let mut out = inspect(w, area.or(w.selection).unwrap_or(visible), 0)?;
    if let Some(fields) = out.as_object_mut() {
        fields.remove("samples");
        fields.append(&mut district_context(w)?);
    }
    let part = |p: &strata_core::Part| {
        json!({
            "uid": p.uid,
            "name": p.name,
            "area": bounds(p.source),
            "copies": p.copies.len(),
            "exceptions": p.copies.iter().filter(|c| !c.overrides.is_empty()).count(),
        })
    };
    let mut notes = notes::notes(w);
    let note = |key: &str| (key.to_owned(), Value::from(notes.remove(key).unwrap_or_default()));
    out["title"] = cut(&w.title, 200).into();
    out["blocks"] = w.count.into();
    out["bounds"] = bounds(visible);
    out["selection"] = w.selection.map(bounds).into();
    out["parts"] = w.parts.iter().map(part).collect();
    out["protected"] = protected(survey(w)?.as_deref());
    out["prices"] = notes::prices(w).into_iter().map(|(id, price)| (id, number(price))).collect();
    out["memory"] = ["style", "palette", "brief", "decisions"].map(note).into_iter().collect();
    Ok(out)
}

/// The survey where no block and no clear instruction covers it.
fn visit_terrain(w: &World, site: &Survey, area: Area, mut each: impl FnMut(Pos, Id)) {
    site.terrain.visit(area, |p, id| {
        if w.get(p).is_air() && !w.intent.clears(p) {
            each(p, id);
        }
    });
}
/// The lowest cells of a layer.
struct Lowest {
    limit: usize,
    heap: BinaryHeap<((i32, i32, i32), Id)>,
}
impl Lowest {
    fn new(limit: usize) -> Self {
        Self { limit, heap: BinaryHeap::new() }
    }
    fn add(&mut self, p: Pos, id: Id) {
        let key = (reading_order(p), id);
        if self.heap.len() < self.limit {
            self.heap.push(key);
        } else if self.heap.peek().is_some_and(|top| key < *top) {
            self.heap.pop();
            self.heap.push(key);
        }
    }
    fn rows(self) -> impl Iterator<Item = Value> {
        let row = |((y, z, x), id): ((i32, i32, i32), Id)| json!({ "at": [x, y, z], "state": id.name() });
        self.heap.into_sorted_vec().into_iter().map(row)
    }
}
/// Counts and sample states of a region, with the survey that shows there. Samples are
/// the lowest cells, of the design first.
pub fn inspect(w: &World, area: Area, samples: usize) -> Result<Value> {
    survey_of(w, area, samples, true)
}
fn survey_of(w: &World, area: Area, samples: usize, with_site: bool) -> Result<Value> {
    let site = if with_site { survey(w)? } else { None };
    let mut counts: FxHashMap<Id, i64> = FxHashMap::default();
    let mut design = Lowest::new(samples);
    w.visit(area, |p, id| {
        *counts.entry(id).or_default() += 1;
        design.add(p, id);
    });
    let mut terrain = Lowest::new(samples - design.heap.len());
    if let Some(site) = &site {
        visit_terrain(w, site, area, |p, id| {
            *counts.entry(id).or_default() += 1;
            terrain.add(p, id);
        });
    }
    let occupied: i64 = counts.values().sum();
    // Some items take their name from the first state counted.
    let counts: BTreeMap<Id, i64> = counts.into_iter().collect();
    let materials = Materials::of_states(counts);
    Ok(json!({
        "scope": bounds(area),
        "dimensions": point(area.size()),
        "materials": materials.blocks,
        "occupied": occupied,
        "samples": design.rows().chain(terrain.rows()).collect::<Value>(),
        "inventory": materials.inventory,
    }))
}

/// The build check of one region, as in `check_build`. Blocks outside the region and the
/// survey count as support unless it is `standalone`.
pub fn check(w: &World, area: Area, standalone: bool, summary: bool) -> Result<Value> {
    const FINDINGS: usize = 32;
    let report = check_project(w, area, standalone, 0)?;
    let finding = |i: &strata_plan::checks::Issue| json!({ "position": point(i.at), "reason": i.reason, "block": i.id.name() });
    let mut out = json!({
        "checked": report.checked,
        "issues": report.count,
        "findings": report.issues.iter().take(FINDINGS).map(finding).collect::<Value>(),
    });
    if !summary {
        let mut all = survey_of(w, area, 0, !standalone)?;
        out["materials"] = all["materials"].take();
        out["inventory"] = all["inventory"].take();
    }
    Ok(out)
}
/// One walking route, as in `trace_route`, and the route itself to draw it. The answer
/// also has the `area` that was searched.
pub fn route(w: &World, args: &Value) -> Result<(Value, WalkRoute)> {
    let area = if has(args, "name") { Area::EMPTY } else { scope(w, args)? };
    route_in(w, area, args)
}
/// The same, in an area that is already known. A saved route brings its own.
pub fn route_in(w: &World, area: Area, args: &Value) -> Result<(Value, WalkRoute)> {
    let (mut area, mut start, mut finish, mut saved) = (area, &args["start"], &args["finish"], None);
    let ends;
    if let Some(name) = args.get("name") {
        let name = name.as_str().unwrap_or("").trim();
        let ways = settings(w)?.map_or(Vec::new(), |s| district::accesses(&s));
        let Some(way) = ways.into_iter().find(|a| fold_name(&a.name) == fold_name(name)) else {
            fail!("Unknown route {}. Inspect saved routes or give start and finish.", cut(name, 80));
        };
        area = way.area;
        ends = [point(way.start), point(way.finish)];
        (start, finish, saved) = (&ends[0], &ends[1], Some(way.name));
    }
    let on = |key: &str| args[key].as_bool().unwrap_or(true);
    let options = WalkOptions { open_doors: on("doors"), ladders: on("ladders") };
    let site = survey(w)?;
    let read = |p| site_block(w, site.as_deref(), p);
    let walk = trace_route(read, area, position(start)?, position(finish)?, options)?;
    let mut out = json!({
        "reachable": walk.found(),
        "start": start,
        "finish": finish,
        "horizontal": walk.length.map_or(-1, |n| n as i64),
        "vertical": walk.vertical,
        "uncertain": walk.uncertain.len(),
        "reason": walk.reason,
        "area": bounds(area),
    });
    if let Some(name) = saved {
        out["name"] = name.into();
    }
    if let Some(p) = walk.obstacle {
        out["obstacle"] = point(p);
        out["protected"] = site.as_ref().is_some_and(|s| s.protects(p)).into();
        out["obstacle_block"] = read(p).name().into();
    }
    Ok((out, walk))
}

/// Counts of each "this block became that one", as many kinds as fit.
struct Transitions {
    limit: usize,
    counts: BTreeMap<(&'static str, &'static str), i64>,
    more: bool,
}
impl Transitions {
    fn new(limit: usize) -> Self {
        Self { limit, counts: BTreeMap::new(), more: false }
    }
    fn add(&mut self, before: Id, after: Id) {
        let key = (state_name(before), state_name(after));
        if let Some(n) = self.counts.get_mut(&key) {
            *n += 1;
        } else if self.counts.len() < self.limit {
            self.counts.insert(key, 1);
        } else {
            self.more = true;
        }
    }
    fn write(self, out: &mut Value) {
        let row = |((before, after), count)| json!({ "before": before, "after": after, "count": count });
        out["transitions"] = self.counts.into_iter().map(row).collect();
        if self.more {
            out["transitions_truncated"] = true.into();
        }
    }
}
/// "oak_stairs[facing=west]"
fn state_name(id: Id) -> &'static str {
    id.name().strip_prefix("minecraft:").unwrap_or(id.name())
}
/// How two projects differ, as in the `diff` command.
pub fn compare(before: &World, after: &World) -> Result<Value> {
    let (mut transitions, mut extent, mut data_only) = (Transitions::new(64), Area::EMPTY, 0);
    let changes = compare_each(before, after, |p, _| {
        extent.add(p);
        let (a, b) = (before.get(p), after.get(p));
        let data = || before.tile(p).is_some() || after.tile(p).is_some();
        if !a.is_air() && !b.is_air() && (a == b || (data() && a.resolved() == b.resolved())) {
            data_only += 1;
        }
        // Clear instructions are counted on their own.
        if !a.is_air() || !b.is_air() {
            transitions.add(a, b);
        }
    })?;
    // Replaying a plan gives new ids to the same parts.
    let uids = |p: &strata_core::Part| {
        let copies = p.copies.iter().map(|c| c.uid.clone()).collect::<Vec<_>>();
        (p.uid.clone(), copies)
    };
    let layout = |p: &strata_core::Part| {
        let mut p = p.clone();
        p.uid.clear();
        p.copies.iter_mut().for_each(|c| c.uid = None);
        p
    };
    let differ = |same: &dyn Fn(&strata_core::Part, &strata_core::Part) -> bool| {
        let (a, b) = (&before.parts, &after.parts);
        changes.parts && (a.len() != b.len() || a.iter().zip(b.iter()).any(|(a, b)| !same(a, b)))
    };
    let parts = differ(&|a, b| layout(a) == layout(b));
    let metadata = before.title != after.title
        || before.author != after.author
        || before.description != after.description
        || before.data_version != after.data_version
        || before.extensions != after.extensions
        || before.intent != after.intent;
    let mut out = json!({
        "before_blocks": before.count,
        "after_blocks": after.count,
        "added": changes.added,
        "removed": changes.removed,
        "replaced": changes.updated,
        "changedIntent": changes.changed_intent,
        "objectsChanged": changes.objects,
        "partsChanged": parts,
        "partIdsChanged": differ(&|a, b| uids(a) == uids(b)),
        "metadataChanged": metadata,
        "same_design": !extent.valid() && !parts && !changes.objects,
    });
    if data_only > 0 {
        out["data_only"] = data_only.into();
    }
    if extent.valid() {
        out["extent"] = bounds(extent);
        out["samples"] = changes.samples.iter().take(8).map(|p| point(*p)).collect();
    }
    transitions.write(&mut out);
    Ok(out)
}
