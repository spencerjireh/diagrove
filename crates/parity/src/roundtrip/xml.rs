//! Semantic equality of two `.drawio` files (docs/specs/12-evals.md, "Round-trip
//! equivalence"). Written from the file format, independently of Diagrove's importer:
//! nothing here calls `diagrove-compat-drawio`.
//!
//! Both files are parsed as XML, compressed pages are decoded, and the two trees are
//! compared. What may differ and what may not is stated in the spec; the short form
//! is that only lexical spelling is free.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;

use base64::Engine as _;

/// Elements of the draw.io file format. Whitespace-only text directly inside one of
/// these is formatting, and a difference in one of them is a difference in data
/// draw.io reads.
pub const VOCABULARY: &[&str] = &[
    "mxfile",
    "diagram",
    "mxGraphModel",
    "root",
    "mxCell",
    "mxGeometry",
    "mxPoint",
    "mxRectangle",
    "Array",
    "UserObject",
    "object",
];

/// Attributes draw.io itself reads or writes on each vocabulary element. Any other
/// attribute on these elements is passthrough. `UserObject` and `object` are not
/// listed: every attribute on a wrapper is a custom property draw.io keeps and
/// shows, so all of them count as core.
pub fn known_attributes(element: &str) -> &'static [&'static str] {
    match element {
        "mxfile" => &[
            "host",
            "modified",
            "agent",
            "etag",
            "version",
            "type",
            "compressed",
            "pages",
            "scale",
            "border",
        ],
        "diagram" => &["id", "name"],
        "mxGraphModel" => &[
            "dx",
            "dy",
            "grid",
            "gridSize",
            "guides",
            "tooltips",
            "connect",
            "arrows",
            "fold",
            "page",
            "pageScale",
            "pageWidth",
            "pageHeight",
            "background",
            "math",
            "shadow",
            "adaptiveColors",
        ],
        "mxCell" => &[
            "id",
            "value",
            "style",
            "parent",
            "vertex",
            "edge",
            "source",
            "target",
            "connectable",
            "visible",
            "collapsed",
        ],
        "mxGeometry" => &["x", "y", "width", "height", "relative", "as"],
        "mxRectangle" => &["x", "y", "width", "height", "as"],
        "mxPoint" => &["x", "y", "as"],
        "Array" => &["as"],
        _ => &[],
    }
}

/// Attributes compared as numbers when both sides are decimal numbers.
fn numeric_attribute(element: &str, attribute: &str) -> bool {
    match element {
        "mxGeometry" | "mxRectangle" => matches!(attribute, "x" | "y" | "width" | "height"),
        "mxPoint" => matches!(attribute, "x" | "y"),
        "mxGraphModel" => matches!(
            attribute,
            "dx" | "dy" | "gridSize" | "pageScale" | "pageWidth" | "pageHeight"
        ),
        _ => false,
    }
}

/// A name with its namespace URI. The prefix is not part of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    pub namespace: Option<String>,
    pub local: String,
}

impl Name {
    fn show(&self) -> String {
        match &self.namespace {
            Some(ns) => format!("{{{ns}}}{}", self.local),
            None => self.local.clone(),
        }
    }

    fn in_vocabulary(&self) -> bool {
        self.namespace.is_none() && VOCABULARY.contains(&self.local.as_str())
    }
}

/// How a page's content is stored in its `diagram` element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageForm {
    /// A child `mxGraphModel` element.
    Plain,
    /// Deflated, base64-encoded, percent-encoded XML as text.
    Compressed,
    /// Neither an element nor text.
    Empty,
    /// Text that does not decode. Compared as text.
    Undecodable,
}

impl PageForm {
    fn label(self) -> &'static str {
        match self {
            PageForm::Plain => "plain",
            PageForm::Compressed => "compressed",
            PageForm::Empty => "empty",
            PageForm::Undecodable => "undecodable text",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub name: Name,
    pub attributes: BTreeMap<Name, String>,
    pub children: Vec<Node>,
    /// Set on `diagram` elements only.
    pub form: Option<PageForm>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element(Element),
    Text(String),
    Comment(String),
    Instruction { target: String, value: String },
}

/// A parsed file: everything at document level (comments and processing
/// instructions around the root element included), in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Tree {
    pub nodes: Vec<Node>,
}

