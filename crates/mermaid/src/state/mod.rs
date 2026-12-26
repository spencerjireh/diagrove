//! The state diagram (docs/specs/06-mermaid.md, "Contract (M5, third round)"): `parse`
//! reads a source to its structure, `layout` places the structure as a page of shapes
//! and edges, each with its role. Not built yet: until it is, the type is refused as
//! it was before, so nothing is drawn wrongly.

use crate::source::Source;
use crate::structure::{Error, State};
use diagrove_model::Page;
use diagrove_text::Fonts;

/// The structure the source describes.
pub fn parse(src: &Source<'_>) -> Result<State, Error> {
    let word = src
        .header
        .1
        .split_whitespace()
        .next()
        .unwrap_or("stateDiagram");
    Err(Error::unsupported(
        src.header.0,
        format!("{word} diagrams are not supported yet"),
    ))
}

/// The structure as one page: a root, one layer and the generated elements.
pub fn layout(_diagram: &State, _fonts: &Fonts) -> Result<Page, Error> {
    Err(Error::unsupported(
        1,
        "stateDiagram diagrams are not supported yet",
    ))
}
