//! Files into projects. Sections are unpacked straight from the bytes of the file.

use super::MAX_CELLS;
use crate::block::{Props, state, try_block};
use crate::intent::{Bits, Region};
use crate::nbt::{self, Raw};
use crate::objects::shifted_entity;
use crate::parts::{Copy, Part, corner, read_part_fields, validate_parts};
use crate::world::Chunk;
use crate::{Area, Id, Intent, Pos, Result, Tag, World, fail, legal, local, offset};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// What empty cells and technical blocks mean.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Every state is a real block and air is nothing.
    Native,
    Litematic,
    Blueprint,
    LegacyBlueprint,
}
#[derive(Clone, Copy)]
struct Cell {
    id: Id,
    /// The file leaves this cell of the world alone.
    skip: bool,
}
type Names<'a> = FxHashMap<&'a [u8], Id>;
/// Sections to unpack before they are added, so a file with too many of them is
/// refused before it fills the memory.
const BATCH: usize = 8192;

fn entry(raw: Raw) -> Result<Id> {
    let (mut name, mut props, mut older) = (String::new(), None, String::new());
    for (key, value) in raw.fields() {
        match key {
            // Lists with mixed entries wrap plain ones in an unnamed field.
            b"" if value.kind == Tag::TEXT => return named(&value.str()?),
            b"Name" => name = value.str()?,
            b"id" => older = value.str()?,
            b"Properties" => props = Some(value),
            b"properties" if props.is_none() => props = Some(value),
            _ => {}
        }
    }
    if name.is_empty() {
        name = older;
    }
    if raw.kind == Tag::TEXT {
        name = raw.str()?;
    }
    let mut given = Props::new();
    for (key, value) in props.into_iter().flat_map(Raw::fields) {
        let value = value.tag()?;
        let value = value.as_i64().map_or_else(|| value.as_str().unwrap_or("").to_owned(), |n| n.to_string());
        given.insert(nbt::name(key)?, value);
    }
    if given.is_empty() || name.is_empty() { named(&name) } else { try_block(&state(&name, &given)) }
}
fn named(name: &str) -> Result<Id> {
    if name.is_empty() {
        fail!("Missing block name");
    }
    try_block(name)
}
fn palette<'a>(raw: Option<Raw<'a>>, mode: Mode, names: &mut Names<'a>) -> Result<Vec<Cell>> {
    let skip = if mode == Mode::Blueprint { "minecraft:void_air" } else { "minecraft:structure_void" };
    let mut cells = Vec::new();
    for item in raw.into_iter().flat_map(Raw::items) {
        let id = match names.get(item.data) {
            Some(id) => *id,
            None => {
                let id = entry(item)?;
                names.insert(item.data, id);
                id
            }
        };
        let foreign = mode != Mode::Native;
        let air = foreign && matches!(id.base(), "minecraft:cave_air" | "minecraft:void_air");
        cells.push(Cell { id: if air { Id::AIR } else { id }, skip: foreign && id.base() == skip });
        if cells.len() > 65536 {
            break;
        }
    }
    if cells.is_empty() || cells.len() > 65536 {
        fail!("Invalid block palette");
    }
    Ok(cells)
}
/// Cells packed into 64-bit words. Minecraft's own sections never let a cell cross
/// a word. Litematica uses one continuous stream.
pub(super) fn bits_per_cell(palette: usize, padded: bool) -> usize {
    let needed = palette.saturating_sub(1).checked_ilog2().map_or(0, |n| n as usize + 1);
    needed.max(if padded { 4 } else { 2 })
}

