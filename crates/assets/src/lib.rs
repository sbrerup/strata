//! Minecraft models, textures, icons and lighting, read from the player's own copy.

mod archive;
mod bake;
pub mod catalog;
mod figures;
pub mod geometry;
mod icon;
pub mod launcher;
pub mod light;
pub mod shade;
mod special;
mod tiles;

use archive::Archive;
pub use bake::ModelFile;
pub use catalog::catalog;
use glam::{Vec2, Vec3};
pub use launcher::{instance_folder, mod_folder};
pub use light::emission;
use rustc_hash::FxHashMap;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use strata_core::format::Picture;
use strata_core::{Id, Result, fail};
pub use tiles::{DYES, decode, dye, halve, smaller};

/// One flat side of a model in cell units. Corners run top left, top right, bottom
/// right, bottom left as seen from outside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub p: [Vec3; 4],
    pub uv: [Vec2; 4],
    pub normal: Vec3,
    /// Index of a texture tile.
    pub texture: u16,
    /// Hidden when the neighbor in this direction (an index into `DIRS`) covers it.
    pub cull: Option<u8>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub faces: Vec<Face>,
    /// What the pointer hits. Empty means the collision shape.
    pub pick: Vec<(Vec3, Vec3)>,
    /// Hides the sides of its neighbors.
    pub solid: bool,
    pub glass: bool,
    pub bright: bool,
    /// Light level, 0 to 15.
    pub emission: u8,
}

/// Side of a texture tile in pixels.
pub const TILE: usize = 64;
pub const MAX_TILES: usize = 2048;
/// A tile and the smaller ones for blocks far away.
pub const TILE_LEVELS: u32 = 5;
/// The world version of the Minecraft release whose blocks this program knows.
const WORLD_VERSION: i64 = 5023;

/// A table whose entries are each made once, by whoever asks first. Others who ask for
/// the same entry wait for it. The table itself is never locked meanwhile.
struct Once<K, V>(RwLock<FxHashMap<K, Arc<OnceLock<Arc<V>>>>>);
impl<K: Hash + Eq, V> Once<K, V> {
    fn new() -> Self {
        Self(RwLock::default())
    }
    fn made(&self, key: &K) -> Option<Arc<V>> {
        self.0.read().expect("asset table").get(key)?.get().cloned()
    }
    fn get(&self, key: K, make: impl FnOnce(&K) -> V) -> Arc<V>
    where
        K: Clone,
    {
        let found = self.0.read().expect("asset table").get(&key).cloned();
        let slot = found
            .unwrap_or_else(|| self.0.write().expect("asset table").entry(key.clone()).or_default().clone());
        slot.get_or_init(|| Arc::new(make(&key))).clone()
    }
}

struct ClientFiles {
    files: Archive,
    version: String,
    world: i64,
}
impl ClientFiles {
    fn open(path: &Path) -> Option<Self> {
        let files = Archive::open(path).ok()?;
        if !files.names().any(|n| n.starts_with("assets/minecraft/blockstates/")) {
            return None;
        }
        let about: Value =
            serde_json::from_slice(&files.read("version.json").unwrap_or_default()).unwrap_or_default();
        let version = about["id"].as_str().unwrap_or("").to_owned();
        Some(Self { files, version, world: about["world_version"].as_i64().unwrap_or(0) })
    }
    fn find() -> Option<Self> {
        let chosen = std::env::var_os("STRATA_CLIENT").filter(|v| !v.is_empty()).map(PathBuf::from);
        let mut spare = None;
        for path in launcher::clients(chosen.clone(), &launcher::client_folders()) {
            let Some(client) = Self::open(&path) else { continue };
            if client.world == WORLD_VERSION || Some(path) == chosen {
                return Some(client);
            }
            spare = spare.or(Some(client));
        }
        spare
    }
}
type Client = OnceLock<Option<ClientFiles>>;

