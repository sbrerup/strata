//! Requests about what is already there: materials, sizes, cost, routes and the Waterfront.

use super::blocks;
use super::site::{Part, Site};
use super::words::{
    family, has, has_words, id_of, materials_in, normalize, number, re, remove_words, shaped,
};
use serde_json::{Map, Value, json};
use strata_core::block::{Props, base, properties, state};
use strata_core::{LIMIT, Result, fail};

pub type Step = Map<String, Value>;

pub fn step(op: &str) -> Step {
    Step::from_iter([("op".to_owned(), op.into())])
}

/// A walking route, by the name of a saved one or between two triples of coordinates.
pub fn route(text: &str, site: &Site) -> Result<Step> {
    let mut step = step("route");
    step.insert(
        "doors".into(),
        (!has!(text, "closed doors?|(?:no|without) (?:ladders? (?:or|and) )?doors?")).into(),
    );
    step.insert(
        "ladders".into(),
        (!has!(text, "(?:no|without) (?:doors? (?:or|and) )?ladders?|stairs only")).into(),
    );
    let name = |route: &Value| route["name"].as_str().unwrap_or("").to_owned();
    if let Some(saved) = site.routes.iter().find(|r| has_words(text, &normalize(&name(r)))) {
        // The route of a district moves with the edits before it, so keep only its name.
        let keys: &[&str] = if site.district.is_some() { &["name"] } else { &["start", "finish", "area"] };
        for key in keys {
            step.extend(saved.get(*key).map(|v| ((*key).to_owned(), v.clone())));
        }
        step.insert("label".into(), format!("Check access to {}", name(saved)).into());
        return Ok(step);
    }
    let mut points = triples(text)?.into_iter();
    for key in ["start", "finish"] {
        let Some(p) = points.next() else {
            fail!("Give foot coordinates, for example “Route from 5,1,2 to 4,5,8”.");
        };
        step.insert(key.into(), json!(p));
    }
    if points.next().is_some() {
        fail!("Enter one start and one destination per route.");
    }
    Ok(step)
}
/// Every "5,1,2" or "5 1 2" that is not part of a longer or a decimal number.
fn triples(text: &str) -> Result<Vec<[i64; 3]>> {
    let triple = re!(r"^(-?\d+)\s*[, ]\s*(-?\d+)\s*[, ]\s*(-?\d+)");
    let inside = |c: char| c.is_ascii_digit() || c == '.';
    let mut points = vec![];
    let mut from = 0;
    while let Some(c) = text[from..].chars().next() {
        let found = if text[..from].ends_with(inside) { None } else { triple.captures(&text[from..]) };
        let Some(m) = found.filter(|m| !text[from + m[0].len()..].starts_with(inside)) else {
            from += c.len_utf8();
            continue;
        };
        let p = [1, 2, 3].map(|i| number(&m[i]));
        // Two are enough. The third only has to be noticed.
        if points.len() < 2 && p.iter().any(|n| n.abs() > LIMIT as i64) {
            fail!("Route coordinates exceed project limits.");
        }
        points.push(p);
        from += m[0].len();
    }
    Ok(points)
}

