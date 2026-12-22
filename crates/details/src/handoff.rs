//! Whether a delivered file still holds the contents of blocks and the objects.
//!
//! Litematica and Axiom files keep both, but store them in their own way: positions can
//! be relative, the order of objects can change, and an old lower-case `pos` becomes `Pos`.

use std::collections::BTreeMap;
use std::sync::Arc;
use strata_core::nbt::Compound;
use strata_core::objects::{entity_inside, shifted_entity};
use strata_core::{Area, Pos, Result, Tag, World, local};

/// The contents of a block without its position, which every format stores differently.
pub fn block_payload(tile: &Tag) -> Tag {
    let mut out = tile.clone();
    for key in ["x", "y", "z"] {
        out.remove(key);
    }
    out
}
/// An object without its identity, which a paste replaces.
pub fn object_payload(object: &Tag) -> Tag {
    let mut out = object.clone();
    for key in ["UUID", "UUIDMost", "UUIDLeast", "uuid"] {
        out.remove(key);
    }
    if !out.has("Pos")
        && let Some(position) = out.remove("pos")
    {
        out.set("Pos", position);
    }
    out
}
/// Equal apart from what storing a position relative to a region can round away.
fn same(a: &Tag, b: &Tag) -> bool {
    match (a, b) {
        (Tag::Double(a), Tag::Double(b)) => a.to_bits() == b.to_bits() || (a - b).abs() < 1e-6,
        (Tag::List(a), Tag::List(b)) => {
            a.items.len() == b.items.len() && a.items.iter().zip(&b.items).all(|(a, b)| same(a, b))
        }
        (Tag::Map(a), Tag::Map(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|((k, a), (l, b))| k == l && same(a, b))
        }
        _ => a == b,
    }
}

/// Where a file differs from the design it was made from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Differences {
    /// Cells of the design whose contents are missing, different or new in the file.
    pub blocks: Vec<Pos>,
    /// Objects of the design that the file lacks or changed, by place in `World::entities`.
    pub missing: Vec<usize>,
    /// Objects of the file that the design does not have, by place in its list.
    pub extra: Vec<usize>,
}
impl Differences {
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.missing.is_empty() && self.extra.is_empty()
    }
}
fn tiles(w: &World, area: Area, by: Pos) -> BTreeMap<(i32, i32, i32), &Arc<Tag>> {
    let mut out = BTreeMap::new();
    for (key, chunk) in &w.chunks {
        for (i, tile) in &chunk.tiles {
            let p = Area::of_section(*key).lo + local(usize::from(*i));
            if area.has(p) {
                let p = p + by;
                out.insert((p.y, p.z, p.x), tile);
            }
        }
    }
    out
}
/// Compare an area of the design with a file that holds it. `by` is what to add to a cell
/// of the file to get the cell of the design.
pub fn compare(w: &World, area: Area, file: &World, by: Pos) -> Result<Differences> {
    let mut out = Differences::default();
    let (ours, theirs) = (tiles(w, area, Pos::ZERO), tiles(file, file.bounds(), by));
    let mut cells: Vec<_> = ours.keys().chain(theirs.keys()).copied().collect();
    cells.sort_unstable();
    cells.dedup();
    for cell in cells {
        let equal = matches!((ours.get(&cell), theirs.get(&cell)),
            (Some(a), Some(b)) if same(&block_payload(a), &block_payload(b)));
        if !equal {
            out.blocks.push(Pos::new(cell.2, cell.0, cell.1));
        }
    }
    // Only objects of one kind can match, so that a file with many of them stays quick.
    let mut left: BTreeMap<String, Vec<(usize, Tag)>> = BTreeMap::new();
    let group = |object: &Tag| format!("{} {}", object.text("id"), object.fields().map_or(0, Compound::len));
    for (i, object) in file.entities.iter().enumerate() {
        let object = object_payload(&shifted_entity(object, by)?);
        left.entry(group(&object)).or_default().push((i, object));
    }
    for (i, object) in w.entities.iter().enumerate().filter(|(_, e)| entity_inside(e, area)) {
        let wanted = object_payload(object);
        let found = left
            .get_mut(&group(&wanted))
            .and_then(|list| list.iter().position(|(_, e)| same(e, &wanted)).map(|at| list.remove(at)));
        if found.is_none() {
            out.missing.push(i);
        }
    }
    out.extra = left.into_values().flatten().map(|(i, _)| i).collect();
    out.extra.sort_unstable();
    Ok(out)
}
