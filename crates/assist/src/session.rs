//! One agent at work on one project: the tools it can call, and its single draft.

mod files;
mod tools;

pub use files::{check_input, is_build_path, load_input, new_output, open_input, write_new};
pub use tools::{input_schema, instructions, tool, tools};

use crate::read::{self, bounds, point, visible_bounds, whole};
use crate::{Plan, Preview, picture, planner, schema};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use strata_assets::Assets;
use strata_core::format::project_bytes;
use strata_core::parts::{new_uid, take_utf16, utf16_len};
use strata_core::{Area, Error, Pos, Result, World, fail};

/// The longest request or JSON file, in bytes.
pub const MAX_REQUEST: usize = 1024 * 1024;
const MAX_BATCH: usize = 256 * 1024;
const MAX_PATH: usize = 128;
/// The title of a plan that has none.
const UNTITLED: &str = "Agent proposal";
const EXPIRED: &str = "Unknown or expired proposal_id. Run inspect_project to find the pending draft.";

pub(crate) type Fields = Map<String, Value>;
/// Answers for the open window. `{}` asks for the `editor` state in `inspect_project`,
/// `{"viewport": true}` for its picture, and `view_id` with `pixels` for the blocks there.
pub type Window = Box<dyn FnMut(&Value) -> Result<Value> + Send>;

pub struct Draft {
    /// The proposal id.
    pub id: String,
    pub preview: Preview,
    /// Shown with `preview_changes`, so it can be applied or handed to the builder.
    pub reviewed: bool,
}
pub struct Session {
    pub world: World,
    /// The one new file that `apply_proposal` may write.
    pub output: Option<PathBuf>,
    pub saved: bool,
    /// Set for the snapshot of an open window. Its builder applies, never the agent.
    pub snapshot_id: Option<String>,
    pub draft: Option<Draft>,
    pub assets: Arc<Assets>,
    /// The open window. A snapshot for a planner has none.
    pub window: Option<Window>,
    /// Not from a file, so the project takes the title of its plan.
    blank: bool,
}
impl Session {
    pub fn new(world: World, output: Option<PathBuf>, assets: Arc<Assets>) -> Self {
        let blank = world.title == World::default().title
            && world.chunks.is_empty()
            && world.entities.is_empty()
            && world.parts.is_empty()
            && world.extensions.is_empty();
        Self { world, output, saved: false, snapshot_id: None, draft: None, assets, window: None, blank }
    }
    /// A session on a file, or on a blank project without one.
    pub fn open(input: Option<&Path>, output: Option<PathBuf>, assets: Arc<Assets>) -> Result<Self> {
        Ok(Self { output, ..Self::load(input, assets)?.0 })
    }
    /// The same without an output, and the digest of the file for a review token.
    pub(crate) fn load(input: Option<&Path>, assets: Arc<Assets>) -> Result<(Self, Option<[u8; 32]>)> {
        let file = input.map(load_input).transpose()?;
        let (world, digest) = file.map_or((World::default(), None), |f| (f.world, Some(f.stamp.digest)));
        Ok((Self { blank: input.is_none(), ..Self::new(world, None, assets) }, digest))
    }
    /// A session on the snapshot of an open window. Set `window` too if the window itself
    /// can answer.
    pub fn live(snapshot: World, snapshot_id: String, assets: Arc<Assets>) -> Self {
        Self { snapshot_id: Some(snapshot_id), blank: false, ..Self::new(snapshot, None, assets) }
    }