pub fn resize(text: &str, site: &Site, part: Option<&Part>) -> Result<Step> {
    // The 2 of "Pier 2" is no size.
    let text = &part.map_or(text.to_owned(), |p| remove_words(text, &p.words));
    let axis = match re!(r"\b[xyz]\b").find(text).map(|m| m.as_str()) {
        Some("x") => 0,
        Some("y") => 1,
        Some(_) => 2,
        None if has!(text, "taller|height|raise|shorter") => 1,
        None if has!(text, "longer|extend|length|deeper|depth") => 2,
        None => 0,
    };
    let current = i64::from(part.map_or(site.size, |p| p.area.size())[axis]);
    let given = re!(r"\b(?:(to|by) )?(\d{1,5})\b\s*(%|percent)?").captures(text);
    let Some((m, n)) =
        given.map(|m| (number(&m[2]), m)).map(|(n, m)| (m, n)).filter(|(_, n)| *n > 0 && current > 0)
    else {
        fail!("Select a span and specify its size, for example “Widen by 2 along X”.");
    };
    let absolute = match m.get(1) {
        Some(word) => word.as_str() == "to",
        None => has!(text, "resize"),
    };
    let mut length = if m.get(3).is_some() { (current as f64 * n as f64 / 100.0).round() as i64 } else { n };
    if !absolute {
        let less = has!(text, "narrow|narrower|shorter|reduce|shrink");
        length = if less { current - length } else { current + length };
    }
    if !(1..=8192).contains(&length) {
        fail!("Choose a final length from 1 to 8,192 blocks.");
    }
    let mode = if has!(text, "repeat|bays") {
        "repeat"
    } else if has!(text, "pitch") {
        "roof"
    } else {
        "stretch"
    };
    let mut step = step("resize");
    step.insert("axis".into(), ["x", "y", "z"][axis].into());
    step.insert("length".into(), length.into());
    step.insert("mode".into(), mode.into());
    if has!(text, "repeat (?:the )?cent(?:er|re)") {
        if current % 2 == 0 || length <= current {
            fail!("Repeat the center of an odd-width span by increasing its length.");
        }
        step.insert("fixedStart".into(), (current / 2).into());
        step.insert("fixedEnd".into(), (current / 2).into());
        step.insert("bay".into(), 1.into());
    }
    Ok(step)
}

/// "The west side" is no property of a block. Never widen a place to the whole selection.
pub fn refuse_places(text: &str) -> Result {
    if text.contains(['[', ']'])
        || has!(
            text,
            r"north\w*|south\w*|east\w*|west\w*|top|bottom|upper|lower|highest|lowest|left|right|front|back|outer|inner|inside|outside|alternat\w*|every other|odd|even|first|last|second|third|rows?|columns?|layers?|edges?|corners?|half|waterlogged|upside|alone|leave|leaving|\d+"
        )
    {
        fail!(
            "Specify an area for a location, or a source state such as spruce_stairs[facing=west]. \
             Use a plain ID for the replacement."
        );
    }
    Ok(())
}
/// The block to replace, with the properties that the request asks for. Every qualifier
/// may occur once, and nothing that is left over is ignored.
fn filtered(mut before: String, after: &str, from: &str) -> Result<String> {
    let mut wanted = Props::new();
    if let Some(m) = re!(r"\[[^\[\]]+\]").find(&before) {
        if !before[..m.start()].ends_with(&normalize(from)) {
            fail!("Attach the state filter to the full source ID, e.g. spruce_stairs[facing=west].");
        }
        wanted = properties(&blocks::valid_state(&format!("{from}{}", m.as_str().replace(' ', "_")))?);
        before.replace_range(m.range(), "");
    }
    let height = if from.ends_with("_slab") { "type" } else { "half" };
    let direction = re!(r"\b(?:(north|east|south|west)[ -]facing|facing[ =](north|east|south|west))\b");
    for (key, words) in [
        ("facing", direction),
        (height, re!(r"\b(top|bottom)-half\b")),
        ("waterlogged", re!(r"\bwaterlogged\b")),
    ] {
        let Some(m) = words.captures(&before) else { continue };
        let value = m.get(1).or(m.get(2)).map_or("true", |v| v.as_str()).to_owned();
        let range = m.get(0).map_or(0..0, |m| m.range());
        if wanted.contains_key(key) || has!(&before[..range.start], r"keep\w*|preserv\w*|without") {
            fail!("Give a single positive source block filter before the replacement.");
        }
        wanted.insert(key.into(), value);
        before.replace_range(range, "");
    }
    refuse_places(&format!("{before} {after}"))?;
    if wanted.is_empty() {
        return Ok(from.to_owned());
    }
    Ok(blocks::valid_state(&state(from, &wanted))?.replace("minecraft:", ""))
}

