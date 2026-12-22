//! The forms for the contents of blocks and for objects. They only change what is in the
//! form. The panel checks it and shows what is wrong.

use super::art::{Preview, Subject, Thing, cloth};
use super::fields::{Names, Pick, chip, column, select, text_field};
use crate::gui::controls::{self, Number, caption, check, check_with, heading, tiny};
use crate::gui::editor::Editor;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind as Look, Name, line, tip};
use egui::{Align2, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2};
use strata_core::block::registry;
use strata_core::{Id, LIMIT, Pos, Tag, spoken};
use strata_details::blocks::{
    BANNER_NOTE, BANNER_NOTE_NO_CLIENT, DYES, INKS, PATTERNS, SIGN_NOTE, STORAGE_NOTE, Slot, dye,
};
use strata_details::furniture::{
    DisplayForm, Faces, HANGING_NOTE, LIMBS, PAINTINGS, POSITION_NOTE, Placement, SCALE, SCALE_NOTE, Shown,
};
use strata_details::items::{item_id, known, search};
use strata_details::{BannerForm, FrameForm, ObjectForm, PaintingForm, SignForm, StandForm, StorageForm};

const LABEL: f32 = 84.0;
const GAP: f32 = 8.0;
/// The wide column with the fields, next to the picture.
const FIELDS: f32 = 524.0;

/// The name in front of a row of controls.
fn labeled(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        caption(ui, label, LABEL);
        add(ui);
    });
}
/// An item, with its picture before the names.
fn item(ui: &mut Ui, ed: &Editor, name: &str, text: &mut String, width: f32) -> (egui::Response, bool) {
    let thing = |name: &str| Some(Thing::Item(name.to_owned()));
    Names { name, hint: "Type an item ID", width, find: &search, thing: &thing }.show(ui, ed, text)
}
fn dyes(ui: &mut Ui, name: &str, chosen: &mut String, width: f32) {
    // A dye of a newer version stays until another one is chosen.
    let known = DYES.iter().position(|(n, _)| n == chosen);
    let mut index = known.unwrap_or(DYES.len());
    let own = chosen.clone();
    let id = |i: usize| DYES.get(i).map_or(own.as_str(), |(n, _)| *n);
    let pick = Pick {
        name,
        count: DYES.len() + usize::from(known.is_none()),
        width,
        list: 0.0,
        text: &|i| spoken(id(i)),
        before: Some((16.0, &|painter, i, at| chip(painter, at, 16.0, dye(id(i))))),
        small: false,
        tip: "",
    };
    if pick.show(ui, &mut index) {
        *chosen = id(index).to_owned();
    }
}

/// The color of an ink, or of a color such as "#ff8800".
fn ink_color(name: &str) -> [u8; 3] {
    if let Some(hex) = name.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()) {
        return [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8];
    }
    match INKS.iter().position(|n| *n == name) {
        Some(6) => [0xff, 0xaa, 0],
        Some(i) => {
            [4, 2, 1].map(|bit| if i & 8 != 0 { 0x55 } else { 0 } + if i & bit != 0 { 0xaa } else { 0 })
        }
        None => dye(""),
    }
}
/// The color of one line: that of the side, an ink, or one that was there before.
fn ink(ui: &mut Ui, name: &str, chosen: &mut Option<String>, side: &str, before: Option<&str>) {
    let own = [chosen.as_deref(), before].into_iter().flatten().filter(|c| !INKS.contains(c));
    let mut more: Vec<String> = own.map(str::to_owned).collect();
    more.dedup();
    let id = |i: usize| match i.checked_sub(1) {
        None => None,
        Some(i) => INKS.get(i).copied().or_else(|| more.get(i - INKS.len()).map(String::as_str)),
    };
    let count = 1 + INKS.len() + more.len();
    let mut index = (0..count).find(|i| id(*i) == chosen.as_deref()).unwrap_or(0);
    let paint = |painter: &egui::Painter, i: usize, at: Pos2| match id(i) {
        Some(ink) => chip(painter, at, 16.0, ink_color(ink)),
        None => {
            // Two halves say that it follows something else.
            chip(painter, at, 16.0, dye(side));
            let r = Rect::from_center_size(at, Vec2::splat(16.0)).shrink(3.0);
            let line = Stroke::new(1.5, theme::rgb(0xe0_e5_eb));
            painter.line_segment([r.left_bottom(), r.right_top()], line);
        }
    };
    let pick = Pick {
        name,
        count,
        width: 48.0,
        list: 180.0,
        text: &|i| id(i).map_or("Dye".into(), spoken),
        before: Some((16.0, &paint)),
        small: true,
        tip: "Line color · Dye uses the sign color",
    };
    if pick.show(ui, &mut index) {
        *chosen = id(index).map(str::to_owned);
    }
}
/// A letter that is down while the line has this style.
fn style(ui: &mut Ui, name: &str, letter: &str, tip: &str, on: &mut bool) {
    let (_, rect) = ui.allocate_space(Vec2::splat(HEIGHT));
    let button = Button { kind: Look::Boxed, checked: *on, name, tip, ..Button::default() };
    if button.show(ui, rect).clicked() {
        *on = !*on;
    }
    let italic = letter == "I";
    let format = egui::TextFormat {
        font_id: font(14.0, if italic { 550 } else { 750 }),
        color: if *on { theme::CHECKED_TEXT } else { theme::TEXT },
        italics: italic,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(letter, 0.0, format);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme::TEXT);
}

