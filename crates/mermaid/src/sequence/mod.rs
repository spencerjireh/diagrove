//! The sequence diagram (docs/specs/06-mermaid.md, "Contract (M5)"): `parse` reads the
//! source into its structure, `layout` places the structure on a page.

mod layout;
mod parse;

pub use layout::layout;
pub use parse::parse;
