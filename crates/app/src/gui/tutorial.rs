//! The builder tutorial beside the model: lessons in steps, with a picture and a check.

mod pictures;
mod text;

use super::chrome;
use super::controls;
use super::dialog::{Dialog, Footer, Pressed};
use super::editor::{Editor, Frame};
use super::icons::Icon;
use super::theme::{self, font};
use super::widgets::{Button, HEIGHT, Kind, Name, icon_button, line, tip, vertical_line};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Label, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, vec2,
};
use pictures::Pictures;
use text::{LESSONS, Step};

const WIDTH: f32 = 336.0;
const WIDTHS: std::ops::RangeInclusive<f32> = 296.0..=408.0;
/// In a narrower window the tutorial floats over the view.
const WIDE: f32 = 1300.0;
const TITLE: f32 = 36.0;
const MARGIN: f32 = 14.0;

#[derive(Default)]
pub struct State {
    pub open: bool,
    lesson: usize,
    step: usize,
    /// Another step begins at its top.
    fresh: bool,
    offset: f32,
    /// How much wider than usual it was dragged.
    wider: f32,
    /// How far the floating panel was dragged.
    moved: Vec2,
    pictures: Pictures,
}
impl State {
    fn current(&self) -> Option<&'static Step> {
        LESSONS.get(self.lesson)?.steps.get(self.step)
    }
    fn go(&mut self, lesson: usize, step: usize) {
        (self.lesson, self.step, self.fresh) = (lesson, step, true);
    }
    fn back(&mut self) {
        if self.step > 0 {
            self.go(self.lesson, self.step - 1);
        } else if self.lesson > 0 {
            let lesson = self.lesson - 1;
            self.go(lesson, LESSONS[lesson].steps.len() - 1);
        }
    }
    fn next(&mut self) {
        match LESSONS.get(self.lesson) {
            Some(lesson) if self.step + 1 < lesson.steps.len() => self.go(self.lesson, self.step + 1),
            Some(_) if self.lesson + 1 < LESSONS.len() => self.go(self.lesson + 1, 0),
            _ => self.open = false,
        }
    }
    /// The step after this one, whose picture is prepared.
    fn following(&self) -> Option<&'static Step> {
        let lesson = LESSONS.get(self.lesson)?;
        lesson.steps.get(self.step + 1).or_else(|| LESSONS.get(self.lesson + 1)?.steps.first())
    }
}

