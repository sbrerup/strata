//! "Edit proposal steps": the plan as text, for those who want to change it by hand.

use super::found::Found;
use super::review::{Inbox, News};
use crate::gui::controls::text_area;
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Task;
use crate::gui::theme;
use egui::{Ui, Vec2, vec2};
use serde_json::{Value, json};
use std::sync::Arc;
use strata_assist::{Plan, plan_file};
use strata_core::{Result, World, fail};

const MOST: usize = 64 * 1024;

struct Steps {
    text: String,
    message: Option<String>,
    world: Arc<World>,
    task: Task<Plan>,
    inbox: Inbox,
}
pub fn open(ed: &mut Editor, world: Arc<World>, plan: &Plan, inbox: Inbox) {
    let (text, task) = (readable(plan), Task::default());
    ed.show_dialog(Steps { text, message: None, world, task, inbox });
}
/// Every step is a paragraph of its own.
fn readable(plan: &Plan) -> String {
    let title = plan.title.as_ref().map(|t| format!("\"title\": {},\n", json!(t)));
    let steps: Vec<_> = plan.steps.iter().map(airy).collect();
    format!("{{\n{}\"steps\": [\n\n{}\n\n]\n}}", title.unwrap_or_default(), steps.join(",\n\n"))
}
/// JSON with spaces, so that long lines can wrap.
fn airy(value: &Value) -> String {
    let list = |items: Vec<String>| items.join(", ");
    match value {
        Value::Array(items) => format!("[{}]", list(items.iter().map(airy).collect())),
        Value::Object(items) => {
            // What a step does comes first.
            let mut items: Vec<_> = items.iter().collect();
            items.sort_by_key(|(key, _)| *key != "op");
            let one = |(key, value)| format!("{}: {}", json!(key), airy(value));
            format!("{{{}}}", list(items.into_iter().map(one).collect()))
        }
        other => other.to_string(),
    }
}
impl Dialog for Steps {
    fn id(&self) -> &'static str {
        "assistEditSteps"
    }
    fn title(&self) -> String {
        "Edit proposal steps".into()
    }
    fn size(&self) -> Vec2 {
        vec2(640.0, 520.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        match self.task.poll() {
            Some(Ok(plan)) => {
                self.inbox.replace(Some(News::Steps(plan)));
                return false;
            }
            Some(Err(e)) => self.message = Some(e.0),
            None => {}
        }
        let width = ui.available_width();
        let height = ui.available_height() - 84.0;
        let text = text_area(ui, "assistSteps", &mut self.text, "", vec2(width, height.max(120.0)));
        if text.changed() {
            self.message = None;
        }
        let (message, color) = match &self.message {
            Some(problem) => (problem.as_str(), theme::PROBLEM),
            None => ("Previewing rechecks the entire plan against the original project.", theme::TINY),
        };
        let (_, place) = ui.allocate_space(vec2(width, 34.0));
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("message"));
        inside.set_clip_rect(place);
        let label = egui::Label::new(egui::RichText::new(message).font(theme::font(12.0, 400)).color(color));
        super::says(inside.add(label.wrap()), "assistStepsMessage", message);
        match (Footer { primary: "Recalculate", enabled: !self.task.running(), ..Footer::default() }).show(ui)
        {
            Pressed::Cancel => return false,
            Pressed::Primary => {
                let (text, world, look) = (self.text.clone(), self.world.clone(), ed.assets.look());
                self.task = ed.task(move || recalculate(&text, &world, &look));
            }
            _ => {}
        }
        true
    }
}
fn recalculate(text: &str, world: &World, look: &strata_assets::Look) -> Result<Plan> {
    if text.len() > MOST {
        fail!("Use a plan under 64 KiB.");
    }
    let plan = plan_file::from_text(text)?;
    Found::new(world, &plan, look)?;
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::{plan_file, readable};

    #[test]
    fn a_plan_as_text_is_still_that_plan() {
        let draw = r#"{"area": [[0, 0, 0], [2, 1, 0]], "block": "oak_planks", "name": "A \"quoted\" part", "op": "draw"}"#;
        let plan = plan_file::from_text(&format!(r#"{{"title": "Two", "steps": [{draw}, {draw}]}}"#));
        let plan = plan.expect("a plan");
        let text = readable(&plan);
        assert_eq!(plan_file::from_text(&text), Ok(plan));
        assert_eq!(text.matches("\n\n{\"op\": \"draw\", ").count(), 2, "{text}");
    }
}
