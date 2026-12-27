//! The reference stub's flowchart reader: enough of 06 ("Structure: flowchart") to
//! read the judge's own sources. Line by line, by hand; written for this crate only.

use super::fault::Faulty;
use super::source::{text, Refused, Source};
use crate::structure::{Direction, Edge, End, Flowchart, Line, Node, Shape, Styles, Subgraph};
use std::collections::HashMap;

type Props = Vec<(String, String)>;

struct NodeRec {
    id: String,
    label: Option<String>,
    shape: Shape,
    classes: Vec<String>,
    style: Props,
}

struct SubRec {
    id: String,
    title: String,
    direction: Option<Direction>,
    nodes: Vec<String>,
    subgraphs: Vec<String>,
    line: usize,
    closed_at: usize,
}

struct Link {
    line: Line,
    start: End,
    end: End,
    length: u32,
    label: Option<String>,
}

struct Reader {
    fault: Faulty,
    nodes: Vec<NodeRec>,
    node_ix: HashMap<String, usize>,
    edges: Vec<Edge>,
    subs: Vec<SubRec>,
    open: Vec<usize>,
    anonymous: usize,
    closed: usize,
    class_defs: HashMap<String, Props>,
    link_default: Props,
    link_styles: Vec<(usize, usize, Props)>,
    clicked: Vec<String>,
    /// With the fault that reports the last error: the errors so far.
    errors: Vec<Refused>,
}

struct Cursor<'a> {
    s: &'a [char],
    at: usize,
}

impl Cursor<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.at).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.s.get(self.at + n).copied()
    }

    fn starts(&self, what: &str) -> bool {
        what.chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c))
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.at += 1;
        }
    }

    fn done(&self) -> bool {
        self.at >= self.s.len()
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(is_id) {
            self.at += 1;
        }
        self.s[start..self.at].iter().collect()
    }

    fn run(&mut self, c: char) -> usize {
        let start = self.at;
        while self.peek() == Some(c) {
            self.at += 1;
        }
        self.at - start
    }

    /// The position of `what` at or after the cursor.
    fn find(&self, what: &str) -> Option<usize> {
        let w: Vec<char> = what.chars().collect();
        (self.at..=self.s.len().saturating_sub(w.len()))
            .find(|&i| self.s.len() >= i + w.len() && self.s[i..i + w.len()] == w[..])
    }

    fn rest(&self) -> String {
        self.s[self.at.min(self.s.len())..].iter().collect()
    }
}

