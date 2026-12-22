//! Every command once: its name, its key, when it can run and what it does. The menus,
//! the shortcuts and the list of controls all come from here.

use super::dialogs;
use super::document::Export;
use super::editor::{Editor, Tab, WindowAction};
use super::icons::Icon;
use super::menu::Entry::{self, Item, Line, Sub, SubWhen};
use egui::{Key, Modifiers};
use std::borrow::Cow;
use strata_core::Transform;
use strata_core::format::Format;
use strata_edit::Tool;
use strata_edit::camera::Mode;

pub struct Command {
    /// Its name in tests and for assistive technology.
    pub id: &'static str,
    pub text: fn(&Editor) -> Cow<'static, str>,
    pub icon: Option<Icon>,
    /// "Ctrl+Shift+S". The menu shows it, and it works while no text is being typed.
    pub keys: &'static str,
    /// Another way to press it that the menu does not mention.
    pub also: &'static str,
    /// Works in fields and in front of a panel too.
    pub everywhere: bool,
    pub when: fn(&Editor) -> bool,
    /// For commands that switch something on and off.
    pub on: Option<fn(&Editor) -> bool>,
    pub run: fn(&mut Editor),
    pub tip: &'static str,
    /// Why it cannot run now.
    pub why: &'static str,
}
const COMMAND: Command = Command {
    id: "",
    text: |_| "".into(),
    icon: None,
    keys: "",
    also: "",
    everywhere: false,
    when: |_| true,
    on: None,
    run: |_| (),
    tip: "",
    why: "",
};
const SELECT: &str = "Select a region with V or set its bounds with N";
fn selected(ed: &Editor) -> bool {
    ed.world.selection.is_some()
}
macro_rules! commands {
    ($($name:ident = $id:literal $text:literal $({ $($field:ident: $value:expr),* $(,)? })? => $run:expr;)*) => {
        $(static $name: Command = Command {
            id: $id,
            text: |_| $text.into(),
            run: $run,
            $($($field: $value,)*)?
            ..COMMAND
        };)*
        /// For shortcuts and tests.
        pub static ALL: &[&Command] = &[$(&$name),*, &UNDO, &REDO];
    };
}
commands! {
    NEW = "newProject" "New project" { keys: "Ctrl+N", everywhere: true } => |ed| ed.new_project();
    OPEN = "openProject" "Open…" { keys: "Ctrl+O", everywhere: true } => |ed| ed.choose_project(false);
    INSERT = "insertBuild" "Insert as clipboard…" => |ed| ed.choose_project(true);
    SAVE = "saveProject" "Save project" { keys: "Ctrl+S", everywhere: true } => |ed| ed.save(false);
    SAVE_AS = "saveProjectAs" "Save project as…" { keys: "Ctrl+Shift+S", everywhere: true } => |ed| ed.save(true);
    PROJECT = "projectDetails" "Project details…" => dialogs::project::open;
    QUIT = "quit" "Quit" { keys: "Ctrl+Q", everywhere: true } => |ed| ed.quit();
    COTTAGE = "exampleCottage" "Gabled Cottage  ·  Linked roof" => |ed| ed.open_example("exampleCottage");
    CASTLE = "exampleAssist" "Assist Castle  ·  Linked towers" => |ed| ed.open_example("exampleAssist");
    COURT = "exampleCourt" "Four Lanterns Court  ·  Linked arches" => |ed| ed.open_example("exampleCourt");
    VIADUCT = "exampleViaduct" "Suncrest Viaduct  ·  Repeated spans" => |ed| ed.open_example("exampleViaduct");
    SHOP = "exampleShop" "Furnished Shop  ·  Two crews" => |ed| ed.open_example("exampleShop");
    MILL = "exampleMill" "Briarwind Mill  ·  Full site" => |ed| ed.open_example("exampleMill");
    WATERFRONT = "exampleWaterfront" "Waterfront  ·  40 buildings" => |ed| ed.open_example("exampleWaterfront");

    SELECT_ALL = "selectAll" "Select all" { keys: "Ctrl+A" } => |ed| ed.with(|t, cx| t.select_all(cx.world));
    BOUNDS = "selectionBounds" "Selection bounds…" { keys: "N" } => dialogs::bounds::open;
    SHIFT = "moveByOffset" "Move by offset…"
        { keys: "Ctrl+D", everywhere: true, when: selected, why: SELECT } => dialogs::shift::open;
    DESELECT = "deselect" "Deselect" { keys: "Esc", when: selected, why: SELECT } => |ed| ed.with(|t, cx| t.select(cx.world, None));
    COPY = "copy" "Copy" { keys: "Ctrl+C", when: selected, why: SELECT } => |ed| ed.with(|t, cx| t.copy(cx.world));
    CUT = "cut" "Cut" { keys: "Ctrl+X", when: selected, why: SELECT } => |ed| ed.with(|t, cx| t.cut(cx));
    PASTE = "paste" "Paste"
        { keys: "Ctrl+V", when: |ed| !ed.tools.clipboard.is_empty(), why: "Copy a selection first" }
        => |ed| ed.choose_tool(Tool::Paste);
    DELETE = "delete" "Delete" { keys: "Del", when: selected, why: SELECT } => |ed| ed.with(|t, cx| t.delete(cx));

    ORIENT = "autoOrient" "Orient single blocks to the clicked face"
        { on: Some(|ed| ed.tools.settings.auto_orient) } => |ed| ed.tools.settings.auto_orient ^= true;
    CONNECT = "connectBlocks" "Connect fences, panes and walls"
        { on: Some(|ed| ed.tools.settings.connect) } => |ed| ed.tools.settings.connect ^= true;
    PAIR = "placePairs" "Place and erase door and bed pairs"
        { on: Some(|ed| ed.tools.settings.pair) } => |ed| ed.tools.settings.pair ^= true;
    FILL = "fillSelection" "Fill selection" { keys: "G", when: selected, why: SELECT }
        => |ed| ed.with(|t, cx| t.fill_selection(cx, false));
    SHELL = "shellSelection" "Shell selection" { when: selected, why: SELECT }
        => |ed| ed.with(|t, cx| t.fill_selection(cx, true));
    REPLACE = "replaceMaterial" "Replace material…" { keys: "Ctrl+R", everywhere: true } => dialogs::replace::open;
    PALETTES = "savedPalettes" "Saved palettes…"
        { keys: "Ctrl+Shift+P", everywhere: true, icon: Some(Icon::Palette) } => dialogs::palettes::open;
    MIX = "materialMix" "Material mix…" { when: selected, why: SELECT } => dialogs::mix::open;
    ROTATE = "rotate" "Rotate 90°" { keys: "R" } => |ed| ed.with(|t, cx| t.transform(cx, Transform::Rotate));
    MIRROR_X = "mirrorX" "Mirror X" { keys: "X" } => |ed| ed.with(|t, cx| t.transform(cx, Transform::MirrorX));
    MIRROR_Z = "mirrorZ" "Mirror Z" { keys: "Z" } => |ed| ed.with(|t, cx| t.transform(cx, Transform::MirrorZ));
    STACK = "stackCopies" "Stack copies…" { when: selected, why: SELECT } => |ed| dialogs::stack::open(ed, false);
    RADIAL = "radialCopies" "Radial copies…" { when: selected, why: SELECT } => dialogs::radial::open;
    DETAIL = "detailTool" "Adjust details in viewport" { keys: "J" } => |ed| ed.choose_tool(Tool::Detail);
    FURNISH = "furnishings" "Furnishings and lighting…" => super::furniture::open;
    STYLE = "styleLibrary" "Style library and generators…" => dialogs::style::open;
    DISTRICT = "waterfrontDistrict" "Waterfront district…" => dialogs::district::open;
    TERRAIN = "sculptTerrain" "Sculpt terrain…" { when: selected, why: SELECT } => dialogs::terrain::open;
    RESIZE = "resizeArchitecture" "Resize architecture…" { when: selected, why: SELECT } => dialogs::resize::open;
    MODELING = "modeling" "Profiles, paths and grading…" => dialogs::modeling::open;

    ASSIST = "openAssist" "Strata Assist" { keys: "Ctrl+K", everywhere: true, icon: Some(Icon::Assist) } => super::assist::open;
    AGENTS = "localAgent" "Local agent…" => dialogs::agents::open;
    PARTS = "openParts" "Parts and linked copies" { icon: Some(Icon::Layers) } => |ed| ed.show_tab(Tab::Parts);
    SAVE_PART = "savePart" "Save selection as part…" { keys: "Ctrl+G", everywhere: true, when: selected, why: SELECT }
        => super::parts::save_selection;
    SITE = "siteChanges" "Survey and site changes…" => dialogs::site::open;
    GAPS = "placementInstructions" "Placement instructions…" { when: selected, why: SELECT } => dialogs::gaps::open;
    MATERIALS = "materialList" "Material list…"
        { keys: "Ctrl+M", everywhere: true, icon: Some(Icon::List) } => dialogs::materials::open;
    CHECKS = "checkBuild" "Check build…"
        { keys: "Ctrl+Shift+M", everywhere: true, icon: Some(Icon::Check) } => dialogs::checks::open;
    ALTERNATIVES = "compareAlternatives" "Compare alternatives…" => dialogs::alternatives::open;
    REVISIONS = "reviewRevisions" "Review and revisions…" => dialogs::revisions::open;
    TEAM = "teamReview" "Team review…" => dialogs::team::open;
    PHASES = "constructionPhases" "Construction phases…" => dialogs::phases::open;
    LAYERS = "layerGuide" "Layer guide…"
        { keys: "Ctrl+L", everywhere: true, icon: Some(Icon::Grid) } => dialogs::layers::open;
    PROGRESS = "constructionProgress" "Construction progress…" => dialogs::progress::open;

    FRAME = "frameView" "Frame build or selection" { keys: "F" } => |ed| ed.tools.fit(&ed.world, false);
    RESET = "resetView" "Reset view" { keys: "Home" } => |ed| ed.reset_view();
    FREE_CAM = "freeCam" "Free cam" { keys: "F5", everywhere: true, on: Some(|ed| ed.tools.camera.free()) }
        => |ed| ed.set_mode(if ed.tools.camera.free() { Mode::Perspective } else { Mode::Free });
    PLAY = "playMode" "Play in first person" { keys: "F6", everywhere: true, icon: Some(Icon::Play) } => super::play::toggle;
    CAMERA = "cameraSettings" "Camera settings…"
        { keys: "F7", everywhere: true, icon: Some(Icon::Mouse) } => dialogs::camera::open;
    GRID = "showGrid" "Grid" { on: Some(|ed| ed.grid) } => |ed| ed.grid ^= true;
    CLIENT = "clientPreview" "Client preview…" => dialogs::client::open;
    SHADOWS = "showShadows" "Shadows" { on: Some(|ed| ed.shadows) } => |ed| ed.shadows ^= true;
    SOUNDS = "placementSounds" "Placement sounds"
        { keys: "M", on: Some(|ed| ed.settings.flag("sound", true)) } => super::sound::toggle;
    MOTION = "reduceMotion" "Reduce motion"
        { on: Some(|ed| ed.tools.settings.reduce_motion) } => |ed| ed.tools.settings.reduce_motion ^= true;
    FULLSCREEN = "fullscreen" "Fullscreen"
        { keys: "F11", everywhere: true, on: Some(|ed| ed.fullscreen) } => |ed| ed.actions.push(WindowAction::Fullscreen);

    TUTORIAL = "builderTutorial" "Builder tutorial" => super::tutorial::open;
    CONTROLS = "controlsGuide" "Controls and shortcuts" { keys: "F1", everywhere: true } => super::guide::open;
    ABOUT = "about" "About Strata" => dialogs::about::open;

    LITEMATIC = "exportLitematic" "Litematica  (.litematic)…" => |ed| ed.export(Format::Litematica, Export::default());
    AXIOM = "exportAxiom" "Axiom blueprint  (.bp)…" => |ed| ed.export(Format::Axiom, Export::default());
    LITEMATIC_PART = "exportSelectionLitematic" "Litematica…"
        => |ed| ed.export(Format::Litematica, Export { selection: true, ..Export::default() });
    AXIOM_PART = "exportSelectionAxiom" "Axiom blueprint…"
        => |ed| ed.export(Format::Axiom, Export { selection: true, ..Export::default() });
    LITEMATIC_MOD = "saveToLitematica" "Save to Litematica schematics…"
        => |ed| ed.export(Format::Litematica, Export { to_mod: true, ..Export::default() });
    AXIOM_MOD = "saveToAxiom" "Save to Axiom blueprints…"
        => |ed| ed.export(Format::Axiom, Export { to_mod: true, ..Export::default() });
    LITEMATIC_SITE = "exportSiteLitematic" "Litematica…"
        => |ed| ed.export(Format::Litematica, Export { changes: true, ..Export::default() });
    AXIOM_SITE = "exportSiteAxiom" "Axiom blueprint…"
        => |ed| ed.export(Format::Axiom, Export { changes: true, ..Export::default() });
    PACKAGES = "workPackages" "Reviewed work packages…" => dialogs::progress::open;
    PICTURE = "exportPicture" "Viewport image  (.png)…" => |ed| ed.export_picture();
    LAYER_PICTURE = "exportLayers" "Layer guide  (.png)…" => dialogs::layers::open;

    PERSPECTIVE = "perspective" "Perspective"
        { on: Some(|ed| ed.tools.camera.mode == Mode::Perspective) } => |ed| ed.set_mode(Mode::Perspective);
    ORTHOGRAPHIC = "orthographic" "Orthographic"
        { on: Some(|ed| ed.tools.camera.mode == Mode::Orthographic) } => |ed| ed.set_mode(Mode::Orthographic);
    ISOMETRIC = "isometric" "Isometric" => |ed| ed.with(|t, cx| t.set_isometric(cx));
    TOP = "topView" "Top" { keys: "F2", everywhere: true } => |ed| ed.face(1);
    FRONT = "frontView" "Front" { keys: "F3", everywhere: true } => |ed| ed.face(2);
    RIGHT = "rightView" "Right" { keys: "F4", everywhere: true } => |ed| ed.face(0);
    PLANE_Y = "planeXZ" "XZ   ·   Set Y elevation"
        { on: Some(|ed| ed.tools.planes.axis == 1) } => |ed| ed.set_plane(1);
    PLANE_Z = "planeXY" "XY   ·   Set Z depth"
        { on: Some(|ed| ed.tools.planes.axis == 2) } => |ed| ed.set_plane(2);
    PLANE_X = "planeYZ" "YZ   ·   Set X depth"
        { on: Some(|ed| ed.tools.planes.axis == 0) } => |ed| ed.set_plane(0);
    CLIP = "setClip" "Set Clip Y…" => dialogs::clip::open;
    SEARCH = "searchBlocks" "Search blocks" { keys: "/" } => super::blocks::search;
}
fn named(verb: &str, name: Option<&str>) -> Cow<'static, str> {
    name.map_or(verb.to_owned(), |n| format!("{verb} {n}")).into()
}
static UNDO: Command = Command {
    id: "undo",
    text: |ed| named("Undo", ed.world.history.back().map(|e| e.name.as_str())),
    icon: Some(Icon::Undo),
    keys: "Ctrl+Z",
    when: |ed| !ed.world.history.is_empty(),
    run: |ed| ed.undo(false),
    why: "Nothing to undo",
    ..COMMAND
};
static REDO: Command = Command {
    id: "redo",
    text: |ed| named("Redo", ed.world.future.back().map(|e| e.name.as_str())),
    icon: Some(Icon::Redo),
    keys: "Ctrl+Shift+Z",
    also: "Ctrl+Y",
    when: |ed| !ed.world.future.is_empty(),
    run: |ed| ed.undo(true),
    why: "Nothing to redo",
    ..COMMAND
};

