//! What the planner knows about a project.

use super::words::{has, re};
use super::words::{has_words, id_of, normalize, normalize_numbers};
use serde_json::Value;
use strata_core::block::registry;
use strata_core::parts::utf16_len;
use strata_core::{Area, Pos, Result, fail};

pub struct Part {
    pub name: String,
    /// The name as a request would write it.
    pub words: String,
    pub area: Area,
    pub copies: i64,
}
pub struct Site<'a> {
    /// Size of the selection, or of the whole project.
    pub size: Pos,
    /// Ids of the blocks in the selection or the project, sorted.
    pub materials: Vec<String>,
    pub parts: Vec<Part>,
    pub selection: Option<Area>,
    /// None for an empty project.
    pub bounds: Option<Area>,
    pub blocks: i64,
    pub routes: Vec<&'a Value>,
    /// The settings of a Waterfront.
    pub district: Option<&'a Value>,
    /// The style in the project notes.
    pub style: String,
    /// Materials of the reference picture, or else those in the project notes.
    pub palette: Vec<String>,
}

pub fn read_pos(v: &Value) -> Option<Pos> {
    let n = |i: usize| v.get(i)?.as_f64().map(|n| n as i32);
    Some(Pos::new(n(0)?, n(1)?, n(2)?))
}
pub fn read_area(v: &Value) -> Option<Area> {
    Some(Area { lo: read_pos(v.get(0)?)?, hi: read_pos(v.get(1)?)? })
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

impl<'a> Site<'a> {
    /// Reads the answer of `read::context`.
    pub fn read(context: &'a Value) -> Self {
        let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
        let part = |v: &Value| {
            let name = text(&v["name"]);
            let words = normalize_numbers(&name);
            let copies = v["copies"].as_i64().unwrap_or(0);
            Some(Part { name, words, area: read_area(&v["area"])?, copies })
        };
        let mut palette: Vec<_> =
            list(&context["referencePalette"]).filter_map(Value::as_str).map(id_of).collect();
        if palette.is_empty() {
            let noted = context["memory"]["palette"].as_str().unwrap_or("");
            palette = noted.split(',').map(id_of).filter(|id| registry().contains_key(id)).collect();
        }
        Self {
            size: read_pos(&context["dimensions"]).unwrap_or_default(),
            materials: context["materials"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(id, _)| id_of(id))
                .collect(),
            parts: list(&context["parts"]).filter_map(part).collect(),
            selection: read_area(&context["selection"]),
            bounds: read_area(&context["bounds"]),
            blocks: context["blocks"].as_i64().unwrap_or(0),
            routes: list(&context["routes"]).collect(),
            district: context.get("district"),
            style: normalize(context["memory"]["style"].as_str().unwrap_or("")),
            palette,
        }
    }
    /// The part that a request is about.
    pub fn target(&self, text: &str) -> Result<Option<&Part>> {
        // Something to preserve is never the target of an edit.
        let kept = re!(r"\b(?:preserv\w*|keep\w*|without)\b").find(text);
        let request = &text[..kept.map_or(text.len(), |m| m.start())];
        let named = self.parts.iter().filter(|p| has_words(request, &p.words));
        let longest = named.clone().map(|p| utf16_len(&p.words)).max();
        let mut named = named.filter(|p| Some(utf16_len(&p.words)) == longest);
        if let Some(part) = named.next() {
            if named.next().is_some() {
                fail!("Several parts match. Select one source and refer to it as the selection.");
            }
            return Ok(Some(part));
        }
        // A saved file has no selection. A short word such as "roof" is enough when only one
        // part has it in its name. Never when something is selected or something new is asked.
        if self.selection.is_some()
            || has!(request, "new|build|create|generate|add|draw|place|selection|selected")
        {
            return Ok(None);
        }
        let nouns = re!(
            r"\b(?:roof|road|parapets?|gable|walls?|windows?|arch|tower|railing|sails?|piers?|gate|spire|deck|bridge|facade|balcony|floor|pond|hub|bay|entrance|canopy|garden)\b"
        );
        let nouns: Vec<_> = nouns.find_iter(request).map(|m| m.as_str()).collect();
        let linked = nouns.is_empty() && has!(request, "linked (?:copies|parts?|instances?)");
        let mut found = self
            .parts
            .iter()
            .filter(|p| (linked && p.copies > 0) || nouns.iter().any(|noun| has_words(&p.words, noun)));
        let part = found.next();
        if found.next().is_some() {
            fail!("Several parts match. Use the full part name or select the intended source.");
        }
        Ok(part)
    }
}
