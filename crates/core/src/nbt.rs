//! Minecraft's binary tag format with the limits a damaged file must not exceed.

pub use crate::compound::Compound;
use crate::{Error, Result, fail};
use std::io::{Read, Write};

pub(crate) const MAX_BYTES: usize = 512 * 1024 * 1024;
/// The C++ version of Strata reads up to 4 million, about 80,000 full sections.
pub(crate) const MAX_TAGS: usize = 16_000_000;
pub(crate) const TOO_MUCH: &str = "This build is too large for one file. Split it into parts.";
const MAX_DEPTH: usize = 100;

#[derive(Clone, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bytes(Vec<u8>),
    Text(String),
    List(List),
    Map(Compound),
    Ints(Vec<i32>),
    Longs(Vec<i64>),
}
/// The element type is kept so an empty list is written as it was read.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub element: u8,
    pub items: Vec<Tag>,
}

impl PartialEq for Tag {
    fn eq(&self, other: &Self) -> bool {
        use Tag::*;
        match (self, other) {
            (Byte(a), Byte(b)) => a == b,
            (Short(a), Short(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Long(a), Long(b)) => a == b,
            // Compare stored bits so a value always equals its own copy.
            (Float(a), Float(b)) => a.to_bits() == b.to_bits(),
            (Double(a), Double(b)) => a.to_bits() == b.to_bits(),
            (Bytes(a), Bytes(b)) => a == b,
            (Text(a), Text(b)) => a == b,
            (List(a), List(b)) => a == b,
            (Map(a), Map(b)) => a == b,
            (Ints(a), Ints(b)) => a == b,
            (Longs(a), Longs(b)) => a == b,
            _ => false,
        }
    }
}
impl Eq for Tag {}
impl Default for Tag {
    fn default() -> Self {
        Self::Map(Compound::new())
    }
}
macro_rules! from {
    ($($kind:ident($type:ty)),*) => { $(impl From<$type> for Tag { fn from(v: $type) -> Self { Self::$kind(v) } })* };
}
from!(
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    Bytes(Vec<u8>),
    Text(String),
    Map(Compound),
    List(List)
);
impl From<&str> for Tag {
    fn from(v: &str) -> Self {
        Self::Text(v.into())
    }
}
impl From<bool> for Tag {
    fn from(v: bool) -> Self {
        Self::Byte(v as i8)
    }
}

impl Tag {
    pub const END: u8 = 0;
    pub const BYTE: u8 = 1;
    pub const SHORT: u8 = 2;
    pub const INT: u8 = 3;
    pub const LONG: u8 = 4;
    pub const FLOAT: u8 = 5;
    pub const DOUBLE: u8 = 6;
    pub const BYTES: u8 = 7;
    pub const TEXT: u8 = 8;
    pub const LIST: u8 = 9;
    pub const MAP: u8 = 10;
    pub const INTS: u8 = 11;
    pub const LONGS: u8 = 12;

