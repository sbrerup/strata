//! The operations of a plan that change the model. A refused step may leave the model half
//! changed, because the whole preview is dropped then.

mod copy;
mod detail;
mod draw;
mod materials;

pub use copy::{copy, radial, transform};
pub use detail::{Reviewed, detail};
pub use draw::draw;
pub use materials::{cost, mix, optimize, replace};

use crate::read::{has, part_index};
use serde_json::Value;
use strata_core::parts::source_part;
use strata_core::survey::{Survey, site_block};
use strata_core::{Area, Pos, Result, World, coords, fail, reading_order, section};

const MAX_CELLS: usize = 2_000_000;
/// One long diagonal can fill thousands of almost empty sections, although it has few blocks.
const MAX_SECTIONS: usize = 8192;

/// A field that the schema has checked, without spaces around it.
fn text<'a>(step: &'a Value, key: &str) -> &'a str {
    step[key].as_str().unwrap_or("").trim()
}
/// The part whose linked copies an edit concerns. Named selections can share the box of a
/// linked part, so an explicit part comes first, then one with copies.
pub fn edit_source(w: &World, area: Area, step: &Value) -> Result<Option<usize>> {
    if has(step, "part") {
        return part_index(w, text(step, "part")).map(Some);
    }
    let linked = w.parts.iter().position(|p| p.source == area && !p.copies.is_empty());
    Ok(linked.or_else(|| source_part(w, area)))
}
fn check_size(area: Area, times: usize) -> Result {
    if !area.valid() || !area.legal() || area.volume() * times as f64 > MAX_CELLS as f64 {
        fail!("Use at most two million cells per drawing or copy step within ±30 million.");
    }
    Ok(())
}
fn edited_sections(w: &World) -> usize {
    w.active.as_ref().map_or(0, |e| e.changes.len())
}
fn is_edited(w: &World, key: Pos) -> bool {
    w.active.as_ref().is_some_and(|e| e.changes.contains_key(&key))
}
fn check_sections(w: &World, p: Pos) -> Result {
    if edited_sections(w) >= MAX_SECTIONS && !is_edited(w, section(p)) {
        fail!("Drawing is too spread out. Work within 8,192 edited sections per proposal.");
    }
    Ok(())
}
fn check_empty(w: &World, site: Option<&Survey>, p: Pos) -> Result {
    if !site_block(w, site, p).is_air() {
        fail!("Occupied cell at {}. Choose empty space or adjust the design.", coords(p, ", "));
    }
    Ok(())
}
fn in_order(mut cells: Vec<Pos>) -> Vec<Pos> {
    cells.sort_unstable_by_key(|p| reading_order(*p));
    cells
}
