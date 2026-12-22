//! Random and damaged data: a form either refuses it or changes only what was edited.

use std::sync::Arc;
use strata_core::objects::{editable_tile, storage_capacity};
use strata_core::{DIRS, Pos, Tag, World, block};
use strata_details::blocks::{BannerLayer, BlockForm, DYES, INKS, PATTERNS, SignLine};
use strata_details::furniture::{Faces, Kind, ObjectForm, PAINTINGS, Placement, Shown, create};
use strata_details::inspect::{BlockEdit, ObjectEdit, object_label};
use strata_details::{changes::changed_details, furniture, handoff};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
    fn number(&mut self) -> f64 {
        let odd = [f64::NAN, f64::INFINITY, -0.0, 3e7, -3e7 - 1.0, 1e300, 0.1, 361.0, -45.0];
        if self.chance(15) { self.of(&odd) } else { self.below(4000) as f64 / 16.0 - 100.0 }
    }
    /// Anything that a file may hold.
    fn tag(&mut self, depth: usize) -> Tag {
        match self.below(if depth == 0 { 9 } else { 13 }) {
            0 => Tag::Byte(self.next() as i8),
            1 => Tag::Short(self.next() as i16),
            2 => Tag::Int(self.next() as i32 - 5),
            3 => Tag::Long(self.next() as i64),
            4 => Tag::Float(self.number() as f32),
            5 => Tag::Double(self.number()),
            6 => Tag::Ints((0..self.below(6)).map(|_| self.next() as i32).collect()),
            7 | 8 => {
                Tag::Text(self.of(&["", " ", "minecraft:stone", "air", "ä\n[x=1]", "{\"text\":\"\"}"]).into())
            }
            9 | 10 => {
                let first = self.tag(depth - 1);
                Tag::list(vec![first; self.below(5)])
            }
            _ => {
                let mut out = Tag::default();
                for _ in 0..self.below(5) {
                    let key = self
                        .of(&["id", "text", "extra", "count", "Slot", "Name", "scale", "head", "", "color"]);
                    let value = self.tag(depth - 1);
                    out.set(key, value);
                }
                out
            }
        }
    }
    /// Damage a field somewhere inside.
    fn damage(&mut self, tag: &mut Tag) {
        let keys: Vec<String> = tag.fields().map(|f| f.keys().cloned().collect()).unwrap_or_default();
        if !keys.is_empty() && self.chance(70) {
            let key = self.of(&keys);
            match self.below(3) {
                0 => drop(tag.remove(&key)),
                1 => {
                    let value = self.tag(3);
                    tag.set(&key, value);
                }
                _ => self.damage(tag.get_mut(&key).unwrap()),
            }
        } else if let Some(items) = tag.items_mut().filter(|items| !items.is_empty()) {
            let at = self.below(items.len());
            match self.below(3) {
                0 => drop(items.remove(at)),
                1 => items.push(items[at].clone()),
                _ => self.damage(&mut items[at]),
            }
        } else if self.chance(50) {
            *tag = self.tag(2);
        }
    }
}

