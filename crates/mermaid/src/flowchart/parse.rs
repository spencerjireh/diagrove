//! The flowchart parser (06, "Structure: flowchart"), written by hand. The contract
//! says what the structure is: membership of subgraphs, their ids and titles, link
//! ends and lengths follow its wording. Where it is silent, the text is read as
//! upstream Mermaid 13.0.0's lexer reads it, character by character with the same
//! precedence (a link before an id, a keyword before an id, the closing bracket by
//! what follows it); no grammar or code is taken from upstream. It stops at the first
//! thing that is wrong.

use std::collections::{HashMap, HashSet};

use super::text::{decode, entity_end, has_icon, unquote};
use crate::source::Source;
use crate::structure::{
    Direction, Edge, EdgeEnd, EdgeLine, Error, Flowchart, Node, NodeShape, Styles, Subgraph,
};

/// More edges than this is refused: `a & b & ... --> c & d & ...` multiplies, so a
/// short source can ask for any number.
const MAX_EDGES: usize = 500_000;

struct Vertex {
    id: String,
    label: String,
    shape: NodeShape,
    classes: Vec<String>,
    styles: Vec<String>,
}

struct Sub {
    id: String,
    title: String,
    direction: Option<Direction>,
    /// The nodes first seen inside it and the subgraphs opened directly inside it,
    /// in source order.
    nodes: Vec<usize>,
    inner: Vec<String>,
    /// The place of its `subgraph` keyword among all of them.
    order: usize,
}

struct Frame {
    id: String,
    title: String,
    direction: Option<Direction>,
    nodes: Vec<usize>,
    inner: Vec<String>,
    line: usize,
    order: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stroke {
    Normal,
    Thick,
    Dotted,
    Invisible,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    Open,
    Point,
    Cross,
    Circle,
}

struct Link {
    stroke: Stroke,
    head: Head,
    tail: Head,
    length: u32,
    label: Option<String>,
}

enum LinkToken {
    /// A whole link: where it ends (after its blanks) and its text.
    Whole(usize, (usize, usize)),
    /// The start of a link with text inside (`--`, `==`, `-.`).
    Start(usize, (usize, usize), Stroke),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Closer {
    Square,
    Stadium,
    Subroutine,
    Paren,
    Cylinder,
    DoubleCircle,
    Pipe,
    Brace,
}

impl Closer {
    fn text(self) -> &'static str {
        match self {
            Closer::Square => "]",
            Closer::Stadium => "])",
            Closer::Subroutine => "]]",
            Closer::Paren => ")",
            Closer::Cylinder => ")]",
            Closer::DoubleCircle => ")))",
            Closer::Pipe => "|",
            Closer::Brace => "}",
        }
    }
}

struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    /// Where every source line starts in `s`, with its number.
    starts: Vec<(usize, usize)>,
    pos: usize,
    nodes: Vec<Vertex>,
    node_at: HashMap<String, usize>,
    edges: Vec<Edge>,
    edge_styles: Vec<Option<Vec<String>>>,
    default_link: Option<Vec<String>>,
    classes: Vec<(String, Vec<String>)>,
    class_at: HashMap<String, usize>,
    subs: Vec<Sub>,
    sub_at: HashMap<String, usize>,
    /// Every subgraph id that has its place: where its first keyword stood.
    placed: HashSet<String>,
    /// How many subgraphs got a made-up id.
    generated: usize,
    /// A line without a `direction` statement: where it ends.
    plain_until: usize,
    frames: Vec<Frame>,
    opened: usize,
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\r'
}

fn is_space(c: u8) -> bool {
    is_blank(c) || c == b'\n' || c == 0x0b || c == 0x0c
}

/// The characters upstream's ids are made of, besides `-` (which depends on what
/// follows) and letters outside ASCII.
fn is_id_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || b"!\"#$%&'*+.`?\\_/".contains(&c)
}

pub(super) fn parse(src: &Source<'_>) -> Result<Flowchart, Error> {
    // One text: what follows the header keyword, then the lines.
    let header = src.header.1.trim_start();
    let keyword = if header.starts_with("flowchart") {
        "flowchart"
    } else {
        "graph"
    };
    let rest = header.get(keyword.len()..).unwrap_or("");
    let mut text = String::with_capacity(
        rest.len() + 1 + src.lines.iter().map(|l| l.1.len() + 1).sum::<usize>(),
    );
    let mut starts = vec![(0, src.header.0)];
    text.push_str(rest);
    text.push('\n');
    for &(line, raw) in &src.lines {
        starts.push((text.len(), line));
        text.push_str(raw);
        text.push('\n');
    }
    let mut p = Parser {
        s: &text,
        b: text.as_bytes(),
        starts,
        pos: 0,
        nodes: Vec::new(),
        node_at: HashMap::new(),
        edges: Vec::new(),
        edge_styles: Vec::new(),
        default_link: None,
        classes: Vec::new(),
        class_at: HashMap::new(),
        subs: Vec::new(),
        sub_at: HashMap::new(),
        placed: HashSet::new(),
        generated: 0,
        plain_until: 0,
        frames: Vec::new(),
        opened: 0,
    };
    let direction = p.header()?;
    loop {
        p.skip_between();
        if p.pos >= p.b.len() {
            break;
        }
        p.statement()?;
    }
    if let Some(frame) = p.frames.last() {
        return Err(Error::parse(frame.line, "this subgraph has no `end`"));
    }
    Ok(p.finish(direction))
}