    /// A list whose element type comes from its first item, compounds when empty.
    pub fn list(items: Vec<Tag>) -> Self {
        Self::List(List { element: items.first().map_or(Self::MAP, Tag::kind), items })
    }
    /// `Tag::map([("x", 1.into()), ("id", "chest".into())])`
    pub fn map<const N: usize>(fields: [(&str, Tag); N]) -> Self {
        Self::Map(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    }
    /// The number Minecraft gives this tag type.
    pub fn kind(&self) -> u8 {
        match self {
            Self::Byte(_) => Self::BYTE,
            Self::Short(_) => Self::SHORT,
            Self::Int(_) => Self::INT,
            Self::Long(_) => Self::LONG,
            Self::Float(_) => Self::FLOAT,
            Self::Double(_) => Self::DOUBLE,
            Self::Bytes(_) => Self::BYTES,
            Self::Text(_) => Self::TEXT,
            Self::List(_) => Self::LIST,
            Self::Map(_) => Self::MAP,
            Self::Ints(_) => Self::INTS,
            Self::Longs(_) => Self::LONGS,
        }
    }
    pub fn fields(&self) -> Option<&Compound> {
        if let Self::Map(m) = self { Some(m) } else { None }
    }
    /// The fields to change. Turns any other tag into an empty compound first.
    pub fn fields_mut(&mut self) -> &mut Compound {
        if !matches!(self, Self::Map(_)) {
            *self = Self::default();
        }
        let Self::Map(m) = self else { unreachable!() };
        m
    }
    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.fields()?.get(key)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        if let Self::Map(m) = self { m.get_mut(key) } else { None }
    }
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn set(&mut self, key: &str, value: impl Into<Tag>) -> &mut Self {
        self.fields_mut().insert(key.to_owned(), value.into());
        self
    }
    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        if let Self::Map(m) = self { m.remove(key) } else { None }
    }
    /// Any whole number.
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Byte(n) => Some(n.into()),
            Self::Short(n) => Some(n.into()),
            Self::Int(n) => Some(n.into()),
            Self::Long(n) => Some(n),
            _ => None,
        }
    }
    /// Any number.
    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Float(n) => Some(n.into()),
            Self::Double(n) => Some(n),
            _ => self.as_i64().map(|n| n as f64),
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Self::Text(s) = self { Some(s) } else { None }
    }
    pub fn items(&self) -> &[Tag] {
        if let Self::List(l) = self { &l.items } else { &[] }
    }
    pub fn items_mut(&mut self) -> Option<&mut Vec<Tag>> {
        if let Self::List(l) = self { Some(&mut l.items) } else { None }
    }
    /// A whole-number field, or the fallback when it is absent. Another type counts as 0.
    pub fn int(&self, key: &str, fallback: i32) -> i32 {
        self.get(key).map_or(fallback, |v| v.as_i64().unwrap_or(0) as i32)
    }
    /// A text field, or an empty string.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).and_then(Tag::as_str).unwrap_or("")
    }
    /// A list field, or no items.
    pub fn list_of(&self, key: &str) -> &[Tag] {
        self.get(key).map_or(&[], Tag::items)
    }
    /// Memory that this data takes, about.
    pub(crate) fn bytes(&self) -> usize {
        size_of::<Self>()
            + match self {
                Self::Bytes(b) => b.len(),
                Self::Text(s) => s.len(),
                Self::Ints(n) => n.len() * 4,
                Self::Longs(n) => n.len() * 8,
                Self::List(l) => l.items.iter().map(Self::bytes).sum(),
                Self::Map(m) => m.iter().map(|(k, v)| k.len() + 24 + v.bytes()).sum(),
                _ => 0,
            }
    }
}

/// Java writes each UTF-16 unit on its own and never a zero byte.
fn modified_utf8(s: &str) -> Vec<u8> {
    if s.bytes().all(|b| b != 0 && b < 128) {
        return s.as_bytes().to_vec();
    }
    let mut out = Vec::with_capacity(s.len() + 8);
    for n in s.encode_utf16() {
        match n {
            1..=127 => out.push(n as u8),
            0 | 128..=2047 => out.extend([192 | (n >> 6) as u8, 128 | (n & 63) as u8]),
            _ => out.extend([224 | (n >> 12) as u8, 128 | ((n >> 6) & 63) as u8, 128 | (n & 63) as u8]),
        }
    }
    out
}
fn read_modified_utf8(s: &[u8]) -> Result<String> {
    if s.iter().all(|b| *b < 128) {
        return Ok(s.iter().map(|b| *b as char).collect());
    }
    let mut units = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        i += 1;
        if c < 128 {
            units.push(u16::from(c));
        } else if (192..240).contains(&c) {
            let more = if c < 224 { 1 } else { 2 };
            let mut n = u32::from(c & if more == 1 { 31 } else { 15 });
            for _ in 0..more {
                match s.get(i) {
                    Some(b) if b & 192 == 128 => n = n * 64 + u32::from(b & 63),
                    _ => fail!("Invalid NBT text"),
                }
                i += 1;
            }
            units.push(n as u16);
        } else {
            // Some tools write plain UTF-8 instead.
            return Ok(String::from_utf8_lossy(s).into_owned());
        }
    }
    Ok(String::from_utf16_lossy(&units))
}

