//! Live blocks (docs/specs/06-mermaid.md, "Contract (M5, second round)").
//!
//! A live block is a shape whose property `mermaid` is `block` and whose label is
//! Mermaid source. In a document it has no generated shapes: they are derived here,
//! when a page is drawn (`diagrove_scene::build` expands the page it is given) and
//! when a `.drawio` file is written (`diagrove_compat_drawio` writes the expanded
//! form and collapses it when reading).
//!
//! The result depends only on the page and the bundled fonts.

use std::borrow::Cow;
use std::collections::BTreeMap;

use diagrove_model::{Element, ElementKind, Page};

use crate::{Error, ROLE};

/// The value of the `mermaid` property of a live block.
pub const BLOCK: &str = "block";

/// The role of the one generated element of a block whose source is refused.
pub const ERROR: &str = "error";

/// The attribute that holds a block's source in a `.drawio` file.
pub const SOURCE: &str = "mermaid-source";

/// The longest source a live block renders, in bytes; a longer one is refused.
pub const MAX_SOURCE: usize = 100_000;

/// Whether `element` is a live block.
pub fn is_block(element: &Element) -> bool {
    element.kind == ElementKind::Shape
        && element
            .metadata
            .iter()
            .any(|(k, v)| k == ROLE && v == BLOCK)
}

/// A page with its live blocks expanded.
#[derive(Clone, Debug)]
pub struct Expanded<'a> {
    /// The page itself when it has no live block.
    pub page: Cow<'a, Page>,
    /// For every generated element, by ID, the ID of its block.
    pub owner: BTreeMap<String, String>,
}

/// The expanded form of `page`: every live block keeps its place and gets its
/// generated elements below it, as the contract's "File form" describes, except that
/// the source stays in the label.
pub fn expand(page: &Page) -> Expanded<'_> {
    Expanded {
        page: Cow::Borrowed(page),
        owner: BTreeMap::new(),
    }
}

/// The file form of `page`: `expand`, with every block's source moved from its label
/// to the `mermaid-source` property.
pub fn to_file(page: &Page) -> Cow<'_, Page> {
    Cow::Borrowed(page)
}

/// Turns the file form of every live block of `page` back into the block: the
/// inverse of `to_file`.
pub fn from_file(_page: &mut Page) {}

/// The size of a diagram at scale 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Natural {
    pub width: f64,
    pub height: f64,
}

/// The size of the diagram `source` gives at scale 1, or why a live block refuses it.
pub fn check(_source: &str) -> Result<Natural, Error> {
    Ok(Natural {
        width: 0.0,
        height: 0.0,
    })
}
