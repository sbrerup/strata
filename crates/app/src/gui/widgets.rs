//! Controls drawn to Strata's own design.

use super::icons::{self, Icon};
use super::theme::{self, font};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Painter, Pos2, Rect, Response, Role, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
};
use std::sync::Arc;

/// How a button is drawn before its states change it.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// No box until the pointer is over it.
    Bare,
    Boxed,
    Primary,
}
/// A button at a fixed place, with an icon, a text or both.
pub struct Button<'a> {
    pub text: &'a str,
    pub icon: Option<(Icon, f32)>,
    pub icon_color: Option<Color32>,
    pub after: Option<(Icon, f32)>,
    pub kind: Kind,
    pub font: FontId,
    pub color: Color32,
    pub checked: bool,
    pub enabled: bool,
    /// Its name for assistive technology and tests, when the text does not say it.
    pub name: &'a str,
    pub tip: &'a str,
    /// The Tab key stops here.
    pub tab: bool,
}
impl Default for Button<'_> {
    fn default() -> Self {
        Self {
            text: "",
            icon: None,
            icon_color: None,
            after: None,
            kind: Kind::Bare,
            font: font(13.0, 550),
            color: theme::TEXT,
            checked: false,
            enabled: true,
            name: "",
            tip: "",
            tab: true,
        }
    }
}
const GAP: f32 = 6.0;
/// The height of buttons, fields and combo boxes.
pub const HEIGHT: f32 = 30.0;

