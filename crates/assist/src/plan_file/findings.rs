//! What a preview did and found, as text for the builder.

use crate::Preview;
use serde_json::Value;
use strata_core::{amount, copies, dims, number, spoken};

/// "minecraft:oak_stairs" → "Oak stairs"
fn name(id: &Value) -> String {
    spoken(id.as_str().unwrap_or("").rsplit(':').next().unwrap_or(""))
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn count(v: &Value) -> i64 {
    v.as_f64().unwrap_or(0.0) as i64
}
/// A price in its shortest form.
/// "-1,234.5"
fn units(v: &Value) -> String {
    let n = (v.as_f64().unwrap_or(0.0) * 1e6).round() / 1e6;
    let text = n.abs().to_string();
    let (whole, part) = text.split_at(text.find('.').unwrap_or(text.len()));
    format!("{}{}{part}", if n < 0.0 { "-" } else { "" }, number(whole.parse().unwrap_or(0)))
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
/// "1, 2, 3"
pub(crate) fn place(v: &Value) -> String {
    list(v).map(|n| count(n).to_string()).collect::<Vec<_>>().join(", ")
}
/// The most frequent first, and the rest as a number.
fn materials(items: &Value, limit: usize) -> Vec<String> {
    let mut items: Vec<_> = items.as_object().into_iter().flatten().collect();
    items.sort_by_key(|(_, n)| std::cmp::Reverse(count(n)));
    let rows = items.iter().take(limit);
    let mut rows: Vec<_> =
        rows.map(|(id, n)| format!("{}  ×  {}", number(count(n)), name(&id.as_str().into()))).collect();
    if items.len() > limit {
        rows.push(format!("+ {}", amount((items.len() - limit) as i64, "more material")));
    }
    rows
}
fn problems(findings: &Value) -> impl Iterator<Item = String> {
    list(findings).map(|f| format!("{}   {}", place(&f["position"]), text(&f["reason"])))
}
fn target(m: &Value) -> String {
    let met = if m["targetMet"] == true { "met" } else { "missed" };
    format!("{}% target {met}", count(&m["targetPercent"]))
}
fn saved(m: &Value) -> String {
    format!("{:.1}% saved", m["savingsPercent"].as_f64().unwrap_or(0.0))
}

/// The findings of the review: every step with what it measured, then the whole project.
pub fn findings(preview: &Preview) -> String {
    let report = &preview.report;
    let mut lines = vec![];
    for (i, m) in list(&report["milestones"]).enumerate() {
        let step = preview.plan.steps.get(i).unwrap_or(&Value::Null);
        let mut about = about(m, step);
        about[0] = format!("{}.  {}", i + 1, about[0]);
        lines.append(&mut about);
        lines.push(String::new());
    }
    if !preview.editable {
        return lines.join("\n");
    }
    lines.push(format!("Project checks · {}", amount(count(&report["issues"]), "finding")));
    lines.extend(problems(&report["findings"]));
    if count(&report["changedIntent"]) != 0 {
        lines.push(amount(count(&report["changedIntent"]), "changed clear instruction"));
    }
    if report["partsChanged"] == true {
        lines.push("Named parts or links change".into());
    }
    if report["objectsChanged"] == true {
        lines.push("Objects change".into());
    }
    if let Some(site) = report.get("siteTotals") {
        lines.push(format!(
            "Whole site · {} · {}",
            amount(count(&site["replacements"]), "replacement"),
            amount(count(&site["excavation"]), "excavation")
        ));
    }
    let mut section = |title: &str, items: &Value| {
        let rows = materials(items, 12);
        let any = !rows.is_empty();
        if any {
            lines.extend([String::new(), title.to_owned()]);
            lines.extend(rows);
        }
        any
    };
    let needed = section("Items for changed blocks", &report["requiredItems"]);
    if section("Displaced materials", &report["removedItems"]) || needed {
        lines.push(String::new());
        let change = units(&report["costChange"]);
        let noun = if change == "1" { "unit" } else { "units" };
        lines.push(format!("Estimated block cost change {change} {noun}"));
        lines.push("Unpriced items cost one unit.".into());
    }
    if let Some(stock) = report.get("stock_delta") {
        lines.extend([String::new(), "Stock change · separate from building materials".into()]);
        lines.extend(materials(stock, 12));
    }
    lines.join("\n")
}

/// One step. The first line is its heading.
fn about(m: &Value, step: &Value) -> Vec<String> {
    let op = text(&m["op"]);
    let n = |key: &str| count(&m[key]);
    let many = |key: &str| number(n(key));
    let mut lines = vec![];
    match op {
        "generate" => {
            let mut heading = format!("Build {} {}", name(&step["style"]), text(&m["kind"]));
            if let Some(material) = step.get("material") {
                heading += &format!(" · {}", name(material));
            }
            lines.push(heading.split_whitespace().collect::<Vec<_>>().join(" "));
            match text(&m["kind"]) {
                "roof" => lines.push("Replaces the whole roof box. The ridge can extend above it.".into()),
                "floor" => lines.push("Replaces the bottom layer only.".into()),
                _ => {}
            }
        }
        "detail" if m.get("line").is_some() => {
            lines.push(format!("Sign · {} · line {}", text(&m["side"]), n("line")));
            lines.push(format!("“{}” → “{}”", text(&m["before"]), text(&m["after"])));
        }
        "detail" => {
            lines.push(format!("{} · slot {}", name(&m["item"]), n("slot")));
            lines.push(format!("Stock · {} → {}", n("before"), n("after")));
        }
        "draw" | "pattern" => {
            lines.push(if op == "draw" {
                let usual = if step.get("points").is_some() { "points" } else { "box" };
                format!("{} · {}", name(&step["block"]), step["shape"].as_str().unwrap_or(usual))
            } else {
                format!("Pattern · {}", amount(list(&step["layers"]).count() as i64, "layer"))
            });
            lines.push(format!("{} placed · {} erased", many("placed"), many("erased")));
            if step["overwrite"] == true {
                lines.push("Replaces occupied cells.".into());
            }
            if let Some(part) = m.get("part") {
                lines.push(format!("New part · {}", text(part)));
            }
        }
        "copy" | "radial" | "transform" => {
            lines.push(match (op, n("count")) {
                ("transform", _) => format!("Move {}", amount(n("moved"), "block")),
                ("copy", n) => copies(n, ""),
                (_, positions) => format!("Radial · {}", amount(positions, "position")),
            });
            if let Some(axis) = step.get("mirror") {
                lines.push(format!("Mirror {}", text(axis).to_uppercase()));
            }
            if count(&step["turns"]) != 0 {
                lines.push(format!("Rotate {}° clockwise", 90 * count(&step["turns"])));
            }
            if let Some(part) = m.get("part") {
                lines.push(format!("Linked to {}", text(part)));
            }
            let to = &m["destination"];
            lines.push(format!("Destination · {} → {}", place(&to[0]), place(&to[1])));
        }
        "mix" => {
            lines.push(format!("Mix {}", name(&step["from"])));
            lines.push(format!("{} changed · {} skipped", many("changed"), many("skipped")));
            let rows = list(&step["palette"]).enumerate();
            lines.extend(rows.map(|(i, id)| format!("{} × {}", count(&m["counts"][i]), name(id))));
        }
        "optimize" if m["metric"] == "items" => {
            lines.push("Hollow enclosed solids".into());
            lines.push(format!("Items {} → {} · {}", many("beforeItems"), many("afterItems"), saved(m)));
            lines.push(target(m));
        }
        "replace" | "optimize" => {
            lines.push(format!("{} → {}", name(&m["from"]), name(&m["to"])));
            let (source, linked) = (many("source"), many("linked"));
            lines.push(format!("{source} in source · {linked} in copies · {} skipped", many("skipped")));
            if op == "optimize" {
                let (before, after) = (units(&m["beforeCost"]), units(&m["afterCost"]));
                lines.push(format!("Selection cost {before} → {after} · {}", saved(m)));
                lines.push(target(m));
            }
        }
        "resize" => {
            let size = crate::read::read_area(&m["after"]).map(|a| a.size()).unwrap_or_default();
            lines.push(format!("Resize to {}", dims(size)));
            lines.extend(list(&m["links"]).map(|link| text(link).to_owned()));
        }
        "district" => {
            lines.push(format!(
                "Waterfront · {} · {}",
                amount(n("entrances"), "entrance"),
                amount(n("crossings"), "crossing")
            ));
            let (preserved, conflicts) = (many("preserved"), amount(n("conflicts"), "conflict"));
            lines.push(format!("{preserved} preserved · {} excavated · {conflicts}", many("excavation")));
        }
        "route" => {
            let found = m["reachable"] == true;
            lines.push(if found { "Route found" } else { "Route blocked" }.into());
            if found {
                let steps = amount(n("horizontal"), "horizontal step");
                let ladders = amount(n("vertical"), "ladder step");
                lines.push(format!("{steps} · {ladders} · {} uncertain", n("uncertain")));
            }
            lines.extend(m["reason"].as_str().filter(|r| !r.is_empty()).map(str::to_owned));
            if let Some(at) = m.get("obstacle") {
                let what = if m["protected"] == true { "Protected cell" } else { "Obstacle" };
                lines.push(format!("{what} at {}", place(at)));
            }
        }
        _ => {
            lines.push(format!(
                "Checked {} · {}",
                amount(n("checked"), "design block"),
                amount(n("issues"), "finding")
            ));
            lines.extend(problems(&m["findings"]));
            lines.extend(materials(&m["inventory"], 6));
        }
    }
    if step["linked"] == true && matches!(op, "draw" | "pattern" | "mix") {
        lines.push(format!("{} updated in linked copies", amount(n("linked"), "cell")));
        if let Some(skipped) = m.get("skipped_copies") {
            lines.push(format!("Skipped {} for this step", copies(count(skipped), "whole ")));
            let conflict = |c: &Value| format!("{} · {}", place(&c["at"]), text(&c["reason"]));
            lines.extend(list(&m["conflicts"]).map(conflict));
        }
    }
    if op == "detail" {
        lines.push(place(&m["at"]));
    } else if list(&m["area"]).count() == 2 {
        let source = if m.get("destination").is_some() { "Source · " } else { "" };
        lines.push(format!("{source}{}  →  {}", place(&m["area"][0]), place(&m["area"][1])));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Plan, preview};
    use serde_json::json;
    use strata_core::World;
    use strata_core::format::load_bytes;

    fn shown(m: Value, step: Value) -> String {
        about(&m, &step).join("\n")
    }

    #[test]
    fn costs() {
        let read = |n: f64| units(&json!(n));
        assert_eq!([read(3903.0), read(-1234.5), read(-0.25)], ["3,903", "-1,234.5", "-0.25"]);
        assert_eq!([read(0.0), read(1.0), read(0.1 + 0.2)], ["0", "1", "0.3"]);
    }
    #[test]
    fn a_whole_review() {
        let mut w = load_bytes(include_bytes!("../../tests/data/cottage.strata")).unwrap();
        w.selection = Some(w.parts[0].source);
        let steps = vec![
            json!({"op": "replace", "from": "spruce_stairs", "to": "oak_stairs", "linked": true}),
            json!({"op": "check"}),
        ];
        let done = preview(&w, &Plan { title: None, steps: steps.clone() }).unwrap();
        assert_eq!(
            findings(&done),
            "1.  Spruce stairs → Oak stairs\n\
             6 in source · 48 in copies · 0 skipped\n\
             0, 5, 0  →  6, 8, 0\n\n\
             2.  Checked 63 design blocks · 0 findings\n\
             54  ×  Oak stairs\n\
             9  ×  Oak slab\n\
             0, 5, 0  →  6, 8, 8\n\n\
             Project checks · 0 findings\n\n\
             Items for changed blocks\n\
             54  ×  Oak stairs\n\n\
             Displaced materials\n\
             54  ×  Spruce stairs\n\n\
             Estimated block cost change 0 units\n\
             Unpriced items cost one unit."
        );
        let asked = preview(&w, &Plan { title: None, steps: steps[1..].to_vec() }).unwrap();
        let text = findings(&asked);
        assert!(
            text.starts_with("1.  Checked 7 design blocks") && !text.contains("Project checks"),
            "{text}"
        );
        let new = Plan {
            title: None,
            steps: vec![json!({"op": "generate", "kind": "floor", "area": [[0, 0, 0], [8, 0, 8]]})],
        };
        let text = findings(&preview(&World::default(), &new).unwrap());
        assert!(
            text.starts_with("1.  Build floor\nReplaces the bottom layer only.\n0, 0, 0  →  8, 0, 8\n\n")
        );
        assert!(text.contains("\n\nItems for changed blocks\n") && !text.contains("Displaced"), "{text}");
    }
    #[test]
    fn every_kind_of_step() {
        assert_eq!(
            shown(
                json!({"op": "generate", "kind": "castle", "area": [[0, 0, 0], [1, 2, 3]]}),
                json!({"style": "japanese", "material": "minecraft:cherry_planks"})
            ),
            "Build Japanese castle · Cherry planks\n0, 0, 0  →  1, 2, 3"
        );
        let sign = json!({"op": "detail", "at": [1, 2, 3], "line": 2, "side": "front", "before": "", "after": "Inn"});
        assert_eq!(shown(sign, json!({})), "Sign · front · line 2\n“” → “Inn”\n1, 2, 3");
        let stock = json!({"op": "detail", "at": [1, 2, 3], "item": "minecraft:bread", "slot": 4, "before": 0, "after": 9});
        assert_eq!(shown(stock, json!({})), "Bread · slot 4\nStock · 0 → 9\n1, 2, 3");
        assert_eq!(
            shown(
                json!({"op": "draw", "placed": 9, "erased": 0, "part": "Post", "linked": 3, "skipped_copies": 1,
                       "conflicts": [{"at": [4, 5, 6], "reason": "Occupied"}]}),
                json!({"block": "oak_fence", "points": [], "overwrite": true, "linked": true})
            ),
            "Oak fence · points\n9 placed · 0 erased\nReplaces occupied cells.\nNew part · Post\n\
             3 cells updated in linked copies\nSkipped 1 whole copy for this step\n4, 5, 6 · Occupied"
        );
        let pattern = shown(json!({"op": "pattern", "placed": 1, "erased": 2}), json!({"layers": [[], []]}));
        assert_eq!(pattern, "Pattern · 2 layers\n1 placed · 2 erased");
        let to = json!([[1, 1, 1], [2, 2, 2]]);
        assert_eq!(
            shown(
                json!({"op": "copy", "count": 1, "destination": to, "part": "Arch", "area": [[0, 0, 0], [1, 1, 1]]}),
                json!({"mirror": "x", "turns": 3})
            ),
            "1 copy\nMirror X\nRotate 270° clockwise\nLinked to Arch\nDestination · 1, 1, 1 → 2, 2, 2\n\
             Source · 0, 0, 0  →  1, 1, 1"
        );
        for (m, words) in [
            (json!({"op": "copy", "count": 3, "destination": to}), "3 copies"),
            (json!({"op": "radial", "count": 6, "destination": to}), "Radial · 6 positions"),
            (json!({"op": "transform", "moved": 12, "destination": to}), "Move 12 blocks"),
        ] {
            assert_eq!(shown(m, json!({})), format!("{words}\nDestination · 1, 1, 1 → 2, 2, 2"));
        }
        assert_eq!(
            shown(
                json!({"op": "mix", "changed": 5, "skipped": 1, "counts": [3, 2]}),
                json!({"from": "stone", "palette": ["andesite", "minecraft:tuff"]})
            ),
            "Mix Stone\n5 changed · 1 skipped\n3 × Andesite\n2 × Tuff"
        );
        assert_eq!(
            shown(
                json!({"op": "optimize", "metric": "items", "beforeItems": 100, "afterItems": 58,
                       "savingsPercent": 42, "targetPercent": 40, "targetMet": true}),
                json!({})
            ),
            "Hollow enclosed solids\nItems 100 → 58 · 42.0% saved\n40% target met"
        );
        assert_eq!(
            shown(
                json!({"op": "optimize", "from": "gold_block", "to": "stone", "source": 2, "linked": 0, "skipped": 0,
                       "beforeCost": 18.5, "afterCost": 2, "savingsPercent": 89.19, "targetPercent": 90, "targetMet": false}),
                json!({})
            ),
            "Gold block → Stone\n2 in source · 0 in copies · 0 skipped\n\
             Selection cost 18.5 → 2 · 89.2% saved\n90% target missed"
        );
        let resized = json!({"op": "resize", "after": [[0, 0, 0], [8, 4, 2]], "links": ["2 copies kept"]});
        assert_eq!(shown(resized, json!({})), "Resize to 9 × 5 × 3\n2 copies kept");
        assert_eq!(
            shown(
                json!({"op": "district", "entrances": 40, "crossings": 12, "preserved": 7, "excavation": 6, "conflicts": 5}),
                json!({})
            ),
            "Waterfront · 40 entrances · 12 crossings\n7 preserved · 6 excavated · 5 conflicts"
        );
        let found = json!({"op": "route", "reachable": true, "horizontal": 9, "vertical": 4, "uncertain": 0});
        assert_eq!(shown(found, json!({})), "Route found\n9 horizontal steps · 4 ladder steps · 0 uncertain");
        let blocked = json!({"op": "route", "reachable": false, "reason": "No way", "obstacle": [1, 2, 3], "protected": true});
        assert_eq!(shown(blocked, json!({})), "Route blocked\nNo way\nProtected cell at 1, 2, 3");
    }
}
