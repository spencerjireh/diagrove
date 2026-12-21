//! Feature census: counts which draw.io features a set of files uses, so that work
//! can be ranked by how often a feature occurs in diagrams drawn by other people.
//!
//! The census reads style strings only. It knows nothing about what Diagrove can
//! render, and takes its input as plain data so that this crate needs no importer.
//!
//! Output rows are `kind`, `name`, `files`, `pages`, `cells`, where kind is one of
//! `shape`, `style-key`, `edge-style`, `perimeter`, `marker`:
//!
//! - `shape`: the `shape=` value. Without one, the first bare style name that draw.io's
//!   default stylesheet maps to a shape (`ellipse`, `rhombus`, `swimlane`, ...); without
//!   that, `rectangle` for a vertex and `connector` for an edge. Inline stencils
//!   (`shape=stencil(...)`) are counted under `stencil(inline)`.
//! - `style-key`: every key of a `key=value` pair, on vertices and edges.
//! - `edge-style`: the `edgeStyle=` value of an edge, `none` when the key is absent
//!   or empty.
//! - `perimeter`: the `perimeter=` value of a vertex. Without one, the perimeter the
//!   stylesheet gives the bare style name, else `rectanglePerimeter`.
//! - `marker`: the `startArrow=` and `endArrow=` values of an edge other than `none`.
//!   An edge without `endArrow` counts `classic`, draw.io's default.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Header of the tab-separated output.
pub const HEADER: &str = "kind\tname\tfiles\tpages\tcells";

/// What the census needs to know about one cell.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CellStyle {
    /// True for an edge, false for a vertex. Layers and the root are not passed in.
    pub edge: bool,
    /// Bare style names (segments without `=`), in order.
    pub tokens: Vec<String>,
    /// `key=value` pairs in order; for a repeated key the last one wins.
    pub pairs: Vec<(String, String)>,
}

impl CellStyle {
    /// Splits a raw style string. Segments are trimmed; empty ones are dropped.
    pub fn parse(edge: bool, style: &str) -> Self {
        let mut out = Self {
            edge,
            ..Self::default()
        };
        for segment in style.split(';') {
            let segment = segment.trim();
            if segment.is_empty() {
                continue;
            }
            match segment.split_once('=') {
                Some((k, v)) => out.pairs.push((k.trim().to_owned(), v.trim().to_owned())),
                None => out.tokens.push(segment.to_owned()),
            }
        }
        out
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
    }
}

/// Bare style names of draw.io's default stylesheet that select a shape, with the
/// shape and, where the stylesheet sets one, the perimeter.
const NAMED_STYLES: &[(&str, &str, Option<&str>)] = &[
    ("ellipse", "ellipse", Some("ellipsePerimeter")),
    ("rhombus", "rhombus", Some("rhombusPerimeter")),
    ("triangle", "triangle", Some("trianglePerimeter")),
    ("line", "line", None),
    ("image", "image", None),
    ("icon", "label", None),
    ("label", "label", None),
    ("swimlane", "swimlane", None),
    ("roundImage", "image", Some("ellipsePerimeter")),
    ("rhombusImage", "image", Some("rhombusPerimeter")),
    ("arrow", "arrow", None),
    ("text", "text", None),
    ("group", "group", None),
    ("edgeLabel", "text", None),
];

fn named(cell: &CellStyle) -> Option<&'static (&'static str, &'static str, Option<&'static str>)> {
    cell.tokens
        .iter()
        .find_map(|t| NAMED_STYLES.iter().find(|(name, _, _)| name == t))
}

fn shape_of(cell: &CellStyle) -> String {
    if let Some(shape) = cell.get("shape") {
        return if shape.starts_with("stencil(") {
            "stencil(inline)".to_owned()
        } else {
            shape.to_owned()
        };
    }
    match named(cell) {
        Some((_, shape, _)) => (*shape).to_owned(),
        None if cell.edge => "connector".to_owned(),
        None => "rectangle".to_owned(),
    }
}

