//! A written `.drawio` file as the judge reads it: through `diagrove-compat-drawio`
//! into the model, with each element's role (06, "Roles") and its `bounds` as in 09
//! (a shape's rectangle on the page, the box of an edge's drawn route).

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use std::collections::BTreeMap;

/// The property that carries the role.
pub const ROLE: &str = "mermaid";

pub struct Drawn {
    pub page: Page,
    pub pages: usize,
    /// The one layer, when there is exactly one.
    pub layer: Option<String>,
    pub layers: usize,
    /// Element ids by role.
    pub roles: BTreeMap<String, Vec<String>>,
    /// Shapes and edges without a role.
    pub unmarked: Vec<String>,
}

pub fn role_of(e: &Element) -> Option<&str> {
    e.metadata
        .iter()
        .find(|(k, _)| k == ROLE)
        .map(|(_, v)| v.as_str())
}

impl Drawn {
    pub fn read(bytes: &[u8]) -> Result<Drawn, String> {
        let import = diagrove_compat_drawio::import(bytes)
            .map_err(|e| format!("the file does not read as a .drawio file: {e:?}"))?;
        let pages = import.document.pages.len();
        let page = import
            .document
            .pages
            .into_iter()
            .next()
            .ok_or("the file has no page")?;
        let root = page.root.clone();
        let layers: Vec<String> = page
            .elements()
            .iter()
            .filter(|e| e.kind == ElementKind::Structural && e.parent.is_some() && e.parent == root)
            .map(|e| e.id.clone())
            .collect();
        let mut roles: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut unmarked = Vec::new();
        for e in page.elements() {
            if e.kind == ElementKind::Structural {
                continue;
            }
            match role_of(e) {
                Some(r) => roles.entry(r.to_owned()).or_default().push(e.id.clone()),
                None => unmarked.push(e.id.clone()),
            }
        }
        Ok(Drawn {
            pages,
            layer: (layers.len() == 1).then(|| layers[0].clone()),
            layers: layers.len(),
            page,
            roles,
            unmarked,
        })
    }

    /// The one element with a role.
    pub fn one(&self, role: &str) -> Result<&Element, String> {
        match self.roles.get(role).map(Vec::as_slice) {
            Some([id]) => self
                .page
                .get(id)
                .ok_or_else(|| format!("{role}: no such element")),
            Some(ids) => Err(format!("{} elements have the role {role}", ids.len())),
            None => Err(format!("no element has the role {role}")),
        }
    }

    pub fn has(&self, role: &str) -> bool {
        self.roles.contains_key(role)
    }

    /// `bounds` as in 09: a shape's rectangle on the page, the box of an edge's
    /// drawn route, of its own points when it is not drawn.
    pub fn bounds(&self, e: &Element) -> Option<Rect> {
        match e.kind {
            ElementKind::Structural => None,
            ElementKind::Shape => diagrove_scene::shape_rect(&self.page, &e.id),
            ElementKind::Edge => {
                if let Some(route) = diagrove_scene::edge_route(&self.page, &e.id) {
                    return union(route.into_iter());
                }
                let g = e.geometry.as_ref()?;
                let o = diagrove_scene::edge_origin(&self.page, &e.id);
                union(
                    g.source_point
                        .iter()
                        .chain(g.points.iter())
                        .chain(g.target_point.iter())
                        .map(|p| Point::new(p.x + o.x, p.y + o.y)),
                )
            }
        }
    }

    /// The bounds of the one element with a role.
    pub fn rect(&self, role: &str) -> Result<Rect, String> {
        let e = self.one(role)?;
        self.bounds(e)
            .ok_or_else(|| format!("{role} has no bounds"))
    }

    /// The route of an edge, for the picture.
    pub fn route(&self, e: &Element) -> Option<Vec<Point>> {
        diagrove_scene::edge_route(&self.page, &e.id)
    }
}

fn union(points: impl Iterator<Item = Point>) -> Option<Rect> {
    let mut b: Option<(f64, f64, f64, f64)> = None;
    for p in points {
        b = Some(match b {
            None => (p.x, p.y, p.x, p.y),
            Some((x0, y0, x1, y1)) => (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        });
    }
    b.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// A label as plain text when the style has `html=1`: `<br>` and block ends as line
/// feeds, other tags removed, entities decoded.
pub fn from_html(label: &str) -> String {
    let mut out = String::new();
    let mut rest = label;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(end) = rest.find('>') {
                let tag = rest[1..end].trim().to_ascii_lowercase();
                let name: String = tag
                    .trim_start_matches('/')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                let closes = tag.starts_with('/');
                if name == "br" || (closes && matches!(name.as_str(), "div" | "p")) {
                    out.push('\n');
                }
                rest = &rest[end + 1..];
                continue;
            }
        }
        if c == '&' {
            if let Some(end) = rest.find(';').filter(|&e| e <= 10) {
                let name = &rest[1..end];
                let decoded = match name {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    n if n.starts_with("#x") => u32::from_str_radix(&n[2..], 16)
                        .ok()
                        .and_then(char::from_u32),
                    n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(d) = decoded {
                    out.push(d);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn tidy(s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\u{a0}', " ");
    let lines: Vec<&str> = s.split('\n').map(str::trim).collect();
    lines.join("\n").trim().to_owned()
}

fn without_tags(s: &str) -> String {
    let mut out = String::new();
    let mut depth = false;
    for c in s.chars() {
        match c {
            '<' => depth = true,
            '>' if depth => depth = false,
            c if !depth => out.push(c),
            _ => {}
        }
    }
    out
}

/// The readings of an element's label the judge accepts as its text: the label as
/// stored (with `<br>` as a line feed), and with `html=1` the label as plain text.
pub fn texts(e: &Element) -> Vec<String> {
    let stored = e
        .label
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");
    let mut out = vec![tidy(&stored)];
    if e.style.flag("html", false) {
        out.push(tidy(&from_html(&e.label)));
    }
    out
}

/// Whether an element shows `expected`. Markup in a text "stays as written", so a
/// label that keeps it and an HTML label that renders it both count.
pub fn shows(e: &Element, expected: &str) -> bool {
    let wanted = [tidy(expected), tidy(&without_tags(expected))];
    texts(e).iter().any(|t| wanted.contains(t))
}

/// Whether an element's label ends with `expected` (a numbered message).
pub fn shows_at_end(e: &Element, expected: &str) -> bool {
    let wanted = [tidy(expected), tidy(&without_tags(expected))];
    texts(e)
        .iter()
        .any(|t| wanted.iter().any(|w| t.ends_with(w.as_str())))
}
