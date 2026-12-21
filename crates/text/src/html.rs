//! A tolerant HTML fragment parser for label markup.
//!
//! It accepts tag soup the way a browser's body parser does for the constructs labels
//! contain: unclosed and mis-nested tags, implied end tags for paragraphs, list items
//! and table parts, implied table sections and rows, character references with and
//! without a semicolon, comments, and attributes with or without quotes. Formatting
//! elements that are closed out of order are reopened, as the HTML tree builder does.
//! It never fails: any input produces a tree.
/// An active formatting element: tag, attributes and its depth on the stack.
type Formatting = (String, Vec<(String, String)>, usize);

/// A node of the parsed fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Element {
    /// Lower-case tag name.
    pub tag: String,
    /// Attributes in source order with lower-case names; the first of a repeated
    /// name wins, as in HTML.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Elements whose content is dropped entirely: it is not displayed text.
const DROPPED: &[&str] = &[
    "script", "style", "head", "title", "template", "noscript", "iframe", "object", "embed",
    "audio", "video", "canvas", "svg", "math", "textarea", "select", "noembed", "noframes",
];
const VOID: &[&str] = &[
    "br", "hr", "img", "input", "meta", "link", "area", "base", "col", "embed", "source", "track",
    "wbr", "param", "basefont", "bgsound", "frame", "keygen",
];
const FORMATTING: &[&str] = &[
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];
/// Start tags that close an open paragraph.
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "section",
    "summary",
    "ul",
    "pre",
    "listing",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "table",
    "hr",
    "li",
    "dd",
    "dt",
    "xmp",
    "plaintext",
];
/// Elements an end tag does not look past when searching for its start tag.
const SCOPE: &[&str] = &[
    "table", "td", "th", "caption", "marquee", "object", "applet",
];
const TABLE_PARTS: &[&str] = &["table", "tbody", "thead", "tfoot", "tr"];

/// Deepest element nesting kept; deeper elements become children of the deepest one.
const MAX_DEPTH: usize = 256;

struct Raw {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

enum Child {
    Node(usize),
    Text(String),
}

struct Builder {
    arena: Vec<Raw>,
    /// Open elements, root first. Index 0 is the fragment root.
    stack: Vec<usize>,
    /// Formatting elements opened and not yet explicitly closed: (tag, attrs, arena
    /// index of the instance currently open, if any). `None` tag is a scope marker.
    active: Vec<Option<Formatting>>,
}

impl Builder {
    fn current_tag(&self) -> &str {
        &self.arena[*self.stack.last().expect("root is never popped")].tag
    }

    fn in_stack(&self, index: usize) -> bool {
        self.stack.contains(&index)
    }

    /// Position in the stack of the nearest open `tag`, not looking past a scope
    /// boundary (other than the element itself).
    fn find_open(&self, tag: &str, extra_scope: &[&str]) -> Option<usize> {
        for pos in (1..self.stack.len()).rev() {
            let name = self.arena[self.stack[pos]].tag.as_str();
            if name == tag {
                return Some(pos);
            }
            if SCOPE.contains(&name) || extra_scope.contains(&name) {
                return None;
            }
        }
        None
    }

    fn pop_to(&mut self, pos: usize) {
        self.stack.truncate(pos);
    }

    fn close(&mut self, tag: &str, extra_scope: &[&str]) -> bool {
        match self.find_open(tag, extra_scope) {
            Some(pos) => {
                self.pop_to(pos);
                true
            }
            None => false,
        }
    }

    fn push_element(&mut self, tag: &str, attrs: Vec<(String, String)>) -> usize {
        let index = self.arena.len();
        self.arena.push(Raw {
            tag: tag.to_owned(),
            attrs,
            children: Vec::new(),
        });
        let parent = *self.stack.last().expect("root");
        self.arena[parent].children.push(Child::Node(index));
        index
    }

