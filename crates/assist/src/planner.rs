//! Plans from plain English, without any network. The rules never guess: a request that is
//! not understood in full is refused, never narrowed, widened or done by half.

mod build;
mod edit;
mod site;
mod words;

use crate::read::blocks;
use crate::{Plan, plan_file, read};
use edit::{Step, step};
use serde_json::Value;
use site::Site;
use strata_core::{Result, World, fail};
use words::{has, normalize, normalize_numbers, re};

/// One or more plans for a request, best first. With `current`, the world is the draft of
/// that plan, and the answer revises it or goes on from it. A lone question about a draft,
/// a check or a route, comes back by itself.
pub fn plans(world: &World, request: &str, current: Option<&Plan>) -> Result<Vec<Plan>> {
    match current {
        Some(previous) => following(world, request, previous, true),
        None => plans_with(&read::context(world, None)?, request, None),
    }
}
/// The same for the review of a draft, where a question becomes one more step.
pub fn follow_up(draft: &World, request: &str, previous: &Plan) -> Result<Vec<Plan>> {
    following(draft, request, previous, false)
}
/// Plans for a new request in a project of which only `read::context` is known. The panel
/// adds `referencePalette`, a list of block ids from the reference picture. `current` can
/// be revised, but nothing is added to it.
pub fn plans_with(context: &Value, request: &str, current: Option<&Plan>) -> Result<Vec<Plan>> {
    if let Some(plan) = replacement(request, current)? {
        return Ok(vec![plan]);
    }
    alternatives(&normalize_numbers(request), &Site::read(context))
}
fn following(draft: &World, request: &str, previous: &Plan, ask: bool) -> Result<Vec<Plan>> {
    if let Some(plan) = replacement(request, Some(previous))? {
        return Ok(vec![plan]);
    }
    let text = normalize_numbers(request);
    // The last step leaves a selection in the draft. It counts only when it is meant.
    let context = if has!(text, "selection|selected") {
        read::context(draft, None)?
    } else {
        let mut context = read::context(draft, Some(read::visible_bounds(draft)?))?;
        context["selection"] = Value::Null;
        context
    };
    let mut plans = alternatives(&text, &Site::read(&context))?;
    for plan in &mut plans {
        let question = matches!(&plan.steps[..], [only] if only["op"] == "check" || only["op"] == "route");
        if question && ask {
            continue;
        }
        plan.steps.splice(0..0, previous.steps.iter().cloned());
        if plan.steps.len() > 12 {
            fail!("The combined draft would exceed twelve steps. Shorten it or start a new proposal.");
        }
    }
    Ok(plans)
}

/// A request that is itself a plan as JSON, or that only revises the current plan.
fn replacement(request: &str, current: Option<&Plan>) -> Result<Option<Plan>> {
    if request.trim_start().starts_with('{') {
        if request.len() > plan_file::MAX_BYTES {
            fail!("Use a JSON plan up to one MiB.");
        }
        return plan_file::from_text(request).map(Some);
    }
    if request.trim().is_empty() || request.len() > 4096 {
        fail!("Enter a request up to 4 KiB.");
    }
    let text = normalize_numbers(request);
    let revises = !has!(text, "replace|substitute|swap|switch|then")
        && !text.contains(" for ")
        && !has!(text, "not|never|don.t|except|excluding|avoid|delete|erase|remove|clear")
        && (has!(text, "instead|source only|only (?:change )?the source|another|next")
            || ["use ", "include linked", "include all copies"].iter().any(|s| text.starts_with(s))
            || (text.starts_with("make it ")
                && (words::style_in(&text).is_some() || has!(text, "lighter|darker|brighter"))));
    match current {
        Some(plan) if revises => titled(edit::refine(&text, &plan.steps)?).map(Some),
        _ => Ok(None),
    }
}