struct Pack {
    files: Archive,
    path: PathBuf,
    hash: String,
}
impl Pack {
    fn open(path: &Path) -> Result<Self> {
        let mut sha = Sha256::new();
        let read = File::open(path).and_then(|mut f| std::io::copy(&mut f, &mut sha));
        if read.is_err() {
            fail!("Cannot read the resource pack.");
        }
        let files = Archive::open(path).ok().filter(|z| z.has("pack.mcmeta"));
        let Some(files) = files else { fail!("Choose a resource pack ZIP with pack.mcmeta at its root.") };
        let hash = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self { files, path: path.to_owned(), hash })
    }
}

#[derive(Default)]
struct Tile {
    /// "minecraft:block/stone" and its tint.
    name: OnceLock<(String, Option<[u8; 3]>)>,
    pixels: OnceLock<Arc<Vec<u8>>>,
    small: OnceLock<Vec<u8>>,
}

/// Everything made from one client and one resource pack. Hold on to one of these while
/// building something from many blocks: nothing in it changes under way, and models are
/// borrowed without counting references.
pub struct Look {
    client: Arc<Client>,
    pack: Option<Pack>,
    generation: u64,
    files: Once<String, Value>,
    model_files: Once<String, ModelFile>,
    models: Box<[OnceLock<Arc<Model>>]>,
    names: RwLock<FxHashMap<(String, Option<[u8; 3]>), u16>>,
    tiles: Box<[Tile]>,
    full: AtomicBool,
    icons: Once<(Id, u32), Picture>,
}

/// "minecraft:block/stone" or "block/stone" → ("minecraft", "block/stone")
fn split(name: &str) -> (&str, &str) {
    name.split_once(':').unwrap_or(("minecraft", name))
}