    /// Reopens formatting elements that were closed implicitly.
    fn reconstruct(&mut self) {
        let start = self
            .active
            .iter()
            .rposition(Option::is_none)
            .map_or(0, |marker| marker + 1);
        for i in start..self.active.len() {
            let Some((tag, attrs, index)) = self.active[i].clone() else {
                continue;
            };
            if self.in_stack(index) || self.stack.len() >= MAX_DEPTH {
                continue;
            }
            let new_index = self.push_element(&tag, attrs);
            self.stack.push(new_index);
            if let Some(entry) = self.active[i].as_mut() {
                entry.2 = new_index;
            }
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let in_table = TABLE_PARTS.contains(&self.current_tag());
        if in_table {
            if text.chars().all(|c| c.is_ascii_whitespace()) {
                return;
            }
            // Text directly inside table structure is moved in front of the table.
            self.foster(Child::Text(text.to_owned()));
            return;
        }
        self.reconstruct();
        let parent = *self.stack.last().expect("root");
        if let Some(Child::Text(last)) = self.arena[parent].children.last_mut() {
            last.push_str(text);
        } else {
            self.arena[parent]
                .children
                .push(Child::Text(text.to_owned()));
        }
    }

    fn foster(&mut self, child: Child) {
        let table_pos = (1..self.stack.len())
            .rev()
            .find(|&pos| self.arena[self.stack[pos]].tag == "table");
        let Some(table_pos) = table_pos else {
            return;
        };
        let table = self.stack[table_pos];
        let parent = self.stack[table_pos - 1];
        let at = self.arena[parent]
            .children
            .iter()
            .position(|c| matches!(c, Child::Node(n) if *n == table))
            .unwrap_or(self.arena[parent].children.len());
        self.arena[parent].children.insert(at, child);
    }

    fn close_p(&mut self) {
        self.close("p", &["button"]);
    }

    /// Pops table cells, rows and sections until the current node is one of `until`.
    fn clear_table_context(&mut self, until: &[&str]) {
        while self.stack.len() > 1 && !until.contains(&self.current_tag()) {
            if self.current_tag() == "table" {
                break;
            }
            self.stack.pop();
        }
    }

    fn in_table_scope(&self, tag: &str) -> bool {
        for pos in (1..self.stack.len()).rev() {
            let name = self.arena[self.stack[pos]].tag.as_str();
            if name == tag {
                return true;
            }
            if name == "table" {
                return false;
            }
        }
        false
    }

    fn close_cell(&mut self) {
        for cell in ["td", "th"] {
            if self.in_table_scope(cell) {
                self.close(cell, &[]);
                self.clear_active_to_marker();
            }
        }
    }

    fn clear_active_to_marker(&mut self) {
        while let Some(entry) = self.active.pop() {
            if entry.is_none() {
                break;
            }
        }
    }

    fn start(&mut self, tag: &str, attrs: Vec<(String, String)>, self_closing: bool) {
        match tag {
            "html" | "body" | "head" | "frameset" | "!doctype" => return,
            _ => {}
        }
        // Table structure.
        match tag {
            "caption" | "colgroup" | "col" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" => {
                if self.find_table().is_none() {
                    // Table parts outside a table are ignored; their content stays.
                    return;
                }
                self.table_part(tag, attrs);
                return;
            }
            "table" => {
                if TABLE_PARTS.contains(&self.current_tag()) {
                    // A table directly inside table structure ends the open table.
                    if let Some(pos) = self.find_table() {
                        self.pop_to(pos);
                    }
                }
            }
            _ => {
                if TABLE_PARTS.contains(&self.current_tag()) {
                    // Other content directly inside table structure is moved in front
                    // of the table, as text is.
                    if self.stack.len() < MAX_DEPTH {
                        let index = self.arena.len();
                        self.arena.push(Raw {
                            tag: tag.to_owned(),
                            attrs,
                            children: Vec::new(),
                        });
                        self.foster(Child::Node(index));
                        if !VOID.contains(&tag) && !self_closing {
                            self.stack.push(index);
                        }
                    }
                    return;
                }
            }
        }

        if CLOSES_P.contains(&tag) {
            self.close_p();
        }
        match tag {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if matches!(self.current_tag(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                    self.stack.pop();
                }
            }
            "li" => {
                self.close_list_item(&["li"]);
            }
            "dd" | "dt" => {
                self.close_list_item(&["dd", "dt"]);
            }
            "a" => {
                // An open anchor is closed by the next one.
                if let Some(at) = self
                    .active
                    .iter()
                    .rposition(|entry| matches!(entry, Some((name, _, _)) if name == "a"))
                {
                    let after_marker = self
                        .active
                        .iter()
                        .rposition(Option::is_none)
                        .is_none_or(|marker| marker < at);
                    if after_marker {
                        self.end("a");
                    }
                }
            }
            "option" | "optgroup" if self.current_tag() == "option" => {
                self.stack.pop();
            }
            _ => {}
        }

        self.reconstruct();
        if self.stack.len() >= MAX_DEPTH {
            // Too deep: keep the content, drop the element.
            return;
        }
        let index = self.push_element(tag, attrs.clone());
        if VOID.contains(&tag) || (self_closing && tag != "div" && tag != "span" && tag != "p") {
            // Self-closing syntax is only honoured where it cannot change structure.
            if VOID.contains(&tag) {
                return;
            }
        }
        self.stack.push(index);
        if FORMATTING.contains(&tag) {
            self.active.push(Some((tag.to_owned(), attrs, index)));
        }
    }

    fn close_list_item(&mut self, tags: &[&str]) {
        for pos in (1..self.stack.len()).rev() {
            let name = self.arena[self.stack[pos]].tag.as_str();
            if tags.contains(&name) {
                self.pop_to(pos);
                return;
            }
            // Special elements other than these stop the search.
            if matches!(
                name,
                "ul" | "ol" | "dl" | "table" | "td" | "th" | "blockquote" | "caption" | "center"
            ) {
                return;
            }
        }
    }

