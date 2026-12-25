//! A lossless XML tree over source text.
//!
//! The importer validates a file with `roxmltree` and then reads it through this tree,
//! which keeps what a conforming parser throws away: the exact text of every start
//! tag, attribute value literal, comment, processing instruction, CDATA section and
//! run of whitespace. Serialising an unmodified tree gives back the input bytes; an
//! element whose attributes were changed is rewritten, everything else is unchanged.
//!
//! The tokenizer assumes its input is well-formed (the caller checked) but never
//! panics or loops on input that is not: it returns [`Malformed`].

use std::fmt::Write;

/// The tokenizer met something a validated document cannot contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    /// Character data exactly as written: entity references and CDATA sections are
    /// not decoded.
    Text(String),
    /// A comment, processing instruction, XML declaration or doctype, as written.
    Misc(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attr {
    /// Qualified name as written (`xlink:href`, `xmlns:x`).
    pub name: String,
    /// The value literal including its quotes, as written.
    pub literal: String,
}

impl Attr {
    pub fn new(name: &str, value: &str) -> Self {
        Self {
            name: name.to_owned(),
            literal: quote(value),
        }
    }

    /// The value a conforming parser reports for this attribute.
    pub fn value(&self) -> String {
        let inner = self
            .literal
            .get(1..self.literal.len().saturating_sub(1))
            .unwrap_or_default();
        decode_attr(inner)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    /// Qualified name as written.
    pub name: String,
    attrs: Vec<Attr>,
    /// The start tag as written; dropped when the attributes or name change.
    open: Option<String>,
    pub children: Vec<Node>,
    /// The end tag as written. `None` for an empty-element tag (`<a/>`) and for
    /// elements built in memory.
    close: Option<String>,
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            attrs: Vec::new(),
            open: None,
            children: Vec::new(),
            close: None,
        }
    }

    /// Name without a namespace prefix.
    pub fn local_name(&self) -> &str {
        local(&self.name)
    }

    pub fn attrs(&self) -> &[Attr] {
        &self.attrs
    }

    /// Value of the attribute with exactly this (unprefixed) name.
    pub fn attr(&self, name: &str) -> Option<String> {
        self.attrs.iter().find(|a| a.name == name).map(Attr::value)
    }

    pub fn has_attr(&self, name: &str) -> bool {
        self.attrs.iter().any(|a| a.name == name)
    }

    /// Sets an attribute, keeping its position if it exists and the literal if the
    /// value is unchanged.
    pub fn set_attr(&mut self, name: &str, value: &str) {
        match self.attrs.iter_mut().find(|a| a.name == name) {
            Some(a) if a.value() == value => {}
            Some(a) => {
                a.literal = quote(value);
                self.open = None;
            }
            None => {
                self.attrs.push(Attr::new(name, value));
                self.open = None;
            }
        }
    }

    /// Moves the attribute `name` to directly after the attribute `after`, when both
    /// are there and it is not there already.
    pub fn move_attr_after(&mut self, name: &str, after: &str) {
        let (Some(from), Some(anchor)) = (
            self.attrs.iter().position(|a| a.name == name),
            self.attrs.iter().position(|a| a.name == after),
        ) else {
            return;
        };
        if from == anchor + 1 || from == anchor {
            return;
        }
        let attr = self.attrs.remove(from);
        let anchor = if from < anchor { anchor - 1 } else { anchor };
        self.attrs.insert(anchor + 1, attr);
        self.open = None;
    }

    pub fn remove_attr(&mut self, name: &str) {
        let before = self.attrs.len();
        self.attrs.retain(|a| a.name != name);
        if self.attrs.len() != before {
            self.open = None;
        }
    }

    /// The start tag as written (or as it would be written).
    pub fn start_tag(&self) -> String {
        self.open_tag(self.close.is_none())
    }

    /// The end tag as written; `None` for an empty-element tag.
    pub fn end_tag(&self) -> Option<&str> {
        self.close.as_deref()
    }

    /// Replaces the end tag text. `None` makes the element an empty-element tag
    /// when it has no content.
    pub fn set_end_tag(&mut self, close: Option<&str>) {
        self.close = close.map(str::to_owned);
    }

    pub fn rename(&mut self, name: &str) {
        if self.name != name {
            name.clone_into(&mut self.name);
            self.open = None;
            self.close = None;
        }
    }

    /// Element children, skipping text, comments and processing instructions.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        })
    }

    /// First element child with this local name.
    pub fn child(&self, local_name: &str) -> Option<&Element> {
        self.elements().find(|e| e.local_name() == local_name)
    }

    /// The start tag: as written when untouched, rebuilt otherwise. `empty` asks for
    /// an empty-element tag.
    fn open_tag(&self, empty: bool) -> String {
        if let Some(open) = &self.open {
            let was_empty = open.ends_with("/>");
            if was_empty == empty {
                return open.clone();
            }
            if was_empty {
                let cut = open[..open.len() - 2].trim_end();
                return format!("{cut}>");
            }
            return format!("{}/>", &open[..open.len() - 1]);
        }
        let mut s = format!("<{}", self.name);
        for a in &self.attrs {
            let _ = write!(s, " {}={}", a.name, a.literal);
        }
        s.push_str(if empty { "/>" } else { ">" });
        s
    }

    /// The start tag with one space between attributes; literals are kept.
    fn normal_open_tag(&self, empty: bool) -> String {
        let mut s = format!("<{}", self.name);
        for a in &self.attrs {
            let _ = write!(s, " {}={}", a.name, a.literal);
        }
        s.push_str(if empty { "/>" } else { ">" });
        s
    }

    fn close_tag(&self) -> String {
        self.close
            .clone()
            .unwrap_or_else(|| format!("</{}>", self.name))
    }

    /// Text of the start tag and end tag around `body`. With an empty body an
    /// element written as `<a/>` stays that way and `<a></a>` stays that way.
    pub fn wrap(&self, body: &str) -> String {
        if body.is_empty() && self.close.is_none() {
            return self.open_tag(true);
        }
        let mut s = self.open_tag(false);
        s.push_str(body);
        s.push_str(&self.close_tag());
        s
    }

    pub fn write(&self, out: &mut String) {
        if self.children.is_empty() && self.close.is_none() {
            out.push_str(&self.open_tag(true));
            return;
        }
        out.push_str(&self.open_tag(false));
        write_nodes(&self.children, out);
        out.push_str(&self.close_tag());
    }
}