impl Tree {
    /// The number of pages: `diagram` elements under an `mxfile` root, or 1 when the
    /// root is a bare `mxGraphModel`.
    pub fn pages(&self) -> usize {
        let root = self.nodes.iter().find_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        });
        match root {
            Some(root) if root.name.local == "mxfile" => root
                .children
                .iter()
                .filter(|n| matches!(n, Node::Element(e) if e.name.local == "diagram"))
                .count(),
            Some(_) => 1,
            None => 0,
        }
    }
}

/// Decodes a compressed page payload: base64, raw deflate, then percent-decoding.
pub fn decode_payload(text: &str) -> Result<String, String> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|e| format!("not base64: {e}"))?;
    let mut inflated = Vec::new();
    flate2::read::DeflateDecoder::new(bytes.as_slice())
        .take(256 << 20)
        .read_to_end(&mut inflated)
        .map_err(|e| format!("not deflate data: {e}"))?;
    percent_encoding::percent_decode(&inflated)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|e| format!("not UTF-8 after percent-decoding: {e}"))
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
}

fn convert(node: roxmltree::Node<'_, '_>) -> Option<Node> {
    match node.node_type() {
        roxmltree::NodeType::Element => Some(Node::Element(element(node))),
        roxmltree::NodeType::Text => Some(Node::Text(node.text().unwrap_or_default().to_owned())),
        roxmltree::NodeType::Comment => {
            Some(Node::Comment(node.text().unwrap_or_default().to_owned()))
        }
        roxmltree::NodeType::PI => node.pi().map(|pi| Node::Instruction {
            target: pi.target.to_owned(),
            value: pi.value.unwrap_or_default().to_owned(),
        }),
        roxmltree::NodeType::Root => None,
    }
}

fn element(node: roxmltree::Node<'_, '_>) -> Element {
    let name = Name {
        namespace: node.tag_name().namespace().map(str::to_owned),
        local: node.tag_name().name().to_owned(),
    };
    let attributes = node
        .attributes()
        .map(|a| {
            (
                Name {
                    namespace: a.namespace().map(str::to_owned),
                    local: a.name().to_owned(),
                },
                a.value().to_owned(),
            )
        })
        .collect();
    let mut children: Vec<Node> = Vec::new();
    for child in node.children().filter_map(convert) {
        match (children.last_mut(), child) {
            (Some(Node::Text(last)), Node::Text(more)) => last.push_str(&more),
            (_, child) => children.push(child),
        }
    }
    let has_elements = children.iter().any(|c| matches!(c, Node::Element(_)));
    let has_text = children
        .iter()
        .any(|c| matches!(c, Node::Text(t) if !is_blank(t)));

    let mut form = None;
    if name.namespace.is_none() && name.local == "diagram" {
        if has_elements {
            form = Some(PageForm::Plain);
        } else if has_text {
            let text: String = children
                .iter()
                .filter_map(|c| match c {
                    Node::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            match decode_payload(&text).and_then(|xml| parse(&xml)) {
                Ok(inner) => {
                    // Comments and instructions beside the payload stay where they
                    // are; the payload text is replaced by what it decodes to.
                    let mut replaced = false;
                    let mut out = Vec::new();
                    for child in children {
                        match child {
                            Node::Text(_) if !replaced => {
                                replaced = true;
                                out.extend(inner.nodes.iter().cloned());
                            }
                            Node::Text(_) => {}
                            other => out.push(other),
                        }
                    }
                    children = out;
                    form = Some(PageForm::Compressed);
                }
                Err(_) => {
                    for child in &mut children {
                        if let Node::Text(t) = child {
                            *t = t.trim().to_owned();
                        }
                    }
                    form = Some(PageForm::Undecodable);
                }
            }
        } else {
            form = Some(PageForm::Empty);
        }
    }

    // Whitespace-only text is formatting inside a vocabulary element, and inside any
    // element that has child elements and no other text. Elsewhere it is content.
    let drop_blank = name.in_vocabulary() || (has_elements && !has_text);
    if drop_blank && form != Some(PageForm::Undecodable) {
        children.retain(|c| !matches!(c, Node::Text(t) if is_blank(t)));
    }
    Element {
        name,
        attributes,
        children,
        form,
    }
}

/// Parses a file into the tree that is compared. A byte-order mark and the XML
/// declaration are not part of the tree.
pub fn parse(text: &str) -> Result<Tree, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: u32::MAX,
        ..roxmltree::ParsingOptions::default()
    };
    let doc = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| format!("not well-formed XML: {e}"))?;
    let nodes = doc
        .root()
        .children()
        .filter_map(convert)
        .filter(|n| !matches!(n, Node::Text(t) if is_blank(t)))
        .collect();
    Ok(Tree { nodes })
}

