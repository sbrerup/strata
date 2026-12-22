//! The tutorial as it is written in TUTORIAL.md: a heading of the second level begins a
//! lesson, one of the third a step, and the quote in a step says how to tell that it worked.

use crate::gui::theme::{self, font};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32};
use std::sync::LazyLock;

pub struct Step {
    pub title: String,
    pub body: Vec<String>,
    pub check: String,
    /// The file and what it shows.
    pub picture: Option<(String, String)>,
}
pub struct Lesson {
    pub title: String,
    pub steps: Vec<Step>,
}
const SOURCE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../TUTORIAL.md"));
pub static LESSONS: LazyLock<Vec<Lesson>> = LazyLock::new(|| parse(SOURCE));

fn parse(source: &str) -> Vec<Lesson> {
    let source = source.replace("\r\n", "\n");
    let lesson = |text: &str| {
        let mut parts = text.split("\n### ");
        let title = parts.next().unwrap_or_default().trim().to_owned();
        Lesson { title, steps: parts.map(step).collect() }
    };
    source.split("\n## ").skip(1).map(lesson).filter(|l| !l.steps.is_empty()).collect()
}
fn step(text: &str) -> Step {
    let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
    let mut rest = rest.to_owned();
    let mut picture = None;
    if let Some((from, to, alt, file)) = image(&rest) {
        picture = Some((file.to_owned(), alt.to_owned()));
        rest.replace_range(from..to, "");
    }
    let mut parts = rest.split("\n> ");
    let paragraphs = |s: &str| {
        s.split("\n\n").map(|p| p.trim().replace('\n', " ")).filter(|p| !p.is_empty()).collect::<Vec<_>>()
    };
    let body = paragraphs(parts.next().unwrap_or_default());
    let check = paragraphs(parts.next().unwrap_or_default()).join("\n");
    Step { title: title.trim().into(), body, check, picture }
}
/// Where the first `![alt](file)` begins and ends, and what is in it.
fn image(text: &str) -> Option<(usize, usize, &str, &str)> {
    let from = text.find("![")?;
    let (alt, rest) = text[from + 2..].split_once("](")?;
    let (file, _) = rest.split_once(')')?;
    Some((from, from + alt.len() + file.len() + 5, alt, file))
}

/// Text with **strong** words, `keys` and [links](…), of which only the words are left.
pub fn layout(text: &str, size: f32, height: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |strong: bool, code: bool| TextFormat {
        font_id: font(size, if strong { 700 } else { 400 }),
        color: if strong && !code { theme::BRIGHT } else { color },
        background: if code { Color32::from_white_alpha(20) } else { Color32::TRANSPARENT },
        expand_bg: 1.5,
        line_height: Some(height),
        valign: Align::Center,
        ..TextFormat::default()
    };
    let (mut strong, mut rest) = (false, text);
    while let Some(at) = rest.find(['*', '`', '[']) {
        job.append(&rest[..at], 0.0, format(strong, false));
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("**") {
            strong = !strong;
            rest = after;
        } else if let Some((code, after)) = rest.strip_prefix('`').and_then(|r| r.split_once('`')) {
            // Gaps instead of spaces, so that a coordinate stays on one line.
            for (i, word) in code.split(' ').enumerate() {
                job.append(word, if i > 0 { size * 0.28 } else { 0.0 }, format(strong, true));
            }
            rest = after;
        } else if let Some((words, after)) = rest.strip_prefix('[').and_then(|r| r.split_once("](")) {
            job.append(words, 0.0, format(strong, false));
            rest = after.split_once(')').map_or("", |(_, after)| after);
        } else {
            job.append(&rest[..1], 0.0, format(strong, false));
            rest = &rest[1..];
        }
    }
    job.append(rest, 0.0, format(strong, false));
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tutorial_is_complete() {
        let steps: Vec<_> = LESSONS.iter().map(|l| l.steps.len()).collect();
        assert_eq!(steps, [6, 4, 8, 3]);
        assert_eq!(LESSONS[0].title, "Build a room");
        let all = || LESSONS.iter().flat_map(|l| &l.steps);
        assert!(all().all(|s| !s.title.is_empty() && !s.body.is_empty() && !s.check.is_empty()));
        assert!(all().all(|s| !s.check.contains("> ") && s.body.iter().all(|p| !p.contains("!["))));
        let pictures: Vec<_> = all().filter_map(|s| s.picture.as_ref()).collect();
        assert_eq!(pictures.len(), 16);
        for (file, alt) in pictures {
            assert!(super::super::pictures::natural(file).is_some(), "{file}");
            assert!(!alt.is_empty());
        }
    }
    #[test]
    fn marks_are_not_shown() {
        let job = layout("Press **Ctrl + N** at `0, 0`, see [the roof](#a) * 2", 15.0, 21.0, Color32::GRAY);
        assert_eq!(job.text, "Press Ctrl + N at 0,0, see the roof * 2");
        for text in ["**", "a `b", "[x](", "[", "`", "ä*ö", ""] {
            layout(text, 15.0, 21.0, Color32::GRAY);
        }
        for step in LESSONS.iter().flat_map(|l| &l.steps) {
            for text in step.body.iter().chain([&step.check]) {
                assert!(!layout(text, 15.0, 21.0, Color32::GRAY).text.contains(['*', '`']), "{text}");
            }
        }
    }
    #[test]
    fn a_broken_file_gives_no_lessons() {
        assert!(
            parse("").is_empty() && parse("# Title\n\ntext").is_empty() && parse("\n## A\n\nb").is_empty()
        );
        let odd = parse("x\r\n## A\r\n### B\r\n![c](d");
        assert_eq!((odd.len(), odd[0].steps[0].title.as_str()), (1, "B"));
    }
}
