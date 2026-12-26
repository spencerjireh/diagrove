//! What the class diagram and the ER diagram read and draw alike (06, third round,
//! "Common to the three"): text, `classDef` and `style` pieces, the lines that are
//! read and ignored, and the page's frame and edges.

use std::collections::HashMap;

use diagrove_geom::{Point, Rect};
use diagrove_graphlayout::compound::Route;
use diagrove_model::{Element, ElementKind, Geometry, Page};

use crate::flowchart::draw::{element, leave, middle};
use crate::flowchart::text::decode;
use crate::structure::{Direction, Error, Styles};

pub(crate) const ROOT: &str = "0";
pub(crate) const LAYER: &str = "1";
/// Around the diagram on the page.
pub(crate) const MARGIN: f64 = 20.0;
/// Nesting deeper than this is refused.
pub(crate) const MAX_DEPTH: usize = 64;

pub(crate) fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `text` after `word` when `word` stands there as a whole word.
pub(crate) fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(word)?;
    match rest.chars().next() {
        None => Some(rest),
        Some(c) if c.is_whitespace() => Some(rest),
        _ => None,
    }
}

/// Where `pattern` first stands outside double quotes.
pub(crate) fn find_outside_quotes(text: &str, pattern: &str) -> Option<usize> {
    let b = text.as_bytes();
    let p = pattern.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            quoted = !quoted;
        } else if !quoted && b[i..].starts_with(p) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// A statement without a `%%` comment after it. A comment starts the line or follows
/// a blank, outside quotes.
pub(crate) fn strip_comment(text: &str) -> &str {
    let b = text.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            quoted = !quoted;
        } else if !quoted
            && b[i] == b'%'
            && b.get(i + 1) == Some(&b'%')
            && (i == 0 || b[i - 1].is_ascii_whitespace())
        {
            return &text[..i];
        }
        i += 1;
    }
    text
}

/// A text at the start of `text` in double quotes: what is between them and what
/// follows.
pub(crate) fn quoted(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

/// A text as it is shown (06: quotes removed, `<br>` forms as line breaks, entity
/// codes decoded). A Markdown string is refused, and so is a quote that opens the
/// text and does not close it.
pub(crate) fn shown(raw: &str, line: usize) -> Result<String, Error> {
    let t = raw.trim();
    if t.starts_with('"') && (t.len() < 2 || !t.ends_with('"')) {
        return Err(Error::parse(line, "the quoted text is not closed"));
    }
    let inner = if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        &t[1..t.len() - 1]
    } else {
        t
    };
    if t.starts_with('"') && inner.trim_start().starts_with('`') {
        return Err(Error::unsupported(
            line,
            "Markdown strings are not supported yet",
        ));
    }
    Ok(decode(inner))
}

pub(crate) fn direction(text: &str, line: usize) -> Result<Direction, Error> {
    match text.trim() {
        "TB" | "TD" => Ok(Direction::TB),
        "BT" => Ok(Direction::BT),
        "LR" => Ok(Direction::LR),
        "RL" => Ok(Direction::RL),
        other => Err(Error::parse(
            line,
            format!("expected a direction (TB, TD, BT, LR or RL), found {other:?}"),
        )),
    }
}

/// A line that is read and ignored.
pub(crate) enum Ignored {
    No,
    Line,
    /// `accDescr {`: ignored up to the closing `}`. Holds what follows the `{`.
    Block,
}

/// Whether `text` (trimmed at its start) is a `click`, `link`, `callback`,
/// `accTitle`, `accDescr` or `title` line.
pub(crate) fn ignored(text: &str) -> Ignored {
    for word in ["accTitle", "accDescr"] {
        if let Some(rest) = text.strip_prefix(word) {
            let rest = rest.trim_start();
            if rest.starts_with(':') {
                return Ignored::Line;
            }
            if word == "accDescr" && rest.starts_with('{') {
                return Ignored::Block;
            }
        }
    }
    for word in ["click", "link", "callback", "title"] {
        if keyword(text, word).is_some() {
            return Ignored::Line;
        }
    }
    Ignored::No
}

