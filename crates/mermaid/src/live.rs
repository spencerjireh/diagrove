//! Live blocks (docs/specs/06-mermaid.md, "Contract (M5, second round)").
//!
//! A live block is a shape whose property `mermaid` is `block` and whose label is
//! Mermaid source. In a document it has no generated shapes: they are derived here,
//! when a page is drawn (`diagrove_scene::build` expands the page it is given) and
//! when a `.drawio` file is written (`diagrove_compat_drawio` writes the expanded
//! form and collapses it when reading).
//!
//! The result depends only on the page and the bundled fonts.
//!
//! Cost: a page without a block is scanned once and returned as it is. A source is
//! parsed and laid out once and its natural diagram kept (`natural`), so drawing a
//! page again, or writing it again, only scales and copies the diagram.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;

use crate::{Error, ROLE};

/// The value of the `mermaid` property of a live block.
pub const BLOCK: &str = "block";

/// The role of the one generated element of a block whose source is refused.
pub const ERROR: &str = "error";

/// The attribute that holds a block's source in a `.drawio` file.
pub const SOURCE: &str = "mermaid-source";

/// The longest source a live block renders, in bytes; a longer one is refused.
pub const MAX_SOURCE: usize = 100_000;

/// The most generated elements a live block has; a source that asks for more is
/// refused (kind `unsupported`, `diagram too large`). Twice what the longest source
/// can name line by line; it bounds what `a & b --> c & d` can multiply to, so that a
/// page of blocks stays within the time limit and in memory.
pub const MAX_ELEMENTS: usize = 50_000;

/// The passthrough key under which a block that was read from a file keeps the
/// source text of its generated cells (`#lead` and `#raw` of each, by ID), so that a
/// file written with another layout is written back as it was. `to_file` hands the
/// text back to the generated elements; nothing else reads it.
pub const RETAINED: &str = "#generated";

/// How many characters of a refused source its error element shows.
const ERROR_SOURCE_CHARS: usize = 2_000;

const ERROR_STYLE: &str = "rounded=0;html=0;whiteSpace=wrap;overflow=hidden;align=left;\
    verticalAlign=top;spacing=8;fillColor=#fff5f5;strokeColor=#cc0000;fontColor=#990000;\
    fontFamily=Courier New;fontSize=12;";

/// Whether `element` is a live block.
pub fn is_block(element: &Element) -> bool {
    element.kind == ElementKind::Shape && role(element) == Some(BLOCK)
}

/// The value of the element's `mermaid` property.
fn role(element: &Element) -> Option<&str> {
    element
        .metadata
        .iter()
        .find(|(k, _)| k == ROLE)
        .map(|(_, v)| v.as_str())
}

/// A page with its live blocks expanded.
#[derive(Clone, Debug)]
pub struct Expanded<'a> {
    /// The page itself when it has no live block.
    pub page: Cow<'a, Page>,
    /// For every generated element, by ID, the ID of its block.
    pub owner: BTreeMap<String, String>,
}

/// Style lengths that scale with a block besides `fontSize`, when the natural style
/// has them.
const SCALED_LENGTHS: [&str; 6] = [
    "startSize",
    "spacing",
    "spacingTop",
    "spacingBottom",
    "spacingLeft",
    "spacingRight",
];

/// The size of a diagram at scale 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Natural {
    pub width: f64,
    pub height: f64,
}

/// A source laid out at scale 1: the generated elements in the diagram's order, with
/// the IDs the layout gave them. An element at the top of the diagram has no parent.
struct Diagram {
    elements: Vec<Element>,
    /// The union of the elements' boxes, in the diagram's own coordinates.
    bounds: Option<Rect>,
}

type Laid = Result<Diagram, Error>;

struct Memo {
    /// By source: when it was last used, its weight, the diagram.
    entries: HashMap<Arc<str>, (u64, usize, Arc<Laid>)>,
    bytes: usize,
    clock: u64,
}

/// Diagrams kept: at most this many, and at most this much memory by the estimate of
/// `weight`. A page of 100 blocks of the longest source fits (about 250 MB); a
/// browser tab gets less, and lays such a page out again when it draws it.
const MEMO_ENTRIES: usize = 1_024;
#[cfg(not(target_arch = "wasm32"))]
const MEMO_BYTES: usize = 512 << 20;
#[cfg(target_arch = "wasm32")]
const MEMO_BYTES: usize = 128 << 20;