    fn find_table(&self) -> Option<usize> {
        // The nearest table that is not hidden behind a cell of an inner table.
        (1..self.stack.len())
            .rev()
            .find(|&pos| self.arena[self.stack[pos]].tag == "table")
    }

    fn table_part(&mut self, tag: &str, attrs: Vec<(String, String)>) {
        let table_pos = self.find_table().expect("checked by the caller");
        match tag {
            "caption" | "colgroup" => {
                self.close_cell();
                self.pop_to(table_pos + 1);
                let index = self.push_element(tag, attrs);
                self.stack.push(index);
                if tag == "caption" {
                    self.active.push(None);
                }
            }
            "col" => {
                self.close_cell();
                if self.current_tag() != "colgroup" {
                    self.pop_to(table_pos + 1);
                }
                self.push_element(tag, attrs);
            }
            "tbody" | "thead" | "tfoot" => {
                self.close_cell();
                self.pop_to(table_pos + 1);
                let index = self.push_element(tag, attrs);
                self.stack.push(index);
            }
            "tr" => {
                self.close_cell();
                self.clear_table_context(&["tbody", "thead", "tfoot"]);
                if self.current_tag() == "table" {
                    let index = self.push_element("tbody", Vec::new());
                    self.stack.push(index);
                }
                let index = self.push_element(tag, attrs);
                self.stack.push(index);
            }
            _ => {
                // td, th
                self.close_cell();
                self.clear_table_context(&["tr"]);
                if self.current_tag() != "tr" {
                    self.clear_table_context(&["tbody", "thead", "tfoot"]);
                    if self.current_tag() == "table" {
                        let index = self.push_element("tbody", Vec::new());
                        self.stack.push(index);
                    }
                    let index = self.push_element("tr", Vec::new());
                    self.stack.push(index);
                }
                let index = self.push_element(tag, attrs);
                self.stack.push(index);
                self.active.push(None);
            }
        }
    }

    fn end(&mut self, tag: &str) {
        match tag {
            "html" | "body" | "head" => {}
            "br" => self.start("br", Vec::new(), false),
            "p" => {
                if self.find_open("p", &["button"]).is_none() {
                    self.start("p", Vec::new(), false);
                }
                self.close_p();
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                // Any open heading is closed by any heading end tag.
                for pos in (1..self.stack.len()).rev() {
                    let name = self.arena[self.stack[pos]].tag.as_str();
                    if matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
                        self.pop_to(pos);
                        return;
                    }
                    if SCOPE.contains(&name) {
                        return;
                    }
                }
            }
            "td" | "th" | "caption" => {
                if self.in_table_scope(tag) {
                    self.close(tag, &[]);
                    self.clear_active_to_marker();
                }
            }
            "tr" | "tbody" | "thead" | "tfoot" | "table" | "colgroup" => {
                if self.in_table_scope(tag) {
                    // Cells inside take their formatting scope with them.
                    let pos = (1..self.stack.len())
                        .rev()
                        .find(|&pos| self.arena[self.stack[pos]].tag == tag)
                        .expect("in table scope");
                    for at in pos..self.stack.len() {
                        if matches!(
                            self.arena[self.stack[at]].tag.as_str(),
                            "td" | "th" | "caption"
                        ) {
                            self.clear_active_to_marker();
                        }
                    }
                    self.pop_to(pos);
                }
            }
            _ if FORMATTING.contains(&tag) => {
                let start = self
                    .active
                    .iter()
                    .rposition(Option::is_none)
                    .map_or(0, |marker| marker + 1);
                let found = (start..self.active.len())
                    .rev()
                    .find(|&i| matches!(&self.active[i], Some((name, _, _)) if name == tag));
                let Some(at) = found else {
                    return;
                };
                let (_, _, index) = self.active.remove(at).expect("not a marker");
                if let Some(pos) = self.stack.iter().position(|&open| open == index) {
                    // Only inline content above it is closed with it; a block that
                    // was opened inside keeps going without the formatting.
                    let blocked = self.stack[pos + 1..].iter().any(|&open| {
                        let name = self.arena[open].tag.as_str();
                        CLOSES_P.contains(&name) || SCOPE.contains(&name)
                    });
                    if !blocked {
                        self.pop_to(pos);
                    }
                }
            }
            _ => {
                self.close(tag, &[]);
            }
        }
    }

