//! Reading clients and resource packs, with small ones made here.

use glam::{Vec2, Vec3, vec3};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use strata_assets::*;
use strata_core::{block, collision};
use tempfile::TempDir;

fn png(side: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, side, side);
    e.set_color(png::ColorType::Rgba);
    e.write_header().unwrap().write_image_data(&rgba.repeat((side * side) as usize)).unwrap();
    out
}
fn zip(path: &Path, files: &[(&str, &[u8])]) -> PathBuf {
    let mut z = zip::ZipWriter::new(File::create(path).unwrap());
    for (name, bytes) in files {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
    path.to_owned()
}
const ABOUT: &str = r#"{"id":"26.3","world_version":5023}"#;
const CUBE: &str = r##"{"textures":{"particle":"#all"},"elements":[{"from":[0,0,0],"to":[16,16,16],"faces":{
    "down":{"texture":"#all","cullface":"down"},"up":{"texture":"#all","cullface":"up"},
    "north":{"texture":"#all","cullface":"north"},"south":{"texture":"#all","cullface":"south"},
    "west":{"texture":"#all","cullface":"west"},"east":{"texture":"#all","cullface":"east"}}}]}"##;
/// A client with a cube and the files given, each below `assets/minecraft/`.
fn client(temp: &TempDir, files: &[(&str, &str)]) -> Arc<Assets> {
    let names: Vec<String> = files.iter().map(|(n, _)| format!("assets/minecraft/{n}")).collect();
    let red = png(16, [200, 0, 0, 255]);
    let mut all: Vec<(&str, &[u8])> = vec![
        ("version.json", ABOUT.as_bytes()),
        ("assets/minecraft/models/block/cube.json", CUBE.as_bytes()),
        ("assets/minecraft/blockstates/stone.json", br#"{"variants":{"":{"model":"block/stone"}}}"#),
        (
            "assets/minecraft/models/block/stone.json",
            br#"{"parent":"minecraft:block/cube","textures":{"all":"minecraft:block/stone"}}"#,
        ),
        ("assets/minecraft/textures/block/stone.png", &red),
    ];
    all.extend(names.iter().zip(files).map(|(n, (_, text))| (n.as_str(), text.as_bytes())));
    Assets::open_client(&zip(&temp.path().join("client.jar"), &all)).unwrap()
}
/// The model of a block with one blockstate file and one model file.
fn model(state: &str, blockstate: &str, model: &str) -> (Arc<Look>, Arc<Model>) {
    let temp = TempDir::new().unwrap();
    let name = format!("blockstates/{}.json", block(state).short());
    let look = client(&temp, &[(&name, blockstate), ("models/block/one.json", model)]).look();
    let model = look.model(block(state)).clone();
    (look, model)
}
const ONE: &str = r#"{"variants":{"":{"model":"block/one"}}}"#;

#[test]
fn a_cube() {
    let temp = TempDir::new().unwrap();
    let assets = client(&temp, &[]);
    assert_eq!((assets.version(), assets.has_client(), assets.ready()), ("26.3", true, true));
    let m = assets.model(block("stone"));
    assert!(m.solid && !m.glass && !m.bright && m.pick.is_empty());
    assert_eq!(m.faces.iter().map(|f| f.cull).collect::<Vec<_>>(), (0..6).map(Some).collect::<Vec<_>>());
    let up = m.faces[2];
    assert_eq!(up.p, [vec3(0., 1., 0.), vec3(1., 1., 0.), vec3(1., 1., 1.), vec3(0., 1., 1.)]);
    assert_eq!(up.uv, [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y]);
    assert_eq!(assets.tile_count(), 1, "all sides share one tile");
    assert_eq!(assets.tile(up.texture)[..4], [200, 0, 0, 255]);
    assert_eq!(assets.read("minecraft/models/block/cube.json").as_deref(), Some(CUBE.as_bytes()));
    assert_eq!(assets.read("assets/minecraft/models/block/cube.json").as_deref(), Some(CUBE.as_bytes()));
    assert_eq!(assets.read("../version.json"), None);
}
#[test]
fn choosing_variants() {
    let cube = |name: &str, texture: &str| {
        (
            format!("models/block/{name}.json"),
            format!(r#"{{"parent":"block/cube","textures":{{"all":"block/{texture}"}}}}"#),
        )
    };
    let models = [cube("a", "a"), cube("b", "b"), cube("c", "c")];
    let blocks = [
        // The first in alphabetical order that fits, and of several the first.
        (
            "blockstates/oak_log.json",
            r#"{"variants":{"axis=y":[{"model":"block/b"},{"model":"block/c"}],"axis=x":{"model":"block/a"}}}"#,
        ),
        // Nothing fits: the first of all.
        (
            "blockstates/oak_slab.json",
            r#"{"variants":{"type=left":{"model":"block/b"},"type=another":{"model":"block/a"}}}"#,
        ),
        (
            "blockstates/oak_fence.json",
            r#"{"multipart":[{"apply":{"model":"block/a"}},
            {"when":{"north":"true"},"apply":{"model":"block/b"}},{"when":{"south":true},"apply":{"model":"block/b"}},
            {"when":{"OR":[{"east":"true|maybe"},{"AND":[{"west":"true"},{"south":"true"}]}]},"apply":[{"model":"block/c"}]}]}"#,
        ),
    ];
    let files: Vec<_> = models.iter().map(|(n, t)| (n.as_str(), t.as_str())).chain(blocks).collect();
    let temp = TempDir::new().unwrap();
    let look = client(&temp, &files).look();
    let used = |state: &str| -> String {
        let sides = look.model(block(state)).faces.iter().step_by(6);
        sides.map(|f| look.tile_name(f.texture).unwrap().0.trim_start_matches("minecraft:block/")).collect()
    };
    assert_eq!((used("oak_log"), used("oak_log[axis=x]")), ("b".into(), "a".into()));
    assert_eq!(used("oak_slab"), "a");
    for (state, parts) in [
        ("", "a"),
        ("[north=true]", "ab"),
        ("[south=true]", "ab"),
        ("[east=true]", "ac"),
        ("[west=true]", "a"),
        ("[south=true,west=true]", "abc"),
        ("[north=true,east=true]", "abc"),
    ] {
        assert_eq!(used(&format!("oak_fence{state}")), parts, "{state}");
    }
}
#[test]
fn turned_models_and_textures() {
    // A plate on the floor in front, turned a quarter to the east with its picture on it.
    let plate = r##"{"textures":{"a":"#b","b":{"sprite":"minecraft:block/pane","force_translucent":true},"bare":"block/ore"},
        "elements":[{"from":[0,0,0],"to":[16,2,8],"faces":{
            "north":{"texture":"#a","cullface":"north","uv":[0,4,8,16]},
            "up":{"texture":"bare","rotation":90,"tintindex":0}}}]}"##;
    let (look, m) = model("oak_leaves", r#"{"variants":{"":{"model":"block/one","y":90}}}"#, plate);
    assert!(m.glass && !m.solid);
    let [up, north] = [&m.faces[0], &m.faces[1]];
    assert_eq!((north.normal, north.cull), (Vec3::X, Some(0)), "the cull side turns along");
    assert_eq!(north.p[0], vec3(1.0, 0.125, 1.0));
    assert_eq!(north.uv, [vec2(0., 0.25), vec2(0.5, 0.25), vec2(0.5, 1.), vec2(0., 1.)]);
    assert_eq!(look.tile_name(north.texture).unwrap(), ("minecraft:block/pane", None));
    assert_eq!((up.normal, up.cull), (Vec3::Y, None));
    assert_eq!(look.tile_name(up.texture).unwrap(), ("minecraft:block/ore", Some([0x78, 0xba, 0x47])));
    // Without a UV the picture follows the box. A turn by 90 moves every corner on by one.
    assert_eq!(up.uv, [vec2(0., 0.5), vec2(0., 0.), vec2(1., 0.), vec2(1., 0.5)]);
    assert_eq!(m.pick, [(vec3(0.5, 0.0, 0.0), vec3(1.0, 0.125, 1.0))]);
}
fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}
#[test]
fn turned_elements() {
    let cross = r##"{"textures":{"c":"block/poppy"},"elements":[{"from":[0.8,0,8],"to":[15.2,16,8],
        "rotation":{"origin":[8,8,8],"axis":"y","angle":45,"rescale":true},
        "faces":{"north":{"texture":"#c","cullface":"north"}}}]}"##;
    let (_, m) = model("poppy", ONE, cross);
    let half = 0.45 * std::f32::consts::FRAC_1_SQRT_2;
    let corner = m.faces[0].p[0];
    assert!(corner.abs_diff_eq(vec3(0.5 + half, 1.0, 0.5 - half), 1e-5), "not stretched: {corner}");
    assert_eq!(m.faces[0].cull, None, "a slanted side hides nothing");
    assert!(m.pick[0].1.x - m.pick[0].0.x > 0.6);
    // Newer models turn around several axes at once, X first.
    let chain = |rotation: &str| {
        format!(
            r##"{{"elements":[{{"from":[6,0,6],"to":[10,16,10],"rotation":{{"origin":[8,8,8],{rotation}}},"faces":{{"up":{{"texture":"a"}}}}}}]}}"##
        )
    };
    let normal = |rotation: &str| model("poppy", ONE, &chain(rotation)).1.faces[0].normal;
    assert!(normal(r#""x":90,"y":90,"z":0"#).abs_diff_eq(Vec3::X, 1e-6));
    assert!(normal(r#""x":0,"y":90,"z":90"#).abs_diff_eq(Vec3::NEG_X, 1e-6));
    // A flat decal can still be aimed at, and parts outside the cell do not count.
    let flat = r#"{"elements":[{"from":[-4,0.25,4],"to":[8,0.25,12],"faces":{"up":{"texture":"a"}}}]}"#;
    let (_, m) = model("vine", ONE, flat);
    let (lo, hi) = m.pick[0];
    assert_eq!((lo.x, hi.x, lo.y), (0.0, 0.5, 0.0));
    assert!((hi.y - 0.046875).abs() < 1e-4);
    let many = format!(
        r#"{{"elements":[{}]}}"#,
        vec![r#"{"from":[0,0,0],"to":[1,1,1],"faces":{"up":{"texture":"a"}}}"#; 65].join(",")
    );
    assert!(model("vine", ONE, &many).1.pick.is_empty(), "too many parts to aim at");
}
/// The client has no color for some faces that ask for one.
#[test]
fn colors_of_plants_and_water() {
    let side = r#"{"elements":[{"from":[0,0,0],"to":[8,8,8],"faces":{"up":{"texture":"a","tintindex":0}}}]}"#;
    let tint = |name: &str| {
        let (look, m) = model(name, ONE, side);
        look.tile_name(m.faces[0].texture).unwrap().1
    };
    for name in ["cherry_leaves", "pale_oak_leaves", "bamboo", "stonecutter", "powder_snow_cauldron"] {
        assert_eq!(tint(name), None, "{name}");
    }
    assert_eq!(tint("water_cauldron"), Some([0x42, 0x9b, 0xf4]));
    assert_eq!(tint("short_grass"), Some([0x94, 0xd5, 0x55]));
    assert_eq!(tint("spruce_leaves"), Some([0x6c, 0xa4, 0x87]));
    assert_eq!(tint("leaf_litter"), Some([0x5c, 0x3c, 0x32]));
    assert_eq!((tint("melon_stem"), tint("melon_stem[age=7]")), (Some([0, 255, 0]), Some([224, 199, 28])));
    let [off, on] = ["redstone_wire", "redstone_wire[power=15]"].map(tint);
    assert_eq!((off, on), (Some([76, 0, 0]), Some([255, 50, 0])));
}
#[test]
fn books_and_bells() {
    let side = r#"{"elements":[{"from":[0,0,0],"to":[8,8,8],"faces":{"up":{"texture":"a"}}}]}"#;
    let faces = |name: &str| model(name, ONE, side).1.faces.len();
    assert_eq!((faces("lectern"), faces("lectern[has_book=true]")), (1, 1 + 5 * 6));
    assert_eq!((faces("bell"), faces("enchanting_table")), (1 + 2 * 6, 1 + 5 * 6));
}
#[test]
fn broken_files_become_stand_ins() {
    let boxes = |m: &Model| m.faces.len() / 6;
    for (blockstate, one) in [
        ("not json", "{}"),
        ("[]", "{}"),
        (r#"{"variants":[1]}"#, "{}"),
        (r#"{"variants":{"":[]},"multipart":{"a":1}}"#, "{}"),
        (ONE, r#"{"parent":"block/one"}"#),
        (ONE, r#"{"elements":{"from":1}}"#),
        (ONE, r#"{"elements":[1,{"from":"x","to":[1,2],"faces":[]}]}"#),
    ] {
        let (_, m) = model("oak_slab[type=top]", blockstate, one);
        assert_eq!(boxes(&m), 1, "{blockstate} {one}");
        let shape = collision::collision(block("oak_slab[type=top]"))[0];
        assert_eq!((m.faces[3].p[0].y, m.faces[2].p[0].y), (shape.lo.y, shape.hi.y));
        assert_eq!((m.faces[3].cull, m.faces[2].cull), (None, Some(2)), "only the cell border can be hidden");
    }
    // Loops of textures and faces with nonsense in them.
    let odd = r##"{"textures":{"a":"#b","b":"#a"},"elements":[{"from":[0,0,0],"to":[16,16,1e300],
        "rotation":{"axis":"q","angle":"x"},"faces":{"up":{"texture":"#a","uv":[0,"x"],"rotation":-91},"down":5}}]}"##;
    let (look, m) = model("bricks", ONE, odd);
    assert_eq!(m.faces.len(), 2);
    assert!(m.faces.iter().flat_map(|f| f.p).all(|p| p.is_finite()));
    assert_eq!(look.icon(block("bricks"), 32).width, 32);
}
#[test]
fn blocks_from_mods() {
    let temp = TempDir::new().unwrap();
    let assets = client(&temp, &[("blockstates/oak_stairs.json", ONE), ("models/block/one.json", CUBE)]);
    assert_eq!(assets.model(block("oak_stairs")).faces.len(), 6);
    let look = assets.look();
    let mine = look.model(block("some_mod:oak_stairs[facing=west]"));
    assert_eq!(look.tile_name(mine.faces[0].texture).unwrap().0, "some_mod:block/oak_stairs");
    assert!(mine.solid && mine.emission == 0);
    let pack = zip(
        &temp.path().join("mod.zip"),
        &[
            ("pack.mcmeta", b"{}"),
            (
                "assets/some_mod/blockstates/lamp.json",
                br#"{"variants":{"":{"model":"some_mod:block/lamp"}}}"#,
            ),
            (
                "assets/some_mod/models/block/lamp.json",
                br#"{"parent":"block/cube","textures":{"all":"some_mod:block/lamp"}}"#,
            ),
            ("assets/some_mod/textures/block/lamp.png", &png(16, [1, 2, 3, 255])),
        ],
    );
    assets.set_pack(Some(&pack)).unwrap();
    let lamp = assets.model(block("some_mod:lamp[lit=true]"));
    assert_eq!(assets.tile(lamp.faces[0].texture)[..4], [1, 2, 3, 255]);
}
#[test]
fn resource_packs() {
    let temp = TempDir::new().unwrap();
    let assets = client(&temp, &[]);
    let stone = block("stone");
    let pixel = |a: &Assets| a.tile(a.model(stone).faces[0].texture)[..4].to_vec();
    assert_eq!(assets.look().made_icon(stone, 32), None);
    let before = assets.icon(stone, 32);
    assert_eq!(assets.look().made_icon(stone, 32), Some(before.clone()));
    assert_eq!(pixel(&assets), [200, 0, 0, 255]);
    assert_eq!((assets.generation(), assets.pack_hash().as_str(), assets.pack_path()), (0, "", None));

    let old = assets.look();
    let clear = png(128, [0, 90, 0, 0]);
    let texture = "assets/minecraft/textures/block/stone.png";
    let big = vec![b' '; 8_000_001];
    let good = zip(
        &temp.path().join("good.zip"),
        &[
            ("pack.mcmeta", b"not even json"),
            (texture, &clear),
            ("assets/minecraft/models/block/cube.json", &big),
        ],
    );
    assets.set_pack(Some(&good)).unwrap();
    assert_eq!((pixel(&assets), assets.generation()), (vec![0, 90, 0, 0], 1));
    assert_eq!(assets.model(stone).faces.len(), 6, "a file too large to be true is ignored");
    assert!(assets.icon(stone, 32).rgba.iter().all(|b| *b == 0), "holes stay holes");
    assert_eq!(pixel_of(&old, stone), [200, 0, 0, 255], "work under way keeps its look");
    let hash = assets.pack_hash();
    assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    assert_eq!(assets.pack_path(), Some(good.clone()));

    // On an error the old pack stays.
    let bare = zip(&temp.path().join("bare.zip"), &[(texture, &clear)]);
    let text = temp.path().join("text.zip");
    std::fs::write(&text, "no archive").unwrap();
    let wrong = "Choose a resource pack ZIP with pack.mcmeta at its root.";
    for (path, error) in
        [(bare, wrong), (text, wrong), (temp.path().join("none.zip"), "Cannot read the resource pack.")]
    {
        assert_eq!(assets.set_pack(Some(&path)).unwrap_err().0, error);
        assert_eq!((assets.generation(), assets.pack_hash()), (1, hash.clone()));
    }
    assets.set_pack(None).unwrap();
    assert_eq!(
        (pixel(&assets), assets.generation(), assets.pack_hash()),
        (vec![200, 0, 0, 255], 2, String::new())
    );
    assert_eq!(assets.icon(stone, 32), before);
    assets.set_pack(Some(&good)).unwrap();
    assets.set_pack(Some(Path::new(""))).unwrap();
    assert_eq!(assets.pack_path(), None);
}
fn pixel_of(look: &Look, id: strata_core::Id) -> Vec<u8> {
    look.tile(look.model(id).faces[0].texture)[..4].to_vec()
}
#[test]
fn files_that_are_no_client() {
    let temp = TempDir::new().unwrap();
    let jar =
        zip(&temp.path().join("server.jar"), &[("version.json", ABOUT.as_bytes()), ("data/a.txt", b"")]);
    assert!(Assets::open_client(&jar).is_err());
    assert!(Assets::open_client(&temp.path().join("missing.jar")).is_err());
}
#[test]
fn many_threads() {
    let assets = Assets::without_client();
    let blocks = catalog();
    // Every thread asks for everything, in its own order, while packs come and go.
    let results: Vec<Vec<Arc<Model>>> = (0..8usize)
        .into_par_iter()
        .map(|n| {
            let look = assets.look();
            if n == 7 {
                for _ in 0..20 {
                    assets.set_pack(None).unwrap();
                    assets.icon(blocks[0], 16);
                }
            }
            let mut models: Vec<_> = (0..blocks.len())
                .map(|i| (i * 7 + n * 131) % blocks.len())
                .map(|i| (i, look.model(blocks[i]).clone()))
                .collect();
            let icons = blocks[..60].iter().map(|id| look.icon(*id, 20)).collect::<Vec<_>>();
            assert!(icons.iter().zip(blocks).all(|(a, id)| Arc::ptr_eq(a, &look.icon(*id, 20))));
            assert!(look.tile_count() > 0);
            models.sort_by_key(|(i, _)| *i);
            models.into_iter().map(|(_, m)| m).collect()
        })
        .collect();
    let same = results.iter().filter(|r| Arc::ptr_eq(&r[0], &results[0][0])).collect::<Vec<_>>();
    assert!(
        same.iter().all(|r| r.iter().zip(&results[0]).all(|(a, b)| Arc::ptr_eq(a, b))),
        "each is made once"
    );
    assert_eq!(assets.generation(), 20);
}
#[test]
fn tiles_run_out() {
    let look = Assets::without_client().look();
    let indexes: BTreeSet<u16> =
        (0..MAX_TILES).into_par_iter().map(|i| look.texture(&format!("block/t{i}"), None)).collect();
    assert_eq!((indexes.len(), look.tile_count(), look.full()), (MAX_TILES, MAX_TILES, false));
    assert_eq!(look.texture("minecraft:block/t5", Some([255; 3])), look.texture("block/t5", None));
    assert!(!look.full());
    assert_eq!(look.texture("block/one_more", None), 0);
    assert!(look.full() && look.tile_count() == MAX_TILES);
    assert_eq!(look.tile(u16::MAX).len(), TILE * TILE * 4);
}
