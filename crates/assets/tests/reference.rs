//! Every block state and icon against what the C++ program made of them. The files in
//! `data` hold sums over its models, its icons in 4 by 4 pixels and the light on a small scene.

mod sums;

use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;
use strata_assets::*;
use strata_core::block::{Props, registry, state};
use strata_core::{Area, Id, Pos, block};
use sums::Sums;

/// The assets with a client, when this computer has one.
fn client() -> Option<Arc<Assets>> {
    let assets = Assets::open();
    if !assets.has_client() {
        println!("Skipped: no Minecraft client on this computer");
        return None;
    }
    Some(assets)
}
fn states(name: &str) -> Vec<Id> {
    let mut all = vec![Props::new()];
    for (key, values) in &registry()[name] {
        let with = |p: &Props| {
            values
                .iter()
                .map(|v| (key.clone(), v.clone()))
                .map(|kv| {
                    let mut p = p.clone();
                    p.extend([kv]);
                    p
                })
                .collect::<Vec<_>>()
        };
        all = all.iter().flat_map(with).collect();
    }
    all.iter().map(|p| block(&state(name, p))).collect()
}
/// Compare all states with one column of the reference. `changed` names the blocks that
/// are drawn differently on purpose.
fn compare(assets: &Assets, column: usize, changed: impl Fn(&str) -> bool + Sync) {
    let look = assets.look();
    let lines: Vec<&str> = include_str!("data/models.tsv").lines().collect();
    assert_eq!(lines.len(), registry().len());
    let rows: Vec<Vec<&str>> = lines.iter().map(|l| l.split('\t').collect()).collect();
    let wrong: Vec<String> = rows
        .par_iter()
        .filter(|row| !changed(row[0]))
        .filter_map(|row| {
            let old: Vec<&str> = row[column].split(' ').collect();
            let mut new = Sums::default();
            for id in states(row[0]) {
                let name = |t: u16| look.tile_name(t).map(|(n, tint)| (n.to_owned(), tint)).unwrap();
                new.add(look.model(id), name);
            }
            let sum: f64 = old[1].parse().unwrap();
            let same = old[0] == new.faces.to_string()
                && (sum - new.sum).abs() < 0.02 + sum.abs() * 1e-6
                && old[2] == format!("{:x}", new.textures);
            (!same).then(|| format!("{}: {new}, was {}", row[0], row[column]))
        })
        .collect();
    assert!(wrong.is_empty(), "{} blocks differ: {:#?}", wrong.len(), &wrong[..wrong.len().min(10)]);
}
/// Potted saplings and tulips were a full cube, since the bare plants have no shape.
fn potted(name: &str) -> bool {
    name.starts_with("potted_") && (name.ends_with("_sapling") || name.ends_with("_tulip"))
}
/// The skins of chests were upside down and the halves of large ones changed places.
fn chest(name: &str) -> bool {
    name.ends_with("chest")
}
/// Heads, statues, pots and the like were cubes in the color of their name.
fn cube(name: &str) -> bool {
    let ends = ["_head", "_skull", "golem_statue", "shulker_box"];
    (name != "piston_head" && ends.iter().any(|e| name.ends_with(e)))
        || matches!(name, "decorated_pot" | "conduit" | "end_portal" | "end_gateway" | "bubble_column")
        || matches!(name, "barrier" | "light" | "structure_void")
}
fn other(name: &str) -> bool {
    // Technical air was a cube. Glow lichen under water gave light without growing, and
    // trial spawners too little while they give out rewards.
    chest(name) || cube(name) || matches!(name, "cave_air" | "void_air" | "glow_lichen" | "trial_spawner")
}

