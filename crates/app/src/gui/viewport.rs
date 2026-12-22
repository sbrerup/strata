//! The 3D view: it hands input to the tools and says what to draw.

use super::commands;
use super::editor::{Editor, Frame};
use super::keys;
use super::outline::{self, Eye};
use super::theme::{self, font};
use super::{ghost, play};
use egui::{
    Align2, Color32, CursorIcon, Event as Ui2, Key as K, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke,
    Ui,
};
use glam::DVec2;
use strata_edit::camera::{self, Mode};
use strata_edit::{Button, Cursor, Event, Key, Mods};
use strata_render::{Backdrop, Loose, View};

#[derive(Debug, Default)]
pub struct Viewport {
    /// In points of the window.
    pub rect: Option<Rect>,
    /// The upper left corner in physical pixels.
    corner: (u32, u32),
    /// The size in physical pixels.
    size: DVec2,
    scale: f64,
    eye: glam::DVec3,
    mods: Modifiers,
    /// Keys go to the tools. Otherwise a field, menu or dialog has them.
    listens: bool,
    /// The pointer is over the view, or was pressed there.
    inside: bool,
    ghost: ghost::Cache,
}
/// What the renderer needs for one frame.
#[derive(Clone)]
pub struct Look {
    pub view: View,
    pub backdrop: Backdrop,
    pub loose: Vec<Loose>,
    pub corner: (u32, u32),
}

pub fn mods(m: Modifiers) -> Mods {
    Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.mac_cmd }
}
pub fn button(b: PointerButton) -> Option<Button> {
    Some(match b {
        PointerButton::Primary => Button::Left,
        PointerButton::Middle => Button::Middle,
        PointerButton::Secondary => Button::Right,
        _ => return None,
    })
}
/// A key as the tools know it. Brackets count wherever they are: at their place on an
/// American keyboard, or as the character that another layout gives. Digits also count
/// where Shift or another layout makes a sign of them, except the slash that searches.
pub fn key(key: K, physical: Option<K>) -> Option<Key> {
    Some(match key {
        K::Space => Key::Space,
        K::Escape => Key::Escape,
        K::Delete => Key::Delete,
        K::Home => Key::Home,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::OpenBracket => Key::BracketLeft,
        K::CloseBracket => Key::BracketRight,
        _ if physical == Some(K::OpenBracket) => Key::BracketLeft,
        _ if physical == Some(K::CloseBracket) => Key::BracketRight,
        key => {
            let name = key.name();
            let mut letters = name.chars();
            match (letters.next(), letters.next()) {
                (Some(c @ 'A'..='Z'), None) => Key::Letter(c),
                (Some(c @ '0'..='9'), None) => Key::Digit(c as u8 - b'0'),
                (Some('F'), Some('0'..='9')) => Key::F(name[1..].parse().ok()?),
                _ if key == K::Slash => return None,
                _ => return keys::digit(physical),
            }
        }
    })
}
/// Notches of a mouse wheel.
pub fn notches(unit: egui::MouseWheelUnit, delta: egui::Vec2, scale: f64) -> f64 {
    match unit {
        egui::MouseWheelUnit::Point => f64::from(delta.y) / 80.0 * scale,
        _ => f64::from(delta.y),
    }
}

impl Editor {
    fn tell(&mut self, m: Modifiers, event: Event) -> bool {
        self.with(|tools, cx| tools.event(cx, mods(m), event))
    }
    /// Lock and hide the pointer, and read the raw movement of the mouse.
    pub fn locks_pointer(&self) -> bool {
        self.play.as_ref().map_or_else(|| self.tools.locks_pointer(), play::Play::locks_pointer)
    }

