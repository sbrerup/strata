//! Where a new survey goes, and a name for an approved design.

use super::super::materials::work::Working;
use crate::gui::controls::{Number, caption, check, combo, field, muted};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme::{self, font};
use crate::gui::widgets::{HEIGHT, Name, line};
use egui::{Align2, Sense, Ui, Vec2, vec2};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use strata_core::World;
use strata_plan::reconcile::{Alignment, SurveyRecord, extent, orientation_label};

const LIMIT: i32 = 30_000_000;
const LABEL: f32 = 168.0;

struct Align {
    alignment: Alignment,
    incoming: Arc<World>,
    checked: bool,
    working: Working,
    done: Rc<Cell<bool>>,
}
pub fn open(ed: &mut Editor, alignment: Alignment, incoming: World) {
    let incoming = Arc::new(incoming);
    let (working, done) = (Working::default(), Rc::default());
    ed.show_dialog(Align { alignment, incoming, checked: false, working, done });
}
fn row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        caption(ui, label, LABEL);
        value(ui);
    });
}
fn fact(ui: &mut Ui, label: &str, text: &str) {
    row(ui, label, |ui| {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), HEIGHT));
        let at = rect.left_center();
        line(ui, at, Align2::LEFT_CENTER, text, font(13.0, 550), theme::BRIGHT, rect.width());
        let said = ui.interact(rect, ui.scope_id().with(label), Sense::hover());
        said.named(&format!("{label}: {text}"));
    });
}
impl Dialog for Align {
    fn id(&self) -> &'static str {
        "alignSurvey"
    }
    fn title(&self) -> String {
        "Align complete survey".into()
    }
    fn size(&self) -> Vec2 {
        vec2(540.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let before = self.alignment;
        fact(ui, "Attached site", &extent(before.site));
        fact(ui, "Incoming coordinates", &extent(before.incoming));
        let a = &mut self.alignment;
        row(ui, "Orientation", |ui| {
            let labels: Vec<String> = (0..8).map(orientation_label).collect();
            let mut chosen = usize::from(a.orientation);
            combo(ui, "surveyOrientation", &mut chosen, &labels, 190.0);
            a.orientation = chosen as u8;
        });
        for (axis, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
            row(ui, &format!("Rotated minimum {letter}"), |ui| {
                let name = format!("survey{letter}");
                let field = Number { width: 190.0, ..Number::whole(&name, -LIMIT..=LIMIT) };
                field.show(ui, &mut a.origin[axis]);
            });
        }
        fact(ui, "Aligned coordinates", &extent(self.alignment.aligned()));
        if self.alignment != before {
            self.checked = false;
        }
        ui.add_space(4.0);
        let agreed = "I checked the alignment and full survey coverage. Missing cells count as air.";
        check(ui, &mut self.checked, agreed);
        if let Some(text) = self.working.text() {
            muted(ui, &text);
        }
        let enabled = self.checked && !self.working.busy();
        match (Footer { primary: "Import survey", enabled, ..Footer::default() }).show(ui) {
            Pressed::Cancel => return false,
            Pressed::Primary => {
                let (w, incoming) = (ed.world.snapshot(), self.incoming.clone());
                let (Alignment { origin, orientation, .. }, done) = (self.alignment, self.done.clone());
                let make = move || SurveyRecord::new(&w, &incoming, origin, orientation);
                self.working.start(ed, "Importing…", super::NAME, make, move |ed, record| {
                    done.set(true);
                    ed.apply("Import construction survey", |w| {
                        record.add(w);
                        Ok(())
                    });
                });
            }
            _ => {}
        }
        !self.done.get()
    }
}

/// Asks for the name of an approved revision.
pub struct Naming<F> {
    name: String,
    then: Option<F>,
}
impl<F: FnOnce(&mut Editor, String) + 'static> Naming<F> {
    pub fn new(then: F) -> Self {
        Self { name: String::new(), then: Some(then) }
    }
}
impl<F: FnOnce(&mut Editor, String) + 'static> Dialog for Naming<F> {
    fn id(&self) -> &'static str {
        "approveDesign"
    }
    fn title(&self) -> String {
        "Approve current design".into()
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        ui.label("New approved revision name");
        let width = ui.available_width();
        let name = field(ui, "approvalName", &mut self.name, "", width);
        if ed.dialogs.fresh {
            name.request_focus();
        }
        let enabled = !self.name.trim().is_empty();
        match (Footer { primary: "Approve", enabled, ..Footer::default() }).show(ui) {
            Pressed::Primary => {
                if let Some(then) = self.then.take() {
                    then(ed, self.name.trim().to_owned());
                }
                false
            }
            pressed => pressed != Pressed::Cancel,
        }
    }
}
