//! Dialogs: framed areas inside the window that everything behind them waits for.

use super::controls;
use super::dialogs::modeling::live::Scenery;
use super::editor::Editor;
use super::icons::Icon;
use super::theme::{self, font};
use super::widgets::{Button, HEIGHT, Kind, Name, line};
use egui::{Align2, Color32, CornerRadius, Id, Key, LayerId, Order, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use strata_core::Area;

/// The smallest window leaves this much for a dialog.
pub const MOST: Vec2 = Vec2::new(948.0, 610.0);
const BAR: f32 = 38.0;
const SHADE: Color32 = Color32::from_black_alpha(96);

/// Everything about one dialog. `Editor::show_dialog` opens it.
pub trait Dialog {
    /// Its name in tests and for assistive technology.
    fn id(&self) -> &'static str;
    fn title(&self) -> String;
    /// Width of the content and its height, or 0 to be as high as the content.
    fn size(&self) -> Vec2 {
        Vec2::new(420.0, 0.0)
    }
    /// Draw the content and act on it. False closes the dialog.
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool;
    /// It is gone, after a button, Esc or the cross.
    fn closed(&mut self, _: &mut Editor) {}
    /// Darken what is behind it. Not for dialogs whose result shows in the view.
    fn dims(&self) -> bool {
        true
    }
    /// Nobody needs to see it yet. What is behind it waits all the same.
    fn unseen(&self) -> bool {
        false
    }
    /// Where it opens: 0 at the left, 1 at the right.
    fn side(&self) -> f32 {
        0.5
    }
    /// What Esc and the cross do. False keeps it open.
    fn dismiss(&mut self, _: &mut Editor) -> bool {
        true
    }
}
pub(super) struct Open {
    /// Out while it is being shown.
    dialog: Option<Box<dyn Dialog>>,
    id: &'static str,
    number: u64,
    /// How far it was dragged from the middle.
    moved: Vec2,
    size: Option<Vec2>,
    /// The size of the dialog and of the window that its place was chosen for. Until its size
    /// is certain, nobody sees it.
    placed: Option<(Vec2, Vec2)>,
    hidden: u8,
}
#[derive(Default)]
pub struct Dialogs {
    open: Vec<Open>,
    count: u64,
    /// The dialog that is being shown has just been opened, so it can take the keyboard.
    pub fresh: bool,
    /// The topmost one goes with the next frame, as with Esc.
    dismissed: bool,
}
impl Dialogs {
    pub fn any(&self) -> bool {
        !self.open.is_empty()
    }
    pub fn has(&self, id: &str) -> bool {
        self.open.iter().any(|d| d.id == id)
    }
    pub fn top(&self) -> Option<&'static str> {
        self.open.last().map(|d| d.id)
    }
    pub(super) fn dismiss(&mut self) {
        self.dismissed = true;
    }
}