/// Nesting depth is bounded only by the input size, so nothing here recurses over
/// the tree: not serialising, and not freeing it.
impl Drop for Element {
    fn drop(&mut self) {
        let mut pending = std::mem::take(&mut self.children);
        while let Some(node) = pending.pop() {
            if let Node::Element(mut e) = node {
                pending.append(&mut e.children);
            }
        }
    }
}

pub fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

pub fn write_nodes(nodes: &[Node], out: &mut String) {
    enum Step<'a> {
        Nodes(std::slice::Iter<'a, Node>),
        Close(&'a Element),
    }
    let mut stack = vec![Step::Nodes(nodes.iter())];
    while let Some(top) = stack.last_mut() {
        match top {
            Step::Close(e) => {
                out.push_str(&e.close_tag());
                stack.pop();
            }
            Step::Nodes(nodes) => match nodes.next() {
                None => {
                    stack.pop();
                }
                Some(Node::Text(t) | Node::Misc(t)) => out.push_str(t),
                Some(Node::Element(e)) => {
                    if e.children.is_empty() && e.close.is_none() {
                        out.push_str(&e.open_tag(true));
                    } else {
                        out.push_str(&e.open_tag(false));
                        stack.push(Step::Close(e));
                        stack.push(Step::Nodes(e.children.iter()));
                    }
                }
            },
        }
    }
}

pub fn to_string(nodes: &[Node]) -> String {
    let mut s = String::new();
    write_nodes(nodes, &mut s);
    s
}

/// A start tag on its own, as stored for elements whose children are kept elsewhere.
/// Accepts `<a ...>` and `<a .../>`.
pub fn parse_tag(tag: &str) -> Result<Element, Malformed> {
    let (mut el, end) = start_tag(tag, 0)?;
    if end != tag.len() {
        return Err(Malformed);
    }
    if !tag.ends_with("/>") {
        el.close = Some(format!("</{}>", el.name));
    }
    Ok(el)
}

/// Splits text into a sequence of nodes. More than one top-level element is allowed,
/// so fragments parse too.
pub fn parse(text: &str) -> Result<Vec<Node>, Malformed> {
    // Open elements; the bottom entry collects the top-level nodes.
    let mut stack: Vec<Element> = vec![Element::new("")];
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut text_start = 0;

    fn flush(stack: &mut [Element], text: &str, from: usize, to: usize) {
        if to > from {
            if let Some(top) = stack.last_mut() {
                top.children.push(Node::Text(text[from..to].to_owned()));
            }
        }
    }

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &text[i..];
        if rest.starts_with("<![CDATA[") {
            // Part of the surrounding character data.
            i += rest.find("]]>").ok_or(Malformed)? + 3;
            continue;
        }
        flush(&mut stack, text, text_start, i);
        if let Some(body) = rest.strip_prefix("<!--") {
            let len = body.find("-->").ok_or(Malformed)? + 7;
            push(&mut stack, Node::Misc(rest[..len].to_owned()));
            i += len;
        } else if rest.starts_with("<?") {
            let len = rest.find("?>").ok_or(Malformed)? + 2;
            push(&mut stack, Node::Misc(rest[..len].to_owned()));
            i += len;
        } else if rest.starts_with("<!") {
            // A doctype. The validating parse rejects these; keep the tokenizer total.
            let len = rest.find('>').ok_or(Malformed)? + 1;
            push(&mut stack, Node::Misc(rest[..len].to_owned()));
            i += len;
        } else if rest.starts_with("</") {
            let len = rest.find('>').ok_or(Malformed)? + 1;
            if stack.len() < 2 {
                return Err(Malformed);
            }
            let mut el = stack.pop().ok_or(Malformed)?;
            // An empty prefix (`<:a>`) names the same element as no prefix, as the
            // validating parse reads it, so the two readers agree.
            let close = rest[2..len - 1].trim_end();
            if close.strip_prefix(':').unwrap_or(close)
                != el.name.strip_prefix(':').unwrap_or(&el.name)
            {
                return Err(Malformed);
            }
            el.close = Some(rest[..len].to_owned());
            push(&mut stack, Node::Element(el));
            i += len;
        } else {
            let (el, end) = start_tag(text, i)?;
            if text[i..end].ends_with("/>") {
                push(&mut stack, Node::Element(el));
            } else {
                stack.push(el);
            }
            i = end;
        }
        text_start = i;
    }
    flush(&mut stack, text, text_start, bytes.len());
    if stack.len() != 1 {
        return Err(Malformed);
    }
    let mut top = stack.pop().ok_or(Malformed)?;
    Ok(std::mem::take(&mut top.children))
}

