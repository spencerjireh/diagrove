//! How a document is laid out in the CRDT, and the conversion between an element
//! record there and the plain [`Element`] (docs/specs/03-document-model.md, "CRDT
//! mapping").
//!
//! ```text
//! root map  "meta":        schema (int), pt (passthrough)
//! root map  "pages":       page key -> true (exists) or false (removed)
//! root map  "page:<key>":  id, name, ord, root, pw, ph, bg, grid, shadow, math, pt
//! root tree "tree:<key>":  one node per element; a node's parent is the element's
//!                          parent; its metadata map is the element record (below)
//! ```
//!
//! Pages live in root containers, addressed by name, rather than in containers
//! nested under `pages`: a nested container that is deleted and created again (undo
//! then redo of adding a page) comes back with a new identity, and later undo steps
//! that refer to the old one would be lost.
//!
//! Each value is a last-writer-wins register unless noted. Absent keys mean the
//! default, so a record costs only what it uses.

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, PageSettings, Passthrough};
use diagrove_style::Style;
use loro::{LoroMap, LoroResult, LoroText, LoroValue};

/// Version of the layout above. Stored in `meta.schema`.
pub const SCHEMA_VERSION: i64 = 1;

pub(crate) const META: &str = "meta";
pub(crate) const PAGES: &str = "pages";

pub(crate) const PAGE_PREFIX: &str = "page:";
pub(crate) const TREE_PREFIX: &str = "tree:";

