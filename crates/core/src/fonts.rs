//! The fonts of this computer, for letters that Strata's own font lacks: names in Chinese,
//! Japanese, Korean, Thai or Arabic, and symbols. A file is read when one of its letters may be
//! needed for the first time, and then kept.

use std::path::PathBuf;
use std::sync::{LazyLock, OnceLock};

/// A font file, and which of the faces in it is meant.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub data: &'static [u8],
    pub index: u32,
}
struct Place {
    path: PathBuf,
    index: u32,
    data: OnceLock<Option<Vec<u8>>>,
}

/// Those with whole scripts come first, so that a word is not put together from two of them.
#[cfg(windows)]
fn places() -> Vec<(PathBuf, u32)> {
    let folder = std::env::var_os("WINDIR").map_or_else(|| "C:\\Windows".into(), PathBuf::from).join("Fonts");
    let names = [
        "segoeui.ttf",
        "msyh.ttc",
        "YuGothM.ttc",
        "malgun.ttf",
        "LeelawUI.ttf",
        "Nirmala.ttc",
        "Nirmala.ttf",
        "mmrtext.ttf",
        "ebrima.ttf",
        "gadugi.ttf",
        "seguisym.ttf",
        "seguiemj.ttf",
        "simsunb.ttf",
    ];
    names.map(|name| (folder.join(name), 0)).to_vec()
}
#[cfg(not(windows))]
fn places() -> Vec<(PathBuf, u32)> {
    let mut out: Vec<(PathBuf, u32)> = Vec::new();
    for script in ["zh-cn", "ja", "ko", "ar", "he", "th", "hi", "und-zsye"] {
        let query = format!(":lang={script}");
        let answer =
            std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", &query]).output();
        let Ok(answer) = answer else { continue };
        let text = String::from_utf8_lossy(&answer.stdout).into_owned();
        let mut lines = text.lines();
        let (Some(file), index) = (lines.next(), lines.next().and_then(|i| i.parse().ok())) else { continue };
        // The upper half of the number names a variation, not a face.
        let place = (PathBuf::from(file), index.unwrap_or(0) & 0xffff);
        if !out.contains(&place) {
            out.push(place);
        }
    }
    out
}

/// One face after the other. Each is read when its turn comes, which can take a while, so this
/// is not for the thread that draws the window.
pub fn faces() -> impl Iterator<Item = Face> {
    static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
        let place = |(path, index)| Place { path, index, data: OnceLock::new() };
        places().into_iter().map(place).collect()
    });
    PLACES.iter().filter_map(|p| {
        let data = p.data.get_or_init(|| std::fs::read(&p.path).ok()).as_deref()?;
        Some(Face { data, index: p.index })
    })
}
