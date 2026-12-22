//! Where the launchers keep the game, its instances and the folders of the mods.

use std::cmp::Reverse;
use std::env;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use strata_core::format::Format;
use strata_core::{Result, fail};

/// The version whose blocks this program knows, tried before others.
const VERSION: &str = "26.3";

fn home() -> PathBuf {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(name).map(PathBuf::from).unwrap_or_default()
}
fn roaming() -> PathBuf {
    env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map_or_else(|| home().join("AppData").join("Roaming"), PathBuf::from)
}
pub fn prism() -> PathBuf {
    if cfg!(windows) { roaming().join("PrismLauncher") } else { home().join(".local/share/PrismLauncher") }
}
pub fn minecraft() -> PathBuf {
    if cfg!(windows) { roaming().join(".minecraft") } else { home().join(".minecraft") }
}

/// Folders inside `dir`, the most recently changed first.
fn newest_folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let entry = |e: std::fs::DirEntry| {
        let meta = std::fs::metadata(e.path()).ok().filter(|m| m.is_dir())?;
        let time = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        Some((Reverse(time), e.file_name().into_string().ok()?, e.path()))
    };
    let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(entry).collect();
    all.sort();
    all.into_iter().map(|(_, name, path)| (name, path)).collect()
}
/// Folders that are searched for a client, for a message when there is none.
pub fn client_folders() -> [PathBuf; 2] {
    [prism().join("libraries/com/mojang/minecraft"), minecraft().join("versions")]
}
/// Files that may be a client, best first. A path in STRATA_CLIENT comes before all others.
pub(crate) fn clients(chosen: Option<PathBuf>, folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<_> = folders.iter().flat_map(|f| newest_folders(f)).collect();
    found.sort_by_key(|(name, _)| name != VERSION);
    let files = found.into_iter().flat_map(|(name, path)| {
        [path.join(format!("minecraft-{name}-client.jar")), path.join(format!("{name}.jar"))]
    });
    chosen.into_iter().chain(files.filter(|f| f.is_file())).collect()
}

fn instance_in(prism: &Path, minecraft: &Path) -> PathBuf {
    let mut newest = None;
    for (_, folder) in newest_folders(&prism.join("instances")) {
        for game in ["minecraft", ".minecraft"] {
            let path = folder.join(game);
            if path.join("config/axiom").is_dir() || path.join("schematics").is_dir() {
                return path;
            }
            if newest.is_none() && path.is_dir() {
                newest = Some(path);
            }
        }
    }
    // Neither mod has run yet. Use an installation that exists.
    newest.filter(|_| !minecraft.is_dir()).unwrap_or_else(|| minecraft.to_owned())
}
/// The game folder that most likely belongs to the builder. It may not exist.
pub fn instance_folder() -> PathBuf {
    instance_in(&prism(), &minecraft())
}
fn mod_folder_in(instance: &Path, format: Format) -> Result<PathBuf> {
    let path = match format {
        Format::Axiom => instance.join("config").join("axiom").join("blueprints"),
        _ => instance.join("schematics"),
    };
    if !path.is_dir() {
        fail!("Mod directory not found. Use Export to choose a location.");
    }
    Ok(path)
}
/// Where Litematica or Axiom looks for files. Never created here.
pub fn mod_folder(format: Format) -> Result<PathBuf> {
    mod_folder_in(&instance_folder(), format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn aged(path: &Path, hours: u64) {
        let time = SystemTime::now() - Duration::from_secs(3600 * hours);
        let mut options = fs::OpenOptions::new();
        options.write(true);
        #[cfg(windows)]
        // Windows opens folders only with this flag, FILE_FLAG_BACKUP_SEMANTICS.
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0200_0000);
        #[cfg(unix)]
        options.write(false).read(true);
        options.open(path).unwrap().set_modified(time).unwrap();
    }
    #[test]
    fn instances() {
        let temp = tempfile::tempdir().unwrap();
        let (prism, game) = (temp.path().join("prism"), temp.path().join("game"));
        assert_eq!(instance_in(&prism, &game), game, "nothing is installed");
        let (old, new) = (prism.join("instances/old/minecraft"), prism.join("instances/new/.minecraft"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        aged(&prism.join("instances/old"), 5);
        aged(&prism.join("instances/new"), 1);
        assert_eq!(instance_in(&prism, &game), new, "the newest without mods");
        fs::create_dir_all(&game).unwrap();
        assert_eq!(instance_in(&prism, &game), game, "the official launcher without mods");
        fs::create_dir_all(old.join("schematics")).unwrap();
        assert_eq!(instance_in(&prism, &game), old, "mods win");
        assert_eq!(mod_folder_in(&old, Format::Litematica).unwrap(), old.join("schematics"));
        let e = mod_folder_in(&old, Format::Axiom).unwrap_err();
        assert_eq!(e.0, "Mod directory not found. Use Export to choose a location.");
    }
    #[test]
    fn client_order() {
        let temp = tempfile::tempdir().unwrap();
        let make = |name: &str, file: &str, hours| {
            let dir = temp.path().join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(file), b"").unwrap();
            aged(&dir, hours);
            dir.join(file)
        };
        let old = make("25.4", "25.4.jar", 9);
        let new = make("27.1", "minecraft-27.1-client.jar", 1);
        let known = make("26.3", "26.3.jar", 20);
        let folders = [temp.path().to_owned(), temp.path().join("missing")];
        assert_eq!(clients(None, &folders), [&known, &new, &old].map(Clone::clone));
        assert_eq!(clients(Some("mine.jar".into()), &folders)[0], Path::new("mine.jar"));
    }
}
