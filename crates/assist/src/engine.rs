//! Runs the steps of a plan on a copy of the project, checks the result and says exactly
//! what would change.

use crate::ops::{self, cost, edit_source};
use crate::read::blocks::material;
use crate::read::{bounds, cut, flag, has, number, part_index, read_area, visible_bounds, whole};
use crate::{notes, read, schema};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use strata_build::district;
use strata_build::generators::{Design, Kind, generate};
use strata_build::resize::{Mode, Resize, resize};
use strata_core::connect::reconcile_edit_connections;
use strata_core::intent::Bits;
use strata_core::objects::{delivery_bounds, detail_loss};
use strata_core::parts::{utf16_len, validate_parts};
use strata_core::site::{site_changes, validate_site_edit};
use strata_core::survey::{Survey, survey};
use strata_core::world::{Chunk, same_cell};
use strata_core::{Area, Id, LIMIT, Pos, Result, World, coords, fail, legal, local, reading_order};
use strata_plan::materials::Materials;
use strata_plan::revisions::{adopt, compare};
use strata_plan::routes::WalkRoute;

const MAX_STEPS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub title: Option<String>,
    pub steps: Vec<Value>,
}
impl Plan {
    /// Reads `{"title": ..., "steps": [...]}` and refuses anything else. The steps
    /// themselves are checked when they run.
    pub fn read(plan: &Value) -> Result<Self> {
        let none = Map::new();
        let fields = plan.as_object().unwrap_or(&none);
        if let Some(other) = fields.keys().find(|k| *k != "title" && *k != "steps") {
            fail!("Unknown proposal field: {}", cut(other, 64));
        }
        let title = match fields.get("title") {
            None => None,
            Some(Value::String(title)) => Some(title.clone()),
            Some(_) => Some(String::new()),
        };
        let steps = fields.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
        let plan = Self { title, steps };
        plan.check()?;
        Ok(plan)
    }
    fn check(&self) -> Result {
        if self.title.as_ref().is_some_and(|t| t.trim().is_empty() || utf16_len(t) > 256) {
            fail!("Give a valid title of up to 256 characters.");
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            fail!("A proposal must contain 1–12 steps.");
        }
        Ok(())
    }
    pub fn to_value(&self) -> Value {
        let mut plan = json!({"steps": self.steps});
        if let Some(title) = &self.title {
            plan["title"] = title.as_str().into();
        }
        plan
    }
}

/// What a plan would do. Nothing in the project has changed yet.
pub struct Preview {
    /// The plan with the region of every step written out.
    pub plan: Plan,
    /// The project that the plan was tried on.
    pub baseline: World,
    /// The project as it would be.
    pub model: World,
    pub report: Value,
    /// Changed cells of each section, sorted by y, z and x.
    pub sections: Vec<(Pos, Bits)>,
    /// The first 2,048 changed cells.
    pub changed: Vec<Pos>,
    pub extent: Area,
    pub editable: bool,
    /// For every step, how many linked copies it could change as well.
    pub linked_copies: Vec<usize>,
    /// Walking routes that the steps traced and that still hold.
    pub routes: Vec<WalkRoute>,
}

/// Tries a plan on a copy of the project.
pub fn preview(world: &World, plan: &Plan) -> Result<Preview> {
    if world.active.is_some() {
        fail!("Finish the current edit before asking Assist.");
    }
    plan.check()?;
    let mut baseline = world.snapshot();
    baseline.selection = world.selection;
    let mut run = Run {
        source: world,
        model: baseline.clone(),
        steps: Vec::new(),
        milestones: Vec::new(),
        routes: Vec::new(),
        linked_copies: Vec::new(),
        inspected: Area::EMPTY,
        reviewed: Vec::new(),
    };
    (baseline.serial, baseline.revision) = (world.serial, world.revision);
    run.model.begin("Assist preview");
    for (i, step) in plan.steps.iter().enumerate() {
        if let Err(e) = run.step(step) {
            fail!("Step {} ({}): {e}", i + 1, cut(step["op"].as_str().unwrap_or(""), 40));
        }
    }
    run.finish(baseline, plan.title.clone())
}

