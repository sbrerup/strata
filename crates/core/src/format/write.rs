//! Projects into files. Sections are written straight into the packed form.

use super::read::bits_per_cell;
use super::regions::export_regions;
use super::{MAX_CELLS, Picture};
use crate::intent::{Bits, Region, clear_count, coverage_sections};
use crate::nbt::{MAX_BYTES, MAX_TAGS, TOO_MUCH, Writer};
use crate::objects::{entity_cell, entity_inside, shifted_entity};
use crate::parts::{corner_tag, validate_parts, write_part_fields};
use crate::world::Chunk;
use crate::{Area, Id, Map, Pos, Result, Tag, World, block, fail, legal, local};
use flate2::Compression;
use flate2::write::GzEncoder;
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;

fn placed(tile: &Tag, p: Pos) -> Tag {
    let mut tile = tile.clone();
    tile.set("x", p.x).set("y", p.y).set("z", p.z);
    tile
}
fn entry(id: Id) -> Tag {
    let mut tag = Tag::map([("Name", id.base().into())]);
    if !id.given().is_empty() {
        let props = id.given().iter().map(|(k, v)| (k.clone(), v.as_str().into())).collect();
        tag.set("Properties", Tag::Map(props));
    }
    tag
}
/// Since data version 5006 Java stores the block of a display as "id" and "properties"
/// and shows nothing for the names from before, which a project always has.
fn name_block_states(e: &mut Tag, data_version: i32) {
    if data_version >= 5006
        && let Some(Tag::Map(state)) = e.get_mut("block_state")
        && let Some(name) = state.remove("Name")
    {
        state.insert("id".to_owned(), name);
        if let Some(properties) = state.remove("Properties") {
            state.insert("properties".to_owned(), properties);
        }
    }
    for rider in e.get_mut("Passengers").and_then(Tag::items_mut).into_iter().flatten() {
        name_block_states(rider, data_version);
    }
}
/// Objects in the area with an exact position, which other programs need.
fn entities_in(w: &World, area: Area) -> Result<Vec<Tag>> {
    let mut found = Vec::new();
    for e in w.entities.iter() {
        if entity_cell(e).is_none() {
            fail!("An entity has no usable position. Save as .strata to keep the original object data.");
        }
        if !entity_inside(e, area) {
            continue;
        }
        let mut e = e.clone();
        if !e.has("Pos")
            && let Some(position) = e.remove("pos")
        {
            e.set("Pos", position);
        }
        if !matches!(e.get("Pos"), Some(Tag::List(l)) if l.element == Tag::DOUBLE && l.items.len() == 3) {
            fail!("An entity lacks a precise position. Save as .strata to retain its data.");
        }
        name_block_states(&mut e, w.data_version);
        found.push(e);
    }
    Ok(found)
}

/// Compresses while the file is written, and applies the reader's limits to all of it.
struct Stream {
    out: GzEncoder<Vec<u8>>,
    bytes: usize,
    tags: usize,
}
impl Stream {
    fn new() -> Self {
        Self { out: GzEncoder::new(Vec::new(), Compression::new(5)), bytes: 0, tags: 0 }
    }
    fn add(&mut self, piece: &Writer) -> Result {
        self.bytes += piece.buf.len();
        self.tags += piece.tags;
        if self.tags > MAX_TAGS || self.bytes > MAX_BYTES {
            fail!("{TOO_MUCH}");
        }
        Ok(self.out.write_all(&piece.buf)?)
    }
    fn write(&mut self, write: impl FnOnce(&mut Writer) -> Result) -> Result {
        let mut piece = Writer::default();
        write(&mut piece)?;
        self.add(&piece)
    }
}