#[test]
fn models_from_the_client() {
    let Some(assets) = client().filter(|a| a.version() == "26.3") else { return };
    // Bells and books were missing, and unknown blocks do without their particle texture.
    let bare =
        |n: &str| matches!(n, "bell" | "lectern" | "enchanting_table" | "moving_piston" | "pitcher_crop");
    // These had the color of grass, and redstone the same color with and without power.
    let grassy = |n: &str| {
        matches!(n, "cherry_leaves" | "pale_oak_leaves" | "leaf_litter" | "lily_pad" | "redstone_wire")
            || matches!(n, "bamboo" | "bamboo_sapling" | "stonecutter")
            || n.ends_with("_stem") && (n.contains("melon") || n.contains("pumpkin"))
            || n.ends_with("_cauldron")
    };
    // Turned hanging signs had their chains out of place.
    let chains = |n: &str| n.ends_with("_hanging_sign") && !n.ends_with("_wall_hanging_sign");
    compare(&assets, 1, |n| other(n) || bare(n) || grassy(n) || chains(n));
    assert!(!assets.full());
}
#[test]
fn models_without_a_client() {
    compare(&Assets::without_client(), 2, |n| other(n) || potted(n));
}
#[test]
fn icons_without_a_client() {
    let old = decode(include_bytes!("data/icons.png")).unwrap();
    let look = Assets::without_client().look();
    let wrong: Vec<_> = catalog()
        .par_iter()
        .enumerate()
        .filter(|(_, id)| {
            let name = id.short();
            // The pole of a banner was in front of its cloth.
            !chest(name) && !cube(name) && !potted(name) && !name.ends_with("_banner")
        })
        .filter_map(|(i, id)| {
            let icon = look.icon(*id, 96);
            let mut worst = 0;
            for (x, y) in (0..16).map(|k| (k % 4, k / 4)) {
                let at = ((i / 64 * 4 + y) * 256 + i % 64 * 4 + x) * 4;
                let (was, now) = (&old.rgba[at..at + 4], sums::average(&icon.rgba, 96, x, y));
                worst = worst.max(was[3].abs_diff(now[3]));
                // Gray marks names that only have a color of their own.
                if was[..3] != [128; 3] && was[3] > 20 {
                    worst = (0..3).map(|k| was[k].abs_diff(now[k])).fold(worst, u8::max);
                }
            }
            (worst > 14).then(|| (id.short(), worst))
        })
        .collect();
    assert!(wrong.is_empty(), "{} icons differ: {:?}", wrong.len(), &wrong[..wrong.len().min(20)]);
}
#[test]
fn light_on_a_small_scene() {
    let look = Assets::without_client().look();
    let names = [
        "stone",
        "glass",
        "oak_stairs[facing=east]",
        "oak_stairs[facing=west,half=top]",
        "oak_slab",
        "glowstone",
        "oak_leaves",
        "water",
        "red_stained_glass",
        "oak_fence[east=true]",
        "stone",
        "bricks",
        "ice",
        "oak_stairs[facing=south,shape=inner_left]",
    ];
    let mut seed = 7u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        seed >> 16
    };
    let area = Area::new(Pos::ZERO, Pos::new(7, 5, 7));
    let cells: HashMap<Pos, Id> =
        area.cells().filter_map(|p| names.get(random() as usize % 28).map(|n| (p, block(n)))).collect();
    let read = |p: Pos| cells.get(&p).copied().unwrap_or(Id::AIR);
    let mut old = include_bytes!("data/shades.bin").chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]));
    for (p, id) in area.cells().map(|p| (p, read(p))).filter(|(_, id)| !id.is_air()) {
        shade::faces(&look, p, id, look.model(id), p.x % 2 == 1, read, |face, shades| {
            for shade in shades {
                let was = f32::from(old.next().expect("no more faces than before")) / 10000.0;
                assert!((shade - was).abs() < 2e-4, "{p} {id:?} {face:?}: {shades:?}, was {was}");
            }
        });
    }
    assert_eq!(old.count(), 0, "every face is still there");
}

#[test]
fn turned_hanging_signs() {
    let Some(assets) = client() else { return };
    // The chains of every fourth direction turn around several axes. They still have to
    // be the chains of another direction, turned with the board.
    let corners = |rotation: u32, back: f32| {
        let m = assets.model(block(&format!("oak_hanging_sign[rotation={rotation}]")));
        let turn = geometry::turn(1, back * 22.5);
        let mut all: Vec<_> = m
            .faces
            .iter()
            .flat_map(|f| f.p)
            .map(|p| (turn * (p - 0.5) * 1000.0).round().as_ivec3())
            .collect();
        all.sort_by_key(|p| p.to_array());
        all
    };
    let (one, three) = (corners(1, 1.0), corners(3, 3.0));
    assert_eq!(one.len(), three.len());
    let apart = |a: &strata_core::Pos| three.iter().map(|b| (*a - *b).abs().max_element()).min();
    let worst = one.iter().filter_map(apart).max();
    assert!(worst < Some(5), "corners are {worst:?} thousandths apart");
}

/// Every block of the library can be seen, in the world and as an icon.
fn all_visible(assets: &Assets) {
    let look = assets.look();
    catalog().par_iter().for_each(|id| {
        let m = look.model(*id);
        assert!(!m.faces.is_empty(), "model of {id:?}");
        assert!(m.pick.iter().all(|(lo, hi)| hi.cmpgt(*lo).all()));
        for size in [96, 28] {
            let icon = look.icon(*id, size);
            assert_eq!((icon.width, icon.height, icon.rgba.len()), (size, size, (size * size * 4) as usize));
            let seen = icon.rgba.as_chunks::<4>().0.iter().filter(|c| c[3] > 32).count();
            assert!(seen >= if size == 96 { 100 } else { 8 }, "icon of {id:?}: {seen} pixels at {size}");
        }
    });
    assert!(look.tile_count() < MAX_TILES);
}
#[test]
fn library_from_the_client() {
    if let Some(assets) = client() {
        assert!(!assets.version().is_empty());
        all_visible(&assets);
        assert!(assets.look().list("minecraft/items").contains(&"apple.json".to_owned()));
        assert!(assets.look().image("minecraft/textures/font/ascii.png").is_some());
    }
}
#[test]
fn library_without_a_client() {
    let assets = Assets::without_client();
    assert_eq!((assets.version(), assets.has_client()), ("", false));
    all_visible(&assets);
}
