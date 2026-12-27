//! Native shapes to a Mermaid flowchart source (docs/specs/06-mermaid.md, "Contract
//! (M5, fourth round): export of native shapes"): nodes, edges, texts and containment
//! only; positions, sizes and styling are dropped.

use diagrove_model::Page;

/// A page as a Mermaid source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    /// The flowchart source: UTF-8, `\n` line ends, the last line ended too.
    pub source: String,
    /// The IDs (as in the document) of the edges left out, in document order.
    pub left_out: Vec<String>,
}

/// The first line of every exported source.
pub const HEADER: &str = "flowchart TB";

/// `page` as a flowchart source. Depends only on the page.
///
/// Not built yet: gives the header alone and leaves no edge out.
pub fn flowchart(page: &Page) -> Exported {
    let _ = page;
    Exported {
        source: format!("{HEADER}\n"),
        left_out: Vec::new(),
    }
}