    fn finish(self) -> Vec<Node> {
        fn build(arena: &mut [Raw], index: usize) -> Vec<Node> {
            let children = std::mem::take(&mut arena[index].children);
            children
                .into_iter()
                .map(|child| match child {
                    Child::Text(text) => Node::Text(text),
                    Child::Node(n) => {
                        let nodes = build(arena, n);
                        Node::Element(Element {
                            tag: std::mem::take(&mut arena[n].tag),
                            attrs: std::mem::take(&mut arena[n].attrs),
                            children: nodes,
                        })
                    }
                })
                .collect()
        }
        let mut arena = self.arena;
        build(&mut arena, 0)
    }
}

/// Parses an HTML fragment. Never fails.
pub fn parse(input: &str) -> Vec<Node> {
    let mut builder = Builder {
        arena: vec![Raw {
            tag: String::new(),
            attrs: Vec::new(),
            children: Vec::new(),
        }],
        stack: vec![0],
        active: Vec::new(),
    };
    let bytes = input.as_bytes();
    let mut pos = 0;
    let mut text_start = 0;
    while pos < bytes.len() {
        if bytes[pos] != b'<' {
            pos += 1;
            continue;
        }
        let next = bytes.get(pos + 1).copied().unwrap_or(0);
        let is_tag = next.is_ascii_alphabetic()
            || next == b'!'
            || next == b'?'
            || (next == b'/'
                && bytes
                    .get(pos + 2)
                    .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'>'));
        if !is_tag {
            // A lone '<' is text.
            pos += 1;
            continue;
        }
        builder.text(&decode_entities(&input[text_start..pos], false));
        if next == b'!' || next == b'?' {
            // Comment, doctype or processing instruction: skipped.
            let end = if input[pos..].starts_with("<!--") {
                input[pos + 4..]
                    .find("-->")
                    .map_or(bytes.len(), |at| pos + 4 + at + 3)
            } else {
                input[pos..]
                    .find('>')
                    .map_or(bytes.len(), |at| pos + at + 1)
            };
            pos = end;
            text_start = pos;
            continue;
        }
        let (tag, attrs, closing, self_closing, end) = parse_tag(input, pos);
        pos = end;
        text_start = pos;
        if tag.is_empty() {
            continue;
        }
        if closing {
            builder.end(&tag);
            continue;
        }
        if DROPPED.contains(&tag.as_str()) {
            // Skip to the matching end tag; the content is not label text.
            let lower_rest = input[pos..].to_ascii_lowercase();
            let close = format!("</{tag}");
            pos = match lower_rest.find(&close) {
                Some(at) => {
                    let after = pos + at;
                    input[after..]
                        .find('>')
                        .map_or(bytes.len(), |gt| after + gt + 1)
                }
                None => bytes.len(),
            };
            text_start = pos;
            // Keep a marker element so callers can report what was dropped.
            builder.start_dropped(&tag);
            continue;
        }
        builder.start(&tag, attrs, self_closing);
    }
    builder.text(&decode_entities(&input[text_start..], false));
    builder.finish()
}

impl Builder {
    fn start_dropped(&mut self, tag: &str) {
        if TABLE_PARTS.contains(&self.current_tag()) {
            return;
        }
        self.push_element(tag, Vec::new());
    }
}

