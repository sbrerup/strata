//! What the empty cells of the selection do to the site.

use crate::gui::dialog::{Answer, Message};
use crate::gui::editor::Editor;
use strata_core::intent::clear_count;
use strata_core::number;
use strata_core::{Area, Result, World};

fn count(w: &World, area: Area) -> Result<[i64; 3]> {
    let mut placed = 0;
    w.visit(area, |_, _| placed += 1);
    let cleared = clear_count(w, area)?;
    Ok([placed, cleared, area.volume() as i64 - placed - cleared])
}
pub fn open(ed: &mut Editor) {
    let Some(area) = ed.world.selection else {
        return ed.toast("Select a region to control its empty cells");
    };
    let w = ed.world.snapshot();
    ed.later(
        move || count(&w, area),
        move |ed, counts| match counts {
            Ok(counts) => ask(ed, area, counts),
            Err(e) => ed.warn(e.0),
        },
    );
}
fn ask(ed: &mut Editor, area: Area, counts: [i64; 3]) {
    let [placed, cleared, untouched] = counts.map(number);
    let text = format!("{placed} placed   ·   {cleared} cleared   ·   {untouched} untouched");
    let message = Message::new("Placement instructions", text)
        .id("intentDialog")
        .note(
            "Choose what happens to existing site blocks in the empty cells of this selection. Placed \
             blocks always take priority.",
        )
        .other("Leave gaps untouched")
        .buttons("Clear gaps", "Cancel")
        .careful();
    ed.ask(message, move |ed, answer| {
        if answer != Answer::No {
            let clear = answer == Answer::Yes;
            ed.apply("Placement instructions", |w| w.intent.mark(area, clear, ""));
        }
    });
}
