//! What is drawn over the view while playing: outlines, the crosshair and three short lines
//! about where one is and what the buttons do.

use super::Play;
use crate::gui::editor::Editor;
use crate::gui::float::slot_size;
use crate::gui::icons::{self, Icon};
use crate::gui::outline::{self, Eye};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, vertical_line};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::sync::Arc;
use strata_edit::orient::placement_hint;
use strata_edit::{Button, Mark, Outline};

const BREAKING: [u8; 4] = [255, 154, 135, 255];
const USING: [u8; 4] = [146, 209, 255, 255];
const BUILDING: [u8; 4] = [119, 237, 199, 255];
const PLANNED: [u8; 4] = [152, 255, 223, 195];
const PLACED: [u8; 4] = [202, 255, 238, 255];
const ALL_KEYS: &str =
    "WASD   Move      E   Blocks      F   Fly / walk      F1   Controls      Esc   Pause      F6   Editor";
const FEW_KEYS: &str = "E   Blocks      F1   Controls      Esc   Pause      F6   Editor";

fn ink() -> Color32 {
    Color32::from_rgba_unmultiplied(17, 25, 34, 224)
}
fn face() -> FontId {
    font(13.0, 600)
}
fn text(ui: &Ui, text: &str, color: Color32, widest: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), face(), color);
    job.wrap = TextWrapping::truncate_at_width(widest.max(1.0));
    ui.painter().layout_job(job)
}
fn panel(ui: &Ui, rect: Rect) {
    let edge = Stroke::new(1.0, Color32::from_white_alpha(48));
    ui.painter().rect(rect, 9.0, ink(), edge, StrokeKind::Inside);
}
/// Draw text whose digits all have the same width, so that nothing trembles while the
/// numbers run. Only measures without a place.
fn numbers(ui: &Ui, at: Option<Pos2>, content: &str) -> f32 {
    let galley = |part: String| ui.painter().layout_no_wrap(part, face(), Color32::WHITE);
    let digit = ('0'..='9').map(|c| galley(c.into()).size().x).fold(0.0, f32::max);
    let mut x = 0.0;
    let mut draw = |galley: Arc<Galley>, wide: f32| {
        if let Some(at) = at {
            let size = galley.size();
            let corner = at + vec2(x + (wide - size.x) / 2.0, -size.y / 2.0);
            ui.painter().galley(corner, galley, Color32::WHITE);
        }
        x += wide;
    };
    for part in content.split_inclusive(|c: char| c.is_ascii_digit()) {
        let words = part.trim_end_matches(|c: char| c.is_ascii_digit());
        if !words.is_empty() {
            let galley = galley(words.to_owned());
            let wide = galley.size().x;
            draw(galley, wide);
        }
        if words.len() < part.len() {
            draw(galley(part[words.len()..].to_owned()), digit);
        }
    }
    x
}

pub fn draw(ed: &Editor, ui: &mut Ui) {
    let Some(play) = &ed.play else { return };
    let area = ui.max_rect();
    if !play.paused {
        outlines(ed, play, ui);
        crosshair(play, ui);
    }
    let player = play.player();
    let mode = match (player.flying, player.crouching) {
        (true, _) => "Flying",
        (_, true) => "Crouched",
        _ => "Walking",
    };
    // Standing on a block can be a hair below its top.
    let feet = (player.feet + 1e-6).floor().as_ivec3();
    let place = format!("{mode}     ·     X  {}    Y  {}    Z  {}", feet.x, feet.y, feet.z);
    let wide = numbers(ui, None, &place) + 56.0;
    let status = Rect::from_min_size(area.min + vec2(20.0, 20.0), vec2(wide, 38.0));
    panel(ui, status);
    icons::paint(ui, Icon::Logo, status.left_center() + vec2(22.0, 0.0), 18.0, Color32::WHITE);
    numbers(ui, Some(status.left_center() + vec2(41.0, 0.0)), &place);

    let width = |content: &str| text(ui, content, Color32::WHITE, f32::INFINITY).size().x;
    let keys = match play.paused {
        true => "Esc   Resume      F6   Editor",
        false if area.width() < 1250.0 || wide + 20.0 + width(ALL_KEYS) + 70.0 > area.width() => FEW_KEYS,
        false => ALL_KEYS,
    };
    let corner = pos2(area.max.x - 20.0 - width(keys) - 32.0, area.min.y + 20.0);
    let rect = Rect::from_min_max(corner, pos2(area.max.x - 20.0, corner.y + 38.0));
    panel(ui, rect);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, keys, face(), Color32::WHITE);

    if play.paused && ed.dialogs.any() {
        // The dialog says how to go on, and darkens what is behind it.
    } else if play.paused {
        ui.painter().rect_filled(area, 0.0, Color32::from_rgba_unmultiplied(7, 11, 17, 90));
        let hint = "Esc, Enter or click to resume     ·     F6 to return to editor";
        let pill = Rect::from_center_size(area.center(), vec2(width(hint) + 32.0, 50.0));
        panel(ui, pill);
        ui.painter().text(pill.center(), Align2::CENTER_CENTER, hint, face(), Color32::WHITE);
        ui.interact(pill, ui.scope_id().with("playPaused"), Sense::hover()).named("playPaused");
    } else if ed.note.is_none() {
        caption(ed, play, ui);
    }
}