    /// Run one tool. A failed call leaves the draft as it was.
    pub fn call(&mut self, tool: &str, args: &Value) -> Result<Value> {
        let Some(schema) = tools::input_schema(tool, self.snapshot_id.is_some()) else {
            fail!("Unknown or unavailable tool: {}. Run strata --agent help.", take_utf16(tool, 80))
        };
        let args = whole_numbers(args.clone());
        schema::validate(&args, schema, "")?;
        let Value::Object(mut args) = args else { fail!("Expected a tool arguments object") };
        if let Some(id) = args.remove("snapshot_id")
            && self.snapshot_id.as_ref().is_none_or(|own| own.is_empty() || id != own.as_str())
        {
            fail!("The editor snapshot expired. Inspect the current project and selection before retrying.");
        }
        let pending = args.remove("proposal_id");
        if let Some(id) = &pending
            && self.draft.as_ref().is_none_or(|draft| *id != draft.id.as_str())
        {
            fail!("{EXPIRED}");
        }
        self.run(tool, args, pending.is_some()).map(whole_numbers)
    }
    /// With `pending`, reads see the draft instead of the project.
    fn run(&mut self, tool: &str, mut args: Fields, pending: bool) -> Result<Value> {
        let pick = tool == "read_region" && (args.contains_key("pixels") || args.contains_key("view_id"));
        if pick || flag(&args, "viewport") {
            return self.ask_window(tool, args, pending);
        }
        match tool {
            "inspect_project" => return self.inspect_project(&args.into(), pending),
            "query_selection" => return self.query_selection(&args.into(), pending),
            "batch" => return self.batch(args.remove("queries").unwrap_or_default(), pending),
            "generate_structure" | "modify_component" => return self.append(tool, args, pending),
            "preview_changes" => return self.preview_changes(&args, pending),
            "apply_proposal" => return self.apply(&args),
            _ => {}
        }
        let draft = self.pending(pending);
        let source = draft.map_or(&self.world, |d| &d.model);
        let on = |key| flag(&args, key);
        // Checks and routes of a draft cover all of it unless they name a region.
        let area = |args: &Value| match draft {
            Some(_) if !is_scoped(args) => visible_bounds(source),
            _ => read::scope(source, args),
        };
        match tool {
            "lookup_blocks" => read::lookup(&args.into()),
            "describe_step" => {
                let op = args.get("op").and_then(Value::as_str).unwrap_or_default();
                schema::step(op).ok_or_else(|| Error(schema::unknown_operation()))
            }
            "read_region" => {
                let (before, near) = (draft.map(|_| &self.world), draft.map(|d| d.extent));
                read::region_in(source, before, near, &args.into())
            }
            "render_view" => {
                args.remove("viewport");
                picture::view(&self.world, draft, &args.into(), &self.assets)
            }
            "check_build" => {
                let (standalone, summary) = (on("standalone"), on("summary"));
                let area = area(&args.into())?;
                let data = read::check(source, area, standalone, summary)?;
                Ok(with(data, [("area", bounds(area)), ("op", "check".into()), ("label", "check".into())]))
            }
            "trace_route" => {
                let summary = args.remove("summary") == Some(true.into());
                args.insert("op".into(), "route".into());
                let args = args.into();
                schema::validate_step(&args)?;
                let named = args.get("name").is_some();
                let area = if named { Area::EMPTY } else { area(&args)? };
                let (data, walk) = read::route_in(source, area, &args)?;
                let mut data = with(data, [("op", "route".into()), ("label", "route".into())]);
                if !summary {
                    data["path"] = walk.path.iter().take(MAX_PATH).map(|p| point(*p)).collect();
                    data["path_truncated"] = (walk.path.len() > MAX_PATH).into();
                }
                Ok(data)
            }
            _ => fail!("Unknown or unavailable tool: {tool}"),
        }
    }
    fn pending(&self, pending: bool) -> Option<&Preview> {
        self.draft.as_ref().filter(|_| pending).map(|d| &d.preview)
    }
    /// The region that a question is about: the one it names, the change of the draft, the
    /// selection, then everything.
    fn scope(&self, args: &Value, pending: bool) -> Result<Area> {
        match self.pending(pending) {
            Some(draft) if !is_scoped(args) && draft.extent.valid() => Ok(draft.extent),
            Some(draft) => read::scope(&draft.model, args),
            None => read::scope(&self.world, args),
        }
    }