/// The `(kind, name)` features one cell uses, without duplicates.
pub fn features(cell: &CellStyle) -> BTreeSet<(&'static str, String)> {
    let mut out = BTreeSet::new();
    out.insert(("shape", shape_of(cell)));
    for (key, _) in &cell.pairs {
        if !key.is_empty() {
            out.insert(("style-key", key.clone()));
        }
    }
    if cell.edge {
        let style = cell.get("edgeStyle").unwrap_or("none");
        out.insert(("edge-style", style.to_owned()));
        if let Some(start) = cell.get("startArrow").filter(|v| *v != "none") {
            out.insert(("marker", start.to_owned()));
        }
        let end = cell.get("endArrow").unwrap_or("classic");
        if end != "none" {
            out.insert(("marker", end.to_owned()));
        }
    } else {
        let perimeter = cell
            .get("perimeter")
            .or_else(|| named(cell).and_then(|(_, _, p)| *p))
            .unwrap_or("rectanglePerimeter");
        out.insert(("perimeter", perimeter.to_owned()));
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub files: usize,
    pub pages: usize,
    pub cells: usize,
}

/// Running totals over the files added so far.
#[derive(Clone, Debug, Default)]
pub struct Census {
    counts: BTreeMap<(&'static str, String), Counts>,
    pub files: usize,
    pub pages: usize,
    pub cells: usize,
}

impl Census {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one file, given the cells of each of its pages.
    pub fn add_file(&mut self, pages: &[Vec<CellStyle>]) {
        self.files += 1;
        let mut in_file = BTreeSet::new();
        for page in pages {
            self.pages += 1;
            let mut in_page = BTreeSet::new();
            for cell in page {
                self.cells += 1;
                for feature in features(cell) {
                    self.counts.entry(feature.clone()).or_default().cells += 1;
                    in_page.insert(feature);
                }
            }
            for feature in in_page {
                self.counts.entry(feature.clone()).or_default().pages += 1;
                in_file.insert(feature);
            }
        }
        for feature in in_file {
            self.counts.entry(feature).or_default().files += 1;
        }
    }

    /// Rows ordered by kind, then by files, pages and cells descending, then by name.
    pub fn rows(&self) -> Vec<(&'static str, &str, Counts)> {
        let mut rows: Vec<_> = self
            .counts
            .iter()
            .map(|((kind, name), counts)| (*kind, name.as_str(), *counts))
            .collect();
        rows.sort_by(|a, b| {
            a.0.cmp(b.0)
                .then(b.2.files.cmp(&a.2.files))
                .then(b.2.pages.cmp(&a.2.pages))
                .then(b.2.cells.cmp(&a.2.cells))
                .then(a.1.cmp(b.1))
        });
        rows
    }

    /// The census as tab-separated text with [`HEADER`] as its first line. Tabs and
    /// line breaks inside a name are replaced by spaces.
    pub fn to_tsv(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        for (kind, name, c) in self.rows() {
            let name: String = name
                .chars()
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect();
            let _ = writeln!(out, "{kind}\t{name}\t{}\t{}\t{}", c.files, c.pages, c.cells);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(cell: &CellStyle, kind: &str) -> Vec<String> {
        features(cell)
            .into_iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, n)| n)
            .collect()
    }

    #[test]
    fn vertex_defaults() {
        let c = CellStyle::parse(false, "rounded=0;whiteSpace=wrap;html=1;");
        assert_eq!(names(&c, "shape"), ["rectangle"]);
        assert_eq!(names(&c, "perimeter"), ["rectanglePerimeter"]);
        assert_eq!(names(&c, "style-key"), ["html", "rounded", "whiteSpace"]);
        assert!(names(&c, "edge-style").is_empty());
        assert!(names(&c, "marker").is_empty());
    }

    #[test]
    fn named_style_gives_shape_and_perimeter() {
        let c = CellStyle::parse(false, "ellipse;whiteSpace=wrap;html=1;");
        assert_eq!(names(&c, "shape"), ["ellipse"]);
        assert_eq!(names(&c, "perimeter"), ["ellipsePerimeter"]);
    }

    #[test]
    fn explicit_shape_and_perimeter_win() {
        let c = CellStyle::parse(
            false,
            "ellipse;shape=cloud;perimeter=hexagonPerimeter2;shape=hexagon",
        );
        assert_eq!(names(&c, "shape"), ["hexagon"]);
        assert_eq!(names(&c, "perimeter"), ["hexagonPerimeter2"]);
    }

    #[test]
    fn inline_stencils_share_one_name() {
        let c = CellStyle::parse(false, "shape=stencil(abc123);");
        assert_eq!(names(&c, "shape"), ["stencil(inline)"]);
    }

    #[test]
    fn edge_defaults_and_markers() {
        let c = CellStyle::parse(true, "html=1;");
        assert_eq!(names(&c, "shape"), ["connector"]);
        assert_eq!(names(&c, "edge-style"), ["none"]);
        assert_eq!(names(&c, "marker"), ["classic"]);
        assert!(names(&c, "perimeter").is_empty());

        let c = CellStyle::parse(
            true,
            "edgeStyle=orthogonalEdgeStyle;startArrow=oval;endArrow=none;",
        );
        assert_eq!(names(&c, "edge-style"), ["orthogonalEdgeStyle"]);
        assert_eq!(names(&c, "marker"), ["oval"]);

        let c = CellStyle::parse(true, "startArrow=block;endArrow=block;");
        assert_eq!(names(&c, "marker"), ["block"]);
    }

    #[test]
    fn counts_files_pages_and_cells() {
        let rect = CellStyle::parse(false, "html=1;");
        let ellipse = CellStyle::parse(false, "ellipse;html=1;");
        let mut census = Census::new();
        census.add_file(&[
            vec![rect.clone(), rect.clone()],
            vec![rect.clone(), ellipse],
        ]);
        census.add_file(&[vec![rect]]);
        assert_eq!((census.files, census.pages, census.cells), (2, 3, 5));
        let rows = census.rows();
        let find = |kind: &str, name: &str| {
            rows.iter()
                .find(|(k, n, _)| *k == kind && *n == name)
                .map(|(_, _, c)| (c.files, c.pages, c.cells))
        };
        assert_eq!(find("shape", "rectangle"), Some((2, 3, 4)));
        assert_eq!(find("shape", "ellipse"), Some((1, 1, 1)));
        assert_eq!(find("style-key", "html"), Some((2, 3, 5)));
        let tsv = census.to_tsv();
        assert!(tsv.starts_with("kind\tname\tfiles\tpages\tcells\n"));
        assert!(tsv.contains("shape\trectangle\t2\t3\t4\n"));
    }
}