const SPOT: Pos = Pos::new(-17, 3, 15);
const BLOCKS: [&str; 10] = [
    "oak_sign",
    "oak_wall_hanging_sign",
    "white_banner",
    "chest",
    "waxed_copper_chest",
    "hopper",
    "dropper",
    "barrel",
    "red_shulker_box",
    "trapped_chest",
];
fn block_data(r: &mut Random, kind: &str) -> Tag {
    let mut tag = Tag::map([("id", format!("minecraft:{kind}").into()), ("mod:data", 7.into())]);
    if kind.ends_with("sign") {
        for side in ["front_text", "back_text"] {
            let rich = r.chance(50);
            let mut line = || -> Tag {
                let text = r.of(&["", "Bakery", "ä ö", "{x"]);
                if !rich {
                    return text.into();
                }
                let mut line = Tag::map([("text", text.into()), ("underlined", true.into())]);
                if r.chance(50) {
                    line.set("bold", r.chance(50));
                }
                if r.chance(50) {
                    line.set("color", r.of(&["gold", "#ff8800"]));
                }
                line
            };
            let lines = Tag::list((0..4).map(|_| line()).collect());
            tag.set(side, Tag::map([("messages", lines), ("color", "red".into()), ("mod:x", 1.into())]));
        }
    } else if kind == "banner" {
        let layer = |r: &mut Random| {
            Tag::map([
                ("pattern", format!("minecraft:{}", r.of(&PATTERNS)).into()),
                ("color", r.of(&DYES).0.into()),
                ("mod:x", (r.next() as i32).into()),
            ])
        };
        tag.set("patterns", Tag::list((0..r.below(7)).map(|_| layer(r)).collect()));
    } else {
        let mut items = Vec::new();
        for slot in 0..storage_capacity(kind) {
            if r.chance(40) {
                items.push(Tag::map([
                    ("Slot", (slot as i8).into()),
                    ("id", r.of(&["minecraft:diamond", "mod:jam", "stick"]).into()),
                    ("count", (r.below(99) as i32 + 1).into()),
                    ("components", Tag::map([("minecraft:custom_name", "Best".into())])),
                ]));
            }
        }
        tag.set("Items", Tag::list(items));
    }
    tag
}
/// Change something. Gives back the top-level fields that may differ afterwards.
fn edit_block(r: &mut Random, form: &mut BlockForm) {
    match form {
        BlockForm::Sign(form) => {
            let side = if r.chance(50) { &mut form.front } else { &mut form.back };
            let line = &mut side.lines[r.below(4)];
            match r.below(6) {
                0 => *line = SignLine::plain("New"),
                1 => line.bold = !line.bold,
                2 => line.ink = Some(r.of(&INKS).into()),
                3 => side.dye = r.of(&DYES).0.into(),
                4 => side.glowing = !side.glowing,
                _ => form.waxed = !form.waxed,
            }
        }
        BlockForm::Banner(form) => {
            let pattern = r.chance(70).then(|| r.of(&PATTERNS).to_owned());
            form.layers[r.below(6)] = BannerLayer { pattern, dye: r.of(&DYES).0.into() };
        }
        BlockForm::Storage(form) => {
            let slot = r.below(form.slots.len());
            let slot = &mut form.slots[slot];
            match r.below(3) {
                0 => slot.item.clear(),
                1 => slot.count = r.below(120) as i32 - 5,
                _ => (slot.item, slot.count) = ("minecraft:apple".into(), r.below(64) as i32 + 1),
            }
        }
    }
}
fn edit_object(r: &mut Random, form: &mut ObjectForm) {
    match form {
        ObjectForm::Frame(form) => match r.below(4) {
            0 => form.cell.x -= 20,
            1 => form.faces = r.of(&Faces::ALL),
            2 => form.item = r.of(&["", "diamond", "clock"]).into(),
            _ => form.turn = r.below(9) as i32,
        },
        ObjectForm::Painting(form) => match r.below(3) {
            0 => form.cell.z += 17,
            1 => form.faces = r.of(&Faces::ALL),
            _ => form.variant = r.of(&PAINTINGS).into(),
        },
        ObjectForm::Stand(form) => match r.below(7) {
            0 => form.placement.position.y = r.number(),
            1 => form.placement.yaw = r.of(&[f64::NAN, 1e300, 270.0, -45.5, 0.01]),
            2 => form.head = r.of(&["", "iron_helmet", "carved_pumpkin"]).into(),
            3 => form.hand = r.of(&["", "iron_sword"]).into(),
            4 => form.arms = !form.arms,
            5 => form.plate = !form.plate,
            _ => form.pose[r.below(6)][r.below(3)] = r.number() as f32,
        },
        ObjectForm::Display(form) => match (r.below(4), &mut form.shown) {
            (0, _) => form.placement.position.x = r.number(),
            (1, _) => form.scale = form.scale.map(|_| r.number() as f32),
            (_, Shown::Block(name)) => {
                *name = r
                    .of(&["stone", "oak_stairs[facing=west]", "oak_stairs[facing=up]", "air", "[", "mod:x"])
                    .into();
            }
            (_, Shown::Item(name)) => *name = r.of(&["", "apple", "mod:x"]).into(),
            (_, Shown::Text(text)) => *text = r.of(&["", "Two\nlines"]).into(),
        },
    }
}
/// Fields that are neither in `before` nor in `after`, or differ, must be ones that a form owns.
fn only(before: &Tag, after: &Tag, owned: &[&str]) {
    let keys = |t: &Tag| t.fields().unwrap().keys().cloned().collect::<Vec<_>>();
    for key in keys(before).iter().chain(&keys(after)) {
        assert!(
            owned.contains(&key.as_str()) || before.get(key) == after.get(key),
            "{key}: {before:?} {after:?}"
        );
    }
}