/// One material for another. `option` picks among lighter or darker woods.
pub fn substitute(
    text: &str,
    site: &Site,
    option: usize,
    linked: bool,
    part: Option<&Part>,
    copies: i64,
) -> Result<Step> {
    let roof = has!(text, "roof|stairs|stair|ridge|pitch");
    let lighter = has!(text, "lighter|lighten|brighter|paler|brighten");
    let darker = has!(text, "darker|darken");
    let mut text = part.map_or(text.to_owned(), |p| remove_words(text, &p.words));
    let counted = re!(r"\b(\d+) (?:linked )?copies\b").captures(&text);
    if let Some(n) = counted.and_then(|m| m.get(1)) {
        if copies == 0 || !linked || number(n.as_str()) != copies {
            fail!("The source has {copies} linked copies. Specify all copies or source only.");
        }
        let range = n.range();
        text.replace_range(range, "");
    }
    let middle = re!(r"\b(?:with|to|into|for)\s+").find(&text);
    let (before, after) = middle.map_or((&text[..], ""), |m| (&text[..m.start()], &text[m.end()..]));
    let sources = if middle.is_some() { materials_in(before) } else { vec![] };
    let mut targets = materials_in(if middle.is_some() { after } else { before });
    if darker {
        targets = ["dark_oak_planks", "spruce_planks", "mangrove_planks"].map(String::from).into();
    } else if lighter {
        targets = ["oak_planks", "birch_planks", "pale_oak_planks"].map(String::from).into();
    }
    let Some(mut target) = targets.first().cloned() else {
        fail!("Name a replacement material, for example “Replace spruce stairs with oak stairs”.");
    };
    if sources.len() > 1 || (!lighter && !darker && targets.len() > 1) {
        fail!("Replace one material at a time. Separate additional changes with “then”.");
    }
    let planks = has!(after, "planks?");
    if roof && target.ends_with("_planks") && !planks {
        target = shaped(&target, "oak_stairs")?;
    }
    let present = |fits: &dyn Fn(&str) -> bool| -> Vec<_> {
        site.materials.iter().filter(|id| fits(id)).cloned().collect()
    };
    let mut choices;
    if let Some(source) = sources.first() {
        let as_planks = has!(before, "planks?");
        choices = present(&|id| {
            id == source
                || (!as_planks
                    && source.ends_with("_planks")
                    && family(id) == family(source)
                    && (!roof || id.ends_with("_stairs")))
        });
        if choices.is_empty() {
            // The preview says that this block is not there.
            choices.push(if as_planks { source.clone() } else { shaped(source, &target)? });
        }
    } else {
        let shape = if roof {
            "_stairs"
        } else {
            ["_planks", "_log", "_slab"].into_iter().find(|s| target.ends_with(s)).unwrap_or("")
        };
        choices = present(&|id| id.ends_with(shape));
        if choices.is_empty() && target.ends_with("_planks") && !has!(text, "planks") {
            choices = present(&|id| id.ends_with("_stairs"));
        }
    }
    let [from] = &choices[..] else {
        fail!("Name both blocks to change, for example “Replace spruce stairs with oak stairs”.");
    };
    let mut to = if planks { target } else { shaped(&target, from)? };
    if lighter || darker {
        let shades = targets.iter().map(|id| shaped(id, from)).collect::<Result<Vec<_>>>()?;
        let shades: Vec<_> = shades.into_iter().filter(|id| id != from).collect();
        to = shades[option % shades.len()].clone();
    }
    let mut step = step("replace");
    step.insert("from".into(), filtered(before.to_owned(), after, from)?.into());
    step.insert("to".into(), to.into());
    step.insert("linked".into(), linked.into());
    Ok(step)
}

pub fn optimize(text: &str, linked: bool) -> Step {
    let percent = re!(r"(\d+)\s*(?:%|percent)").captures(text).map_or(25, |m| number(&m[1]));
    let items = has!(text, "hollow|items?|materials?|blocks?|survival")
        && !has!(text, "cheap|cheaper|costs?|budget|prices?");
    let mut step = step("optimize");
    step.insert("metric".into(), if items { "items" } else { "cost" }.into());
    step.insert("percent".into(), percent.into());
    if !items {
        step.insert("linked".into(), linked.into());
    }
    step
}