/// Applies the reader's limits, so a project that saves can always be opened again.
#[derive(Default)]
pub(crate) struct Writer {
    pub buf: Vec<u8>,
    pub tags: usize,
}
impl Writer {
    /// Start a field of the compound that is being written.
    pub fn key(&mut self, kind: u8, name: &str) -> Result {
        self.put(&[kind])?;
        self.string(name)
    }
    pub fn int(&mut self, name: &str, value: i32) -> Result {
        self.key(Tag::INT, name)?;
        self.tags += 1;
        self.put(&value.to_be_bytes())
    }
    /// Start a list whose items are written by the caller.
    pub fn list(&mut self, name: &str, element: u8, items: usize) -> Result {
        self.key(Tag::LIST, name)?;
        self.tags += 1;
        self.put(&[element])?;
        self.len(items)
    }
    pub fn put(&mut self, bytes: &[u8]) -> Result {
        if bytes.len() > MAX_BYTES - self.buf.len() {
            fail!("{TOO_MUCH}");
        }
        self.buf.extend_from_slice(bytes);
        Ok(())
    }
    pub fn len(&mut self, n: usize) -> Result {
        match i32::try_from(n) {
            Ok(n) => self.put(&n.to_be_bytes()),
            Err(_) => fail!("{TOO_MUCH}"),
        }
    }
    pub fn string(&mut self, s: &str) -> Result {
        let bytes = modified_utf8(s);
        let Ok(n) = u16::try_from(bytes.len()) else { fail!("A text is too long to be saved. Shorten it.") };
        self.put(&n.to_be_bytes())?;
        self.put(&bytes)
    }
    pub fn write(&mut self, tag: &Tag, depth: usize) -> Result {
        self.tags += 1;
        if self.tags > MAX_TAGS || depth > MAX_DEPTH {
            fail!("{TOO_MUCH}");
        }
        match tag {
            Tag::Byte(n) => self.put(&n.to_be_bytes()),
            Tag::Short(n) => self.put(&n.to_be_bytes()),
            Tag::Int(n) => self.put(&n.to_be_bytes()),
            Tag::Long(n) => self.put(&n.to_be_bytes()),
            Tag::Float(n) => self.put(&n.to_be_bytes()),
            Tag::Double(n) => self.put(&n.to_be_bytes()),
            Tag::Bytes(b) => {
                self.len(b.len())?;
                self.put(b)
            }
            Tag::Text(s) => self.string(s),
            Tag::List(list) => {
                if list.items.len() > MAX_TAGS - self.tags {
                    fail!("{TOO_MUCH}");
                }
                self.put(&[list.element])?;
                self.len(list.items.len())?;
                for item in &list.items {
                    if item.kind() != list.element {
                        fail!("Mixed NBT list");
                    }
                    self.write(item, depth + 1)?;
                }
                Ok(())
            }
            Tag::Map(fields) => {
                for (key, value) in fields {
                    self.put(&[value.kind()])?;
                    self.string(key)?;
                    self.write(value, depth + 1)?;
                }
                self.put(&[Tag::END])
            }
            Tag::Ints(v) => {
                self.len(v.len())?;
                self.numbers(v.iter().map(|n| n.to_be_bytes()))
            }
            Tag::Longs(v) => {
                self.len(v.len())?;
                self.numbers(v.iter().map(|n| n.to_be_bytes()))
            }
        }
    }
    fn numbers<const N: usize>(&mut self, v: impl ExactSizeIterator<Item = [u8; N]>) -> Result {
        if v.len() > (MAX_BYTES - self.buf.len()) / N {
            fail!("{TOO_MUCH}");
        }
        self.buf.reserve(v.len() * N);
        v.for_each(|n| self.buf.extend_from_slice(&n));
        Ok(())
    }
}