/// About how much memory a kept diagram takes, in bytes.
fn weight(source: &str, laid: &Laid) -> usize {
    let elements = laid.as_ref().map_or(0, |d| {
        d.elements
            .iter()
            .map(|e| 640 + e.label.len() + e.id.len())
            .sum()
    });
    source.len() + elements
}

fn memo() -> &'static Mutex<Memo> {
    static MEMO: OnceLock<Mutex<Memo>> = OnceLock::new();
    MEMO.get_or_init(|| {
        Mutex::new(Memo {
            entries: HashMap::new(),
            bytes: 0,
            clock: 0,
        })
    })
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

/// The natural diagram of `source`, laid out the first time it is asked for.
fn natural(source: &str) -> Arc<Laid> {
    {
        let mut memo = memo().lock().unwrap_or_else(|e| e.into_inner());
        memo.clock += 1;
        let now = memo.clock;
        if let Some((used, _, laid)) = memo.entries.get_mut(source) {
            *used = now;
            return Arc::clone(laid);
        }
    }
    // Laid out without the lock: two callers may do the same work once.
    let laid = Arc::new(lay_out(source));
    let mut memo = memo().lock().unwrap_or_else(|e| e.into_inner());
    memo.clock += 1;
    let now = memo.clock;
    if !memo.entries.contains_key(source) {
        let weight = weight(source, &laid);
        memo.bytes += weight;
        memo.entries
            .insert(Arc::from(source), (now, weight, Arc::clone(&laid)));
        while memo.entries.len() > MEMO_ENTRIES || memo.bytes > MEMO_BYTES {
            // The one used longest ago goes: the newest only when it is alone.
            let Some(oldest) = memo
                .entries
                .iter()
                .min_by_key(|(_, (used, _, _))| *used)
                .map(|(k, _)| Arc::clone(k))
            else {
                break;
            };
            if let Some((_, weight, _)) = memo.entries.remove(&oldest) {
                memo.bytes = memo.bytes.saturating_sub(weight);
            }
        }
    }
    laid
}

fn lay_out(source: &str) -> Laid {
    if source.len() > MAX_SOURCE {
        return Err(Error::unsupported(1, "source too long"));
    }
    let too_large = || Error::unsupported(1, "diagram too large");
    let structure = crate::structure(source)?;
    let page = match &structure {
        crate::Diagram::Flowchart(f) => {
            // `a & b --> c & d` multiplies: a short source can ask for a diagram
            // that no page can hold.
            if f.nodes.len() + f.edges.len() + f.subgraphs.len() > MAX_ELEMENTS {
                return Err(too_large());
            }
            crate::flowchart::layout(f, fonts())?
        }
        crate::Diagram::Sequence(q) => crate::sequence::layout(q, fonts())?,
        crate::Diagram::Class(c) => crate::class::layout(c, fonts())?,
        crate::Diagram::State(t) => crate::state::layout(t, fonts())?,
        crate::Diagram::Er(e) => crate::er::layout(e, fonts())?,
    };
    if page.elements().len() > MAX_ELEMENTS {
        return Err(too_large());
    }
    let mut elements = Vec::new();
    for e in page.elements() {
        if e.kind == ElementKind::Structural {
            continue;
        }
        let mut e = e.clone();
        // What hangs under the root or a layer is at the top.
        let top = e
            .parent
            .as_deref()
            .and_then(|p| page.get(p))
            .is_none_or(|p| p.kind == ElementKind::Structural);
        if top {
            e.parent = None;
        }
        elements.push(e);
    }
    let elements = tree_order(elements);
    let bounds = natural_bounds(&elements);
    Ok(Diagram { elements, bounds })
}

/// `elements` with every element directly followed by what is under it: the order of
/// a document's tree, which is the order a replica keeps, so that a detached block's
/// file has its cells where the block's file form has them. The elements at the top,
/// and the children of each parent, keep the order the layout gave them.
fn tree_order(elements: Vec<Element>) -> Vec<Element> {
    let at: HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); elements.len()];
    let mut tops = Vec::new();
    for (i, e) in elements.iter().enumerate() {
        match e.parent.as_deref().and_then(|p| at.get(p)) {
            Some(&p) if p != i => children[p].push(i),
            _ => tops.push(i),
        }
    }
    let mut order = Vec::with_capacity(elements.len());
    let mut seen = vec![false; elements.len()];
    let mut stack: Vec<usize> = tops.into_iter().rev().collect();
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        order.push(i);
        stack.extend(children[i].iter().rev().copied());
    }
    // What a cycle of parents keeps from the top comes last, as it was.
    order.extend((0..elements.len()).filter(|&i| !seen[i]));
    drop(at);
    let mut slots: Vec<Option<Element>> = elements.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// The union of the boxes of `elements`: a shape's rectangle, an edge's own points.