#[test]
fn block_contents() {
    let mut stored = 0;
    for seed in 0..2500 {
        let mut r = Random(seed);
        let id = block(r.of(&BLOCKS));
        let kind = editable_tile(id);
        let mut data = block_data(&mut r, kind);
        (0..r.below(3)).for_each(|_| r.damage(&mut data));
        let mut w = World::default();
        w.put_with(SPOT, id, Some(Arc::new(data.clone()))).unwrap();
        let _ = strata_details::blocks::caption(&data);
        if data.fields().is_none() {
            continue;
        }
        let Ok(mut edit) = BlockEdit::open(&w, None, SPOT) else { continue };
        assert!(edit.result().unwrap().is_none() && edit.changes().unwrap().is_empty());
        let start = edit.form.clone();
        (0..=r.below(3)).for_each(|_| edit_block(&mut r, &mut edit.form));
        let Ok(changes) = edit.changes() else {
            assert!(w.edit("Block details", |w| edit.save(w, None)).is_err());
            assert_eq!(w.tile(SPOT).unwrap().as_ref(), &data);
            continue;
        };
        let first = w.snapshot();
        let saved = w.edit("Block details", |w| edit.save(w, None)).unwrap();
        assert_eq!(saved, edit.form != start, "seed {seed}");
        if !saved {
            assert!(w.history.is_empty() && changes.is_empty());
            continue;
        }
        stored += 1;
        let after = w.tile(SPOT).unwrap().as_ref().clone();
        only(&data, &after, &["id", "front_text", "back_text", "is_waxed", "patterns", "Items"]);
        for side in ["front_text", "back_text"] {
            if let (Some(a), Some(b)) = (data.get(side), after.get(side)) {
                only(a, b, &["messages", "color", "has_glowing_text"]);
            }
        }
        // What was stored opens as what was in the form.
        let again = BlockEdit::open(&w, None, SPOT).unwrap();
        if let (BlockForm::Banner(a), BlockForm::Banner(b)) = (&again.form, &edit.form) {
            let kept = |f: &strata_details::BannerForm| -> Vec<_> {
                f.layers.iter().filter(|l| l.pattern.is_some()).cloned().collect()
            };
            assert_eq!(kept(a), kept(b), "seed {seed}");
        } else if let (BlockForm::Storage(a), BlockForm::Storage(b)) = (&again.form, &edit.form) {
            for (a, b) in a.slots.iter().zip(&b.slots) {
                assert!(a.item == b.item.trim().trim_start_matches("minecraft:"), "seed {seed}: {a:?} {b:?}");
                assert!(a.item.is_empty() || a.count == b.count.max(1), "seed {seed}: {a:?} {b:?}");
            }
        } else {
            assert_eq!(again.form, edit.form, "seed {seed}");
        }
        assert_eq!(w.undo().as_deref(), Some("Block details"));
        assert!(w.chunks == first.chunks, "seed {seed}");
    }
    assert!(stored > 1000, "{stored}");
}