    fn ask_window(&mut self, tool: &str, args: Fields, pending: bool) -> Result<Value> {
        let Some(window) = &mut self.window else {
            fail!("The current viewport is available only in a live desktop session.")
        };
        if tool == "render_view" && (args.len() != 1 || pending) {
            fail!("Use viewport=true alone to view the open project. Use views for a draft.");
        }
        let picks = args.len() == 2 && args.contains_key("pixels") && args.contains_key("view_id");
        if tool == "read_region" && (!picks || pending) {
            fail!("Supply only pixels and the view_id from render_view with viewport=true.");
        }
        window(&args.into())
    }
    fn inspect_project(&mut self, args: &Value, pending: bool) -> Result<Value> {
        let source = self.pending(pending).map_or(&self.world, |d| &d.model);
        let summary = args["summary"] == true;
        if summary && is_scoped(args) {
            fail!("Omit summary for regional materials.");
        }
        let mut data = if summary {
            read::summary(source)?
        } else if is_scoped(args) {
            read::context(source, Some(read::scope(source, args)?))?
        } else {
            read::context(source, Some(visible_bounds(source)?))?
        };
        data["output_enabled"] = self.can_save().into();
        data["saved"] = self.saved.into();
        if let Some(id) = &self.snapshot_id {
            data["live"] = true.into();
            if let Some(window) = self.window.as_mut().filter(|_| !pending) {
                data["snapshot_id"] = id.as_str().into();
                data["editor"] = window(&json!({}))?;
            }
        }
        if let Some(draft) = &self.draft {
            data["pending_proposal_id"] = draft.id.as_str().into();
            data["reviewed"] = draft.reviewed.into();
        }
        Ok(data)
    }
    fn query_selection(&mut self, args: &Value, pending: bool) -> Result<Value> {
        if pending && args["select"] == true {
            fail!("A proposal is read-only. Omit select.");
        }
        let area = self.scope(args, pending)?;
        let source = self.pending(pending).map_or(&self.world, |d| &d.model);
        let mut data = read::inspect(source, area, count(args.get("sample_limit")).unwrap_or(4))?;
        let mut selection = source.selection;
        let selects = !pending && self.snapshot_id.is_none() && args["select"] != false;
        if selects && is_scoped(args) && selection != Some(area) {
            selection = Some(area);
            self.world.selection = selection;
            self.draft = None;
        }
        data["selection"] = selection.map(bounds).into();
        let shown = data["samples"].as_array().map_or(0, Vec::len);
        data["samples_truncated"] = (count(data.get("occupied")).unwrap_or(0) > shown).into();
        Ok(data)
    }
    fn batch(&mut self, queries: Value, pending: bool) -> Result<Value> {
        let id = self.draft.as_ref().filter(|_| pending).map(|d| Value::from(d.id.as_str()));
        let Value::Array(queries) = queries else { fail!("Missing queries.") };
        let mut results = Vec::with_capacity(queries.len());
        let mut left = MAX_BATCH;
        for (i, query) in queries.into_iter().enumerate() {
            let tool = query["tool"].as_str().unwrap_or_default().to_owned();
            let answer = self.batched(&tool, query, id.as_ref()).and_then(|answer| {
                let size = serde_json::to_vec(&answer)?.len();
                let Some(rest) = left.checked_sub(size) else {
                    fail!("Batch exceeds 256 KiB. Read a smaller region or split the request.")
                };
                left = rest;
                Ok(answer)
            });
            results.push(answer.map_err(|e| Error(format!("queries[{i}] ({tool}): {e}")))?);
        }
        Ok(json!({"results": results}))
    }
    fn batched(&mut self, tool: &str, query: Value, id: Option<&Value>) -> Result<Value> {
        let Value::Object(mut query) = query else { fail!("Expected a tool arguments object") };
        query.remove("tool");
        if query.contains_key("proposal_id") {
            fail!("Use one proposal_id on the batch.");
        }
        let expected = match query.remove("expect") {
            None => None,
            Some(Value::Object(fields)) if !fields.is_empty() => Some(fields),
            Some(_) => fail!("Use expect with a nonempty object of exact result fields."),
        };
        if let Some(id) = id
            && !["lookup_blocks", "describe_step"].contains(&tool)
        {
            query.insert("proposal_id".into(), id.clone());
        }
        let answer = self.call(tool, &query.into())?;
        let Some(expected) = expected else { return Ok(answer) };
        verify(&answer, &expected)?;
        Ok(json!({"verified": true}))
    }