/// Both sides of a sign next to each other, each with its picture.
pub fn sign(
    ui: &mut Ui,
    ed: &Editor,
    form: &mut SignForm,
    opened: &SignForm,
    [first, second]: [&mut Preview; 2],
    (id, version): (Id, (u64, u64)),
    fresh: bool,
) {
    let whole = form.clone();
    let width = (ui.available_width() - 24.0) / 2.0;
    let height = ui.available_height() - 24.0 - GAP;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        let sides = [
            ("Front", "front_text", &mut form.front, &opened.front, first),
            ("Back", "back_text", &mut form.back, &opened.back, second),
        ];
        for (i, (title, key, side, before, preview)) in sides.into_iter().enumerate() {
            column(ui, vec2(width, height), |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                heading(ui, title);
                let scope = ui.scope_id();
                let field_id = |n: usize| scope.with((key, n));
                let keys = ui.memory(|m| (0..4).find(|n| m.has_focus(field_id(*n))));
                if let Some(at) = keys {
                    // Up and down go from line to line.
                    let (down, up) = ui.input_mut(|i| {
                        let mut pressed = |key| i.consume_key(Modifiers::NONE, key);
                        (pressed(Key::ArrowDown), pressed(Key::ArrowUp))
                    });
                    let to = (at + usize::from(down)).min(3).saturating_sub(usize::from(up));
                    if to != at {
                        ui.memory_mut(|m| m.request_focus(field_id(to)));
                    }
                }
                for (n, row) in side.lines.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let room = width - 2.0 * HEIGHT - 48.0 - 3.0 * 6.0;
                        let hint = format!("Line {}", n + 1);
                        let field = {
                            let name = format!("{key}{n}");
                            text_field(ui, field_id(n), &name, &mut row.text, &hint, room, true)
                        };
                        if fresh && i == 0 && n == 0 {
                            field.request_focus();
                        }
                        style(ui, &format!("{key}bold{n}"), "B", "Bold", &mut row.bold);
                        style(ui, &format!("{key}italic{n}"), "I", "Italic", &mut row.italic);
                        let name = format!("{key}ink{n}");
                        ink(ui, &name, &mut row.ink, &side.dye, before.lines[n].ink.as_deref());
                    });
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    dyes(ui, &format!("{key}Color"), &mut side.dye, 150.0);
                    let tip = "Bright in the dark, with an outline";
                    let glows = check_with(ui, &mut side.glowing, "Glowing text", tip);
                    glows.named(&format!("{key}Glowing"));
                });
                let size = vec2(width, ui.available_height());
                let make = || {
                    let mut data = Tag::map([("id", "minecraft:sign".into())]);
                    data = whole.write(&data).ok()?;
                    Some(Subject::Board { id, data, back: i == 1 })
                };
                let name = format!("{key}Preview");
                let picture = preview.show(ui, ed, &name, size, version, make);
                tip(picture, "Approximate. Check widths and glyphs in Minecraft.");
            });
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        check(ui, &mut form.waxed, "Waxed");
        tiny(ui, SIGN_NOTE);
    });
}