/// A page key as it appears in the `pages` map (and, when short, in the names of
/// the page's two root containers, see `container_id`). Page keys come from files and from callers and can
/// be any string; storage names cannot (no empty name, no `/`, no NUL), so the
/// key is written as the hexadecimal of its bytes, which is one to one.
pub(crate) fn stored_key(key: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(key.len() * 2);
    for b in key.bytes() {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// The page key a stored name stands for; `None` for a name this version did not
/// write.
pub(crate) fn key_from_stored(stored: &str) -> Option<String> {
    if stored.len() % 2 != 0 || !stored.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..stored.len() / 2)
        .map(|i| u8::from_str_radix(&stored[2 * i..2 * i + 2], 16).ok())
        .collect();
    String::from_utf8(bytes?).ok()
}

/// Keys up to this many bytes are spelled out in container names.
const SPELLED_KEY_LIMIT: usize = 512;

/// The part of a page's container names that stands for its key. Storage cannot
/// load a snapshot whose root container name is 64 KiB or longer, so a long key is
/// named by its SHA-256 instead of being spelled out; the `pages` map always has
/// the whole key.
pub(crate) fn container_id(key: &str) -> String {
    if key.len() <= SPELLED_KEY_LIMIT {
        return format!("k{}", stored_key(key));
    }
    use sha2::Digest as _;
    use std::fmt::Write as _;
    let mut out = String::from("h");
    for b in sha2::Sha256::digest(key.as_bytes()) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// The key a container ID spells out, if it does.
pub(crate) fn key_from_container_id(id: &str) -> Option<String> {
    key_from_stored(id.strip_prefix('k')?)
}

pub(crate) fn page_name(key: &str) -> String {
    format!("{PAGE_PREFIX}{}", container_id(key))
}

pub(crate) fn tree_name(key: &str) -> String {
    format!("{TREE_PREFIX}{}", container_id(key))
}

pub(crate) mod key {
    /// Element ID. Written once.
    pub const ID: &str = "id";
    /// Kind: 0 structural, 1 shape, 2 edge. Written once.
    pub const KIND: &str = "k";
    /// Order key within the page (`diagrove_model::order`).
    pub const ORD: &str = "ord";
    /// The parent ID as written in the source, kept only when it names no element
    /// (such an element hangs off the tree root).
    pub const PARENT_RAW: &str = "praw";
    /// Label source: a text CRDT.
    pub const LABEL: &str = "label";
    /// The style string as created or imported.
    pub const STYLE_BASE: &str = "style0";
    /// Map of style key -> string (value), `true` (bare token) or null (removed),
    /// applied over the base string.
    pub const STYLE: &str = "style";
    /// `true` when the element has a geometry.
    pub const GEO: &str = "geo";
    /// `[x, y]`.
    pub const POS: &str = "pos";
    /// `[width, height]`.
    pub const SIZE: &str = "size";
    pub const RELATIVE: &str = "rel";
    /// `[x, y]`.
    pub const OFFSET: &str = "off";
    pub const SOURCE_POINT: &str = "sp";
    pub const TARGET_POINT: &str = "tp";
    /// Waypoints, flattened `[x0, y0, x1, y1, ...]`.
    pub const POINTS: &str = "pts";
    /// On the document: the file's `pages` attribute follows the number of pages.
    pub const COUNT_PAGES: &str = "countPages";
    /// Alternate bounds, `[x, y, width, height]`.
    pub const ALTERNATE: &str = "alt";
    pub const SOURCE: &str = "src";
    pub const TARGET: &str = "tgt";
    /// Present only when false.
    pub const VISIBLE: &str = "vis";
    /// Present only when false.
    pub const CONNECTABLE: &str = "conn";
    /// Present only when true.
    pub const COLLAPSED: &str = "coll";
    /// Map of custom property -> string.
    pub const PROPS: &str = "props";
    /// Order of the custom properties at creation: a list of keys.
    pub const PROPS_ORDER: &str = "props0";
    /// Passthrough: `[k0, v0, k1, v1, ...]`.
    pub const PASSTHROUGH: &str = "pt";

    pub const SCHEMA: &str = "schema";
    pub const NAME: &str = "name";
    pub const ROOT: &str = "root";
    pub const PAGE_WIDTH: &str = "pw";
    pub const PAGE_HEIGHT: &str = "ph";
    pub const BACKGROUND: &str = "bg";
    pub const GRID: &str = "grid";
    pub const SHADOW: &str = "shadow";
    pub const MATH: &str = "math";
}

pub(crate) fn kind_code(kind: ElementKind) -> i64 {
    match kind {
        ElementKind::Structural => 0,
        ElementKind::Shape => 1,
        ElementKind::Edge => 2,
    }
}

pub(crate) fn pair(p: Point) -> LoroValue {
    LoroValue::from(vec![LoroValue::from(p.x), LoroValue::from(p.y)])
}

pub(crate) fn rect_value(r: Rect) -> LoroValue {
    LoroValue::from(vec![
        LoroValue::from(r.x),
        LoroValue::from(r.y),
        LoroValue::from(r.width),
        LoroValue::from(r.height),
    ])
}

fn rect(v: Option<&LoroValue>) -> Option<Rect> {
    match v {
        Some(LoroValue::List(l)) if l.len() >= 4 => {
            Some(Rect::new(num(&l[0]), num(&l[1]), num(&l[2]), num(&l[3])))
        }
        _ => None,
    }
}

pub(crate) fn points_value(points: &[Point]) -> LoroValue {
    LoroValue::from(
        points
            .iter()
            .flat_map(|p| [LoroValue::from(p.x), LoroValue::from(p.y)])
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn passthrough_value(pt: &Passthrough) -> LoroValue {
    LoroValue::from(
        pt.iter()
            .flat_map(|(k, v)| [LoroValue::from(k.as_str()), LoroValue::from(v.as_str())])
            .collect::<Vec<_>>(),
    )
}

fn num(v: &LoroValue) -> f64 {
    match v {
        LoroValue::Double(d) => *d,
        LoroValue::I64(i) => *i as f64,
        _ => 0.0,
    }
}

pub(crate) fn text(v: Option<&LoroValue>) -> Option<String> {
    match v {
        Some(LoroValue::String(s)) => Some(s.to_string()),
        _ => None,
    }
}

fn flag(v: Option<&LoroValue>, default: bool) -> bool {
    match v {
        Some(LoroValue::Bool(b)) => *b,
        _ => default,
    }
}

fn point(v: Option<&LoroValue>) -> Option<Point> {
    match v {
        Some(LoroValue::List(l)) if l.len() >= 2 => Some(Point::new(num(&l[0]), num(&l[1]))),
        _ => None,
    }
}

pub(crate) fn passthrough(v: Option<&LoroValue>) -> Passthrough {
    match v {
        Some(LoroValue::List(l)) => l
            .chunks(2)
            .filter_map(|c| Some((text(c.first())?, text(c.get(1))?)))
            .collect(),
        _ => Vec::new(),
    }
}

/// One entry of the style override map: the value (a string, `true` for a bare
/// token, null for removed), its order key, and whether it was appended (the key
/// was not in the style when it was set, so it goes to the end, as draw.io's
/// `mxUtils.setStyle` puts it).
pub(crate) fn style_entry(v: &LoroValue) -> (&LoroValue, String, bool) {
    match v {
        LoroValue::List(l) if l.len() >= 2 => (
            &l[0],
            text(l.get(1)).unwrap_or_default(),
            matches!(l.get(2), Some(LoroValue::Bool(true))),
        ),
        other => (other, String::new(), false),
    }
}

pub(crate) fn style_entry_value(value: LoroValue, ord: &str, append: bool) -> LoroValue {
    LoroValue::from(vec![value, LoroValue::from(ord), LoroValue::from(append)])
}

/// Applies the override map over the base style string, in the order the keys were
/// set (their order keys; ties and entries written before order keys existed go by
/// key), so the result depends only on the state and puts keys where draw.io would.
pub(crate) fn style(base: Option<&LoroValue>, overrides: Option<&LoroValue>) -> Style {
    let mut style = Style::parse(&text(base).unwrap_or_default());
    if let Some(LoroValue::Map(m)) = overrides {
        let mut entries: Vec<(String, &String, &LoroValue, bool)> = m
            .iter()
            .map(|(k, v)| {
                let (value, ord, append) = style_entry(v);
                (ord, k, value, append)
            })
            .collect();
        entries.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        for (_, k, value, append) in entries {
            match value {
                LoroValue::String(v) => {
                    if append {
                        style.remove(k);
                    }
                    style.set(k, v);
                }
                LoroValue::Bool(true) => {
                    if append {
                        style.remove(k);
                    }
                    style.set_token(k);
                }
                _ => style.remove(k),
            }
        }
    }
    style
}

/// A record read back from the CRDT.
pub(crate) struct Record {
    pub element: Element,
    pub ord: String,
    /// The `id` stored in the record; `None` if a peer wrote a record without one.
    pub raw_id: Option<String>,
}

/// Decodes one element record (the deep value of a node's metadata map). `id` and
/// `parent` come from the tree and are filled in by the caller afterwards.
pub(crate) fn decode(meta: &LoroValue) -> Record {
    let empty = Default::default();
    let m = match meta {
        LoroValue::Map(m) => &**m,
        _ => &empty,
    };
    let get = |k: &str| m.get(k);
    let kind = match get(key::KIND) {
        Some(LoroValue::I64(1)) => ElementKind::Shape,
        Some(LoroValue::I64(2)) => ElementKind::Edge,
        _ => ElementKind::Structural,
    };
    let geometry = flag(get(key::GEO), false).then(|| {
        let pos = point(get(key::POS)).unwrap_or_default();
        let size = point(get(key::SIZE)).unwrap_or_default();
        Geometry {
            x: pos.x,
            y: pos.y,
            width: size.x,
            height: size.y,
            relative: flag(get(key::RELATIVE), false),
            offset: point(get(key::OFFSET)),
            source_point: point(get(key::SOURCE_POINT)),
            target_point: point(get(key::TARGET_POINT)),
            points: match get(key::POINTS) {
                Some(LoroValue::List(l)) => l
                    .chunks_exact(2)
                    .map(|c| Point::new(num(&c[0]), num(&c[1])))
                    .collect(),
                _ => Vec::new(),
            },
            alternate_bounds: rect(get(key::ALTERNATE)),
        }
    });
    let mut metadata = Vec::new();
    if let Some(LoroValue::Map(props)) = get(key::PROPS) {
        let mut seen = std::collections::HashSet::new();
        if let Some(LoroValue::List(order)) = get(key::PROPS_ORDER) {
            for k in order.iter().filter_map(|k| text(Some(k))) {
                if let Some(v) = text(props.get(&k)) {
                    if seen.insert(k.clone()) {
                        metadata.push((k, v));
                    }
                }
            }
        }
        let mut rest: Vec<&String> = props.keys().filter(|k| !seen.contains(*k)).collect();
        rest.sort_unstable();
        for k in rest {
            if let Some(v) = text(props.get(k)) {
                metadata.push((k.clone(), v));
            }
        }
    }
    let raw_id = text(get(key::ID));
    Record {
        element: Element {
            id: raw_id.clone().unwrap_or_default(),
            parent: text(get(key::PARENT_RAW)),
            kind,
            label: text(get(key::LABEL)).unwrap_or_default(),
            style: style(get(key::STYLE_BASE), get(key::STYLE)),
            geometry,
            source: text(get(key::SOURCE)),
            target: text(get(key::TARGET)),
            visible: flag(get(key::VISIBLE), true),
            connectable: flag(get(key::CONNECTABLE), true),
            collapsed: flag(get(key::COLLAPSED), false),
            metadata,
            passthrough: passthrough(get(key::PASSTHROUGH)),
        },
        ord: text(get(key::ORD)).unwrap_or_default(),
        raw_id,
    }
}

/// Writes a complete element record into an empty metadata map. `parent_raw` is set
/// when the element's parent names no element.
pub(crate) fn encode(
    m: &LoroMap,
    e: &Element,
    ord: &str,
    parent_raw: Option<&str>,
) -> LoroResult<()> {
    m.insert(key::ID, e.id.as_str())?;
    m.insert(key::KIND, kind_code(e.kind))?;
    m.insert(key::ORD, ord)?;
    if let Some(p) = parent_raw {
        m.insert(key::PARENT_RAW, p)?;
    }
    // The three containers are created with the record, never later: two replicas
    // creating a container under the same key concurrently would each get their
    // own, and one would be lost.
    let label = m.insert_container(key::LABEL, LoroText::new())?;
    if !e.label.is_empty() {
        label.insert(0, &e.label)?;
    }
    let style = e.style.to_string();
    if !style.is_empty() {
        m.insert(key::STYLE_BASE, style)?;
    }
    m.insert_container(key::STYLE, LoroMap::new())?;
    let props = m.insert_container(key::PROPS, LoroMap::new())?;
    if !e.metadata.is_empty() {
        for (k, v) in &e.metadata {
            props.insert(k, v.as_str())?;
        }
        let order: Vec<LoroValue> = e
            .metadata
            .iter()
            .map(|(k, _)| LoroValue::from(k.as_str()))
            .collect();
        m.insert(key::PROPS_ORDER, LoroValue::from(order))?;
    }
    if let Some(g) = &e.geometry {
        m.insert(key::GEO, true)?;
        if g.x != 0.0 || g.y != 0.0 {
            m.insert(key::POS, pair(Point::new(g.x, g.y)))?;
        }
        if g.width != 0.0 || g.height != 0.0 {
            m.insert(key::SIZE, pair(Point::new(g.width, g.height)))?;
        }
        if g.relative {
            m.insert(key::RELATIVE, true)?;
        }
        if let Some(p) = g.offset {
            m.insert(key::OFFSET, pair(p))?;
        }
        if let Some(p) = g.source_point {
            m.insert(key::SOURCE_POINT, pair(p))?;
        }
        if let Some(p) = g.target_point {
            m.insert(key::TARGET_POINT, pair(p))?;
        }
        if !g.points.is_empty() {
            m.insert(key::POINTS, points_value(&g.points))?;
        }
        if let Some(r) = g.alternate_bounds {
            m.insert(key::ALTERNATE, rect_value(r))?;
        }
    }
    if let Some(s) = &e.source {
        m.insert(key::SOURCE, s.as_str())?;
    }
    if let Some(t) = &e.target {
        m.insert(key::TARGET, t.as_str())?;
    }
    if !e.visible {
        m.insert(key::VISIBLE, false)?;
    }
    if !e.connectable {
        m.insert(key::CONNECTABLE, false)?;
    }
    if e.collapsed {
        m.insert(key::COLLAPSED, true)?;
    }
    if !e.passthrough.is_empty() {
        m.insert(key::PASSTHROUGH, passthrough_value(&e.passthrough))?;
    }
    Ok(())
}

pub(crate) fn decode_settings(page: &LoroValue) -> PageSettings {
    let empty = Default::default();
    let page = match page {
        LoroValue::Map(m) => &**m,
        _ => &empty,
    };
    let f = |k: &str| match page.get(k) {
        Some(v @ (LoroValue::Double(_) | LoroValue::I64(_))) => Some(num(v)),
        _ => None,
    };
    PageSettings {
        page_width: f(key::PAGE_WIDTH),
        page_height: f(key::PAGE_HEIGHT),
        background: text(page.get(key::BACKGROUND)),
        grid: flag(page.get(key::GRID), false),
        shadow: flag(page.get(key::SHADOW), false),
        math: flag(page.get(key::MATH), false),
    }
}

/// Writes the settings that differ from `old` (all of them when `old` is `None`).
pub(crate) fn encode_settings(
    m: &LoroMap,
    old: Option<&PageSettings>,
    new: &PageSettings,
) -> LoroResult<()> {
    let default = PageSettings::default();
    let fresh = old.is_none();
    let old = old.unwrap_or(&default);
    let num = |k: &str, a: Option<f64>, b: Option<f64>| -> LoroResult<()> {
        match b {
            Some(v) if a != b || fresh => m.insert(k, v),
            None if a.is_some() => m.delete(k),
            _ => Ok(()),
        }
    };
    num(key::PAGE_WIDTH, old.page_width, new.page_width)?;
    num(key::PAGE_HEIGHT, old.page_height, new.page_height)?;
    match &new.background {
        Some(v) if old.background != new.background || fresh => {
            m.insert(key::BACKGROUND, v.as_str())?
        }
        None if old.background.is_some() => m.delete(key::BACKGROUND)?,
        _ => {}
    }
    for (k, a, b) in [
        (key::GRID, old.grid, new.grid),
        (key::SHADOW, old.shadow, new.shadow),
        (key::MATH, old.math, new.math),
    ] {
        if a != b {
            m.insert(k, b)?;
        }
    }
    Ok(())
}