impl Look {
    fn new(client: Arc<Client>, pack: Option<Pack>, generation: u64) -> Self {
        Self {
            client,
            pack,
            generation,
            files: Once::new(),
            model_files: Once::new(),
            models: (0..=u16::MAX).map(|_| OnceLock::new()).collect(),
            names: RwLock::default(),
            tiles: (0..MAX_TILES).map(|_| Tile::default()).collect(),
            full: AtomicBool::new(false),
            icons: Once::new(),
        }
    }
    fn client(&self) -> Option<&ClientFiles> {
        self.client.get_or_init(ClientFiles::find).as_ref()
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    fn archives(&self) -> impl Iterator<Item = &Archive> {
        self.pack.iter().map(|p| &p.files).chain(self.client().map(|c| &c.files))
    }
    fn has(&self, path: &str) -> bool {
        let path = format!("assets/{path}");
        self.archives().any(|a| a.has(&path))
    }
    /// A file below `assets/`, such as "minecraft/textures/font/ascii.png", from the pack
    /// or the client. The path may also start with `assets/`.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let path = format!("assets/{}", path.strip_prefix("assets/").unwrap_or(path));
        self.archives().find_map(|a| a.read(&path))
    }
    /// The files below a folder in `assets/`, without the folder, by name.
    pub fn list(&self, folder: &str) -> Vec<String> {
        let folder = format!("assets/{}/", folder.trim_matches('/'));
        let names = self.archives().flat_map(Archive::names).filter_map(|n| n.strip_prefix(folder.as_str()));
        let names: BTreeSet<_> = names.filter(|n| !n.is_empty() && !n.ends_with('/')).collect();
        names.into_iter().map(str::to_owned).collect()
    }
    /// A JSON file below `assets/`, or null.
    pub fn json(&self, path: &str) -> Value {
        self.read(path).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }
    /// A JSON file that many blocks share.
    fn file(&self, path: String) -> Arc<Value> {
        self.files.get(path, |path| self.json(path))
    }
    /// A picture below `assets/` in its own size.
    pub fn image(&self, path: &str) -> Option<Picture> {
        decode(&self.read(path)?)
    }
    /// A model such as "minecraft:block/stone" with everything it takes from its parents.
    pub fn model_file(&self, name: &str) -> Arc<ModelFile> {
        self.model_files.get(name.to_owned(), |name| {
            let mut chain: Vec<Arc<Value>> = Vec::new();
            let mut next = Some(name.clone());
            while let (Some(name), 0..=10) = (&next, chain.len()) {
                let (space, path) = split(name);
                let file = self.file(format!("{space}/models/{path}.json"));
                next = file["parent"].as_str().filter(|p| !p.is_empty()).map(str::to_owned);
                chain.push(file);
            }
            ModelFile::new(&chain)
        })
    }
    pub fn model(&self, id: Id) -> &Arc<Model> {
        self.models[id.0 as usize].get_or_init(|| Arc::new(bake::bake(self, id)))
    }
    /// The tile of a texture such as "minecraft:block/stone", with an optional tint.
    pub fn texture(&self, name: &str, tint: Option<[u8; 3]>) -> u16 {
        let (space, path) = split(name);
        let key = (format!("{space}:{path}"), tint.filter(|t| *t != [255; 3]));
        if let Some(i) = self.names.read().expect("tile names").get(&key) {
            return *i;
        }
        let index = {
            let mut names = self.names.write().expect("tile names");
            if let Some(i) = names.get(&key) {
                return *i;
            }
            if names.len() >= MAX_TILES {
                self.full.store(true, Ordering::Relaxed);
                return 0;
            }
            let index = names.len() as u16;
            let _ = self.tiles[index as usize].name.set(key.clone());
            names.insert(key, index);
            index
        };
        // Paint it here, so that whoever uploads the tile does not have to.
        self.paint(index);
        index
    }
    fn paint(&self, index: u16) {
        if let (Some(tile), Some(pixels)) = (self.tiles.get(index as usize), self.pixels(index)) {
            tile.small.get_or_init(|| smaller(pixels, TILE, TILE, TILE_LEVELS));
        }
    }
    fn pixels(&self, index: u16) -> Option<&Arc<Vec<u8>>> {
        let tile = self.tiles.get(index as usize)?;
        let (name, tint) = tile.name.get()?;
        Some(tile.pixels.get_or_init(|| {
            let (space, path) = split(name);
            // "entity/enderdragon/dragon#112,0" is one part of a large sheet.
            let file = path.split_once('#').map_or(path, |(file, _)| file);
            let png = self.read(&format!("{space}/textures/{file}.png"));
            Arc::new(tiles::tile(path, png.as_deref(), *tint))
        }))
    }
    /// Tiles made so far. They never change, and the count only grows.
    pub fn tile_count(&self) -> usize {
        self.names.read().expect("tile names").len()
    }
    /// RGBA pixels of a tile, `TILE` by `TILE`.
    pub fn tile(&self, index: u16) -> Arc<Vec<u8>> {
        self.pixels(index).cloned().unwrap_or_else(|| Arc::new(vec![0; TILE * TILE * 4]))
    }
    /// The pixels of a tile, and those of the same tile in half its size, a quarter and so
    /// on, one after the other. None while another thread still paints it.
    pub fn painted(&self, index: u16) -> Option<(&[u8], &[u8])> {
        let tile = self.tiles.get(index as usize)?;
        Some((tile.pixels.get()?, tile.small.get()?))
    }
    /// The name of a tile, such as "minecraft:block/stone", and its tint.
    pub fn tile_name(&self, index: u16) -> Option<(&str, Option<[u8; 3]>)> {
        let (name, tint) = self.tiles.get(index as usize)?.name.get()?;
        Some((name, *tint))
    }
    /// Whether textures are missing because all tiles are taken.
    pub fn full(&self) -> bool {
        self.full.load(Ordering::Relaxed)
    }
    /// The faces of a block as an item in the hand. Doors and beds have both halves.
    pub fn item_faces(&self, id: Id) -> Vec<Face> {
        icon::item_faces(self, id)
    }
    /// The icon if it is already there, without waiting. For lists that must keep scrolling.
    pub fn made_icon(&self, id: Id, size: u32) -> Option<Arc<Picture>> {
        self.icons.made(&(id, size))
    }
    /// A picture of the block as an item, `size` pixels square.
    pub fn icon(&self, id: Id, size: u32) -> Arc<Picture> {
        self.icons.get((id, size.clamp(1, 1024)), |(id, size)| {
            let size = *size as usize;
            let faces = self.item_faces(*id);
            icon::draw(self, &faces, self.model(*id).bright, size, (192 / size).clamp(2, 8))
        })
    }
}

