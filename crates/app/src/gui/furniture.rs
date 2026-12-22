//! New armor stands, displays, frames and paintings.

use super::editor::Editor;

/// They are made in the panel for details, next to those that are there.
pub fn open(ed: &mut Editor) {
    super::details::furnish(ed);
}