/// The sections of a project or blueprint.
struct Sections<'a> {
    w: &'a World,
    area: Area,
    native: bool,
    /// Cleared cells, which only other programs need as blocks of air.
    coverage: Map<Bits>,
    /// Palette entry 0. Its cells stay as they are in the world.
    skip: Id,
}
struct Scratch {
    /// Palette index of each state plus one, zero when it is not in the palette.
    index: Vec<u32>,
    entries: FxHashMap<Id, Writer>,
}
impl Default for Scratch {
    fn default() -> Self {
        Self { index: vec![0; 65536], entries: FxHashMap::default() }
    }
}
struct Piece {
    bytes: Writer,
    /// Holds cave air or void air, which version 1 projects would lose.
    technical_air: bool,
}
impl Sections<'_> {
    /// Sections with something to say, from the bottom up.
    fn keys(&self) -> Vec<Pos> {
        let has_blocks = |key: Pos, chunk: &Chunk| {
            let section = Area::of_section(key);
            self.area.contains(section)
                || (self.area.intersects(section)
                    && chunk.blocks().any(|(i, _)| self.area.has(section.lo + local(i))))
        };
        let blocks = self.w.chunks.iter().filter(|(key, chunk)| has_blocks(**key, chunk));
        let clear = self.coverage.iter().filter(|(_, bits)| bits.count() > 0);
        let mut keys: Vec<Pos> = blocks.map(|(key, _)| *key).chain(clear.map(|(key, _)| *key)).collect();
        keys.sort_unstable_by_key(|k| (k.y, k.z, k.x));
        keys.dedup();
        keys
    }
    fn encode(&self, key: Pos, scratch: &mut Scratch) -> Result<Piece> {
        if !self.native && !(-2048..=2047).contains(&key.y) {
            fail!(
                "This height exceeds Axiom’s section range. Move the build closer to Y=0 or use .litematic."
            );
        }
        let origin = key * 16;
        let whole = self.area.contains(Area::of_section(key));
        let mut cells = [self.skip; 4096];
        if let Some(clear) = self.coverage.get(&key) {
            (0..4096).filter(|i| clear.get(*i)).for_each(|i| cells[i] = Id::AIR);
        }
        for (i, id) in self.w.chunks.get(&key).into_iter().flat_map(|c| c.blocks()) {
            if whole || self.area.has(origin + local(i)) {
                if id == self.skip {
                    fail!(
                        "Axiom uses void_air to skip cells. Remove that technical state or save as .strata."
                    );
                }
                cells[i] = id;
            }
        }
        // States are numbered by first use, so equal sections give equal bytes.
        let mut palette = vec![self.skip];
        scratch.index[self.skip.0 as usize] = 1;
        let mut indices = [0u64; 4096];
        for (index, id) in indices.iter_mut().zip(cells) {
            let known = &mut scratch.index[id.0 as usize];
            if *known == 0 {
                palette.push(id);
                *known = palette.len() as u32;
            }
            *index = u64::from(*known - 1);
        }
        palette.iter().for_each(|id| scratch.index[id.0 as usize] = 0);

        let bits = bits_per_cell(palette.len(), true);
        let per = 64 / bits;
        let mut out = Writer { buf: Vec::with_capacity(4096 * bits / 8 + 256), tags: 1 };
        out.key(Tag::MAP, "BlockStates")?;
        out.key(Tag::LONGS, "data")?;
        out.tags += 2;
        out.len(4096usize.div_ceil(per))?;
        for cells in indices.chunks(per) {
            let word = cells.iter().rev().fold(0, |word, i| word << bits | i);
            out.buf.extend(word.to_be_bytes());
        }
        out.list("palette", Tag::MAP, palette.len())?;
        for id in &palette {
            if !scratch.entries.contains_key(id) {
                scratch.entries.insert(*id, self.entry(*id)?);
            }
            let entry = &scratch.entries[id];
            out.put(&entry.buf)?;
            out.tags += entry.tags;
        }
        out.put(&[Tag::END])?;
        out.int("X", key.x)?;
        out.int("Y", key.y)?;
        out.int("Z", key.z)?;
        out.put(&[Tag::END])?;
        let technical_air =
            palette.iter().any(|id| matches!(id.base(), "minecraft:void_air" | "minecraft:cave_air"));
        Ok(Piece { bytes: out, technical_air })
    }
    fn entry(&self, id: Id) -> Result<Writer> {
        let mut tag = entry(id);
        if !self.native {
            // Older programs read the first pair of keys and newer ones the second.
            tag.set("id", id.base());
            if let Some(props) = tag.get("Properties").cloned() {
                tag.set("properties", props);
            }
        }
        let mut writer = Writer::default();
        writer.write(&tag, 5)?;
        Ok(writer)
    }
    /// Start a file with "BlockEntities" and "BlockRegion", as fields are written
    /// in alphabetical order. Tells whether there is technical air.
    fn write(&self, stream: &mut Stream) -> Result<bool> {
        let keys = self.keys();
        let mut tiles = Vec::new();
        for key in &keys {
            for (i, tile) in self.w.chunks.get(key).into_iter().flat_map(|c| &c.tiles) {
                let p = *key * 16 + local(*i as usize);
                if self.area.has(p) {
                    tiles.push(placed(tile, p));
                }
            }
        }
        stream.write(|out| {
            out.tags += 1;
            out.buf.extend([Tag::MAP, 0, 0]);
            out.key(Tag::LIST, "BlockEntities")?;
            out.write(&Tag::list(tiles), 1)?;
            out.list("BlockRegion", Tag::MAP, keys.len())
        })?;
        let mut technical_air = false;
        for batch in keys.chunks(4096) {
            let pieces: Vec<_> = batch
                .par_iter()
                .map_init(Scratch::default, |scratch, key| self.encode(*key, scratch))
                .collect();
            for piece in pieces {
                let piece = piece?;
                technical_air |= piece.technical_air;
                stream.add(&piece.bytes)?;
            }
        }
        Ok(technical_air)
    }
}

