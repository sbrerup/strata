//! The title, author, description and Minecraft version of the project.

use crate::gui::controls::{Number, field, muted, text_area, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use egui::{Ui, Vec2};

struct Project {
    title: String,
    author: String,
    description: String,
    version: i32,
}
pub fn open(ed: &mut Editor) {
    let w = &ed.world;
    let dialog = Project {
        title: w.title.clone(),
        author: w.author.clone(),
        description: w.description.clone(),
        version: w.data_version,
    };
    ed.show_dialog(dialog);
}
/// A project cannot be saved with a text of more than 65,535 bytes. A longer one that came
/// with a file is not cut.
fn limit(text: &mut String, most: usize, saved: &str) {
    if let Some((end, _)) = text.char_indices().nth(most.max(saved.chars().count())) {
        text.truncate(end);
    }
}
impl Dialog for Project {
    fn id(&self) -> &'static str {
        "projectDialog"
    }
    fn title(&self) -> String {
        "Project details".into()
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let width = ui.available_width();
        muted(ui, "Build name");
        let name = field(ui, "buildName", &mut self.title, "Enter a build name", width);
        if ed.dialogs.fresh {
            name.request_focus();
        }
        limit(&mut self.title, 100, &ed.world.title);
        muted(ui, "Author");
        field(ui, "author", &mut self.author, "", width);
        limit(&mut self.author, 100, &ed.world.author);
        muted(ui, "Description");
        text_area(
            ui,
            "description",
            &mut self.description,
            "What is this build for?",
            Vec2::new(width, 94.0),
        );
        limit(&mut self.description, 10_000, &ed.world.description);
        ui.horizontal(|ui| {
            muted(ui, "Minecraft data version");
            Number::whole("dataVersion", 1..=999_999).show(ui, &mut self.version);
        });
        tiny(ui, "Changing the version does not translate block IDs.");
        let enabled = !self.title.trim().is_empty();
        match (Footer { enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                let (title, author) = (self.title.trim().to_owned(), self.author.trim().to_owned());
                let w = &mut ed.world;
                let same = (&title, &author, &self.description, self.version)
                    == (&w.title, &w.author, &w.description, w.data_version);
                (w.title, w.author, w.data_version) = (title, author, self.version);
                w.description.clone_from(&self.description);
                ed.document.details_changed |= !same;
                false
            }
            pressed => pressed == Pressed::None,
        }
    }
}