/// `name:value` pieces separated by commas, as `classDef` and `style` give them.
pub(crate) fn style_pieces(text: &str, line: usize) -> Result<Vec<String>, Error> {
    let text = text.trim().trim_end_matches(';').trim();
    let mut out = Vec::new();
    for piece in text.split(',') {
        let piece = piece.trim();
        if piece.is_empty() {
            return Err(Error::parse(
                line,
                "expected a style such as `fill:#f9f`".to_owned(),
            ));
        }
        out.push(piece.to_owned());
    }
    Ok(out)
}

fn apply(into: &mut Styles, pieces: &[String]) {
    for piece in pieces {
        for part in piece.split(';') {
            if let Some((name, value)) = part.split_once(':') {
                let name = name.trim();
                if !name.is_empty() {
                    into.insert(name.to_owned(), value.trim().to_owned());
                }
            }
        }
    }
}

/// The `classDef`s of a source.
#[derive(Default)]
pub(crate) struct ClassDefs {
    defs: Vec<Vec<String>>,
    at: HashMap<String, usize>,
}

impl ClassDefs {
    /// `classDef a,b pieces`.
    pub(crate) fn define(&mut self, names: &str, pieces: &[String]) {
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let at = match self.at.get(name) {
                Some(&at) => at,
                None => {
                    self.at.insert(name.to_owned(), self.defs.len());
                    self.defs.push(Vec::new());
                    self.defs.len() - 1
                }
            };
            self.defs[at].extend(pieces.iter().cloned());
        }
    }

    /// `classDef default`, then `classes` in order, then `own`.
    pub(crate) fn resolve(&self, classes: &[String], own: &[String]) -> Styles {
        let mut style = Styles::new();
        if let Some(&at) = self.at.get("default") {
            apply(&mut style, &self.defs[at]);
        }
        for class in classes {
            if let Some(&at) = self.at.get(class.as_str()) {
                apply(&mut style, &self.defs[at]);
            }
        }
        apply(&mut style, own);
        style
    }
}

/// `classDef names pieces` after the keyword.
pub(crate) fn class_def(defs: &mut ClassDefs, rest: &str, line: usize) -> Result<(), Error> {
    let rest = rest.trim();
    let Some((names, pieces)) = rest.split_once(char::is_whitespace) else {
        return Err(Error::parse(
            line,
            "expected a class name and its styles after `classDef`",
        ));
    };
    let pieces = style_pieces(pieces, line)?;
    defs.define(names, &pieces);
    Ok(())
}

/// A page with its root and its layer.
pub(crate) fn new_page() -> Page {
    let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
    page.root = Some(ROOT.to_owned());
    page.push(Element {
        parent: None,
        metadata: Vec::new(),
        ..element(ROOT.to_owned(), "", ElementKind::Structural, String::new())
    });
    page.push(Element {
        metadata: Vec::new(),
        ..element(
            LAYER.to_owned(),
            ROOT,
            ElementKind::Structural,
            String::new(),
        )
    });
    page
}

/// A placed box on the page.
pub(crate) fn on_page(r: Rect) -> Rect {
    Rect::new(
        (r.x + MARGIN).round(),
        (r.y + MARGIN).round(),
        r.width.round(),
        r.height.round(),
    )
}

/// The geometry of a box at `r` (on the page) inside a parent at `origin`.
pub(crate) fn inside(r: Rect, origin: Option<Rect>) -> Geometry {
    let (ox, oy) = origin.map_or((0.0, 0.0), |o| (o.x, o.y));
    Geometry {
        x: r.x - ox,
        y: r.y - oy,
        width: r.width,
        height: r.height,
        ..Geometry::default()
    }
}

