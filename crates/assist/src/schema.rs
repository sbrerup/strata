//! The fields of every operation, the schemas that agents see, and their validation.
//! One table serves plans in the editor, MCP discovery, the help and the engine.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::LazyLock;
use strata_build::generators::Kind;
use strata_core::parts::{take_utf16, utf16_len};
use strata_core::{LIMIT, Result, coords, fail};

/// Every operation, in the order of lists and messages.
pub const OPERATIONS: [&str; 14] = [
    "check",
    "copy",
    "detail",
    "district",
    "draw",
    "generate",
    "mix",
    "optimize",
    "pattern",
    "radial",
    "replace",
    "resize",
    "route",
    "transform",
];

pub fn integer(lo: i32, hi: i32) -> Value {
    json!({"type": "integer", "minimum": lo, "maximum": hi})
}
pub fn string(longest: usize) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": longest})
}
pub fn boolean() -> Value {
    json!({"type": "boolean"})
}
pub fn list(items: Value, min: usize, max: usize) -> Value {
    json!({"type": "array", "items": items, "minItems": min, "maxItems": max})
}
pub fn choice<S: AsRef<str>>(options: &[S]) -> Value {
    json!({"type": "string", "enum": options.iter().map(AsRef::as_ref).collect::<Vec<_>>()})
}
/// An object with these fields and no others.
pub fn object(properties: Map<String, Value>, required: &[&str]) -> Value {
    let mut schema = json!({"type": "object", "properties": properties, "additionalProperties": false});
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}
/// `[x, y, z]`
pub fn coordinate() -> Value {
    list(integer(-LIMIT, LIMIT), 3, 3)
}
/// Two corners in any order.
pub fn area() -> Value {
    list(coordinate(), 2, 2)
}
/// The name or UID of a part.
pub fn part() -> Value {
    string(80)
}

fn generation_guide() -> String {
    let size = |k: &Kind| format!("{} {}/{}", k.name(), coords(k.minimum(), "x"), coords(k.standard(), "x"));
    format!(
        "Named design in an empty plot (front north, max 128 per axis). XYZ min/default: {}. A one-layer \
         plot uses default height except floor and roof. Floor replaces the bottom layer. Roof replaces its \
         box and can rise above it. Use solid material and trim (pitched roof also accepts stairs). Styles \
         include rustic, Japanese, Nordic, gothic, modern, desert, jungle and fantasy.",
        Kind::ALL.iter().map(size).collect::<Vec<_>>().join(", ")
    )
}

