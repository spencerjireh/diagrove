//! The class diagram (docs/specs/06-mermaid.md, "Contract (M5, third round)"): `parse`
//! reads a source to its structure, `layout` places the structure as a page of shapes
//! and edges, each with its role. Not built yet: until it is, the type is refused as
//! it was before, so nothing is drawn wrongly.

use crate::source::Source;
use crate::structure::{Class, Error};
use diagrove_model::Page;
use diagrove_text::Fonts;

/// The structure the source describes.
pub fn parse(src: &Source<'_>) -> Result<Class, Error> {
    let word = src
        .header
        .1
        .split_whitespace()
        .next()
        .unwrap_or("classDiagram");
    Err(Error::unsupported(
        src.header.0,
        format!("{word} diagrams are not supported yet"),
    ))
}

/// The structure as one page: a root, one layer and the generated elements.
pub fn layout(_diagram: &Class, _fonts: &Fonts) -> Result<Page, Error> {
    Err(Error::unsupported(
        1,
        "classDiagram diagrams are not supported yet",
    ))
}