fn check_region(r: &Region) -> Result {
    if !r.area.valid() || !r.area.legal() || r.area.volume() > MAX_CELLS {
        fail!("Invalid placement region bounds");
    }
    if r.mask.as_ref().is_some_and(|m| m.len() as f64 != r.area.volume()) {
        fail!("Invalid placement mask");
    }
    Ok(())
}
pub(super) fn project(w: &World) -> Result<Vec<u8>> {
    validate_parts(&w.parts)?;
    w.intent.regions.iter().try_for_each(check_region)?;
    let everything = Area { lo: Pos::splat(-crate::LIMIT), hi: Pos::splat(crate::LIMIT + 15) };
    let sections = Sections { w, area: everything, native: true, coverage: Map::default(), skip: Id::AIR };
    let mut stream = Stream::new();
    let technical_air = sections.write(&mut stream)?;
    stream.write(|out| {
        out.int("DataVersion", w.data_version)?;
        out.list("Entities", w.entities.first().map_or(Tag::MAP, Tag::kind), w.entities.len())?;
        w.entities.iter().try_for_each(|e| {
            if w.entities.first().map(Tag::kind) != Some(e.kind()) {
                fail!("Mixed NBT list");
            }
            out.write(e, 2)
        })?;
        out.key(Tag::MAP, "Project")?;
        out.tags += 1;
        let text = |out: &mut Writer, name: &str, value: &str| {
            out.key(Tag::TEXT, name)?;
            out.tags += 1;
            out.string(value)
        };
        text(out, "Author", &w.author)?;
        text(out, "Description", &w.description)?;
        if !w.extensions.is_empty() {
            out.key(Tag::MAP, "Extensions")?;
            out.tags += 1;
            for (name, data) in w.extensions.iter() {
                out.key(data.kind(), name)?;
                out.write(data, 3)?;
            }
            out.put(&[Tag::END])?;
        }
        text(out, "Name", &w.title)?;
        out.list("Parts", Tag::MAP, w.parts.len())?;
        for part in w.parts.iter() {
            let copies = part.copies.iter().map(|c| corner_tag(c.at)).collect();
            let mut entry = Tag::map([
                ("Name", part.name.as_str().into()),
                ("Min", corner_tag(part.source.lo)),
                ("Max", corner_tag(part.source.hi)),
                ("Copies", Tag::list(copies)),
            ]);
            write_part_fields(&mut entry, part);
            out.write(&entry, 3)?;
        }
        if !w.intent.is_empty() {
            out.list("Placement", Tag::MAP, w.intent.regions.len())?;
            for r in w.intent.regions.iter() {
                let mut entry = Tag::map([
                    ("Name", r.name.as_str().into()),
                    ("Min", corner_tag(r.area.lo)),
                    ("Max", corner_tag(r.area.hi)),
                ]);
                if let Some(mask) = &r.mask {
                    entry.set("Mask", mask.to_bytes());
                }
                out.write(&entry, 3)?;
            }
        }
        out.put(&[Tag::END])?;
        // Version 1.0 of the editor opens version 1 only. It must refuse projects
        // whose metadata or technical air it would silently lose.
        let plain = w.parts.is_empty() && w.intent.is_empty() && w.extensions.is_empty();
        out.int(
            "StrataVersion",
            if !plain {
                3
            } else if technical_air {
                2
            } else {
                1
            },
        )?;
        out.put(&[Tag::END])
    })?;
    Ok(stream.out.finish()?)
}

