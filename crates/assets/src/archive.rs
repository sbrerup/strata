//! A ZIP file that many threads read at the same time.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use strata_core::{Result, fail};
use zip::ZipArchive;

/// Larger files are ignored. No model or texture needs that much.
const LARGEST: u64 = 8_000_000;

/// Reads at its own position, so clones never disturb each other.
struct Reader {
    file: Arc<File>,
    size: u64,
    at: u64,
    /// The index has tens of thousands of short fields. Fetch them in blocks.
    block: Vec<u8>,
    block_at: u64,
    block_size: usize,
}
impl Reader {
    fn new(file: File) -> io::Result<Self> {
        let size = file.metadata()?.len();
        Ok(Self { file: Arc::new(file), size, at: 0, block: Vec::new(), block_at: 0, block_size: 1 << 16 })
    }
    #[cfg(windows)]
    fn fetch(&self, out: &mut [u8], at: u64) -> io::Result<usize> {
        std::os::windows::fs::FileExt::seek_read(&*self.file, out, at)
    }
    #[cfg(unix)]
    fn fetch(&self, out: &mut [u8], at: u64) -> io::Result<usize> {
        std::os::unix::fs::FileExt::read_at(&*self.file, out, at)
    }
}
impl Clone for Reader {
    fn clone(&self) -> Self {
        // Clones read one file each, and most files are short.
        let file = self.file.clone();
        Self { file, size: self.size, at: self.at, block: Vec::new(), block_at: 0, block_size: 1 << 12 }
    }
}
impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let inside = self.at.checked_sub(self.block_at).filter(|i| *i < self.block.len() as u64);
        let start = match inside {
            Some(i) => i as usize,
            None if out.len() >= self.block_size => {
                let n = self.fetch(out, self.at)?;
                self.at += n as u64;
                return Ok(n);
            }
            None => {
                let mut block = std::mem::take(&mut self.block);
                block.resize(self.block_size, 0);
                let n = self.fetch(&mut block, self.at)?;
                block.truncate(n);
                (self.block, self.block_at) = (block, self.at);
                0
            }
        };
        let n = out.len().min(self.block.len() - start);
        out[..n].copy_from_slice(&self.block[start..start + n]);
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

pub struct Archive(ZipArchive<Reader>);

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let reader = Reader::new(File::open(path)?)?;
        match ZipArchive::new(reader) {
            Ok(zip) => Ok(Self(zip)),
            Err(e) => fail!("{e}"),
        }
    }
    pub fn has(&self, name: &str) -> bool {
        self.0.index_for_name(name).is_some()
    }
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut zip = self.0.clone();
        let file = zip.by_index(self.0.index_for_name(name)?).ok()?;
        if file.size() > LARGEST {
            return None;
        }
        let mut out = Vec::with_capacity(file.size() as usize);
        // The size in the header may be wrong.
        file.take(LARGEST + 1).read_to_end(&mut out).ok()?;
        (out.len() as u64 <= LARGEST).then_some(out)
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.file_names_raw().filter_map(|n| std::str::from_utf8(n).ok())
    }
}