struct Run<'a> {
    source: &'a World,
    model: World,
    /// The steps so far, with the area that a selection stood for.
    steps: Vec<Value>,
    milestones: Vec<Value>,
    routes: Vec<WalkRoute>,
    linked_copies: Vec<usize>,
    /// Everything that the steps so far worked on, for a check that follows them.
    inspected: Area,
    reviewed: ops::Reviewed,
}
impl Run<'_> {
    fn step(&mut self, step: &Value) -> Result {
        schema::validate_step(step)?;
        let op = step["op"].as_str().unwrap_or("");
        let edits = op != "check" && op != "route";
        if op != "replace" {
            for name in ["material", "trim", "from", "to"].iter().filter_map(|k| step[k].as_str()) {
                material(name.trim())?;
            }
        }
        if edits {
            self.routes.clear(); // Never show a route over later changes.
        }
        let afterwards = op == "check" && self.inspected.valid();
        let selection = match self.source.selection {
            _ if afterwards => Some(self.inspected),
            None if op != "generate" => self.model.selection,
            selection => selection,
        };
        let mut area = scope(&self.model, step, op, selection)?;
        let mut pinned = step.clone();
        let named = has(step, "part") || has(step, "area");
        if self.source.selection.is_some() && area.valid() && !named && op != "district" && !afterwards {
            pinned["area"] = bounds(area);
        }
        let w = &mut self.model;
        let mut out = match op {
            "generate" => place(w, &mut area, step)?,
            "replace" => ops::replace(w, area, step)?,
            "optimize" => ops::optimize(w, area, step)?,
            "resize" => stretch(w, area, step)?,
            "district" => revise(w, step)?,
            "detail" => {
                let out = ops::detail(w, self.source, &mut self.reviewed, step)?;
                area = w.selection.unwrap_or(area);
                out
            }
            "check" => read::check(w, area, flag(step, "standalone"), false)?,
            "route" => {
                let (out, walk) = read::route_in(w, area, step)?;
                area = read_area(&out["area"])?;
                self.routes.push(walk);
                out
            }
            "copy" => ops::copy(w, area, step)?,
            "transform" => ops::transform(w, area, step)?,
            "radial" => ops::radial(w, area, step)?,
            _ => ops::draw(w, &mut area, step)?,
        };
        if op == "replace" || op == "optimize" {
            w.selection = Some(area);
        }
        let part = if schema::can_include_copies(step) { edit_source(w, area, step)? } else { None };
        let part = part.map(|i| &w.parts[i]);
        self.linked_copies.push(part.map_or(0, |p| p.copies.len()));
        if edits {
            if let Some(part) = part.filter(|_| flag(step, "linked")) {
                part.occurrences().skip(1).for_each(|b| self.inspected.include(b));
            }
            self.inspected.include(area);
            self.inspected.include(w.selection.unwrap_or_default());
        }
        out["area"] = bounds(area);
        out["op"] = op.into();
        out["label"] = step["label"].as_str().unwrap_or(op).into();
        self.milestones.push(out);
        self.steps.push(pinned);
        Ok(())
    }

    /// The checks after the last step, the exact difference, and the report.
    fn finish(self, baseline: World, title: Option<String>) -> Result<Preview> {
        let Self { source, model: mut w, steps, milestones, routes, linked_copies, reviewed, .. } = self;
        let site = survey(&w)?;
        let ground = |p| site.as_ref().map_or(Id::AIR, |s| s.terrain.get(p));
        reconcile_edit_connections(&mut w, &ground, LIMIT)?;
        validate_parts(&w.parts)?;
        let mut loss = detail_loss(&w, None);
        for (p, data) in &reviewed {
            if w.get(*p) != source.get(*p) || w.tile(*p) != Some(data) {
                fail!("A later step modified a reviewed detail at {}.", coords(*p, ", "));
            }
            loss.cells.retain(|q| q != p);
        }
        if loss.count() > 0 {
            fail!("This proposal would discard or strand a detail. {}", loss.reason);
        }
        let new_intent = w.intent != source.intent;
        let Some(edit) = &w.active else { fail!("The preview has no edit.") };
        if !edit.changes.is_empty() || new_intent {
            check_site(&mut w)?;
        }
        let changed_intent = if new_intent { compare(source, &w)?.changed_intent } else { 0 };
        if changed_intent > 0 && !steps.iter().any(|s| s["op"] == "district") {
            fail!("Revise excavation instructions in Placement instructions before applying this change.");
        }
        let changes = Changes::between(source, &w, site.as_deref())?;
        let extent =
            if !changes.extent.valid() && changed_intent > 0 { w.intent.bounds() } else { changes.extent };
        let editable = changes.added + changes.removed + changes.replaced + changed_intent as usize > 0;
        if !editable && steps.iter().any(|s| s["op"] != "check" && s["op"] != "route") {
            fail!("This proposal makes no changes. Choose a different option.");
        }

        let prices = notes::prices(&w);
        let removed = Materials::of_states(changes.from).inventory;
        let required = Materials::of_states(changes.to).inventory;
        let mut report = read::check(&w, w.bounds(), false, true)?;
        report["blocks"] = w.count.into();
        report["added"] = changes.added.into();
        report["replaced"] = changes.replaced.into();
        report["removed"] = changes.removed.into();
        if changes.data_only > 0 {
            report["data_only"] = changes.data_only.into();
        }
        report["changedIntent"] = changed_intent.into();
        report["partsChanged"] = (source.parts != w.parts).into();
        report["objectsChanged"] = (source.entities != w.entities).into();
        report["extent"] = bounds(extent);
        report["costChange"] = number(cost(&required, &prices) - cost(&removed, &prices));
        report["removedItems"] = json!(removed);
        report["requiredItems"] = json!(required);
        report["editable"] = editable.into();
        let stock = stock_delta(&milestones);
        if !stock.is_empty() {
            report["stock_delta"] = json!(stock);
        }
        report["milestones"] = milestones.into();
        if editable && site.is_some() {
            let impact = site_changes(&w, delivery_bounds(&w))?;
            report["siteTotals"] = json!({
                "excavation": impact.excavation,
                "replacements": impact.replacements,
                "additions": impact.additions,
                "objects": impact.entities,
            });
        }
        w.commit();
        w.history.clear();
        w.dirty.clear();
        Ok(Preview {
            plan: Plan { title, steps },
            baseline,
            model: w,
            report,
            sections: changes.sections,
            changed: changes.first,
            extent,
            editable,
            linked_copies,
            routes,
        })
    }
}

