//! The words of a request: materials, styles and structures by name.

use super::blocks;
use regex_lite::{Captures, Regex};
use strata_core::block::registry;
use strata_core::{Result, fail};

/// A fixed pattern, compiled once. `\b`, `\d` and `\w` know ASCII only, as intended here.
macro_rules! re {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<regex_lite::Regex> =
            std::sync::LazyLock::new(|| regex_lite::Regex::new($pattern).expect("a valid pattern"));
        &*RE
    }};
}
/// Whether any of the words or phrases, separated by bars, occurs in a text.
macro_rules! has {
    ($text:expr, $words:expr) => {
        $crate::planner::words::re!(concat!(r"\b(?:", $words, r")\b")).is_match(&$text)
    };
}
pub(crate) use {has, re};

/// Lower case, without prefixes and underscores, with single spaces.
pub fn normalize(text: &str) -> String {
    let text = text.to_lowercase().replace("minecraft:", "").replace('_', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// The same with the numbers up to twelve as digits.
pub fn normalize_numbers(text: &str) -> String {
    const NUMBERS: [&str; 13] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let words: &Regex = re!(r"\b(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)\b");
    let digits = |m: &Captures| NUMBERS.iter().position(|n| *n == &m[0]).unwrap_or(0).to_string();
    words.replace_all(&normalize(text), digits).into_owned()
}
/// A number that a request wrote. One that is too long stays out of every range.
pub fn number(digits: &str) -> i64 {
    digits
        .parse()
        .unwrap_or(if digits.starts_with('-') { i64::MIN } else { i64::MAX })
        .clamp(-1 << 40, 1 << 40)
}

/// Where a phrase stands in a text as whole words.
fn whole_words<'a>(text: &'a str, phrase: &'a str) -> impl Iterator<Item = usize> + 'a {
    let word = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
    let byte = |i: usize| text.as_bytes().get(i);
    let edge = move |i: usize| word(i.checked_sub(1).and_then(byte)) != word(byte(i));
    let found = text.match_indices(phrase).map(|(i, _)| i);
    found.filter(move |i| !phrase.is_empty() && edge(*i) && edge(i + phrase.len()))
}
pub fn has_words(text: &str, phrase: &str) -> bool {
    whole_words(text, phrase).next().is_some()
}
pub fn remove_words(text: &str, phrase: &str) -> String {
    let (mut out, mut rest) = (String::new(), 0);
    for i in whole_words(text, phrase) {
        out.push_str(&text[rest..i]);
        rest = i + phrase.len();
    }
    out + &text[rest..]
}

/// "minecraft:oak planks" → "oak_planks"
pub fn id_of(name: &str) -> String {
    name.replace("minecraft:", "").trim().replace(' ', "_")
}
fn has_planks(id: &str) -> bool {
    registry().contains_key(&format!("{id}_planks"))
}
/// The id that a phrase of a drawing names. A bare wood means its planks.
pub fn drawn_block(phrase: &str) -> Result<String> {
    let phrase = phrase.strip_prefix("a ").or(phrase.strip_prefix("an ")).unwrap_or(phrase);
    let mut id = id_of(phrase);
    if has_planks(&id) {
        id += "_planks";
    }
    let state = blocks::valid_state(&id)?;
    let base = strata_core::block::base(&state);
    if !blocks::is_drawable(base) {
        let name: String = base.chars().take(80).collect();
        fail!("Unsupported drawing block {name}. Use lookup_blocks to find a building block.");
    }
    if base == "minecraft:air" {
        fail!("Use a draw step with explicit coordinates to erase design cells.");
    }
    Ok(id)
}
/// Every material in a text, by the longest name at each word. A bare wood means planks
/// until the selection or a named source gives the shape.
pub fn materials_in(text: &str) -> Vec<String> {
    let letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    let words: Vec<_> = text.split(|c| !letter(c)).filter(|w| !w.is_empty()).collect();
    let mut ids = vec![];
    let mut i = 0;
    while i < words.len() {
        let named = (1..=(words.len() - i).min(6)).rev().find_map(|n| {
            let mut id = words[i..i + n].join("_");
            if has_planks(&id) {
                id += "_planks";
            }
            if id == "brick" {
                id = "bricks".into();
            }
            registry().contains_key(&id).then_some((n, id))
        });
        i += named.as_ref().map_or(1, |(n, _)| *n);
        ids.extend(named.map(|(_, id)| id));
    }
    ids
}
/// "oak_stairs" → "oak"
pub fn family(id: &str) -> &str {
    let endings = ["_stairs", "_planks", "_slab", "_log"];
    endings.iter().find_map(|e| id.strip_suffix(e)).unwrap_or(id)
}
/// The material in the shape of the block that it replaces.
pub fn shaped(target: &str, source: &str) -> Result<String> {
    const SHAPES: [&str; 3] = ["_stairs", "_slab", "_log"];
    if SHAPES.iter().any(|s| target.ends_with(s)) {
        return Ok(target.to_owned());
    }
    let Some(shape) = SHAPES.iter().find(|s| source.ends_with(**s)) else { return Ok(target.to_owned()) };
    let mut id = family(target);
    if id.ends_with("bricks") || id.ends_with("tiles") {
        id = &id[..id.len() - 1];
    }
    let id = format!("{id}{shape}");
    if !registry().contains_key(&id) {
        fail!("Choose a material with a compatible {} block.", &shape[1..]);
    }
    Ok(id)
}

pub fn style_in(text: &str) -> Option<&str> {
    let styles = re!(
        r"\b(?:medieval|rustic|modern|desert|gothic|japanese|nordic|cherry|fantasy|ice|sakura|nether|jungle)\b"
    );
    styles.find(text).map(|m| m.as_str())
}
/// The kind of structure for `generate`.
pub fn kind_in(text: &str) -> Option<&'static str> {
    let kinds = [
        (has!(text, "castle|castles|fortress|a keep"), "castle"),
        (has!(text, "house|houses|cottages?|cabins?|home"), "house"),
        (has!(text, "markets?|marketplace|stalls?|merchants?"), "market"),
        (has!(text, "towers?|watchtowers?"), "tower"),
        (has!(text, "interior|furnish|bedroom|study|workshop"), "interior"),
        (has!(text, "garden|landscape|courtyard"), "garden"),
        (has!(text, "entrances?|gates?|gateway"), "entrance"),
        (has!(text, "roofs?|gable|gabled|hipped"), "roof"),
        (has!(text, "floors?|flooring"), "floor"),
    ];
    kinds.into_iter().find_map(|(named, kind)| named.then_some(kind))
}