static EXAMPLES: &[Entry] = &[
    Item(&COTTAGE),
    Item(&CASTLE),
    Item(&COURT),
    Item(&VIADUCT),
    Item(&SHOP),
    Item(&MILL),
    Item(&WATERFRONT),
];
static FILE: &[Entry] = &[
    Item(&NEW),
    Item(&OPEN),
    Item(&INSERT),
    Sub("Open example", EXAMPLES),
    Line,
    Item(&SAVE),
    Item(&SAVE_AS),
    Item(&PROJECT),
    Line,
    Item(&QUIT),
];
static EDIT: &[Entry] = &[
    Item(&UNDO),
    Item(&REDO),
    Line,
    Item(&SELECT_ALL),
    Item(&BOUNDS),
    Item(&SHIFT),
    Item(&DESELECT),
    Item(&COPY),
    Item(&CUT),
    Item(&PASTE),
    Item(&DELETE),
];
static PLACEMENT: &[Entry] = &[Item(&ORIENT), Item(&CONNECT), Item(&PAIR)];
static BUILD: &[Entry] = &[
    Sub("Placement settings", PLACEMENT),
    Line,
    Item(&FILL),
    Item(&SHELL),
    Item(&REPLACE),
    Item(&PALETTES),
    Item(&MIX),
    Line,
    Item(&ROTATE),
    Item(&MIRROR_X),
    Item(&MIRROR_Z),
    Item(&STACK),
    Item(&RADIAL),
    Line,
    Item(&DETAIL),
    Item(&FURNISH),
    Item(&STYLE),
    Item(&DISTRICT),
    Item(&TERRAIN),
    Item(&RESIZE),
    Item(&MODELING),
];
static PLAN: &[Entry] = &[
    Item(&ASSIST),
    Item(&AGENTS),
    Item(&PARTS),
    Item(&SAVE_PART),
    Line,
    Item(&SITE),
    Item(&GAPS),
    Item(&MATERIALS),
    Item(&CHECKS),
    Line,
    Item(&ALTERNATIVES),
    Item(&REVISIONS),
    Item(&TEAM),
    Line,
    Item(&PHASES),
    Item(&LAYERS),
    Item(&PROGRESS),
];
static VIEW: &[Entry] = &[
    Item(&FRAME),
    Item(&RESET),
    Item(&FREE_CAM),
    Item(&PLAY),
    Item(&CAMERA),
    Line,
    Item(&GRID),
    Item(&CLIENT),
    Item(&SHADOWS),
    Item(&SOUNDS),
    Item(&MOTION),
    Line,
    Item(&FULLSCREEN),
];
static HELP: &[Entry] = &[Item(&TUTORIAL), Item(&CONTROLS), Item(&ABOUT)];
/// The menus of the header, each with the letter that opens it with Alt.
pub static MENUS: &[(&str, &[Entry])] =
    &[("File", FILE), ("Edit", EDIT), ("Build", BUILD), ("Plan", PLAN), ("View", VIEW), ("Help", HELP)];

