//! Live Mermaid blocks in the editor (docs/specs/10-ui.md, "Mermaid blocks
//! (M5-5)"; contract in docs/specs/06-mermaid.md, "Editor").
//!
//! A block is one shape of the document whose label is Mermaid source; the shapes
//! it shows are derived when the page is drawn (`diagrove_mermaid::live::expand`).
//! This module holds what the editor adds to that: what it knows of each block's
//! source (whether it is refused, and the last source that was not), the page it
//! draws while a source is refused, and the arithmetic of the size rule and of the
//! caret under a remote change.

use std::borrow::Cow;
use std::collections::HashMap;

use diagrove_geom::Rect;
use diagrove_mermaid::live::{self, Natural};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_replica::{ElementInit, Op, Place};

/// The source of a new block.
pub const DEFAULT_SOURCE: &str = "flowchart TD\n    A[Start] --> B[End]";

/// The style of a new block.
pub const BLOCK_STYLE: &str = "fillColor=none;strokeColor=none;";

/// The size of a new block whose natural size is not known.
const FALLBACK_SIZE: (f64, f64) = (160.0, 120.0);

/// What Tab inserts in the source editor.
pub const TAB: &str = "    ";

pub fn is_block(element: &Element) -> bool {
    live::is_block(element)
}

/// What the editor knows of one block's source.
#[derive(Clone, Debug)]
struct Seen {
    /// The source this was worked out for.
    source: String,
    /// The last source seen that was not refused, with its natural size.
    good: Option<(String, Natural)>,
    /// Why `source` is refused: `line <n>: <message>`.
    error: Option<String>,
}

/// The blocks of every page looked at so far, by page key and element ID.
#[derive(Default)]
pub struct Blocks {
    pages: HashMap<String, HashMap<String, Seen>>,
}

/// The message shown for a refused source.
fn message(error: &diagrove_mermaid::Error) -> String {
    format!("line {}: {}", error.line, error.message)
}

impl Blocks {
    pub fn clear(&mut self) {
        self.pages.clear();
    }

    /// Looks at the blocks of `page` and checks every source that changed since
    /// the last look. A source is checked once, however often the page is drawn.
    pub fn track(&mut self, key: &str, page: &Page) {
        let has_blocks = page.elements().iter().any(is_block);
        if !has_blocks {
            self.pages.remove(key);
            return;
        }
        let seen = self.pages.entry(key.to_owned()).or_default();
        seen.retain(|id, _| page.get(id).is_some_and(is_block));
        for element in page.elements().iter().filter(|e| is_block(e)) {
            let entry = seen.get(&element.id);
            if entry.is_some_and(|s| s.source == element.label) {
                continue;
            }
            let mut good = entry.and_then(|s| s.good.clone());
            let error = match live::check(&element.label) {
                Ok(natural) => {
                    good = Some((element.label.clone(), natural));
                    None
                }
                Err(e) => Some(message(&e)),
            };
            seen.insert(
                element.id.clone(),
                Seen {
                    source: element.label.clone(),
                    good,
                    error,
                },
            );
        }
    }

    fn seen(&self, key: &str, id: &str) -> Option<&Seen> {
        self.pages.get(key)?.get(id)
    }

    /// Why the source of the block is refused, as of the last look.
    pub fn error(&self, key: &str, id: &str) -> Option<&str> {
        self.seen(key, id)?.error.as_deref()
    }

    /// The natural size of the last source of the block that was not refused.
    pub fn natural(&self, key: &str, id: &str) -> Option<Natural> {
        self.seen(key, id)?.good.as_ref().map(|(_, n)| *n)
    }

    /// The sources to draw in place of refused ones: for each block whose source
    /// is refused and that had a good one, its ID and that source.
    pub fn stand_ins(&self, key: &str) -> HashMap<String, String> {
        self.pages
            .get(key)
            .into_iter()
            .flatten()
            .filter(|(_, s)| s.error.is_some())
            .filter_map(|(id, s)| Some((id.clone(), s.good.as_ref()?.0.clone())))
            .collect()
    }
}

/// `page` as it is drawn: the blocks named in `stand_ins` carry that source.
pub fn display_page<'a>(page: &'a Page, stand_ins: &HashMap<String, String>) -> Cow<'a, Page> {
    if stand_ins.is_empty() {
        return Cow::Borrowed(page);
    }
    let mut copy = page.clone();
    for (id, source) in stand_ins {
        if let Some(element) = copy.get_mut(id).filter(|e| is_block(e)) {
            element.label.clone_from(source);
        }
    }
    Cow::Owned(copy)
}

