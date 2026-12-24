//! Auto-layout (docs/specs/09-agent-api.md, "Batch": the `Layout` operation).
//!
//! A layout is not an operation of the replica: `plan` turns a request into ordinary
//! operations (`Move`, `SetWaypoints`) that the caller applies with the rest of its
//! batch.
//!
//! The algorithms are Diagrove's own code, written from the published descriptions:
//! the layered layout follows Sugiyama, Tagawa and Toda (1981) in the form of Gansner,
//! Koutsofios, North and Vo (1993): cycle removal by reversing the back edges of a
//! depth-first search, longest-path ranks, crossing reduction by barycentre sweeps
//! over ranks with dummy vertices for long edges, and coordinates by least-squares
//! placement under the separation constraints. No third-party layout engine is used.
//!
//! What the result guarantees is in the contract and is tested in `tests/`:
//! - every shape of the set lies in one rank (a row for `down` and `up`, a column for
//!   `right` and `left`; a row of the grid); the ranks are bands that are at least
//!   `spacing.rank` apart, and two shapes of one rank are at least `spacing.node`
//!   apart, so no two shapes overlap;
//! - `layered`: an edge whose ends are not on a common cycle has its target in a
//!   later rank than its source;
//! - the top-left corner of the set's box does not move, and nothing is resized.

pub mod compound;
mod grid;
mod layered;
mod tree;

use diagrove_model::{Document, Element, ElementKind, Page};
use diagrove_replica::{Op, PageKey};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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
///
/// The page is the first one whose `id` is `request.page`. That is the page's key for
/// every page except an imported one with no ID or with the ID of an earlier page,
/// whose generated key a `Document` does not carry; a caller that holds the replica
/// uses [`plan_page`] with `Replica::page(key)` and has no such gap.
pub fn plan(doc: &Document, request: &Layout) -> Result<Vec<Op>, LayoutError> {
    check_spacing(request)?;
    let page = doc
        .pages
        .iter()
        .find(|p| p.id == request.page)
        .ok_or_else(|| LayoutError::NoPage(request.page.clone()))?;
    plan_page(page, request)
}

/// As [`plan`], on a page the caller has already found. The operations name the page
/// by `request.page`.
pub fn plan_page(page: &Page, request: &Layout) -> Result<Vec<Op>, LayoutError> {
    check_spacing(request)?;
    let set = shape_set(page, request)?;
    let edges = edges_among(page, &set);

    // Sizes and the old box, in the coordinates of the shapes' parent.
    let boxes: Vec<Box2> = set.iter().map(|e| Box2::of(e)).collect();
    let pairs: Vec<(usize, usize)> = edges.iter().map(|&(_, s, t)| (s, t)).collect();
    let flow = Flow::of(request.direction);
    let (node, rank) = (request.spacing.node, request.spacing.rank);
    let placed: Vec<(f64, f64)> = match request.algorithm {
        Algorithm::Grid => grid::layout(&boxes, node, rank),
        Algorithm::Layered => {
            let cross: Vec<f64> = boxes.iter().map(|b| flow.cross(b)).collect();
            let (ranks, at) = layered::layout(&cross, &pairs, node);
            in_ranks(&boxes, &ranks, &at, rank, flow)
        }
        Algorithm::Tree => {
            let cross: Vec<f64> = boxes.iter().map(|b| flow.cross(b)).collect();
            let (ranks, at) = tree::layout(&cross, &pairs, node)?;
            in_ranks(&boxes, &ranks, &at, rank, flow)
        }
    };

    let mut ops = Vec::new();
    if !set.is_empty() {
        let min = |f: fn(&Box2) -> f64| boxes.iter().map(f).fold(f64::INFINITY, f64::min);
        let (old_x, old_y) = (min(|b| b.left), min(|b| b.top));
        let new_x = placed.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let new_y = placed.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        for ((e, b), (x, y)) in set.iter().zip(&boxes).zip(&placed) {
            // The box's corner back to the geometry's `x`, `y` (they differ for a
            // negative width or height).
            let to =
                diagrove_geom::Point::new(old_x + (x - new_x) + b.dx, old_y + (y - new_y) + b.dy);
            let now = e.geometry.as_ref().map_or((0.0, 0.0), |g| (g.x, g.y));
            if (to.x, to.y) != now {
                ops.push(Op::Move {
                    page: request.page.clone(),
                    id: e.id.clone(),
                    to,
                });
            }
        }
    }
    for (edge, _, _) in edges {
        ops.push(Op::SetWaypoints {
            page: request.page.clone(),
            edge: edge.id.clone(),
            points: Vec::new(),
        });
    }
    Ok(ops)
}

fn check_spacing(request: &Layout) -> Result<(), LayoutError> {
    for v in [request.spacing.node, request.spacing.rank] {
        if !v.is_finite() || !(0.0..=1000.0).contains(&v) {
            return Err(LayoutError::InvalidValue(
                "spacing must be between 0 and 1000",
            ));
        }
    }
    Ok(())
}

