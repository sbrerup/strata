//! Project files and exports: `.strata`, Litematica and Axiom.

mod picture;
mod read;
mod regions;
mod write;

pub use picture::Picture;
pub use regions::export_regions;

use crate::nbt::{self, Raw, compress, decompress};
use crate::{Area, Error, Result, World, fail};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The first four bytes of an Axiom blueprint.
const AXIOM: [u8; 4] = 182_827_830u32.to_be_bytes();
const MAX_FILE: usize = nbt::MAX_BYTES;
/// Cells that the regions of one file may address in total.
const MAX_CELLS: f64 = 600_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Strata,
    Litematica,
    Axiom,
}
impl Format {
    /// "strata", "litematic" or "bp", in any case.
    pub fn from_extension(extension: &str) -> Result<Self> {
        match extension.to_ascii_lowercase().as_str() {
            "strata" => Ok(Self::Strata),
            "litematic" => Ok(Self::Litematica),
            "bp" => Ok(Self::Axiom),
            _ => fail!("Choose .strata, .bp or .litematic"),
        }
    }
    pub fn from_path(path: &Path) -> Result<Self> {
        Self::from_extension(path.extension().and_then(|e| e.to_str()).unwrap_or(""))
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Strata => "strata",
            Self::Litematica => "litematic",
            Self::Axiom => "bp",
        }
    }
}