impl Button<'_> {
    fn galley(&self, ui: &Ui) -> Option<Arc<Galley>> {
        (!self.text.is_empty()).then(|| {
            ui.painter().layout_no_wrap(self.text.to_owned(), self.font.clone(), Color32::PLACEHOLDER)
        })
    }
    /// The width of the content, without padding.
    pub fn width(&self, ui: &Ui) -> f32 {
        let text = self.galley(ui).map(|g| g.size().x);
        let parts = [self.icon.map(|i| i.1), text, self.after.map(|i| i.1)];
        let count = parts.iter().flatten().count();
        parts.iter().flatten().sum::<f32>() + GAP * count.saturating_sub(1) as f32
    }
    /// As high as every control in a row, and as wide as the text needs.
    pub fn add(self, ui: &mut Ui) -> Response {
        let pad = if self.kind == Kind::Primary { 28.0 } else { 20.0 };
        let width = (self.width(ui) + pad).ceil();
        self.wide(ui, width)
    }
    pub fn wide(self, ui: &mut Ui, width: f32) -> Response {
        let (_, rect) = ui.allocate_space(Vec2::new(width, HEIGHT));
        self.show(ui, rect)
    }
    pub fn show(self, ui: &mut Ui, rect: Rect) -> Response {
        let name = if self.name.is_empty() { self.text } else { self.name };
        let id = ui.scope_id().with(name);
        let sense = match (self.enabled, self.tab) {
            (false, _) => Sense::hover(),
            (_, true) => Sense::click(),
            (_, false) => Sense::CLICK,
        };
        let mut response = ui.interact(rect, id, sense);
        response.widget_info(|| WidgetInfo::selected(Role::Button, self.enabled, self.checked, name));
        if self.enabled {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }
        response = tip(response, self.tip).named(name);
        let (hover, down) = (response.hovered(), response.is_pointer_button_down_on());
        let (mut fill, mut line, mut text) = match self.kind {
            Kind::Bare => (Color32::TRANSPARENT, Color32::TRANSPARENT, self.color),
            Kind::Boxed => (theme::CONTROL, theme::CONTROL_LINE, self.color),
            Kind::Primary => (theme::PRIMARY, theme::PRIMARY_LINE, theme::ON_PRIMARY),
        };
        let mut icon = match self.kind {
            Kind::Primary => theme::ON_PRIMARY,
            _ => self.icon_color.unwrap_or(theme::ICON),
        };
        if !self.enabled {
            (text, icon) = (theme::DISABLED, theme::DISABLED);
            if self.kind != Kind::Bare {
                (fill, line) = (theme::CONTROL_OFF, theme::LINE_OFF);
            }
        } else if self.checked {
            (fill, line, text) = (theme::CHECKED, theme::CHECKED_LINE, theme::CHECKED_TEXT);
            icon = self.icon_color.unwrap_or(theme::ICON_ON);
        } else if down {
            fill = if self.kind == Kind::Primary { theme::PRIMARY_PRESSED } else { theme::CONTROL_PRESSED };
        } else if hover {
            fill = if self.kind == Kind::Primary { theme::PRIMARY_HOVER } else { theme::CONTROL_HOVER };
        }
        if response.has_focus() {
            line = theme::FOCUS;
        }
        let painter = ui.painter();
        painter.rect(rect, CornerRadius::same(6), fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let galley = self.galley(ui);
        let mut x = rect.center().x - self.width(ui) / 2.0;
        let y = rect.center().y;
        if let Some((which, side)) = self.icon {
            icons::paint(ui, which, Pos2::new(x + side / 2.0, y), side, icon);
            x += side + GAP;
        }
        if let Some(galley) = galley {
            let size = galley.size();
            ui.painter().galley(Pos2::new(x, y - size.y / 2.0), galley, text);
            x += size.x + GAP;
        }
        if let Some((which, side)) = self.after {
            icons::paint(ui, which, Pos2::new(x + side / 2.0, y), side, icon);
        }
        response
    }
}
/// What a control is called in tests and for assistive technology.
#[derive(Clone, Copy, Debug)]
pub struct Named {
    pub rect: Rect,
    pub enabled: bool,
}
#[derive(Clone, Default)]
pub struct Names(pub Arc<std::sync::Mutex<rustc_hash::FxHashMap<String, Named>>>);
/// Only tests read the places, so nothing is collected without them.
pub static COLLECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
impl Names {
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Self>(egui::Id::NULL).clone())
    }
}
pub trait Name {
    fn named(self, name: &str) -> Response;
}
impl Name for Response {
    fn named(self, name: &str) -> Response {
        self.ctx.accesskit_node_builder(self.id, |node| node.set_author_id(name.to_owned()));
        if COLLECT.load(std::sync::atomic::Ordering::Relaxed) {
            // What cannot be used now only senses the pointer over it, for its explanation.
            let enabled = self.enabled() && self.sense.interactive();
            let place = Named { rect: self.interact_rect, enabled };
            Names::of(&self.ctx).0.lock().expect("names").insert(name.to_owned(), place);
        }
        self
    }
}
/// Two quick clicks. egui calls the second one the third when a click elsewhere came just before.
pub fn opened(response: &Response) -> bool {
    response.double_clicked() || response.triple_clicked()
}
/// A short explanation next to a control.
pub fn tip(response: Response, text: &str) -> Response {
    if text.is_empty() || !egui::Tooltip::should_show_tooltip(&response, true) {
        return response;
    }
    let mut tooltip = egui::Tooltip::for_widget(&response);
    tooltip.popup = tooltip.popup.frame(
        egui::Frame::new()
            .fill(theme::TIP)
            .stroke(Stroke::new(1.0, theme::rgb(0x47_4e_59)))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(9, 6)),
    );
    tooltip.show(|ui| {
        ui.set_max_width(460.0);
        ui.colored_label(Color32::WHITE, text)
    });
    response
}
/// A square button with only an icon. The tooltip names it.
pub fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    icon: Icon,
    side: f32,
    checked: bool,
    enabled: bool,
    tip: &str,
) -> Response {
    let name = tip.split("  ").next().unwrap_or(tip).lines().next().unwrap_or_default();
    Button { icon: Some((icon, side)), checked, enabled, name, tip, ..Button::default() }.show(ui, rect)
}