type Fields = Vec<(&'static str, Value)>;
/// What it does, its fields, the required ones, and whether it takes an area or a part.
fn operation(op: &str) -> (String, Fields, &'static [&'static str], bool) {
    let flag = boolean;
    let axis = || choice(&["x", "y", "z"]);
    let seed = || integer(0, 1_000_000);
    let material = || string(120);
    let point = coordinate;
    let name = || string(80);
    let mirror = || choice(&["x", "z"]);
    let turns = || integer(0, 3);
    let (about, fields, required, scoped): (&str, Fields, &[&str], bool) = match op {
        "check" => (
            "Check states and supports. Standalone ignores support outside the region.",
            vec![("standalone", flag())],
            &[],
            true,
        ),
        "copy" => (
            "Copy a region to origin (new minimum) or repeat count times by offset. Mirror first, then rotate \
             clockwise by quarter turns. Set linked to create or extend a source part.",
            vec![
                ("origin", point()),
                ("offset", point()),
                ("count", integer(1, 1024)),
                ("mirror", mirror()),
                ("turns", turns()),
                ("linked", flag()),
                ("name", name()),
            ],
            &[],
            true,
        ),
        "detail" => (
            "Change an existing sign line (side defaults to front, line 1–4, plain text) or a stack count \
             (zero-based slot, current item ID, new quantity). Find locations with read_region details=true.",
            vec![
                ("at", point()),
                ("side", choice(&["front", "back"])),
                ("line", integer(1, 4)),
                ("text", string(64)),
                ("slot", integer(0, 26)),
                ("item", material()),
                ("quantity", integer(1, 99)),
            ],
            &["at"],
            false,
        ),
        "district" => (
            "Revise all of Waterfront. Absolute settings, odd street width.",
            vec![
                ("raise", integer(-4, 8)),
                ("street", integer(3, 11)),
                ("floors", integer(1, 4)),
                ("roof", choice(&["spruce", "brick", "dark_prismarine", "deepslate_tile", "cherry"])),
            ],
            &[],
            false,
        ),
        "draw" => (
            "Place a state in a box (default), shape or at points. A line joins corners in order. Use points \
             for paired doors or beds. Air erases design cells. Other replacements require overwrite. Name \
             creates a part. Use part with linked=true to repeat edits inside a source.",
            vec![
                ("block", material()),
                ("shape", choice(&["box", "line", "cylinder", "ellipsoid"])),
                ("axis", axis()),
                ("points", list(point(), 1, 4096)),
                ("hollow", flag()),
                ("linked", flag()),
                ("overwrite", flag()),
                ("name", name()),
            ],
            &["block"],
            true,
        ),
        "generate" => (
            "",
            vec![
                ("kind", choice(&Kind::ALL.map(Kind::name))),
                ("material", material()),
                ("trim", material()),
                ("variant", integer(0, 2)),
                ("seed", seed()),
                ("name", name()),
                ("style", string(160)),
            ],
            &["kind"],
            true,
        ),
        "mix" => (
            "Weather one material using up to 9 same-shape palette IDs and optional positive weights. Use \
             part with linked=true to repeat the same mix on copies.",
            vec![
                ("from", material()),
                ("linked", flag()),
                ("palette", list(material(), 1, 9)),
                ("weights", list(integer(1, 1_000_000), 1, 9)),
                ("seed", seed()),
            ],
            &["from", "palette"],
            true,
        ),
        "optimize" => (
            "Target a cost reduction via substitution or reduce items by hollowing solids.",
            vec![
                ("metric", choice(&["cost", "items"])),
                ("percent", integer(1, 90)),
                ("from", material()),
                ("to", material()),
                ("linked", flag()),
            ],
            &[],
            true,
        ),
        "pattern" => (
            "Stamp layers from origin. Layers increase Y, rows increase Z, characters increase X. A-Z, a-z, \
             0-9 index palette in order. Dot skips. Use air to erase. Name creates a part. Use part with \
             linked=true to repeat edits inside a source.",
            vec![
                ("origin", point()),
                ("part", part()),
                ("linked", flag()),
                ("palette", list(material(), 1, 62)),
                ("layers", list(list(string(128), 1, 128), 1, 128)),
                ("overwrite", flag()),
                ("name", name()),
            ],
            &["origin", "palette", "layers"],
            false,
        ),
        "radial" => (
            "Repeat around a pivot in block centers (halves allowed). Count 2 or 4 includes the original. \
             Defaults to four around Y. Linking requires Y.",
            vec![
                (
                    "pivot",
                    list(
                        json!({"type": "number", "minimum": -LIMIT, "maximum": LIMIT, "multipleOf": 0.5}),
                        3,
                        3,
                    ),
                ),
                ("axis", axis()),
                ("count", json!({"enum": [2, 4]})),
                ("linked", flag()),
            ],
            &["pivot"],
            true,
        ),
        "replace" => (
            "Swap materials of the same shape. From may filter states, e.g. oak_stairs[facing=west]. To is a \
             plain ID. Set linked to propagate matches in the source to oriented copies.",
            vec![("from", material()), ("to", material()), ("linked", flag())],
            &["from", "to"],
            true,
        ),
        "resize" => (
            "Set the final length. For repeat mode specify fixed ends and bay width.",
            vec![
                ("axis", axis()),
                ("length", integer(1, 8192)),
                ("mode", choice(&["stretch", "repeat", "roof"])),
                ("fixedStart", integer(0, 8192)),
                ("fixedEnd", integer(0, 8192)),
                ("bay", integer(1, 8192)),
                ("centerLinked", flag()),
            ],
            &["axis", "length"],
            true,
        ),
        "route" => (
            "Trace between start and finish (feet) or use a saved route name such as A1.",
            vec![
                ("start", point()),
                ("finish", point()),
                ("name", name()),
                ("doors", flag()),
                ("ladders", flag()),
            ],
            &[],
            true,
        ),
        "transform" => (
            "Move or reorient design blocks in place. Mirror first, then turns clockwise about Y, then offset \
             or origin (new minimum). Uses any named pivot. Move entire linked regions.",
            vec![("origin", point()), ("offset", point()), ("mirror", mirror()), ("turns", turns())],
            &[],
            true,
        ),
        _ => unreachable!("only names from OPERATIONS"),
    };
    let about = if op == "generate" { generation_guide() } else { about.to_owned() };
    (about, fields, required, scoped)
}
static STEPS: LazyLock<BTreeMap<&str, Value>> = LazyLock::new(|| {
    let schema = |op: &&'static str| {
        let (about, mut fields, required, scoped) = operation(op);
        if scoped {
            fields.extend([("area", area()), ("part", part())]);
        }
        fields.extend([("label", string(160)), ("op", choice(&[op]))]);
        let properties = fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        let mut schema = object(properties, &[&["op"], required].concat());
        schema["description"] = about.into();
        (*op, schema)
    };
    OPERATIONS.iter().map(schema).collect()
});