impl Parser<'_> {
    fn at(&self, pos: usize) -> u8 {
        self.b.get(pos).copied().unwrap_or(0)
    }

    fn line_of(&self, pos: usize) -> usize {
        let pos = pos.min(self.b.len().saturating_sub(1));
        let at = self.starts.partition_point(|s| s.0 <= pos);
        self.starts[at.saturating_sub(1)].1
    }

    fn fail<T>(&self, pos: usize, message: impl Into<String>) -> Result<T, Error> {
        Err(Error::parse(self.line_of(pos), message))
    }

    fn unsupported<T>(&self, pos: usize, message: impl Into<String>) -> Result<T, Error> {
        Err(Error::unsupported(self.line_of(pos), message))
    }

    /// What stands at `pos`, for a message.
    fn found(&self, pos: usize) -> String {
        match self.s.get(pos..).and_then(|t| t.chars().next()) {
            None => "the end of the text".to_owned(),
            Some('\n') => "the end of the line".to_owned(),
            Some(c) => format!("`{c}`"),
        }
    }

    fn starts_with(&self, pos: usize, word: &str) -> bool {
        self.b
            .get(pos..)
            .is_some_and(|t| t.starts_with(word.as_bytes()))
    }

    /// `word` at `pos` as a word of its own.
    fn keyword(&self, pos: usize, word: &str) -> bool {
        self.starts_with(pos, word) && !is_word(self.at(pos + word.len()))
    }

    fn skip_blanks(&self, mut pos: usize) -> usize {
        while is_blank(self.at(pos)) {
            pos += 1;
        }
        pos
    }

    fn skip_spaces(&self, mut pos: usize) -> usize {
        while is_space(self.at(pos)) {
            pos += 1;
        }
        pos
    }

    /// Whether a statement can end at `q`.
    fn ends(&self, q: usize) -> bool {
        q >= self.b.len() || self.at(q) == b'\n' || self.at(q) == b';' || self.starts_with(q, "%%")
    }

    fn line_end(&self, pos: usize) -> usize {
        self.b[pos.min(self.b.len())..]
            .iter()
            .position(|&c| c == b'\n')
            .map_or(self.b.len(), |n| pos + n)
    }

    /// Blanks, line breaks, `;` and comments between statements.
    fn skip_between(&mut self) {
        loop {
            let c = self.at(self.pos);
            if self.pos < self.b.len() && (is_space(c) || c == b';') {
                self.pos += 1;
            } else if self.starts_with(self.pos, "%%") {
                self.pos = self.line_end(self.pos);
            } else {
                break;
            }
        }
    }

    /// The end of a statement: blanks, then a line break, `;`, a comment or the end.
    fn separator(&mut self) -> Result<(), Error> {
        let p = self.skip_blanks(self.pos);
        if p >= self.b.len()
            || self.at(p) == b'\n'
            || self.at(p) == b';'
            || self.starts_with(p, "%%")
        {
            self.pos = p;
            return Ok(());
        }
        self.fail(
            p,
            format!(
                "expected a link, a line break or `;` here, found {}",
                self.found(p)
            ),
        )
    }

    // ---- the header -------------------------------------------------------------

    fn header(&mut self) -> Result<Direction, Error> {
        let end = self.line_end(0);
        let p = self.skip_blanks(0);
        if p == end {
            self.pos = end;
            return Ok(Direction::TB);
        }
        let word = |w: &str| self.keyword(p, w);
        let (direction, len) = if word("TB") || word("TD") {
            (Direction::TB, 2)
        } else if word("BT") {
            (Direction::BT, 2)
        } else if word("LR") {
            (Direction::LR, 2)
        } else if word("RL") {
            (Direction::RL, 2)
        } else if self.at(p) == b'>' {
            (Direction::LR, 1)
        } else if self.at(p) == b'<' {
            (Direction::RL, 1)
        } else if self.at(p) == b'^' {
            (Direction::BT, 1)
        } else if word("v") {
            (Direction::TB, 1)
        } else {
            let stop = self.b[p..end]
                .iter()
                .position(|&c| is_space(c))
                .map_or(end, |n| p + n);
            return self.fail(
                p,
                format!(
                    "unknown direction `{}`: use TB, TD, BT, LR or RL",
                    &self.s[p..stop]
                ),
            );
        };
        let after = self.skip_blanks(p + len);
        if self.at(after) == b';' {
            self.pos = after + 1;
        } else if after == end || self.starts_with(after, "%%") {
            self.pos = after;
        } else {
            return self.fail(
                after,
                format!(
                    "expected a line break or `;` after the direction, found {}",
                    self.found(after)
                ),
            );
        }
        Ok(direction)
    }

    // ---- statements -------------------------------------------------------------

    fn statement(&mut self) -> Result<(), Error> {
        let p = self.pos;
        if self.keyword(p, "end") {
            let Some(frame) = self.frames.pop() else {
                return self.fail(p, "`end` without an open subgraph");
            };
            self.close_subgraph(frame);
            self.pos = self.skip_spaces(p + 3);
            return Ok(());
        }
        if self.keyword(p, "subgraph") {
            return self.subgraph();
        }
        if self.keyword(p, "style") {
            return self.style();
        }
        if self.keyword(p, "linkStyle") {
            return self.link_style();
        }
        if self.keyword(p, "classDef") {
            return self.class_def();
        }
        if self.keyword(p, "class") {
            return self.class();
        }
        if self.starts_with(p, "click") && is_space(self.at(p + 5)) {
            // Read and ignored (06, "Source"), when it names something.
            let q = self.skip_blanks(p + 5);
            if self.ends(q) {
                return self.fail(p, "expected a node id after `click`");
            }
            self.pos = self.line_end(p);
            return Ok(());
        }
        if self.starts_with(p, "accTitle") || self.starts_with(p, "accDescr") {
            let q = self.skip_spaces(p + 8);
            if self.at(q) == b':' {
                self.pos = self.line_end(q);
                return Ok(());
            }
            if self.at(q) == b'{' && self.starts_with(p, "accDescr") {
                let Some(n) = self.b[q..].iter().position(|&c| c == b'}') else {
                    return self.fail(p, "the description is not closed: add `}`");
                };
                self.pos = q + n + 1;
                return Ok(());
            }
        }
        if let Some(direction) = self.direction_line(p) {
            if let Some(frame) = self.frames.last_mut() {
                frame.direction = Some(direction);
            }
            self.pos = self.line_end(p);
            return Ok(());
        }
        if self.starts_with(p, "@{") {
            return self.unsupported(p, "shape data `@{ ... }` is not supported yet");
        }
        self.chain()
    }

    /// A line that holds `direction` and then a direction is that statement, whatever
    /// stands before it on the line (upstream's lexer rule). The last one counts.
    fn direction_line(&mut self, p: usize) -> Option<Direction> {
        if p < self.plain_until {
            return None;
        }
        let end = self.line_end(p);
        let line = &self.s[p..end];
        let mut upto = line.len();
        while let Some(found) = line[..upto].rfind("direction") {
            let after = &line[found + 9..];
            let word = after.trim_start();
            if word.len() < after.len() {
                for (name, direction) in [
                    ("TB", Direction::TB),
                    ("BT", Direction::BT),
                    ("RL", Direction::RL),
                    ("LR", Direction::LR),
                    ("TD", Direction::TB),
                ] {
                    if word.starts_with(name) {
                        return Some(direction);
                    }
                }
            }
            upto = found;
        }
        // Nothing on the rest of this line: later statements on it need not look.
        self.plain_until = end;
        None
    }

    fn subgraph(&mut self) -> Result<(), Error> {
        let start = self.pos;
        let line = self.line_of(start);
        let mut p = self.skip_blanks(start + 8);
        let order = self.opened;
        self.opened += 1;
        if self.frames.len() >= super::draw::MAX_DEPTH {
            return self.unsupported(
                start,
                format!(
                    "subgraphs nested deeper than {} are not supported",
                    super::draw::MAX_DEPTH
                ),
            );
        }
        let mut id = None;
        let mut title = None;
        if !self.ends(p) {
            if p == start + 8 {
                return self.fail(
                    p,
                    format!("expected a space after `subgraph`, found {}", self.found(p)),
                );
            }
            let text = if self.at(p) == b'"' {
                let (inside, after) = self.string(p)?;
                p = self.skip_blanks(after);
                inside
            } else {
                let from = p;
                while !self.ends(p) && self.at(p) != b'[' {
                    if b"(){}|]\",<>=~^@".contains(&self.at(p)) {
                        return self.fail(
                            p,
                            format!("{} cannot stand in the name of a subgraph", self.found(p)),
                        );
                    }
                    p += 1;
                }
                self.s[from..p].to_owned()
            };
            if text.trim().is_empty() {
                return self.fail(p, "expected the name of the subgraph");
            }
            id = Some(text);
            if self.at(p) == b'[' {
                self.pos = p + 1;
                let raw = self.label(p)?;
                self.expect(Closer::Square, p)?;
                title = Some(self.shown(&raw, p)?);
                p = self.skip_blanks(self.pos);
            }
            if !self.ends(p) {
                return self.fail(
                    p,
                    format!(
                        "expected a line break after the subgraph's name, found {}",
                        self.found(p)
                    ),
                );
            }
        }
        self.pos = p;
        // A name with a blank in it is a title; the id is then made up, counting
        // the made-up ones.
        let given = id
            .as_deref()
            .map(str::trim)
            .filter(|t| title.is_some() || !t.contains(char::is_whitespace))
            .map(str::to_owned);
        let name = match given {
            Some(name) => name,
            None => {
                self.generated += 1;
                format!("subGraph{}", self.generated - 1)
            }
        };
        let title = match (title, &id) {
            (Some(t), _) => t.trim().to_owned(),
            (None, Some(text)) => decode(text.trim()),
            (None, None) => name.clone(),
        };
        // Its place is where its first keyword stands.
        if self.placed.insert(name.clone()) {
            if let Some(outer) = self.frames.last_mut() {
                outer.inner.push(name.clone());
            }
        }
        self.frames.push(Frame {
            id: name,
            title,
            direction: None,
            nodes: Vec::new(),
            inner: Vec::new(),
            line,
            order,
        });
        Ok(())
    }

    fn close_subgraph(&mut self, frame: Frame) {
        match self.sub_at.get(&frame.id) {
            // The same id again: one subgraph.
            Some(&at) => {
                let sub = &mut self.subs[at];
                sub.nodes.extend(frame.nodes);
                sub.inner.extend(frame.inner);
                if frame.direction.is_some() {
                    sub.direction = frame.direction;
                }
            }
            None => {
                self.sub_at.insert(frame.id.clone(), self.subs.len());
                self.subs.push(Sub {
                    id: frame.id,
                    title: frame.title,
                    direction: frame.direction,
                    nodes: frame.nodes,
                    inner: frame.inner,
                    order: frame.order,
                });
            }
        }
    }

    /// `a`, `a --> b`, `a & b -- text --> c --> d`.
    fn chain(&mut self) -> Result<(), Error> {
        let mut from = self.group()?;
        loop {
            let link_at = self.pos;
            let Some(link) = self.link()? else {
                break;
            };
            let to = self.group()?;
            self.add_links(&from, &to, &link, link_at)?;
            from = to;
        }
        self.separator()
    }

    /// One node, or several joined by ` & `.
    fn group(&mut self) -> Result<Vec<usize>, Error> {
        let mut out = vec![self.styled_vertex()?];
        loop {
            let p = self.skip_blanks(self.pos);
            if self.starts_with(p, "@{") {
                return self.unsupported(p, "shape data `@{ ... }` is not supported yet");
            }
            if p == self.pos || self.at(p) != b'&' {
                return Ok(out);
            }
            if !is_blank(self.at(p + 1)) {
                return self.fail(
                    p + 1,
                    format!("expected a space after `&`, found {}", self.found(p + 1)),
                );
            }
            self.pos = self.skip_blanks(p + 1);
            out.push(self.styled_vertex()?);
        }
    }

    fn styled_vertex(&mut self) -> Result<usize, Error> {
        let at = self.pos;
        let id = self.id("a node id")?;
        let node = self.vertex(&id);
        self.shape(node, at)?;
        if self.starts_with(self.pos, ":::") {
            self.pos += 3;
            let class = self.id("a class name")?;
            self.nodes[node].classes.push(class);
        }
        Ok(node)
    }

    /// The node `id`, made when it is new.
    fn vertex(&mut self, id: &str) -> usize {
        if let Some(&n) = self.node_at.get(id) {
            return n;
        }
        let n = self.nodes.len();
        self.node_at.insert(id.to_owned(), n);
        self.nodes.push(Vertex {
            id: id.to_owned(),
            label: id.to_owned(),
            shape: NodeShape::Rect,
            classes: Vec::new(),
            styles: Vec::new(),
        });
        // It belongs to the innermost subgraph open where it first appears.
        if let Some(frame) = self.frames.last_mut() {
            frame.nodes.push(n);
        }
        n
    }

    /// An id: a run of id characters with no blank in it. A keyword, a link, a
    /// bracket and `:::` end it.
    fn id(&mut self, what: &str) -> Result<String, Error> {
        let start = self.pos;
        // An edge id: a run up to an `@` that neither `{` nor a quote follows.
        {
            let mut q = start;
            while q < self.b.len() && !is_space(self.at(q)) && !b"\"[](){}|".contains(&self.at(q)) {
                if self.at(q) == b'@' && self.at(q + 1) != b'{' && self.at(q + 1) != b'"' {
                    return self.unsupported(q, "edge ids (`id@`) are not supported yet");
                }
                q += 1;
            }
        }
        let mut p = start;
        loop {
            let c = self.at(p);
            if p >= self.b.len() {
                break;
            }
            if c >= 0x80 {
                match self.s[p..].chars().next() {
                    Some(ch) if ch.is_alphabetic() => p += ch.len_utf8(),
                    _ => break,
                }
                continue;
            }
            if self.keyword_at(p) {
                break;
            }
            match c {
                b'0'..=b'9' => {
                    while self.at(p).is_ascii_digit() {
                        p += 1;
                    }
                }
                b'#' => {
                    if entity_end(self.b, p).is_some() {
                        return self.fail(
                            p,
                            "an entity code such as `#quot;` works only inside a label",
                        );
                    }
                    p += 1;
                }
                b':' => {
                    if self.starts_with(p, ":::") {
                        break;
                    }
                    p += 1;
                }
                b'&' | b',' | b'*' => p += 1,
                b'x' | b'o' | b'.' | b'-' => {
                    if self.link_token(p).is_some() {
                        break;
                    }
                    let q = self.node_string(p)?;
                    if q > p {
                        p = q;
                    } else if c == b'-' {
                        p += 1;
                    } else {
                        break;
                    }
                }
                b'v' if !is_word(self.at(p + 1)) => p += 1,
                b'\\' if self.at(p + 1) == b'|' => break,
                b'"' => break,
                _ => {
                    let q = self.node_string(p)?;
                    if q == p {
                        break;
                    }
                    p = q;
                }
            }
        }
        if p == start {
            let found = if self.keyword_at(start) {
                let end = (start..self.b.len())
                    .find(|&q| !is_word(self.at(q)) && self.at(q) != b'-')
                    .unwrap_or(self.b.len());
                format!("the keyword `{}`", &self.s[start..end])
            } else {
                self.found(start)
            };
            return self.fail(start, format!("expected {what}, found {found}"));
        }
        self.pos = p;
        Ok(self.s[start..p].to_owned())
    }

    /// A run of id characters from `p`: where it ends.
    fn node_string(&self, p: usize) -> Result<usize, Error> {
        let mut q = p;
        while q < self.b.len() {
            let c = self.at(q);
            if c == b'#' && entity_end(self.b, q).is_some() {
                return self.fail(
                    q,
                    "an entity code such as `#quot;` works only inside a label",
                );
            }
            let dash = c == b'-' && q + 1 < self.b.len() && !b">-.".contains(&self.at(q + 1));
            if !is_id_char(c) && !dash {
                break;
            }
            q += 1;
        }
        Ok(q)
    }

    /// A word that is never an id where an id may start.
    fn keyword_at(&self, p: usize) -> bool {
        const WORDS: [&str; 15] = [
            "end",
            "subgraph",
            "graph",
            "flowchart-elk",
            "flowchart",
            "swimlane-beta",
            "style",
            "linkStyle",
            "classDef",
            "class",
            "interpolate",
            "_self",
            "_blank",
            "_parent",
            "_top",
        ];
        if !matches!(
            self.at(p),
            b'e' | b's' | b'g' | b'f' | b'l' | b'c' | b'i' | b'_' | b'h'
        ) {
            return false;
        }
        WORDS.iter().any(|w| self.keyword(p, w))
            || ["click", "call", "href"]
                .iter()
                .any(|w| self.starts_with(p, w) && is_space(self.at(p + w.len())))
    }

    // ---- shapes and labels ------------------------------------------------------

    fn shape(&mut self, node: usize, id_at: usize) -> Result<(), Error> {
        let p = self.pos;
        let (c, d) = (self.at(p), self.at(p + 1));
        let (shape, raw) = match c {
            b'[' if d == b'|' => {
                return self.unsupported(p, "node properties `[|...|` are not supported yet");
            }
            b'[' if d == b'/' || d == b'\\' => {
                self.pos = p + 2;
                let (raw, closed_by_slash) = self.trap_label(p)?;
                let shape = match (d == b'/', closed_by_slash) {
                    (true, true) => NodeShape::LeanRight,
                    (true, false) => NodeShape::Trapezoid,
                    (false, false) => NodeShape::LeanLeft,
                    (false, true) => NodeShape::InvTrapezoid,
                };
                (shape, raw)
            }
            b'[' if d == b'[' => (
                NodeShape::Subroutine,
                self.bracketed(p, 2, &[Closer::Subroutine])?,
            ),
            b'[' if d == b'(' => (
                NodeShape::Cylinder,
                self.bracketed(p, 2, &[Closer::Cylinder])?,
            ),
            b'[' => (NodeShape::Rect, self.bracketed(p, 1, &[Closer::Square])?),
            b'(' if d == b'-' => {
                return self.unsupported(p, "the ellipse `(-text-)` is not supported yet");
            }
            b'(' if d == b'[' => (
                NodeShape::Stadium,
                self.bracketed(p, 2, &[Closer::Stadium])?,
            ),
            b'(' if d == b'(' && self.at(p + 2) == b'(' => (
                NodeShape::DoubleCircle,
                self.bracketed(p, 3, &[Closer::DoubleCircle])?,
            ),
            b'(' if d == b'(' => (
                NodeShape::Circle,
                self.bracketed(p, 2, &[Closer::Paren, Closer::Paren])?,
            ),
            b'(' => (NodeShape::Round, self.bracketed(p, 1, &[Closer::Paren])?),
            b'{' if d == b'{' => (
                NodeShape::Hexagon,
                self.bracketed(p, 2, &[Closer::Brace, Closer::Brace])?,
            ),
            b'{' => (NodeShape::Diamond, self.bracketed(p, 1, &[Closer::Brace])?),
            b'>' => (
                NodeShape::Asymmetric,
                self.bracketed(p, 1, &[Closer::Square])?,
            ),
            _ => return Ok(()),
        };
        let label = self.shown(&raw, id_at)?;
        self.nodes[node].label = label;
        self.nodes[node].shape = shape;
        Ok(())
    }

    /// An opener of `open` characters at `p`, the label, and the closers.
    fn bracketed(&mut self, p: usize, open: usize, closers: &[Closer]) -> Result<String, Error> {
        self.pos = p + open;
        let raw = self.label(p)?;
        for &closer in closers {
            self.expect(closer, p)?;
        }
        Ok(raw)
    }

    /// The closing bracket at the cursor, read as upstream's lexer reads it: by what
    /// follows it, not by what was opened.
    fn expect(&mut self, want: Closer, open: usize) -> Result<(), Error> {
        let p = self.pos;
        let (c, d) = (self.at(p), self.at(p + 1));
        let found = match c {
            b']' if d == b')' => Some(Closer::Stadium),
            b']' if d == b']' => Some(Closer::Subroutine),
            b']' => Some(Closer::Square),
            b')' if d == b']' => Some(Closer::Cylinder),
            b')' if d == b')' && self.at(p + 2) == b')' => Some(Closer::DoubleCircle),
            b')' => Some(Closer::Paren),
            b'|' => Some(Closer::Pipe),
            b'}' => Some(Closer::Brace),
            _ => None,
        };
        if found == Some(want) {
            self.pos = p + want.text().len();
            return Ok(());
        }
        if p >= self.b.len() {
            return self.fail(
                open,
                format!("this label is not closed: `{}` is missing", want.text()),
            );
        }
        let what = match found {
            Some(f) => format!("`{}`", f.text()),
            None => self.found(p),
        };
        let hint = if matches!(c, b'(' | b'[' | b'{' | b'"') {
            ": quote the label to use brackets or quotes in it, as in `a[\"text (more)\"]`"
        } else {
            ""
        };
        self.fail(
            p,
            format!(
                "expected `{}` to close the label, found {what}{hint}",
                want.text()
            ),
        )
    }

    /// A quoted string at `p`: what is inside, and where it ends.
    fn string(&self, p: usize) -> Result<(String, usize), Error> {
        if self.at(p + 1) == b'`' {
            return self.unsupported(p, "Markdown strings (\"`text`\") are not supported yet");
        }
        match self.closing_quote(p + 1) {
            Some(q) => Ok((self.s[p + 1..q].to_owned(), q + 1)),
            None => self.fail(p, "this string is not closed: `\"` is missing"),
        }
    }

    /// The next quote from `from` that is one: `="..."` in a tag is not. Outside a
    /// tag a quote after `=` is one, as upstream reads it (`"a="` is the text `a=`).
    fn closing_quote(&self, from: usize) -> Option<usize> {
        let mut q = from;
        while q < self.b.len() {
            if self.b[q] == b'"' {
                // In a tag: a `<` stands before the quote with no `>` after it.
                let in_tag = self.b[from..q]
                    .iter()
                    .rev()
                    .find(|c| matches!(c, b'<' | b'>'))
                    .is_some_and(|&c| c == b'<');
                if q > from && self.b[q - 1] == b'=' && in_tag {
                    q += 1;
                    while q < self.b.len() && self.b[q] != b'"' {
                        q += 1;
                    }
                } else {
                    return Some(q);
                }
            }
            q += 1;
        }
        None
    }

    /// The text of a label, from the cursor to the bracket that ends it: a string,
    /// text, or a string and then text. Opened at `open`.
    fn label(&mut self, open: usize) -> Result<String, Error> {
        let start = self.pos;
        let mut p = start;
        if self.at(p) == b'"' {
            let (_, after) = self.string(p)?;
            p = after;
        } else {
            // Upstream reads `~~~` at the start of a label as a link.
            let q = self.skip_spaces(p);
            if self.starts_with(q, "~~~") {
                return self.fail(q, "a label cannot start with `~~~`: quote it");
            }
        }
        loop {
            if p >= self.b.len() {
                return self.fail(open, "this label is not closed");
            }
            let c = self.b[p];
            if b"[](){}|".contains(&c) {
                break;
            }
            if c == b'"' {
                if p > start && self.b[p - 1] == b'=' {
                    match self.closing_quote(p + 1) {
                        Some(q) => {
                            p = q + 1;
                            continue;
                        }
                        None => return self.fail(p, "this string is not closed: `\"` is missing"),
                    }
                }
                return self.fail(
                    p,
                    "a quote inside a label: quote the whole label and write a quote as `#quot;`",
                );
            }
            p += 1;
        }
        if p == start {
            return self.fail(
                p,
                format!("expected the text of the label, found {}", self.found(p)),
            );
        }
        self.pos = p;
        Ok(self.s[start..p].to_owned())
    }

    /// The text of `[/...` or `[\...` and whether `/]` closed it (else `\]`).
    fn trap_label(&mut self, open: usize) -> Result<(String, bool), Error> {
        let start = self.pos;
        let mut p = start;
        if self.at(p) == b'"' {
            let (_, after) = self.string(p)?;
            p = after;
        }
        loop {
            if p >= self.b.len() {
                return self.fail(open, "this label is not closed: `/]` or `\\]` is missing");
            }
            let c = self.b[p];
            let closes = self.at(p + 1) == b']';
            match c {
                b'/' if closes => break,
                b'\\' | b'(' | b']' | b')' | b'?' | b'=' if closes => break,
                b'(' | b'[' | b'{' | b']' | b')' | b'}' => {
                    return self.fail(
                        p,
                        format!(
                            "expected `/]` or `\\]` to close the label, found {}",
                            self.found(p)
                        ),
                    );
                }
                _ => p += 1,
            }
        }
        if p == start {
            return self.fail(p, "expected the text of the label");
        }
        let by_slash = self.b[p] == b'/';
        self.pos = p + 2;
        Ok((self.s[start..p].to_owned(), by_slash))
    }

    /// A label as the structure holds it, or the syntax in it that is not built.
    fn shown(&self, raw: &str, at: usize) -> Result<String, Error> {
        let text = unquote(raw.trim());
        if has_icon(text) {
            return self.unsupported(at, "icons (`fa:fa-name`) are not supported yet");
        }
        Ok(decode(text))
    }

    // ---- links ------------------------------------------------------------------

    /// The link at `p`, which may start with blanks and line breaks.
    fn link_token(&self, p: usize) -> Option<LinkToken> {
        let j = self.skip_spaces(p);
        let first = self.at(j);
        let k = if matches!(first, b'x' | b'o' | b'<') {
            j + 1
        } else {
            j
        };
        let run = |ch: u8| {
            let mut d = k;
            while self.at(d) == ch {
                d += 1;
            }
            d
        };
        match self.at(k) {
            b'-' => {
                let d = run(b'-');
                if d - k >= 2 {
                    if matches!(self.at(d), b'>' | b'x' | b'o') {
                        Some(LinkToken::Whole(self.skip_spaces(d + 1), (j, d + 1)))
                    } else if d - k >= 3 {
                        Some(LinkToken::Whole(self.skip_spaces(d), (j, d)))
                    } else {
                        Some(LinkToken::Start(
                            self.skip_spaces(d),
                            (j, d),
                            Stroke::Normal,
                        ))
                    }
                } else if let Some(end) = self.dotted_link(j) {
                    Some(LinkToken::Whole(self.skip_spaces(end), (j, end)))
                } else if self.at(k + 1) == b'.' {
                    Some(LinkToken::Start(
                        self.skip_spaces(k + 2),
                        (j, k + 2),
                        Stroke::Dotted,
                    ))
                } else {
                    None
                }
            }
            b'=' => {
                let d = run(b'=');
                if d - k < 2 {
                    None
                } else if matches!(self.at(d), b'>' | b'x' | b'o') {
                    Some(LinkToken::Whole(self.skip_spaces(d + 1), (j, d + 1)))
                } else if d - k >= 3 {
                    Some(LinkToken::Whole(self.skip_spaces(d), (j, d)))
                } else {
                    Some(LinkToken::Start(self.skip_spaces(d), (j, d), Stroke::Thick))
                }
            }
            b'.' => self
                .dotted_link(j)
                .map(|end| LinkToken::Whole(self.skip_spaces(end), (j, end))),
            b'~' if k == j => {
                let d = run(b'~');
                (d - k >= 3).then(|| LinkToken::Whole(self.skip_spaces(d), (j, d)))
            }
            _ => None,
        }
    }

    /// `[xo<]? -? .+ - [xo>]?` at `j`: where it ends.
    fn dotted_link(&self, j: usize) -> Option<usize> {
        let mut q = j;
        if matches!(self.at(q), b'x' | b'o' | b'<') {
            q += 1;
        }
        if self.at(q) == b'-' {
            q += 1;
        }
        let dots = q;
        while self.at(q) == b'.' {
            q += 1;
        }
        if q == dots || self.at(q) != b'-' {
            return None;
        }
        q += 1;
        if matches!(self.at(q), b'x' | b'o' | b'>') {
            q += 1;
        }
        Some(q)
    }

    /// The link after a node, if one follows.
    fn link(&mut self) -> Result<Option<Link>, Error> {
        let p = self.pos;
        match self.link_token(p) {
            None => {
                // `a e1@--> b`: an id for the edge.
                let q = self.skip_blanks(p);
                if q > p {
                    let mut r = q;
                    while r < self.b.len()
                        && !is_space(self.at(r))
                        && !b"\"[](){}|;".contains(&self.at(r))
                    {
                        if self.at(r) == b'@' && self.at(r + 1) != b'{' && self.at(r + 1) != b'"' {
                            return self.unsupported(r, "edge ids (`id@`) are not supported yet");
                        }
                        r += 1;
                    }
                }
                Ok(None)
            }
            Some(LinkToken::Whole(end, (from, to))) => {
                let mut link = self.read_link(&self.s[from..to], None, from)?;
                self.pos = end;
                if self.at(end) == b'|' {
                    self.pos = end + 1;
                    let raw = self.label(end)?;
                    self.expect(Closer::Pipe, end)?;
                    link.label = Some(self.shown(&raw, end)?);
                    self.pos = self.skip_blanks(self.pos);
                }
                Ok(Some(link))
            }
            Some(LinkToken::Start(end, (from, to), stroke)) => {
                self.pos = end;
                let (raw, (end_from, end_to), after) = self.edge_text(stroke, from)?;
                let mut link =
                    self.read_link(&self.s[end_from..end_to], Some(&self.s[from..to]), from)?;
                link.label = Some(self.shown(&raw, from)?);
                self.pos = after;
                Ok(Some(link))
            }
        }
    }

    /// The text between the start of a link and the arrow that ends it: the text,
    /// the arrow, and where the arrow ends.
    fn edge_text(
        &self,
        stroke: Stroke,
        open: usize,
    ) -> Result<(String, (usize, usize), usize), Error> {
        let (a, b) = match stroke {
            Stroke::Thick => (b'=', 0u8),
            Stroke::Dotted => (b'.', b'-'),
            _ => (b'-', 0u8),
        };
        let closes = |q: usize| -> Option<(usize, usize, usize)> {
            let j = self.skip_spaces(q);
            match stroke {
                Stroke::Dotted => self.dotted_link(j).map(|e| (j, e, self.skip_spaces(e))),
                _ => {
                    let k = if matches!(self.at(j), b'x' | b'o' | b'<') {
                        j + 1
                    } else {
                        j
                    };
                    let mut d = k;
                    while self.at(d) == a {
                        d += 1;
                    }
                    if d - k < 2 {
                        None
                    } else if matches!(self.at(d), b'>' | b'x' | b'o') {
                        Some((j, d + 1, self.skip_spaces(d + 1)))
                    } else if d - k >= 3 {
                        Some((j, d, self.skip_spaces(d)))
                    } else {
                        None
                    }
                }
            }
        };
        let start = self.pos;
        let mut q = start;
        if self.at(q) == b'"' {
            let (_, after) = self.string(q)?;
            q = after;
        }
        loop {
            if q >= self.b.len() {
                return self.fail(
                    open,
                    "this link's text is not closed by an arrow such as `-->`",
                );
            }
            let c = self.b[q];
            // The arrow may open with blanks: from a later blank of one run it reads
            // the same, so only the first is tried.
            let try_here = c == a
                || (b != 0 && c == b)
                || matches!(c, b'x' | b'o' | b'<')
                || (is_space(c) && (q == start || !is_space(self.b[q - 1])));
            if try_here {
                if let Some((from, to, after)) = closes(q) {
                    return Ok((self.s[start..q].to_owned(), (from, to), after));
                }
            }
            if c == a && (a != b'-' || self.at(q + 1) == b'-') {
                return self.fail(
                    q,
                    format!(
                        "`{}` in a link's text: it must end with an arrow such as `-->`",
                        if a == b'-' {
                            "--".to_owned()
                        } else {
                            (a as char).to_string()
                        }
                    ),
                );
            }
            if c == b'"' {
                return self.fail(q, "a quote inside a link's text: quote the whole text");
            }
            q += 1;
        }
    }

    /// What a link's characters say: a leading `<`, `o` or `x` is the start, a
    /// trailing `>`, `o` or `x` the end, and the line between them counts as length.
    fn read_link(&self, end: &str, start: Option<&str>, at: usize) -> Result<Link, Error> {
        let head = |c: Option<&u8>, arrow: u8| match c {
            Some(&c) if c == arrow => Head::Point,
            Some(b'x') => Head::Cross,
            Some(b'o') => Head::Circle,
            _ => Head::Open,
        };
        let mut line = end.trim();
        let mut tail = head(line.as_bytes().first(), b'<');
        if tail != Head::Open {
            line = &line[1..];
        }
        let point = head(line.as_bytes().last(), b'>');
        if point != Head::Open {
            line = &line[..line.len() - 1];
        }
        let stroke = if line.contains('.') {
            Stroke::Dotted
        } else if line.starts_with('=') {
            Stroke::Thick
        } else if line.starts_with('~') {
            Stroke::Invisible
        } else {
            Stroke::Normal
        };
        // The shortest forms: `-->` and `---`, `==>` and `===`, `-.->` and `-.-`, `~~~`.
        let length = match stroke {
            Stroke::Dotted => line.bytes().filter(|&c| c == b'.').count(),
            _ if point != Head::Open => line.len().saturating_sub(1),
            _ => line.len().saturating_sub(2),
        };
        if let Some(start) = start {
            let mut s = start.trim();
            let begun = head(s.as_bytes().first(), b'<');
            if begun != Head::Open {
                s = &s[1..];
            }
            let begun_stroke = if s.contains('.') {
                Stroke::Dotted
            } else if s.contains('=') {
                Stroke::Thick
            } else {
                Stroke::Normal
            };
            if begun_stroke != stroke || (begun != Head::Open && tail != Head::Open) {
                return self.fail(at, "the two ends of this link do not go together");
            }
            if begun != Head::Open {
                tail = begun;
            }
        }
        Ok(Link {
            stroke,
            head: point,
            tail,
            length: u32::try_from(length.max(1)).unwrap_or(u32::MAX),
            label: None,
        })
    }

    fn add_links(
        &mut self,
        from: &[usize],
        to: &[usize],
        link: &Link,
        at: usize,
    ) -> Result<(), Error> {
        let wanted = self
            .edges
            .len()
            .saturating_add(from.len().saturating_mul(to.len()));
        if wanted > MAX_EDGES {
            return self.unsupported(
                at,
                format!(
                    "the diagram asks for {wanted} edges; more than {MAX_EDGES} are not supported"
                ),
            );
        }
        let end_of = |head: Head| match head {
            Head::Open => EdgeEnd::None,
            Head::Point => EdgeEnd::Arrow,
            Head::Cross => EdgeEnd::Cross,
            Head::Circle => EdgeEnd::Circle,
        };
        let (start, end) = (end_of(link.tail), end_of(link.head));
        let line = match link.stroke {
            Stroke::Normal => EdgeLine::Normal,
            Stroke::Thick => EdgeLine::Thick,
            Stroke::Dotted => EdgeLine::Dotted,
            Stroke::Invisible => EdgeLine::Invisible,
        };
        for &a in from {
            for &b in to {
                self.edges.push(Edge {
                    from: self.nodes[a].id.clone(),
                    to: self.nodes[b].id.clone(),
                    label: link.label.clone().filter(|t| !t.is_empty()),
                    line,
                    start,
                    end,
                    length: link.length,
                    style: Styles::new(),
                });
                self.edge_styles.push(None);
            }
        }
        Ok(())
    }

    // ---- styles -----------------------------------------------------------------

    /// The blanks a keyword's arguments are separated by.
    fn blanks(&mut self, after: &str) -> Result<(), Error> {
        let p = self.skip_blanks(self.pos);
        if p == self.pos {
            return self.fail(
                p,
                format!("expected a space after {after}, found {}", self.found(p)),
            );
        }
        self.pos = p;
        Ok(())
    }

    /// `name:value` pieces separated by commas, up to the end of the statement.
    fn styles(&mut self) -> Result<Vec<String>, Error> {
        let mut out = Vec::new();
        loop {
            let start = self.pos;
            let mut p = start;
            let mut piece = String::new();
            let mut copied = start;
            loop {
                let c = self.at(p);
                if p >= self.b.len() || c == b'\n' || c == b',' || c == b';' {
                    break;
                }
                if b"()[]{}|<>=~^*&@\"".contains(&c) {
                    return self.fail(p, format!("{} cannot stand in a style", self.found(p)));
                }
                if is_blank(c) && self.starts_with(self.skip_blanks(p), "%%") {
                    break;
                }
                if c == b'#' {
                    if let Some(end) = entity_end(self.b, p) {
                        // Upstream drops the last `;` of a style line, which ends a
                        // colour; another one would make the colour an entity code.
                        let line_end = self.line_end(end);
                        if self.b[end..line_end].contains(&b';') {
                            return self.fail(
                                p,
                                "`;` after a colour reads as an entity code: separate styles with `,`",
                            );
                        }
                        piece.push_str(&self.s[copied..end - 1]);
                        p = end;
                        copied = end;
                        continue;
                    }
                }
                p += 1;
            }
            piece.push_str(&self.s[copied..p]);
            let piece = piece.trim();
            if piece.is_empty() {
                return self.fail(
                    start,
                    format!(
                        "expected a style such as `fill:#f9f`, found {}",
                        self.found(p)
                    ),
                );
            }
            out.push(piece.to_owned());
            self.pos = p;
            if self.at(p) == b',' {
                self.pos = p + 1;
            } else {
                return Ok(out);
            }
        }
    }

    fn style(&mut self) -> Result<(), Error> {
        self.pos += 5;
        self.blanks("`style`")?;
        let id = self.id("a node id")?;
        self.blanks("the node id")?;
        let styles = self.styles()?;
        let node = self.vertex(&id);
        self.nodes[node].styles.extend(styles);
        self.separator()
    }

    fn class_def(&mut self) -> Result<(), Error> {
        self.pos += 8;
        self.blanks("`classDef`")?;
        let names = self.id("a class name")?;
        self.blanks("the class name")?;
        let styles = self.styles()?;
        for name in names.split(',') {
            let at = match self.class_at.get(name) {
                Some(&at) => at,
                None => {
                    self.class_at.insert(name.to_owned(), self.classes.len());
                    self.classes.push((name.to_owned(), Vec::new()));
                    self.classes.len() - 1
                }
            };
            self.classes[at].1.extend(styles.iter().cloned());
        }
        self.separator()
    }

    fn class(&mut self) -> Result<(), Error> {
        self.pos += 5;
        self.blanks("`class`")?;
        let targets = self.id("a node id")?;
        self.blanks("the node ids")?;
        let class = self.id("a class name")?;
        for target in targets.split(',') {
            if let Some(&n) = self.node_at.get(target) {
                self.nodes[n].classes.push(class.clone());
            }
        }
        self.separator()
    }

    fn link_style(&mut self) -> Result<(), Error> {
        self.pos += 9;
        self.blanks("`linkStyle`")?;
        // `None` is `default`.
        let mut targets: Vec<Option<usize>> = Vec::new();
        if self.keyword(self.pos, "default") {
            self.pos += 7;
            targets.push(None);
        } else {
            loop {
                let from = self.pos;
                while self.at(self.pos).is_ascii_digit() {
                    self.pos += 1;
                }
                let digits = &self.s[from..self.pos];
                if digits.is_empty() {
                    return self.fail(
                        from,
                        format!(
                            "expected a link number or `default`, found {}",
                            self.found(from)
                        ),
                    );
                }
                let index = digits.parse::<usize>().ok().filter(|&n| {
                    n < self.edges.len() && (digits == "0" || !digits.starts_with('0'))
                });
                let Some(index) = index else {
                    let n = self.edges.len();
                    return self.fail(
                        from,
                        format!("linkStyle {digits} refers to a link that does not exist: there are {n} above it, numbered from 0"),
                    );
                };
                targets.push(Some(index));
                if self.at(self.pos) == b',' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }
        self.blanks("the link number")?;
        let mut styles = None;
        if self.keyword(self.pos, "interpolate") {
            self.pos += 11;
            self.blanks("`interpolate`")?;
            let from = self.pos;
            while self.pos < self.b.len()
                && !is_space(self.at(self.pos))
                && self.at(self.pos) != b';'
            {
                self.pos += 1;
            }
            if self.pos == from {
                return self.fail(from, "expected the name of a curve");
            }
            let p = self.skip_blanks(self.pos);
            if p > self.pos
                && p < self.b.len()
                && self.at(p) != b'\n'
                && self.at(p) != b';'
                && !self.starts_with(p, "%%")
            {
                self.pos = p;
                styles = Some(self.styles()?);
            }
        } else {
            styles = Some(self.styles()?);
        }
        if let Some(styles) = styles {
            for target in targets {
                match target {
                    None => self.default_link = Some(styles.clone()),
                    Some(index) => self.edge_styles[index] = Some(styles.clone()),
                }
            }
        }
        self.separator()
    }

    // ---- the structure ----------------------------------------------------------

    fn finish(mut self, direction: Direction) -> Flowchart {
        fn apply(into: &mut Styles, pieces: &[String]) {
            for piece in pieces {
                // Upstream also splits a class's styles at `;`.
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
        let default_class = self.class_at.get("default").map(|&at| &self.classes[at].1);
        let nodes: Vec<Node> = self
            .nodes
            .iter()
            .filter(|v| !self.sub_at.contains_key(&v.id))
            .map(|v| {
                let mut style = Styles::new();
                if let Some(default) = default_class {
                    apply(&mut style, default);
                }
                for class in &v.classes {
                    if let Some(&at) = self.class_at.get(class) {
                        apply(&mut style, &self.classes[at].1);
                    }
                }
                apply(&mut style, &v.styles);
                Node {
                    id: v.id.clone(),
                    label: v.label.clone(),
                    shape: v.shape,
                    classes: v.classes.clone(),
                    style,
                }
            })
            .collect();
        for (edge, own) in self.edges.iter_mut().zip(&self.edge_styles) {
            if let Some(default) = &self.default_link {
                apply(&mut edge.style, default);
            }
            if let Some(own) = own {
                apply(&mut edge.style, own);
            }
        }
        self.subs.sort_by_key(|s| s.order);
        let subgraphs = self
            .subs
            .iter()
            .map(|s| Subgraph {
                id: s.id.clone(),
                title: s.title.clone(),
                direction: s.direction,
                nodes: s
                    .nodes
                    .iter()
                    .map(|&n| &self.nodes[n].id)
                    .filter(|id| !self.sub_at.contains_key(*id))
                    .cloned()
                    .collect(),
                subgraphs: s.inner.clone(),
            })
            .collect();
        Flowchart {
            direction,
            nodes,
            edges: self.edges,
            subgraphs,
        }
    }
}