static SELECTION: &[Entry] = &[Item(&LITEMATIC_PART), Item(&AXIOM_PART)];
static CHANGES: &[Entry] = &[Item(&LITEMATIC_SITE), Item(&AXIOM_SITE)];
pub static EXPORT: &[Entry] = &[
    Item(&LITEMATIC),
    Item(&AXIOM),
    SubWhen("Export selection", SELECTION, selected),
    Line,
    Item(&LITEMATIC_MOD),
    Item(&AXIOM_MOD),
    Line,
    SubWhen("Export site changes", CHANGES, |ed| ed.tools.survey().is_some()),
    Item(&PACKAGES),
    Line,
    Item(&PICTURE),
    Item(&LAYER_PICTURE),
    Item(&MATERIALS),
    Item(&CHECKS),
];
pub static CAMERAS: &[Entry] = &[
    Item(&PERSPECTIVE),
    Item(&ORTHOGRAPHIC),
    Item(&FREE_CAM),
    Item(&PLAY),
    Item(&CAMERA),
    Line,
    Item(&ISOMETRIC),
    Item(&TOP),
    Item(&FRONT),
    Item(&RIGHT),
    Item(&RESET),
];
pub static WORKPLANES: &[Entry] = &[Item(&PLANE_Y), Item(&PLANE_Z), Item(&PLANE_X), Line, Item(&CLIP)];