/// Six layers and the cloth.
pub fn banner(
    ui: &mut Ui,
    ed: &Editor,
    form: &mut BannerForm,
    preview: &mut Preview,
    (id, version): (Id, (u64, u64)),
) {
    let layers = |form: &BannerForm| -> Vec<(String, String)> {
        let set = form.layers.iter().filter_map(|l| Some((l.pattern.clone()?, l.dye.clone())));
        set.collect()
    };
    let base = id.short().trim_end_matches("_banner").trim_end_matches("_wall");
    let contrast = if matches!(base, "white" | "yellow" | "light_gray") { "gray" } else { "white" };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 28.0;
        ui.vertical(|ui| {
            ui.set_width(FIELDS);
            for (i, layer) in form.layers.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    caption(ui, &(i + 1).to_string(), 14.0);
                    let pattern = |i: usize| i.checked_sub(1).and_then(|i| PATTERNS.get(i)).copied();
                    let mut index =
                        (0..=PATTERNS.len()).find(|i| pattern(*i) == layer.pattern.as_deref()).unwrap_or(0);
                    // Each one in the dye of this row, or one that shows on this cloth.
                    let ink = if layer.dye == base { contrast } else { &layer.dye };
                    let paint = |painter: &egui::Painter, i: usize, at: Pos2| {
                        let shown = pattern(i).map(|p| (p.to_owned(), ink.to_owned()));
                        ed.details.art.paint(
                            painter,
                            Thing::Cloth(id, shown.into_iter().collect()),
                            at,
                            22.0,
                        );
                    };
                    let pick = Pick {
                        name: &format!("pattern{i}"),
                        count: PATTERNS.len() + 1,
                        width: 270.0,
                        list: 0.0,
                        text: &|i| pattern(i).map_or("None".into(), spoken),
                        before: Some((14.0, &paint)),
                        small: false,
                        tip: "",
                    };
                    if pick.show(ui, &mut index) {
                        layer.pattern = pattern(index).map(str::to_owned);
                    }
                    ui.add_enabled_ui(layer.pattern.is_some(), |ui| {
                        dyes(ui, &format!("dye{i}"), &mut layer.dye, 180.0);
                    });
                });
            }
            ui.add_space(4.0);
            tiny(ui, if ed.assets.has_client() { BANNER_NOTE } else { BANNER_NOTE_NO_CLIENT });
        });
        let size = vec2(ui.available_width(), ui.available_height());
        let make = || Some(Subject::Cloth { id, data: cloth(&layers(form)) });
        preview.show(ui, ed, "bannerPreview", size, version, make);
    });
}