pub fn open(ed: &mut Editor) {
    ed.tutorial.open = true;
    (ed.workers.wake)();
}
/// The width that the tutorial takes from a window.
pub fn docked(ed: &Editor, window: f32) -> f32 {
    if ed.tutorial.open && window >= WIDE { WIDTH + ed.tutorial.wider } else { 0.0 }
}
pub fn show(ed: &mut Editor, ui: &mut Ui, _: &Frame) {
    let rect = ui.max_rect();
    if rect.width() < *WIDTHS.start() - 1.0 {
        return float(ed, ui);
    }
    ui.painter().rect_filled(rect, 0.0, theme::WINDOW);
    title(ed, ui, Rect::from_min_size(rect.min, vec2(rect.width(), TITLE)));
    content(ed, ui, Rect::from_min_max(rect.min + vec2(0.0, TITLE), rect.max));
    vertical_line(ui, rect.max.x - 1.0, rect.min.y..rect.max.y, theme::LINE);
    let edge = Rect::from_min_max(egui::pos2(rect.max.x - 6.0, rect.min.y), rect.max);
    let edge = ui.interact(edge, ui.scope_id().with("edge"), Sense::DRAG);
    if edge.dragged()
        && let Some(at) = edge.interact_pointer_pos()
    {
        let width = (at.x - rect.min.x).round().clamp(*WIDTHS.start(), *WIDTHS.end());
        ed.tutorial.wider = width - WIDTH;
    }
    edge.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal).named("tutorialEdge");
}
/// In front of the view, beside the tools. Its title moves it.
fn float(ed: &mut Editor, ui: &Ui) {
    let screen = ui.ctx().content_rect();
    let size = vec2(WIDTH, (screen.height() - 90.0).min(690.0));
    let start = screen.min + vec2(chrome::RAIL + 9.0, chrome::HEADER + 9.0);
    let most = (screen.max - size - vec2(4.0, 4.0)).max(screen.min);
    let at = (start + ed.tutorial.moved)
        .clamp(screen.min + vec2(4.0, chrome::HEADER + 4.0).min(most - screen.min), most);
    ed.tutorial.moved = at - start;
    let area = egui::Area::new(egui::Id::unique("tutorial panel")).order(egui::Order::Middle);
    area.fixed_pos(at).constrain(false).fade_in(false).show(ui.ctx(), |ui| {
        let (rect, _) = ui.allocate_exact_size(size, Sense::CLICK);
        ui.painter().add(ui.visuals().window_shadow.as_shape(rect, 9));
        let edge = Stroke::new(1.0, theme::CONTROL_LINE);
        ui.painter().rect(rect, 9.0, theme::WINDOW, edge, StrokeKind::Inside);
        let bar = Rect::from_min_size(rect.min, vec2(size.x, TITLE));
        let drag = ui.interact(bar, ui.scope_id().with("title"), Sense::DRAG);
        ed.tutorial.moved += drag.drag_delta();
        title(ed, ui, bar);
        content(ed, ui, Rect::from_min_max(rect.min + vec2(0.0, TITLE), rect.max));
    });
}
fn title(ed: &mut Editor, ui: &mut Ui, bar: Rect) {
    let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
    let floating = ed.tutorial.moved != Vec2::ZERO || bar.min.x > 0.0;
    let round = if floating { round } else { CornerRadius::ZERO };
    ui.painter().rect_filled(bar.shrink(if floating { 1.0 } else { 0.0 }), round, theme::HEADER);
    let at = bar.left_center() + vec2(MARGIN, 0.0);
    line(ui, at, Align2::LEFT_CENTER, "Builder tutorial", font(13.0, 600), theme::BRIGHT, 200.0);
    let cross = Rect::from_center_size(bar.right_center() - vec2(20.0, 0.0), Vec2::splat(28.0));
    if icon_button(ui, cross, Icon::Close, 13.0, false, true, "Close tutorial").clicked() {
        ed.tutorial.open = false;
    }
}