/// The shapes to arrange, in the order the algorithms take them: as named (a repeated
/// id counts once), or in paint order for `ids: None`.
fn shape_set<'a>(page: &'a Page, request: &Layout) -> Result<Vec<&'a Element>, LayoutError> {
    let Some(ids) = &request.ids else {
        let layers: BTreeSet<&str> = page
            .layers()
            .into_iter()
            .filter(|l| l.visible)
            .map(|l| l.id.as_str())
            .collect();
        return Ok(page
            .elements()
            .iter()
            .filter(|e| {
                e.kind == ElementKind::Shape
                    && e.parent.as_deref().is_some_and(|p| layers.contains(p))
                    && !e.geometry.as_ref().is_some_and(|g| g.relative)
            })
            .collect());
    };
    let mut set: Vec<&Element> = Vec::with_capacity(ids.len());
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for id in ids {
        let e = page
            .get(id)
            .ok_or_else(|| LayoutError::NoElement(id.clone()))?;
        if e.kind != ElementKind::Shape {
            return Err(LayoutError::WrongKind(id.clone()));
        }
        if seen.insert(id.as_str()) {
            set.push(e);
        }
    }
    if set.windows(2).any(|w| w[0].parent != w[1].parent) {
        return Err(LayoutError::MixedParents);
    }
    if set
        .iter()
        .any(|e| e.geometry.as_ref().is_some_and(|g| g.relative))
    {
        return Err(LayoutError::InvalidValue(
            "a shape placed relative to its parent cannot be arranged",
        ));
    }
    Ok(set)
}

/// The edges with both ends in the set, in paint order, with the positions of their
/// source and target in the set.
fn edges_among<'a>(page: &'a Page, set: &[&Element]) -> Vec<(&'a Element, usize, usize)> {
    let index: BTreeMap<&str, usize> = set
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    page.elements()
        .iter()
        .filter(|e| e.kind == ElementKind::Edge)
        .filter_map(|e| {
            let s = index.get(e.source.as_deref()?)?;
            let t = index.get(e.target.as_deref()?)?;
            Some((e, *s, *t))
        })
        .collect()
}

/// The box a shape covers in its parent's coordinates. A `.drawio` file may carry a
/// negative width or height; the box is then to the left of or above `x`, `y`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Box2 {
    left: f64,
    top: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// From the box's corner to the geometry's `x`, `y`.
    dx: f64,
    dy: f64,
}

impl Box2 {
    fn of(e: &Element) -> Box2 {
        let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
        let (x, y, w, h) = e.geometry.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |g| {
            (finite(g.x), finite(g.y), finite(g.width), finite(g.height))
        });
        Box2 {
            left: x + w.min(0.0),
            top: y + h.min(0.0),
            width: w.abs(),
            height: h.abs(),
            dx: -w.min(0.0),
            dy: -h.min(0.0),
        }
    }
}

/// How ranks map to the page: which axis they follow and whether they are mirrored.
#[derive(Clone, Copy)]
struct Flow {
    /// Ranks are columns (`right`, `left`) instead of rows.
    columns: bool,
    /// The first rank is last on the page (`up`, `left`).
    mirrored: bool,
}

impl Flow {
    fn of(direction: Direction) -> Flow {
        Flow {
            columns: matches!(direction, Direction::Right | Direction::Left),
            mirrored: matches!(direction, Direction::Up | Direction::Left),
        }
    }

    /// A box's size along a rank.
    fn cross(self, b: &Box2) -> f64 {
        if self.columns {
            b.height
        } else {
            b.width
        }
    }

    /// A box's size across the ranks.
    fn main(self, b: &Box2) -> f64 {
        if self.columns {
            b.width
        } else {
            b.height
        }
    }
}

/// Top-left corners for shapes given their rank and their position along it. A rank
/// is as deep as its deepest shape, shapes are centred in it, and consecutive ranks
/// are `gap` apart.
fn in_ranks(boxes: &[Box2], ranks: &[usize], at: &[f64], gap: f64, flow: Flow) -> Vec<(f64, f64)> {
    let count = ranks.iter().map(|r| r + 1).max().unwrap_or(0);
    let mut depth = vec![0.0_f64; count];
    let mut used = vec![false; count];
    for (b, &r) in boxes.iter().zip(ranks) {
        depth[r] = depth[r].max(flow.main(b));
        used[r] = true;
    }
    // Where each rank starts; a rank without shapes takes no room.
    let mut start = vec![0.0_f64; count];
    let mut next = 0.0;
    for r in 0..count {
        start[r] = next;
        if used[r] {
            next += depth[r] + gap;
        }
    }
    let total = if next > 0.0 { next - gap } else { 0.0 };
    boxes
        .iter()
        .zip(ranks)
        .zip(at)
        .map(|((b, &r), &along)| {
            let size = flow.main(b);
            let mut across = start[r] + (depth[r] - size) / 2.0;
            if flow.mirrored {
                across = total - across - size;
            }
            if flow.columns {
                (across, along)
            } else {
                (along, across)
            }
        })
        .collect()
}
