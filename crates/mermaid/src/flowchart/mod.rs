//! The flowchart (docs/specs/06-mermaid.md, "Contract (M5)"): `parse` reads a source
//! to its structure, `layout` places the structure as a page of shapes and edges.

pub(crate) mod draw;
mod parse;
pub(crate) mod text;

use crate::source::Source;
use crate::structure::{Error, Flowchart};
use diagrove_model::Page;
use diagrove_text::Fonts;

/// The structure the source describes.
pub fn parse(src: &Source<'_>) -> Result<Flowchart, Error> {
    parse::parse(src)
}

/// The structure as one page of shapes and edges, each with its role.
pub fn layout(diagram: &Flowchart, fonts: &Fonts) -> Result<Page, Error> {
    draw::layout(diagram, fonts)
}