/// What was chosen in the last row of a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    None,
    /// One of the buttons on the left.
    Left(usize),
    Cancel,
    Primary,
}
/// The last row of every dialog: other actions on the left, then Cancel, and the action
/// itself at the far right. Enter means that action.
pub struct Footer<'a> {
    pub left: &'a [(&'a str, bool)],
    pub cancel: &'a str,
    pub primary: &'a str,
    pub enabled: bool,
    /// Enter cancels, because the action cannot be taken back.
    pub careful: bool,
}
impl Default for Footer<'_> {
    fn default() -> Self {
        Self { left: &[], cancel: "Cancel", primary: "Apply", enabled: true, careful: false }
    }
}
impl Footer<'_> {
    pub fn show(self, ui: &mut Ui) -> Pressed {
        let mut pressed = Pressed::None;
        ui.add_space(6.0);
        let (_, row) = ui.allocate_space(Vec2::new(ui.available_width(), HEIGHT + 2.0));
        let mut x = row.min.x;
        for (i, (text, enabled)) in self.left.iter().enumerate() {
            let button = Button { text, kind: Kind::Boxed, enabled: *enabled, ..Button::default() };
            let rect = Rect::from_min_size(
                Pos2::new(x, row.min.y),
                Vec2::new(button.width(ui) + 24.0, row.height()),
            );
            if button.show(ui, rect).clicked() {
                pressed = Pressed::Left(i);
            }
            x = rect.max.x + 8.0;
        }
        let mut right = row.max.x;
        let mut last = |ui: &mut Ui, button: Button| {
            let width = (button.width(ui) + 30.0).max(76.0);
            let rect =
                Rect::from_min_size(Pos2::new(right - width, row.min.y), Vec2::new(width, row.height()));
            right = rect.min.x - 8.0;
            button.show(ui, rect).clicked()
        };
        if !self.primary.is_empty() {
            let kind = if self.careful { Kind::Boxed } else { Kind::Primary };
            let font = font(13.0, if self.careful { 550 } else { 700 });
            let button =
                Button { text: self.primary, kind, enabled: self.enabled, font, ..Button::default() };
            if last(ui, button) {
                pressed = Pressed::Primary;
            }
        }
        if !self.cancel.is_empty()
            && last(ui, Button { text: self.cancel, kind: Kind::Boxed, ..Button::default() })
        {
            pressed = Pressed::Cancel;
        }
        // A button with the focus answers Enter by itself, and a text of several lines keeps it.
        let free = ui.memory(|m| m.focused()).is_none();
        if free && pressed == Pressed::None && entered(ui) {
            pressed = match (self.careful, self.enabled && !self.primary.is_empty()) {
                (true, _) => Pressed::Cancel,
                (false, true) => Pressed::Primary,
                _ => Pressed::None,
            };
        }
        pressed
    }
}
/// Enter was pressed in this frame, in a field that ended with it or nowhere in particular.
/// A dialog below another one does not hear it.
pub fn entered(ui: &Ui) -> bool {
    let covered = ui.memory(|m| m.top_modal_layer().is_some_and(|top| top != ui.layer_id()));
    let enter =
        |e: &egui::Event| matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, repeat: false, .. });
    !covered && ui.is_enabled() && ui.input(|i| i.events.iter().any(enter))
}

