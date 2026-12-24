//! The outline of a page, format `outline 1` (09 "Outline"): one line per element,
//! layers in paint order, each followed by its descendants depth-first.

use super::{elements, text};
use diagrove_geom::Rect;
use diagrove_model::{Element, ElementKind, Page};
use std::collections::HashMap;
use std::fmt::Write;

/// Strings are cut to this many characters, then `…`.
const CUT: usize = 200;

/// A double-quoted string with `\\`, `\"` and `\n` escaped, cut to 200 characters.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut chars = s.chars();
    for c in chars.by_ref().take(CUT) {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    if chars.next().is_some() {
        out.push('…');
    }
    out.push('"');
    out
}

/// An id, bare unless it holds a space, a quote or a parenthesis (or is empty).
fn id(s: &str) -> String {
    if s.is_empty() || s.contains([' ', '"', '(', ')']) {
        quoted(s)
    } else {
        s.to_owned()
    }
}

/// A whole number as written in the outline.
fn whole(v: f64) -> i64 {
    let r = v.round();
    if r.is_finite() {
        r as i64
    } else {
        0
    }
}

/// The style's `shape=` value, else its first bare token, else `rect`.
fn shape_kind(e: &Element) -> String {
    let kind = e
        .style
        .get("shape")
        .filter(|s| !s.is_empty())
        .or_else(|| e.style.tokens().next())
        .unwrap_or("rect");
    // One word on the line, whatever the style holds.
    if kind.contains([' ', '"', '(', ')']) {
        quoted(kind)
    } else {
        kind.to_owned()
    }
}

struct Writer<'a> {
    page: &'a Page,
    children: HashMap<&'a str, Vec<&'a Element>>,
    out: String,
}

impl<'a> Writer<'a> {
    fn end(&self, e: &Element, source: bool) -> String {
        if let Some(t) = self.page.terminal(e, source) {
            return id(&t.id);
        }
        match elements::free_end(self.page, e, source) {
            Some(p) => format!("({},{})", whole(p.x), whole(p.y)),
            None => "(?)".to_owned(),
        }
    }

    fn element(&mut self, e: &'a Element, depth: usize) {
        if depth > 256 {
            return;
        }
        for _ in 0..depth {
            self.out.push_str("  ");
        }
        match e.kind {
            ElementKind::Edge => {
                let _ = write!(
                    self.out,
                    "edge {} {} -> {}",
                    id(&e.id),
                    self.end(e, true),
                    self.end(e, false)
                );
                let label = text::plain(e);
                if !label.is_empty() {
                    let _ = write!(self.out, " {}", quoted(&label));
                }
            }
            // A structural element below a layer cannot be made by an operation; an
            // imported one is written as the shape it would be.
            ElementKind::Shape | ElementKind::Structural => {
                let b = elements::bounds(self.page, e).unwrap_or_default();
                let _ = write!(
                    self.out,
                    "shape {} {} {} @{},{} {}x{}",
                    id(&e.id),
                    quoted(&text::plain(e)),
                    shape_kind(e),
                    whole(b.x),
                    whole(b.y),
                    whole(b.width),
                    whole(b.height)
                );
                if e.collapsed {
                    self.out.push_str(" collapsed");
                }
                if !e.visible {
                    self.out.push_str(" hidden");
                }
            }
        }
        self.out.push('\n');
        let kids = self
            .children
            .get(e.id.as_str())
            .cloned()
            .unwrap_or_default();
        for k in kids {
            self.element(k, depth + 1);
        }
    }
}

/// The outline of `page`, whose drawn box is `bounds`.
pub fn outline(page: &Page, key: &str, bounds: Option<Rect>) -> String {
    let mut w = Writer {
        page,
        children: HashMap::new(),
        out: String::new(),
    };
    for e in page.elements() {
        if let Some(parent) = e.parent.as_deref() {
            w.children.entry(parent).or_default().push(e);
        }
    }
    let (width, height) = bounds.map_or((0, 0), |b| (whole(b.width), whole(b.height)));
    let _ = writeln!(
        w.out,
        "outline 1 page {} {} {width}x{height}",
        id(key),
        quoted(&page.name)
    );
    for layer in page.layers() {
        let _ = write!(w.out, "layer {}", id(&layer.id));
        let name = text::plain(layer);
        if !name.is_empty() {
            let _ = write!(w.out, " {}", quoted(&name));
        }
        if !layer.visible {
            w.out.push_str(" hidden");
        }
        w.out.push('\n');
        let kids = w
            .children
            .get(layer.id.as_str())
            .cloned()
            .unwrap_or_default();
        for k in kids {
            w.element(k, 1);
        }
    }
    w.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_ids() {
        assert_eq!(quoted("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        let long = "x".repeat(201);
        assert_eq!(quoted(&long), format!("\"{}…\"", "x".repeat(200)));
        assert_eq!(quoted(&"x".repeat(200)), format!("\"{}\"", "x".repeat(200)));
        assert_eq!(id("a-1"), "a-1");
        assert_eq!(id("a b"), "\"a b\"");
        assert_eq!(id("a(1)"), "\"a(1)\"");
        assert_eq!(whole(-0.4), 0);
        assert_eq!(whole(2.5), 3);
    }
}
