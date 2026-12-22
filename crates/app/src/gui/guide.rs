//! All controls in one list that can be searched. F1 opens and closes it.

use super::commands;
use super::dialog::{Dialog, Footer, Pressed};
use super::editor::Editor;
use super::icons::{self, Icon};
use super::theme::{self, font};
use super::tutorial;
use super::widgets::{HEIGHT, Name, line, square};
use egui::{
    Align2, CursorIcon, Key, Modifiers, Response, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2,
    WidgetInfo, vec2,
};
use strata_edit::Tool;

const ROW: f32 = 30.0;
const KEYS: f32 = 204.0;

type Rows = &'static [(&'static str, &'static str)];
/// Keys and what they do. `{savePart}` stands for the key of a command and `{Build}` for
/// that of a tool, so the list always says what the keys really do.
const BUILD: Rows = &[
    ("Right click or drag", "Place a block or draw across a face"),
    ("Left click or drag", "Break the target or erase across a face"),
    ("Alt + left click", "Sample a block and its exact state"),
    ("Ctrl + click or drag", "Draw on the workplane through other blocks"),
    ("{deselect}", "Cancel an edit or deselect. Keep the camera mode."),
    ("{Build}   {Erase}   {Paint}   {Pick}   {Fill}", "Build, erase, paint, pick or flood fill"),
    ("{Line}   {Box}   {Cylinder}   {Sphere}", "Line, box, cylinder or sphere · click two corners"),
    ("Hold Q|Hold Shift", "Erase with Paint, Fill or a shape"),
    ("{detailTool}", "Inspect details or drag furniture"),
    ("Q + drag|Shift + drag", "Change furniture height in Detail"),
    ("1–9", "Choose a hotbar slot"),
    ("{searchBlocks}", "Search blocks. Enter equips the first result."),
    ("Down, then arrow keys", "Browse search results. Enter equips a block."),
    ("Right click or F on a tile", "Toggle a favorite"),
    ("{savedPalettes}", "Open saved palettes"),
];
const FREE_CAM: Rows = &[
    ("{freeCam}", "Toggle Free cam. It starts on by default."),
    ("WASD or arrows", "Fly horizontally"),
    ("Space   Shift", "Rise or descend. Page Up / Down also work."),
    ("Scroll", "Fly forward or back"),
    ("Ctrl + scroll", "Change flight speed"),
    ("Ctrl + arrows", "Look around"),
    ("Q   E", "Descend or rise while dragging to look"),
];
const CAMERA: Rows = &[
    ("Middle or Alt + right drag", "Look around in Build|Orbit in Build"),
    ("Ctrl + middle drag", "Pan in Build"),
    ("Right drag", "Look around with other tools|Orbit with other tools"),
    ("Middle drag", "Pan with other tools"),
    ("{Orbit} then left drag", "Orbit the build"),
    ("Space + drag", "Pan outside Free cam"),
    ("Scroll", "Zoom at the pointer outside Free cam"),
    ("{frameView}   {resetView}", "Frame the build or selection, reset view"),
    ("{topView}   {frontView}   {rightView}", "Top (XZ), front (XY), right (YZ)"),
    ("[   ]", "Move the current workplane"),
    ("Y", "Toggle Clip Y to hide upper layers"),
];
const SELECTIONS: Rows = &[
    ("{Select}   {selectionBounds}", "Select two corners or enter exact bounds"),
    ("{selectAll}", "Select all"),
    ("Arrows, Page Up / Down", "Move the selection. Hold Alt in Free cam."),
    ("{moveByOffset}", "Move by an exact offset"),
    ("{copy}   {cut}   {paste}", "Copy, cut or paste. Click to stamp repeatedly."),
    ("{Paste}", "Go on pasting what was copied"),
    ("{rotate}   {mirrorX}   {mirrorZ}", "Rotate or mirror the paste, selection or block"),
    ("{fillSelection}   {delete}", "Fill or clear the selected region"),
    ("{replaceMaterial}", "Replace a material"),
];
const PLANNING: Rows = &[
    ("{openAssist}", "Open Strata Assist"),
    ("{savePart}", "Save selection as a part"),
    ("{materialList}", "Estimate materials and export CSV"),
    ("{checkBuild}", "Check build"),
    ("{layerGuide}", "Open the layer guide"),
];
const PLAY: Rows = &[
    ("{playMode}", "Play near the pointed block or return to the editor"),
    ("WASD   Ctrl", "Move and sprint"),
    ("Mouse or arrows", "Look around"),
    ("F or double Space", "Switch between walking and flying"),
    ("Space   Shift", "Jump, climb or rise. Crouch or descend."),
    ("Left click", "Break the target. Hold to repeat."),
    ("Right click", "Place a block or open a door, trapdoor or gate"),
    ("Shift + right click", "Place against an interactive block"),
    ("Middle click", "Pick the targeted block"),
    ("1–9 or scroll", "Choose a hotbar slot"),
    ("E or /", "Find blocks in the inventory"),
    ("G   Home", "Toggle the temporary floor, return to start"),
    ("Esc", "Pause and release the mouse"),
    ("Esc, Enter or click", "Resume Play"),
];
const PROJECT: Rows = &[
    ("{undo}", "Undo the last edit"),
    ("{redo}", "Redo"),
    ("{saveProject}   {saveProjectAs}", "Save the project or save as a new file"),
    ("{cameraSettings}   Camera settings", "Set mouse sensitivity, flight speed and field of view"),
    ("{fullscreen}", "Toggle fullscreen"),
    ("{placementSounds}", "Mute or enable placement sounds"),
];
/// What a running game leaves alone.
const NOT_IN_PLAY: Rows = &[
    ("{newProject}   {openProject}", "Start a new project or open a build"),
    ("Alt", "Open the menus with the keyboard"),
];
const LAST: Rows = &[("{controlsGuide}", "Show or close this list"), ("{quit}", "Quit")];