/// Everything read from the client JAR and the resource pack. Shared between threads:
/// each model, tile and icon is made once, by whoever asks first.
pub struct Assets {
    client: Arc<Client>,
    now: RwLock<Arc<Look>>,
}

impl Assets {
    fn new(client: Client) -> Arc<Self> {
        let client = Arc::new(client);
        let look = Look::new(client.clone(), None, 0);
        Arc::new(Self { client, now: RwLock::new(Arc::new(look)) })
    }
    /// Use the newest suitable client on this computer, or stand-ins without one. The
    /// search runs in the background. Whoever needs a file before it is done waits for it.
    pub fn open() -> Arc<Self> {
        let assets = Self::new(OnceLock::new());
        let client = assets.client.clone();
        let search = move || {
            client.get_or_init(ClientFiles::find);
        };
        // Without the thread, the first question starts the search.
        let _ = std::thread::Builder::new().name("client search".into()).spawn(search);
        assets
    }
    /// Use one client JAR.
    pub fn open_client(path: &Path) -> Result<Arc<Self>> {
        let Some(client) = ClientFiles::open(path) else {
            fail!("Choose a Minecraft client JAR. This file has no block models.")
        };
        Ok(Self::new(OnceLock::from(Some(client))))
    }
    pub fn without_client() -> Arc<Self> {
        Self::new(OnceLock::from(None))
    }
    /// Whether the search for a client has ended, so that nothing here waits for it.
    pub fn ready(&self) -> bool {
        self.client.get().is_some()
    }
    pub fn has_client(&self) -> bool {
        self.client.get_or_init(ClientFiles::find).is_some()
    }
    /// The client version, such as "26.3", or "" without a client.
    pub fn version(&self) -> &str {
        self.client.get_or_init(ClientFiles::find).as_ref().map_or("", |c| &c.version)
    }
    /// What is shown now. See `Look`.
    pub fn look(&self) -> Arc<Look> {
        self.now.read().expect("current look").clone()
    }
    /// Rises when the resource pack changes. Every model, tile and icon is then new.
    pub fn generation(&self) -> u64 {
        self.look().generation
    }
    /// Use a resource pack, or none. If it cannot be used, the old one stays.
    pub fn set_pack(&self, path: Option<&Path>) -> Result {
        let path = path.filter(|p| !p.as_os_str().is_empty());
        let pack = path.map(Pack::open).transpose()?;
        let mut now = self.now.write().expect("current look");
        *now = Arc::new(Look::new(self.client.clone(), pack, now.generation + 1));
        Ok(())
    }
    pub fn pack_path(&self) -> Option<PathBuf> {
        self.look().pack.as_ref().map(|p| p.path.clone())
    }
    /// SHA-256 of the resource pack in hexadecimal, or "".
    pub fn pack_hash(&self) -> String {
        self.look().pack.as_ref().map_or(String::new(), |p| p.hash.clone())
    }
    /// A file below `assets/`, from the pack or the client.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.look().read(path)
    }
    pub fn model(&self, id: Id) -> Arc<Model> {
        self.look().model(id).clone()
    }
    /// The tile of a texture such as "minecraft:block/stone", with an optional tint.
    pub fn texture(&self, name: &str, tint: Option<[u8; 3]>) -> u16 {
        self.look().texture(name, tint)
    }
    /// Tiles made so far. They never change within a generation, and the count only grows.
    pub fn tile_count(&self) -> usize {
        self.look().tile_count()
    }
    /// RGBA pixels of a tile, `TILE` by `TILE`.
    pub fn tile(&self, index: u16) -> Arc<Vec<u8>> {
        self.look().tile(index)
    }
    /// Whether textures are missing because all tiles are taken.
    pub fn full(&self) -> bool {
        self.look().full()
    }
    /// A picture of the block as an item, `size` pixels square.
    pub fn icon(&self, id: Id, size: u32) -> Arc<Picture> {
        self.look().icon(id, size)
    }
}
