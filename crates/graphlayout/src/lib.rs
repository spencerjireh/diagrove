//! Layout of graphs with nested clusters, on boxes and points alone.
//!
//! This crate knows nothing of documents or operations, so that whatever draws a
//! page (the scene, through the Mermaid crate) can use it. `diagrove-layout` turns a
//! layout of a page's shapes into operations; `diagrove-mermaid` lays its diagrams
//! out with `compound`.

pub mod compound;

/// The way ranks run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Down,
    Right,
    Up,
    Left,
}
