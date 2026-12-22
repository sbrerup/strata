//! What leaves this computer with a request. The consent dialog shows exactly this.

use super::{Request, reference};
use crate::plan_file::place;
use crate::read;
use serde_json::{Value, json};
use strata_core::{Result, amount, fail};

const MAX_TEXT: usize = 256 * 1024;
const MAX_MAP: usize = 4096;

pub struct Brief {
    /// `{prompt, context, previous}`
    pub text: Value,
    /// The picture as PNG: only what is visible, without anything the file says about itself.
    pub picture: Option<Vec<u8>>,
}
impl Brief {
    pub fn new(request: &Request) -> Result<Self> {
        let prompt = request.prompt.trim();
        if prompt.is_empty() {
            fail!("Describe an edit or choose an example.");
        }
        let mut context = read::context(&request.world, None)?;
        if let Some(area) = request.world.selection.filter(|a| a.volume() <= 512.0) {
            // A selection that is too varied still has its list of materials.
            let map = read::region(&request.world, None, &json!({"area": read::bounds(area)}));
            if let Ok(map) = map
                && map.to_string().len() <= MAX_MAP
            {
                context["selectionMap"] = map;
            }
        }
        if !request.palette.is_empty() {
            context["referencePalette"] = request.palette.as_slice().into();
        }
        if let Some(report) = request.report.as_ref().filter(|r| r.as_object().is_some_and(|r| !r.is_empty()))
        {
            context["previousReport"] = report.clone();
        }
        if let Some(about) = &request.image_about {
            context["imageDescription"] = about.as_str().into();
        }
        let previous = request.current.as_ref().map_or_else(|| json!({}), |plan| plan.to_value());
        let text = json!({"prompt": prompt, "context": context, "previous": previous});
        if text.to_string().len() > MAX_TEXT {
            fail!("The design brief is too large to send. Select a smaller area.");
        }
        let picture = request.image.as_deref().map(|bytes| {
            let Ok(png) = reference::flat(reference::open(bytes)?).png() else {
                fail!("Could not encode the reference image.")
            };
            Ok(png)
        });
        Ok(Self { text, picture: picture.transpose()? })
    }
    /// The same in a few readable lines.
    pub fn summary(&self) -> String {
        let context = &self.text["context"];
        let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
        let title = format!(
            "{}  ·  {}",
            text(&context["title"]),
            amount(context["blocks"].as_i64().unwrap_or(0), "block")
        );
        let mut lines = vec!["Your request".into(), text(&self.text["prompt"])];
        lines.extend([String::new(), "Project details".into(), title]);
        lines.push(format!(
            "Coordinates  {}  →  {}",
            place(&context["scope"][0]),
            place(&context["scope"][1])
        ));
        let parts = context["parts"].as_array().map_or(&[][..], Vec::as_slice);
        for part in parts.iter().filter(|part| part["area"] == context["selection"]) {
            lines.push(format!("Selected part  ·  {}", text(&part["name"])));
        }
        let materials = context["materials"].as_object().map_or(0, serde_json::Map::len);
        lines.push(format!(
            "{}  ·  {}",
            amount(parts.len() as i64, "named part"),
            amount(materials as i64, "material type")
        ));
        if !parts.is_empty() {
            let names: Vec<_> = parts.iter().take(4).map(|part| text(&part["name"])).collect();
            lines.push(names.join(", ") + if parts.len() > 4 { "…" } else { "" });
        }
        lines.push("Block counts, inventory, prices and protected areas".into());
        for (key, line) in [
            ("selectionMap", "Selected cells · exact block states and layout"),
            ("district", "District settings and route endpoints"),
            ("referencePalette", "Palette from your reference image"),
        ] {
            if context.get(key).is_some() {
                lines.push(line.into());
            }
        }
        let notes = ["style", "palette", "brief", "decisions"].map(|key| text(&context["memory"][key]));
        if notes.iter().any(|note| !note.is_empty()) {
            lines.extend([String::new(), "Project notes".into()]);
            lines.extend(notes.into_iter().filter(|note| !note.is_empty()));
        }
        if self.text["previous"].get("steps").is_some() {
            lines.extend([String::new(), "The previous proposal and its check results are included.".into()]);
        }
        lines.join("\n")
    }
    /// As the turn takes it.
    pub(super) fn input(&self) -> Value {
        let mut input = json!([{"type": "text", "text": self.text.to_string()}]);
        if let (Some(picture), Some(parts)) = (&self.picture, input.as_array_mut()) {
            let url = format!("data:image/png;base64,{}", crate::picture::to_base64(picture));
            parts.push(json!({"type": "image", "url": url}));
        }
        input
    }
}