struct Reader<'a> {
    data: &'a [u8],
    tags: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let Some((head, rest)) = self.data.split_at_checked(n) else { fail!("Unexpected end of NBT data") };
        self.data = rest;
        Ok(head)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().expect("exact length"))
    }
    fn len(&mut self) -> Result<usize> {
        usize::try_from(i32::from_be_bytes(self.array()?)).map_err(|_| Error::new("Invalid array length"))
    }
    fn string(&mut self) -> Result<String> {
        let n = u16::from_be_bytes(self.array()?);
        read_modified_utf8(self.take(n.into())?)
    }
    fn read(&mut self, kind: u8, depth: usize) -> Result<Tag> {
        self.tags += 1;
        if self.tags > MAX_TAGS || depth > MAX_DEPTH {
            fail!("NBT exceeds complexity limit");
        }
        Ok(match kind {
            Tag::BYTE => Tag::Byte(i8::from_be_bytes(self.array()?)),
            Tag::SHORT => Tag::Short(i16::from_be_bytes(self.array()?)),
            Tag::INT => Tag::Int(i32::from_be_bytes(self.array()?)),
            Tag::LONG => Tag::Long(i64::from_be_bytes(self.array()?)),
            Tag::FLOAT => Tag::Float(f32::from_be_bytes(self.array()?)),
            Tag::DOUBLE => Tag::Double(f64::from_be_bytes(self.array()?)),
            Tag::BYTES => {
                let n = self.len()?;
                Tag::Bytes(self.take(n)?.to_vec())
            }
            Tag::TEXT => Tag::Text(self.string()?),
            Tag::LIST => {
                let [element] = self.array()?;
                let n = self.len()?;
                if n > MAX_TAGS - self.tags || n > self.data.len() {
                    fail!("Invalid list length");
                }
                let mut items = Vec::with_capacity(n.min(65536));
                for _ in 0..n {
                    items.push(self.read(element, depth + 1)?);
                }
                Tag::List(List { element, items })
            }
            Tag::MAP => {
                let mut fields = Vec::new();
                loop {
                    let [kind] = self.array()?;
                    if kind == Tag::END {
                        break Tag::Map(fields.into());
                    }
                    let key = self.string()?;
                    fields.push((key, self.read(kind, depth + 1)?));
                }
            }
            Tag::INTS => {
                let n = self.len()?;
                let bytes = self.take(n.saturating_mul(4))?;
                Tag::Ints(bytes.as_chunks().0.iter().map(|b| i32::from_be_bytes(*b)).collect())
            }
            Tag::LONGS => {
                let n = self.len()?;
                if n > self.data.len() / 8 {
                    fail!("Invalid long array size");
                }
                Tag::Longs(self.take(n * 8)?.as_chunks().0.iter().map(|b| i64::from_be_bytes(*b)).collect())
            }
            _ => fail!("Unknown NBT tag"),
        })
    }
    /// Step over a value with the same checks as `read`, but build nothing.
    fn skip(&mut self, kind: u8, depth: usize) -> Result {
        self.tags += 1;
        if self.tags > MAX_TAGS || depth > MAX_DEPTH {
            fail!("NBT exceeds complexity limit");
        }
        match kind {
            Tag::BYTES => {
                let n = self.len()?;
                self.take(n)?;
            }
            Tag::TEXT => drop(self.text()?),
            Tag::LIST => {
                let [element] = self.array()?;
                let n = self.len()?;
                if n > MAX_TAGS - self.tags || n > self.data.len() {
                    fail!("Invalid list length");
                }
                for _ in 0..n {
                    self.skip(element, depth + 1)?;
                }
            }
            Tag::MAP => loop {
                let [kind] = self.array()?;
                if kind == Tag::END {
                    break;
                }
                self.text()?;
                self.skip(kind, depth + 1)?;
            },
            Tag::INTS => {
                let n = self.len()?;
                self.take(n.saturating_mul(4))?;
            }
            Tag::LONGS => {
                let n = self.len()?;
                if n > self.data.len() / 8 {
                    fail!("Invalid long array size");
                }
                self.take(n * 8)?;
            }
            _ => match width(kind) {
                Some(n) => drop(self.take(n)?),
                None => fail!("Unknown NBT tag"),
            },
        }
        Ok(())
    }
    /// The bytes of a string that can be decoded.
    fn text(&mut self) -> Result<&'a [u8]> {
        let n = u16::from_be_bytes(self.array()?);
        let bytes = self.take(n.into())?;
        if !bytes.is_ascii() {
            read_modified_utf8(bytes)?;
        }
        Ok(bytes)
    }
    fn value(&mut self, kind: u8) -> Option<Raw<'a>> {
        let start = self.data;
        self.skip(kind, 0).ok()?;
        Some(Raw { kind, data: &start[..start.len() - self.data.len()] })
    }
}
/// A field name from `Raw::fields` as ordinary text.
pub(crate) fn name(bytes: &[u8]) -> Result<String> {
    read_modified_utf8(bytes)
}
fn width(kind: u8) -> Option<usize> {
    match kind {
        Tag::BYTE => Some(1),
        Tag::SHORT => Some(2),
        Tag::INT | Tag::FLOAT => Some(4),
        Tag::LONG | Tag::DOUBLE => Some(8),
        _ => None,
    }
}

