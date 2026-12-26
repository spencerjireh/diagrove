//! The state diagram (docs/specs/06-mermaid.md, "Contract (M5, third round)"): `parse`
//! reads a source to its structure, `layout` places the structure as a page of shapes
//! and edges, each with its role.

mod draw;
mod parse;

use crate::source::Source;
use crate::structure::{Error, State};
use diagrove_model::Page;
use diagrove_text::Fonts;

/// The structure the source describes.
pub fn parse(src: &Source<'_>) -> Result<State, Error> {
    parse::parse(src)
}

/// The structure as one page: a root, one layer and the generated elements.
pub fn layout(diagram: &State, fonts: &Fonts) -> Result<Page, Error> {
    draw::layout(diagram, fonts)
}