/// For every element the picture of `page` adds, the block it belongs to.
pub fn owners(page: &Page) -> HashMap<String, String> {
    if !page.elements().iter().any(is_block) {
        return HashMap::new();
    }
    live::expand(page).owner.into_iter().collect()
}

/// The scale a block of size `w` by `h` shows a diagram of natural size `natural`
/// at (the contract's "Fit").
pub fn scale(w: f64, h: f64, natural: Natural) -> f64 {
    let all_positive = w > 0.0 && h > 0.0 && natural.width > 0.0 && natural.height > 0.0;
    if all_positive {
        (w / natural.width).min(h / natural.height)
    } else {
        1.0
    }
}

/// The size rule: the box of a block at `rect` whose natural size went from `old`
/// to `new` by the person's own edit. `None` when nothing changes.
pub fn resized(rect: Rect, old: Option<Natural>, new: Natural) -> Option<Rect> {
    if old == Some(new) || new.width <= 0.0 || new.height <= 0.0 {
        return None;
    }
    let s = old.map_or(1.0, |old| scale(rect.width, rect.height, old));
    let to = Rect::new(rect.x, rect.y, new.width * s, new.height * s);
    (to != rect).then_some(to)
}

/// The operation that adds a block with the default source, centred on `centre`.
pub fn insert_op(page: &Page, key: &str, id: &str, centre: diagrove_geom::Point) -> Option<Op> {
    let layers = page.layers();
    let layer = layers
        .iter()
        .find(|l| l.visible && !crate::hit::is_locked(l))
        .or(layers.first())?;
    let (w, h) = match live::check(DEFAULT_SOURCE) {
        Ok(n) if n.width > 0.0 && n.height > 0.0 => (n.width, n.height),
        _ => FALLBACK_SIZE,
    };
    Some(Op::CreateElement {
        page: key.to_owned(),
        id: Some(id.to_owned()),
        parent: layer.id.clone(),
        place: Place::Top,
        init: Box::new(ElementInit {
            kind: ElementKind::Shape,
            label: DEFAULT_SOURCE.to_owned(),
            style: BLOCK_STYLE.to_owned(),
            geometry: Some(Geometry {
                x: (centre.x - w / 2.0).round(),
                y: (centre.y - h / 2.0).round(),
                width: w,
                height: h,
                ..Geometry::default()
            }),
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            properties: vec![(diagrove_mermaid::ROLE.to_owned(), live::BLOCK.to_owned())],
            passthrough: Vec::new(),
        }),
    })
}

/// The name "Export structure as Mermaid" downloads under: the document's name
/// without a trailing `.drawio`, then `.mmd`.
pub fn export_name(document: &str) -> String {
    let stem = document.strip_suffix(".drawio").unwrap_or(document);
    format!("{stem}.mmd")
}

/// `page` as a Mermaid flowchart source (docs/specs/06-mermaid.md, "Contract (M5,
/// fourth round): export of native shapes"): what `diagrove to-mermaid` writes.
pub fn export_source(page: &Page) -> String {
    diagrove_mermaid::export::flowchart(page).source
}

/// The name of the diagram type of `source`, for the source panel.
pub fn kind_name(source: &str) -> &'static str {
    match diagrove_mermaid::Source::read(source).map(|s| s.kind) {
        Ok(diagrove_mermaid::Kind::Flowchart) => crate::text::MERMAID_FLOWCHART,
        Ok(diagrove_mermaid::Kind::Sequence) => crate::text::MERMAID_SEQUENCE,
        Ok(diagrove_mermaid::Kind::Class) => crate::text::MERMAID_CLASS,
        Ok(diagrove_mermaid::Kind::State) => crate::text::MERMAID_STATE,
        Ok(diagrove_mermaid::Kind::Er) => crate::text::MERMAID_ER,
        Err(_) => crate::text::MERMAID_UNKNOWN,
    }
}

/// One replacement in a text: `delete` characters at character `at` become
/// `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub delete: usize,
    pub insert: String,
}

/// The smallest single replacement that turns `old` into `new`, in characters;
/// `None` when they are equal.
pub fn diff(old: &str, new: &str) -> Option<Splice> {
    if old == new {
        return None;
    }
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let rest = (a.len() - prefix).min(b.len() - prefix);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(rest)
        .take_while(|(x, y)| x == y)
        .count();
    Some(Splice {
        at: prefix,
        delete: a.len() - prefix - suffix,
        insert: b[prefix..b.len() - suffix].iter().collect(),
    })
}