/// A value left in the bytes of its file. Large files are read this way, so only
/// the small and irregular parts ever become a tree of tags.
#[derive(Clone, Copy)]
pub(crate) struct Raw<'a> {
    pub kind: u8,
    /// Everything after the tag type and name.
    pub data: &'a [u8],
}
impl<'a> Raw<'a> {
    /// The root compound of a file. Checks every limit and text once, so that the
    /// methods below cannot meet damaged data.
    pub fn root(data: &'a [u8]) -> Result<Self> {
        if data.len() > MAX_BYTES {
            fail!("Uncompressed NBT exceeds 512 MiB");
        }
        let mut reader = Reader { data, tags: 0 };
        if reader.array()? != [Tag::MAP] {
            fail!("Expected an NBT compound");
        }
        reader.text()?;
        let start = reader.data;
        reader.skip(Tag::MAP, 0)?;
        Ok(Self { kind: Tag::MAP, data: &start[..start.len() - reader.data.len()] })
    }
    /// Names are still in Java's encoding, which leaves ordinary text as it is.
    pub fn fields(self) -> impl Iterator<Item = (&'a [u8], Self)> {
        let mut reader = Reader { data: if self.kind == Tag::MAP { self.data } else { &[] }, tags: 0 };
        std::iter::from_fn(move || {
            let [kind] = reader.array().ok()?;
            if kind == Tag::END {
                return None;
            }
            let n = u16::from_be_bytes(reader.array().ok()?);
            Some((reader.take(n.into()).ok()?, reader.value(kind)?))
        })
    }
    /// The last field of that name, as repeated names replace each other.
    pub fn get(self, key: &str) -> Option<Self> {
        self.fields().filter(|(name, _)| *name == key.as_bytes()).last().map(|(_, value)| value)
    }
    pub fn items(self) -> impl Iterator<Item = Self> {
        let mut reader = Reader { data: self.data, tags: 0 };
        let mut head = || Some((reader.array::<1>().ok()?[0], reader.len().ok()?));
        let (element, n) = if self.kind == Tag::LIST { head().unwrap_or_default() } else { (0, 0) };
        (0..n).map_while(move |_| reader.value(element))
    }
    pub fn tag(self) -> Result<Tag> {
        Reader { data: self.data, tags: 0 }.read(self.kind, 0)
    }
    /// Text, or an empty string for any other tag.
    pub fn str(self) -> Result<String> {
        match self.kind {
            Tag::TEXT => Reader { data: self.data, tags: 0 }.string(),
            _ => Ok(String::new()),
        }
    }
    /// A whole-number field, or the fallback when it is absent. Another type counts as 0.
    pub fn int(self, key: &str, fallback: i32) -> i32 {
        let whole = |v: Self| width(v.kind).and_then(|_| v.tag().ok()?.as_i64());
        self.get(key).map_or(fallback, |v| whole(v).unwrap_or(0) as i32)
    }
    /// The numbers of a long array, big-endian.
    pub fn longs(self) -> &'a [[u8; 8]] {
        if self.kind == Tag::LONGS { self.data[4..].as_chunks().0 } else { &[] }
    }
}

/// Read an uncompressed file whose root is a compound.
pub fn decode(data: &[u8]) -> Result<Tag> {
    if data.len() > MAX_BYTES {
        fail!("Uncompressed NBT exceeds 512 MiB");
    }
    let mut reader = Reader { data, tags: 0 };
    if reader.array()? != [Tag::MAP] {
        fail!("Expected an NBT compound");
    }
    reader.string()?;
    reader.read(Tag::MAP, 0)
}
pub fn encode(root: &Tag) -> Result<Vec<u8>> {
    let mut writer = Writer { buf: vec![Tag::MAP, 0, 0], tags: 0 };
    if !matches!(root, Tag::Map(_)) {
        fail!("Expected an NBT compound");
    }
    writer.write(root, 0)?;
    Ok(writer.buf)
}