fn alternatives(text: &str, site: &Site) -> Result<Vec<Plan>> {
    let several = has!(text, "alternatives|variations|options|designs|variants")
        || (has!(text, "show|generate|compare|try|suggest") && has!(text, "2|3"));
    let count = if several {
        if has!(text, "2") { 2 } else { 3 }
    } else if has!(text, "lighter|lighten|darker|darken|brighter|paler|brighten") {
        2
    } else {
        1
    };
    let clauses = re!(r"\s*(?:;|\b(?:and )?then\b)\s*").split(text).filter(|c| !c.is_empty());
    let clauses: Vec<_> = clauses.collect();
    if clauses.len() > 12 {
        fail!("Choose up to twelve steps per request.");
    }
    let mut plans = vec![];
    for option in 0..count {
        let mut steps = vec![];
        for clause in &clauses {
            let step = command(clause, site, option)?;
            let mut garden = None;
            if step["op"] == "generate"
                && !step.contains_key("part")
                && step["kind"] != "garden"
                && has!(clause, "(?:and|with) (?:a |an )?garden")
            {
                let mut next = step.clone();
                next.remove("area");
                next.insert("kind".into(), "garden".into());
                garden = Some(next);
            }
            steps.push(step);
            steps.extend(garden);
        }
        build::lay_out(&mut steps, site)?;
        if steps.len() > 1 && steps.last().is_some_and(|s| s["op"] == "generate") {
            steps.push(step("check"));
        }
        let plan = titled(steps.into_iter().map(Value::Object).collect())?;
        if !plans.contains(&plan) {
            plans.push(plan);
        }
    }
    Ok(plans)
}

/// One clause of a request. The first rule that fits wins.
fn command(text: &str, site: &Site, option: usize) -> Result<Step> {
    if let Some((new, old)) = text.strip_prefix("use ").and_then(|t| t.split_once(" for ")) {
        return command(&format!("replace {old} with {new}"), site, option);
    }
    if has!(text, "route|path|reach|reachable|access|upstairs|walk|blocked|obstruction") {
        return edit::route(text, site);
    }
    let part = site.target(text)?;
    let everything = has!(text, "(?:whole|entire) (?:build|project|design)");
    if has!(text, "inspect|check|audit|validate|problems|issues|diagnose|verify|how many|what materials") {
        let mut step = step("check");
        if let Some(part) = part {
            step.insert("part".into(), part.name.as_str().into());
        } else if has!(text, "selection|selected") {
            let Some(area) = site.selection else {
                fail!("Select a region to inspect, or ask to check the build.");
            };
            step.insert("area".into(), build::corners(area));
        } else if everything && let Some(area) = site.bounds {
            step.insert("area".into(), build::corners(area));
        }
        return Ok(step);
    }
    if has!(text, "not|never|don.t|cannot|can.t|except|excluding|avoid|delete|erase|destroy|remove|clear") {
        fail!("Describe the positive edit and protect exceptions in Strata before previewing.");
    }
    if text.starts_with("stack ") {
        return build::stack(text, site, part);
    }
    if has!(text, "draw|create|make|build|fill|place|put")
        && (has!(text, "box|line|cylinder|sphere|ellipsoid")
            || text.starts_with("fill ")
            || (has!(text, "place|put") && text.contains(" at ")))
    {
        return build::draw(text);
    }
    if let Some(settings) = site.district.filter(|_| has!(text, "quay|street|district|waterfront")) {
        return edit::district(text, settings);
    }
    let selected = || site.parts.iter().rfind(|p| p.copies > 0 && Some(p.area) == site.selection);
    let copies = part.or_else(selected).map_or(0, |p| p.copies);
    let linked = !has!(text, "source only|only (?:change )?the source")
        && (has!(text, "linked|copies")
            || (copies > 0
                && !everything
                && !has!(text, "selection|selected")
                && has!(text, "all|whole|entire|every")));
    let mut step = if has!(
        text,
        "cheap|cheaper|optimise|optimize|budget|costs?|savings?|hollow|save|reduce (?:survival )?(?:materials?|items?|blocks?)"
    ) {
        edit::optimize(text, linked)
    } else if has!(
        text,
        "resize|widen|wider|narrow|narrower|extend|taller|shorter|longer|deeper|stretch|shrink|height|length|width|depth"
    ) {
        edit::resize(text, site, part)?
    } else if has!(
        text,
        "replace|substitute|change|swap|switch|lighter|lighten|darker|darken|brighter|paler|brighten|repaint"
    ) || (has!(text, "make|use|turn")
        && !has!(text, "new|build|create")
        && (words::kind_in(text).is_none() || text.contains(" to ")))
    {
        edit::substitute(text, site, option, linked, part, copies)?
    } else if has!(
        text,
        "build|generate|design|create|add|show|give|draw|make|try|commission|options?|alternatives?|variations?|furnish|landscape|place|compare|suggest|draft"
    ) {
        build::generate(text, site, option)?
    } else {
        fail!(
            "Try “Build a tower”, “Replace oak planks with spruce planks”, “Widen by 2 along X” or “Check build”."
        );
    };
    let all = || {
        site.selection.is_none()
            && text.starts_with("replace all ")
            && !has!(text, "in|on|at|near|around|outside|inside|from|across|within|only|selected|selection")
    };
    if let Some(part) = part.filter(|_| !step.contains_key("area")) {
        step.insert("part".into(), part.name.as_str().into());
    } else if let Some(area) = site.bounds
        && step["op"] == "replace"
        && !linked
        && (everything || all())
    {
        step.insert("area".into(), build::corners(area));
    }
    Ok(step)
}

