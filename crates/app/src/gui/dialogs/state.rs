//! The exact state of the block in hand: its name and properties, as text and as lists.

use crate::gui::controls::{check, combo, field, take_keys};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::float::block_icon;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Button, HEIGHT, Kind, Name, line};
use egui::{Align2, Color32, Rect, Ui, Vec2, vec2};
use strata_assets::catalog;
use strata_core::block::{self, Options, Props, registry};
use strata_core::support::name_problem;
use strata_core::{Id, try_block};

struct State {
    text: String,
    /// Use a state that Minecraft does not know.
    allow: bool,
    error: Option<String>,
}
pub fn open(ed: &mut Editor) {
    let text = ed.tools.settings.selected.name().to_owned();
    ed.show_dialog(State { text, allow: false, error: None });
}

/// What the text means so far. Nothing here makes a new block state, because half a name
/// would stay in the table of states for good.
struct Reading {
    /// With its namespace.
    name: String,
    base: String,
    props: Props,
    /// Properties and values of a block that Minecraft has.
    options: Option<&'static Options>,
    /// In the catalog, so there is a picture and a title.
    known: Option<Id>,
    verdict: Verdict,
}
enum Verdict {
    Fine,
    /// It cannot be used.
    Wrong(String),
    /// It can, but Minecraft does not know it.
    Unverified(String),
}
/// `name[key=value,key=value]`, all in lower case.
fn well_formed(name: &str) -> bool {
    let all = |t: &str, more: &str| {
        let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || more.contains(c);
        !t.is_empty() && t.chars().all(good)
    };
    let (path, inside) = match name.split_once('[') {
        Some((path, rest)) => match rest.strip_suffix(']') {
            Some(inside) => (path, Some(inside)),
            None => return false,
        },
        None => (name, None),
    };
    let (space, path) = path.split_once(':').unwrap_or(("minecraft", path));
    let pair = |kv: &str| kv.split_once('=').is_some_and(|(k, v)| all(k, "") && all(v, ".-"));
    all(space, ".-") && all(path, "./-") && inside.is_none_or(|i| i.split(',').all(pair))
}
fn read(text: &str) -> Reading {
    let text = text.trim();
    let name = if text.contains(':') { text.to_owned() } else { format!("minecraft:{text}") };
    let base = block::base(&name).to_owned();
    let props = block::properties(&name);
    let verdict = if !well_formed(&name) || name.matches('=').count() != props.len() {
        Verdict::Wrong("Enter an ID such as minecraft:oak_log[axis=x]. Use each property once.".into())
    } else if ["minecraft:air", "minecraft:cave_air", "minecraft:void_air"].contains(&base.as_str()) {
        Verdict::Wrong("Choose Erase to remove blocks.".into())
    } else {
        name_problem(&name).map_or(Verdict::Fine, Verdict::Unverified)
    };
    let options = base.strip_prefix("minecraft:").and_then(|path| registry().get(path));
    let known = catalog().iter().copied().find(|id| id.base() == base);
    Reading { name, base, props, options, known, verdict }
}
impl State {
    fn set(&mut self, text: String) {
        if self.text != text {
            self.text = text;
            (self.allow, self.error) = (false, None);
        }
    }
    fn header(&mut self, ed: &Editor, ui: &mut Ui, now: &Reading) {
        let (_, row) = ui.allocate_space(vec2(ui.available_width(), 40.0));
        let mut left = row.min.x;
        if let Some(id) = now.known {
            // The state itself has its picture only once it is in use.
            let hand = ed.tools.settings.selected;
            let id = if hand.name() == now.name { hand } else { id };
            block_icon(ed, ui, id, row.left_center() + vec2(20.0, 0.0), 40.0, Color32::WHITE);
            left += 52.0;
        }
        let reset = Button {
            text: "Use defaults",
            kind: Kind::Boxed,
            enabled: now.name.contains('['),
            ..Button::default()
        };
        let width = (reset.width(ui) + 20.0).ceil();
        let place = Rect::from_center_size(row.right_center() - vec2(width / 2.0, 0.0), vec2(width, HEIGHT));
        let title = now.known.map_or("Block ID".to_owned(), |id| id.title());
        let at = egui::pos2(left, row.center().y);
        line(ui, at, Align2::LEFT_CENTER, &title, font(15.0, 650), theme::TEXT, place.min.x - left - 10.0);
        if reset.show(ui, place).clicked() {
            self.set(block::base(self.text.trim()).to_owned());
        }
    }
    fn properties(&mut self, ui: &mut Ui, now: &Reading) {
        let Some(options) = now.options.filter(|_| now.known.is_some()) else { return };
        let mut chosen = None;
        let usable = !matches!(now.verdict, Verdict::Wrong(_));
        ui.add_enabled_ui(usable, |ui| {
            for (key, values) in options {
                let given = now.props.get(key);
                let at = given.map_or(Some(0), |v| values.iter().position(|o| o == v));
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
                    let (_, rect) = ui.allocate_space(vec2(width, HEIGHT));
                    let color = theme::MUTED;
                    line(ui, rect.left_center(), Align2::LEFT_CENTER, key, font(13.0, 400), color, width);
                    // A value that Minecraft does not know shows as it was typed.
                    let mut index = at.unwrap_or(values.len());
                    let odd = given.filter(|_| at.is_none()).into_iter();
                    let items: Vec<&str> = values.iter().chain(odd).map(String::as_str).collect();
                    if combo(ui, key, &mut index, &items, width) {
                        chosen = Some((key, items[index].to_owned()));
                    }
                });
            }
        });
        let Some((key, value)) = chosen else { return };
        // The lists show the whole state, so choosing in one writes down all of them.
        let mut props = now.props.clone();
        for (key, values) in options {
            if let (false, Some(first)) = (props.contains_key(key), values.first()) {
                props.insert(key.clone(), first.clone());
            }
        }
        props.insert(key.clone(), value);
        self.set(block::state(&now.base, &props));
    }
}
impl Dialog for State {
    fn id(&self) -> &'static str {
        "stateDialog"
    }
    fn title(&self) -> String {
        "Block state".into()
    }
    fn size(&self) -> Vec2 {
        vec2(465.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let now = read(&self.text);
        self.header(ed, ui, &now);
        let mut text = self.text.clone();
        let width = ui.available_width();
        let edit = field(ui, "blockState", &mut text, "", width);
        if ed.dialogs.fresh {
            take_keys(&edit, &text);
        }
        self.set(text);
        let now = read(&self.text);
        self.properties(ui, &now);

        let now = read(&self.text);
        let (message, color) = match (&self.error, &now.verdict) {
            (Some(e), _) => (e.as_str(), theme::PROBLEM),
            (_, Verdict::Wrong(e) | Verdict::Unverified(e)) => (e.as_str(), theme::PROBLEM),
            _ if now.props.is_empty() => ("Choose properties or type a full block ID above.", theme::TINY),
            _ => ("Explicit properties take priority over automatic orientation in the editor.", theme::TINY),
        };
        let small = egui::RichText::new(message).font(font(12.0, 400)).color(color);
        ui.add(egui::Label::new(small).wrap()).named("stateMessage");
        let enabled = match now.verdict {
            Verdict::Fine => true,
            Verdict::Wrong(_) => false,
            Verdict::Unverified(_) => {
                check(ui, &mut self.allow, "Use this unverified state anyway");
                self.allow
            }
        };
        match (Footer { primary: "Use block", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => match try_block(&now.name) {
                Ok(id) => {
                    ed.equip(id);
                    return false;
                }
                Err(e) => self.error = Some(e.0),
            },
            Pressed::Cancel => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_can_be_a_state() {
        for good in ["oak_log", "minecraft:oak_log[axis=x]", "mod:thing/part[a=1.5,b=-2]", "my-mod:x"] {
            assert!(well_formed(good), "{good}");
        }
        let bad = [
            "",
            "Oak_log",
            "oak log",
            "oak_log[",
            "oak_log[]",
            "oak_log[axis]",
            "oak_log[axis=]",
            "oak_log[axis=x",
            "oak_log[axis=x]]",
            "oak_log[axis=x,]",
            "a:b:c",
        ];
        for bad in bad {
            assert!(!well_formed(bad), "{bad}");
        }
    }
}