/// New settings for the Waterfront. The numbers in a step are absolute.
pub fn district(text: &str, settings: &Value) -> Result<Step> {
    macro_rules! after {
        ($noun:expr) => {
            re!(concat!(
                r"\b(?:",
                $noun,
                r")\b(?: width| elevation| level| height)?(?: from -?\d+)? (?:up )?(?:(to|by) )?(-?\d+)\b"
            ))
        };
    }
    let mut step = step("district");
    let raises = has!(text, "raise|lower");
    for (key, words, less) in [
        ("raise", after!("quay"), has!(text, "lower")),
        ("street", after!("street|road"), has!(text, "narrow")),
        ("floors", after!("floors|storeys|stories"), has!(text, "narrow")),
    ] {
        let Some(m) = words.captures(text) else { continue };
        let mut n = number(&m[2]);
        let relative = m.get(1).map_or(key == "raise" && raises, |word| word.as_str() == "by");
        if relative {
            n = settings[key].as_i64().unwrap_or(0) + if less { -n } else { n };
        }
        step.insert(key.into(), n.into());
    }
    if !step.contains_key("floors") {
        let floors = re!(r"\b(\d+) (?:floors|storeys|stories)(?: to (\d+))?\b").captures(text);
        step.extend(floors.map(|m| ("floors".into(), number(m.get(2).map_or(&m[1], |n| n.as_str())).into())));
    }
    if has!(text, "roof|roofs|roofing") {
        let roofs = re!(r"\b(?:spruce|brick|dark prismarine|deepslate tile|cherry)\b");
        step.extend(roofs.find_iter(text).last().map(|m| ("roof".into(), id_of(m.as_str()).into())));
    }
    if step.len() == 1 {
        fail!(
            "Specify Waterfront settings, for example “Raise the quay by 3, street width 9, 3 floors, brick roof”."
        );
    }
    Ok(step)
}

/// Another material, style or variant for the steps of a plan that it fits.
pub fn refine(text: &str, steps: &[Value]) -> Result<Vec<Value>> {
    let mut materials = materials_in(text);
    let style = super::words::style_in(text);
    let another = has!(text, "another|different|variation|next");
    if materials.is_empty() {
        if has!(text, "lighter|lighten|brighter") {
            materials.push("birch_planks".into());
        } else if has!(text, "darker|darken") {
            materials.push("dark_oak_planks".into());
        }
    }
    let linked = if has!(text, "source only|only (?:change )?the source") {
        Some(false)
    } else {
        has!(text, "linked|copies").then_some(true)
    };
    let mut next = steps.to_vec();
    for step in &mut next {
        if step["op"] == "generate" {
            if another {
                step["variant"] = ((step["variant"].as_i64().unwrap_or(0) + 1) % 3).into();
            }
            if let Some(style) = style {
                step["style"] = style.into();
            }
            if let Some(material) = materials.first() {
                step["material"] = material.as_str().into();
            }
        }
        if !crate::schema::can_include_copies(step) {
            continue;
        }
        if let Some(linked) = linked {
            step["linked"] = linked.into();
        }
        if step["op"] != "replace" {
            continue;
        }
        refuse_places(text)?;
        if materials.len() > 1 {
            fail!("Choose one replacement material or specify a new replace step.");
        }
        let name = |v: &Value| id_of(base(v.as_str().unwrap_or("")));
        let from = name(&step["from"]);
        if let Some(material) = materials.first() {
            let to = if has!(text, "planks?") { material.clone() } else { shaped(material, &from)? };
            step["to"] = to.into();
        } else if another {
            for wood in ["birch_planks", "oak_planks", "spruce_planks"] {
                let id = shaped(wood, &from)?;
                if id != from && id != id_of(step["to"].as_str().unwrap_or("")) {
                    step["to"] = id.into();
                    break;
                }
            }
        }
    }
    if next == steps {
        fail!("Specify a new material, style, variant or linked scope, or enter a new request.");
    }
    Ok(next)
}
