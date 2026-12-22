//! Changes to the project: one place looks at every finished edit before it is kept.

use super::dialog::{Answer, Message};
use super::editor::Editor;
use strata_core::objects::{DetailLoss, detail_loss, skip_detail_loss};
use strata_core::{Area, Error, Id, Pos, Result, World, coords};
use strata_core::{amount, number};
use strata_edit::{Action, CORAL, Context, Mark, Outline, SKY, ToolState, Verdict};
use strata_plan::delivery::{REFUSAL_LEGEND, Refusal, SiteReview, review_edit};

/// The questions about an edit, in this order. Each is asked at most once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Details,
    Site,
    Hidden,
}
enum Asked {
    Loss(DetailLoss),
    Site(SiteReview),
    Hidden(usize),
    Refused(Refusal),
}
/// What has to be answered before the active edit may be kept.
fn examine(w: &World, from: Step, ceiling: i32) -> Option<Asked> {
    let allowed = w.active.as_ref().is_some_and(|e| e.allow_detail_change);
    if from <= Step::Details && !allowed {
        let loss = detail_loss(w, None);
        if loss.count() > 0 {
            return Some(Asked::Loss(loss));
        }
    }
    if from <= Step::Site {
        match review_edit(w) {
            Ok(None) => {}
            Ok(Some(review)) => return Some(Asked::Site(review)),
            Err(refusal) => return Some(Asked::Refused(refusal)),
        }
    }
    let hidden = strata_edit::hidden_changes(w, ceiling);
    (hidden > 0).then_some(Asked::Hidden(hidden))
}
fn outline(p: Pos, color: strata_edit::Color) -> Mark {
    Mark { outline: Outline::Cells(Area::at(p)), color, fill: 0.3, opacity: 1.0 }
}