pub fn parse_bytes(bytes: &[u8]) -> Result<Tree, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))?;
    parse(text)
}

/// Whether a difference is in data draw.io reads (`Core`) or in data it ignores
/// that a lossless exporter must still carry (`Passthrough`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Class {
    Core,
    Passthrough,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::Core => "core",
            Class::Passthrough => "passthrough",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Unparseable,
    PageForm,
    ElementMissing,
    ElementAdded,
    Order,
    AttributeMissing,
    AttributeAdded,
    AttributeValue,
    Text,
    Comment,
    Instruction,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Unparseable => "output is not well-formed",
            Kind::PageForm => "page encoding changed",
            Kind::ElementMissing => "element missing",
            Kind::ElementAdded => "element added",
            Kind::Order => "order changed",
            Kind::AttributeMissing => "attribute missing",
            Kind::AttributeAdded => "attribute added",
            Kind::AttributeValue => "attribute value changed",
            Kind::Text => "text changed",
            Kind::Comment => "comment changed",
            Kind::Instruction => "processing instruction changed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub class: Class,
    pub kind: Kind,
    /// Where: a path of element names with page numbers and cell ids.
    pub path: String,
    pub detail: String,
}

/// The outcome of comparing two files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    pub differences: Vec<Difference>,
    /// Numeric attributes that denote the same number in a different spelling.
    /// Allowed; counted so a report can show them.
    pub respelled_numbers: usize,
}

impl Comparison {
    pub fn equal(&self) -> bool {
        self.differences.is_empty()
    }

    pub fn count(&self, class: Class) -> usize {
        self.differences.iter().filter(|d| d.class == class).count()
    }
}