pub fn compress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() > MAX_BYTES {
        fail!("Input exceeds 512 MiB");
    }
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(5));
    out.write_all(data)?;
    Ok(out.finish()?)
}
/// Accepts gzip and zlib, as different tools write either.
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() > MAX_BYTES {
        fail!("Input exceeds 512 MiB");
    }
    let limit = MAX_BYTES as u64 + 1;
    let gzip = data.starts_with(&[0x1f, 0x8b]);
    // A gzip file ends with its unpacked size. Trust it only as far as the best
    // compression there is, so a false one cannot claim much memory.
    let size = data.last_chunk().filter(|_| gzip).map_or(0, |n| u32::from_le_bytes(*n) as usize);
    let mut out = Vec::with_capacity(size.min(data.len().saturating_mul(1032)).min(MAX_BYTES) + 1);
    let read = if gzip {
        flate2::read::GzDecoder::new(data).take(limit).read_to_end(&mut out)
    } else {
        flate2::read::ZlibDecoder::new(data).take(limit).read_to_end(&mut out)
    };
    if read.is_err() {
        fail!("Damaged or incomplete compressed file");
    }
    if out.len() > MAX_BYTES {
        fail!("Compression output exceeds 512 MiB");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Tag {
        let mut t = Tag::map([
            ("byte", Tag::Byte(-3)),
            ("double", Tag::Double(f64::NAN)),
            ("empty", Tag::List(List { element: 0, items: vec![] })),
            ("ints", Tag::Ints(vec![1, -2, i32::MAX])),
            ("longs", Tag::Longs(vec![i64::MIN, 5])),
            ("text", "Zoë \0 🏠".into()),
        ]);
        t.set("list", Tag::list(vec![Tag::map([("x", 1.into())]), Tag::default()]));
        t
    }

    #[test]
    fn round_trip() {
        let bytes = encode(&sample()).unwrap();
        assert_eq!(decode(&bytes).unwrap(), sample());
        assert_eq!(decompress(&compress(&bytes).unwrap()).unwrap(), bytes);
    }
    #[test]
    fn values_can_stay_in_the_file() {
        let bytes = encode(&sample()).unwrap();
        let root = Raw::root(&bytes).unwrap();
        assert_eq!(root.tag().unwrap(), sample());
        assert_eq!((root.int("byte", 0), root.int("text", 7), root.int("none", 7)), (-3, 0, 7));
        assert_eq!(root.get("longs").unwrap().longs()[1], 5i64.to_be_bytes());
        assert_eq!(root.get("list").unwrap().items().map(|t| t.int("x", 0)).collect::<Vec<_>>(), [1, 0]);
        assert_eq!(root.fields().count(), 7);
        for n in 0..bytes.len() {
            assert_eq!(Raw::root(&bytes[..n]).err(), decode(&bytes[..n]).err(), "cut at {n}");
        }
    }
    #[test]
    fn nesting_limit() {
        let nested = |n| (0..n).fold(Tag::default(), |t, _| Tag::map([("child", t)]));
        assert!(decode(&encode(&nested(100)).unwrap()).is_ok());
        assert!(encode(&nested(101)).is_err());
    }
    #[test]
    fn java_text() {
        assert_eq!(modified_utf8("\0"), [0xc0, 0x80]);
        assert_eq!(modified_utf8("🏠").len(), 6);
        assert_eq!(read_modified_utf8("🏠".as_bytes()).unwrap(), "🏠", "plain UTF-8 from other tools");
        assert!(read_modified_utf8(&[0xc3]).is_err());
    }
    #[test]
    fn damaged_input() {
        let bytes = encode(&sample()).unwrap();
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n]).is_err(), "cut at {n}");
        }
        let packed = compress(&bytes).unwrap();
        assert!(decompress(&packed[..packed.len() - 9]).is_err());
        assert!(decode(&[9, 0, 0]).is_err());
        let huge = [0x0a, 0, 0, 9, 0, 0, 0x0a, 0x7f, 0xff, 0xff, 0xff];
        assert_eq!(decode(&huge).unwrap_err().0, "Invalid list length");
        assert_eq!(decode(&[10, 0, 0, 9, 0, 0, 0, 0, 0, 0, 1, 0]).unwrap_err().0, "Unknown NBT tag");
        let mut deep = vec![10, 0, 0];
        for _ in 0..200 {
            deep.extend([10, 0, 0]);
        }
        deep.extend([0; 201]);
        assert!(decode(&deep).unwrap_err().0.contains("complexity"));
        let mixed = Tag::map([("a", Tag::list(vec![1.into(), "x".into()]))]);
        assert_eq!(encode(&mixed).unwrap_err().0, "Mixed NBT list");
    }
}
