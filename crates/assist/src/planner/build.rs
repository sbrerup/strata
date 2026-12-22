//! Requests for something new: structures, shapes, single blocks and copies.

use super::edit::{Step, step};
use super::site::{Part, Site, read_area};
use super::words::{drawn_block, has, kind_in, materials_in, number, re, style_in};
use serde_json::{Value, json};
use strata_core::{Area, LIMIT, Pos, Result, fail};

pub fn corners(area: Area) -> Value {
    json!([area.lo.to_array(), area.hi.to_array()])
}

pub fn generate(text: &str, site: &Site, option: usize) -> Result<Step> {
    let Some(kind) = kind_in(text) else {
        fail!("Choose a house, castle, market, tower, garden, entrance, interior, roof or floor.");
    };
    let variant = if has!(text, "flat|checker|checkered|checkerboard|spire|workshop|hedged") {
        2
    } else if has!(text, "hip|hipped|border|bordered|pond|study|peaked") {
        1
    } else {
        option
    };
    let mut step = step("generate");
    step.insert("kind".into(), kind.into());
    step.insert("variant".into(), variant.into());
    let mut materials = materials_in(text);
    if let Some(style) = style_in(text).or(style_in(&site.style)) {
        step.insert("style".into(), style.into());
        // "Cherry" is a style, and a material only as "cherry planks".
        if !text.contains(&format!("{style} planks")) {
            materials.retain(|id| *id != format!("{style}_planks"));
        }
    }
    let materials = if materials.is_empty() { &site.palette } else { &materials };
    for (key, id) in ["material", "trim"].into_iter().zip(materials) {
        step.insert(key.into(), id.as_str().into());
    }
    if let Some(m) = re!(r"\bseed (\d+)\b").captures(text) {
        step.insert("seed".into(), number(&m[1]).into());
    }
    if site.bounds.is_some() || site.selection.is_some() {
        return Ok(step);
    }
    let size = if let Some(m) = re!(r"\b(\d+)\s*[×x]\s*(\d+)\s*[×x]\s*(\d+)\b").captures(text) {
        let size = [1, 2, 3].map(|i| number(&m[i]));
        if size.iter().any(|n| !(1..=128).contains(n)) {
            fail!("Choose generation dimensions from 1 to 128 blocks along X, Y and Z.");
        }
        size
    } else if let Some(m) =
        re!(r"\b(\d+) (?:merchants?|stalls?)\b").captures(text).filter(|_| kind == "market")
    {
        let n = number(&m[1]);
        if !(1..=378).contains(&n) {
            fail!("Specify a market with 1 to 378 stalls.");
        }
        let rows = (1..=18).rev().find(|rows| rows * rows <= n && n % rows == 0).unwrap_or(1);
        let columns = n / rows;
        if columns > 21 {
            fail!("Choose a stall count that fits within a rectangle of 21 columns by 18 rows.");
        }
        [6 * columns - 1, 7, 7 * rows - 2]
    } else {
        return Ok(step);
    };
    step.insert("area".into(), corners(Area::sized(Pos::ZERO, Pos::from_array(size.map(|n| n as i32)))));
    Ok(step)
}