fn content(ed: &mut Editor, ui: &mut Ui, rect: Rect) {
    ui.interact(rect, ui.scope_id().with("tutorialDock"), Sense::hover()).named("tutorialDock");
    let inner = rect.shrink(MARGIN);
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(inner).id_salt("tutorial"));
    ui.spacing_mut().item_spacing = vec2(8.0, 12.0);
    let width = inner.width();
    let before = (ed.tutorial.lesson, ed.tutorial.step);
    let lessons = || LESSONS.iter().enumerate();
    let titles: Vec<_> = lessons().map(|(i, l)| format!("{}.  {}", i + 1, l.title)).collect();
    let mut lesson = ed.tutorial.lesson;
    if controls::combo(ui, "tutorialLesson", &mut lesson, &titles, width) {
        ed.tutorial.go(lesson, 0);
    }

    let step = ed.tutorial.current();
    let count = LESSONS.get(ed.tutorial.lesson).map_or(0, |l| l.steps.len());
    let number = ed.tutorial.step + 1;
    let (_, row) = ui.allocate_space(vec2(width, 14.0));
    if step.is_some() {
        let color = theme::rgb(0x7b_df_c2);
        let text = format!("STEP {number} OF {count}");
        let end = line(ui, row.left_center(), Align2::LEFT_CENTER, &text, font(11.0, 700), color, width);
        let bar = Rect::from_min_max(
            egui::pos2(end.max.x + 10.0, row.center().y - 2.0),
            egui::pos2(row.max.x, row.center().y + 2.0),
        );
        let ui = &mut ui.new_child(UiBuilder::new().max_rect(bar).id_salt("progress"));
        controls::progress(ui, number as f32 / count.max(1) as f32, bar.width());
    }

    let height = inner.max.y - ui.cursor().min.y - HEIGHT - 14.0;
    let (_, page) = ui.allocate_space(vec2(width, height));
    show_step(ed, ui, page, step);

    let ends = Rect::from_min_max(egui::pos2(inner.min.x, inner.max.y - HEIGHT - 2.0), inner.max);
    let (left, right) = ends.split_left_right_at_x(ends.min.x + 76.0);
    let back = Button {
        text: "Back",
        name: "tutorialBack",
        kind: Kind::Boxed,
        enabled: before != (0, 0) && step.is_some(),
        ..Button::default()
    };
    if back.show(ui, left).clicked() {
        ed.tutorial.back();
    }
    let last = ed.tutorial.lesson + 1 >= LESSONS.len();
    let next = Button {
        text: match (number < count, last) {
            (true, _) => "Next step",
            (_, false) => "Next lesson",
            _ => "Finish",
        },
        name: "tutorialNext",
        kind: Kind::Primary,
        font: font(13.0, 700),
        enabled: step.is_some(),
        ..Button::default()
    };
    if next.show(ui, right.with_min_x(right.min.x + 8.0)).clicked() {
        ed.tutorial.next();
    }
    if before != (ed.tutorial.lesson, ed.tutorial.step) {
        // The next key is for the view.
        ui.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
        (ed.workers.wake)();
    }
}
fn show_step(ed: &mut Editor, ui: &mut Ui, page: Rect, step: Option<&'static Step>) {
    let page = page.with_max_x(page.max.x + MARGIN - 4.0);
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(page).id_salt("page"));
    let mut area = ScrollArea::vertical().auto_shrink(false).max_height(page.height());
    // A dialog that the step is about must not keep the rest of the step out of reach.
    if ed.dialogs.any() && ui.input(|i| i.pointer.hover_pos().is_some_and(|p| page.contains(p))) {
        let wheel = ui.input(|i| i.smooth_scroll_delta().y);
        area = area.vertical_scroll_offset((ed.tutorial.offset - wheel).max(0.0));
    }
    if std::mem::take(&mut ed.tutorial.fresh) {
        area = area.vertical_scroll_offset(0.0);
    }
    let out = area.show(ui, |ui| {
        let width = page.width() - 17.0;
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 13.0;
        let heading = step.map_or("Tutorial unavailable", |s| s.title.as_str());
        let heading = egui::RichText::new(heading).font(font(20.0, 700)).color(theme::BRIGHT);
        ui.add(Label::new(heading).wrap()).named("tutorialTitle");
        let Some(step) = step else { return };
        if let Some((file, alt)) = &step.picture {
            picture(ed, ui, width, file, alt);
        }
        for paragraph in &step.body {
            ui.add(Label::new(text::layout(paragraph, 15.0, 22.0, theme::TEXT)).wrap());
        }
        let color = theme::rgb(0xb6_f2_df);
        let mut job = text::layout(&step.check, 14.0, 20.0, color);
        job.wrap.max_width = width - 23.0;
        let galley = ui.painter().layout_job(job);
        let (_, rect) = ui.allocate_space(vec2(width, galley.size().y + 20.0));
        ui.painter().rect_filled(rect, 3.0, theme::rgb(0x1e_38_34));
        ui.painter().rect_filled(rect.with_max_x(rect.min.x + 3.0), 0.0, theme::rgb(0x65_e4_bc));
        ui.painter().galley(rect.min + vec2(13.0, 10.0), galley, color);
        let check = ui.interact(rect, ui.scope_id().with("check"), Sense::hover());
        check.widget_info(|| WidgetInfo::labeled(egui::Role::Note, true, &step.check));
        check.named("tutorialCheck");
        ui.add_space(2.0);
    });
    ed.tutorial.offset = out.state.clamped_offset().y;
}
/// The sides of a picture in pixels, as large as fits.
fn fitted(natural: [u32; 2], room: Vec2, scale: f32) -> [u32; 2] {
    let [w, h] = natural.map(|n| n as f32);
    let by = (room.x / w).min(room.y / h) * scale;
    [w, h].map(|n| (n * by).round().max(1.0) as u32)
}
fn thumbnail(ed: &mut Editor, ui: &Ui, width: f32, file: &str) -> Option<(egui::TextureHandle, Vec2)> {
    let scale = ui.ctx().pixels_per_point();
    let natural = pictures::natural(file)?;
    let room = vec2(264.0, 164.0) * (width / 291.0).max(1.0);
    let size = fitted(natural, room.min(natural.map(|n| n as f32).into()), scale);
    let texture = ed.tutorial.pictures.get(ui.ctx(), &ed.workers, file, false, size)?;
    Some((texture, Vec2::from(size.map(|n| n as f32)) / scale))
}
/// Exactly on the pixels of the screen, so that nothing is blurred.
fn paint(ui: &Ui, texture: &egui::TextureHandle, center: Pos2, size: Vec2) {
    let scale = ui.ctx().pixels_per_point();
    let corner = center - size / 2.0;
    let corner = egui::pos2((corner.x * scale).round() / scale, (corner.y * scale).round() / scale);
    let whole = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().image(texture.id(), Rect::from_min_size(corner, size), whole, Color32::WHITE);
}
fn picture(ed: &mut Editor, ui: &mut Ui, width: f32, file: &str, alt: &str) {
    let Some(natural) = pictures::natural(file) else { return };
    let scale = ui.ctx().pixels_per_point();
    let room = vec2(264.0, 164.0) * (width / 291.0).max(1.0);
    let height = fitted(natural, room.min(natural.map(|n| n as f32).into()), scale)[1] as f32 / scale;
    let (rect, response) = ui.allocate_exact_size(vec2(width, (height + 8.0).ceil()), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, format!("Enlarge image · {alt}")));
    let lit = response.hovered() || response.has_focus();
    let edge = theme::rgb(if lit { 0x65_e4_bc } else { 0x37_3e_47 });
    ui.painter().rect(rect, 3.0, theme::rgb(0x15_19_1e), Stroke::new(1.0, edge), StrokeKind::Inside);
    if let Some((texture, size)) = thumbnail(ed, ui, width, file) {
        paint(ui, &texture, rect.center(), size);
        // The picture of the next step is ready before it is wanted.
        if let Some((next, _)) = ed.tutorial.following().and_then(|s| s.picture.as_ref()) {
            thumbnail(ed, ui, width, next);
        }
    }
    let response =
        tip(response.on_hover_cursor(CursorIcon::PointingHand), &format!("{alt}\nClick to enlarge"));
    if response.named("tutorialImage").clicked() {
        ed.show_dialog(Enlarged { file: file.into(), alt: alt.into(), size: Vec2::splat(300.0) });
    }
}