/// The slots as the game shows them, and a row for the one that is chosen. True while a name
/// is being typed.
pub fn storage(ui: &mut Ui, ed: &Editor, form: &mut StorageForm, chosen: &mut usize) -> bool {
    const SIDE: f32 = 60.0;
    let (across, rows) = form.grid();
    *chosen = (*chosen).min(form.slots.len().saturating_sub(1));
    let step = SIDE + 4.0;
    let space = vec2(ui.available_width(), rows as f32 * step + 4.0);
    let (_, area) = ui.allocate_space(space);
    let corner = Pos2::new(area.center().x - (across as f32 * step - 4.0) / 2.0, area.min.y);
    let mut take = None;
    for (i, slot) in form.slots.iter().enumerate() {
        let at = vec2((i % across) as f32, (i / across) as f32) * step;
        let rect = Rect::from_min_size(corner + at, Vec2::splat(SIDE));
        let name = format!("storage{i}");
        let response = ui.interact(rect, ui.scope_id().with(&name), Sense::click());
        let filled = !slot.item.trim().is_empty();
        let label = match filled {
            true => format!("Slot {i}   ·   {}   ·   {}", slot.item, slot.count),
            false => format!("Slot {i}   ·   Empty"),
        };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == *chosen, &label));
        if ui.input(|i| i.pointer.primary_pressed()) && response.contains_pointer() || response.clicked() {
            take = Some(i);
        }
        let (fill, edge, thick) = match (i == *chosen, response.hovered()) {
            (true, _) => (theme::CHECKED, theme::ACCENT, 1.5),
            (_, true) => (theme::CONTROL_HOVER, theme::CONTROL_LINE, 1.0),
            _ => (theme::FIELD, theme::CONTROL_LINE, 1.0),
        };
        ui.painter().rect(rect, 5.0, fill, Stroke::new(thick, edge), StrokeKind::Inside);
        if filled {
            let id = item_id(&slot.item);
            if known(&id) || !id.starts_with("minecraft:") {
                let thing = Thing::Item(slot.item.clone());
                ed.details.art.paint(ui.painter(), thing, rect.center(), 34.0);
            } else {
                let mark = font(18.0, 600);
                line(ui, rect.center(), Align2::CENTER_CENTER, "?", mark, theme::PLACEHOLDER, 20.0);
            }
        }
        let number = i.to_string();
        let tiny = font(10.0, 400);
        let at = rect.min + vec2(5.0, 3.0);
        line(ui, at, Align2::LEFT_TOP, &number, tiny, theme::PLACEHOLDER, 20.0);
        if filled && slot.count != 1 {
            let at = rect.max - vec2(5.0, 3.0);
            let count = slot.count.to_string();
            let bold = font(13.0, 700);
            let shadow = egui::Color32::from_black_alpha(200);
            line(ui, at + Vec2::splat(1.0), Align2::RIGHT_BOTTOM, &count, bold.clone(), shadow, 40.0);
            line(ui, at, Align2::RIGHT_BOTTOM, &count, bold, theme::BRIGHT, 40.0);
        }
        tip(response, &label).named(&name);
    }
    if let Some(slot) = take {
        *chosen = slot;
    }
    ui.add_space(4.0);
    let mut typing = false;
    let i = *chosen;
    if let Some(slot) = form.slots.get_mut(i) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            caption(ui, &format!("Slot {i}"), 60.0);
            let before = slot.item.clone();
            let (field, open) = item(ui, ed, &format!("item{i}"), &mut slot.item, 340.0);
            typing = open;
            if take.is_some() {
                // Typing replaces what is there.
                field.request_focus();
                select(ui, field.id, 0..slot.item.chars().count());
            }
            if slot.item.is_empty() && !before.is_empty() {
                slot.count = 1;
            }
            let count = Number { before: "×  ", width: 92.0, tip: "How many", ..number() };
            let name = format!("count{i}");
            Number { name: &name, range: 1.0..=99.0, ..count }.show(ui, &mut slot.count);
            let empty = Button { text: "Empty slot", kind: Look::Boxed, ..Button::default() };
            if (Button { enabled: *slot != EMPTY, ..empty }).add(ui).clicked() {
                *slot = EMPTY;
            }
        });
    }
    tiny(ui, STORAGE_NOTE);
    typing
}
const EMPTY: Slot = Slot { item: String::new(), count: 1 };

