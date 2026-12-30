//! Excalidraw scenes to native elements and back (docs/specs/07-excalidraw.md,
//! "Contract (M6, first round): import", "Contract (M6, third round): export" and
//! "Contract (M6, fourth round): shapes as images").
//!
//! `import` reads a scene in any of its three forms (JSON, SVG with an embedded scene,
//! PNG with an embedded scene) and gives a document with one page of ordinary shapes
//! and edges. `export` writes a page as a scene, as far as a scene can hold it.
//! Nothing of Excalidraw is run anywhere. This file is the interface the command line
//! and the editor share.

mod export;
mod input;
mod json;
mod map;
mod text;

use std::fmt;

use diagrove_model::Document;

/// A scene imported.
#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    /// One page (`Page-1`) with a root, one layer and the cells.
    pub document: Document,
    /// The lines for elements left out or approximated, in the contract's order and
    /// wording (07, "Notes"), without line ends.
    pub notes: Vec<String>,
}

/// The input cannot be read (07, "Input"). The message is one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Whether `bytes` look like one of the three input forms: a PNG with the scene's
/// chunk keyword, text with the SVG payload marker, or a JSON object with an
/// `elements` array and an accepted `type`. For choosing between this import and the
/// `.drawio` reader when a file is opened; `import` is the final word.
///
/// For JSON a missing `type` is accepted, as `import` accepts it.
pub fn is_scene(bytes: &[u8]) -> bool {
    input::is_scene(bytes)
}

/// The document for a scene. Depends only on the bytes: the same input gives the
/// same document and notes.
pub fn import(bytes: &[u8]) -> Result<Imported, Error> {
    let scene = input::scene(bytes)?;
    Ok(map::build(&scene))
}

/// A page exported as a scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The scene: one JSON object as text (07, "Contract (M6, third round): export",
    /// "The scene").
    pub scene: String,
    /// The lines for cells left out or approximated, in the contract's order and
    /// wording (07, export, "Notes"), without line ends.
    pub notes: Vec<String>,
}

/// The scene for a page. Depends only on the page: the same page gives the same
/// text and notes.
///
/// A shape Excalidraw has no element for is written as a picture of it, drawn by
/// the SVG export with the bundled fonts (07, "Contract (M6, fourth round): shapes
/// as images").
pub fn export(page: &diagrove_model::Page) -> Exported {
    export::build(page, None)
}

/// [`export`] with the fonts given instead of a fresh load of the bundled ones, for
/// a caller that holds them already. With the bundled fonts the result is the same.
pub fn export_with_fonts(page: &diagrove_model::Page, fonts: &diagrove_text::Fonts) -> Exported {
    export::build(page, Some(fonts))
}
