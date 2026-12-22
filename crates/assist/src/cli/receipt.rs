//! Review tokens. Commands share no memory, so saving repeats the preview and proves with
//! a token that the builder approved exactly this result of exactly this input.

use crate::Preview;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use strata_core::format::Picture;
use strata_core::site::object_key;
use strata_core::{Area, Id, Part, Result, World, nbt};

/// Hashes parts with their length, so that none can run into the next.
struct Receipt(Sha256);
impl Receipt {
    fn new(kind: &str, input: Option<[u8; 32]>) -> Self {
        let mut receipt = Self(Sha256::new());
        receipt.add(kind.as_bytes());
        receipt.add(&input.map_or(Vec::new(), Vec::from));
        receipt
    }
    fn add(&mut self, bytes: &[u8]) {
        self.0.update((bytes.len() as u64).to_le_bytes());
        self.0.update(bytes);
    }
    fn json(&mut self, value: &Value) {
        self.add(value.to_string().as_bytes());
    }
    fn area(&mut self, area: Area) {
        let corners = [area.lo.to_array(), area.hi.to_array()].concat();
        self.add(&corners.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
    }
    fn finish(self) -> String {
        self.0.finalize()[..16].iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// The token of a draft of `before`, which came from a file with the digest `input`.
pub fn of_draft(input: Option<[u8; 32]>, before: &World, draft: &Preview) -> Result<String> {
    let model = &draft.model;
    let mut receipt = Receipt::new("Strata review v2", input);
    receipt.json(&draft.plan.to_value());
    receipt.json(&draft.report);
    // Replaying a plan gives new identifiers to the same parts.
    let layout = |part: &Part| {
        let mut part = Part { uid: String::new(), ..part.clone() };
        part.copies.iter_mut().for_each(|copy| copy.uid = None);
        format!("{part:?}")
    };
    receipt.add(&(model.parts.len() as u64).to_le_bytes());
    model.parts.iter().for_each(|part| receipt.add(layout(part).as_bytes()));
    receipt.add(&(model.intent.regions.len() as u64).to_le_bytes());
    for region in model.intent.regions.iter() {
        receipt.add(region.name.as_bytes());
        receipt.area(region.area);
        receipt.add(&region.mask.as_ref().map_or(Vec::new(), |mask| mask.to_bytes()));
    }
    if model.entities != before.entities {
        // Copied objects get a new identity each time as well.
        receipt.add(&object_key(model.entities.iter())?);
    }
    let mut names: HashMap<Id, u32> = HashMap::new();
    for (key, _) in &draft.sections {
        receipt.area(Area::of_section(*key));
        let Some(chunk) = model.chunks.get(key) else { continue };
        let mut cells = Vec::with_capacity(chunk.count() * 6);
        for (i, id) in chunk.blocks() {
            // Numbers of states differ between runs, so number them by first use.
            let next = names.len() as u32;
            let number = *names.entry(id).or_insert_with(|| {
                receipt.add(id.name().as_bytes());
                next
            });
            cells.extend((i as u16).to_le_bytes());
            cells.extend(number.to_le_bytes());
        }
        receipt.add(&cells);
        for (i, tile) in &chunk.tiles {
            receipt.add(&i.to_le_bytes());
            receipt.add(&nbt::encode(tile)?);
        }
    }
    Ok(receipt.finish())
}
/// The token of an export. The bytes of a Litematica file carry the time, so it covers
/// what was found inside them instead.
pub fn of_export(
    input: Option<[u8; 32]>,
    export: &Value,
    draft: Option<&str>,
    picture: Option<&Picture>,
) -> String {
    let mut receipt = Receipt::new("Strata export v2", input);
    receipt.json(export);
    receipt.add(draft.unwrap_or_default().as_bytes());
    if let Some(picture) = picture {
        receipt.add(&picture.width.to_le_bytes());
        receipt.add(&picture.rgba);
    }
    receipt.finish()
}