/// `text` with `splice` applied; `None` when the range is outside it.
pub fn spliced(text: &str, splice: &Splice) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let end = splice.at.checked_add(splice.delete)?;
    if end > chars.len() {
        return None;
    }
    let mut out: String = chars[..splice.at].iter().collect();
    out.push_str(&splice.insert);
    out.extend(&chars[end..]);
    Some(out)
}

/// Where a caret at character `caret` is after someone else's `splice`: a caret
/// before the change stays, one after it moves with the text, one inside the
/// replaced range goes to the end of what replaced it.
pub fn moved_caret(caret: usize, splice: &Splice) -> usize {
    let inserted = splice.insert.chars().count();
    if caret <= splice.at {
        caret
    } else if caret >= splice.at + splice.delete {
        caret - splice.delete + inserted
    } else {
        splice.at + inserted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_export_is_named_after_the_document() {
        assert_eq!(export_name("plan.drawio"), "plan.mmd");
        assert_eq!(export_name("plan"), "plan.mmd");
        assert_eq!(export_name("plan.drawio.xml"), "plan.drawio.xml.mmd");
        assert_eq!(export_name("a.drawio.drawio"), "a.drawio.mmd");
    }

    #[test]
    fn diff_is_the_smallest_single_replacement() {
        assert_eq!(diff("abc", "abc"), None);
        let s = |at, delete, insert: &str| {
            Some(Splice {
                at,
                delete,
                insert: insert.to_owned(),
            })
        };
        assert_eq!(diff("abc", "abxc"), s(2, 0, "x"));
        assert_eq!(diff("abc", "ac"), s(1, 1, ""));
        assert_eq!(diff("aaa", "aaaa"), s(3, 0, "a"));
        assert_eq!(diff("", "\u{e9}t\u{e9}"), s(0, 0, "\u{e9}t\u{e9}"));
        assert_eq!(diff("a\u{e9}b", "a\u{e8}b"), s(1, 1, "\u{e8}"));
        for (old, new) in [("flowchart TD", "flowchart LR"), ("abab", "ab"), ("x", "")] {
            let d = diff(old, new).unwrap();
            assert_eq!(spliced(old, &d).as_deref(), Some(new));
        }
        let outside = Splice {
            at: 2,
            delete: 5,
            insert: String::new(),
        };
        assert_eq!(spliced("abc", &outside), None);
    }

    #[test]
    fn a_remote_change_moves_the_caret_with_the_text() {
        let s = |at, delete, insert: &str| Splice {
            at,
            delete,
            insert: insert.to_owned(),
        };
        // Before the caret: it moves by the change in length.
        assert_eq!(moved_caret(10, &s(2, 0, "abc")), 13);
        assert_eq!(moved_caret(10, &s(2, 3, "")), 7);
        // After the caret, or at it: it stays.
        assert_eq!(moved_caret(4, &s(4, 0, "abc")), 4);
        assert_eq!(moved_caret(4, &s(6, 2, "x")), 4);
        // Around the caret: to the end of the replacement.
        assert_eq!(moved_caret(5, &s(3, 4, "xy")), 5);
        assert_eq!(moved_caret(5, &s(3, 4, "")), 3);
    }

    #[test]
    fn the_size_rule_keeps_the_scale_and_the_corner() {
        let n = |width, height| Natural { width, height };
        let rect = Rect::new(40.0, 30.0, 200.0, 100.0);
        // Shown at twice its natural size; the new diagram is too.
        assert_eq!(
            resized(rect, Some(n(100.0, 50.0)), n(120.0, 80.0)),
            Some(Rect::new(40.0, 30.0, 240.0, 160.0))
        );
        // The limiting side decides the scale.
        assert_eq!(
            resized(rect, Some(n(100.0, 100.0)), n(50.0, 60.0)),
            Some(Rect::new(40.0, 30.0, 50.0, 60.0))
        );
        assert_eq!(resized(rect, Some(n(100.0, 50.0)), n(100.0, 50.0)), None);
        assert_eq!(scale(0.0, 10.0, n(5.0, 5.0)), 1.0);
        assert_eq!(scale(10.0, 10.0, n(0.0, 5.0)), 1.0);
    }
}