    /// Adds one step to the draft, or starts one with it.
    fn append(&mut self, tool: &str, mut step: Fields, pending: bool) -> Result<Value> {
        if tool == "generate_structure" {
            step.insert("op".into(), "generate".into());
        }
        let mut step = Value::Object(step);
        let mut plan = Plan::default();
        if let Some(draft) = self.pending(pending) {
            plan.steps.clone_from(&draft.plan.steps);
            if let Some(area) = draft.model.selection
                && !is_scoped(&step)
                && step["op"] != "district"
            {
                step["area"] = bounds(area);
            }
        }
        plan.steps.push(step);
        let draft = self.new_draft(plan, pending)?;
        let draft = self.draft.insert(draft);
        Ok(json!({
            "proposal_id": draft.id,
            "report": draft.preview.report,
            "next": "Call preview_changes with this proposal_id to review.",
        }))
    }
    fn preview_changes(&mut self, args: &Fields, pending: bool) -> Result<Value> {
        let given = |key| args.contains_key(key);
        if given("option") && !given("prompt") {
            fail!("An option requires an offline prompt.");
        }
        if given("title") && !given("steps") && !given("keep_steps") {
            fail!("Use title with steps or when revising a draft.");
        }
        let current = self.pending(pending);
        let steps = || args.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut options = Vec::new();
        let mut plan = None;
        if let Some(prompt) = args.get("prompt").and_then(Value::as_str) {
            if given("steps") || given("keep_steps") {
                fail!("Use a prompt or steps.");
            }
            let source = current.map_or(&self.world, |d| &d.model);
            let mut plans = planner::plans(source, prompt, current.map(|d| &d.plan))?;
            options.extend(plans.iter().map(|p| Value::from(p.title.as_deref())));
            let option = count(args.get("option")).unwrap_or(0);
            if option >= plans.len() {
                fail!("Choose an option from 0 to {}.", plans.len().saturating_sub(1));
            }
            let chosen = plans.swap_remove(option);
            if let [step] = chosen.steps.as_slice()
                && let Some(tool) = match step["op"].as_str() {
                    Some("check") => Some("check_build"),
                    Some("route") => Some("trace_route"),
                    _ => None,
                }
            {
                return self.answer(tool, step, args, pending);
            }
            plan = Some(chosen);
        } else if given("keep_steps") {
            let Some(current) = current else { fail!("Give the proposal_id to revise.") };
            let (keep, all) = (count(args.get("keep_steps")).unwrap_or(0), &current.plan.steps);
            let Some(kept) = all.get(..keep) else { fail!("The draft contains only {} steps.", all.len()) };
            plan = Some(Plan { title: None, steps: [kept.to_vec(), steps()].concat() });
        } else if pending == given("steps") {
            fail!("Give a proposal_id or steps. To revise, also set keep_steps.");
        } else if !pending {
            plan = Some(Plan { title: None, steps: steps() });
        }
        if let (Some(plan), Some(title)) = (&mut plan, args.get("title").and_then(Value::as_str)) {
            plan.title = Some(title.to_owned());
        }

        // The draft before stays until everything asked of the new one has worked.
        let next = plan.map(|plan| self.new_draft(plan, pending)).transpose()?;
        let replaces = next.is_some();
        let mut draft = match next {
            Some(next) => next,
            None => self.draft.take().ok_or_else(|| Error(EXPIRED.into()))?,
        };
        let was_reviewed = std::mem::replace(&mut draft.reviewed, true);
        let answer = self.review(&draft, args, options);
        let before = self.draft.replace(draft);
        let answer = answer.and_then(|mut data| {
            if let Some(queries) = args.get("queries") {
                data["results"] = self.batch(queries.clone(), true)?["results"].take();
            }
            Ok(data)
        });
        if answer.is_err() {
            if replaces {
                self.draft = before;
            } else if let Some(draft) = &mut self.draft {
                draft.reviewed = was_reviewed;
            }
        }
        answer
    }
    /// A plain request that turned out to be a question.
    fn answer(&mut self, tool: &str, step: &Value, args: &Fields, pending: bool) -> Result<Value> {
        if args.contains_key("queries") {
            fail!("For multiple inspections without edits, use batch.");
        }
        if args.contains_key("views") || flag(args, "compare") {
            fail!("For inspection images use render_view.");
        }
        let mut query = step.as_object().cloned().unwrap_or_default();
        query.remove("op");
        query.remove("label");
        if flag(args, "summary") {
            query.insert("summary".into(), true.into());
        }
        if let Some(draft) = self.draft.as_ref().filter(|_| pending) {
            query.insert("proposal_id".into(), draft.id.as_str().into());
        }
        Ok(with(self.call(tool, &query.into())?, [("inspection", true.into())]))
    }
    /// Tries a plan on the project. With `pending` it revises the current draft.
    fn new_draft(&self, mut plan: Plan, pending: bool) -> Result<Draft> {
        if let Some(current) = self.pending(pending) {
            plan.title = plan.title.or_else(|| current.plan.title.clone());
            // Generated parts get new identifiers each time, so go by the name in the draft.
            for step in &mut plan.steps {
                let part = current.model.parts.iter().find(|p| step["part"] == p.uid.as_str());
                if let Some(part) = part {
                    step["part"] = part.name.as_str().into();
                }
            }
        }
        let title = plan.title.get_or_insert_with(|| UNTITLED.into()).clone();
        let mut preview = crate::preview(&self.world, &plan)?;
        if !preview.editable {
            fail!("No editable changes. Use check_build or trace_route for inspections.");
        }
        // A design built from nothing should be recognizable among other files. Never
        // rename a file or an open project.
        if self.blank && !self.saved && title != UNTITLED {
            preview.model.title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        Ok(Draft { id: new_uid(), preview, reviewed: false })
    }
    /// What `preview_changes` answers about a draft.
    fn review(&self, draft: &Draft, args: &Fields, options: Vec<Value>) -> Result<Value> {
        let (preview, summary) = (&draft.preview, flag(args, "summary"));
        let limit = count(args.get("sample_limit")).unwrap_or(if summary { 0 } else { 3 });
        let sample = |p: &Pos| {
            let (before, after) = (self.world.get(*p), preview.model.get(*p));
            let mut row = json!({"position": point(*p), "before": before.name(), "after": after.name()});
            if before == after {
                row["data_only"] = true.into();
            }
            row
        };
        let samples: Vec<_> = preview.changed.iter().take(limit).map(sample).collect();
        let changes = ["added", "removed", "replaced"].map(|k| count(preview.report.get(k)).unwrap_or(0));
        let mut data = json!({
            "proposal_id": draft.id,
            "report": preview.report,
            "samples_truncated": samples.len() < changes.iter().sum(),
            "samples": samples,
            "output_enabled": self.can_save(),
        });
        // Always show how a request in words was understood.
        if !summary || !options.is_empty() {
            data["plan"] = preview.plan.to_value();
        }
        if !options.is_empty() {
            data["options"] = options.into();
        }
        if self.snapshot_id.is_some() {
            data["next"] =
                "Nothing has changed yet. Ask the builder to review this in Strata with Ctrl+K and \
                            click Apply. Then read editor.last_review with inspect_project."
                    .into();
        }
        if args.contains_key("views") || flag(args, "compare") {
            let wanted = ["views", "compare"].iter().filter_map(|k| args.get_key_value(*k));
            let wanted = Value::Object(wanted.map(|(k, v)| (k.clone(), v.clone())).collect());
            let mut view = picture::view(&self.world, Some(preview), &wanted, &self.assets)?;
            data["png_base64"] = view["png_base64"].take();
            view.as_object_mut().map(|v| v.remove("png_base64"));
            data["view"] = view;
        }
        Ok(data)
    }

    fn can_save(&self) -> bool {
        self.output.is_some() && !self.saved && self.snapshot_id.is_none()
    }
    fn apply(&mut self, args: &Fields) -> Result<Value> {
        let Some(output) = self.output.as_deref().filter(|_| self.can_save()) else {
            fail!("Writing is disabled. Start Strata with --output and a new .strata filename.")
        };
        let Some(draft) = self.draft.as_ref().filter(|d| d.reviewed && flag(args, "approve")) else {
            fail!("Call preview_changes and obtain explicit approval before applying.")
        };
        let mut next = self.world.clone();
        next.begin("Apply agent proposal");
        crate::accept(&mut next, &draft.preview)?;
        next.title.clone_from(&draft.preview.model.title);
        if !next.commit() {
            fail!("No changes to save.");
        }
        write_new(output, &project_bytes(&next)?)?;
        let answer = json!({
            "saved": true,
            "file": file_name(output),
            "blocks": next.count,
            "proposal_id": draft.id,
        });
        self.saved = true;
        self.world = next;
        self.draft = None;
        Ok(answer)
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
fn is_scoped(args: &Value) -> bool {
    args.get("area").is_some() || args.get("part").is_some()
}
fn flag(args: &Fields, key: &str) -> bool {
    args.get(key) == Some(&Value::Bool(true))
}
fn count(value: Option<&Value>) -> Option<usize> {
    usize::try_from(whole(value?)?).ok()
}
fn with<const N: usize>(mut data: Value, fields: [(&str, Value); N]) -> Value {
    fields.into_iter().for_each(|(key, value)| data[key] = value);
    data
}
/// JSON has one kind of number, so 2.0 is written as 2, and equal numbers compare as equal.
pub(crate) fn whole_numbers(value: Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => {
            let n = Value::Number(n);
            whole(&n).map_or(n, Value::from)
        }
        Value::Array(items) => items.into_iter().map(whole_numbers).collect(),
        Value::Object(fields) => {
            Value::Object(fields.into_iter().map(|(k, v)| (k, whole_numbers(v))).collect())
        }
        other => other,
    }
}
/// Compares fields of an answer for exact equality. A missing field is not null.
fn verify(answer: &Value, expected: &Fields) -> Result {
    let show = |value: Option<&Value>| {
        let text = value.map_or("missing".to_owned(), Value::to_string);
        if utf16_len(&text) > 128 { format!("{}...", take_utf16(&text, 125)) } else { text }
    };
    match expected.iter().find(|(key, wanted)| answer.get(key.as_str()) != Some(*wanted)) {
        Some((key, wanted)) => {
            let found = show(answer.get(key.as_str()));
            fail!("Expected {} = {}, got {found}.", take_utf16(key, 80), show(Some(wanted)))
        }
        None => Ok(()),
    }
}
