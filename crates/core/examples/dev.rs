//! What the optional Java checks in tests/ need from Strata. Never installed.
//!   dev states < states.tsv         compares every turn and mirror with Minecraft's own
//!   dev export FOLDER FILE...       writes projects as FOLDER/<file name>.bp and .litematic
//!   dev check FILE...               reads files of the real mods and passes them through every format

use std::io::{BufRead, stdin};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use strata_core::block::{Transform, base, properties, state, transform_state, try_block};
use strata_core::format::{Format, export_bytes, load_bytes, load_file, write_file};
use strata_core::objects::delivery_bounds;
use strata_core::world::same_cell;
use strata_core::{Result, World, fail};

const TURNS: [(Transform, &str); 3] =
    [(Transform::Rotate, "rotate"), (Transform::MirrorX, "mirror X"), (Transform::MirrorZ, "mirror Z")];
const STATES: usize = 35_708;
const BLOCKS: usize = 1_282;

/// Strata mirrors whole buildings. The game's mirror of a single block sometimes keeps the
/// hand of stairs and double chests. Only that swap may differ.
fn swapped_hand(source: &str, expected: &str) -> Option<String> {
    let kind = base(source);
    let key = if kind.ends_with("_stairs") {
        "shape"
    } else if kind == "minecraft:chest" || kind.ends_with("_chest") {
        "type"
    } else {
        return None;
    };
    let hand = properties(source).get(key)?.to_string();
    let other = match (hand.strip_suffix("left"), hand.strip_suffix("right")) {
        (Some(start), _) => format!("{start}right"),
        (_, Some(start)) => format!("{start}left"),
        _ => return None,
    };
    let mut props = properties(expected);
    props.insert(key.into(), other);
    Some(state(expected, &props))
}
fn states() -> Result {
    let (mut states, mut blocks, mut swaps, mut errors) = (0, 0, 0, 0);
    for line in stdin().lock().lines() {
        let line = line?;
        let row: Vec<&str> = line.trim_end().split('\t').collect();
        let [source, turned @ .., default] = row.as_slice() else { fail!("Malformed row {}", states + 1) };
        if turned.len() != 3 {
            fail!("Malformed row {}", states + 1);
        }
        states += 1;
        blocks += usize::from(*default == "1");
        let bare = (*default == "1").then(|| base(source));
        for (input, full) in [(Some(*source), true), (bare, false)] {
            let Some(input) = input else { continue };
            for ((turn, name), expected) in TURNS.into_iter().zip(turned) {
                let got = transform_state(try_block(input)?, turn).resolved().name();
                if got == *expected {
                    continue;
                }
                if full
                    && turn != Transform::Rotate
                    && swapped_hand(input, expected).is_some_and(|s| s == got)
                {
                    swaps += 1;
                    continue;
                }
                errors += 1;
                if errors <= 10 {
                    eprintln!("{name} {input}\n  expected {expected}\n  got      {got}");
                }
            }
        }
    }
    println!(
        "Checked a quarter turn and both mirrors of {states} Java 26.3 states and {blocks} plain blocks. \
         {swaps} deliberate mirror differences, {errors} errors."
    );
    if (states, blocks) != (STATES, BLOCKS) {
        fail!("Incomplete data. Expected {STATES} states and {BLOCKS} blocks.");
    }
    if errors > 0 {
        fail!("{errors} errors");
    }
    Ok(())
}
fn export(folder: &Path, files: &[PathBuf]) -> Result {
    std::fs::create_dir_all(folder)?;
    for file in files {
        let world = load_file(file)?.world;
        for extension in ["bp", "litematic"] {
            let name = file.file_stem().unwrap_or_default();
            let path = folder.join(name).with_extension(extension);
            write_file(&world, &path, delivery_bounds(&world), None)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}
fn same(a: &World, b: &World) -> bool {
    let area = delivery_bounds(a);
    a.count == b.count
        && area == delivery_bounds(b)
        && a.entities == b.entities
        && area.cells().all(|p| same_cell(a, b, p))
}
fn check(files: &[PathBuf]) -> Result {
    for file in files {
        let world = load_file(file)?.world;
        let area = delivery_bounds(&world);
        println!("{}: {} blocks, {} objects, {area:?}", file.display(), world.count, world.entities.len());
        for format in [Format::Strata, Format::Axiom, Format::Litematica] {
            if !same(&world, &load_bytes(&export_bytes(&world, format, area, None)?)?) {
                fail!("{} changes in {format:?}", file.display());
            }
        }
    }
    Ok(())
}
fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let result = match args.split_first() {
        Some((what, [])) if what.as_os_str() == "states" => states(),
        Some((what, [folder, files @ ..])) if what.as_os_str() == "export" => export(folder, files),
        Some((what, files)) if what.as_os_str() == "check" => check(files),
        _ => {
            eprintln!("dev states | dev export FOLDER FILE... | dev check FILE...");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = result {
        eprintln!("{}", e.0);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