/// A connected end lies on its shape's outline, inside a box that already counts.
fn natural_bounds(elements: &[Element]) -> Option<Rect> {
    let at: HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    // The page position of each shape's corner, parents first (the layout writes a
    // container before what it holds; anything else is resolved by walking up).
    let origin = |e: &Element| -> Point {
        let (mut x, mut y) = (0.0, 0.0);
        let mut cur = e.parent.as_deref();
        let mut guard = 0;
        while let Some(p) = cur.and_then(|p| at.get(p)).map(|&i| &elements[i]) {
            if p.kind == ElementKind::Shape {
                if let Some(g) = &p.geometry {
                    x += g.x;
                    y += g.y;
                }
            }
            guard += 1;
            if guard > elements.len() {
                break;
            }
            cur = p.parent.as_deref();
        }
        Point { x, y }
    };
    let mut bounds: Option<(f64, f64, f64, f64)> = None;
    let mut add = |x: f64, y: f64| {
        if x.is_finite() && y.is_finite() {
            bounds = Some(match bounds {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    };
    for e in elements {
        let Some(g) = &e.geometry else { continue };
        let o = origin(e);
        match e.kind {
            ElementKind::Shape => {
                add(o.x + g.x, o.y + g.y);
                add(o.x + g.x + g.width, o.y + g.y + g.height);
            }
            ElementKind::Edge => {
                for p in g
                    .source_point
                    .iter()
                    .chain(g.points.iter())
                    .chain(g.target_point.iter())
                {
                    add(o.x + p.x, o.y + p.y);
                }
            }
            ElementKind::Structural => {}
        }
    }
    bounds.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The size of the diagram `source` gives at scale 1, or why a live block refuses it.
pub fn check(source: &str) -> Result<Natural, Error> {
    match &*natural(source) {
        Ok(d) => {
            let b = d.bounds.unwrap_or_default();
            Ok(Natural {
                width: b.width,
                height: b.height,
            })
        }
        Err(e) => Err(e.clone()),
    }
}

/// Natural geometry to the geometry of a generated element: scaled by `s`, and for
/// an element at the top of the diagram moved by `(dx, dy)` after scaling.
struct Fit {
    s: f64,
    dx: f64,
    dy: f64,
}

impl Fit {
    /// The fit of a diagram with the natural box `natural` in a block of `w` by `h`.
    fn new(natural: Option<Rect>, w: f64, h: f64) -> Fit {
        let n = natural.unwrap_or_default();
        let mut s = if w > 0.0 && h > 0.0 && n.width > 0.0 && n.height > 0.0 {
            (w / n.width).min(h / n.height)
        } else {
            1.0
        };
        if !s.is_finite() || s <= 0.0 {
            s = 1.0;
        }
        let (w, h) = (
            if w.is_finite() { w } else { 0.0 },
            if h.is_finite() { h } else { 0.0 },
        );
        Fit {
            s,
            dx: (w - n.width * s) / 2.0 - n.x * s,
            dy: (h - n.height * s) / 2.0 - n.y * s,
        }
    }

    fn point(&self, p: Point, top: bool) -> Point {
        let (dx, dy) = if top { (self.dx, self.dy) } else { (0.0, 0.0) };
        Point {
            x: p.x * self.s + dx,
            y: p.y * self.s + dy,
        }
    }

    fn geometry(&self, g: &Geometry, kind: ElementKind, top: bool) -> Geometry {
        let s = self.s;
        let scaled = |p: Point| Point {
            x: p.x * s,
            y: p.y * s,
        };
        let mut out = g.clone();
        out.width = g.width * s;
        out.height = g.height * s;
        out.offset = g.offset.map(scaled);
        out.alternate_bounds = g.alternate_bounds.map(|r| {
            let p = self.point(Point { x: r.x, y: r.y }, top);
            Rect::new(p.x, p.y, r.width * s, r.height * s)
        });
        match kind {
            ElementKind::Edge => {
                // An edge's `x` is a place along its line, `y` a distance from it.
                if !g.relative {
                    out.x = g.x * s;
                }
                out.y = g.y * s;
                out.source_point = g.source_point.map(|p| self.point(p, top));
                out.target_point = g.target_point.map(|p| self.point(p, top));
                out.points = g.points.iter().map(|&p| self.point(p, top)).collect();
            }
            _ => {
                // A relative shape's `x` and `y` are fractions of its parent.
                if !g.relative {
                    let p = self.point(Point { x: g.x, y: g.y }, top);
                    out.x = p.x;
                    out.y = p.y;
                }
            }
        }
        out
    }
}

fn number(v: f64) -> String {
    format!("{v}")
}

/// IDs for generated elements: `<block>-<natural id>`, with a number after it when
/// the page or an earlier block already has that one.
struct Ids<'a> {
    page: &'a Page,
    taken: HashSet<String>,
}

impl Ids<'_> {
    fn fresh(&mut self, block: &str, natural: &str) -> String {
        let base = format!("{block}-{natural}");
        let mut id = base.clone();
        let mut n = 2usize;
        while self.page.contains(&id) || self.taken.contains(&id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        self.taken.insert(id.clone());
        id
    }
}

fn error_element(id: String, block: &Element, error: &Error) -> Element {
    let (w, h) = block
        .geometry
        .as_ref()
        .map_or((0.0, 0.0), |g| (g.width, g.height));
    let shown: String = block.label.chars().take(ERROR_SOURCE_CHARS).collect();
    Element {
        id,
        parent: Some(block.id.clone()),
        kind: ElementKind::Shape,
        label: format!("{error}\n{shown}"),
        style: Style::parse(ERROR_STYLE),
        geometry: Some(Geometry {
            width: w,
            height: h,
            ..Geometry::default()
        }),
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: vec![(ROLE.to_owned(), ERROR.to_owned())],
        passthrough: Vec::new(),
    }
}

/// The generated elements of `block`, in the diagram's order.
fn generate(block: &Element, ids: &mut Ids<'_>) -> Vec<Element> {
    let laid = natural(&block.label);
    let diagram = match &*laid {
        Ok(d) => d,
        Err(e) => {
            let id = ids.fresh(&block.id, ERROR);
            return vec![error_element(id, block, e)];
        }
    };
    let (w, h) = block
        .geometry
        .as_ref()
        .map_or((0.0, 0.0), |g| (g.width, g.height));
    let fit = Fit::new(diagram.bounds, w, h);
    let renamed: HashMap<&str, String> = diagram
        .elements
        .iter()
        .map(|e| (e.id.as_str(), ids.fresh(&block.id, &e.id)))
        .collect();
    let name = |id: &Option<String>| id.as_deref().and_then(|i| renamed.get(i)).cloned();
    diagram
        .elements
        .iter()
        .map(|e| {
            let top = e.parent.is_none();
            let mut out = e.clone();
            out.id = renamed[e.id.as_str()].clone();
            out.parent = Some(name(&e.parent).unwrap_or_else(|| block.id.clone()));
            out.source = name(&e.source);
            out.target = name(&e.target);
            out.geometry = e.geometry.as_ref().map(|g| fit.geometry(g, e.kind, top));
            if fit.s != 1.0 {
                let default = if e.kind == ElementKind::Edge {
                    11.0
                } else {
                    12.0
                };
                let size = e.style.f64("fontSize").unwrap_or(default);
                out.style.set("fontSize", &number(size * fit.s));
                // Lengths a box lays its label and children out by (06, third round,
                // "Settled before integration").
                for key in SCALED_LENGTHS {
                    if let Some(v) = e.style.f64(key) {
                        out.style.set(key, &number(v * fit.s));
                    }
                }
            }
            out
        })
        .collect()
}

/// The page with `generated` (the elements of each block, by the block's position)
/// put in: directly after their block, or before its first child when a child stands
/// before the block, so that they come before the block's ordinary children.
fn insert(page: &Page, generated: Vec<(usize, Vec<Element>)>) -> Page {
    let elements = page.elements();
    let blocks: HashMap<&str, usize> = generated
        .iter()
        .map(|(at, _)| (elements[*at].id.as_str(), *at))
        .collect();
    // For each block, where its first child stands.
    let mut first_child: HashMap<usize, usize> = HashMap::new();
    for (i, e) in elements.iter().enumerate() {
        if let Some(&b) = e.parent.as_deref().and_then(|p| blocks.get(p)) {
            first_child.entry(b).or_insert(i);
        }
    }
    let mut before: BTreeMap<usize, Vec<Element>> = BTreeMap::new();
    let mut total = elements.len();
    for (at, list) in generated {
        let slot = match first_child.get(&at) {
            Some(&c) if c < at => c,
            _ => at + 1,
        };
        total += list.len();
        before.entry(slot).or_default().extend(list);
    }
    let mut all = Vec::with_capacity(total);
    for (i, e) in elements.iter().enumerate() {
        if let Some(list) = before.remove(&i) {
            all.extend(list);
        }
        all.push(e.clone());
    }
    for (_, list) in before {
        all.extend(list);
    }
    let mut out = Page::new(page.id.clone(), page.name.clone());
    out.settings = page.settings.clone();
    out.root = page.root.clone();
    out.passthrough = page.passthrough.clone();
    out.replace_elements(all);
    out
}

/// The expanded form of `page`: every live block keeps its place and gets its
/// generated elements below it, as the contract's "File form" describes, except that
/// the source stays in the label.
pub fn expand(page: &Page) -> Expanded<'_> {
    let elements = page.elements();
    if !elements.iter().any(is_block) {
        return Expanded {
            page: Cow::Borrowed(page),
            owner: BTreeMap::new(),
        };
    }
    let mut ids = Ids {
        page,
        taken: HashSet::new(),
    };
    let mut owner = BTreeMap::new();
    let mut generated = Vec::new();
    for (at, block) in elements.iter().enumerate() {
        if !is_block(block) {
            continue;
        }
        let list = generate(block, &mut ids);
        for e in &list {
            owner.insert(e.id.clone(), block.id.clone());
        }
        generated.push((at, list));
    }
    Expanded {
        page: Cow::Owned(insert(page, generated)),
        owner,
    }
}

/// One generated cell's source text: its ID, `#lead` and `#raw`.
type Kept = (String, Option<String>, Option<String>);

fn passthrough<'a>(e: &'a Element, key: &str) -> Option<&'a str> {
    e.passthrough
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// `Kept` entries as one string: for each, the three fields, each as its length in
/// bytes, a colon and the text; an absent field is `-`.
fn encode_kept(kept: &[Kept]) -> String {
    let mut out = String::new();
    let mut field = |v: Option<&str>| match v {
        Some(v) => {
            out.push_str(&v.len().to_string());
            out.push(':');
            out.push_str(v);
        }
        None => out.push('-'),
    };
    for (id, lead, raw) in kept {
        field(Some(id));
        field(lead.as_deref());
        field(raw.as_deref());
    }
    out
}

fn decode_kept(text: &str) -> Vec<Kept> {
    fn field(rest: &mut &str) -> Option<Option<String>> {
        if let Some(r) = rest.strip_prefix('-') {
            *rest = r;
            return Some(None);
        }
        let colon = rest.find(':')?;
        let len: usize = rest[..colon].parse().ok()?;
        let body = rest.get(colon + 1..)?;
        let value = body.get(..len)?;
        *rest = &body[len..];
        Some(Some(value.to_owned()))
    }
    let mut rest = text;
    let mut out = Vec::new();
    while !rest.is_empty() {
        let (Some(Some(id)), Some(lead), Some(raw)) =
            (field(&mut rest), field(&mut rest), field(&mut rest))
        else {
            break;
        };
        out.push((id, lead, raw));
    }
    out
}

/// The file form of `page`: `expand`, with every block's source moved from its label
/// to the `mermaid-source` property.
pub fn to_file(page: &Page) -> Cow<'_, Page> {
    let expanded = expand(page);
    let Cow::Owned(mut out) = expanded.page else {
        return Cow::Borrowed(page);
    };
    let blocks: Vec<String> = page
        .elements()
        .iter()
        .filter(|e| is_block(e))
        .map(|e| e.id.clone())
        .collect();
    for id in blocks {
        let Some(block) = out.get_mut(&id) else {
            continue;
        };
        let source = std::mem::take(&mut block.label);
        let at = block
            .metadata
            .iter()
            .position(|(k, _)| k == ROLE)
            .map_or(block.metadata.len(), |i| i + 1);
        // A stray attribute of that name would be written twice.
        block.metadata.retain(|(k, _)| k != SOURCE);
        let at = at.min(block.metadata.len());
        block.metadata.insert(at, (SOURCE.to_owned(), source));
        let kept = passthrough(block, RETAINED).map(decode_kept);
        block.passthrough.retain(|(k, _)| k != RETAINED);
        for (child, lead, raw) in kept.into_iter().flatten() {
            if expanded.owner.get(&child) != Some(&id) {
                continue;
            }
            if let Some(e) = out.get_mut(&child) {
                if let Some(lead) = lead {
                    e.passthrough.push(("#lead".to_owned(), lead));
                }
                if let Some(raw) = raw {
                    e.passthrough.push(("#raw".to_owned(), raw));
                }
            }
        }
    }
    Cow::Owned(out)
}