/// A picture as large as the window allows, but not larger than it is.
struct Enlarged {
    file: String,
    alt: String,
    size: Vec2,
}
impl Dialog for Enlarged {
    fn id(&self) -> &'static str {
        "tutorialPicture"
    }
    fn title(&self) -> String {
        self.alt.clone()
    }
    fn size(&self) -> Vec2 {
        vec2(self.size.x + 36.0, 0.0)
    }
    fn closed(&mut self, ed: &mut Editor) {
        ed.tutorial.pictures.forget_large();
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let Some(natural) = pictures::natural(&self.file) else { return false };
        let ctx = ui.ctx().clone();
        let (scale, screen) = (ctx.pixels_per_point(), ctx.content_rect().size());
        let room = vec2(screen.x * 0.82, (screen.y * 0.82).min(screen.y - 170.0)).max(Vec2::splat(120.0));
        let size = fitted(natural, room.min(natural.map(|n| n as f32).into()), scale);
        let points = Vec2::from(size.map(|n| n as f32)) / scale;
        if self.size != points {
            self.size = points;
            ctx.request_repaint();
        }
        let (_, rect) = ui.allocate_space(points);
        if let Some(texture) = ed.tutorial.pictures.get(&ctx, &ed.workers, &self.file, true, size) {
            paint(ui, &texture, rect.center(), points);
        }
        Footer { cancel: "Close", primary: "", ..Footer::default() }.show(ui) == Pressed::None
    }
}