enum Contents {
    Nothing,
    Cells { chunk: Chunk, clear: Option<Region> },
}
/// One section of a project or blueprint.
fn section<'a>(raw: Raw<'a>, mode: Mode, names: &mut Names<'a>) -> Result<(Pos, Contents)> {
    let key = Pos::new(raw.int("X", 0), raw.int("Y", 0), raw.int("Z", 0));
    let far = Pos::splat(1_875_000);
    if key.cmpgt(far).any() || key.cmplt(-far).any() {
        fail!("Invalid section coordinate");
    }
    let states = raw.get("BlockStates");
    let ids = palette(states.and_then(|s| s.get("palette")), mode, names)?;
    let words = states.and_then(|s| s.get("data")).map_or(&[][..], Raw::longs);
    let area = Area::of_section(key);
    let unnamed = |mask| Some(Region { name: String::new(), area, mask });
    if let [only] = ids[..] {
        if only.skip {
            return Ok((key, Contents::Nothing));
        }
        let clear = if only.id.is_air() && mode != Mode::Native { unnamed(None) } else { None };
        return Ok((key, Contents::Cells { chunk: Chunk::from_cells(&[only.id; 4096]), clear }));
    }
    let bits = bits_per_cell(ids.len(), true);
    let per = 64 / bits;
    if words.len() < 4096usize.div_ceil(per) {
        fail!("Missing packed blocks");
    }
    let mut cells = [Id::AIR; 4096];
    let mut clear = Bits::new(4096);
    let first_is_nothing = ids[0].id.is_air() && (ids[0].skip || mode == Mode::Native);
    for (row, word) in cells.chunks_mut(per).zip(words).enumerate().map(|(i, (row, w))| ((i, row), w)) {
        let mut word = u64::from_be_bytes(*word);
        if word == 0 && first_is_nothing {
            continue;
        }
        let (row, out) = row;
        for (i, cell) in out.iter_mut().enumerate() {
            let Some(found) = ids.get((word & ((1 << bits) - 1)) as usize) else {
                fail!("Missing palette entry");
            };
            word >>= bits;
            if found.skip {
            } else if !found.id.is_air() {
                *cell = found.id;
            } else if mode != Mode::Native {
                clear.set(row * per + i, true);
            }
        }
    }
    // Tight margins matter when this blueprint becomes a clipboard.
    let mut tight = Area::EMPTY;
    (0..4096).filter(|i| clear.get(*i)).for_each(|i| tight.add(key * 16 + local(i)));
    let clear = tight.valid().then(|| {
        let whole = Intent::from(Vec::from_iter(unnamed(Some(Arc::new(clear)))));
        whole.clipped(tight, Pos::ZERO).regions[0].clone()
    });
    Ok((key, Contents::Cells { chunk: Chunk::from_cells(&cells), clear }))
}
fn sections(w: &mut World, list: Raw, mode: Mode) -> Result {
    let items: Vec<Raw> = list.items().collect();
    let mut regions = Vec::new();
    for batch in items.chunks(BATCH) {
        let read: Vec<_> =
            batch.par_iter().map_init(Names::default, |names, raw| section(*raw, mode, names)).collect();
        for section in read {
            if let (key, Contents::Cells { chunk, clear }) = section? {
                w.add_section(key, chunk)?;
                regions.extend(clear);
            }
        }
    }
    w.intent.append(&Intent::from(regions))
}
fn tiles(w: &mut World, list: Option<Raw>, origin: Pos) -> Result {
    for raw in list.into_iter().flat_map(Raw::items) {
        let at = Pos::new(raw.int("x", 0), raw.int("y", 0), raw.int("z", 0));
        let p = origin.saturating_add(at);
        let id = w.get(p);
        if !id.is_air() {
            w.put_with(p, id, Some(Arc::new(raw.tag()?)))?;
        }
    }
    Ok(())
}
/// Java 26.3 writes the block of a display in a new way. A project keeps the names from before.
fn name_block_states(e: &mut Tag) {
    match e.get_mut("block_state") {
        Some(state @ Tag::Text(_)) => *state = Tag::map([("Name", state.clone())]),
        Some(Tag::Map(state)) if state.contains_key("id") => {
            for (new, old) in [("id", "Name"), ("properties", "Properties")] {
                if let Some(value) = state.remove(new) {
                    state.insert(old.to_owned(), value);
                }
            }
        }
        _ => {}
    }
    e.get_mut("Passengers").and_then(Tag::items_mut).into_iter().flatten().for_each(name_block_states);
}
fn entities(w: &mut World, list: Option<Raw>, anchor: Pos) -> Result {
    for raw in list.into_iter().flat_map(Raw::items) {
        let mut entity = shifted_entity(&raw.tag()?, anchor)?;
        name_block_states(&mut entity);
        w.entities_mut().push(entity);
    }
    Ok(())
}
fn text(raw: Option<Raw>, key: &str) -> Result<String> {
    raw.and_then(|r| r.get(key)).map_or(Ok(String::new()), Raw::str)
}