fn push(stack: &mut [Element], node: Node) {
    if let Some(top) = stack.last_mut() {
        top.children.push(node);
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// Reads the start tag beginning at `text[at]` (a `<`). Returns the element, without
/// children, and the offset just past the tag's `>`.
fn start_tag(text: &str, at: usize) -> Result<(Element, usize), Malformed> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'<') {
        return Err(Malformed);
    }
    let mut i = at + 1;
    let name_start = i;
    while i < bytes.len() && !is_space(bytes[i]) && bytes[i] != b'/' && bytes[i] != b'>' {
        i += 1;
    }
    if i == name_start {
        return Err(Malformed);
    }
    let mut el = Element::new(&text[name_start..i]);
    loop {
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        match bytes.get(i) {
            Some(b'>') => {
                i += 1;
                break;
            }
            Some(b'/') if bytes.get(i + 1) == Some(&b'>') => {
                i += 2;
                break;
            }
            Some(_) => {}
            None => return Err(Malformed),
        }
        let attr_start = i;
        while i < bytes.len() && !is_space(bytes[i]) && bytes[i] != b'=' {
            if matches!(bytes[i], b'>' | b'/' | b'<' | b'"' | b'\'') {
                return Err(Malformed);
            }
            i += 1;
        }
        let name = &text[attr_start..i];
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        if bytes.get(i) != Some(&b'=') || name.is_empty() {
            return Err(Malformed);
        }
        i += 1;
        while i < bytes.len() && is_space(bytes[i]) {
            i += 1;
        }
        let quote = *bytes.get(i).ok_or(Malformed)?;
        if quote != b'"' && quote != b'\'' {
            return Err(Malformed);
        }
        let value_start = i;
        i += 1;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            return Err(Malformed);
        }
        i += 1;
        el.attrs.push(Attr {
            name: name.to_owned(),
            literal: text[value_start..i].to_owned(),
        });
    }
    el.open = Some(text[at..i].to_owned());
    Ok((el, i))
}