/// The box that a step works on. Empty when the operation finds it out itself.
fn scope(w: &World, step: &Value, op: &str, selection: Option<Area>) -> Result<Area> {
    let own = match op {
        "pattern" | "detail" => true,
        "draw" => has(step, "points"),
        "route" => has(step, "name"),
        _ => false,
    };
    if own {
        return Ok(Area::EMPTY);
    }
    if let Some(area) = step.get("area") {
        return read_area(area);
    }
    if let Some(name) = step["part"].as_str() {
        return Ok(w.parts[part_index(w, name)?].source);
    }
    if op == "district" {
        return visible_bounds(w);
    }
    if let Some(area) = selection {
        return Ok(area);
    }
    let visible = visible_bounds(w)?;
    match op {
        "generate" if !visible.valid() => Ok(Area::sized(Pos::ZERO, kind(step)?.standard())),
        "check" | "route" => Ok(visible),
        _ => fail!("Select a region, provide bounds or choose a named part."),
    }
}
fn kind(step: &Value) -> Result<Kind> {
    Kind::parse(step["kind"].as_str().unwrap_or(""))
}
fn place(w: &mut World, area: &mut Area, step: &Value) -> Result<Value> {
    let kind = kind(step)?;
    let whole = |key: &str| whole(&step[key]).unwrap_or(0);
    let words = |key: &str| step[key].as_str().map(str::to_owned);
    if area.size().y == 1 && kind != Kind::Roof && kind != Kind::Floor {
        area.hi.y += kind.standard().y - 1;
    }
    if !legal(area.hi) || area.size().max_element() > 128 {
        fail!("Use a generation region of at most 128 blocks per axis.");
    }
    let design = Design {
        variant: whole("variant") as u8,
        seed: whole("seed") as u32,
        style: words("style").unwrap_or_default(),
        name: words("name").unwrap_or_default(),
        material: words("material"),
        trim: words("trim"),
        ..Design::new(kind)
    };
    let made = generate(w, *area, &design)?;
    let first = &w.parts[made.parts.start];
    match kind {
        Kind::Floor => area.hi.y = area.lo.y,
        Kind::Roof => area.add(first.source.hi),
        _ => {}
    }
    let out = json!({"part": first.name, "kind": kind.name(), "variant": design.variant});
    w.selection = Some(*area);
    Ok(out)
}
fn stretch(w: &mut World, area: Area, step: &Value) -> Result<Value> {
    let usual = Resize::default();
    let count = |key: &str, usual| whole(&step[key]).map_or(usual, |n| n as i32);
    let axis = step["axis"].as_str().and_then(|a| "xyz".find(a));
    let mode = match step["mode"].as_str().unwrap_or("stretch") {
        "repeat" => Some(Mode::Repeat),
        "stretch" => Some(Mode::Stretch),
        "roof" => Some(Mode::Roof),
        _ => None,
    };
    let (Some(axis), Some(mode)) = (axis, mode) else {
        fail!("Choose a resize axis and a supported mode.");
    };
    let spec = Resize {
        area,
        axis,
        mode,
        length: count("length", usual.length),
        start: count("fixedStart", usual.start),
        end: count("fixedEnd", usual.end),
        bay: count("bay", usual.bay),
        center_linked: step["centerLinked"].as_bool().unwrap_or(true),
        ..usual
    };
    let done = resize(w, &spec, &|w| Ok(validate_site_edit(w).map(drop)?))?;
    adopt(w, &done.world)?;
    w.selection = Some(done.area);
    Ok(json!({"after": bounds(done.area), "preserved": done.preserved, "links": done.links}))
}
/// Checks the complete project against its survey, not only what the edit touches.
fn check_site(w: &mut World) -> Result {
    let edit = w.active.take();
    let checked = validate_site_edit(w);
    w.active = edit;
    Ok(checked.map(drop)?)
}
fn revise(w: &mut World, step: &Value) -> Result<Value> {
    let setting = |key: &str| whole(&step[key]).map(|n| n as i32);
    let change = district::Revision {
        raise: setting("raise"),
        street: setting("street"),
        floors: setting("floors"),
        roof: step["roof"].as_str().map(str::to_owned),
    };
    let plan = district::revise(w, &change)?;
    w.selection = Some(plan.extent);
    Ok(json!({
        "entrances": plan.houses,
        "crossings": plan.crossings,
        "conflicts": plan.conflicts,
        "excavation": plan.excavation,
        "preserved": plan.preserved,
    }))
}