impl Editor {
    /// Use the tools on the open project.
    pub fn with<R>(&mut self, act: impl FnOnce(&mut ToolState, &mut Context) -> R) -> R {
        let look = self.assets.look();
        let boxes = |id: Id, show: &mut dyn FnMut(&[(glam::Vec3, glam::Vec3)])| show(&look.model(id).pick);
        let ceiling = self.tools.planes.ceiling();
        let mut asked = None;
        let mut review = |w: &mut World| match examine(w, Step::Details, ceiling) {
            None => Verdict::Keep,
            Some(question) => {
                let refused = matches!(question, Asked::Refused(_));
                asked = Some(question);
                if refused { Verdict::Discard } else { Verdict::Wait }
            }
        };
        let mut cx = Context { world: &mut self.world, boxes: &boxes, review: &mut review };
        let result = act(&mut self.tools, &mut cx);
        if let Some(asked) = asked {
            self.raise(asked);
        }
        self.take_actions();
        result
    }
    fn take_actions(&mut self) {
        for action in std::mem::take(&mut self.tools.actions) {
            match action {
                Action::Toast(text) => self.toast(text),
                Action::Warning(text) => self.warn(text),
                Action::Sound { block, remove } => self.sound(block, remove),
                Action::Inspect { object, cell } => super::details::inspect(self, object, cell),
            }
        }
    }
    /// Change the project as one undo step.
    pub fn apply(&mut self, name: &str, change: impl FnOnce(&mut World) -> Result) {
        self.apply_then(name, change, |_| ());
    }
    /// The same, and `after` once the change is kept. That can be later, after questions.
    pub fn apply_then(
        &mut self,
        name: &str,
        change: impl FnOnce(&mut World) -> Result,
        after: impl FnOnce(&mut Self) + 'static,
    ) {
        let before = self.world.revision;
        self.with(|tools, cx| tools.apply(cx, name, change));
        if self.tools.waiting() {
            self.after = Some(Box::new(after));
        } else if self.world.revision != before {
            after(self);
        }
    }
    /// The edit is kept or dropped after its last question.
    fn conclude(&mut self, keep: bool) {
        self.tools.settle(&mut self.world, keep);
        self.take_actions();
        if let Some(after) = self.after.take().filter(|_| keep) {
            after(self);
        }
    }
    fn continue_with(&mut self, step: Step) {
        match examine(&self.world, step, self.tools.planes.ceiling()) {
            None => self.conclude(true),
            Some(asked) => self.raise(asked),
        }
    }
    fn raise(&mut self, asked: Asked) {
        match asked {
            Asked::Loss(loss) => self.ask_loss(loss),
            Asked::Site(review) => self.ask_site(review),
            Asked::Hidden(count) => {
                let y = self.tools.planes.ceiling();
                let text = format!("This edit changes {} above Y {y}.", amount(count as i64, "hidden block"));
                let message = Message::new("Hidden layers", text)
                    .id("hiddenEditDialog")
                    .buttons("Apply and show all", "Cancel")
                    .careful();
                self.ask(message, |ed, answer| {
                    let keep = answer == Answer::Yes;
                    if keep {
                        ed.tools.planes.cut = false;
                    }
                    ed.conclude(keep);
                });
            }
            Asked::Refused(refusal) => {
                if self.tools.waiting() {
                    self.conclude(false);
                }
                self.show_refusal(refusal);
            }
        }
    }
    fn ask_site(&mut self, review: SiteReview) {
        let message = Message::new("Review site changes", review.text.clone())
            .id("siteReview")
            .note(review.details.clone())
            .buttons("Apply to proposal", "Cancel")
            .other("Inspect locations…")
            .careful();
        self.ask(message, move |ed, answer| match answer {
            Answer::Yes => ed.continue_with(Step::Hidden),
            Answer::No => ed.conclude(false),
            // The question comes back after looking around.
            Answer::Other(_) => {
                let changes = review.changes.clone();
                super::dialogs::site::inspect(ed, changes, move |ed| ed.ask_site(review));
            }
        });
    }
    /// Say why an edit or export is not possible, and show where.
    pub fn show_refusal(&mut self, refusal: Refusal) {
        let detail = refusal.detail.map(|p| outline(p, SKY));
        let edit = refusal.edit.map(|p| outline(p, CORAL));
        let marks: Vec<_> = detail.into_iter().chain(edit).collect();
        let mut message = Message::new("Strata", refusal.message);
        if !marks.is_empty() {
            let mut place = Area::EMPTY;
            refusal.detail.into_iter().chain(refusal.edit).for_each(|p| place.add(p));
            message = Message { title: "Keep site support".into(), place: Some(place), ..message };
            message = message.note(REFUSAL_LEGEND);
            self.marks.insert("refusal", marks);
        }
        self.ask(message, |ed, _| drop(ed.marks.remove("refusal")));
    }
    fn ask_loss(&mut self, loss: DetailLoss) {
        let text = format!(
            "This edit would discard or strand {} detailed blocks or objects.",
            number(loss.count() as i64)
        );
        let places: Vec<_> = loss.cells.iter().take(100).map(|p| coords(*p, ", ")).collect();
        let mut message = Message::new("Protect details", text)
            .id("detailLossDialog")
            .note(format!("It would {}.", loss.reason))
            .buttons("Remove details", "Cancel")
            .details(places.join("\n"))
            .careful();
        let moved = self.world.active.as_ref().is_some_and(|e| e.transferred.is_some());
        if !moved {
            let objects = !loss.removed.is_empty();
            message = message.other(if objects {
                "Keep original objects and affected blocks"
            } else {
                "Skip affected"
            });
        }
        self.ask(message, move |ed, answer| match answer {
            Answer::Yes => {
                if let Some(edit) = &mut ed.world.active {
                    edit.allow_detail_change = true;
                }
                ed.continue_with(Step::Site);
            }
            Answer::No => ed.conclude(false),
            Answer::Other(_) => match ed.skip(&loss) {
                Ok(()) => ed.continue_with(Step::Site),
                Err(e) => {
                    ed.conclude(false);
                    ed.warn(e.0);
                }
            },
        });
    }
    fn skip(&mut self, loss: &DetailLoss) -> Result {
        skip_detail_loss(&mut self.world, loss)?;
        // Play joins blocks whatever the option in the editor says.
        let connect = self.tools.settings.connect;
        self.tools.settings.connect |= self.play.is_some();
        let joined = self.tools.join(&mut self.world);
        self.tools.settings.connect = connect;
        joined?;
        // What was put back may still lose its support to the rest of the edit.
        match detail_loss(&self.world, None) {
            left if left.count() > 0 => Err(Error(format!("Some details cannot be kept. {}", left.reason))),
            _ => Ok(()),
        }
    }
}
