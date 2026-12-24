//! The sequence diagram (docs/specs/06-mermaid.md, "Contract (M5)"). Not built yet: both
//! functions refuse.

use crate::source::Source;
use crate::structure::{Error, Sequence};
use diagrove_model::Page;
use diagrove_text::Fonts;

/// The structure the source describes.
pub fn parse(src: &Source<'_>) -> Result<Sequence, Error> {
    Err(Error::unsupported(
        src.header.0,
        "the sequence diagram is not built yet",
    ))
}

/// The structure as one page of shapes and edges, each with its role.
pub fn layout(_diagram: &Sequence, _fonts: &Fonts) -> Result<Page, Error> {
    Err(Error::unsupported(
        1,
        "the sequence diagram is not built yet",
    ))
}
