//! Auto-layout (docs/specs/09-agent-api.md, "Batch": the `Layout` operation).
//!
//! A layout is not an operation of the replica: `plan` turns a request into ordinary
//! operations (`Move`, `SetWaypoints`) that the caller applies with the rest of its
//! batch. This file fixes the interface the server calls; the algorithms are M4-5.

use diagrove_model::Document;
use diagrove_replica::{Op, PageKey};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The value of `{"Layout": ...}` in a batch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// A page key. The caller resolves `@N` before calling `plan`.
    pub page: PageKey,
    /// The shapes to arrange; `None` is every top-level shape of the visible layers.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    pub algorithm: Algorithm,
    #[serde(default)]
    pub direction: Direction,
    #[serde(default)]
    pub spacing: Spacing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    Layered,
    Tree,
    Grid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    #[default]
    Down,
    Right,
    Up,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spacing {
    pub node: f64,
    pub rank: f64,
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            node: 40.0,
            rank: 60.0,
        }
    }
}

/// Why a layout cannot run. The server maps these to the batch's refusal codes:
/// `NoPage` `no_page`, `NoElement` `no_element`, `WrongKind` `wrong_kind`,
/// `MixedParents` `mixed_parents`, `InvalidValue` `invalid_value`, `NotAForest`
/// `layout`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    NoPage(PageKey),
    NoElement(String),
    /// An id that is not a shape.
    WrongKind(String),
    MixedParents,
    /// A spacing outside 0 to 1000 or not finite.
    InvalidValue(&'static str),
    /// `tree` on edges that do not form a forest.
    NotAForest,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::NoPage(p) => write!(f, "no page {p}"),
            LayoutError::NoElement(id) => write!(f, "no element {id}"),
            LayoutError::WrongKind(id) => write!(f, "{id} is not a shape"),
            LayoutError::MixedParents => write!(f, "the shapes do not share one parent"),
            LayoutError::InvalidValue(what) => write!(f, "{what}"),
            LayoutError::NotAForest => write!(f, "the edges do not form a forest"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// The operations that arrange `doc` as `request` asks, in the order to apply them.
/// `doc` is the document as it stands when the layout runs, earlier operations of the
/// same batch included. The result is deterministic.
pub fn plan(doc: &Document, request: &Layout) -> Result<Vec<Op>, LayoutError> {
    let _ = doc;
    for v in [request.spacing.node, request.spacing.rank] {
        if !v.is_finite() || !(0.0..=1000.0).contains(&v) {
            return Err(LayoutError::InvalidValue(
                "spacing must be between 0 and 1000",
            ));
        }
    }
    // M4-5: not built yet.
    Err(LayoutError::InvalidValue("layout is not built yet"))
}