impl Editor {
    pub fn show_dialog(&mut self, dialog: impl Dialog + 'static) {
        self.tools.stop();
        self.dialogs.count += 1;
        let number = self.dialogs.count;
        let id = dialog.id();
        self.dialogs.open.push(Open {
            dialog: Some(Box::new(dialog)),
            id,
            number,
            moved: Vec2::ZERO,
            size: None,
            placed: None,
            hidden: 0,
        });
        (self.workers.wake)();
    }
    /// Dialogs in the order they were opened, each over the one before.
    pub(super) fn show_dialogs(&mut self, ui: &mut Ui) {
        let screen = ui.max_rect();
        let mut i = 0;
        // One that opens now comes with the next frame. This one's keys were not meant for it.
        let newest = self.dialogs.count;
        while self.dialogs.open.get(i).is_some_and(|d| d.number <= newest) {
            let top = i + 1 == self.dialogs.open.len();
            let Some(mut dialog) = self.dialogs.open[i].dialog.take() else { break };
            let number = self.dialogs.open[i].number;
            let dismissed = top && std::mem::take(&mut self.dialogs.dismissed) && dialog.dismiss(self);
            let stays = !dismissed && self.show_one(ui, i, &mut *dialog, top, screen);
            // It may have opened others, which come after it.
            let at = self.dialogs.open.iter().position(|d| d.number == number);
            match at.filter(|_| stays) {
                Some(at) => {
                    self.dialogs.open[at].dialog = Some(dialog);
                    i = at + 1;
                }
                None => {
                    if let Some(at) = at {
                        self.dialogs.open.remove(at);
                    }
                    dialog.closed(self);
                    (self.workers.wake)();
                }
            }
        }
    }
    fn show_one(&mut self, ui: &Ui, i: usize, dialog: &mut dyn Dialog, top: bool, screen: Rect) -> bool {
        let ctx = ui.ctx().clone();
        let Open { number, moved, size: known, placed, .. } = self.dialogs.open[i];
        self.dialogs.fresh = known.is_none();
        let id = Id::unique(("dialog", number));
        let wish = dialog.size();
        let width = wish.x.min(screen.width() - 32.0);
        let most = screen.height() - 40.0;
        let size = known.unwrap_or(Vec2::new(width, if wish.y > 0.0 { wish.y + BAR } else { most * 0.6 }));
        // Nothing jumps when the content grows: the upper edge stays where it is.
        let free = screen.size() - placed.filter(|(_, s)| *s == screen.size()).map_or(size, |(size, _)| size);
        let mut corner =
            screen.min + Vec2::new((free.x - 24.0) * dialog.side() + 12.0, (free.y * 0.42).max(0.0)) + moved;
        if moved == Vec2::ZERO {
            corner.y = corner.y.min(screen.max.y - 8.0 - size.y);
        }
        corner.x = corner.x.min(screen.max.x - 60.0).max(screen.min.x + 60.0 - size.x);
        corner.y = corner.y.clamp(screen.min.y, (screen.max.y - BAR).max(screen.min.y));
        // What lies under a question is dimmed too, dialogs included.
        let over = |d: &Open| d.placed.is_some() && d.dialog.as_ref().is_some_and(|d| d.dims());
        let covered = self.dialogs.open[i + 1..].iter().any(over);
        if i == 0 && (covered || dialog.dims() && !dialog.unseen()) {
            let behind = ctx.layer_painter(LayerId::new(Order::Middle, Id::unique("behind dialogs")));
            behind.rect_filled(screen, 0.0, SHADE);
        }
        let area =
            egui::Area::new(id).order(Order::Foreground).fixed_pos(corner).constrain(false).fade_in(false);
        let mut stays = true;
        let shown = area.show(&ctx, |ui| {
            if top {
                ctx.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            }
            if placed.is_none() || dialog.unseen() {
                ui.set_opacity(0.0);
            }
            // Clicks beside it reach nothing that lies behind. Tab passes it by.
            ui.interact(screen, id.with("behind"), Sense::CLICK | Sense::DRAG);
            let frame = egui::Frame::new()
                .fill(theme::WINDOW)
                .stroke(Stroke::new(1.0, theme::CONTROL_LINE))
                .corner_radius(9)
                .shadow(ui.visuals().window_shadow);
            let shown = frame.show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (bar, drag) = ui.allocate_exact_size(Vec2::new(width, BAR), Sense::DRAG);
                let round = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
                ui.painter().rect_filled(bar, round, theme::HEADER);
                let at = bar.left_center() + Vec2::new(16.0, 0.0);
                line(
                    ui,
                    at,
                    Align2::LEFT_CENTER,
                    &dialog.title(),
                    font(13.0, 600),
                    theme::BRIGHT,
                    width - 70.0,
                );
                self.dialogs.open[i].moved += drag.drag_delta();
                let cross =
                    Rect::from_center_size(bar.right_center() - Vec2::new(21.0, 0.0), Vec2::splat(28.0));
                // Esc does the same, so Tab need not stop here.
                let close = Button {
                    icon: Some((Icon::Close, 13.0)),
                    name: "Close",
                    tip: "Close",
                    tab: false,
                    ..Button::default()
                };
                if close.show(ui, cross).clicked() {
                    stays = !dialog.dismiss(self);
                }
                let content = egui::Frame::new().inner_margin(egui::Margin {
                    left: 18,
                    right: 18,
                    top: 16,
                    bottom: 16,
                });
                content.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    let inside = Vec2::new(width - 36.0, (wish.y.min(most - BAR) - 32.0).max(0.0));
                    ui.set_width(inside.x);
                    if wish.y > 0.0 {
                        ui.set_height(inside.y);
                    }
                    stays &= dialog.show(ui, self);
                });
            });
            if covered {
                ui.painter().rect_filled(shown.response.rect, 9.0, SHADE);
            }
        });
        let size = shown.response.rect.size();
        let open = &mut self.dialogs.open[i];
        let grows = open.size.replace(size) != Some(size);
        open.hidden += u8::from(open.placed.is_none());
        // One that never comes to rest is shown all the same.
        if open.placed.is_none_or(|(_, s)| s != screen.size()) && (!grows || open.hidden > 5) {
            open.placed = Some((size, screen.size()));
            ctx.request_repaint();
        }
        if grows {
            ctx.request_repaint();
        }
        shown.response.named(dialog.id());
        let escape = top && ctx.input(|i| i.key_pressed(Key::Escape));
        if stays && escape && !ctx.any_popup_open() && !self.popup_was_open {
            stays = !dialog.dismiss(self);
        }
        stays
    }
}