/// Parses the tag starting at `start` (a '<'). Returns the lower-case name, the
/// attributes, whether it is an end tag, whether it is self-closing, and the offset
/// after the tag.
fn parse_tag(input: &str, start: usize) -> (String, Vec<(String, String)>, bool, bool, usize) {
    let bytes = input.as_bytes();
    let mut pos = start + 1;
    let closing = bytes.get(pos) == Some(&b'/');
    if closing {
        pos += 1;
    }
    let name_start = pos;
    while pos < bytes.len()
        && !bytes[pos].is_ascii_whitespace()
        && bytes[pos] != b'>'
        && bytes[pos] != b'/'
    {
        pos += 1;
    }
    let tag = input[name_start..pos].to_ascii_lowercase();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut self_closing = false;
    loop {
        while pos < bytes.len() && (bytes[pos].is_ascii_whitespace() || bytes[pos] == b'/') {
            self_closing = bytes[pos] == b'/';
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        if bytes[pos] == b'>' {
            pos += 1;
            break;
        }
        self_closing = false;
        let key_start = pos;
        // An attribute name may start with '='.
        if bytes[pos] == b'=' {
            pos += 1;
        }
        while pos < bytes.len()
            && !bytes[pos].is_ascii_whitespace()
            && !matches!(bytes[pos], b'=' | b'>' | b'/')
        {
            pos += 1;
        }
        let key = input[key_start..pos].to_ascii_lowercase();
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let mut value = String::new();
        if pos < bytes.len() && bytes[pos] == b'=' {
            pos += 1;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < bytes.len() && (bytes[pos] == b'"' || bytes[pos] == b'\'') {
                let quote = bytes[pos];
                pos += 1;
                let value_start = pos;
                while pos < bytes.len() && bytes[pos] != quote {
                    pos += 1;
                }
                value = decode_entities(&input[value_start..pos], true);
                pos = (pos + 1).min(bytes.len());
            } else {
                let value_start = pos;
                while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() && bytes[pos] != b'>' {
                    pos += 1;
                }
                value = decode_entities(&input[value_start..pos], true);
            }
        }
        if !key.is_empty() && !attrs.iter().any(|(existing, _)| *existing == key) {
            attrs.push((key, value));
        }
    }
    (tag, attrs, closing, self_closing, pos)
}

/// Named character references that labels use. Those in the first group are also
/// recognised without the closing semicolon, as HTML requires.
const LEGACY_ENTITIES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("nbsp", "\u{a0}"),
    ("copy", "\u{a9}"),
    ("reg", "\u{ae}"),
    ("deg", "\u{b0}"),
    ("plusmn", "\u{b1}"),
    ("sup1", "\u{b9}"),
    ("sup2", "\u{b2}"),
    ("sup3", "\u{b3}"),
    ("micro", "\u{b5}"),
    ("para", "\u{b6}"),
    ("middot", "\u{b7}"),
    ("frac14", "\u{bc}"),
    ("frac12", "\u{bd}"),
    ("frac34", "\u{be}"),
    ("iquest", "\u{bf}"),
    ("iexcl", "\u{a1}"),
    ("cent", "\u{a2}"),
    ("pound", "\u{a3}"),
    ("curren", "\u{a4}"),
    ("yen", "\u{a5}"),
    ("brvbar", "\u{a6}"),
    ("sect", "\u{a7}"),
    ("uml", "\u{a8}"),
    ("ordf", "\u{aa}"),
    ("laquo", "\u{ab}"),
    ("not", "\u{ac}"),
    ("shy", "\u{ad}"),
    ("macr", "\u{af}"),
    ("acute", "\u{b4}"),
    ("cedil", "\u{b8}"),
    ("ordm", "\u{ba}"),
    ("raquo", "\u{bb}"),
    ("times", "\u{d7}"),
    ("divide", "\u{f7}"),
    ("szlig", "\u{df}"),
    ("Agrave", "\u{c0}"),
    ("Aacute", "\u{c1}"),
    ("Acirc", "\u{c2}"),
    ("Atilde", "\u{c3}"),
    ("Auml", "\u{c4}"),
    ("Aring", "\u{c5}"),
    ("AElig", "\u{c6}"),
    ("Ccedil", "\u{c7}"),
    ("Egrave", "\u{c8}"),
    ("Eacute", "\u{c9}"),
    ("Ecirc", "\u{ca}"),
    ("Euml", "\u{cb}"),
    ("Igrave", "\u{cc}"),
    ("Iacute", "\u{cd}"),
    ("Icirc", "\u{ce}"),
    ("Iuml", "\u{cf}"),
    ("ETH", "\u{d0}"),
    ("Ntilde", "\u{d1}"),
    ("Ograve", "\u{d2}"),
    ("Oacute", "\u{d3}"),
    ("Ocirc", "\u{d4}"),
    ("Otilde", "\u{d5}"),
    ("Ouml", "\u{d6}"),
    ("Oslash", "\u{d8}"),
    ("Ugrave", "\u{d9}"),
    ("Uacute", "\u{da}"),
    ("Ucirc", "\u{db}"),
    ("Uuml", "\u{dc}"),
    ("Yacute", "\u{dd}"),
    ("THORN", "\u{de}"),
    ("agrave", "\u{e0}"),
    ("aacute", "\u{e1}"),
    ("acirc", "\u{e2}"),
    ("atilde", "\u{e3}"),
    ("auml", "\u{e4}"),
    ("aring", "\u{e5}"),
    ("aelig", "\u{e6}"),
    ("ccedil", "\u{e7}"),
    ("egrave", "\u{e8}"),
    ("eacute", "\u{e9}"),
    ("ecirc", "\u{ea}"),
    ("euml", "\u{eb}"),
    ("igrave", "\u{ec}"),
    ("iacute", "\u{ed}"),
    ("icirc", "\u{ee}"),
    ("iuml", "\u{ef}"),
    ("eth", "\u{f0}"),
    ("ntilde", "\u{f1}"),
    ("ograve", "\u{f2}"),
    ("oacute", "\u{f3}"),
    ("ocirc", "\u{f4}"),
    ("otilde", "\u{f5}"),
    ("ouml", "\u{f6}"),
    ("oslash", "\u{f8}"),
    ("ugrave", "\u{f9}"),
    ("uacute", "\u{fa}"),
    ("ucirc", "\u{fb}"),
    ("uuml", "\u{fc}"),
    ("yacute", "\u{fd}"),
    ("thorn", "\u{fe}"),
    ("yuml", "\u{ff}"),
];
const ENTITIES: &[(&str, &str)] = &[
    ("apos", "'"),
    ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"),
    ("thinsp", "\u{2009}"),
    ("zwnj", "\u{200c}"),
    ("zwj", "\u{200d}"),
    ("lrm", "\u{200e}"),
    ("rlm", "\u{200f}"),
    ("ndash", "\u{2013}"),
    ("mdash", "\u{2014}"),
    ("lsquo", "\u{2018}"),
    ("rsquo", "\u{2019}"),
    ("sbquo", "\u{201a}"),
    ("ldquo", "\u{201c}"),
    ("rdquo", "\u{201d}"),
    ("bdquo", "\u{201e}"),
    ("dagger", "\u{2020}"),
    ("Dagger", "\u{2021}"),
    ("bull", "\u{2022}"),
    ("hellip", "\u{2026}"),
    ("permil", "\u{2030}"),
    ("prime", "\u{2032}"),
    ("Prime", "\u{2033}"),
    ("lsaquo", "\u{2039}"),
    ("rsaquo", "\u{203a}"),
    ("oline", "\u{203e}"),
    ("frasl", "\u{2044}"),
    ("euro", "\u{20ac}"),
    ("trade", "\u{2122}"),
    ("larr", "\u{2190}"),
    ("uarr", "\u{2191}"),
    ("rarr", "\u{2192}"),
    ("darr", "\u{2193}"),
    ("harr", "\u{2194}"),
    ("crarr", "\u{21b5}"),
    ("lArr", "\u{21d0}"),
    ("uArr", "\u{21d1}"),
    ("rArr", "\u{21d2}"),
    ("dArr", "\u{21d3}"),
    ("hArr", "\u{21d4}"),
    ("forall", "\u{2200}"),
    ("part", "\u{2202}"),
    ("exist", "\u{2203}"),
    ("empty", "\u{2205}"),
    ("nabla", "\u{2207}"),
    ("isin", "\u{2208}"),
    ("notin", "\u{2209}"),
    ("ni", "\u{220b}"),
    ("prod", "\u{220f}"),
    ("sum", "\u{2211}"),
    ("minus", "\u{2212}"),
    ("lowast", "\u{2217}"),
    ("radic", "\u{221a}"),
    ("prop", "\u{221d}"),
    ("infin", "\u{221e}"),
    ("ang", "\u{2220}"),
    ("and", "\u{2227}"),
    ("or", "\u{2228}"),
    ("cap", "\u{2229}"),
    ("cup", "\u{222a}"),
    ("int", "\u{222b}"),
    ("there4", "\u{2234}"),
    ("sim", "\u{223c}"),
    ("cong", "\u{2245}"),
    ("asymp", "\u{2248}"),
    ("ne", "\u{2260}"),
    ("equiv", "\u{2261}"),
    ("le", "\u{2264}"),
    ("ge", "\u{2265}"),
    ("sub", "\u{2282}"),
    ("sup", "\u{2283}"),
    ("nsub", "\u{2284}"),
    ("sube", "\u{2286}"),
    ("supe", "\u{2287}"),
    ("oplus", "\u{2295}"),
    ("otimes", "\u{2297}"),
    ("perp", "\u{22a5}"),
    ("sdot", "\u{22c5}"),
    ("lceil", "\u{2308}"),
    ("rceil", "\u{2309}"),
    ("lfloor", "\u{230a}"),
    ("rfloor", "\u{230b}"),
    ("lang", "\u{27e8}"),
    ("rang", "\u{27e9}"),
    ("loz", "\u{25ca}"),
    ("spades", "\u{2660}"),
    ("clubs", "\u{2663}"),
    ("hearts", "\u{2665}"),
    ("diams", "\u{2666}"),
    ("check", "\u{2713}"),
    ("cross", "\u{2717}"),
    ("star", "\u{2606}"),
    ("starf", "\u{2605}"),
    ("OElig", "\u{152}"),
    ("oelig", "\u{153}"),
    ("Scaron", "\u{160}"),
    ("scaron", "\u{161}"),
    ("Yuml", "\u{178}"),
    ("fnof", "\u{192}"),
    ("circ", "\u{2c6}"),
    ("tilde", "\u{2dc}"),
    ("Tab", "\t"),
    ("NewLine", "\n"),
    ("lbrace", "{"),
    ("rbrace", "}"),
    ("lbrack", "["),
    ("rbrack", "]"),
    ("lpar", "("),
    ("rpar", ")"),
    ("num", "#"),
    ("dollar", "$"),
    ("percnt", "%"),
    ("ast", "*"),
    ("plus", "+"),
    ("comma", ","),
    ("period", "."),
    ("sol", "/"),
    ("colon", ":"),
    ("semi", ";"),
    ("equals", "="),
    ("quest", "?"),
    ("commat", "@"),
    ("bsol", "\\"),
    ("Hat", "^"),
    ("lowbar", "_"),
    ("grave", "`"),
    ("vert", "|"),
    ("excl", "!"),
    ("hyphen", "\u{2010}"),
    ("dash", "\u{2010}"),
    ("Alpha", "\u{391}"),
    ("Beta", "\u{392}"),
    ("Gamma", "\u{393}"),
    ("Delta", "\u{394}"),
    ("Epsilon", "\u{395}"),
    ("Zeta", "\u{396}"),
    ("Eta", "\u{397}"),
    ("Theta", "\u{398}"),
    ("Iota", "\u{399}"),
    ("Kappa", "\u{39a}"),
    ("Lambda", "\u{39b}"),
    ("Mu", "\u{39c}"),
    ("Nu", "\u{39d}"),
    ("Xi", "\u{39e}"),
    ("Omicron", "\u{39f}"),
    ("Pi", "\u{3a0}"),
    ("Rho", "\u{3a1}"),
    ("Sigma", "\u{3a3}"),
    ("Tau", "\u{3a4}"),
    ("Upsilon", "\u{3a5}"),
    ("Phi", "\u{3a6}"),
    ("Chi", "\u{3a7}"),
    ("Psi", "\u{3a8}"),
    ("Omega", "\u{3a9}"),
    ("alpha", "\u{3b1}"),
    ("beta", "\u{3b2}"),
    ("gamma", "\u{3b3}"),
    ("delta", "\u{3b4}"),
    ("epsilon", "\u{3b5}"),
    ("zeta", "\u{3b6}"),
    ("eta", "\u{3b7}"),
    ("theta", "\u{3b8}"),
    ("iota", "\u{3b9}"),
    ("kappa", "\u{3ba}"),
    ("lambda", "\u{3bb}"),
    ("mu", "\u{3bc}"),
    ("nu", "\u{3bd}"),
    ("xi", "\u{3be}"),
    ("omicron", "\u{3bf}"),
    ("pi", "\u{3c0}"),
    ("rho", "\u{3c1}"),
    ("sigmaf", "\u{3c2}"),
    ("sigma", "\u{3c3}"),
    ("tau", "\u{3c4}"),
    ("upsilon", "\u{3c5}"),
    ("phi", "\u{3c6}"),
    ("chi", "\u{3c7}"),
    ("psi", "\u{3c8}"),
    ("omega", "\u{3c9}"),
    ("thetasym", "\u{3d1}"),
    ("piv", "\u{3d6}"),
];