/// The key of a command or tool as it is written on the keyboard.
fn key(name: &str) -> String {
    if let Some(tool) = Tool::ALL.into_iter().find(|t| t.name() == name) {
        return tool.letter().into();
    }
    let Some(command) = commands::find(name) else {
        debug_assert!(false, "no command {name}");
        return String::new();
    };
    let keys = if command.keys == "Del" { "Delete" } else { command.keys };
    if command.also.is_empty() { keys.into() } else { format!("{} or {keys}", command.also) }
}
fn resolved(text: &str, free: bool) -> String {
    let text = text.split_once('|').map_or(text, |(in_free, other)| if free { in_free } else { other });
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, (name, after))) =
        rest.split_once('{').and_then(|(before, after)| Some((before, after.split_once('}')?)))
    {
        out += before;
        out += &key(name);
        rest = after;
    }
    out + rest
}
/// The groups with their rows, as they are at this moment.
fn groups(free: bool, playing: bool) -> Vec<(&'static str, Vec<(String, String)>)> {
    let edit: &[(&str, &[Rows])] = &[
        ("Build", &[BUILD]),
        ("Free cam", &[FREE_CAM]),
        ("Camera and workplanes", &[CAMERA]),
        ("Selections and clipboard", &[SELECTIONS]),
        ("Planning", &[PLANNING]),
    ];
    let project: &[Rows] = if playing { &[PROJECT, LAST] } else { &[PROJECT, NOT_IN_PLAY, LAST] };
    let always = [("Play in first person", &[PLAY] as &[Rows]), ("Project", project)];
    let shown = edit.iter().filter(|_| !playing).copied().chain(always);
    let rows = |rows: &[Rows]| {
        rows.iter().copied().flatten().map(|(k, what)| (resolved(k, free), resolved(what, free))).collect()
    };
    shown.map(|(title, list)| (title, rows(list))).collect()
}