pub(super) fn project(root: Raw) -> Result<World> {
    if !(1..=3).contains(&root.int("StrataVersion", 0)) {
        fail!("Unsupported Strata project version. Open it with a compatible version of Strata.");
    }
    let header = root.get("Project");
    let mut w = body(root, header, Mode::Native)?;
    let mut parts = Vec::new();
    let saved = header.and_then(|h| h.get("Parts"));
    if saved.is_some_and(|p| p.items().count() > 1024) {
        fail!("Too many named parts");
    }
    for raw in saved.into_iter().flat_map(Raw::items) {
        let entry = raw.tag()?;
        let mut part =
            Part::new(entry.text("Name"), Area::new(corner(entry.get("Min"))?, corner(entry.get("Max"))?));
        let copies = entry.list_of("Copies");
        if copies.len() > 1024 {
            fail!("Too many linked copies");
        }
        for copy in copies {
            part.copies.push(Copy { at: corner(Some(copy))?, ..Copy::default() });
        }
        read_part_fields(&entry, &mut part)?;
        parts.push(part);
    }
    validate_parts(&parts)?;
    w.parts = Arc::new(parts);
    if let Some(extensions) = header.and_then(|h| h.get("Extensions")) {
        for (name, data) in extensions.fields() {
            w.extensions_mut().insert(crate::nbt::name(name)?, data.tag()?);
        }
    }
    let placement = header.and_then(|h| h.get("Placement"));
    if placement.is_some_and(|p| p.kind != Tag::LIST) {
        fail!("Invalid placement region list");
    }
    let mut regions = Vec::new();
    for raw in placement.into_iter().flat_map(Raw::items) {
        let entry = raw.tag()?;
        let area = Area::new(corner(entry.get("Min"))?, corner(entry.get("Max"))?);
        if !area.legal() || area.volume() > MAX_CELLS {
            fail!("Invalid placement region bounds");
        }
        let cells = area.volume() as usize;
        let mask = match entry.get("Mask") {
            None => None,
            Some(Tag::Bytes(bytes)) if bytes.len() == cells.div_ceil(8) => {
                Some(Arc::new(Bits::from_bytes(cells, bytes)))
            }
            Some(_) => fail!("Invalid placement mask"),
        };
        regions.push(Region { name: entry.text("Name").to_owned(), area, mask });
    }
    w.intent = regions.into();
    Ok(w)
}
pub(super) fn blueprint(header: Raw, root: Raw) -> Result<World> {
    let legacy = header.int("Version", 1) < 2;
    body(root, Some(header), if legacy { Mode::LegacyBlueprint } else { Mode::Blueprint })
}
fn body(root: Raw, header: Option<Raw>, mode: Mode) -> Result<World> {
    let mut w = World {
        title: text(header, "Name")?,
        author: text(header, "Author")?,
        description: text(header, "Description")?,
        ..World::default()
    };
    w.data_version = root.int("DataVersion", w.data_version);
    let Some(list) = root.get("BlockRegion").filter(|l| l.kind == Tag::LIST) else {
        fail!("Missing section list");
    };
    sections(&mut w, list, mode)?;
    tiles(&mut w, root.get("BlockEntities"), Pos::ZERO)?;
    entities(&mut w, root.get("Entities"), Pos::ZERO)?;
    Ok(w)
}

