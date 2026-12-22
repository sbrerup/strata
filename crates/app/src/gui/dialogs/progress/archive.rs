//! Every survey that was imported and every package that was issued, to save again.

use super::super::materials::work::{FEET, Feet, Latest, Quiet, Working, state_of};
use super::super::site::list::{List, dated, text};
use crate::gui::dialog::{Dialog, Message};
use crate::gui::editor::Editor;
use crate::gui::jobs::Files;
use crate::gui::widgets::{Button, Name};
use egui::{Sense, Ui, Vec2, vec2};
use std::path::Path;
use strata_core::format::{save_atomic, write_file};
use strata_core::objects::delivery_bounds;
use strata_plan::reconcile::{
    ArchiveData, ArchiveItem, archive_items, open_archive, work_inventory, work_sheets,
};

const OUTPUTS: [(&str, &str, &str); 5] = [
    (".strata…", "strata", "Strata project"),
    (".litematic…", "litematic", "Litematica schematic"),
    (".bp…", "bp", "Axiom blueprint"),
    ("Sheets PDF…", "pdf", "PDF"),
    ("Materials CSV…", "csv", "CSV"),
];

struct Archive {
    items: Vec<ArchiveItem>,
    chosen: Option<usize>,
    opening: Latest<((u64, i64), usize), ArchiveData>,
    /// What is chosen, once it is read.
    data: Option<(usize, ArchiveData)>,
    problem: String,
    working: Working,
}
/// Show the archive with one record chosen, or the newest.
pub fn open(ed: &mut Editor, id: Option<&str>) {
    let mut items = match archive_items(&ed.world) {
        Ok(items) => items,
        Err(e) => return ed.ask(Message::new(super::NAME, e.0), |_, _| ()),
    };
    if items.is_empty() {
        return;
    }
    items.iter_mut().for_each(|item| item.label = dated(&item.label));
    let chosen = items.iter().position(|item| Some(&*item.id) == id).unwrap_or(0);
    ed.show_dialog(Archive {
        items,
        chosen: Some(chosen),
        opening: Latest::default(),
        data: None,
        problem: String::new(),
        working: Working::default(),
    });
}
impl Archive {
    fn read(&mut self, ed: &Editor) {
        let Some(at) = self.chosen else { return };
        let done = self.opening.want(ed, (state_of(ed), at), || {
            let (w, item) = (ed.world.snapshot(), self.items[at].clone());
            move || open_archive(&w, &item)
        });
        match done {
            Some(Ok(data)) => (self.data, self.problem) = (Some((at, data)), String::new()),
            Some(Err(e)) => (self.data, self.problem) = (None, e.0),
            None => {}
        }
    }
    fn save(&self, ed: &mut Editor, data: &ArchiveData, extension: &'static str, kind: &str) {
        let files = Files::save("Save construction package", format!("outstanding.{extension}"))
            .filter(kind, &[extension]);
        let w = data.world.clone();
        let write = move |path: &Path| match extension {
            "csv" => save_atomic(path, work_inventory(&w)?.as_bytes()),
            "pdf" => save_atomic(path, &work_sheets(&w)?.bytes),
            _ => write_file(&w, path, delivery_bounds(&w), None),
        };
        self.working.save(ed, files, "Save package", write, |_, (), path| {
            format!("Saved {}", path.file_name().unwrap_or_default().to_string_lossy())
        });
    }
}
impl Dialog for Archive {
    fn id(&self) -> &'static str {
        "constructionArchive"
    }
    fn title(&self) -> String {
        "Survey and work package archive".into()
    }
    fn size(&self) -> Vec2 {
        vec2(770.0, 430.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        self.read(ed);
        let read = self.data.as_ref().filter(|d| Some(d.0) == self.chosen).map(|d| &d.1);
        let words = match (self.working.text(), read) {
            (Some(text), _) => text,
            _ if self.opening.slow(ui) => "Reading…".into(),
            (None, Some(data)) => data.note.clone(),
            (None, None) => self.problem.clone(),
        };
        let note = Quiet::new(ui, &words, 3);
        let list = List {
            name: "archiveList",
            size: vec2(ui.available_width(), ui.available_height() - note.height - 8.0 - FEET),
            row: 30.0,
            count: self.items.len(),
            columns: &[],
            keys: true,
            opens: false,
        };
        let (items, before) = (&self.items, self.chosen);
        list.show(ui, &mut self.chosen, |ui, i, columns, color| {
            text(ui, columns[0], &items[i].label, 400, color);
            let said = ui.interact(columns[0], ui.scope_id().with(("record", i)), Sense::hover());
            said.named(&items[i].label);
        });
        if before != self.chosen {
            self.working.clear();
            ui.ctx().request_repaint();
        }
        note.show(ui, "archiveNote");
        let data = self.data.as_ref().filter(|d| Some(d.0) == self.chosen).map(|d| d.1.clone());
        let mut feet = Feet::new(ui);
        for (i, (text, extension, kind)) in OUTPUTS.into_iter().enumerate() {
            let able = data.as_ref().is_some_and(|d| d.current || i == 0) && !self.working.busy();
            if feet.left(ui, Button { text, enabled: able, ..Button::default() })
                && let Some(data) = &data
            {
                self.save(ed, data, extension, kind);
            }
        }
        !feet.right(ui, Button { text: "Close", ..Button::default() })
    }
}