pub(super) fn blueprint_header(w: &World, area: Area) -> Result<Tag> {
    let mut count = 0;
    w.visit(area, |_, _| count += 1);
    let clear = clear_count(w, area)? > 0;
    if count == 0 && !clear && entities_in(w, area)?.is_empty() {
        fail!("No blocks, clear cells or objects in this export.");
    }
    let mut header = meta(w);
    header
        .set("Version", 2i64)
        .set("Tags", crate::nbt::List { element: Tag::TEXT, items: Vec::new() })
        .set("ThumbnailYaw", 135f32)
        .set("ThumbnailPitch", 30f32)
        .set("LockedThumbnail", false)
        .set("BlockCount", count)
        .set("ContainsAir", clear);
    Ok(header)
}
pub(super) fn blueprint_body(w: &World, area: Area) -> Result<Vec<u8>> {
    let sections = Sections {
        w,
        area,
        native: false,
        coverage: coverage_sections(&w.intent, area)?,
        skip: block("void_air"),
    };
    let mut stream = Stream::new();
    sections.write(&mut stream)?;
    let entities = entities_in(w, area)?;
    stream.write(|out| {
        out.int("DataVersion", w.data_version)?;
        out.key(Tag::LIST, "Entities")?;
        out.write(&Tag::list(entities), 1)?;
        out.put(&[Tag::END])
    })?;
    Ok(stream.out.finish()?)
}
fn meta(w: &World) -> Tag {
    Tag::map([
        ("Name", w.title.as_str().into()),
        ("Author", w.author.as_str().into()),
        ("Description", w.description.as_str().into()),
    ])
}