/// A decimal number in the forms `parseFloat` and the usual writers agree on.
pub(crate) fn decimal(text: &str) -> Option<f64> {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(i) => (&body[..i], Some(&body[i + 1..])),
        None => (body, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            (digits(whole) || whole.is_empty())
                && (digits(fraction) || fraction.is_empty())
                && !(whole.is_empty() && fraction.is_empty())
        }
        None => digits(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    if !(mantissa_ok && exponent_ok) {
        return None;
    }
    text.strip_prefix('+')
        .unwrap_or(text)
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

pub(crate) fn shorten(text: &str) -> String {
    const LIMIT: usize = 80;
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == LIMIT {
            let _ = write!(out, "... ({} characters)", text.chars().count());
            break;
        }
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

/// Where two strings first differ, with a little context from each.
fn first_difference(a: &str, b: &str) -> String {
    let at = a
        .chars()
        .zip(b.chars())
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| a.chars().count().min(b.chars().count()));
    let window = |s: &str| -> String { s.chars().skip(at.saturating_sub(12)).take(40).collect() };
    format!(
        "at character {at}: {:?} became {:?}",
        shorten(&window(a)),
        shorten(&window(b))
    )
}

/// What identifies a child among its siblings when the two lists do not line up.
pub(crate) fn key(node: &Node) -> String {
    match node {
        Node::Element(e) => {
            let id = e
                .attributes
                .iter()
                .find(|(n, _)| n.namespace.is_none() && n.local == "id")
                .map(|(_, v)| v.as_str());
            let role = e
                .attributes
                .iter()
                .find(|(n, _)| n.namespace.is_none() && n.local == "as")
                .map(|(_, v)| v.as_str());
            match (id, role) {
                (Some(id), _) => format!("{}[id={id}]", e.name.show()),
                (None, Some(role)) => format!("{}[as={role}]", e.name.show()),
                (None, None) => e.name.show(),
            }
        }
        Node::Text(t) => format!("#text {t}"),
        Node::Comment(t) => format!("#comment {t}"),
        Node::Instruction { target, value } => format!("#pi {target} {value}"),
    }
}

fn class_of(node: &Node) -> Class {
    match node {
        Node::Element(e) if e.name.in_vocabulary() => Class::Core,
        _ => Class::Passthrough,
    }
}

fn describe(node: &Node) -> String {
    match node {
        Node::Element(_) => shorten(&key(node)),
        Node::Text(t) => format!("text {:?}", shorten(t)),
        Node::Comment(t) => format!("comment {:?}", shorten(t)),
        Node::Instruction { target, value } => {
            format!("instruction {target} {:?}", shorten(value))
        }
    }
}

struct Walk {
    out: Comparison,
}

impl Walk {
    fn push(&mut self, class: Class, kind: Kind, path: &str, detail: String) {
        self.out.differences.push(Difference {
            class,
            kind,
            path: path.to_owned(),
            detail,
        });
    }

    fn missing_or_added(&mut self, node: &Node, path: &str, added: bool) {
        let kind = match (node, added) {
            (Node::Element(_), false) => Kind::ElementMissing,
            (Node::Element(_), true) => Kind::ElementAdded,
            (Node::Text(_), _) => Kind::Text,
            (Node::Comment(_), _) => Kind::Comment,
            (Node::Instruction { .. }, _) => Kind::Instruction,
        };
        let verb = if added { "added" } else { "missing" };
        self.push(
            class_of(node),
            kind,
            path,
            format!("{verb}: {}", describe(node)),
        );
    }

    fn pair(&mut self, a: &Node, b: &Node, path: &str, index: &str) {
        match (a, b) {
            (Node::Element(x), Node::Element(y)) => {
                let here = format!("{path}/{}{index}", shorten(&key(a)));
                self.element(x, y, &here);
            }
            (Node::Text(x), Node::Text(y)) if x != y => {
                self.push(Class::Passthrough, Kind::Text, path, first_difference(x, y));
            }
            (Node::Comment(x), Node::Comment(y)) if x != y => {
                self.push(
                    Class::Passthrough,
                    Kind::Comment,
                    path,
                    first_difference(x, y),
                );
            }
            (
                Node::Instruction {
                    target: t1,
                    value: v1,
                },
                Node::Instruction {
                    target: t2,
                    value: v2,
                },
            ) if t1 != t2 || v1 != v2 => {
                self.push(
                    Class::Passthrough,
                    Kind::Instruction,
                    path,
                    format!("{t1} {:?} became {t2} {:?}", shorten(v1), shorten(v2)),
                );
            }
            _ => {}
        }
    }

    fn children(&mut self, a: &[Node], b: &[Node], path: &str, pages: bool) {
        let same_shape = a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(x, y)| std::mem::discriminant(x) == std::mem::discriminant(y));
        let keys_a: Vec<String> = a.iter().map(key).collect();
        let keys_b: Vec<String> = b.iter().map(key).collect();
        // Text, comments and instructions carry their content in the key; pair them
        // by position when the element keys line up so a changed text is reported
        // as changed, not as one missing and one added.
        let lined_up = same_shape
            && a.iter()
                .zip(b)
                .enumerate()
                .all(|(i, (x, _))| !matches!(x, Node::Element(_)) || keys_a[i] == keys_b[i]);
        if lined_up {
            let mut page = 0;
            for (x, y) in a.iter().zip(b) {
                let index = if pages && matches!(x, Node::Element(e) if e.name.local == "diagram") {
                    page += 1;
                    format!(" (page {page})")
                } else {
                    String::new()
                };
                self.pair(x, y, path, &index);
            }
            return;
        }
        // The lists do not line up: pair equal keys in order of appearance, report
        // the rest as missing or added, and report a changed order once.
        let mut used = vec![false; b.len()];
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (i, k) in keys_a.iter().enumerate() {
            match (0..b.len()).find(|&j| !used[j] && keys_b[j] == *k) {
                Some(j) => {
                    used[j] = true;
                    pairs.push((i, j));
                }
                None => self.missing_or_added(&a[i], path, false),
            }
        }
        for (j, node) in b.iter().enumerate() {
            if !used[j] {
                self.missing_or_added(node, path, true);
            }
        }
        if let Some(w) = pairs.windows(2).find(|w| w[0].1 > w[1].1) {
            let moved = &a[w[1].0];
            self.push(
                class_of(moved),
                Kind::Order,
                path,
                format!(
                    "children are in a different order; first out of place: {}",
                    describe(moved)
                ),
            );
        }
        for (i, j) in pairs {
            self.pair(&a[i], &b[j], path, "");
        }
    }

    fn element(&mut self, a: &Element, b: &Element, path: &str) {
        let vocabulary = a.name.in_vocabulary();
        let wrapper = vocabulary && matches!(a.name.local.as_str(), "UserObject" | "object");
        let class = |attribute: &Name| {
            let known = attribute.namespace.is_none()
                && known_attributes(&a.name.local).contains(&attribute.local.as_str());
            if vocabulary && (wrapper || known) {
                Class::Core
            } else {
                Class::Passthrough
            }
        };
        for (name, value) in &a.attributes {
            let at = format!("{path}/@{}", name.show());
            match b.attributes.get(name) {
                None => self.push(
                    class(name),
                    Kind::AttributeMissing,
                    &at,
                    format!("was {:?}", shorten(value)),
                ),
                Some(other) if other == value => {}
                Some(other) => {
                    let numeric = vocabulary
                        && name.namespace.is_none()
                        && numeric_attribute(&a.name.local, &name.local);
                    match (numeric, decimal(value), decimal(other)) {
                        (true, Some(x), Some(y)) if x == y => self.out.respelled_numbers += 1,
                        _ => self.push(
                            class(name),
                            Kind::AttributeValue,
                            &at,
                            first_difference(value, other),
                        ),
                    }
                }
            }
        }
        for (name, value) in &b.attributes {
            if !a.attributes.contains_key(name) {
                self.push(
                    class(name),
                    Kind::AttributeAdded,
                    &format!("{path}/@{}", name.show()),
                    format!("is {:?}", shorten(value)),
                );
            }
        }
        if a.form != b.form {
            let label = |f: Option<PageForm>| f.map_or("none", PageForm::label);
            self.push(
                Class::Core,
                Kind::PageForm,
                path,
                format!("{} became {}", label(a.form), label(b.form)),
            );
        }
        let pages = a.name.namespace.is_none() && a.name.local == "mxfile";
        self.children(&a.children, &b.children, path, pages);
    }
}

/// Compares two parsed files.
pub fn compare_trees(original: &Tree, converted: &Tree) -> Comparison {
    let mut walk = Walk {
        out: Comparison::default(),
    };
    walk.children(&original.nodes, &converted.nodes, "", false);
    walk.out
}

/// Compares two files. An original that does not parse is an error of the corpus;
/// a converted file that does not parse is a difference.
pub fn compare(original: &[u8], converted: &[u8]) -> Result<Comparison, String> {
    let a = parse_bytes(original).map_err(|e| format!("the original is {e}"))?;
    match parse_bytes(converted) {
        Ok(b) => Ok(compare_trees(&a, &b)),
        Err(e) => Ok(Comparison {
            differences: vec![Difference {
                class: Class::Core,
                kind: Kind::Unparseable,
                path: String::new(),
                detail: e,
            }],
            respelled_numbers: 0,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"<mxfile host="h"><diagram id="p" name="P"><mxGraphModel dx="10" grid="1"><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A &amp; B" style="rounded=1;html=1;" vertex="1" parent="1"><mxGeometry x="10" y="20.5" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

    fn diff(a: &str, b: &str) -> Comparison {
        compare(a.as_bytes(), b.as_bytes()).unwrap()
    }

    fn kinds(c: &Comparison) -> Vec<(Class, Kind)> {
        c.differences.iter().map(|d| (d.class, d.kind)).collect()
    }

    #[test]
    fn identical_files_are_equal() {
        assert!(diff(BASE, BASE).equal());
    }

    #[test]
    fn lexical_spelling_is_free() {
        let respelled = r#"<?xml version="1.0"?>
<mxfile host='h'>
  <diagram name="P" id="p">
    <mxGraphModel grid="1" dx="10">
      <root>
        <mxCell id="0"></mxCell>
        <mxCell parent="0" id="1"/>
        <mxCell vertex="1" id="a" parent="1" style="rounded=1;html=1;" value="A &#38; B">
          <mxGeometry as="geometry" x="10" y="20.5" width="80" height="40"/>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
</mxfile>
"#;
        let c = diff(BASE, respelled);
        assert!(c.equal(), "{:?}", c.differences);
        assert_eq!(c.respelled_numbers, 0);
    }

    #[test]
    fn numbers_compare_by_value_only_where_they_are_numbers() {
        let c = diff(
            BASE,
            &BASE
                .replace(" x=\"10\"", " x=\"10.0\"")
                .replace("20.5", "2.05e1"),
        );
        assert!(c.equal());
        assert_eq!(c.respelled_numbers, 2);
        let rounded = diff(BASE, &BASE.replace("20.5", "21"));
        assert_eq!(kinds(&rounded), [(Class::Core, Kind::AttributeValue)]);
        // `grid` is a switch, not a number: its text must not change.
        let grid = diff(BASE, &BASE.replace("grid=\"1\"", "grid=\"1.0\""));
        assert_eq!(kinds(&grid), [(Class::Core, Kind::AttributeValue)]);
    }

    #[test]
    fn value_and_style_are_exact() {
        for (from, to) in [
            ("A &amp; B", "A &amp; B "),
            ("A &amp; B", "A &amp;amp; B"),
            ("rounded=1;html=1;", "rounded=1;html=1"),
            ("rounded=1;html=1;", "html=1;rounded=1;"),
        ] {
            let c = diff(BASE, &BASE.replace(from, to));
            assert_eq!(kinds(&c), [(Class::Core, Kind::AttributeValue)], "{to}");
        }
    }

    #[test]
    fn a_literal_newline_in_an_attribute_is_a_space() {
        let with_reference = BASE.replace("A &amp; B", "A&#xa;B");
        let with_literal = BASE.replace("A &amp; B", "A\nB");
        assert_eq!(
            kinds(&diff(&with_reference, &with_literal)),
            [(Class::Core, Kind::AttributeValue)]
        );
        assert!(diff(&with_literal, &BASE.replace("A &amp; B", "A B")).equal());
    }

    #[test]
    fn presence_of_an_attribute_matters() {
        let c = diff(BASE, &BASE.replace(" vertex=\"1\"", ""));
        assert_eq!(kinds(&c), [(Class::Core, Kind::AttributeMissing)]);
        let c = diff(BASE, &BASE.replace("id=\"0\"", "id=\"0\" value=\"\""));
        assert_eq!(kinds(&c), [(Class::Core, Kind::AttributeAdded)]);
        let c = diff(&BASE.replace("id=\"a\"", "id=\"a\" extra=\"1\""), BASE);
        assert_eq!(kinds(&c), [(Class::Passthrough, Kind::AttributeMissing)]);
    }

    #[test]
    fn order_of_cells_matters() {
        let swapped = BASE.replace(
            r#"<mxCell id="0"/><mxCell id="1" parent="0"/>"#,
            r#"<mxCell id="1" parent="0"/><mxCell id="0"/>"#,
        );
        assert_eq!(kinds(&diff(BASE, &swapped)), [(Class::Core, Kind::Order)]);
    }

    #[test]
    fn comments_and_unknown_content_are_passthrough() {
        let with = BASE.replace("<root>", "<root><!-- note --><extra k=\"v\">text</extra>");
        let c = diff(&with, BASE);
        assert_eq!(
            kinds(&c),
            [
                (Class::Passthrough, Kind::Comment),
                (Class::Passthrough, Kind::ElementMissing)
            ]
        );
        let changed = with.replace(">text<", "> text<");
        assert_eq!(
            kinds(&diff(&with, &changed)),
            [(Class::Passthrough, Kind::Text)]
        );
    }

    #[test]
    fn decimal_grammar() {
        for ok in ["0", "-0", "10.", ".5", "+7", "1e3", "1.5E-2", "007"] {
            assert!(decimal(ok).is_some(), "{ok}");
        }
        for bad in [
            "", ".", "1e", "0x10", " 1", "1 ", "NaN", "Infinity", "1,5", "--1",
        ] {
            assert!(decimal(bad).is_none(), "{bad}");
        }
        assert_eq!(decimal("-0"), decimal("0"));
    }
}
