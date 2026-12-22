//! The layer guide and its picture.

use strata_core::{Area, Id, Pos, World, block};
use strata_plan::layers::*;

const DEEP: i32 = -3_000_000;
const HIGH: i32 = 5_000_000;

fn towers() -> World {
    let mut w = World::default();
    let east = block("oak_stairs[facing=east]");
    w.put(Pos::new(-3, DEEP, -4), east).unwrap();
    w.put(Pos::new(-2, DEEP, -4), east).unwrap();
    w.put(Pos::new(-3, DEEP, -3), block("oak_stairs[facing=west]")).unwrap();
    w.put(Pos::new(-3, HIGH, -3), block("bricks")).unwrap();
    w
}
fn sheet(w: &World, area: Area, y: i32) -> (LayerIndex, LayerSheet) {
    let index = LayerIndex::new(w, area).unwrap();
    let sheet = LayerSheet::new(w, area, y, &index);
    (index, sheet)
}

#[test]
fn equal_states_share_a_symbol() {
    let mut w = World::default();
    let stair = block("oak_stairs[half=top]");
    assert_eq!(sheet(&w, w.bounds(), 0), (LayerIndex::default(), LayerSheet::default()));
    w.put(Pos::ZERO, stair).unwrap();
    w.put(Pos::X, stair.resolved()).unwrap();
    let (index, layer) = sheet(&w, w.bounds(), 0);
    assert_eq!(layer.types, [(stair.resolved(), 2)]);
    let state = "minecraft:oak_stairs[facing=north,half=top,shape=straight,waterlogged=false]";
    assert_eq!(layer_state(stair), state);
    // On the sheets of a work package.
    assert_eq!(layer_label(block("strata:remove_block")), "Remove existing block");
    assert_eq!(
        layer.key(&index),
        [(
            "A".into(),
            "oak_stairs[facing=north, half=top, shape=straight, waterlogged=false]".into(),
            "2".into()
        )]
    );
    assert_eq!(index.heading(&layer), "1 of 1    ·    2 blocks");
}
#[test]
fn levels_and_cells() {
    let mut w = towers();
    let (east, west) =
        (block("oak_stairs[facing=east]").resolved(), block("oak_stairs[facing=west]").resolved());
    let (index, first) = sheet(&w, w.bounds(), DEEP);
    assert_eq!(index.levels, [DEEP, HIGH]);
    assert_eq!((index.start(HIGH), index.start(0)), (Some(HIGH), Some(DEEP)));
    assert_eq!((index.symbol(east), index.symbol(west), index.symbol(block("bricks"))), (0, 2, 1));
    let read = [(-3, -4), (-3, -3), (-2, -3), (1, 1)].map(|(x, z)| first.at(x, z));
    assert_eq!(read, [east, west, Id::AIR, Id::AIR]);
    assert_eq!((first.count, &first.types[..]), (3, &[(east, 2), (west, 1)][..]));
    assert!(LayerSheet::new(&w, w.bounds(), 0, &index).cells.is_empty());
    assert_eq!(LayerSheet::new(&w, w.bounds(), 0, &index).note(None), "No blocks in this area");
    assert!(
        first.tooltip(-3, -3).unwrap().starts_with("-3, -3000000, -3\nminecraft:oak_stairs[facing=west,")
    );

    let mut last = LayerSheet::new(&w, w.bounds(), HIGH, &index);
    assert_eq!((last.area.size(), last.at(-3, -3)), (first.area.size(), block("bricks")));
    last.show_below(&w, true);
    assert!(last.below_at(-3, -4).is_air(), "the next level down is far away");
    w.put(Pos::new(-3, HIGH - 1, -4), east).unwrap();
    last.show_below(&w, true);
    assert_eq!((last.below_at(-3, -4), last.at(-3, -4)), (east, Id::AIR));
    assert_eq!((last.count, last.types.len()), (1, 1), "never counted");
    assert!(last.tooltip(-3, -4).unwrap().starts_with("Below  ·  -3, 4999999, -4\n"));
    last.show_below(&w, false);
    assert!(last.below.is_empty());

    let slice = Area::new(Pos::new(-3, DEEP, -4), Pos::new(-3, DEEP, -3));
    let (index, part) = sheet(&w, slice, DEEP);
    assert_eq!((index.levels.len(), part.count), (1, 2));
}
#[test]
fn wide_projects() {
    let mut w = towers();
    w.put(Pos::new(29_999_999, HIGH, -3), block("bricks")).unwrap();
    let (index, sparse) = sheet(&w, w.bounds(), HIGH);
    assert_eq!((sparse.cells.len(), sparse.count, sparse.note(None).as_str()), (0, 2, TOO_LARGE));
    assert_eq!(layer_png(&sparse, &index, "Sparse").unwrap_err().0, TOO_LARGE);
    let local = LayerSheet::new(&w, w.bounds(), DEEP, &index);
    assert!(local.cropped && local.at(-3, -4) == block("oak_stairs[facing=east]").resolved());
    assert!(
        local.note(None).starts_with("X  -3 to -2    ·    Z  -4 to -3   Layer bounds only. Click a cell")
    );

    let mut tall = World::default();
    (0..8193).for_each(|y| tall.put(Pos::new(0, y, 0), block("stone")).unwrap());
    let error = LayerIndex::new(&tall, tall.bounds()).unwrap_err();
    assert_eq!(error.0, "Choose a region with at most 8,192 occupied levels.");
}
#[test]
fn symbols_colors_and_axes() {
    assert_eq!([0, 25, 26, 51, 52, 701, 702].map(letters), ["A", "Z", "AA", "AZ", "BA", "ZZ", "AAA"]);
    // From Qt: QColor::fromHsv((hue + 7g) % 360, 65 + g % 3 * 35, 170 + g % 4 * 22).
    assert_eq!((color(0), color(11)), ([0x87, 0xd9, 0xbf], [0xa5, 0xbb, 0xb2]));
    assert_eq!(color(12), [117, 192, 176]);
    assert_eq!(dimmed([255, 0, 29]), [88, 0, 10]);
    let labels = |lo, size, space, cell| axis_labels(lo, size, space, cell).collect::<Vec<_>>();
    assert_eq!(labels(-3, 12, 26, 6), [3, 8], "every fifth world coordinate");
    assert_eq!(labels(3, 4, 40, 1), [0], "shorter than one step");
    assert_eq!(label_space(Area::new(Pos::new(-120, 0, 0), Pos::new(7, 0, 0))), 33);
}
#[test]
fn pictures() {
    let w = towers();
    let (index, mut layer) = sheet(&w, w.bounds(), DEEP);
    assert_eq!(
        (layer.fit(980, 670), layer.fit(120, 90), layer.file_name()),
        (48, 3, "layer-Y-3000000.png".into())
    );
    let read = |bytes: Vec<u8>| {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        (info.width as usize, info.height as usize, pixels)
    };
    let (width, height, pixels) = read(layer_png(&layer, &index, "Guide 名前").unwrap());
    let pixel = |x: usize, y: usize| <[u8; 3]>::try_from(&pixels[(y * width + x) * 3..][..3]).unwrap();
    // Two cells of 30 are narrower than a heading, so the map is centered in 310.
    assert_eq!((width, height), (310 + 415, 86 + 52 + 60 + 32));
    let (x, y) = (68 + 72, 86 + 52);
    assert_eq!((pixel(x + 3, y + 3), pixel(x + 3, y + 33)), (color(0), color(2)));
    assert_eq!((pixel(x + 33, y + 33), pixel(1, 1)), (GRID, BACKGROUND));
    assert!((0..25).any(|i| pixel(x + 8 + i % 14, y + 15) != color(0)), "a letter on the cell");

    layer.show_below(&w, true);
    assert_eq!(read(layer_png(&layer, &index, "Guide").unwrap()).1, height + 19);

    let mut wide = World::default();
    wide.put(Pos::ZERO, block("stone")).unwrap();
    wide.put(Pos::new(300, 0, 0), block("stone")).unwrap();
    let (index, layer) = sheet(&wide, wide.bounds(), 0);
    assert_eq!(
        layer_png(&layer, &index, "").unwrap_err().0,
        "The full layer would make the cell labels unreadable. Select a smaller area to save a PNG."
    );
}
#[test]
fn the_cottage_roof() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/Gabled Cottage.strata");
    let w = strata_core::format::load_file(&file).unwrap().world;
    let (index, mut roof) = sheet(&w, w.bounds(), 5);
    assert_eq!((index.levels.len(), roof.count), (9, 18));
    roof.show_below(&w, true);
    assert_eq!((roof.below_at(3, 3), roof.below_at(0, 0)), (block("stone_bricks"), Id::AIR));
    assert!(layer_png(&roof, &index, &w.title).is_ok());
    let all: i64 = index.levels.iter().map(|y| LayerSheet::new(&w, w.bounds(), *y, &index).count).sum();
    assert_eq!(all, 273);
}