pub struct Loaded {
    pub world: World,
    pub stamp: Stamp,
}
/// What a file held when it was last read or written, to notice when somebody else writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    /// SHA-256 of exactly the bytes.
    pub digest: [u8; 32],
    modified: Option<SystemTime>,
}
impl Stamp {
    /// Of a file whose time is not known.
    pub fn of(digest: [u8; 32]) -> Self {
        Self { digest, modified: None }
    }
    /// Whether the file is still the same. One that is gone holds nothing to lose, and one
    /// that cannot be read cannot be replaced either.
    pub fn holds(&self, path: &Path) -> bool {
        let modified = modified(path);
        modified.is_none()
            || modified == self.modified
            || read_file(path).map_or(true, |bytes| digest(&bytes) == self.digest)
    }
}
fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
/// The bytes of a file up to 512 MiB, read once.
pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    if path.is_dir() {
        fail!("{} is a folder.", path.display());
    }
    let refused = |e| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Error(format!("Could not open {name}. {}", Error::from(e)))
    };
    let file = File::open(path).map_err(refused)?;
    let size = file.metadata()?.len();
    if size > MAX_FILE as u64 {
        fail!("File exceeds 512 MiB");
    }
    let mut bytes = Vec::with_capacity(size as usize + 1);
    file.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        fail!("The input changed while it was being read. Try again.");
    }
    Ok(bytes)
}
/// Read a file of any of the three formats, recognized by its contents.
pub fn load_file(path: &Path) -> Result<Loaded> {
    // Asked first, so a change while reading is noticed later.
    let modified = modified(path);
    let bytes = read_file(path)?;
    let mut world = load_bytes(&bytes)?;
    if world.title.trim().is_empty() {
        world.title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    }
    Ok(Loaded { world, stamp: Stamp { digest: digest(&bytes), modified } })
}
const FOREIGN: &str = "This is not a Strata project, a Litematica schematic or an Axiom blueprint.";
fn unpacked(bytes: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>> {
    Ok(match bytes.first() {
        None => fail!("This file is empty."),
        Some(10) => bytes.into(),
        // The first byte of gzip, and the usual one of zlib.
        Some(0x1f | 0x78) => decompress(bytes)?.into(),
        _ => decompress(bytes).map_err(|_| Error::new(FOREIGN))?.into(),
    })
}
pub fn load_bytes(bytes: &[u8]) -> Result<World> {
    if bytes.len() > MAX_FILE {
        fail!("File exceeds 512 MiB");
    }
    if let Some(sections) = bytes.strip_prefix(&AXIOM) {
        return load_blueprint(sections);
    }
    let bytes = unpacked(bytes)?;
    let root = Raw::root(&bytes)?;
    if root.get("StrataVersion").is_some() {
        read::project(root)
    } else if root.get("Regions").is_some() {
        read::litematic(root)
    } else {
        fail!("{FOREIGN}")
    }
}
/// Read a project only, such as one stored inside another.
pub fn load_project(bytes: &[u8]) -> Result<World> {
    if bytes.len() > MAX_FILE {
        fail!("File exceeds 512 MiB");
    }
    read::project(Raw::root(&unpacked(bytes)?)?)
}
fn load_blueprint(mut rest: &[u8]) -> Result<World> {
    let mut part = || {
        let Some((size, data)) = rest.split_first_chunk() else { fail!("Missing blueprint section") };
        let size = u32::from_be_bytes(*size) as usize;
        let Some((part, data)) = data.split_at_checked(size) else { fail!("Truncated blueprint") };
        rest = data;
        Ok(part)
    };
    let (header, _picture, body) = (part()?, part()?, part()?);
    let body = decompress(body)?;
    read::blueprint(Raw::root(header)?, Raw::root(&body)?)
}

/// The whole project. The same project always gives the same bytes.
pub fn project_bytes(w: &World) -> Result<Vec<u8>> {
    checked(write::project(w)?)
}
/// One area for another program. `Strata` always holds the whole project.
pub fn export_bytes(w: &World, format: Format, area: Area, picture: Option<&Picture>) -> Result<Vec<u8>> {
    match format {
        Format::Strata => project_bytes(w),
        Format::Litematica => checked(compress(&nbt::encode(&write::litematic(w, area, picture)?)?)?),
        Format::Axiom => {
            let header = nbt::encode(&write::blueprint_header(w, area)?)?;
            let picture = picture.map_or_else(|| Picture::new(96, 96), |p| p.thumbnail(96)).png()?;
            let body = write::blueprint_body(w, area)?;
            let mut out = AXIOM.to_vec();
            for part in [header, picture, body] {
                let Ok(size) = u32::try_from(part.len()) else { fail!("File exceeds 512 MiB") };
                out.extend(size.to_be_bytes());
                out.extend(part);
            }
            checked(out)
        }
    }
}
fn checked(bytes: Vec<u8>) -> Result<Vec<u8>> {
    if bytes.len() > MAX_FILE {
        fail!("File exceeds 512 MiB");
    }
    Ok(bytes)
}
/// Save the whole project, and tell what the file holds now.
pub fn save_project(w: &World, path: &Path) -> Result<Stamp> {
    let bytes = project_bytes(w)?;
    save_atomic(path, &bytes)?;
    Ok(Stamp { digest: digest(&bytes), modified: modified(path) })
}
/// Save in the format that the file name asks for.
pub fn write_file(w: &World, path: &Path, area: Area, picture: Option<&Picture>) -> Result {
    save_atomic(path, &export_bytes(w, Format::from_path(path)?, area, picture)?)
}

/// Replace a file completely or not at all.
pub fn save_atomic(path: &Path, bytes: &[u8]) -> Result {
    // Write through a link instead of replacing it with a file.
    let linked = path.symlink_metadata().is_ok_and(|m| m.is_symlink());
    let mut target = if linked { path.canonicalize()? } else { path.to_path_buf() };
    match target.metadata() {
        Ok(m) if m.is_dir() => fail!("{} is a folder.", target.display()),
        Ok(m) if m.permissions().readonly() => fail!("{} is read-only.", target.display()),
        _ => {}
    }
    let mut folder = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    // Windows swaps files only below 260 characters, unless their path is spelled in full.
    if cfg!(windows)
        && target.as_os_str().len() > 200
        && let (Ok(full), Some(name)) = (folder.canonicalize(), target.file_name())
    {
        target = full.join(name);
        folder = full;
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(".strata-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let ordinary = || std::fs::Permissions::from_mode(0o666);
        builder.permissions(target.metadata().map_or_else(|_| ordinary(), |m| m.permissions()));
    }
    let mut file = builder.tempfile_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    // A virus scanner or a sync tool may hold the old file for a moment.
    for wait in [10, 40, 150, 400] {
        match file.persist(&target) {
            Ok(_) => return Ok(()),
            Err(e) if !target.exists() => return Err(e.error.into()),
            Err(e) => file = e.file,
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
    }
    match file.persist(&target) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::PermissionDenied => Err(Error(format!(
            "Another program is using {}. Close it there and save again.",
            target.file_name().unwrap_or_default().to_string_lossy()
        ))),
        Err(e) => Err(e.error.into()),
    }
}
