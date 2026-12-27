//! Mermaid source to native elements (docs/specs/06-mermaid.md, "Contract (M5)").
//!
//! `structure` parses a source to the diagram's structure, the form the evals compare
//! with upstream Mermaid; `render` also lays it out as a page of ordinary shapes and
//! edges that the normal renderer draws. mermaid.js is not run anywhere.
//!
//! This file, `structure.rs` and `source.rs` are the interface the two builders and
//! the command line share. The flowchart lives in `flowchart/`, the sequence diagram
//! in `sequence/`, the class diagram in `class/`, the state diagram in `state/` and
//! the ER diagram in `er/`; each owns its directory. `export.rs` is the other direction:
//! a page of ordinary shapes to a flowchart source.

pub mod class;
pub mod er;
pub mod export;
pub mod flowchart;
pub mod sequence;
pub mod source;
pub mod state;
pub mod structure;

use diagrove_model::Page;
use diagrove_text::Fonts;

pub use source::{Kind, Source};
pub use structure::{Diagram, Error, ErrorKind};

pub mod live;

/// The property every generated element carries; its value is the element's role
/// (06, "Roles").
pub const ROLE: &str = "mermaid";

/// A source laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Rendered {
    pub structure: Diagram,
    /// One page with a root and one layer, holding the generated elements.
    pub page: Page,
}

/// The structure of `source`.
pub fn structure(source: &str) -> Result<Diagram, Error> {
    let src = Source::read(source)?;
    match src.kind {
        Kind::Flowchart => flowchart::parse(&src).map(Diagram::Flowchart),
        Kind::Sequence => sequence::parse(&src).map(Diagram::Sequence),
        Kind::Class => class::parse(&src).map(Diagram::Class),
        Kind::State => state::parse(&src).map(Diagram::State),
        Kind::Er => er::parse(&src).map(Diagram::Er),
    }
}

/// The structure of `source` and its layout. Depends only on the source and the
/// fonts: the same input gives the same page.
pub fn render(source: &str, fonts: &Fonts) -> Result<Rendered, Error> {
    let structure = structure(source)?;
    let page = match &structure {
        Diagram::Flowchart(f) => flowchart::layout(f, fonts)?,
        Diagram::Sequence(s) => sequence::layout(s, fonts)?,
        Diagram::Class(c) => class::layout(c, fonts)?,
        Diagram::State(s) => state::layout(s, fonts)?,
        Diagram::Er(e) => er::layout(e, fonts)?,
    };
    Ok(Rendered { structure, page })
}