/// X, Y and Z of an object, in quarter blocks or whole cells.
fn position(ui: &mut Ui, xyz: &mut [f64; 3], whole: bool) {
    let limit = f64::from(LIMIT);
    let width = (ui.available_width() - 2.0 * GAP) / 3.0;
    for (value, (name, before)) in
        xyz.iter_mut().zip([("objectX", "X  "), ("objectY", "Y  "), ("objectZ", "Z  ")])
    {
        let (step, decimals) = if whole { (1.0, 0) } else { (0.25, 4) };
        let number = Number { name, before, width, step, decimals, ..number() };
        Number { range: -limit..=limit, ..number }.show_float(ui, value);
    }
}
/// The change list follows every digit.
fn number<'a>() -> Number<'a> {
    Number { live: true, ..Number::default() }
}
fn cell(ui: &mut Ui, cell: &mut Pos) {
    let mut xyz = cell.as_dvec3().to_array();
    labeled(ui, "Position", |ui| position(ui, &mut xyz, true));
    *cell = glam::DVec3::from_array(xyz).as_ivec3();
}
fn faces(ui: &mut Ui, faces: &mut Faces) {
    let mut index = *faces as usize;
    labeled(ui, "Faces", |ui| {
        controls::combo(ui, "wallFacing", &mut index, &Faces::ALL.map(Faces::label), 180.0);
    });
    *faces = Faces::ALL[index.min(3)];
}
fn place(ui: &mut Ui, at: &mut Placement) {
    let mut xyz = at.position.to_array();
    labeled(ui, "Position", |ui| position(ui, &mut xyz, false));
    at.position = xyz.into();
}
fn yaw(ui: &mut Ui, at: &mut Placement) {
    let number = Number { name: "objectYaw", after: "°", step: 45.0, decimals: 2, ..number() };
    Number { range: -360.0..=360.0, width: 120.0, ..number }.show_float(ui, &mut at.yaw);
}
/// What a form tells the panel.
#[derive(Default)]
pub struct Told {
    /// A name is being typed, so it is no mistake yet.
    pub typing: bool,
}
/// The fields of an object, with its picture at the right.
pub fn object(
    ui: &mut Ui,
    ed: &Editor,
    form: &mut ObjectForm,
    fresh: bool,
    picture: impl FnOnce(&mut Ui, Vec2),
) -> Told {
    let mut told = Told::default();
    let height = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        let mut note = POSITION_NOTE;
        column(ui, vec2(FIELDS, height), |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            match form {
                ObjectForm::Frame(form) => told.typing = frame(ui, ed, form),
                ObjectForm::Painting(form) => painting(ui, ed, form),
                ObjectForm::Stand(form) => told.typing = stand(ui, ed, form),
                ObjectForm::Display(form) => told.typing = display(ui, ed, form, fresh),
            }
            if matches!(form, ObjectForm::Frame(_) | ObjectForm::Painting(_)) {
                note = HANGING_NOTE;
            }
        });
        ui.vertical(|ui| {
            let width = ui.available_width();
            let font = font(12.0, 400);
            let text = ui.painter().layout(note.to_owned(), font, theme::TINY, width).size().y;
            picture(ui, vec2(width, (height - text - GAP - 2.0).max(60.0)));
            tiny(ui, note);
        });
    });
    told
}
fn frame(ui: &mut Ui, ed: &Editor, form: &mut FrameForm) -> bool {
    cell(ui, &mut form.cell);
    faces(ui, &mut form.faces);
    let mut typing = false;
    labeled(ui, "Item", |ui| typing = item(ui, ed, "frameItem", &mut form.item, 300.0).1);
    labeled(ui, "45° steps", |ui| {
        Number { width: 90.0, name: "frameTurn", range: 0.0..=7.0, ..number() }.show(ui, &mut form.turn);
    });
    typing
}
fn painting(ui: &mut Ui, ed: &Editor, form: &mut PaintingForm) {
    cell(ui, &mut form.cell);
    faces(ui, &mut form.faces);
    let mut index = PAINTINGS.iter().position(|p| *p == form.variant).unwrap_or(0);
    labeled(ui, "Painting", |ui| {
        let paint = |painter: &egui::Painter, i: usize, at: Pos2| {
            ed.details.art.paint(painter, Thing::Painting(PAINTINGS[i]), at, 20.0);
        };
        let pick = Pick {
            name: "artVariant",
            count: PAINTINGS.len(),
            width: 220.0,
            list: 0.0,
            text: &|i| spoken(PAINTINGS[i]),
            before: Some((20.0, &paint)),
            small: false,
            tip: "",
        };
        if pick.show(ui, &mut index) {
            form.variant = PAINTINGS[index].to_owned();
        }
        caption(ui, "1 × 1", 60.0);
    });
}
fn stand(ui: &mut Ui, ed: &Editor, form: &mut StandForm) -> bool {
    place(ui, &mut form.placement);
    labeled(ui, "Yaw", |ui| {
        yaw(ui, &mut form.placement);
        ui.spacing_mut().item_spacing.x = 14.0;
        check(ui, &mut form.arms, "Show arms");
        check(ui, &mut form.small, "Small");
        check(ui, &mut form.plate, "Show base plate");
    });
    let mut typing = false;
    labeled(ui, "Head", |ui| {
        typing |= item(ui, ed, "headItem", &mut form.head, 178.0).1;
        caption(ui, "Main hand", 66.0);
        typing |= item(ui, ed, "handItem", &mut form.hand, 172.0).1;
    });
    let (_, head) = ui.allocate_space(vec2(FIELDS, 14.0));
    let width = (FIELDS - LABEL - 3.0 * GAP) / 3.0;
    for (axis, text) in ["X°", "Y°", "Z°"].into_iter().enumerate() {
        let x = head.min.x + LABEL + GAP + axis as f32 * (width + GAP) + 8.0;
        let at = Pos2::new(x, head.center().y);
        line(ui, at, Align2::LEFT_CENTER, text, font(12.0, 400), theme::TINY, 40.0);
    }
    let labels = ["Head", "Body", "Left arm", "Right arm", "Left leg", "Right leg"];
    ui.spacing_mut().item_spacing.y = 3.0;
    // Low enough that six joints fit.
    ui.spacing_mut().interact_size.y = 24.0;
    for ((angles, (limb, _)), label) in form.pose.iter_mut().zip(LIMBS).zip(labels) {
        let (_, row) = ui.allocate_space(vec2(FIELDS, 26.0));
        let text = font(13.0, 400);
        line(ui, row.left_center(), Align2::LEFT_CENTER, label, text, theme::TEXT, LABEL);
        for (axis, angle) in angles.iter_mut().enumerate() {
            let x = row.min.x + LABEL + GAP + axis as f32 * (width + GAP);
            let place = Rect::from_min_size(Pos2::new(x, row.min.y), vec2(width, row.height()));
            let name = format!("{limb}{axis}");
            let mut value = f64::from(*angle);
            let tip = format!("{label} {}", ["X°", "Y°", "Z°"][axis]);
            let number = Number { name: &name, range: -360.0..=360.0, step: 5.0, ..number() };
            Number { decimals: 2, tip: &tip, ..number }.show_at(ui, &mut value, Some(place));
            if value != f64::from(*angle) {
                *angle = value as f32;
            }
        }
    }
    typing
}
/// Names of blocks that contain the text, those that start with it first. What follows a
/// bracket is not part of the name.
fn blocks(text: &str) -> Vec<String> {
    let text = text.trim().to_lowercase().replace(' ', "_");
    let text = text.strip_prefix("minecraft:").unwrap_or(&text);
    if text.contains('[') {
        return Vec::new();
    }
    let mut found: Vec<_> = registry().keys().filter(|n| n.contains(text) && *n != "air").collect();
    found.sort_by_key(|n| !n.starts_with(text));
    found.into_iter().cloned().collect()
}
fn block_thing(name: &str) -> Option<Thing> {
    strata_core::try_block(&item_id(name)).ok().map(Thing::Block)
}
fn display(ui: &mut Ui, ed: &Editor, form: &mut DisplayForm, fresh: bool) -> bool {
    place(ui, &mut form.placement);
    labeled(ui, "Yaw", |ui| yaw(ui, &mut form.placement));
    if let Some(scale) = &mut form.scale {
        labeled(ui, "Scale", |ui| {
            let mut value = f64::from(*scale);
            let range = f64::from(*SCALE.start())..=f64::from(*SCALE.end());
            let number = Number { name: "displayScale", range, step: 0.125, ..number() };
            if (Number { decimals: 3, width: 120.0, ..number }).show_float(ui, &mut value) {
                *scale = value as f32;
            }
        });
    } else {
        tiny(ui, SCALE_NOTE);
    }
    let mut typing = false;
    match &mut form.shown {
        Shown::Block(name) => labeled(ui, "Block", |ui| {
            let hint = "Block ID and optional [properties]";
            let names =
                Names { name: "displayBlock", hint, width: 420.0, find: &blocks, thing: &block_thing };
            typing = names.show(ui, ed, name).1;
        }),
        Shown::Item(name) => {
            labeled(ui, "Item", |ui| typing = item(ui, ed, "displayItem", name, 420.0).1);
        }
        Shown::Text(text) => labeled(ui, "Text", |ui| {
            let field = controls::text_area(ui, "displayText", text, "", vec2(FIELDS - LABEL - GAP, 104.0));
            if fresh {
                field.request_focus();
            }
        }),
    }
    typing
}
