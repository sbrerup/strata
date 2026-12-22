//! Files of the text commands and the MCP server. New files never take the place of others.

use std::io::Write;
use std::path::{Path, PathBuf};
use strata_core::format::{Loaded, load_file};
use strata_core::{Result, World, fail};

const MAX_FILE: usize = 512 * 1024 * 1024;

/// Whether the name says that this is a project or an export.
pub fn is_build_path(path: &Path) -> bool {
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    ["strata", "bp", "litematic"].iter().any(|e| extension == *e)
}
/// Refuses anything but an existing project or export, without reading it.
pub fn check_input(path: &Path) -> Result {
    if !is_build_path(path) || !path.is_file() {
        fail!("Choose an existing .strata, .bp or .litematic input or omit it for a blank project.");
    }
    Ok(())
}
/// Reads a project and the digest of its bytes, and refuses scheduled updates.
pub fn load_input(path: &Path) -> Result<Loaded> {
    check_input(path)?;
    let file = load_file(path)?;
    let warnings = file.world.extensions.get("ImportWarnings");
    if warnings.is_some_and(|w| w.int("ScheduledUpdates", 0) != 0) {
        fail!(
            "This build contains scheduled block or fluid updates. Open it in Strata to review the static \
             import warning, then use a live session."
        );
    }
    Ok(file)
}
/// Reads a project for an agent, and refuses scheduled updates. Blank without a path.
pub fn open_input(path: Option<&Path>) -> Result<World> {
    path.map_or_else(|| Ok(World::default()), |path| Ok(load_input(path)?.world))
}

/// The full path of a file that does not exist yet, in a folder that does.
pub fn new_output(path: &Path, extension: &str) -> Result<PathBuf> {
    let full = std::path::absolute(path).unwrap_or_default();
    let named = path.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension));
    // Also counts a link that leads nowhere.
    let taken = full.symlink_metadata().is_ok();
    if !named || taken || !full.parent().is_some_and(Path::is_dir) {
        fail!("Choose a new .{extension} output path in an existing directory.");
    }
    Ok(full)
}
/// Creates a file with all its contents or not at all, and never replaces one.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result {
    if bytes.len() > MAX_FILE {
        fail!("File exceeds 512 MiB");
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(".strata-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let written = builder.tempfile_in(folder).and_then(|mut file| {
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).map_err(|e| e.error)
    });
    match written {
        Ok(_) => Ok(()),
        Err(e) => fail!("Cannot create the output copy. Choose an unused writable path. {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_files_replace_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("copy.strata");
        assert_eq!(new_output(&path, "strata").unwrap(), path);
        assert_eq!(new_output(&path.with_extension("STRATA"), "strata").unwrap().parent(), path.parent());
        for (bad, extension) in [
            (path.clone(), "png"),
            (folder.path().join("copy"), "strata"),
            (folder.path().join(".strata"), "strata"),
            (folder.path().join("missing").join("copy.strata"), "strata"),
        ] {
            let text = new_output(&bad, extension).unwrap_err().0;
            assert_eq!(text, format!("Choose a new .{extension} output path in an existing directory."));
        }
        write_new(&path, b"first").unwrap();
        assert!(new_output(&path, "strata").is_err());
        let text = write_new(&path, b"second").unwrap_err().0;
        assert!(
            text.starts_with("Cannot create the output copy. Choose an unused writable path. "),
            "{text}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(folder.path().read_dir().unwrap().count(), 1, "no temporary file is left");
        std::fs::create_dir(folder.path().join("folder.strata")).unwrap();
        assert!(new_output(&folder.path().join("folder.strata"), "strata").is_err());
        assert!(check_input(&folder.path().join("folder.strata")).is_err());
        assert!(is_build_path(Path::new("a.b.LiteMatic")) && !is_build_path(Path::new("strata")));
    }
}