/// How a question was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    /// Cancel, Esc or the cross.
    No,
    /// One of the other buttons.
    Other(usize),
}
/// A message or a question in Strata's own look.
#[derive(Clone, Debug, Default)]
pub struct Message {
    pub id: &'static str,
    pub title: String,
    pub text: String,
    /// More, in a quieter color.
    pub note: String,
    /// A long list, in a box that scrolls.
    pub details: String,
    pub yes: String,
    /// Empty when there is nothing to decide.
    pub no: String,
    pub other: Vec<String>,
    /// Enter means no.
    pub careful: bool,
    /// What it is about. That stays in sight beside the message.
    pub place: Option<Area>,
}
impl Message {
    pub fn new(title: &str, text: impl Into<String>) -> Self {
        let id = "message";
        Self { id, title: title.into(), text: text.into(), yes: "OK".into(), ..Self::default() }
    }
    pub fn id(mut self, id: &'static str) -> Self {
        self.id = id;
        self
    }
    pub fn note(mut self, text: impl Into<String>) -> Self {
        self.note = text.into();
        self
    }
    pub fn details(mut self, text: impl Into<String>) -> Self {
        self.details = text.into();
        self
    }
    pub fn buttons(mut self, yes: &str, no: &str) -> Self {
        (self.yes, self.no) = (yes.into(), no.into());
        self
    }
    pub fn other(mut self, text: &str) -> Self {
        self.other.push(text.into());
        self
    }
    pub fn careful(mut self) -> Self {
        self.careful = true;
        self
    }
}
struct Asked {
    message: Message,
    answer: Answer,
    then: Option<Box<dyn FnOnce(&mut Editor, Answer)>>,
    scenery: Option<Scenery>,
}
impl Dialog for Asked {
    fn id(&self) -> &'static str {
        self.message.id
    }
    fn title(&self) -> String {
        self.message.title.clone()
    }
    fn size(&self) -> Vec2 {
        let long =
            self.message.text.len() + self.message.note.len() > 160 || !self.message.details.is_empty();
        Vec2::new(if long { 500.0 } else { 430.0 }, 0.0)
    }
    fn dims(&self) -> bool {
        self.message.place.is_none()
    }
    fn side(&self) -> f32 {
        if self.message.place.is_some() { 1.0 } else { 0.5 }
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let m = &self.message;
        if let Some(place) = m.place {
            let scenery = self.scenery.get_or_insert_with(|| Scenery::new(ed));
            scenery.open(ui, ed);
            scenery.uncover(ui, ed, place);
        }
        controls::note(ui, &m.text, theme::TEXT);
        if !m.note.is_empty() {
            controls::muted(ui, &m.note);
        }
        if !m.details.is_empty() {
            let frame =
                egui::Frame::new().fill(theme::LIST).stroke(Stroke::new(1.0, theme::LINE)).corner_radius(6);
            frame.inner_margin(10).show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                    controls::tiny(ui, &m.details);
                });
            });
        }
        let left: Vec<_> = m.other.iter().map(|t| (t.as_str(), true)).collect();
        let footer =
            Footer { left: &left, cancel: &m.no, primary: &m.yes, enabled: true, careful: m.careful };
        self.answer = match footer.show(ui) {
            Pressed::None => return true,
            Pressed::Left(i) => Answer::Other(i),
            Pressed::Cancel => Answer::No,
            Pressed::Primary => Answer::Yes,
        };
        false
    }
    fn closed(&mut self, ed: &mut Editor) {
        if let Some(mut scenery) = self.scenery.take() {
            scenery.close(ed, false);
        }
        if let Some(then) = self.then.take() {
            then(ed, self.answer);
        }
    }
}
impl Editor {
    pub fn ask(&mut self, message: Message, then: impl FnOnce(&mut Editor, Answer) + 'static) {
        self.show_dialog(Asked { message, answer: Answer::No, then: Some(Box::new(then)), scenery: None });
    }
    /// Something did not work.
    pub fn warn(&mut self, text: impl Into<String>) {
        self.ask(Message::new("Strata", text), |_, _| ());
    }
}