/// The schema of one operation, or None if there is no such operation.
pub fn step(op: &str) -> Option<Value> {
    STEPS.get(op).cloned()
}
/// "Unknown operation. Choose check, copy, …."
pub fn unknown_operation() -> String {
    format!("Unknown operation. Choose {}.", OPERATIONS.join(", "))
}
/// The combined schema of the `steps` field, short for compact mode.
pub fn steps(compact: bool) -> Value {
    let mut fields = Map::new();
    if !compact {
        // Name the union once. Repeating shared fields for every operation makes
        // discovery much larger on every turn of a model.
        for (op, schema) in STEPS.iter() {
            for (key, value) in schema["properties"].as_object().into_iter().flatten() {
                // Copy and pattern have the wider version of these fields.
                if !matches!((*op, key.as_str()), ("radial", "count") | ("mix", "palette")) {
                    fields.insert(key.clone(), value.clone());
                }
            }
        }
    }
    fields.insert("op".into(), choice(&OPERATIONS));
    let mut step = object(fields, &["op"]);
    if compact {
        step["additionalProperties"] = true.into();
        step["description"] = "Fields via describe_step.".into();
    }
    list(step, 1, 12)
}

/// A whole number, also when it was written as `3.0`.
pub fn whole(value: &Value) -> Option<i64> {
    let number = value.as_f64().filter(|n| n.fract() == 0.0 && n.abs() < 9e15)?;
    Some(number as i64)
}
/// Equal as JSON, where `2` and `2.0` are the same number.
fn same(a: &Value, b: &Value) -> bool {
    if a.is_number() { a.as_f64() == b.as_f64() } else { a == b }
}
fn describe(schema: &Value) -> String {
    let count = |key: &str| schema[key].as_i64().unwrap_or(0);
    if let Some(options) = schema["enum"].as_array() {
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        return options.iter().map(text).collect::<Vec<_>>().join(" | ");
    }
    match schema["type"].as_str().unwrap_or("") {
        "array" => match (count("minItems"), count("maxItems")) {
            (lo, hi) if lo == hi => format!("{lo} array elements"),
            (lo, hi) => format!("{lo}–{hi} array elements"),
        },
        "integer" => format!("integer in [{}, {}]", count("minimum"), count("maximum")),
        "number" => format!("number in [{}, {}] in half steps", count("minimum"), count("maximum")),
        "string" => format!("nonempty string up to {} characters", count("maxLength")),
        other => other.to_owned(),
    }
}
/// Checks a value against a schema. `path` names it in the message, such as `steps[0]`.
pub fn validate(value: &Value, schema: &Value, path: &str) -> Result {
    let limit = |key: &str, fallback: f64| schema[key].as_f64().unwrap_or(fallback);
    let options = schema["enum"].as_array();
    let listed = || options.is_none_or(|o| o.iter().any(|v| same(v, value)));
    let fits = match (schema["type"].as_str(), value) {
        (None, _) => options.is_some() && listed(),
        (Some("string"), Value::String(s)) => {
            !s.trim().is_empty() && utf16_len(s) <= limit("maxLength", 256.0) as usize && listed()
        }
        (Some("boolean"), Value::Bool(_)) => true,
        (Some("integer" | "number"), Value::Number(n)) => n.as_f64().is_some_and(|n| {
            let range = limit("minimum", 0.0)..=limit("maximum", 0.0);
            range.contains(&n) && n % limit("multipleOf", 1.0) == 0.0
        }),
        (Some("object"), Value::Object(fields)) => return validate_fields(fields, schema, path),
        (Some("array"), Value::Array(items)) => {
            let count = limit("minItems", 0.0) as usize..=limit("maxItems", 0.0) as usize;
            if count.contains(&items.len()) {
                for (i, item) in items.iter().enumerate() {
                    validate(item, &schema["items"], &format!("{path}[{i}]"))?;
                }
                return Ok(());
            }
            false
        }
        _ => false,
    };
    if !fits {
        fail!("{path} expects {}.", describe(schema));
    }
    Ok(())
}
fn validate_fields(fields: &Map<String, Value>, schema: &Value, path: &str) -> Result {
    let path = if path.is_empty() { String::new() } else { format!("{path}.") };
    let required = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    if let Some(missing) = required.into_iter().find(|k| !fields.contains_key(*k)) {
        fail!("Missing {path}{missing}.");
    }
    let known = schema["properties"].as_object();
    for (key, value) in fields {
        match known.and_then(|k| k.get(key)) {
            Some(schema) => validate(value, schema, &format!("{path}{key}"))?,
            None if schema["additionalProperties"] == true => {}
            None => {
                let names: Vec<_> = known.into_iter().flatten().map(|(k, _)| k.as_str()).collect();
                fail!("Unexpected {path}{}. Allowed fields: {}.", take_utf16(key, 80), names.join(", "));
            }
        }
    }
    if fields.contains_key("part") && fields.contains_key("area") {
        fail!("{path}Choose either part or area.");
    }
    Ok(())
}