fn is_id(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn direction(word: &str) -> Option<Direction> {
    match word {
        "TB" | "TD" => Some(Direction::TB),
        "BT" => Some(Direction::BT),
        "LR" => Some(Direction::LR),
        "RL" => Some(Direction::RL),
        _ => None,
    }
}

/// `fill:#f9f, stroke : #333` as pairs; `None` when a part has no colon.
fn props(s: &str, fault: Faulty) -> Option<Props> {
    let mut out = Props::new();
    for part in s.split(',') {
        if part.trim().is_empty() {
            return None;
        }
        let (k, v) = part.split_once(':')?;
        let v = if fault.on("style-untrimmed") {
            v.to_owned()
        } else {
            v.trim().to_owned()
        };
        out.push((k.trim().to_owned(), v));
    }
    (!out.is_empty()).then_some(out)
}

fn apply(into: &mut Styles, p: &Props) {
    for (k, v) in p {
        into.insert(k.clone(), v.clone());
    }
}

pub fn parse(src: &Source, fault: Faulty) -> Result<Flowchart, Refused> {
    let (line, header) = src.header;
    let mut words = header.split_whitespace();
    words.next();
    let rest: Vec<&str> = words.collect();
    let rest = rest.join(" ");
    let rest = rest.trim_end_matches(';').trim();
    let dir = if rest.is_empty() {
        Direction::TB
    } else if fault.on("td-not-tb") && rest == "TD" {
        Direction::LR
    } else {
        direction(rest).ok_or_else(|| {
            Refused::parse(
                if fault.on("line-zero") { 0 } else { line },
                format!("unknown direction {rest}"),
            )
        })?
    };
    let mut r = Reader {
        fault,
        nodes: Vec::new(),
        node_ix: HashMap::new(),
        edges: Vec::new(),
        subs: Vec::new(),
        open: Vec::new(),
        anonymous: 0,
        closed: 0,
        class_defs: HashMap::new(),
        link_default: Props::new(),
        link_styles: Vec::new(),
        clicked: Vec::new(),
        errors: Vec::new(),
    };
    for &(n, raw) in &src.lines {
        if fault.on("hang-on-trailing-amp") && raw.trim_end().ends_with('&') {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        if let Err(e) = r.line(n, raw) {
            if fault.on("line-of-last-error") {
                r.errors.push(e);
            } else {
                return Err(e);
            }
        }
        if r.open.len() > 2000 && fault.on("panic-when-deep") {
            panic!("nested too deeply");
        }
    }
    if let Some(e) = r.errors.pop() {
        return Err(e);
    }
    if let Some(&first) = r.open.first() {
        return Err(Refused::parse(
            r.subs[first].line,
            "a subgraph is not closed by end",
        ));
    }
    r.finish(dir)
}

impl Reader {
    fn line(&mut self, n: usize, raw: &str) -> Result<(), Refused> {
        let chars: Vec<char> = raw.chars().collect();
        let mut c = Cursor { s: &chars, at: 0 };
        loop {
            c.skip_ws();
            if c.done() {
                return Ok(());
            }
            self.statement(n, &mut c)?;
            c.skip_ws();
            if c.done() {
                return Ok(());
            }
            if c.peek() == Some(';') {
                c.at += 1;
                continue;
            }
            return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
        }
    }

    fn statement(&mut self, n: usize, c: &mut Cursor) -> Result<(), Refused> {
        let start = c.at;
        let word = c.word();
        let keyword = c.peek().is_none_or(|x| x == ' ' || x == '\t' || x == ';');
        if keyword {
            match word.as_str() {
                "subgraph" => return self.subgraph(n, c),
                "end" => {
                    let Some(j) = self.open.pop() else {
                        if self.fault.on("end-without-block-accepted") {
                            return Ok(());
                        }
                        return Err(Refused::parse(n, "end without a subgraph"));
                    };
                    self.subs[j].closed_at = self.closed;
                    self.closed += 1;
                    return Ok(());
                }
                "direction" => {
                    c.skip_ws();
                    let d = c.word();
                    let d = direction(&d)
                        .ok_or_else(|| Refused::parse(n, format!("unknown direction {d}")))?;
                    if let Some(&j) = self.open.last() {
                        if !self.fault.on("subgraph-direction-dropped") {
                            self.subs[j].direction = Some(d);
                        }
                    }
                    return Ok(());
                }
                "classDef" => {
                    let rest = self.take_rest(c);
                    let (names, styles) = rest
                        .trim()
                        .split_once(char::is_whitespace)
                        .ok_or_else(|| Refused::parse(n, "classDef without styles"))?;
                    let p = props(styles.trim(), self.fault)
                        .ok_or_else(|| Refused::parse(n, "classDef without styles"))?;
                    for name in names.split(',') {
                        self.class_defs.insert(name.trim().to_owned(), p.clone());
                    }
                    return Ok(());
                }
                "class" => {
                    let rest = self.take_rest(c);
                    let (ids, name) = rest
                        .trim()
                        .split_once(char::is_whitespace)
                        .ok_or_else(|| Refused::parse(n, "class without a class name"))?;
                    let name = name.trim().to_owned();
                    for id in ids.split(',') {
                        let i = self.node(id.trim());
                        if !self.nodes[i].classes.contains(&name) {
                            self.nodes[i].classes.push(name.clone());
                        }
                    }
                    return Ok(());
                }
                "style" => {
                    let rest = self.take_rest(c);
                    let (id, styles) = rest
                        .trim()
                        .split_once(char::is_whitespace)
                        .ok_or_else(|| Refused::parse(n, "style without properties"))?;
                    let p = props(styles.trim(), self.fault)
                        .ok_or_else(|| Refused::parse(n, "style without properties"))?;
                    let i = self.node(id.trim());
                    self.nodes[i].style.extend(p);
                    return Ok(());
                }
                "linkStyle" => {
                    let rest = self.take_rest(c);
                    let (which, styles) = rest
                        .trim()
                        .split_once(char::is_whitespace)
                        .ok_or_else(|| Refused::parse(n, "linkStyle without styles"))?;
                    let p = props(styles.trim(), self.fault)
                        .ok_or_else(|| Refused::parse(n, "linkStyle without styles"))?;
                    if which == "default" {
                        if !self.fault.on("linkstyle-default-ignored") {
                            self.link_default.extend(p);
                        }
                        return Ok(());
                    }
                    for index in which.split(',') {
                        let index: usize = index.trim().parse().map_err(|_| {
                            Refused::parse(n, format!("linkStyle {index}: not a number"))
                        })?;
                        self.link_styles.push((n, index, p.clone()));
                    }
                    return Ok(());
                }
                "click" => {
                    let rest = self.take_rest(c);
                    let id = rest.split_whitespace().next().unwrap_or("");
                    if id.is_empty() {
                        return Err(Refused::parse(n, "click without a node"));
                    }
                    self.clicked.push(id.to_owned());
                    return Ok(());
                }
                _ => {}
            }
        }
        c.at = start;
        self.chain(n, c)
    }

    /// The rest of the statement: to the next `;` or the end of the line.
    fn take_rest(&self, c: &mut Cursor) -> String {
        let start = c.at;
        while c.peek().is_some_and(|x| x != ';') {
            c.at += 1;
        }
        c.s[start..c.at].iter().collect()
    }

    /// The rest of a `subgraph` statement: a `;` inside a quoted title does not end it.
    fn take_header(&self, c: &mut Cursor) -> String {
        let start = c.at;
        let mut quoted = false;
        while let Some(x) = c.peek() {
            if x == '"' {
                quoted = !quoted;
            } else if x == ';' && !quoted {
                break;
            }
            c.at += 1;
        }
        c.s[start..c.at].iter().collect()
    }

    fn subgraph(&mut self, n: usize, c: &mut Cursor) -> Result<(), Refused> {
        let rest = self.take_header(c);
        let rest = rest.trim();
        if rest.is_empty() {
            return Err(Refused::parse(n, "subgraph without a name"));
        }
        let single = rest.chars().all(is_id);
        let bracket = rest.find('[').filter(|_| rest.ends_with(']'));
        let (id, title) = if single {
            (Some(rest.to_owned()), rest.to_owned())
        } else if let Some(at) =
            bracket.filter(|&at| rest[..at].trim().chars().all(is_id) && at > 0)
        {
            let title = self.plain(n, &rest[at + 1..rest.len() - 1])?;
            (Some(rest[..at].trim().to_owned()), title)
        } else {
            (None, self.plain(n, rest)?)
        };
        let id = match id {
            Some(id) => id,
            None => {
                let k = if self.fault.on("subgraph-count-all") {
                    self.subs.len()
                } else {
                    self.anonymous
                };
                self.anonymous += 1;
                format!("subGraph{k}")
            }
        };
        let title = if self.fault.on("subgraph-title-is-id") {
            id.clone()
        } else {
            title
        };
        let j = self.subs.len();
        if let Some(&p) = self.open.last() {
            self.subs[p].subgraphs.push(id.clone());
        }
        self.subs.push(SubRec {
            id,
            title,
            direction: None,
            nodes: Vec::new(),
            subgraphs: Vec::new(),
            line: n,
            closed_at: usize::MAX,
        });
        self.open.push(j);
        Ok(())
    }

    /// A text without its quotes; a Markdown string and an icon are not built yet.
    fn plain(&self, n: usize, raw: &str) -> Result<String, Refused> {
        let t = raw.trim();
        let quoted = t.len() >= 2 && t.starts_with('"') && t.ends_with('"');
        let inner = if quoted { &t[1..t.len() - 1] } else { t };
        if inner.starts_with('`') && !self.fault.on("markdown-drawn") {
            return Err(self.unsupported(n, "Markdown strings are not supported yet"));
        }
        if inner.contains("fa:") {
            return Err(self.unsupported(n, "icons are not supported yet"));
        }
        if quoted && self.fault.on("quotes-kept") {
            return Ok(text(t, self.fault));
        }
        Ok(text(inner, self.fault))
    }

    fn unsupported(&self, n: usize, message: &str) -> Refused {
        if self.fault.on("unsupported-syntax-is-parse") {
            Refused::parse(n, message)
        } else {
            Refused::unsupported(n, message)
        }
    }

    fn node(&mut self, id: &str) -> usize {
        if let Some(&i) = self.node_ix.get(id) {
            if self.fault.on("node-in-last-subgraph") {
                if let Some(&j) = self.open.last() {
                    if !self.subs[j].nodes.iter().any(|x| x == id) {
                        self.subs[j].nodes.push(id.to_owned());
                    }
                }
            }
            return i;
        }
        let i = self.nodes.len();
        self.nodes.push(NodeRec {
            id: id.to_owned(),
            label: None,
            shape: Shape::Rect,
            classes: Vec::new(),
            style: Props::new(),
        });
        self.node_ix.insert(id.to_owned(), i);
        if let Some(&j) = self.open.last() {
            self.subs[j].nodes.push(id.to_owned());
        }
        i
    }

    fn chain(&mut self, n: usize, c: &mut Cursor) -> Result<(), Refused> {
        let mut from = self.group(n, c)?;
        let mut first = true;
        loop {
            c.skip_ws();
            if c.done() || c.peek() == Some(';') {
                return Ok(());
            }
            let link = self.link(n, c)?;
            c.skip_ws();
            let to = self.group(n, c)?;
            if first || !self.fault.on("chain-first-only") {
                let pairs: Vec<(usize, usize)> = if self.fault.on("amp-order") {
                    to.iter()
                        .flat_map(|&b| from.iter().map(move |&a| (a, b)))
                        .collect()
                } else {
                    from.iter()
                        .flat_map(|&a| to.iter().map(move |&b| (a, b)))
                        .collect()
                };
                for (a, b) in pairs {
                    self.edges.push(Edge {
                        from: self.nodes[a].id.clone(),
                        to: self.nodes[b].id.clone(),
                        label: link.label.clone(),
                        line: link.line,
                        start: link.start,
                        end: link.end,
                        length: link.length,
                        style: Styles::new(),
                    });
                }
            }
            first = false;
            from = to;
        }
    }

    fn group(&mut self, n: usize, c: &mut Cursor) -> Result<Vec<usize>, Refused> {
        let mut out = vec![self.one(n, c)?];
        loop {
            let back = c.at;
            c.skip_ws();
            if c.peek() == Some('&') {
                c.at += 1;
                c.skip_ws();
                out.push(self.one(n, c)?);
            } else {
                c.at = back;
                return Ok(out);
            }
        }
    }

    fn one(&mut self, n: usize, c: &mut Cursor) -> Result<usize, Refused> {
        let id = c.word();
        if id.is_empty() {
            return Err(Refused::parse(
                n,
                format!("a node is expected before {}", c.rest()),
            ));
        }
        if c.starts("@{") {
            return Err(self.unsupported(n, "the @{ } form is not supported yet"));
        }
        // Openers, longest first, with what closes each.
        const OPEN: &[(&str, &[(&str, Shape)])] = &[
            ("(((", &[(")))", Shape::DoubleCircle)]),
            ("((", &[("))", Shape::Circle)]),
            ("([", &[("])", Shape::Stadium)]),
            ("(", &[(")", Shape::Round)]),
            ("[[", &[("]]", Shape::Subroutine)]),
            ("[(", &[(")]", Shape::Cylinder)]),
            ("[/", &[("/]", Shape::LeanRight), ("\\]", Shape::Trapezoid)]),
            (
                "[\\",
                &[("\\]", Shape::LeanLeft), ("/]", Shape::InvTrapezoid)],
            ),
            ("[", &[("]", Shape::Rect)]),
            ("{{", &[("}}", Shape::Hexagon)]),
            ("{", &[("}", Shape::Diamond)]),
            (">", &[("]", Shape::Asymmetric)]),
        ];
        let mut shaped = None;
        if let Some((open, closers)) = OPEN.iter().find(|(o, _)| c.starts(o)) {
            c.at += open.chars().count();
            c.skip_ws();
            let (raw, shape) = if c.peek() == Some('"') {
                let end = c.s[c.at + 1..]
                    .iter()
                    .position(|&x| x == '"')
                    .map(|p| c.at + 1 + p)
                    .ok_or_else(|| Refused::parse(n, "a quoted text is not closed"))?;
                let raw: String = c.s[c.at..=end].iter().collect();
                c.at = end + 1;
                c.skip_ws();
                let (close, shape) = closers
                    .iter()
                    .find(|(cl, _)| c.starts(cl))
                    .ok_or_else(|| Refused::parse(n, format!("{open} is not closed")))?;
                c.at += close.chars().count();
                (raw, *shape)
            } else {
                let found = closers
                    .iter()
                    .filter_map(|(cl, sh)| c.find(cl).map(|at| (at, *cl, *sh)))
                    .min_by_key(|(at, _, _)| *at);
                let (end, close, shape) = match found {
                    Some(f) => f,
                    None if self.fault.on("unclosed-bracket-accepted") => {
                        (c.s.len(), "", closers[0].1)
                    }
                    None => return Err(Refused::parse(n, format!("{open} is not closed"))),
                };
                let raw: String = c.s[c.at..end].iter().collect();
                c.at = end + close.chars().count();
                (raw, shape)
            };
            if raw.trim().is_empty() {
                return Err(Refused::parse(n, "a node text is empty"));
            }
            let shape = match shape {
                Shape::Stadium if self.fault.on("stadium-is-round") => Shape::Round,
                Shape::Trapezoid if self.fault.on("trapezoids-swapped") => Shape::InvTrapezoid,
                Shape::InvTrapezoid if self.fault.on("trapezoids-swapped") => Shape::Trapezoid,
                s => s,
            };
            shaped = Some((self.plain(n, &raw)?, shape));
        }
        let mut class = None;
        if c.starts(":::") {
            c.at += 3;
            let name = c.word();
            if name.is_empty() {
                return Err(Refused::parse(n, "::: without a class name"));
            }
            class = Some(name);
        }
        let i = self.node(&id);
        if let Some((label, shape)) = shaped {
            let node = &mut self.nodes[i];
            if node.label.is_none() || !self.fault.on("later-text-ignored") {
                node.label = Some(label);
                node.shape = shape;
            }
        }
        if let Some(name) = class {
            if !self.nodes[i].classes.contains(&name) {
                self.nodes[i].classes.push(name);
            }
        }
        Ok(i)
    }

    fn link(&mut self, n: usize, c: &mut Cursor) -> Result<Link, Refused> {
        let bad = |c: &Cursor| Refused::parse(n, format!("a link is expected before {}", c.rest()));
        let mut start = End::None;
        match (c.peek(), c.peek_at(1)) {
            (Some('<'), _) => {
                start = End::Arrow;
                c.at += 1;
            }
            (Some('o'), Some('-' | '=')) => {
                start = End::Circle;
                c.at += 1;
            }
            (Some('x'), Some('-' | '=')) => {
                start = End::Cross;
                c.at += 1;
            }
            _ => {}
        }
        if self.fault.on("start-ignored") {
            start = End::None;
        }
        let head = |x: Option<char>| match x {
            Some('>') => Some(End::Arrow),
            Some('o') => Some(End::Circle),
            Some('x') => Some(End::Cross),
            _ => None,
        };
        let mut label = None;
        let (line, end, length);
        if c.starts("~~~") {
            let k = c.run('~');
            line = Line::Invisible;
            end = End::None;
            length = (k - 2) as u32;
        } else if c.starts("-.") {
            c.at += 1;
            let dots = c.run('.');
            if c.peek() == Some('-') {
                c.at += 1;
                end = self.head(c, head);
                length = dots as u32;
            } else {
                // `-. text .->`
                let (t, k, e) = self.inline(n, c, '.', true)?;
                label = Some(t);
                length = k as u32;
                end = e;
            }
            line = Line::Dotted;
        } else if c.starts("--") || c.starts("==") {
            let mark = if c.starts("--") { '-' } else { '=' };
            line = if mark == '-' {
                Line::Normal
            } else {
                Line::Thick
            };
            let k = c.run(mark);
            if let Some(e) = head(c.peek()).filter(|_| {
                // `--o` is a circle end only when the link ends there.
                c.peek() == Some('>')
                    || c.peek_at(1)
                        .is_none_or(|x| x == ' ' || x == '\t' || x == '|')
            }) {
                c.at += 1;
                end = e;
                length = (k - 1) as u32;
            } else if k >= 3 {
                end = End::None;
                length = (k - 2) as u32;
            } else {
                // `-- text -->`
                let (t, k, e) = self.inline(n, c, mark, false)?;
                label = Some(t);
                length = k as u32;
                end = e;
            }
        } else {
            return Err(bad(c));
        }
        c.skip_ws();
        if c.peek() == Some('|') {
            let close = c.s[c.at + 1..]
                .iter()
                .position(|&x| x == '|')
                .map(|p| c.at + 1 + p)
                .ok_or_else(|| Refused::parse(n, "a link text is not closed by |"))?;
            let raw: String = c.s[c.at + 1..close].iter().collect();
            c.at = close + 1;
            label = Some(self.plain(n, &raw)?);
        } else if let Some(t) = label.take() {
            label = (!self.fault.on("inline-label-dropped")).then_some(self.plain(n, &t)?);
        }
        let mut link = Link {
            line,
            start,
            end,
            length,
            label,
        };
        if self.fault.on("length-one") {
            link.length = 1;
        }
        if self.fault.on("open-has-arrow") && link.end == End::None && link.line != Line::Invisible
        {
            link.end = End::Arrow;
        }
        if self.fault.on("dotted-is-normal") && link.line == Line::Dotted {
            link.line = Line::Normal;
        }
        if self.fault.on("invisible-is-normal") && link.line == Line::Invisible {
            link.line = Line::Normal;
        }
        if self.fault.on("empty-label-not-null") && link.label.is_none() {
            link.label = Some(String::new());
        }
        Ok(link)
    }

    fn head(&self, c: &mut Cursor, head: impl Fn(Option<char>) -> Option<End>) -> End {
        match head(c.peek()) {
            Some(e) => {
                c.at += 1;
                e
            }
            None => End::None,
        }
    }

    /// The text of a link written `-- text -->`, `== text ==>` or `-. text .->`, with
    /// the length and end its closing part gives.
    fn inline(
        &self,
        n: usize,
        c: &mut Cursor,
        mark: char,
        dotted: bool,
    ) -> Result<(String, usize, End), Refused> {
        let start = c.at;
        let mut i = start;
        while i < c.s.len() {
            if c.s[i] == mark && i > start && (c.s[i - 1] == ' ' || c.s[i - 1] == '\t') {
                let mut j = i;
                while j < c.s.len() && c.s[j] == mark {
                    j += 1;
                }
                let k = j - i;
                let next = c.s.get(j).copied();
                let found = if dotted {
                    (next == Some('-')).then(|| {
                        let e = match c.s.get(j + 1) {
                            Some('>') => (End::Arrow, 2),
                            Some('o') => (End::Circle, 2),
                            Some('x') => (End::Cross, 2),
                            _ => (End::None, 1),
                        };
                        (k, e.0, j + e.1)
                    })
                } else {
                    match next {
                        Some('>') if k >= 2 => Some((k - 1, End::Arrow, j + 1)),
                        Some('o') if k >= 2 => Some((k - 1, End::Circle, j + 1)),
                        Some('x') if k >= 2 => Some((k - 1, End::Cross, j + 1)),
                        _ if k >= 3 => Some((k - 2, End::None, j)),
                        _ => None,
                    }
                };
                if let Some((len, end, after)) = found {
                    let t: String = c.s[start..i].iter().collect();
                    if t.trim().is_empty() {
                        break;
                    }
                    c.at = after;
                    return Ok((t, len, end));
                }
                i = j;
            } else {
                i += 1;
            }
        }
        Err(Refused::parse(n, "a link is not complete"))
    }

    fn finish(mut self, direction: Direction) -> Result<Flowchart, Refused> {
        for (n, index, p) in std::mem::take(&mut self.link_styles) {
            if index >= self.edges.len() {
                return Err(Refused::parse(
                    n,
                    format!("linkStyle {index}: there is no such link"),
                ));
            }
            self.edges[index].style.extend(p);
        }
        let default = self.link_default.clone();
        for e in &mut self.edges {
            let own = std::mem::take(&mut e.style);
            for (k, v) in &default {
                e.style.insert(k.clone(), v.clone());
            }
            e.style.extend(own);
        }
        let sub_ids: Vec<String> = self.subs.iter().map(|s| s.id.clone()).collect();
        let is_sub = |id: &str| sub_ids.iter().any(|s| s == id);
        let keep_sub_nodes = self.fault.on("subgraph-end-is-node");
        let mut nodes: Vec<Node> = Vec::new();
        for rec in &self.nodes {
            if is_sub(&rec.id) && !keep_sub_nodes {
                continue;
            }
            let mut style = Styles::new();
            if !self.fault.on("class-default-ignored") {
                if let Some(p) = self.class_defs.get("default") {
                    apply(&mut style, p);
                }
            }
            if self.fault.on("style-before-classes") {
                apply(&mut style, &rec.style);
            }
            for c in &rec.classes {
                if let Some(p) = self.class_defs.get(c) {
                    apply(&mut style, p);
                }
            }
            if !self.fault.on("style-before-classes") {
                apply(&mut style, &rec.style);
            }
            let mut classes = rec.classes.clone();
            if self.fault.on("click-adds-class") && self.clicked.contains(&rec.id) {
                classes.push("clickable".to_owned());
            }
            nodes.push(Node {
                id: rec.id.clone(),
                label: rec.label.clone().unwrap_or_else(|| rec.id.clone()),
                shape: rec.shape,
                classes,
                style,
            });
        }
        if self.fault.on("nodes-sorted") {
            nodes.sort_by(|a, b| a.id.cmp(&b.id));
        }
        if self.fault.on("subgraphs-by-end") {
            self.subs.sort_by_key(|s| s.closed_at);
        }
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
                    .filter(|n| !is_sub(n) || keep_sub_nodes)
                    .cloned()
                    .collect(),
                subgraphs: s.subgraphs.clone(),
            })
            .collect();
        Ok(Flowchart {
            direction,
            nodes,
            edges: self.edges,
            subgraphs,
        })
    }
}