    pub fn viewport(&mut self, ui: &mut Ui, frame: &Frame) {
        let rect = ui.max_rect();
        let scale = f64::from(ui.ctx().pixels_per_point());
        let whole = |n: f32| (f64::from(n) * scale).round();
        let corner = DVec2::new(whole(rect.min.x), whole(rect.min.y));
        let size = (DVec2::new(whole(rect.max.x), whole(rect.max.y)) - corner).max(DVec2::ONE);
        let v = &mut self.viewport;
        (v.rect, v.corner, v.size, v.scale) = (Some(rect), (corner.x as u32, corner.y as u32), size, scale);
        if self.play.is_some() {
            return play::frame(self, ui, frame);
        }
        (self.tools.camera.size, self.tools.camera.scale) = (size, scale);
        if std::mem::take(&mut self.first_view) {
            self.with(|tools, cx| tools.first_view(cx.world, cx.boxes));
        }

        let area = ui.interact(rect, ui.scope_id().with("viewport"), Sense::CLICK | Sense::DRAG);
        area.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "3D view"));
        // Not over the bars that float on it, which are below the pointer first.
        let over = area.hovered();
        // Exactly the pixel under the pointer, counted from the corner of the view.
        let pixel = |p: Pos2| DVec2::new(f64::from(p.x), f64::from(p.y)) * scale - corner - 0.5;
        let events = ui.input(|i| i.events.clone());
        self.listen(ui);
        let turns = self.tools.locks_pointer();
        if turns {
            self.tell(self.viewport.mods, Event::Motion(frame.turned));
        }
        let mut done = 0.0;
        let mut used = vec![false; events.len()];
        for (i, event) in events.iter().enumerate() {
            // Movement between two events happens between them, not all at the end.
            let at = frame.times.get(i).map_or(done, |t| t.clamp(done, 1.0));
            self.advance((at - done) * frame.dt);
            done = at;
            self.modifiers(event);
            let m = self.viewport.mods;
            match event {
                Ui2::PointerMoved(p) => {
                    self.viewport.inside = over;
                    if self.viewport.inside || self.tools.busy() || self.tools.steering() {
                        self.tell(m, Event::Move(pixel(*p)));
                    } else {
                        self.tell(m, Event::Leave);
                    }
                }
                Ui2::PointerButton { pos, button: b, pressed, .. } => {
                    let Some(b) = button(*b) else { continue };
                    if !pressed {
                        self.tell(m, Event::Release(b, pixel(*pos)));
                    } else if over && !self.popup_was_open && !self.dialogs.any() {
                        // A click on the build takes the keys back from a field.
                        ui.memory_mut(|m| m.focused().inspect(|id| m.surrender_focus(*id)));
                        self.viewport.listens = true;
                        self.tell(m, Event::Press(b, pixel(*pos)));
                    }
                }
                Ui2::MouseWheel { unit, delta, .. } => {
                    if area.contains_pointer() && !self.popup_was_open && !self.dialogs.any() {
                        self.tell(m, Event::Wheel(notches(*unit, *delta, scale)));
                    }
                }
                Ui2::Key { key: k, physical_key, pressed, repeat, .. } => {
                    used[i] = self.press(ui, *k, *physical_key, *pressed, *repeat);
                }
                Ui2::PointerGone if !self.tools.busy() && !self.tools.steering() => {
                    self.tell(m, Event::Leave);
                }
                Ui2::WindowFocused(false) => {
                    self.viewport.mods = Modifiers::NONE;
                    self.tell(Modifiers::NONE, Event::FocusLost);
                }
                _ => {}
            }
        }
        if !turns && self.tools.locks_pointer() {
            // The mouse went on after the press that begins the turn.
            self.tell(self.viewport.mods, Event::Motion(frame.turned));
        }
        self.advance((1.0 - done) * frame.dt);
        if used.contains(&true) {
            // Fields must not act on them as well.
            ui.input_mut(|i| {
                let mut used = used.iter();
                i.events.retain(|_| used.next() != Some(&true));
            });
        }
        self.with(|tools, cx| tools.refresh(cx.world, cx.boxes));
        self.show_cursor(ui, over);
        self.overlay(ui, rect, scale);
    }
    fn advance(&mut self, seconds: f64) {
        if seconds > 0.0 {
            self.with(|tools, cx| tools.advance(cx, seconds));
        }
    }
    /// Find out who has the keys. The tools let go of everything when it is not them.
    fn listen(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        // Esc ends the input in a field and does nothing else. The field has let go already.
        let ended = !self.viewport.listens && ui.input(|i| i.key_pressed(K::Escape));
        let listens = !ended
            && !ctx.text_edit_focused()
            && !self.popup_was_open
            && !self.dialogs.any()
            && !self.tools.waiting();
        if self.viewport.listens && !listens {
            self.tell(self.viewport.mods, Event::FocusLost);
        }
        self.viewport.listens = listens;
    }
    /// Shift, Ctrl and Alt change what the tool would do at once.
    fn modifiers(&mut self, event: &Ui2) {
        let now = match event {
            Ui2::ModifiersChanged(m) => *m,
            Ui2::Key { modifiers, .. }
            | Ui2::PointerButton { modifiers, .. }
            | Ui2::MouseWheel { modifiers, .. } => *modifiers,
            _ => return,
        };
        let before = std::mem::replace(&mut self.viewport.mods, now);
        if before == now {
            return;
        }
        if before.shift != now.shift {
            if !now.shift {
                self.tell(now, Event::KeyUp(Key::Shift));
            } else if self.viewport.listens {
                self.tell(now, Event::KeyDown { key: Key::Shift, repeat: false });
            }
        }
        self.tell(now, Event::Mods);
    }
    /// A key went down or up. True when it was used here.
    fn press(&mut self, ui: &Ui, k: K, physical: Option<K>, down: bool, repeat: bool) -> bool {
        let mut m = self.viewport.mods;
        let flies = self.tools.steering() || (self.tools.camera.free() && !m.ctrl);
        let placed = keys::placed(k, physical);
        // Shift goes down while flying, so there Shift+7 is a slot rather than a slash.
        let known = if flies && (k != K::Slash || self.tools.flying()) { placed } else { key(k, physical) };
        if matches!(known, Some(Key::BracketLeft | Key::BracketRight)) {
            // Many keyboards need AltGr for these, which arrives as Ctrl and Alt.
            (m.ctrl, m.alt, m.command) = (false, false, false);
        }
        if !down {
            // Flight may have begun or ended since it was pressed.
            for known in [key(k, physical), placed].into_iter().flatten() {
                self.tell(m, Event::KeyUp(known));
            }
            return false;
        }
        let blocked = self.dialogs.any() || self.popup_was_open || self.tools.waiting();
        if m.alt && !m.ctrl && !m.shift && !blocked && !self.tools.steering() && !self.tools.busy() {
            // The letters of the menus come before the tools, which use some of them too.
            if let Some(i) = commands::MENUS.iter().position(|(name, _)| k.name() == &name[..1]) {
                self.header.open = Some(i);
                return true;
            }
        }
        // Something reached with Tab keeps the keys that work on it.
        let reached = ui.memory(|m| m.focused()).is_some();
        let its_own = matches!(
            k,
            K::Space
                | K::Enter
                | K::Tab
                | K::ArrowLeft
                | K::ArrowRight
                | K::ArrowUp
                | K::ArrowDown
                | K::Escape
        ) || k == K::F && m.is_none() && super::float::slot_has_keys(ui);
        let listens = self.viewport.listens && !self.dialogs.any() && !(reached && its_own);
        if listens
            && let Some(known) = known
            && self.tell(m, Event::KeyDown { key: known, repeat })
        {
            return true;
        }
        if repeat || blocked {
            return false;
        }
        if self.tools.busy() {
            // Saving keeps the stroke. Everything else waits until it is finished.
            if k == K::S && m.ctrl {
                self.finish_stroke();
                self.save(m.shift);
            }
            return m.ctrl;
        }
        let Some(c) = commands::of(k, m).filter(|c| listens || c.everywhere) else { return false };
        if (c.when)(self) {
            (c.run)(self);
        } else {
            self.toast(c.why);
        }
        true
    }

    fn show_cursor(&self, ui: &Ui, over: bool) {
        let held = self.tools.busy() || self.tools.steering();
        if self.locks_pointer() {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else if over || held {
            ui.ctx().set_cursor_icon(match self.tools.cursor() {
                // The window shows its own fine cross for this one.
                Cursor::Precise => CursorIcon::Crosshair,
                Cursor::OpenHand => CursorIcon::Grab,
                Cursor::ClosedHand => CursorIcon::Grabbing,
                Cursor::Pointing => CursorIcon::PointingHand,
            });
        }
    }
    fn overlay(&self, ui: &Ui, rect: Rect, scale: f64) {
        let view = self.tools.camera.view(&self.tools.planes);
        let painter = ui.painter_at(rect);
        let eye = Eye { view: &view, corner: rect.min, scale };
        let look = self.assets.look();
        for marks in self.marks.values() {
            outline::draw(&painter, &eye, &look, marks);
        }
        super::details::overlay(self, &painter, &eye);
        outline::draw(&painter, &eye, &look, &self.tools.marks(&self.world));
        if let Some(label) = self.tools.label(&self.world) {
            let widest = rect.width() - 48.0;
            let width = outline::label_width(&painter, &label.text, widest - 24.0);
            let size = DVec2::new(f64::from(width), 29.0) * scale;
            if let Some(at) = self.tools.label_place(size) {
                let at = rect.min + egui::vec2((at.x / scale) as f32, (at.y / scale) as f32);
                outline::label(&painter, at, &label.text, outline::color(label.color), widest - 24.0);
            }
        }
        self.gizmo(&painter, rect, scale, &view);
    }
    /// The three axes at the upper right. The end nearest to the eye is drawn last.
    fn gizmo(&self, painter: &egui::Painter, rect: Rect, scale: f64, view: &camera::View) {
        let gizmo = self.tools.gizmo();
        let place = |p: DVec2| rect.min + egui::vec2((p.x / scale) as f32, (p.y / scale) as f32);
        let center = place(gizmo.center);
        let mut ends: Vec<_> =
            (0..3).flat_map(|a| [(view.forward[a], a, true), (-view.forward[a], a, false)]).collect();
        ends.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, axis, positive) in ends {
            let color = theme::AXES[axis];
            let tip = place(gizmo.tips[axis]);
            if !positive {
                let dim = |k: f32| {
                    let c = |n: u8| (f32::from(n) / k) as u8;
                    Color32::from_rgb(c(color.r()), c(color.g()), c(color.b()))
                };
                let tip = center - (tip - center);
                painter.line_segment([center, tip], Stroke::new(1.6, dim(1.55)));
                painter.circle_filled(tip, 3.8, dim(1.4));
                continue;
            }
            painter.line_segment([center, tip], Stroke::new(2.0, color));
            if gizmo.hover == Some(axis) {
                painter.circle(tip, 12.0, color, Stroke::new(2.0, Color32::WHITE));
            } else {
                painter.circle_filled(tip, 9.5, color);
            }
            let letter = ["X", "Y", "Z"][axis];
            painter.text(tip, Align2::CENTER_CENTER, letter, font(11.0, 700), theme::rgb(0x16_1d_22));
        }
    }

    pub fn look(&mut self) -> Look {
        let playing = self.play.is_some();
        let view = match &self.play {
            Some(play) => play.view(self.viewport.size),
            None => self.tools.camera.view(&self.tools.planes),
        };
        self.viewport.eye = view.eye;
        let planes = &self.tools.planes;
        let ceiling = (planes.cut && !playing).then_some(planes.origin.y);
        let mirror = if playing { Default::default() } else { self.tools.mirror() };
        let picture = View {
            size: (view.size.x as u32, view.size.y as u32),
            eye: view.eye,
            target: view.target,
            right: view.right.as_vec3(),
            up: view.up.as_vec3(),
            forward: view.forward.as_vec3(),
            half_span: view.half_span as f32,
            distance: view.distance,
            ortho: view.flat,
            free: playing || self.tools.camera.mode == Mode::Free,
            playing,
            grid: self.grid,
            shadows: self.shadows,
            night: self.night,
            plane_axis: if playing { 1 } else { planes.axis },
            plane_depth: if playing { play::ground(self) } else { planes.depth() },
            mirror_x: mirror.x.then_some(mirror.twice.x),
            mirror_z: mirror.z.then_some(mirror.twice.z),
            ceiling,
        };
        let mut loose: Vec<Loose> = self.previews.values().cloned().collect();
        if let Some(play) = &self.play {
            loose.extend(play.loose());
        } else if let Some(ghost) = self.tools.ghost() {
            let (look, strength) = (self.assets.look(), self.tools.strength());
            loose.push(self.viewport.ghost.loose(&look, self.assets.generation(), ghost, strength));
        }
        let shown = self.tools.settings.show_site || playing;
        let survey = self.tools.survey().filter(|_| shown).cloned();
        Look { view: picture, backdrop: Backdrop { survey, ceiling }, loose, corner: self.viewport.corner }
    }
    /// The size of the view in physical pixels, and how many of them make a point.
    pub fn view_size(&self) -> (DVec2, f64) {
        (self.viewport.size, self.viewport.scale)
    }
    /// Where the last frame was seen from.
    pub fn eye(&self) -> glam::DVec3 {
        self.viewport.eye
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_of_other_keyboards() {
        assert_eq!(key(K::W, None), Some(Key::Letter('W')));
        assert_eq!(key(K::Num7, None), Some(Key::Digit(7)));
        assert_eq!(key(K::F11, None), Some(Key::F(11)));
        // On a Danish keyboard the key right of P gives a letter that egui does not know by
        // name, and the bracket itself sits on another key.
        assert_eq!(key(K::Quote, Some(K::OpenBracket)), Some(Key::BracketLeft));
        assert_eq!(key(K::OpenBracket, Some(K::Num8)), Some(Key::BracketLeft));
        assert_eq!(key(K::Slash, Some(K::Num7)), None);
        assert_eq!(key(K::Exclamationmark, Some(K::Num1)), Some(Key::Digit(1)));
    }
}
