//! "Local proposal": a brief for a design tool on this computer, and the five fields that come
//! back from it. Nothing is sent, and nothing is applied without a look.

use super::super::site::list::says;
use crate::gui::controls::{button, muted, note, text_area};
use crate::gui::editor::Editor;
use crate::gui::jobs::Files;
use crate::gui::theme;
use crate::gui::widgets::{Button, HEIGHT, Kind};
use egui::{Ui, vec2};
use std::cell::RefCell;
use std::rc::Rc;
use strata_core::format::save_atomic;
use strata_core::{Error, Result};
use strata_plan::alternatives::{Comparison, MAX_PROPOSAL, Prices, Proposal};

pub struct Draft {
    text: String,
    status: String,
    failed: bool,
    /// What a file dialog brought, or how writing went.
    news: Rc<RefCell<Option<News>>>,
}
enum News {
    Saved(Result),
    Loaded(Result<String>),
}
const FILE: (&str, &[&str]) = ("JSON", &["json"]);

fn read(path: &std::path::Path) -> Result<String> {
    use std::io::Read as _;
    let refused = |_| Error("Choose a readable JSON file up to 4 KiB.".into());
    let mut text = String::new();
    let file = std::fs::File::open(path).map_err(refused)?;
    file.take(MAX_PROPOSAL as u64 + 1).read_to_string(&mut text).map_err(refused)?;
    if text.len() > MAX_PROPOSAL { Err(refused(std::io::ErrorKind::InvalidData.into())) } else { Ok(text) }
}
impl Draft {
    pub fn new(text: String) -> Self {
        Self { text, status: String::new(), failed: false, news: Rc::default() }
    }
    fn say(&mut self, status: impl Into<String>, failed: bool) {
        (self.status, self.failed) = (status.into(), failed);
    }
    /// Gives a proposal that was read and may be reviewed.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        ed: &mut Editor,
        context: Option<(&Comparison, &Prices)>,
        example: &Proposal,
        height: f32,
    ) -> Option<Proposal> {
        match self.news.take() {
            Some(News::Saved(Ok(()))) => self.say("Brief saved on this computer.", false),
            Some(News::Loaded(Ok(text))) => {
                self.text = text;
                self.say("", false);
            }
            Some(News::Saved(Err(e)) | News::Loaded(Err(e))) => self.say(e.0, true),
            None => {}
        }
        muted(
            ui,
            "Optional offline workflow. Save a JSON brief for a local design tool or AI model. The brief \
             includes dimensions, quantities, prices and permitted materials. Strata sends nothing. Paste a \
             five-field proposal below to edit it in Alternatives before applying.",
        );
        let size = vec2(ui.available_width(), height - 134.0);
        text_area(ui, "proposalJson", &mut self.text, "", size);
        let mut reviewed = None;
        ui.horizontal(|ui| {
            if button(ui, "Save brief…").clicked() {
                match context {
                    Some((comparison, prices)) => self.save(ed, comparison.brief(prices, example)),
                    None => self.say("Select a valid comparison footprint first.", true),
                }
            }
            if button(ui, "Load JSON…").clicked() {
                self.load(ed);
            }
            let review = Button {
                text: "Review proposal",
                name: "reviewProposal",
                kind: Kind::Boxed,
                ..Button::default()
            };
            let width = review.width(ui) + 30.0;
            ui.add_space((ui.available_width() - width).max(0.0));
            let (_, place) = ui.allocate_space(vec2(width, HEIGHT));
            if review.show(ui, place).clicked() {
                match Proposal::parse(&self.text) {
                    Ok(proposal) => {
                        self.say("", false);
                        reviewed = Some(proposal);
                    }
                    Err(e) => self.say(e.0, true),
                }
            }
        });
        let color = if self.failed { theme::PROBLEM } else { theme::MUTED };
        says(note(ui, &self.status, color), "proposalStatus", &self.status);
        reviewed
    }
    fn save(&self, ed: &mut Editor, brief: String) {
        let news = self.news.clone();
        let files = Files::save("Save design brief", "brief.json".into())
            .filter(FILE.0, FILE.1)
            .within(ed.settings.folder("exportFolder"));
        ed.choose_file(files, move |ed, path| {
            let write = move || save_atomic(&path, brief.as_bytes());
            ed.write(write, move |_, written| *news.borrow_mut() = Some(News::Saved(written)));
        });
    }
    fn load(&self, ed: &mut Editor) {
        let news = self.news.clone();
        let files = Files::open("Load proposal").filter(FILE.0, FILE.1);
        ed.choose_file(files, move |ed, path| {
            ed.later(move || read(&path), move |_, text| *news.borrow_mut() = Some(News::Loaded(text)));
        });
    }
}