/// Every cell that the open edit really changed.
struct Changes {
    sections: Vec<(Pos, Bits)>,
    first: Vec<Pos>,
    extent: Area,
    added: usize,
    removed: usize,
    replaced: usize,
    data_only: usize,
    from: HashMap<Id, i64>,
    to: HashMap<Id, i64>,
}
impl Changes {
    fn between(source: &World, w: &World, site: Option<&Survey>) -> Result<Self> {
        let mut out = Self {
            sections: Vec::new(),
            first: Vec::new(),
            extent: Area::EMPTY,
            added: 0,
            removed: 0,
            replaced: 0,
            data_only: 0,
            from: HashMap::new(),
            to: HashMap::new(),
        };
        // The edit holds every section it touched as it was before.
        let edit = w.active.as_ref();
        let mut keys: Vec<Pos> = edit.into_iter().flat_map(|e| e.changes.keys().copied()).collect();
        keys.sort_unstable_by_key(|k| reading_order(*k));
        for key in keys {
            let (before, after) = (source.chunks.get(&key), w.chunks.get(&key));
            if match (before, after) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            } {
                continue;
            }
            let state = |chunk: Option<&Arc<Chunk>>, i| chunk.map_or(Id::AIR, |c| c.at(i));
            let data = [before, after].iter().flatten().any(|c| !c.tiles.is_empty());
            let mut mask = Bits::new(4096);
            for i in 0..4096 {
                let (a, b, p) = (state(before, i), state(after, i), key * 16 + local(i));
                if (a == b && (a.is_air() || !data))
                    || (!a.is_air() && !b.is_air() && same_cell(source, w, p))
                {
                    continue;
                }
                if site.is_some_and(|s| s.protects(p)) {
                    fail!("Protected cell at {}.", coords(p, ", "));
                }
                *match (a.is_air(), b.is_air()) {
                    (true, _) => &mut out.added,
                    (_, true) => &mut out.removed,
                    _ => &mut out.replaced,
                } += 1;
                if a == b {
                    out.data_only += 1;
                } else {
                    *out.from.entry(a).or_default() += 1;
                    *out.to.entry(b).or_default() += 1;
                }
                mask.set(i, true);
                out.extent.add(p);
                if out.first.len() < 2048 {
                    out.first.push(p);
                }
            }
            if mask.count() > 0 {
                out.sections.push((key, mask));
            }
        }
        Ok(out)
    }
}
/// What the stock edits add and take, item by item.
fn stock_delta(milestones: &[Value]) -> BTreeMap<&str, i64> {
    let mut stock = BTreeMap::new();
    for m in milestones.iter().filter(|m| m["op"] == "detail") {
        if let Some(item) = m["item"].as_str() {
            let count = |key: &str| m[key].as_i64().unwrap_or(0);
            *stock.entry(item).or_default() += count("after") - count("before");
        }
    }
    stock.retain(|_, n| *n != 0);
    stock
}

