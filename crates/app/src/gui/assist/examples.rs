//! Requests to start with, chosen for what is open.

use strata_core::World;

pub type Example = (&'static str, &'static str);

const CHECK: Example = ("Check the build", "Check the build");
const WIDEN: Example = ("Widen the selection", "Widen by 2 along X");
const CHEAPER: Example = ("Reduce cost by 25%", "Reduce cost by 25%");

pub fn examples(w: &World, surveyed: bool) -> [Example; 3] {
    let has = |name: &str| w.parts.iter().any(|p| p.name == name);
    let part = w.selection.and_then(|area| w.parts.iter().find(|p| p.source == area));
    let copies = part.filter(|p| !p.copies.is_empty());
    if w.extensions.contains_key("Waterfront") {
        return [
            CHECK,
            ("Trace access to A1", "Why can’t I reach upstairs in A1?"),
            (
                "Revise the Waterfront",
                "Raise the quay by three, widen the street to nine, increase to three floors and use brick \
                 roofing",
            ),
        ];
    }
    if has("Road and parapets") {
        return [
            CHECK,
            ("Widen the linked road", "Widen Road and parapets by 2 along Z, repeat center"),
            ("Change the road surface", "Replace polished andesite with stone bricks in Road and parapets"),
        ];
    }
    if w.selection.is_none() && has("Tower roof and flag") {
        return [
            CHECK,
            ("Change the mill flag", "Replace red wool with blue wool in Tower roof and flag"),
            ("Check the gallery route", "Route from -5,6,2 to -5,11,1"),
        ];
    }
    if copies.is_some_and(|p| p.name.to_lowercase().contains("roof")) {
        return [
            ("Lighten the linked roof", "Make the whole roof lighter. Keep the ridge and pitch."),
            ("Try a darker roof", "Make the whole roof darker"),
            ("Check the selection", "Check the build"),
        ];
    }
    if copies.is_some() {
        return [CHECK, ("Widen this part", WIDEN.1), CHEAPER];
    }
    if w.count == 0 && !surveyed {
        return [
            ("Compare three Japanese castles", "Show three Japanese castle designs"),
            ("Build a house with gardens", "Build a Nordic house with a garden"),
            ("Design a marketplace", "Show three market variations"),
        ];
    }
    if w.selection.is_some_and(|area| area.size().y == 1) {
        return [
            CHECK,
            ("Compare floor patterns", "Show three floor designs"),
            ("Try three entrances", "Show three entrance designs"),
        ];
    }
    [CHECK, WIDEN, CHEAPER]
}