/// Whether a step can also change the linked copies of its part.
pub fn can_include_copies(step: &Value) -> bool {
    match step["op"].as_str() {
        Some("replace") => true,
        Some("optimize") => step["metric"] != "items",
        Some("draw" | "pattern" | "mix") => step.get("part").is_some() && step.get("name").is_none(),
        _ => false,
    }
}
/// The fields of a step, and what they mean together.
pub fn validate_step(step: &Value) -> Result {
    let op = step["op"].as_str().unwrap_or("");
    let Some(schema) = STEPS.get(op) else { fail!("{}", unknown_operation()) };
    validate(step, schema, "")?;
    let has = |key: &str| step.get(key).is_some();
    match op {
        "district" if whole(&step["street"]).is_some_and(|n| n % 2 == 0) => {
            fail!("Choose an odd street width.");
        }
        "detail" => {
            let sign = has("text") || has("line") || has("side");
            let stock = has("slot") || has("quantity") || has("item");
            let complete =
                if sign { has("text") && has("line") } else { has("slot") && has("quantity") && has("item") };
            if sign == stock || !complete {
                fail!("Use line and text with an optional side, or slot, item and quantity.");
            }
        }
        "draw" | "pattern" | "mix" if step["linked"] == true && !can_include_copies(step) => {
            fail!("To edit linked copies, give an existing source part and omit name.");
        }
        "route" if has("name") => {
            if ["part", "area", "start", "finish"].into_iter().any(has) {
                fail!("Use route name alone or give start and finish with an optional scope.");
            }
        }
        "route" if !has("start") || !has("finish") => {
            fail!("Give a saved route name or both start and finish at feet level.");
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(step: Value) -> String {
        validate_step(&step).unwrap_err().0
    }
    #[test]
    fn same_schemas_as_before() {
        let old: Value = serde_json::from_str(include_str!("../tests/data/schemas.json")).unwrap();
        assert_eq!(old["steps"], steps(false));
        assert_eq!(old["compact"], steps(true));
        for op in OPERATIONS {
            assert_eq!(old["operations"][op], step(op).unwrap(), "{op}");
        }
        assert_eq!(step("bogus"), None);
        // Fields that several operations share mean the same in all of them.
        let all = steps(false);
        for (op, schema) in STEPS.iter() {
            for (key, value) in schema["properties"].as_object().unwrap() {
                let wider =
                    key == "op" || (*op == "radial" && key == "count") || (*op, &**key) == ("mix", "palette");
                assert!(wider || all["items"]["properties"][key] == *value, "{op} {key}");
            }
        }
    }
    #[test]
    fn messages() {
        for (step, text) in [
            (json!({}), &*unknown_operation()),
            (json!([1]), &*unknown_operation()),
            (json!({"op": 3}), &*unknown_operation()),
            (json!({"op": "resize", "axis": "x"}), "Missing length."),
            (json!({"op": "resize", "axis": "w", "length": 3}), "axis expects x | y | z."),
            (json!({"op": "resize", "axis": "x", "length": 0}), "length expects integer in [1, 8192]."),
            (json!({"op": "resize", "axis": "x", "length": 2.5}), "length expects integer in [1, 8192]."),
            (
                json!({"op": "check", "x": 1}),
                "Unexpected x. Allowed fields: area, label, op, part, standalone.",
            ),
            (json!({"op": "check", "area": [[1, 2, 3]]}), "area expects 2 array elements."),
            (
                json!({"op": "check", "area": [[1, 2.5, 3], [1, 2, 3]]}),
                "area[0][1] expects integer in [-30000000, 30000000].",
            ),
            (
                json!({"op": "check", "area": [[1, 2, 3], [1, 2, 3]], "part": "A"}),
                "Choose either part or area.",
            ),
            (json!({"op": "check", "part": "  "}), "part expects nonempty string up to 80 characters."),
            (json!({"op": "check", "standalone": 1}), "standalone expects boolean."),
            (json!({"op": "mix", "from": "stone", "palette": []}), "palette expects 1–9 array elements."),
            (
                json!({"op": "radial", "pivot": [0, 0.25, 0]}),
                "pivot[1] expects number in [-30000000, 30000000] in half steps.",
            ),
            (json!({"op": "radial", "pivot": [0, 0, 0], "count": 3}), "count expects 2 | 4."),
            (json!({"op": "district", "street": 4}), "Choose an odd street width."),
            (
                json!({"op": "detail", "at": [0, 0, 0], "line": 1}),
                "Use line and text with an optional side, or slot, item and quantity.",
            ),
            (
                json!({"op": "detail", "at": [0, 0, 0], "line": 1, "text": "a", "slot": 0}),
                "Use line and text with an optional side, or slot, item and quantity.",
            ),
            (
                json!({"op": "draw", "block": "stone", "linked": true}),
                "To edit linked copies, give an existing source part and omit name.",
            ),
            (
                json!({"op": "route", "name": "A1", "part": "x"}),
                "Use route name alone or give start and finish with an optional scope.",
            ),
            (
                json!({"op": "route", "start": [0, 0, 0]}),
                "Give a saved route name or both start and finish at feet level.",
            ),
        ] {
            assert_eq!(refused(step), text);
        }
        for step in [
            json!({"op": "resize", "axis": "x", "length": 3.0}),
            json!({"op": "radial", "pivot": [0, 0.5, -1], "count": 2.0}),
            json!({"op": "detail", "at": [0, 0, 0], "line": 1, "text": "a", "side": "back"}),
            json!({"op": "route", "name": "A1", "doors": false}),
        ] {
            validate_step(&step).unwrap();
        }
        let plan = object(Map::from_iter([("steps".into(), steps(false))]), &["steps"]);
        let text = |plan_: Value| validate(&plan_, &plan, "").unwrap_err().0;
        assert_eq!(text(json!({"steps": [{}]})), "Missing steps[0].op.");
        assert!(
            text(json!({"steps": [{"op": "a"}]})).starts_with("steps[0].op expects check | copy | detail |")
        );
        assert_eq!(text(json!({"steps": 1})), "steps expects 1–12 array elements.");
        validate(
            &json!({"steps": [{"op": "copy", "more": 1}]}),
            &object(Map::from_iter([("steps".into(), steps(true))]), &[]),
            "",
        )
        .unwrap();
    }
    #[test]
    fn copies() {
        for (step, yes) in [
            (json!({"op": "replace"}), true),
            (json!({"op": "optimize"}), true),
            (json!({"op": "optimize", "metric": "items"}), false),
            (json!({"op": "draw", "part": "A"}), true),
            (json!({"op": "draw", "part": "A", "name": "B"}), false),
            (json!({"op": "mix"}), false),
            (json!({"op": "copy", "part": "A"}), false),
        ] {
            assert_eq!(can_include_copies(&step), yes, "{step}");
        }
    }
}
