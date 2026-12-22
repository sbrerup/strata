//! A field for a block name. Names that contain what is typed appear below it, and the picture
//! at its start shows a block that exists.

use crate::gui::blocks::pictures::Pictures;
use crate::gui::controls::{ink, sunken, take_keys};
use crate::gui::editor::Editor;
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, Name, line, tip};
use egui::{
    Align2, CursorIcon, EventFilter, Key, Modifiers, PopupCloseBehavior, Rect, Response, RichText, Sense,
    TextEdit, Ui, UiBuilder, Vec2, vec2,
};
use strata_core::block::registry;
use strata_core::{Id, try_block};

const ROW: f32 = 28.0;
const SHOWN: f32 = 7.0;

/// The fields of one dialog. Only one of them offers names at a time.
#[derive(Default)]
pub struct Materials {
    offer: Option<Offer>,
    pictures: Pictures,
}
struct Offer {
    field: egui::Id,
    names: Vec<&'static str>,
    /// The row that Enter takes, and whether it has to be brought into sight.
    at: usize,
    moved: bool,
}
impl Offer {
    fn of(field: egui::Id, text: &str) -> Option<Self> {
        let part = text.trim().to_lowercase().replace(' ', "_");
        let part = part.strip_prefix("minecraft:").unwrap_or(&part);
        let mut names: Vec<_> =
            registry().keys().map(AsRef::as_ref).filter(|n: &&str| n.contains(part)).collect();
        // The names that begin with it are the most likely ones.
        names.sort_unstable_by_key(|n| (!n.starts_with(part), *n));
        let done = part.is_empty() || names.is_empty() || names == [part];
        (!done).then_some(Self { field, names, at: 0, moved: true })
    }
}
impl Materials {
    pub fn show(&mut self, ui: &mut Ui, ed: &Editor, name: &str, text: &mut String, width: f32) {
        self.field(ui, ed, name, text, width, "");
    }
    /// A field that can stay empty, with a cross to empty it.
    pub fn optional(
        &mut self,
        ui: &mut Ui,
        ed: &Editor,
        name: &str,
        text: &mut String,
        width: f32,
        hint: &str,
    ) {
        let response = self.field(ui, ed, name, text, width, hint);
        if !text.is_empty() && ui.is_enabled() {
            let place =
                Rect::from_center_size(response.rect.right_center() - vec2(16.0, 0.0), Vec2::splat(22.0));
            let clear = ui.interact(place, response.id.with("clear"), Sense::click());
            let color = if clear.hovered() { theme::BRIGHT } else { theme::MUTED };
            icons::paint(ui, Icon::Close, place.center(), 11.0, color);
            let clear = tip(clear.on_hover_cursor(CursorIcon::PointingHand), "Clear");
            if clear.named(&format!("{name}Clear")).clicked() {
                text.clear();
                self.offer = None;
                response.request_focus();
            }
        }
    }
    fn field(
        &mut self,
        ui: &mut Ui,
        ed: &Editor,
        name: &str,
        text: &mut String,
        width: f32,
        hint: &str,
    ) -> Response {
        let (_, rect) = ui.allocate_space(vec2(width, HEIGHT));
        let id = ui.scope_id().with(name);
        let focused = ui.memory(|m| m.has_focus(id));
        let mut taken = None;
        let open = self.offer.as_ref().is_some_and(|o| o.field == id);
        if focused {
            let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
            let (down, up) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp));
            if let Some(offer) = self.offer.as_mut().filter(|_| open) {
                let last = offer.names.len().saturating_sub(1);
                offer.at = (offer.at + down).min(last).saturating_sub(up);
                offer.moved |= down + up > 0;
                // While names are offered these keys belong to them, not to the dialog.
                if pressed(Key::Enter) > 0 {
                    taken = offer.names.get(offer.at).copied();
                } else if pressed(Key::Escape) > 0 {
                    self.offer = None;
                }
            } else if down > 0 {
                self.offer = Offer::of(id, text);
            }
        }

        let block = try_block(text.trim()).ok().filter(|id| id.options().is_some()).unwrap_or(Id::AIR);
        sunken(ui, rect, focused);
        let (left, right) =
            (if block.is_air() { 10.0 } else { 36.0 }, if hint.is_empty() { 6.0 } else { 30.0 });
        let inner = Rect::from_min_max(rect.min + vec2(left, 1.0), rect.max - vec2(right, 1.0));
        let edit = TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .hint_text(RichText::new(hint).color(theme::PLACEHOLDER))
            .text_color(ink(ui))
            .char_limit(400)
            .min_size(inner.size())
            .desired_width(inner.width())
            .event_filter(EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                tab: false,
                escape: open,
            });
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(name));
        child.spacing_mut().interact_size.y = inner.height();
        child.set_clip_rect(ui.clip_rect().intersect(inner));
        let response = child.add(edit);
        if response.gained_focus() {
            take_keys(&response, text);
        }
        if response.changed() {
            self.offer = Offer::of(id, text);
        }
        self.want(ed, ui, [block]);
        if !block.is_air() {
            self.pictures.paint(ui, block, rect.left_center() + vec2(19.0, 0.0));
        }
        let whole = response.with_new_rect(rect);
        if self.offer.as_ref().is_some_and(|o| o.field == id) {
            taken = taken.or(self.list(ui, ed, &whole));
        }
        if let Some(chosen) = taken {
            *text = chosen.to_owned();
            self.offer = None;
            whole.request_focus();
            take_keys(&whole, text);
        }
        whole.named(name)
    }
    fn want(&mut self, ed: &Editor, ui: &Ui, ids: impl IntoIterator<Item = Id>) {
        let side = (22.0 * ui.ctx().pixels_per_point()).round() as u32;
        let ids = ids.into_iter().filter(|id| !id.is_air());
        self.pictures.want(ui.ctx(), (&ed.assets, &ed.workers), side, ids, &[]);
    }
    /// The names below a field. Gives the one that was clicked.
    fn list(&mut self, ui: &Ui, ed: &Editor, field: &Response) -> Option<&'static str> {
        let mut offer = self.offer.take()?;
        let width = field.rect.width() - 12.0;
        let popup = egui::Popup::new(field.id.with("names"), ui.ctx().clone(), field.rect, ui.layer_id())
            .open(true)
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .gap(4.0)
            .width(width);
        let shown = popup.show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut area = egui::ScrollArea::vertical()
                .id_salt(field.id)
                .auto_shrink(false)
                .max_height(ROW * SHOWN.min(offer.names.len() as f32))
                .min_scrolled_height(0.0);
            if std::mem::take(&mut offer.moved) {
                let middle = (offer.at as f32 + 0.5) * ROW - SHOWN * ROW / 2.0;
                area = area.vertical_scroll_offset(middle.max(0.0));
            }
            let mut picked = None;
            area.show_rows(ui, ROW, offer.names.len(), |ui, seen| {
                let ids: Vec<_> =
                    seen.clone().map(|i| try_block(offer.names[i]).unwrap_or(Id::AIR)).collect();
                self.want(ed, ui, ids.iter().copied());
                for (i, id) in seen.zip(ids) {
                    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::CLICK);
                    if i == offer.at || row.hovered() {
                        ui.painter().rect_filled(rect, 4.0, theme::MENU_HOVER);
                    }
                    self.pictures.paint(ui, id, rect.left_center() + vec2(17.0, 0.0));
                    let at = rect.left_center() + vec2(36.0, 0.0);
                    let room = rect.width() - 44.0;
                    line(ui, at, Align2::LEFT_CENTER, offer.names[i], font(13.0, 400), theme::TEXT, room);
                    let row = row.on_hover_cursor(CursorIcon::PointingHand);
                    if row.named(offer.names[i]).clicked() {
                        picked = Some(offer.names[i]);
                    }
                }
            });
            picked
        });
        let over = |r: Rect| ui.ctx().pointer_interact_pos().is_some_and(|p| r.contains(p));
        let inside = over(field.rect) || shown.as_ref().is_some_and(|s| over(s.response.rect));
        // A press beside the field and its list hides the names.
        if inside || !ui.input(|i| i.pointer.any_pressed()) && field.has_focus() {
            self.offer = Some(offer);
        }
        shown.and_then(|s| s.inner)
    }
}