#[test]
fn objects() {
    let mut stored = 0;
    for seed in 0..4000 {
        let mut r = Random(seed);
        let what = r.of(&Kind::ALL);
        let mut data = create(what, SPOT, r.of(&Faces::ALL).normal(), block("oak_stairs[facing=west]"));
        data.set("mod:data", 5);
        match what {
            Kind::TextDisplay => _ = data.set("text", "Market"),
            Kind::ItemDisplay => _ = data.set("item", Tag::map([("id", "minecraft:apple".into())])),
            Kind::ArmorStand => {
                data.set("Pose", Tag::map([("Head", Tag::list(vec![Tag::Float(5.5); 3]))]));
            }
            _ => {}
        }
        (0..r.below(3)).for_each(|_| r.damage(&mut data));
        let mut w = World::default();
        for side in [DIRS[0], DIRS[1], DIRS[3], DIRS[4], DIRS[5]] {
            for by in [Pos::ZERO, Pos::new(-20, 0, 0), Pos::new(0, 0, 17)] {
                w.put(SPOT + side + by, block("stone")).unwrap();
            }
        }
        w.entities_mut().extend([Tag::map([("id", "mod:thing".into())]), data.clone()]);
        let _ = (furniture::caption(&data), object_label(&data), furniture::turned(&data));
        let _ = (furniture::spot(&w, None, &data, None, Some(3)), furniture::moved(&data, Pos::splat(-40)));
        let _ = handoff::object_payload(&data);
        let Ok(mut edit) = ObjectEdit::open(&w, 1) else { continue };
        let start = edit.form.clone();
        assert!(
            edit.result().unwrap_or_else(|e| panic!("seed {seed}: {e} {data:?}")).is_none(),
            "seed {seed}"
        );
        (0..=r.below(3)).for_each(|_| edit_object(&mut r, &mut edit.form));
        let first = w.snapshot();
        let _ = (edit.changes(), edit.spot(&w, None, None));
        let Ok(saved) = w.edit("Furniture", |w| edit.save(w, None, None)) else {
            assert!(w.entities == first.entities && w.history.is_empty());
            continue;
        };
        if !saved {
            assert!(w.history.is_empty() && edit.form == start);
            continue;
        }
        stored += 1;
        let after = w.entities[1].clone();
        only(
            &data,
            &after,
            &[
                "Pos",
                "Rotation",
                "block_pos",
                "TileX",
                "TileY",
                "TileZ",
                "facing",
                "Facing",
                "ItemRotation",
                "Item",
                "variant",
                "Small",
                "ShowArms",
                "NoBasePlate",
                "Pose",
                "equipment",
                "text",
                "item",
                "block_state",
                "transformation",
            ],
        );
        assert!(!changed_details(&data, &after).is_empty() || after == data, "seed {seed}");
        let again = ObjectEdit::open(&w, 1).unwrap_or_else(|e| panic!("seed {seed}: {e} {after:?}"));
        let near = |a: Placement, b: Placement| {
            (a.position - b.position).abs().max_element() <= 0.00005
                && furniture::turn_degrees(a.yaw - b.yaw).abs() < 0.0001
        };
        match (&again.form, &edit.form) {
            (ObjectForm::Frame(a), ObjectForm::Frame(b)) => {
                assert_eq!((a.cell, a.faces, &a.item, a.turn), (b.cell, b.faces, &b.item, b.turn.min(7)));
            }
            (ObjectForm::Stand(a), ObjectForm::Stand(b)) => {
                assert!(near(a.placement, b.placement), "seed {seed}: {a:?} {b:?}");
                assert_eq!((&a.head, &a.hand, a.pose), (&b.head, &b.hand, b.pose), "seed {seed}");
                assert_eq!((a.arms, a.small, a.plate), (b.arms, b.small, b.plate));
            }
            (ObjectForm::Display(a), ObjectForm::Display(b)) => {
                assert!(near(a.placement, b.placement), "seed {seed}: {a:?} {b:?}");
                assert_eq!(a.scale, b.scale.map(|s| s.clamp(0.05, 16.0)), "seed {seed}");
                match (&a.shown, &b.shown) {
                    (Shown::Block(a), Shown::Block(b)) => {
                        assert_eq!(block(a).resolved(), block(b).resolved(), "seed {seed}");
                    }
                    (a, b) => assert_eq!(a, b),
                }
            }
            (a, b) => assert_eq!(a, b),
        }
        if after == data {
            assert!(w.history.is_empty());
            continue;
        }
        assert_eq!(w.undo().as_deref(), Some("Furniture"));
        assert!(w.entities == first.entities, "seed {seed}");
    }
    assert!(stored > 1000, "{stored}");
}