/// Turns the file form of every live block of `page` back into the block: the
/// inverse of `to_file`.
///
/// A descendant of a block that carries a `mermaid` property is dropped with
/// everything below it, except a live block (its property is `block`, which is no
/// generated element's role), so that a block under a block survives a file.
pub fn from_file(page: &mut Page) {
    let is_file_block = |e: &Element| is_block(e) && e.metadata.iter().any(|(k, _)| k == SOURCE);
    if !page.elements().iter().any(is_file_block) {
        return;
    }
    let elements = page.elements();
    // For each element: the block it is dropped with, and otherwise the nearest
    // file-form block it is or is in.
    type State<'a> = (Option<&'a str>, Option<&'a str>);
    let mut states: HashMap<&str, State<'_>> = HashMap::new();
    for e in elements {
        // Up to an element whose state is known, or the top; then down again.
        let mut path: Vec<&Element> = Vec::new();
        let mut cur = Some(e);
        let mut above: State<'_> = (None, None);
        while let Some(c) = cur {
            if let Some(known) = states.get(c.id.as_str()) {
                above = *known;
                break;
            }
            if path.len() > elements.len() {
                // A cycle of parents: nothing in it is under a block.
                break;
            }
            path.push(c);
            cur = c.parent.as_deref().and_then(|p| page.get(p));
        }
        for c in path.into_iter().rev() {
            let (dropped, inside) = above;
            above = if dropped.is_some() {
                (dropped, None)
            } else if inside.is_some() && role(c).is_some_and(|r| r != BLOCK) {
                (inside, None)
            } else if is_file_block(c) {
                (None, Some(c.id.as_str()))
            } else {
                (None, inside)
            };
            states.insert(c.id.as_str(), above);
        }
    }
    let fate: HashMap<String, String> = states
        .into_iter()
        .filter_map(|(id, (dropped, _))| Some((id.to_owned(), dropped?.to_owned())))
        .collect();

    let mut kept: HashMap<&str, Vec<Kept>> = HashMap::new();
    for e in elements {
        if let Some(block) = fate.get(&e.id) {
            let lead = passthrough(e, "#lead").map(str::to_owned);
            let raw = passthrough(e, "#raw").map(str::to_owned);
            if lead.is_some() || raw.is_some() {
                kept.entry(block.as_str())
                    .or_default()
                    .push((e.id.clone(), lead, raw));
            }
        }
    }
    let mut out = Vec::with_capacity(elements.len());
    for e in elements {
        if fate.contains_key(&e.id) {
            continue;
        }
        let mut e = e.clone();
        // An edge that ended at a generated element ends at its block.
        for end in [&mut e.source, &mut e.target] {
            if let Some(block) = end.as_ref().and_then(|t| fate.get(t)) {
                *end = Some(block.clone());
            }
        }
        if is_file_block(&e) {
            if let Some(i) = e.metadata.iter().position(|(k, _)| k == SOURCE) {
                e.label = e.metadata.remove(i).1;
            }
            e.passthrough.retain(|(k, _)| k != RETAINED);
            if let Some(list) = kept.get(e.id.as_str()) {
                e.passthrough.push((RETAINED.to_owned(), encode_kept(list)));
            }
        }
        out.push(e);
    }
    page.replace_elements(out);
}