/// Windows-1252 code points for the numeric references 0x80 to 0x9F.
const C1_MAP: [u32; 32] = [
    0x20ac, 0x81, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039,
    0x152, 0x8d, 0x17d, 0x8f, 0x90, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc,
    0x2122, 0x161, 0x203a, 0x153, 0x9d, 0x17e, 0x178,
];

/// Replaces character references. In attribute values a legacy reference without a
/// semicolon is left alone when a letter, digit or '=' follows it.
pub fn decode_entities(s: &str, in_attribute: bool) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        match decode_one(tail, in_attribute) {
            Some((text, consumed)) => {
                out.push_str(&text);
                rest = &tail[consumed..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn decode_one(tail: &str, in_attribute: bool) -> Option<(String, usize)> {
    let bytes = tail.as_bytes();
    if bytes.get(1) == Some(&b'#') {
        let hex = matches!(bytes.get(2), Some(b'x' | b'X'));
        let digits_start = if hex { 3 } else { 2 };
        let mut end = digits_start;
        while end < bytes.len()
            && end - digits_start < 8
            && (if hex {
                bytes[end].is_ascii_hexdigit()
            } else {
                bytes[end].is_ascii_digit()
            })
        {
            end += 1;
        }
        if end == digits_start {
            return None;
        }
        let code = u32::from_str_radix(&tail[digits_start..end], if hex { 16 } else { 10 }).ok()?;
        let code = match code {
            0 => 0xfffd,
            0x80..=0x9f => C1_MAP[(code - 0x80) as usize],
            _ => code,
        };
        let ch = char::from_u32(code).unwrap_or('\u{fffd}');
        let consumed = if bytes.get(end) == Some(&b';') {
            end + 1
        } else {
            end
        };
        return Some((ch.to_string(), consumed));
    }
    let mut end = 1;
    while end < bytes.len() && end <= 32 && bytes[end].is_ascii_alphanumeric() {
        end += 1;
    }
    let name = &tail[1..end];
    if bytes.get(end) == Some(&b';') {
        if let Some((_, text)) = LEGACY_ENTITIES
            .iter()
            .chain(ENTITIES)
            .find(|(key, _)| *key == name)
        {
            return Some(((*text).to_owned(), end + 1));
        }
    }
    // Longest legacy name that prefixes the text, without a semicolon.
    let mut best: Option<(&str, &str)> = None;
    for (key, text) in LEGACY_ENTITIES {
        if name.starts_with(key) && best.is_none_or(|(k, _)| key.len() > k.len()) {
            best = Some((key, text));
        }
    }
    let (key, text) = best?;
    let after = bytes.get(1 + key.len()).copied();
    if after == Some(b';') {
        return Some((text.to_owned(), key.len() + 2));
    }
    if in_attribute && after.is_some_and(|c| c.is_ascii_alphanumeric() || c == b'=') {
        return None;
    }
    Some((text.to_owned(), key.len() + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serialises a tree compactly for assertions.
    fn dump(nodes: &[Node]) -> String {
        let mut out = String::new();
        for node in nodes {
            match node {
                Node::Text(text) => out.push_str(text),
                Node::Element(e) => {
                    out.push('<');
                    out.push_str(&e.tag);
                    for (key, value) in &e.attrs {
                        out.push_str(&format!(" {key}={value:?}"));
                    }
                    out.push('>');
                    out.push_str(&dump(&e.children));
                    if !VOID.contains(&e.tag.as_str()) {
                        out.push_str(&format!("</{}>", e.tag));
                    }
                }
            }
        }
        out
    }

    fn round(input: &str) -> String {
        dump(&parse(input))
    }

    #[test]
    fn plain_and_entities() {
        assert_eq!(
            round("a &amp; b &lt;c&gt; &#65;&#x42; &nbsp;"),
            "a & b <c> AB \u{a0}"
        );
        assert_eq!(round("1 < 2 & 3"), "1 < 2 & 3");
        assert_eq!(
            round("&bogus; &amp &copy2 &#128;"),
            "&bogus; & \u{a9}2 \u{20ac}"
        );
        assert_eq!(round("x &rarr; y &alpha;"), "x \u{2192} y \u{3b1}");
    }

    #[test]
    fn attributes() {
        assert_eq!(
            round("<font color=red SIZE='4' face=\"A B\" x>t</font>"),
            "<font color=\"red\" size=\"4\" face=\"A B\" x=\"\">t</font>"
        );
        assert_eq!(
            round("<a href=\"?a=1&amp;b=2&copy=3\">t</a>"),
            "<a href=\"?a=1&b=2&copy=3\">t</a>"
        );
        assert_eq!(round("<br/>x<hr />"), "<br>x<hr>");
    }

    #[test]
    fn unclosed_and_misnested() {
        assert_eq!(round("<b>a<i>b</b>c</i>d"), "<b>a<i>b</i></b><i>c</i>d");
        assert_eq!(round("<p>a<p>b"), "<p>a</p><p>b</p>");
        assert_eq!(round("<div><b>x</div>y"), "<div><b>x</b></div><b>y</b>");
        assert_eq!(
            round("<ul><li>a<li>b</ul>"),
            "<ul><li>a</li><li>b</li></ul>"
        );
        assert_eq!(round("a</div>b</span>c"), "abc");
        assert_eq!(round("<p>a<div>b</div>c"), "<p>a</p><div>b</div>c");
        assert_eq!(round("x</p>y"), "x<p></p>y");
        assert_eq!(round("x</br>y"), "x<br>y");
    }

    #[test]
    fn tables() {
        assert_eq!(
            round("<table><tr><td>a<td>b<tr><th>c</table>d"),
            "<table><tbody><tr><td>a</td><td>b</td></tr><tr><th>c</th></tr></tbody></table>d"
        );
        assert_eq!(
            round("<table><td>a</td></table>"),
            "<table><tbody><tr><td>a</td></tr></tbody></table>"
        );
        assert_eq!(
            round("<table>x<tr><td>a</td></tr></table>"),
            "x<table><tbody><tr><td>a</td></tr></tbody></table>"
        );
        assert_eq!(round("<td>a</td>"), "a");
        assert_eq!(
            round("<table><tr><td><b>a</td><td>b</td></tr></table>"),
            "<table><tbody><tr><td><b>a</b></td><td>b</td></tr></tbody></table>"
        );
    }

    #[test]
    fn comments_and_dropped() {
        assert_eq!(round("a<!-- x > y -->b<!doctype html>c"), "abc");
        assert_eq!(
            round("a<script>if (a<b) {}</script>b"),
            "a<script></script>b"
        );
        assert_eq!(round("a<style>p{}</style>b<!--"), "a<style></style>b");
    }

    #[test]
    fn never_panics_on_garbage() {
        for input in [
            "<",
            "<<<",
            "</",
            "<a",
            "<a b",
            "<a b=",
            "<a b='",
            "&",
            "&#",
            "&#x",
            "<!--",
            "<table><table><tr><td></table></b></i>",
            "</table></td></tr>",
            "<b><b><b><b></i></b>",
            "\u{0}<\u{0}>",
        ] {
            let _ = parse(input);
        }
        let deep = "<div>".repeat(5000) + "x";
        let _ = parse(&deep);
        let deep = "<b>".repeat(5000) + "x";
        let _ = parse(&deep);
    }
}