/// The thinnest line that is even everywhere: whole physical pixels.
fn hairline(ui: &Ui) -> f32 {
    let scale = ui.ctx().pixels_per_point();
    scale.round().max(1.0) / scale
}
fn snapped(ui: &Ui, n: f32) -> f32 {
    let scale = ui.ctx().pixels_per_point();
    (n * scale).round() / scale
}
pub fn horizontal_line(ui: &Ui, x: std::ops::Range<f32>, y: f32, color: Color32) {
    let (y, thick) = (snapped(ui, y), hairline(ui));
    let rect = Rect::from_min_max(Pos2::new(x.start, y), Pos2::new(x.end, y + thick));
    ui.painter().rect_filled(rect, 0.0, color);
}
pub fn vertical_line(ui: &Ui, x: f32, y: std::ops::Range<f32>, color: Color32) {
    let (x, thick) = (snapped(ui, x), hairline(ui));
    let rect = Rect::from_min_max(Pos2::new(x, y.start), Pos2::new(x + thick, y.end));
    ui.painter().rect_filled(rect, 0.0, color);
}
/// A dashed line. Its ends can be millions of points away, so only the part in sight is made.
pub fn dashed(painter: &Painter, a: Pos2, b: Pos2, stroke: Stroke, dash: f32, gap: f32) {
    let Some([from, to]) = part_in(painter.clip_rect().expand(stroke.width), a, b) else { return };
    // Whole dashes before it, so they stay where they are when the view moves.
    let long = f64::from(a.distance(b));
    let from = (from * long / f64::from(dash + gap)).floor() * f64::from(dash + gap) / long;
    let ends = [from, to].map(|t| a + (b - a) * t as f32);
    painter.extend(Shape::dashed_line(&ends, stroke, dash, gap));
}
/// Where the way from one point to the other enters and leaves the rectangle, from 0 to 1.
fn part_in(rect: Rect, a: Pos2, b: Pos2) -> Option<[f64; 2]> {
    let (mut from, mut to) = (0.0f64, 1.0f64);
    for k in 0..2 {
        let (start, step) = (f64::from(a[k]), f64::from(b[k]) - f64::from(a[k]));
        let [x, y] = [rect.min[k], rect.max[k]].map(|edge| f64::from(edge) - start);
        if step == 0.0 && (x > 0.0 || y < 0.0) {
            return None;
        } else if step != 0.0 {
            (from, to) = (from.max((x / step).min(y / step)), to.min((x / step).max(y / step)));
        }
    }
    (from < to).then_some([from, to])
}
/// Text on one line, cut with an ellipsis where the width ends.
pub fn line(ui: &Ui, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    let galley = ui.painter().layout_job(job);
    let rect = align.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}
pub use strata_core::{amount, number as grouped};
pub fn square(center: Pos2, side: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(side))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashes_only_in_sight() {
        let rect = Rect::from_min_max(Pos2::new(10.0, 10.0), Pos2::new(110.0, 60.0));
        let far = Pos2::new(3e7, 35.0);
        let [from, to] = part_in(rect, Pos2::new(-90.0, 35.0), far).unwrap();
        let along = |t: f64| t * f64::from(far.x + 90.0);
        assert!((along(from) - 100.0).abs() < 0.1 && (along(to) - 200.0).abs() < 0.1, "{from} {to}");
        assert_eq!(part_in(rect, rect.min, rect.max), Some([0.0, 1.0]));
        assert_eq!(part_in(rect, Pos2::new(0.0, 5.0), Pos2::new(200.0, 5.0)), None);
        assert_eq!(part_in(rect, Pos2::new(0.0, 55.0), Pos2::new(20.0, 75.0)), None);
        assert_eq!(part_in(rect, far, far), None);

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().with_clip_rect(rect);
            dashed(&painter, Pos2::new(-90.0, 35.0), far, Stroke::new(1.0, Color32::WHITE), 5.0, 4.0);
            dashed(&painter, far, Pos2::new(f32::NAN, 0.0), Stroke::new(1.0, Color32::WHITE), 5.0, 4.0);
        });
        out.textures_delta.clear();
        assert!((11..14).contains(&out.shapes.len()), "{}", out.shapes.len());
    }
}