/// Names every step, and the plan after the first one.
fn titled(mut steps: Vec<Value>) -> Result<Plan> {
    if !(1..=12).contains(&steps.len()) {
        fail!("Choose between one and twelve steps per request.");
    }
    for step in &mut steps {
        step["label"] = label(step).into();
    }
    let mut title = label(&steps[0]);
    if steps.len() > 1 {
        title += &format!(" · {} steps", steps.len());
    }
    Ok(Plan { title: Some(title), steps })
}
fn label(step: &Value) -> String {
    let text = |key: &str| step[key].as_str().unwrap_or("");
    let name = |key: &str| normalize(text(key));
    let number = |key: &str, default: i64| step.get(key).map_or(default, |n| n.as_i64().unwrap_or(0));
    let variant = |names: [&str; 3]| match usize::try_from(number("variant", 0)) {
        Ok(i @ 0..=2) => names[i].to_owned(),
        _ => format!("Build {}", text("kind")),
    };
    match text("op") {
        "draw" => format!("Draw {} {}", name("block"), step["shape"].as_str().unwrap_or("block")),
        "copy" if number("count", 1) == 1 => "Copy region".into(),
        "copy" => format!("Stack {} copies", number("count", 1)),
        "pattern" => "Draw pattern".into(),
        "radial" => "Radial copies".into(),
        "mix" => "Mix materials".into(),
        "transform" => "Transform region".into(),
        "generate" => match text("kind") {
            "house" => variant(["Gabled house", "Hip roof house", "Flat roof house"]),
            "roof" => variant(["Gable roof", "Hip roof", "Flat roof"]),
            "floor" => variant(["Plain floor", "Bordered floor", "Checkerboard floor"]),
            "castle" => {
                variant(["Castle with battlements", "Castle with peaked towers", "Castle with spires"])
            }
            "tower" => variant(["Battlement tower", "Peaked tower", "Spire tower"]),
            "garden" => variant(["Fountain garden", "Pond garden", "Garden plaza"]),
            "interior" => variant(["Bedroom", "Study", "Workshop"]),
            "entrance" => variant(["Rounded arch", "Pointed arch", "Lintel entrance"]),
            "market" => variant(["Arched awnings", "Striped awnings", "Stepped awnings"]),
            kind => format!("Build {kind}"),
        },
        "replace" => format!("{} → {}", name("from"), name("to")),
        "resize" => format!("Resize {} to {}", text("axis").to_uppercase(), number("length", 0)),
        "optimize" if text("metric") == "items" => {
            format!("Hollow interior · {}% fewer items targeted", number("percent", 0))
        }
        "optimize" => format!("Reduce cost by {}%", number("percent", 0)),
        "route" => step["label"].as_str().unwrap_or("Trace route").to_owned(),
        "district" => "Revise Waterfront".into(),
        _ => "Check build".into(),
    }
}

#[cfg(test)]
mod tests;
