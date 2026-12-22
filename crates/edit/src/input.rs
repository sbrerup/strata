//! The tools, and what a builder does with the mouse and the keys.

use glam::DVec2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Hand,
    #[default]
    Build,
    Erase,
    Paint,
    Pick,
    Fill,
    Line,
    Box,
    Cylinder,
    Sphere,
    Paste,
    Detail,
}
impl Tool {
    /// In the order of the tool rail.
    pub const ALL: [Self; 13] = [
        Self::Select,
        Self::Hand,
        Self::Build,
        Self::Erase,
        Self::Paint,
        Self::Pick,
        Self::Fill,
        Self::Line,
        Self::Box,
        Self::Cylinder,
        Self::Sphere,
        Self::Paste,
        Self::Detail,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Hand => "Orbit",
            Self::Build => "Build",
            Self::Erase => "Erase",
            Self::Paint => "Paint",
            Self::Pick => "Pick",
            Self::Fill => "Fill",
            Self::Line => "Line",
            Self::Box => "Box",
            Self::Cylinder => "Cylinder",
            Self::Sphere => "Sphere",
            Self::Paste => "Paste",
            Self::Detail => "Detail",
        }
    }
    pub fn letter(self) -> char {
        ['V', 'H', 'B', 'E', 'P', 'I', 'K', 'L', 'U', 'C', 'O', 'T', 'J'][self as usize]
    }
    pub fn from_letter(letter: char) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.letter() == letter)
    }
    /// Build, Erase and Paint, which work while the button is down.
    pub fn is_brush(self) -> bool {
        matches!(self, Self::Build | Self::Erase | Self::Paint)
    }
    /// Line, Box, Cylinder and Sphere.
    pub fn is_shape(self) -> bool {
        matches!(self, Self::Line | Self::Box | Self::Cylinder | Self::Sphere)
    }
    /// Takes a first and a second click.
    pub fn takes_two(self) -> bool {
        self == Self::Select || self.is_shape()
    }
    /// Draws on both sides of the mirror planes.
    pub fn mirrors(self) -> bool {
        self.is_brush() || self.is_shape()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}
/// The modifier keys that are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// The Windows or Command key.
    pub logo: bool,
}
impl Mods {
    pub fn any(self) -> bool {
        self != Self::default()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// `A` to `Z`.
    Letter(char),
    /// 0 to 9, also from the number pad.
    Digit(u8),
    /// F1 to F12.
    F(u8),
    Space,
    Shift,
    Escape,
    Delete,
    Home,
    PageUp,
    PageDown,
    Left,
    Right,
    Up,
    Down,
    BracketLeft,
    BracketRight,
}
/// Positions are physical pixels from the upper left corner of the view. The first pixel
/// is 0, and fractions are allowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Move(DVec2),
    /// Raw mouse counts, right and down positive, without acceleration.
    Motion(DVec2),
    Press(Button, DVec2),
    Release(Button, DVec2),
    /// Notches up, with fractions: 120 units of angle or 80 pixels are one.
    Wheel(f64),
    KeyDown {
        key: Key,
        repeat: bool,
    },
    KeyUp(Key),
    /// Only the modifier keys changed.
    Mods,
    /// The pointer left the view.
    Leave,
    /// Another window or a field has the keyboard now.
    FocusLost,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters() {
        assert_eq!(Tool::ALL.map(Tool::letter).iter().collect::<String>(), "VHBEPIKLUCOTJ");
        for tool in Tool::ALL {
            assert_eq!(Tool::from_letter(tool.letter()), Some(tool));
        }
        assert_eq!(Tool::from_letter('Q'), None);
        assert_eq!(Tool::ALL.into_iter().filter(|t| t.takes_two()).count(), 5);
        assert_eq!(Tool::ALL.into_iter().filter(|t| t.mirrors()).count(), 7);
    }
}