/// A field with a magnifying glass, and a cross while there is something to clear.
pub fn search_field(ui: &mut Ui, name: &str, text: &mut String, hint: &str, width: f32) -> Response {
    let (_, rect) = ui.allocate_space(vec2(width, HEIGHT));
    let id = ui.scope_id().with(name);
    let edge = if ui.memory(|m| m.has_focus(id)) { theme::FIELD_FOCUS } else { theme::CONTROL_LINE };
    let frame = egui::Frame::new()
        .fill(theme::FIELD)
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(6)
        .inner_margin(egui::Margin { left: 31, right: 28, top: 0, bottom: 0 });
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(frame)
        .hint_text(egui::RichText::new(hint).color(theme::PLACEHOLDER))
        .align(Align2::LEFT_CENTER)
        .min_size(vec2(0.0, HEIGHT))
        .desired_width(width);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt(name));
    let mut response = child.add(edit);
    icons::paint(ui, Icon::Search, rect.left_center() + vec2(17.0, 0.0), 16.0, theme::ICON);
    if !text.is_empty() {
        let center = rect.right_center() - vec2(15.0, 0.0);
        let cross = ui.interact(square(center, 24.0), id.with("clear"), Sense::CLICK);
        cross.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, "Clear"));
        let color = if cross.hovered() { theme::BRIGHT } else { theme::ICON };
        icons::paint(ui, Icon::Close, center, 12.0, color);
        if cross.on_hover_cursor(CursorIcon::PointingHand).named(&format!("{name}:clear")).clicked() {
            text.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    response.named(name)
}