/// The line an edge draws along `route` between the boxes `a` and `b` (on the page):
/// where it leaves `a`, the points it passes, where it reaches `b`.
pub(crate) fn edge_line(route: &Route, a: Rect, b: Rect) -> Vec<Point> {
    let points: Vec<Point> = route
        .points
        .iter()
        .map(|p| Point {
            x: (p.x + MARGIN).round(),
            y: (p.y + MARGIN).round(),
        })
        .collect();
    let centre = |r: Rect| Point {
        x: r.x + r.width / 2.0,
        y: r.y + r.height / 2.0,
    };
    let mut line = Vec::with_capacity(points.len() + 2);
    line.push(leave(a, points.first().copied().unwrap_or(centre(b))));
    line.extend(points.iter().copied());
    line.push(leave(b, points.last().copied().unwrap_or(centre(a))));
    line
}

/// The geometry of an edge along `route` between the boxes `a` and `b` (on the page),
/// with the offset that takes its label to the room the layout kept for it.
pub(crate) fn edge_geometry(route: &Route, a: Rect, b: Rect, labelled: bool) -> Geometry {
    let line = edge_line(route, a, b);
    let mut geometry = Geometry {
        relative: true,
        ..Geometry::default()
    };
    if let (true, Some(at)) = (labelled, route.label) {
        let mid = middle(&line);
        geometry.offset = Some(Point {
            x: (at.x + MARGIN - mid.x).round(),
            y: (at.y + MARGIN - mid.y).round(),
        });
    }
    geometry.points = line[1..line.len() - 1].to_vec();
    geometry
}

/// The box of a text of `width` by `height` beside the first end of `line`: a little
/// along the line, on its right-hand side.
pub(crate) fn beside_end(line: &[Point], width: f64, height: f64) -> Rect {
    let p0 = line.first().copied().unwrap_or(Point { x: 0.0, y: 0.0 });
    let p1 = line
        .iter()
        .copied()
        .find(|p| (p.x - p0.x).abs() + (p.y - p0.y).abs() > 1.0)
        .unwrap_or(Point {
            x: p0.x,
            y: p0.y + 1.0,
        });
    let length = ((p1.x - p0.x).powi(2) + (p1.y - p0.y).powi(2)).sqrt();
    let (dx, dy) = ((p1.x - p0.x) / length, (p1.y - p0.y) / length);
    let (nx, ny) = (-dy, dx);
    let away = 6.0 + (width / 2.0) * nx.abs() + (height / 2.0) * ny.abs();
    let along = 14.0 + (width / 2.0) * dx.abs() + (height / 2.0) * dy.abs();
    let (cx, cy) = (p0.x + dx * along + nx * away, p0.y + dy * along + ny * away);
    Rect::new(
        (cx - width / 2.0).round(),
        (cy - height / 2.0).round(),
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_quotes_and_keywords() {
        assert_eq!(strip_comment("A --> B %% why"), "A --> B ");
        assert_eq!(strip_comment("note \"50%% off\""), "note \"50%% off\"");
        assert_eq!(strip_comment("a%%b"), "a%%b");
        assert_eq!(quoted("\"a b\" c"), Some(("a b", " c")));
        assert_eq!(quoted("\"open"), None);
        assert_eq!(keyword("class A", "class"), Some(" A"));
        assert_eq!(keyword("classes", "class"), None);
        assert_eq!(find_outside_quotes("\"@{\" x@{", "@{"), Some(6));
    }

    #[test]
    fn styles_resolve_in_order() {
        let mut defs = ClassDefs::default();
        defs.define("default", &style_pieces("fill:#fff", 1).unwrap());
        defs.define("a,b", &style_pieces("fill:#f00, stroke:#000;", 1).unwrap());
        let s = defs.resolve(&["a".to_owned()], &["stroke:#111".to_owned()]);
        assert_eq!(s["fill"], "#f00");
        assert_eq!(s["stroke"], "#111");
        assert!(style_pieces("fill:#f00,,", 3).is_err());
    }
}