/// Decodes an attribute value literal (without its quotes) the way an XML parser
/// does: character and predefined entity references are replaced, and literal tabs
/// and line breaks become spaces (a CR LF pair becomes one space).
pub fn decode_attr(raw: &str) -> String {
    decode(raw, true)
}

/// Decodes character data: references are replaced and line ends become `\n`. CDATA
/// sections are taken literally.
pub fn decode_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find("<![CDATA[") {
        out.push_str(&decode(&rest[..at], false));
        let body = &rest[at + 9..];
        let end = body.find("]]>").unwrap_or(body.len());
        out.push_str(&body[..end].replace("\r\n", "\n").replace('\r', "\n"));
        rest = body.get(end + 3..).unwrap_or_default();
    }
    out.push_str(&decode(rest, false));
    out
}

fn decode(raw: &str, attribute: bool) -> String {
    if !raw.contains(['&', '\t', '\n', '\r']) {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '&' => {
                let Some(len) = raw[i..].find(';') else {
                    out.push(c);
                    continue;
                };
                let name = &raw[i + 1..i + len];
                let decoded = match name {
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "amp" => Some('&'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => name
                        .strip_prefix("#x")
                        .map(|h| u32::from_str_radix(h, 16))
                        .or_else(|| name.strip_prefix('#').map(str::parse::<u32>))
                        .and_then(Result::ok)
                        .and_then(char::from_u32),
                };
                match decoded {
                    Some(d) => {
                        out.push(d);
                        while chars.peek().is_some_and(|&(j, _)| j <= i + len) {
                            chars.next();
                        }
                    }
                    None => out.push(c),
                }
            }
            '\r' => {
                if chars.peek().is_some_and(|&(_, n)| n == '\n') {
                    chars.next();
                }
                out.push(if attribute { ' ' } else { '\n' });
            }
            '\n' | '\t' if attribute => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

/// True for characters XML 1.0 allows in a document.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// A double-quoted attribute value literal. `&`, `<`, `>` and `"` become entity
/// references; tab, line feed and carriage return become character references so
/// that attribute-value normalisation does not turn them into spaces. Characters
/// XML 1.0 cannot represent are dropped.
pub fn quote(value: &str) -> String {
    let mut s = String::with_capacity(value.len() + 2);
    s.push('"');
    for c in value.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\n' => s.push_str("&#xa;"),
            '\t' => s.push_str("&#x9;"),
            '\r' => s.push_str("&#xd;"),
            c if is_xml_char(c) => s.push(c),
            _ => {}
        }
    }
    s.push('"');
    s
}

/// True when `name` can be written as an attribute name.
pub fn is_name(name: &str) -> bool {
    let start = |c: char| c.is_alphabetic() || c == '_' || c == ':' || !c.is_ascii();
    let rest = |c: char| start(c) || c.is_ascii_digit() || c == '-' || c == '.';
    let mut chars = name.chars();
    chars.next().is_some_and(start) && chars.all(rest)
}

fn is_blank(text: &str) -> bool {
    text.bytes().all(is_space)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reflow {
    /// One element per line, two spaces per level.
    Pretty,
    /// No whitespace between elements.
    Compact,
}

/// Rewrites the whitespace between elements. Whitespace-only text is dropped where
/// it has an element, comment or processing instruction as a sibling. An element
/// that holds any other text is written exactly as it was, so text content never
/// changes. Start tags are written with one space between attributes.
pub fn reflow(nodes: &[Node], mode: Reflow) -> String {
    let mut out = String::new();
    // A byte order mark stays in front of the XML declaration.
    let (bom, nodes) = match nodes.split_first() {
        Some((Node::Text(t), rest)) if t.starts_with('\u{feff}') => ("\u{feff}", rest),
        _ => ("", nodes),
    };
    out.push_str(bom);
    reflow_into(nodes, mode, 0, true, &mut out);
    if out.len() == bom.len() {
        return out;
    }
    if mode == Reflow::Pretty && !out.is_empty() {
        out.push('\n');
    }
    out
}

/// Below this depth elements are written as they are. No `.drawio` structure is
/// nested this deeply; the limit keeps the recursion bounded on hostile input.
const MAX_REFLOW_DEPTH: usize = 128;

fn reflow_into(nodes: &[Node], mode: Reflow, depth: usize, top: bool, out: &mut String) {
    let mut first = true;
    for n in nodes {
        // Outside the root element text can only be whitespace.
        if matches!(n, Node::Text(t) if top || is_blank(t)) {
            continue;
        }
        if mode == Reflow::Pretty && !(top && first) {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        }
        first = false;
        match n {
            Node::Text(t) | Node::Misc(t) => out.push_str(t),
            Node::Element(e) => {
                let structured = e.children.iter().any(|c| !matches!(c, Node::Text(_)));
                let has_text = e
                    .children
                    .iter()
                    .any(|c| matches!(c, Node::Text(t) if !is_blank(t)));
                if e.children.is_empty() {
                    out.push_str(&e.normal_open_tag(true));
                } else if has_text || !structured || depth >= MAX_REFLOW_DEPTH {
                    out.push_str(&e.normal_open_tag(false));
                    write_nodes(&e.children, out);
                    out.push_str(&e.close_tag());
                } else {
                    out.push_str(&e.normal_open_tag(false));
                    reflow_into(&e.children, mode, depth + 1, false, out);
                    if mode == Reflow::Pretty {
                        out.push('\n');
                        out.extend(std::iter::repeat_n("  ", depth));
                    }
                    out.push_str(&e.close_tag());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRICKY: &str = "<?xml version=\"1.0\"?>\n<!-- c -->\n<a  x = 'a&amp;b'\n\ty=\"1 > 2\" xmlns:n=\"u\"><n:b n:k=\"&#10;&#x9;\tz\r\n\"/>t&lt;<![CDATA[<raw>&]]>\n<?pi data?><c></c></a>\n";

    #[test]
    fn unmodified_tree_serialises_to_its_source() {
        let nodes = parse(TRICKY).unwrap();
        assert_eq!(to_string(&nodes), TRICKY);
    }

    #[test]
    fn attribute_values_match_a_conforming_parser() {
        let doc = roxmltree::Document::parse(TRICKY).unwrap();
        let nodes = parse(TRICKY).unwrap();
        let a = nodes
            .iter()
            .find_map(|n| match n {
                Node::Element(e) => Some(e),
                _ => None,
            })
            .unwrap();
        assert_eq!(a.attr("x").as_deref(), doc.root_element().attribute("x"));
        assert_eq!(a.attr("y").as_deref(), Some("1 > 2"));
        let b = a.child("b").unwrap();
        let rb = doc.root_element().first_element_child().unwrap();
        assert_eq!(
            b.attr("n:k").as_deref(),
            rb.attribute(("u", "k")),
            "literal whitespace becomes spaces, references are kept"
        );
        assert_eq!(b.attr("n:k").unwrap(), "\n\t z ");
        let text: String = a
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Text(t) => Some(decode_text(t)),
                _ => None,
            })
            .collect();
        assert_eq!(text, "t<<raw>&\n");
    }

    #[test]
    fn quoting_round_trips() {
        for v in ["", "a\"b'<>&", "line\nbreak\ttab\rcr", "&amp;lt;", "  x  "] {
            let a = Attr::new("k", v);
            assert_eq!(a.value(), v);
            let doc = format!("<a k={}/>", a.literal);
            let parsed = roxmltree::Document::parse(&doc).unwrap();
            assert_eq!(parsed.root_element().attribute("k"), Some(v));
        }
        assert_eq!(Attr::new("k", "a\u{1}b").value(), "ab");
    }

    #[test]
    fn editing_an_attribute_rewrites_only_that_tag() {
        let mut nodes = parse("<a  p='1'  q='&#65;'><b  z='1'/></a>").unwrap();
        let Node::Element(a) = &mut nodes[0] else {
            panic!()
        };
        a.set_attr("q", "A");
        assert_eq!(to_string(&nodes), "<a  p='1'  q='&#65;'><b  z='1'/></a>");
        let Node::Element(a) = &mut nodes[0] else {
            panic!()
        };
        a.set_attr("p", "2");
        a.set_attr("r", "x");
        assert_eq!(
            to_string(&nodes),
            "<a p=\"2\" q='&#65;' r=\"x\"><b  z='1'/></a>"
        );
    }

    #[test]
    fn empty_element_gains_children() {
        let mut el = parse_tag("<a x='1' />").unwrap();
        assert_eq!(el.wrap(""), "<a x='1' />");
        assert_eq!(el.wrap("<b/>"), "<a x='1'><b/></a>");
        el.children.push(Node::Element(Element::new("b")));
        let mut s = String::new();
        el.write(&mut s);
        assert_eq!(s, "<a x='1'><b/></a>");
        assert_eq!(parse_tag("<a>").unwrap().wrap(""), "<a></a>");
    }

    #[test]
    fn malformed_input_is_an_error_not_a_panic() {
        for bad in [
            "<",
            "<a",
            "<a x",
            "<a x=",
            "<a x='",
            "</a>",
            "<a></b>",
            "<a>",
            "<!--",
            "<?",
            "<a x=1/>",
            "<![CDATA[",
        ] {
            assert_eq!(parse(bad), Err(Malformed), "{bad}");
        }
    }

    #[test]
    fn reflow_keeps_text_and_drops_layout_whitespace() {
        let src = "<a>\n  <b> keep </b>\n  <c>\n    <d/>\n  </c>\n  <e> </e>\n  <!-- n -->\n</a>";
        assert_eq!(
            reflow(&parse(src).unwrap(), Reflow::Compact),
            "<a><b> keep </b><c><d/></c><e> </e><!-- n --></a>"
        );
        assert_eq!(
            reflow(&parse(src).unwrap(), Reflow::Pretty),
            "<a>\n  <b> keep </b>\n  <c>\n    <d/>\n  </c>\n  <e> </e>\n  <!-- n -->\n</a>\n"
        );
    }
}