/// One Litematica region and its number of blocks.
fn region_tag(w: &World, r: &Region, entities: Vec<Tag>) -> Result<(Tag, i64)> {
    let b = r.area;
    let skip = block("structure_void");
    let mut palette = vec![Id::AIR];
    let mut index = FxHashMap::from_iter([(Id::AIR, 0)]);
    let mut number = |id: Id| {
        *index.entry(id).or_insert_with(|| {
            palette.push(id);
            palette.len() as u64 - 1
        })
    };
    let (mut blocks, mut tiles) = (0, Vec::new());
    let mut technical = false;
    w.visit(b, |p, id| {
        blocks += 1;
        technical |= id == skip;
        number(id);
        if let Some(tile) = w.tile(p) {
            tiles.push(placed(tile, p - b.lo));
        }
    });
    if technical {
        fail!("Litematica skips structure void. Remove that block or export an Axiom .bp instead.");
    }
    if r.mask.is_some() {
        number(skip);
    }
    let bits = bits_per_cell(palette.len(), false);
    let mut words = vec![0u64; (b.volume() as usize * bits).div_ceil(64)];
    let mut set = |p: Pos, value: u64| {
        let at = b.index(p) * bits;
        let (word, shift) = (at / 64, at % 64);
        words[word] |= value << shift;
        if shift + bits > 64 {
            words[word + 1] |= value >> (64 - shift);
        }
    };
    w.visit(b, |p, id| set(p, index[&id]));
    if r.mask.is_some() {
        // Structure void leaves a cell of the world as it is.
        b.cells().filter(|p| !r.covers(*p) && w.get(*p).is_air()).for_each(|p| set(p, index[&skip]));
    }
    if palette.len() > 65536 {
        fail!("Too many block states in one region");
    }
    let tag = Tag::map([
        ("Position", corner_tag(b.lo)),
        ("Size", corner_tag(b.size())),
        ("BlockStatePalette", Tag::list(palette.into_iter().map(entry).collect())),
        ("BlockStates", Tag::Longs(words.into_iter().map(|w| w as i64).collect())),
        ("TileEntities", Tag::list(tiles)),
        ("Entities", Tag::list(entities)),
        ("PendingBlockTicks", Tag::list(Vec::new())),
        ("PendingFluidTicks", Tag::list(Vec::new())),
    ]);
    Ok((tag, blocks))
}
pub(super) fn litematic(w: &World, area: Area, picture: Option<&Picture>) -> Result<Tag> {
    let mut plan = export_regions(w, area)?;
    let mut contents = entities_in(w, area)?;
    if plan.is_empty() {
        let Some(anchor) = contents.first().and_then(entity_cell) else {
            fail!("No blocks, clear cells or objects in this export.");
        };
        // Litematica needs a region even for a single stand. One cell of
        // structure void changes nothing around it.
        let mask = Some(Arc::new(Bits::new(1)));
        plan.push(Region { name: w.title.clone(), area: Area::at(anchor), mask });
    }
    let mut enclosing = Area::EMPTY;
    let mut volume = 0.0;
    let mut jobs = Vec::with_capacity(plan.len());
    for (n, r) in plan.iter().enumerate() {
        volume += r.area.volume();
        if !legal(r.area.size()) || volume > MAX_CELLS {
            fail!("Litematica region limits exceeded. Export a smaller selection.");
        }
        enclosing.include(r.area);
        // An object outside every box, such as a stand above a floor, still needs a
        // region to belong to. The last one takes them.
        let last = n + 1 == plan.len();
        let (inside, rest) = contents.into_iter().partition(|e| last || entity_inside(e, r.area));
        contents = rest;
        let inside: Vec<Tag> = inside;
        jobs.push((r, inside.iter().map(|e| shifted_entity(e, -r.area.lo)).collect::<Result<_>>()?));
    }
    let written: Vec<_> = jobs.into_par_iter().map(|(r, entities)| region_tag(w, r, entities)).collect();
    let mut regions = BTreeMap::new();
    let mut used: FxHashMap<&str, i32> = FxHashMap::default();
    let mut total = 0;
    for (r, tag) in plan.iter().zip(written) {
        let (tag, blocks) = tag?;
        total += blocks;
        let name = if r.name.is_empty() { &w.title } else { &r.name };
        let mut unique = name.clone();
        while regions.contains_key(&unique) {
            let n = used.entry(name).or_insert(1);
            *n += 1;
            unique = format!("{name} {n}");
        }
        regions.insert(unique, tag);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |t| t.as_millis() as i64);
    let mut meta = meta(w);
    meta.set("TimeCreated", now)
        .set("TimeModified", now)
        .set("EnclosingSize", corner_tag(enclosing.size()))
        .set("RegionCount", regions.len() as i32)
        .set("TotalBlocks", total as i32)
        .set("TotalVolume", volume as i32);
    if let Some(picture) = picture {
        let argb = |[r, g, b, a]: &[u8; 4]| i32::from_be_bytes([*a, *r, *g, *b]);
        let pixels = picture.thumbnail(140).rgba.as_chunks().0.iter().map(argb).collect();
        meta.set("PreviewImageData", Tag::Ints(pixels));
    }
    Ok(Tag::map([
        ("Version", 7.into()),
        ("SubVersion", 1.into()),
        ("MinecraftDataVersion", w.data_version.into()),
        ("Metadata", meta),
        ("Regions", Tag::Map(regions.into_iter().collect())),
    ]))
}
