//! Two or three options side by side, each with a picture and how much it changes.

use super::review::Choice;
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, line, tip};
use egui::{
    Align2, Color32, ColorImage, CornerRadius, CursorIcon, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;
use strata_assets::Assets;
use strata_assist::Plan;
use strata_assist::read::read_area;
use strata_core::amount;
use strata_core::format::Picture;
use strata_core::{Area, Result, World};
use strata_picture::Furnisher;
use strata_picture::render::{View, render};

pub const HEIGHT: f32 = 76.0;
/// In points.
const ICON: Vec2 = Vec2::splat(42.0);
const PICTURE: Vec2 = vec2(82.0, 62.0);
/// A larger project takes too long to work out several times.
const MOST_BLOCKS: i64 = 25_000;
const MOST_OPTIONS: usize = 6;

#[derive(Default)]
struct Card {
    /// The result that the picture was made of.
    of: Option<Arc<super::found::Found>>,
    task: Task<ColorImage>,
    drawn: Option<TextureHandle>,
}
#[derive(Default)]
pub struct Cards(Vec<Card>);

/// Only options that are quick to work out and that a small picture tells apart.
fn simple(plan: &Plan, world: &World) -> bool {
    let [step] = &plan.steps[..] else { return false };
    let small = |step: &serde_json::Value| {
        let area = step.get("area").and_then(|a| read_area(a).ok()).or(world.selection);
        area.is_none_or(|a: Area| a.size().max_element() <= 48)
    };
    step["op"] == "replace" || (step["op"] == "generate" && step.get("part").is_none() && small(step))
}
impl Cards {
    pub fn new(ed: &Editor, choices: &[Choice]) -> Self {
        let fits = (2..=MOST_OPTIONS).contains(&choices.len())
            && ed.world.count <= MOST_BLOCKS
            && ed.tools.survey().is_none()
            && choices.iter().all(|c| simple(&c.plan, &ed.world));
        Self(if fits { choices.iter().map(|_| Card::default()).collect() } else { vec![] })
    }
    pub fn fit(&self) -> bool {
        !self.0.is_empty()
    }
    /// A row of cards. Gives the one that was clicked. An option that needs a correction
    /// brings back the list, where all of them can be reached.
    pub fn show(&mut self, ui: &mut Ui, ed: &Editor, choices: &[Choice], chosen: usize) -> Option<usize> {
        if choices.iter().any(|c| matches!(c.found, Some(Err(_)))) {
            self.0.clear();
            return None;
        }
        let gap = 8.0;
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
        let width = (row.width() - gap * (self.0.len() - 1) as f32) / self.0.len() as f32;
        let mut clicked = None;
        for (i, (card, choice)) in self.0.iter_mut().zip(choices).enumerate() {
            card.follow(ui, ed, choice);
            let rect = Rect::from_min_size(
                pos2(row.min.x + (width + gap) * i as f32, row.min.y),
                vec2(width, HEIGHT),
            );
            if card.show(ui, rect, i, choice, i == chosen) {
                clicked = Some(i);
            }
        }
        clicked
    }
}
impl Card {
    /// Draw a new picture when there is a new result.
    fn follow(&mut self, ui: &Ui, ed: &Editor, choice: &Choice) {
        if let Some(Ok(face)) = self.task.poll() {
            self.drawn = Some(ui.ctx().load_texture("option", face, TextureOptions::LINEAR));
        }
        let Some(found) = choice.ready() else { return };
        if self.of.as_ref().is_some_and(|f| Arc::ptr_eq(f, found)) {
            return;
        }
        self.of = Some(found.clone());
        let (found, assets) = (found.clone(), ed.assets.clone());
        let scale = ui.ctx().pixels_per_point();
        self.task = ed.task(move || face(&found, &assets, scale));
    }
    fn show(&self, ui: &mut Ui, rect: Rect, i: usize, choice: &Choice, checked: bool) -> bool {
        let name = format!("assistOption{i}");
        let response = ui.interact(rect, ui.scope_id().with(&name), Sense::click());
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, checked, choice.title()));
        let (fill, edge, text) = match (checked, response.hovered()) {
            (true, _) => (theme::rgb(0x19_39_33), theme::PRIMARY, theme::rgb(0x8e_f3_d4)),
            (_, true) => (theme::CONTROL_HOVER, theme::CONTROL_LINE, theme::TEXT),
            _ => (theme::CONTROL, theme::CONTROL_LINE, theme::TEXT),
        };
        let edge = if response.has_focus() { theme::FOCUS } else { edge };
        ui.painter().rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, edge), StrokeKind::Inside);
        let picture = if material(&choice.plan).is_some() { ICON } else { PICTURE };
        let place =
            Rect::from_center_size(pos2(rect.min.x + 14.0 + picture.x / 2.0, rect.center().y), picture);
        if let Some(texture) = &self.drawn {
            let all = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(texture.id(), place, all, Color32::WHITE);
        }
        let x = place.max.x + 12.0;
        let width = rect.max.x - x - 10.0;
        let title = tidy(&material(&choice.plan).unwrap_or_else(|| choice.title()));
        let changes = match choice.found.as_ref().and_then(|f| f.as_ref().ok()).map(|f| f.total()) {
            Some(n) => amount(n, "change"),
            None => String::new(),
        };
        let middle = rect.center().y;
        line(ui, pos2(x, middle - 9.0), Align2::LEFT_CENTER, &title, font(13.0, 600), text, width);
        line(ui, pos2(x, middle + 9.0), Align2::LEFT_CENTER, &changes, font(12.0, 400), text, width);
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        tip(response, &title).named(&name).clicked()
    }
}
/// What a plan that replaces one material by another uses, such as "oak stairs".
fn material(plan: &Plan) -> Option<String> {
    let step = plan.steps.first().filter(|step| step["op"] == "replace")?;
    let id = strata_core::try_block(step["to"].as_str()?).ok()?;
    Some(id.short().replace('_', " "))
}
/// "Castle with a round keep" → "A round keep"
fn tidy(name: &str) -> String {
    let rest = name.strip_prefix("Castle with ").unwrap_or(name);
    let mut letters = rest.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}
fn face(found: &super::found::Found, assets: &Arc<Assets>, scale: f32) -> Result<ColorImage> {
    let step = &found.preview.plan.steps[0];
    if step["op"] == "replace" {
        let id = strata_core::try_block(step["to"].as_str().unwrap_or("stone"))?;
        return Ok(image(&assets.look().icon(id, (ICON.x * scale).round() as u32)));
    }
    let f = Furnisher::new(assets);
    let area = found.preview.extent;
    // Twice as fine, which smooths the edges.
    let size = ((PICTURE.x * scale).round() as u32 * 2, (PICTURE.y * scale).round() as u32 * 2);
    let drawn = render(&f, &found.preview.model, area, View::turn(2)?, size)?;
    Ok(image(&drawn.picture))
}
/// For the screen.
pub fn image(picture: &Picture) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([picture.width as usize, picture.height as usize], &picture.rgba)
}
