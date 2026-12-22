//! What this program is, and whose work is in it.

use crate::gui::controls::{muted, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::icons::{self, Icon};
use crate::gui::theme::{self, font};
use egui::{Color32, RichText, Ui, Vec2};

struct About;

pub fn open(ed: &mut Editor) {
    ed.show_dialog(About);
}
impl Dialog for About {
    fn id(&self) -> &'static str {
        "aboutDialog"
    }
    fn title(&self) -> String {
        "About Strata".into()
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), egui::Sense::hover());
            icons::paint(ui, Icon::Logo, rect.center(), 52.0, Color32::WHITE);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Strata").font(font(20.0, 750)).color(theme::BRIGHT));
                muted(ui, concat!("Version ", env!("CARGO_PKG_VERSION")));
            });
        });
        muted(ui, "Edit 3D builds, Litematica schematics and Axiom blueprints for Minecraft Java 26.3.");
        muted(ui, &format!("Block textures: {}", ed.assets.version()));
        tiny(ui, "The letters are Inter by The Inter Project Authors, under the SIL Open Font License 1.1.");
        tiny(
            ui,
            "Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.",
        );
        (Footer { cancel: "", primary: "Close", ..Footer::default() }).show(ui) == Pressed::None
    }
}