pub fn open(ed: &mut Editor) {
    let playing = ed.play.is_some();
    let groups = groups(ed.tools.camera.free(), playing);
    let mut guide = Guide { groups, playing, find: String::new(), lines: Vec::new(), offset: 0.0 };
    guide.search();
    ed.show_dialog(guide);
}
/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Title(usize),
    Entry(usize, usize),
}
struct Guide {
    groups: Vec<(&'static str, Vec<(String, String)>)>,
    playing: bool,
    find: String,
    lines: Vec<Line>,
    offset: f32,
}
impl Guide {
    /// Keep the rows that have every word, in their group, their keys or their explanation.
    fn search(&mut self) {
        let find = self.find.to_lowercase();
        let words: Vec<_> = find.split_whitespace().collect();
        self.lines.clear();
        self.offset = 0.0;
        for (g, (title, rows)) in self.groups.iter().enumerate() {
            let hit = |(keys, what): &(String, String)| {
                let all = format!("{title}\n{keys}\n{what}").to_lowercase();
                words.iter().all(|w| all.contains(w))
            };
            let mut found = (0..rows.len()).filter(|i| hit(&rows[*i])).map(|i| Line::Entry(g, i)).peekable();
            if found.peek().is_some() {
                self.lines.push(Line::Title(g));
                self.lines.extend(found);
            }
        }
    }
    /// The keys that scroll while the cursor stays in the search.
    fn scroll(&mut self, ui: &Ui, height: f32) {
        let page = height - ROW;
        let by: f32 = ui.input_mut(|i| {
            [(Key::ArrowDown, ROW), (Key::ArrowUp, -ROW), (Key::PageDown, page), (Key::PageUp, -page)]
                .map(|(key, by)| by * i.count_and_consume_key(Modifiers::NONE, key) as f32)
                .iter()
                .sum()
        });
        let most = (self.lines.len() as f32 * ROW - height).max(0.0);
        self.offset = (self.offset + by).clamp(0.0, most);
    }
    fn list(&mut self, ui: &mut Ui, size: Vec2) {
        let (_, rect) = ui.allocate_space(size);
        ui.painter().rect_filled(rect, 6.0, theme::LIST);
        let line_at = |ui: &Ui, x: f32, y: f32, text: &str, weight, color, width| {
            line(ui, egui::pos2(x, y), Align2::LEFT_CENTER, text, font(13.0, weight), color, width);
        };
        if self.lines.is_empty() {
            let text = "No matching controls. Try a key or a shorter word.";
            line(ui, rect.center(), Align2::CENTER_CENTER, text, font(13.0, 400), theme::MUTED, rect.width());
            ui.interact(rect, ui.scope_id().with("empty"), Sense::hover()).named("noControls");
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt("controls"));
        child.spacing_mut().item_spacing.y = 0.0;
        let area = ScrollArea::vertical().auto_shrink(false).vertical_scroll_offset(self.offset);
        let out = area.show_rows(&mut child, ROW, self.lines.len(), |ui, seen| {
            for i in seen {
                let (_, row) = ui.allocate_space(vec2(ui.available_width(), ROW));
                let (x, y) = (row.min.x + 10.0, row.center().y);
                let name = format!("controls:{i}");
                match self.lines[i] {
                    Line::Title(g) => {
                        ui.painter().rect_filled(row, 0.0, theme::rgb(0x23_30_35));
                        let color = theme::rgb(0x7c_e7_c7);
                        line_at(ui, x, y, self.groups[g].0, 700, color, row.width() - 20.0);
                    }
                    Line::Entry(g, n) => {
                        let (keys, what) = &self.groups[g].1[n];
                        line_at(ui, x, y, keys, 400, theme::rgb(0xb3_ca_e4), KEYS - 18.0);
                        let width = row.width() - KEYS - 18.0;
                        line_at(ui, row.min.x + KEYS + 8.0, y, what, 400, theme::TEXT, width);
                        let r = ui.interact(row, ui.scope_id().with((g, n)), Sense::hover()).named(&name);
                        r.widget_info(|| {
                            WidgetInfo::labeled(egui::Role::Row, true, format!("{keys}: {what}"))
                        });
                    }
                }
            }
        });
        self.offset = out.state.clamped_offset().y;
    }
}
impl Dialog for Guide {
    fn id(&self) -> &'static str {
        "shortcutGuide"
    }
    fn title(&self) -> String {
        "Controls and shortcuts".into()
    }
    fn size(&self) -> Vec2 {
        vec2(636.0, 560.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        if !ed.dialogs.fresh && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            return false;
        }
        let size = ui.available_size();
        let height = size.y - HEIGHT - 12.0 - 46.0;
        self.scroll(ui, height);
        ui.spacing_mut().item_spacing.y = 12.0;
        let search = search_field(ui, "controlsSearch", &mut self.find, "Find a command or key…", size.x);
        if search.changed() {
            self.search();
        }
        // Enter has nothing to choose here, so the cursor stays.
        if ed.dialogs.fresh || (search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
            search.request_focus();
        }
        self.list(ui, vec2(size.x, height));
        ui.spacing_mut().item_spacing.y = 0.0;
        let left: &[_] = if self.playing { &[] } else { &[("Builder tutorial", true)] };
        match (Footer { left, cancel: "Close", primary: "", ..Footer::default() }).show(ui) {
            Pressed::Left(_) => {
                tutorial::open(ed);
                false
            }
            Pressed::None => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(free: bool, playing: bool) -> Vec<(String, String)> {
        groups(free, playing).into_iter().flat_map(|g| g.1).collect()
    }
    #[test]
    fn every_key_is_in_the_list() {
        let rows = all(true, false);
        let listed: Vec<_> = rows.iter().flat_map(|(keys, _)| keys.split("   ")).collect();
        let listed: Vec<_> = listed.iter().flat_map(|k| k.split(" or ")).collect();
        for c in commands::ALL {
            for keys in [c.keys, c.also].into_iter().filter(|k| !k.is_empty()) {
                let keys = if keys == "Del" { "Delete" } else { keys };
                assert!(listed.contains(&keys), "{keys} of {} is missing", c.id);
            }
        }
        for tool in Tool::ALL {
            let letter = tool.letter().to_string();
            assert!(rows.iter().any(|(k, _)| k.split(' ').any(|k| k == letter)), "{tool:?} is missing");
        }
        assert!(rows.iter().all(|(k, what)| !k.contains(['{', '|']) && !what.contains(['{', '|'])));
    }
    #[test]
    fn some_rows_depend_on_the_camera_and_on_play() {
        let has = |rows: &[(String, String)], key: &str| rows.iter().any(|(k, _)| k == key);
        assert!(has(&all(true, false), "Hold Q") && has(&all(false, false), "Hold Shift"));
        assert!(has(&all(true, false), "Ctrl+N   Ctrl+O") && !has(&all(true, true), "Ctrl+N   Ctrl+O"));
        assert!(has(&all(true, false), "Ctrl+Y or Ctrl+Shift+Z"));
        assert_eq!(
            groups(true, true).iter().map(|g| g.0).collect::<Vec<_>>(),
            ["Play in first person", "Project"]
        );
    }
}