pub fn find(id: &str) -> Option<&'static Command> {
    ALL.iter().copied().find(|c| c.id == id)
}
/// "Ctrl+Shift+S" as what the keyboard sends.
pub fn parse(keys: &str) -> Option<(Modifiers, Key)> {
    let mut modifiers = Modifiers::NONE;
    let mut parts = keys.split('+').peekable();
    while let Some(part) = parts.next() {
        match part {
            "Ctrl" => modifiers.ctrl = true,
            "Shift" => modifiers.shift = true,
            "Alt" => modifiers.alt = true,
            key if parts.peek().is_none() => {
                let key = match key {
                    "Esc" => Key::Escape,
                    "Del" => Key::Delete,
                    "/" => Key::Slash,
                    key => Key::from_name(key)?,
                };
                return Some((modifiers, key));
            }
            _ => return None,
        }
    }
    None
}
/// The command of a key press, if it has one. A slash counts with any Shift, because many
/// keyboards need it there.
pub fn of(key: Key, m: Modifiers) -> Option<&'static Command> {
    let matches = |keys: &str| {
        parse(keys).is_some_and(|(want, k)| {
            k == key
                && want.ctrl == (m.ctrl || m.command)
                && want.alt == m.alt
                && (want.shift == m.shift || k == Key::Slash)
        })
    };
    ALL.iter().copied().find(|c| matches(c.keys) || matches(c.also))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_is_understood_and_used_once() {
        let mut seen = std::collections::HashMap::new();
        for c in ALL {
            assert!(!c.id.is_empty());
            for keys in [c.keys, c.also].into_iter().filter(|k| !k.is_empty()) {
                let parsed = parse(keys).unwrap_or_else(|| panic!("{keys} of {}", c.id));
                assert_eq!(seen.insert(parsed, c.id), None, "{keys} of {}", c.id);
            }
        }
        let ids: std::collections::HashSet<_> = ALL.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), ALL.len());
    }
    #[test]
    fn every_command_is_in_a_menu() {
        fn collect(list: &[Entry], out: &mut Vec<&'static str>) {
            for entry in list {
                match entry {
                    Item(c) => out.push(c.id),
                    Sub(_, inner) | SubWhen(_, inner, _) => collect(inner, out),
                    Line => {}
                }
            }
        }
        let mut found = Vec::new();
        MENUS.iter().map(|m| m.1).chain([EXPORT, CAMERAS, WORKPLANES]).for_each(|m| collect(m, &mut found));
        let missing: Vec<_> = ALL.iter().map(|c| c.id).filter(|id| !found.contains(id)).collect();
        assert_eq!(missing, ["searchBlocks"]);
    }
}
