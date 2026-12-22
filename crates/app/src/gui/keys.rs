//! What a key means, on whatever keyboard.

use super::viewport::key;
use egui::{Event, Key as K, PointerButton, Pos2, vec2};
use strata_edit::Key;

/// Keys that count by their place while flying and walking, as on an American keyboard.
const FLIGHT: [K; 6] = [K::W, K::A, K::S, K::D, K::Q, K::E];

/// A digit by its place in the top row or the number pad.
pub fn digit(physical: Option<K>) -> Option<Key> {
    physical.and_then(|p| key(p, None)).filter(|k| matches!(k, Key::Digit(_)))
}
/// A key while flying or walking. W A S D are Z Q S D on a French keyboard, and what
/// is written on a key there trades places with them. Digits stay digits with Shift.
pub fn placed(k: K, physical: Option<K>) -> Option<Key> {
    let trades = |p: &K| FLIGHT.contains(p) || (FLIGHT.contains(&k) && p.name().len() == 1);
    match physical.filter(trades) {
        Some(p) => key(p, None),
        None => digit(physical).or_else(|| key(k, physical)),
    }
}

/// What is held down, and what every key meant when it was pressed.
///
/// Shift changes the meaning of a key that is held: Shift+7 is a slash on many keyboards,
/// and a 7 once Shift is up. The slash would then never seem to be released, and its next
/// press would pass for a repetition.
///
/// Another program hears when something is let go after the user went there.
#[derive(Debug, Default)]
pub struct Held {
    keys: Vec<(K, K)>,
    buttons: Vec<PointerButton>,
    at: Pos2,
}
impl Held {
    pub fn keep(&mut self, events: &mut Vec<Event>) {
        let mut i = 0;
        while let Some(event) = events.get_mut(i) {
            i += 1;
            match event {
                Event::Key { key, physical_key: Some(place), pressed, .. } => {
                    match self.keys.iter().position(|(p, _)| p == place) {
                        Some(i) if *pressed => *key = self.keys[i].1,
                        Some(i) => *key = self.keys.swap_remove(i).1,
                        None if *pressed => self.keys.push((*place, *key)),
                        None => {}
                    }
                }
                Event::PointerMoved(at) => self.at = *at,
                Event::PointerButton { button, pressed, .. } => {
                    self.buttons.retain(|b| b != button);
                    if *pressed {
                        self.buttons.push(*button);
                    }
                }
                Event::WindowFocused(false) => {
                    self.keys.clear();
                    let pos = self.at;
                    let let_go = std::mem::take(&mut self.buttons).into_iter().flat_map(|button| {
                        let up = Event::PointerButton {
                            pos,
                            button,
                            pressed: false,
                            modifiers: Default::default(),
                        };
                        // After a way like this it is no click.
                        [Event::PointerMoved(pos + vec2(99.0, 0.0)), Event::PointerMoved(pos), up]
                    });
                    events.splice(i..i, let_go);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_goes_by_the_place_of_a_key() {
        let letter = |c| Some(Key::Letter(c));
        // A French keyboard.
        assert_eq!(placed(K::Z, Some(K::W)), letter('W'));
        assert_eq!(placed(K::Q, Some(K::A)), letter('A'));
        assert_eq!(placed(K::A, Some(K::Q)), letter('Q'));
        assert_eq!(placed(K::W, Some(K::Z)), letter('Z'));
        assert_eq!(placed(K::Quote, Some(K::Num4)), Some(Key::Digit(4)));
        // A German one only trades Y and Z, which do not fly.
        assert_eq!(placed(K::Z, Some(K::Y)), letter('Z'));
        assert_eq!(placed(K::S, Some(K::S)), letter('S'));
        // Shift+7 is a slash on a Danish one.
        assert_eq!(placed(K::Slash, Some(K::Num7)), Some(Key::Digit(7)));
        assert_eq!(placed(K::Slash, Some(K::Slash)), None);
        assert_eq!(placed(K::W, None), letter('W'));
    }
    #[test]
    fn a_key_keeps_its_meaning_while_it_is_down() {
        let press = |key, place, pressed| Event::Key {
            key,
            physical_key: Some(place),
            pressed,
            repeat: false,
            modifiers: Default::default(),
        };
        let mut held = Held::default();
        let mut events = vec![
            press(K::Slash, K::Num7, true),
            press(K::Num7, K::Num7, true),
            press(K::Num7, K::Num7, false),
            press(K::Num7, K::Num7, true),
            press(K::Exclamationmark, K::Num1, true),
            Event::WindowFocused(false),
            press(K::Num1, K::Num1, true),
        ];
        held.keep(&mut events);
        let keys =
            events.iter().filter_map(|e| if let Event::Key { key, .. } = e { Some(*key) } else { None });
        let want = [K::Slash, K::Slash, K::Slash, K::Num7, K::Exclamationmark, K::Num1];
        assert_eq!(keys.collect::<Vec<_>>(), want);
    }
}