fn outlines(ed: &Editor, play: &Play, ui: &Ui) {
    let (size, scale) = ed.view_size();
    let view = play.view(size);
    let eye = Eye { view: &view, corner: ui.max_rect().min, scale };
    let mut marks = Vec::new();
    let mut mark = |outline, color, fill, opacity| marks.push(Mark { outline, color, fill, opacity });
    let swing = play.effects.swing(play.motion.now) as f32;
    for (p, id) in &play.effects.placed {
        mark(Outline::Block(*p, *id), PLACED, 0.13, swing * swing);
    }
    if let Some(aim) = play.target.aim {
        if play.breaks() {
            mark(Outline::Block(aim.cell, aim.id), BREAKING, 0.12, 1.0);
        } else if play.shows_preview() {
            for (p, id) in &play.target.cells {
                mark(Outline::Block(*p, *id), PLANNED, 0.06, play.strength() as f32);
            }
        }
        let color = match () {
            _ if play.target.issue.is_some() || play.breaks() => BREAKING,
            _ if play.target.uses => USING,
            _ => BUILDING,
        };
        mark(Outline::Face { lo: aim.lo, hi: aim.hi, normal: aim.normal }, color, 0.11, 1.0);
    }
    outline::draw(ui.painter(), &eye, &ed.assets.look(), &marks);
}

/// Exactly around the middle of the picture, on whole physical pixels. It opens for a
/// moment with every edit.
fn crosshair(play: &Play, ui: &Ui) {
    let scale = ui.ctx().pixels_per_point();
    let area = ui.max_rect();
    let pixels = |points: f32| (points * scale).round() as i32;
    let [w, h] = [area.width(), area.height()].map(pixels);
    let paint = |x: (i32, i32), y: (i32, i32), color: Color32| {
        let corner = area.min + vec2(x.0 as f32, y.0 as f32) / scale;
        let size = vec2((x.1 - x.0) as f32, (y.1 - y.0) as f32) / scale;
        ui.painter().rect_filled(Rect::from_min_size(corner, size), size.min_elem() / 2.0, color);
    };
    let swing = play.effects.swing(play.motion.now) as f32;
    let gap = 4.0 + 3.0 * swing * swing;
    let light = if play.effects.refused(play.motion.now) { outline::color(BREAKING) } else { Color32::WHITE };
    for (width, edge, color) in [(4.0, 2.0, ink()), (2.0, 1.0, light)] {
        // A thickness with the same remainder as the view leaves no half pixels.
        let across = |whole: i32| {
            let n = pixels(width).max(1);
            let n = n + (n + whole) % 2;
            ((whole - n) / 2, (whole + n) / 2)
        };
        let (from, to) = (pixels(gap - edge), pixels(gap + 6.0 + edge));
        let arms =
            |whole: i32| [(whole / 2 - to, whole / 2 - from), ((whole + 1) / 2 + from, (whole + 1) / 2 + to)];
        arms(w).into_iter().for_each(|x| paint(x, across(h), color));
        arms(h).into_iter().for_each(|y| paint(across(w), y, color));
        paint(across(w), across(h), color);
    }
}

/// The block in hand and what the buttons do now.
pub fn hint(play: &Play) -> (String, Color32) {
    let target = &play.target;
    let Some(aim) = target.aim else { return ("Aim at a surface within reach".into(), Color32::WHITE) };
    let (coral, blue) = (outline::color(BREAKING), outline::color(USING));
    if play.button.is_some_and(|(b, _)| b == Button::Left) && !aim.id.is_air() {
        return (format!("Breaking   {}     ·     Release to stop", aim.id.title()), coral);
    }
    if let Some(issue) = target.issue {
        return (issue.into(), coral);
    }
    if target.uses {
        let action = if aim.id.prop("open") == "true" { "Close" } else { "Open" };
        return (format!("Right   {action}      Shift + Right   Place"), blue);
    }
    let merges = target.merges();
    let mut action = match () {
        _ if merges => "Merge",
        _ if aim.id.is_air() => "Place on grid",
        _ => "Place",
    }
    .to_owned();
    if let Some((_, id)) = target.place.filter(|_| !merges) {
        let form = placement_hint(id);
        if !form.is_empty() {
            action += "   ·   ";
            action += &form;
        }
    }
    let shown = if aim.id.is_air() {
        format!("Right   {action}")
    } else {
        format!("Left   Break      Right   {action}      Middle   Pick")
    };
    (shown, Color32::WHITE)
}
fn caption(ed: &Editor, play: &Play, ui: &Ui) {
    let area = ui.max_rect();
    let mint = outline::color(BUILDING);
    let material = text(ui, &ed.tools.settings.selected.title(), mint, area.width() / 3.0);
    let width = material.size().x + 46.0;
    let (hint, color) = hint(play);
    let hint = text(ui, &hint, color, area.width() - width - 60.0);
    let hotbar = area.max.y - slot_size(area.size()) - 22.0;
    let middle = pos2(area.center().x, hotbar - 26.0);
    let rect = Rect::from_center_size(middle, vec2(width + hint.size().x + 16.0, 34.0));
    panel(ui, rect);
    let x = rect.min.x + width - 15.0;
    vertical_line(ui, x, rect.min.y + 9.0..rect.max.y - 9.0, theme::rgb(0x68_79_84));
    for (galley, x) in [(material, 16.0), (hint, width)] {
        let at = pos2(rect.min.x + x, rect.center().y - galley.size().y / 2.0);
        ui.painter().galley(at, galley, Color32::WHITE);
    }
}
