//! Day or night, the resource pack and the captions in the view. Everything shows behind the
//! dialog at once. Cancel brings back what was there.

use crate::gui::controls::{button, caption, check_with, choice, muted, separator};
use crate::gui::dialog::{Dialog, Footer, Message, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Files;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{Name, line, tip};
use egui::{Align2, Sense, Ui, Vec2, vec2};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use strata_picture::light::MAX_LAMPS;

const ID: &str = "clientPreview";
const LABEL: f32 = 104.0;

/// Loads one pack after the other, never two at once.
#[derive(Default)]
struct Loader {
    want: Option<PathBuf>,
    busy: bool,
}
type Shared = Rc<RefCell<Loader>>;

fn load(ed: &mut Editor, loader: &Shared, pack: Option<PathBuf>) {
    let mut state = loader.borrow_mut();
    state.want = pack;
    if state.busy || state.want == ed.assets.pack_path() {
        return;
    }
    state.busy = true;
    let (assets, pack, loader) = (ed.assets.clone(), state.want.clone(), loader.clone());
    let loading = pack.clone();
    ed.later(
        move || assets.set_pack(loading.as_deref()),
        move |ed, result| {
            let newer = {
                let mut state = loader.borrow_mut();
                state.busy = false;
                let newer = (state.want != pack).then(|| state.want.clone());
                if result.is_err() && newer.is_none() {
                    state.want = ed.assets.pack_path();
                }
                newer
            };
            if let Some(want) = newer {
                load(ed, &loader, want);
            } else if let Err(e) = result {
                ed.ask(Message::new("Resource pack", e.0), |_, _| ());
            }
        },
    );
}

struct Client {
    loader: Shared,
    before: (bool, bool, Option<PathBuf>),
    keep: bool,
}
pub fn open(ed: &mut Editor) {
    let pack = ed.assets.pack_path();
    let loader = Loader { want: pack.clone(), busy: false };
    let before = (ed.night, ed.details.labels, pack);
    ed.show_dialog(Client { loader: Rc::new(RefCell::new(loader)), before, keep: false });
}
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}
/// The start and the end of a name that is too long.
fn middle_out(ui: &Ui, text: &str, width: f32) -> String {
    let wide = |text: &str| {
        let galley = ui.painter().layout_no_wrap(text.to_owned(), font(13.0, 400), theme::TEXT);
        galley.size().x
    };
    if wide(text) <= width {
        return text.to_owned();
    }
    let letters: Vec<char> = text.chars().collect();
    let cut = |kept: usize| {
        let (start, end) = (kept.div_ceil(2), kept / 2);
        let part = |range: &[char]| range.iter().collect::<String>();
        format!("{}…{}", part(&letters[..start]), part(&letters[letters.len() - end..]))
    };
    let (mut fits, mut too_long) = (0, letters.len());
    while fits + 1 < too_long {
        let middle = (fits + too_long) / 2;
        if wide(&cut(middle)) <= width { fits = middle } else { too_long = middle }
    }
    cut(fits)
}
/// What the view shows now, and what it cannot show.
pub fn notes(ed: &Editor) -> Vec<String> {
    let time = if ed.night { "Night" } else { "Day" };
    let source = match ed.assets.has_client() {
        true => format!("Java {}", ed.assets.version()),
        false => "No client JAR · placeholder models".to_owned(),
    };
    let pack = ed.assets.pack_path().map_or("Default resources".to_owned(), |p| file_name(&p));
    let mut out = vec![
        format!("{time} · {source} · {pack}"),
        "Check in Minecraft before delivery. Lighting, special models, pose, glyphs, animation and pack \
         effects are approximate."
            .to_owned(),
    ];
    if ed.night {
        out.push(format!(
            "Night estimates use up to {MAX_LAMPS} nearby light sources without wall occlusion."
        ));
    }
    if ed.assets.full() {
        out.push("The block atlas filled up. Some textures are missing.".to_owned());
    }
    out.extend(ed.warnings.iter().map(|w| (*w).to_owned()));
    out
}

impl Dialog for Client {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Client preview".into()
    }
    fn size(&self) -> Vec2 {
        vec2(560.0, 0.0)
    }
    fn dims(&self) -> bool {
        false
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        ui.horizontal(|ui| {
            caption(ui, "Lighting", LABEL);
            let mut night = usize::from(ed.night);
            let time = ui.allocate_ui(vec2(200.0, 30.0), |ui| {
                if choice(ui, &mut night, &[("Day", None), ("Night", None)]) {
                    ed.night = night == 1;
                }
            });
            time.response.named("timeOfDay");
        });
        let (want, busy) = {
            let state = self.loader.borrow();
            (state.want.clone(), state.busy)
        };
        let mut chosen = None;
        ui.horizontal(|ui| {
            caption(ui, "Resource pack", LABEL);
            let (rect, name) = ui.allocate_exact_size(vec2(201.0, 30.0), Sense::hover());
            let text = want.as_deref().map_or("Default".to_owned(), file_name);
            let text = if busy { format!("Loading {text}…") } else { text };
            let color = if busy { theme::MUTED } else { theme::TEXT };
            let shown = middle_out(ui, &text, 191.0);
            line(ui, rect.left_center(), Align2::LEFT_CENTER, &shown, font(13.0, 400), color, 201.0);
            let full = want.as_ref().map_or_else(String::new, |p| p.display().to_string());
            tip(name, &full).named("packName");
            if button(ui, "Choose ZIP…").clicked() {
                let near = want.as_ref().and_then(|p| p.parent()).map(PathBuf::from);
                let folder = near.unwrap_or_else(|| strata_assets::instance_folder().join("resourcepacks"));
                let files = Files::open("Resource pack").filter("Resource packs", &["zip"]);
                let loader = self.loader.clone();
                ed.choose_file(files.within(Some(folder)), move |ed, path| {
                    // The dialog may be gone by now.
                    if ed.dialogs.has(ID) {
                        load(ed, &loader, Some(path));
                    }
                });
            }
            ui.add_enabled_ui(want.is_some(), |ui| {
                if button(ui, "Use default").clicked() {
                    chosen = Some(None);
                }
            });
        });
        if let Some(pack) = chosen {
            load(ed, &self.loader, pack);
        }
        let labels = "Show object labels in the editor";
        check_with(ui, &mut ed.details.labels, labels, "").named("detailLabels");
        ui.add_space(2.0);
        separator(ui);
        muted(
            ui,
            "The viewport and clean PNG use the same lighting and local assets. Revisions record the client \
             version and pack fingerprint. Share the pack separately.",
        );
        ui.label(egui::RichText::new("Current preview").font(font(13.0, 600)));
        // The line about the night keeps its room, so the buttons stay in their place.
        let notes = notes(ed);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (i, text) in notes.iter().enumerate() {
                muted(ui, text).named(&format!("previewNote{i}"));
            }
        });
        if !ed.night {
            ui.add_space(20.0);
        }
        let footer = Footer { enabled: !busy, ..Footer::default() };
        let pressed = footer.show(ui);
        // Enter may be for a message over this dialog.
        if ed.dialogs.top() != Some(ID) {
            return true;
        }
        match pressed {
            Pressed::Primary => {
                self.keep = true;
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
    fn closed(&mut self, ed: &mut Editor) {
        if !self.keep {
            let (night, labels, pack) = self.before.clone();
            (ed.night, ed.details.labels) = (night, labels);
            load(ed, &self.loader, pack);
        }
    }
}
