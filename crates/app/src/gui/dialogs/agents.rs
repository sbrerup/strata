//! "Local agent": how Claude Code and others get to the open project.

use crate::gui::assist;
use crate::gui::controls::{check_with, heading, muted, note, separator, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::jobs::Files;
use crate::gui::theme;
use crate::gui::widgets::{Button, Kind, Name};
use egui::{Ui, Vec2, vec2};
use std::cell::Cell;
use std::rc::Rc;
use strata_assist::live;

const TERMINAL: &str = if cfg!(windows) { "PowerShell" } else { "a terminal" };

#[derive(Default)]
struct Agents {
    /// What just happened, and whether it is a problem.
    status: Option<(String, bool)>,
    /// A plan file was chosen, which has a dialog of its own.
    leaves: Rc<Cell<bool>>,
}
pub fn open(ed: &mut Editor) {
    // Maybe another window or program was in the way before.
    let status = assist::retry(ed).err().map(|e| (e.0, true));
    ed.show_dialog(Agents { status, leaves: Rc::default() });
}
impl Dialog for Agents {
    fn id(&self) -> &'static str {
        "assistLocal"
    }
    fn title(&self) -> String {
        "Strata Assist · Local agent".into()
    }
    fn size(&self) -> Vec2 {
        vec2(580.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        heading(ui, "Build with Claude Code, Codex or another agent");
        muted(
            ui,
            "An agent on this computer can read the project you have open, including unsaved edits, notes, \
             furnishings, survey blocks and images. It may send these to its model provider. It cannot change \
             your build. You review and apply each proposal in Assist.",
        );
        ui.add_space(4.0);
        let mut on = assist::allowed(ed);
        if check_with(ui, &mut on, "Let agents connect", "").named("assistLocalAllow").clicked() {
            self.status = assist::allow(ed, on).err().map(|e| (e.0, true));
        }
        ui.add_space(-4.0);
        let under = egui::Margin { left: 24, ..egui::Margin::ZERO };
        egui::Frame::new().inner_margin(under).show(ui, |ui| {
            tiny(ui, "Covers every project you open, until you turn it off here.");
        });
        ui.add_space(4.0);
        muted(ui, "Set up your agent once with its command or the MCP JSON. Then ask it for a change.");
        let width = (ui.available_width() - 16.0) / 3.0;
        let run = format!("Run it once in {TERMINAL}");
        let claude = format!("Copy a command to register this editor with Claude Code. {run}.");
        let codex = format!("Copy a command to register this editor with Codex CLI. {run}.");
        ui.horizontal(|ui| {
            let mut copy = |text, name, tip: &str| {
                Button { text, name, tip, kind: Kind::Boxed, ..Button::default() }.wide(ui, width).clicked()
            };
            let mut copied = None;
            if copy("Copy Claude Code setup", "assistLocalClaude", &claude) {
                let done = format!(
                    "Command copied. {run} to add strata_editor to Claude Code. New sessions can use it."
                );
                copied = Some((live::claude_setup(), done));
            }
            if copy("Copy Codex setup", "assistLocalCodex", &codex) {
                let done = format!("Command copied. {run} to add strata_editor to your Codex settings.");
                copied = Some((live::codex_setup(), done));
            }
            if copy("Copy MCP config", "assistLocalMcp", "Copy JSON for clients that use mcpServers.") {
                let config = serde_json::to_string_pretty(&live::mcp_config()).unwrap_or_default();
                let done = "MCP configuration copied. Add it to your agent's settings.";
                copied = Some((config, done.to_owned()));
            }
            if let Some((text, done)) = copied {
                ui.ctx().copy_text(text);
                self.status = Some((done, false));
            }
        });
        // Its room is there from the start, so that nothing below moves.
        let (text, wrong) = self.status.clone().unwrap_or_default();
        let color = if wrong { theme::PROBLEM } else { theme::rgb(0x75_d9_bb) };
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 34.0));
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt("status"));
        note(&mut line, &text, color).named(&format!("assistLocalStatus: {text}")).named("assistLocalStatus");
        separator(ui);
        let mut file = false;
        ui.horizontal(|ui| {
            let button = Button {
                text: "Review plan file…",
                name: "assistLocalFile",
                kind: Kind::Boxed,
                tip: "Recalculate a plan against this project. No connection needed.",
                ..Button::default()
            };
            let room = assist::beside(ui, &button);
            ui.allocate_ui(vec2(room, 34.0), |ui| {
                ui.set_width(room);
                tiny(
                    ui,
                    "Open a JSON plan for review without an agent. You can also drop a .plan.json file onto \
                     the editor.",
                );
            });
            file = button.add(ui).clicked();
        });
        if file {
            let files = Files::open("Review local plan").filter("JSON plans", &["json"]);
            let leaves = self.leaves.clone();
            ed.choose_file(files, move |ed, path| {
                leaves.set(true);
                assist::review_file(ed, path);
            });
        }
        let done = Footer { cancel: "", primary: "Done", ..Footer::default() }.show(ui);
        done != Pressed::Primary && !self.leaves.get()
    }
}