/// Coordinates are taken by the letter. Nothing that cannot be read is skipped, nothing
/// may be overwritten without saying so, and a typing error never erases.
pub fn draw(text: &str) -> Result<Step> {
    let start = re!(r"^(?:please )?(?:draw|build|create|make|fill|place|put) (?:an? )?");
    let text = &text[start.find(text).map_or(0, |m| m.end())..];
    let mut text = text.strip_suffix('.').unwrap_or(text);
    let mut step = step("draw");
    if let Some((name, at)) = text.split_once(" at ") {
        step.insert("block".into(), drawn_block(name)?.into());
        step.insert("points".into(), json!([triple(at)?]));
        return Ok(step);
    }
    let selection = text.strip_prefix("the ").unwrap_or(text);
    if let Some(name) = selection.strip_prefix("selection with ") {
        step.insert("block".into(), drawn_block(name)?.into());
        return Ok(step);
    }
    if let Some((shape, ends)) = text.split_once(" from ") {
        let Some((lo, hi)) = ends.split_once(" to ").filter(|(_, hi)| !hi.contains(" to ")) else {
            fail!("Give two corners, for example from -3,0,-3 to 3,5,3.");
        };
        step.insert("area".into(), json!([triple(lo)?, triple(hi)?]));
        text = shape;
    }
    if let Some(shape) = text.strip_prefix("hollow ") {
        step.insert("hollow".into(), true.into());
        text = shape;
    }
    let form = re!(r"^(.+?)? ?(box|line|cylinder|sphere|ellipsoid)(?: of (.+))?$").captures(text);
    let named = form.and_then(|m| {
        let block = match (m.get(1), m.get(3)) {
            (Some(name), None) | (None, Some(name)) => name.as_str().trim(),
            _ => return None,
        };
        let shape = m.get(2)?.as_str();
        Some((if shape == "sphere" { "ellipsoid" } else { shape }, block))
    });
    let Some((shape, block)) = named else {
        fail!("Specify one shape and one block, e.g. “Draw a glass box from 0,0,0 to 4,4,4”.");
    };
    step.insert("shape".into(), shape.into());
    step.insert("block".into(), drawn_block(block)?.into());
    Ok(step)
}
fn triple(text: &str) -> Result<Vec<i32>> {
    let numbers: Vec<_> = re!(r"\s*,\s*|\s+").split(text.trim()).collect();
    if numbers.len() != 3 {
        fail!("Use three integer coordinates such as -4,0,3.");
    }
    let whole = numbers.iter().map(|n| n.parse().ok().filter(|n: &i32| n.unsigned_abs() <= LIMIT as u32));
    let Some(point) = whole.collect() else { fail!("Use integer coordinates within ±30 million.") };
    Ok(point)
}

pub fn stack(text: &str, site: &Site, part: Option<&Part>) -> Result<Step> {
    let form = re!(
        r"^stack (\d{1,4}) (linked )?cop(?:y|ies)(?: of (.+?))? along ([-+]?)([xyz])(?: with (?:a )?gap (?:of )?(\d{1,5}))?\.?$"
    );
    let Some(m) = form.captures(text) else {
        fail!("Try “Stack 4 linked copies along Z with gap 1” on a selected region.");
    };
    let named = m.get(3).map(|name| name.as_str()).filter(|name| *name != "the selection");
    if named.is_some() && named != part.map(|p| p.words.as_str()) {
        fail!("Use the full name of the source part after “copies of”.");
    }
    let Some(area) = part.map(|p| p.area).or(site.selection) else {
        fail!("Select the source or name a part to stack.");
    };
    let axis = match &m[5] {
        "x" => 0,
        "y" => 1,
        _ => 2,
    };
    let gap = m.get(6).map_or(0, |n| number(n.as_str()) as i32);
    let mut offset = Pos::ZERO;
    offset[axis] = (area.size()[axis] + gap) * if &m[4] == "-" { -1 } else { 1 };
    let mut step = step("copy");
    step.insert("offset".into(), json!(offset.to_array()));
    step.insert("count".into(), number(&m[1]).into());
    step.insert("linked".into(), m.get(2).is_some().into());
    step.extend(part.map(|p| ("part".to_owned(), p.name.as_str().into())));
    Ok(step)
}

/// Gives several new structures their own ground, one block apart. A site that is already
/// built on is only divided inside the selection.
pub fn lay_out(steps: &mut [Step], site: &Site) -> Result {
    if site.selection.is_none() && (site.bounds.is_some() || site.blocks != 0) {
        return Ok(());
    }
    let mut plots: Vec<_> =
        steps.iter_mut().filter(|s| s["op"] == "generate" && !s.contains_key("part")).collect();
    if plots.len() < 2 {
        return Ok(());
    }
    let count = plots.len() as i32;
    let ground = site.selection.map(|b| (b.lo, b.size()));
    let axis = if ground.is_some_and(|(_, size)| size.z > size.x) { 2 } else { 0 };
    let mut start = ground.map_or(Pos::ZERO, |(lo, _)| lo);
    for step in &mut plots {
        let size = if let Some((_, mut size)) = ground {
            size[axis] = (size[axis] + 1) / count - 1;
            if size[axis] < 5 {
                fail!("Select a wider site for multiple buildings, with a gap between plots.");
            }
            size
        } else if let Some(area) = step.get("area").and_then(read_area) {
            area.size()
        } else {
            match step["kind"].as_str() {
                Some("castle") => Pos::new(27, 17, 25),
                Some("tower") => Pos::new(9, 17, 9),
                _ => Pos::new(15, 11, 13),
            }
        };
        step.insert("area".into(), corners(Area::sized(start, size)));
        start[axis] += size[axis] + 1;
    }
    Ok(())
}