fn vector(raw: Option<Raw>) -> Pos {
    raw.map_or(Pos::ZERO, |r| Pos::new(r.int("x", 0), r.int("y", 0), r.int("z", 0)))
}
pub(super) fn litematic(root: Raw) -> Result<World> {
    let meta = root.get("Metadata");
    let mut w = World {
        title: text(meta, "Name")?,
        author: text(meta, "Author")?,
        description: text(meta, "Description")?,
        ..World::default()
    };
    w.data_version = root.int("MinecraftDataVersion", w.data_version);
    let mut regions = std::collections::BTreeMap::new();
    for (name, region) in root.get("Regions").into_iter().flat_map(Raw::fields) {
        regions.insert(crate::nbt::name(name)?, region);
    }
    if regions.is_empty() {
        fail!("No Litematica regions");
    }
    let mut total = 0.0;
    let mut names = Names::default();
    for (name, r) in regions {
        // A negative size reaches back from the anchor.
        let (anchor, size) = (vector(r.get("Position")), vector(r.get("Size")));
        if !legal(anchor) || !legal(size) || size.cmpeq(Pos::ZERO).any() {
            fail!("Invalid region dimensions");
        }
        let area = Area::sized(anchor + (size + 1).min(Pos::ZERO), size.abs());
        if !area.legal() {
            fail!("Region extends outside project limits");
        }
        total += area.volume();
        if total > MAX_CELLS {
            fail!("Combined region volume exceeds 600 million");
        }
        let ids = palette(r.get("BlockStatePalette"), Mode::Litematic, &mut names)?;
        region(&mut w, name, area, &ids, r.get("BlockStates").map_or(&[], Raw::longs))?;
        tiles(&mut w, r.get("TileEntities"), area.lo)?;
        entities(&mut w, r.get("Entities"), anchor)?;
        let pending = |key| r.get(key).is_some_and(|l| l.items().next().is_some());
        if pending("PendingBlockTicks") || pending("PendingFluidTicks") {
            let warnings = w.extensions_mut().entry("ImportWarnings".into()).or_default();
            warnings.set("ScheduledUpdates", 1);
        }
    }
    Ok(w)
}
fn region(w: &mut World, name: String, area: Area, ids: &[Cell], words: &[[u8; 8]]) -> Result {
    let cells = area.volume() as usize;
    let bits = bits_per_cell(ids.len(), false);
    let single = ids.len() == 1;
    if !single && words.len() < (cells * bits).div_ceil(64) {
        fail!("Missing packed blocks");
    }
    if single && (ids[0].skip || ids[0].id.is_air()) {
        if !ids[0].skip {
            w.intent.append(&Intent::from(vec![Region { name, area, mask: None }]))?;
        }
        return Ok(());
    }
    let word = |i: usize| words.get(i).map_or(0, |w| u64::from_be_bytes(*w));
    let index = |cell: usize| {
        if single {
            return 0;
        }
        let (start, shift) = (cell * bits / 64, cell * bits % 64);
        let mut v = word(start) >> shift;
        if shift + bits > 64 {
            v |= word(start + 1) << (64 - shift);
        }
        (v & ((1 << bits) - 1)) as usize
    };
    // Every index must name a palette entry, including those in cells of air.
    if !single && ids.len() != 1 << bits && (0..cells).into_par_iter().any(|i| index(i) >= ids.len()) {
        fail!("Missing palette entry");
    }
    let unpack = |key: &Pos| {
        let mut out = [Id::AIR; 4096];
        for p in area.intersection(Area::of_section(*key)).cells() {
            let cell = ids[index(area.index(p))];
            if !cell.skip {
                out[offset(p)] = cell.id;
            }
        }
        (*key, Chunk::from_cells(&out))
    };
    let keys: Vec<Pos> = area.sections().cells().collect();
    for batch in keys.chunks(BATCH) {
        let chunks: Vec<_> = batch.par_iter().map(unpack).filter(|(_, c)| c.count() > 0).collect();
        chunks.into_iter().try_for_each(|(key, chunk)| w.add_section(key, chunk))?;
    }
    let mut mask = None;
    if ids.iter().any(|c| c.skip) {
        let covered = |i: usize| i < cells && !ids[index(i)].skip;
        let word = |i: usize| (0..64).fold(0u64, |w, bit| w | u64::from(covered(i * 64 + bit)) << bit);
        let bits = Bits::from_words(cells, (0..cells.div_ceil(64)).into_par_iter().map(word).collect());
        match bits.count() {
            0 => return Ok(()),
            n if n == cells => {}
            _ => mask = Some(Arc::new(bits)),
        }
    }
    w.intent.append(&Intent::from(vec![Region { name, area, mask }]))
}