/// Take over a preview inside the open edit of the project it was made from.
pub fn accept(w: &mut World, preview: &Preview) -> Result {
    if w.active.is_none() || !preview.editable {
        fail!("Only a reviewed change can be applied inside an edit.");
    }
    let old = &preview.baseline;
    let same = (w.serial, w.revision, w.selection) == (old.serial, old.revision, old.selection)
        && same_sections(&w.chunks, &old.chunks)
        && w.extensions == old.extensions
        && w.parts == old.parts
        && w.intent == old.intent
        && w.entities == old.entities
        && w.title == old.title
        && w.data_version == old.data_version;
    if !same {
        fail!("The project or selection changed. Preview the proposal again.");
    }
    adopt(w, &preview.model)?;
    // Every change of contents was checked against the same project and listed for review.
    if let Some(edit) = w.active.as_mut().filter(|_| has(&preview.report, "data_only")) {
        edit.allow_detail_change = true;
    }
    w.selection = preview.model.selection;
    Ok(())
}
/// The very same sections, not only equal ones, so this costs nothing.
fn same_sections(a: &strata_core::world::Chunks, b: &strata_core::world::Chunks) -> bool {
    a.len() == b.len() && a.iter().all(|(key, c)| b.get(key).is_some_and(|d| Arc::ptr_eq(c, d)))
}

/// The first bytes may say which Unicode encoding a file has. PowerShell writes UTF-16.
pub fn utf8(bytes: &[u8]) -> Vec<u8> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().map(|b| unit(*b)).collect();
        String::from_utf16_lossy(&units).into_bytes()
    };
    let wider = |rest: &[u8], unit: fn([u8; 4]) -> u32| {
        let codes = rest.as_chunks().0.iter().map(|b| char::from_u32(unit(*b)));
        codes.map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect::<String>().into_bytes()
    };
    match bytes {
        [0, 0, 0xfe, 0xff, rest @ ..] => wider(rest, u32::from_be_bytes),
        [0xff, 0xfe, 0, 0, rest @ ..] => wider(rest, u32::from_le_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => rest.to_vec(),
        [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
        _ => bytes.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_files_from_windows() {
        let text = r#"{"title":"Écluse"}"#;
        let units: Vec<u16> = text.encode_utf16().collect();
        let join = |mark: &[u8], bytes: Vec<u8>| [mark, &bytes].concat();
        let codes = || text.chars().map(u32::from);
        for file in [
            text.into(),
            join(&[0xef, 0xbb, 0xbf], text.into()),
            join(&[0xff, 0xfe], units.iter().flat_map(|u| u.to_le_bytes()).collect()),
            join(&[0xfe, 0xff], units.iter().flat_map(|u| u.to_be_bytes()).collect()),
            join(&[0xff, 0xfe, 0, 0], codes().flat_map(u32::to_le_bytes).collect()),
            join(&[0, 0, 0xfe, 0xff], codes().flat_map(u32::to_be_bytes).collect()),
        ] {
            assert_eq!(utf8(&file), text.as_bytes());
        }
        assert_eq!(utf8(&[0xff, 0xfe, b'a']), b"", "a half character is no panic");
        assert_eq!(utf8(b"\xff"), b"\xff");
    }
    #[test]
    fn reads_plans() {
        let step = json!({"op": "check"});
        let error = |v: Value| Plan::read(&v).unwrap_err().0;
        let plan = json!({"title": " A plan ", "steps": [step]});
        assert_eq!(Plan::read(&plan).unwrap().to_value(), plan, "the title stays as written");
        assert_eq!(Plan::read(&json!({"steps": [step]})).unwrap().to_value(), json!({"steps": [step]}));
        assert_eq!(error(json!({"steps": [step], "extra": 1})), "Unknown proposal field: extra");
        for title in [json!(" "), json!(3), json!("é".repeat(257))] {
            let plan = json!({"title": title, "steps": [step]});
            assert_eq!(error(plan), "Give a valid title of up to 256 characters.");
        }
        for plan in [json!([]), json!({}), json!({"steps": []}), json!({"steps": vec![step; 13]})] {
            assert_eq!(error(plan), "A proposal must contain 1–12 steps.");
        }
    }
}
