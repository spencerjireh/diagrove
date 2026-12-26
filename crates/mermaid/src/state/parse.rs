//! The state diagram's source (06, "Structure: state diagram"), read by hand against
//! the behaviour of upstream Mermaid: statements need no line break between them, an
//! id ends at a blank, `:`, `-`, `{`, `}` or `;`, and a text runs to the end of its
//! line.

use std::collections::HashMap;

use crate::flowchart::text::{decode, unquote};
use crate::source::Source;
use crate::structure::{
    Direction, Error, State, StateKind, StateNode, StateNote, StateNotePlacement, Styles,
    Transition,
};

/// Composites nested deeper than this are refused.
pub(super) const MAX_DEPTH: usize = 64;

struct Draft {
    id: String,
    /// The text of `state "Text" as Name`.
    alias: Option<String>,
    descriptions: Vec<String>,
    kind: StateKind,
    parent: Option<usize>,
}

/// What `:::`, `class` and `style` said of an id, whether or not it is a state yet.
#[derive(Default)]
struct Look {
    classes: Vec<String>,
    styles: Vec<String>,
}

struct Parser<'a> {
    lines: Vec<(usize, &'a str)>,
    /// The line being read and the byte in it.
    at: usize,
    col: usize,
    states: Vec<Draft>,
    state_at: HashMap<String, usize>,
    transitions: Vec<Transition>,
    notes: Vec<StateNote>,
    direction: Direction,
    /// The open composites, with the line that opened each.
    stack: Vec<(usize, usize)>,
    class_defs: HashMap<String, Vec<String>>,
    looks: HashMap<String, Look>,
}

/// One end of a transition as written.
enum Name {
    /// `[*]`
    Star,
    Id(String),
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\r'
}

/// Whether `c` ends an id.
fn ends_id(c: u8) -> bool {
    is_blank(c) || matches!(c, b':' | b'-' | b'{' | b'}' | b';' | b'"')
}

pub(super) fn parse(src: &Source<'_>) -> Result<State, Error> {
    let mut lines = Vec::with_capacity(src.lines.len() + 1);
    // Statements may follow the type on its line.
    let header = src.header.1.trim_start();
    let word = header
        .find(|c: char| c.is_whitespace() || c == ';')
        .unwrap_or(header.len());
    if !header[word..].trim().is_empty() {
        lines.push((src.header.0, &header[word..]));
    }
    lines.extend(src.lines.iter().copied());
    let mut p = Parser {
        lines,
        at: 0,
        col: 0,
        states: Vec::new(),
        state_at: HashMap::new(),
        transitions: Vec::new(),
        notes: Vec::new(),
        direction: Direction::TB,
        stack: Vec::new(),
        class_defs: HashMap::new(),
        looks: HashMap::new(),
    };
    while p.next_statement() {
        p.statement()?;
    }
    if let Some(&(state, line)) = p.stack.last() {
        return Err(Error::parse(
            line,
            format!(
                "the composite state {} is not closed: `}}` is missing",
                p.states[state].id
            ),
        ));
    }
    Ok(p.finish())
}

impl<'a> Parser<'a> {
    fn line(&self) -> usize {
        self.lines.get(self.at).map_or(1, |l| l.0)
    }

    fn rest(&self) -> &'a str {
        match self.lines.get(self.at) {
            Some(&(_, text)) => &text[self.col.min(text.len())..],
            None => "",
        }
    }

    fn peek(&self) -> u8 {
        self.rest().as_bytes().first().copied().unwrap_or(b'\n')
    }

    fn fail<T>(&self, message: impl Into<String>) -> Result<T, Error> {
        Err(Error::parse(self.line(), message))
    }

    fn unsupported<T>(&self, message: impl Into<String>) -> Result<T, Error> {
        Err(Error::unsupported(self.line(), message))
    }

    /// What stands at the cursor, for a message.
    fn found(&self) -> String {
        let rest = self.rest();
        match rest.split_whitespace().next() {
            Some(word) => {
                let mut end = word.len().min(24);
                while !word.is_char_boundary(end) {
                    end -= 1;
                }
                format!("`{}`", &word[..end])
            }
            None => "the end of the line".to_owned(),
        }
    }

    fn skip_blanks(&mut self) {
        let rest = self.rest().as_bytes();
        let n = rest.iter().take_while(|&&c| is_blank(c)).count();
        self.col += n;
    }

    fn next_line(&mut self) {
        self.at += 1;
        self.col = 0;
    }

    /// The rest of the line, which is then done.
    fn take_line(&mut self) -> &'a str {
        let rest = self.rest();
        self.next_line();
        rest
    }

    /// Moves to the next statement; false at the end of the source.
    fn next_statement(&mut self) -> bool {
        while self.at < self.lines.len() {
            let rest = self.rest().as_bytes();
            let n = rest
                .iter()
                .take_while(|&&c| is_blank(c) || c == b';')
                .count();
            self.col += n;
            let rest = &rest[n..];
            if rest.is_empty() || rest.starts_with(b"%%") {
                self.next_line();
            } else {
                return true;
            }
        }
        false
    }

    /// Whether `word` stands at the cursor, followed by a blank or the line's end.
    fn keyword(&self, word: &str) -> bool {
        let rest = self.rest();
        rest.starts_with(word) && rest.as_bytes().get(word.len()).is_none_or(|&c| is_blank(c))
    }

    /// A text as the structure holds it, or the syntax in it that is not built.
    fn shown(&self, raw: &str) -> Result<String, Error> {
        let raw = raw.trim();
        if raw.starts_with("\"`") {
            return self.unsupported("Markdown strings are not supported yet");
        }
        Ok(decode(unquote(raw)))
    }

    // ---- states -----------------------------------------------------------------

    fn current(&self) -> Option<usize> {
        self.stack.last().map(|s| s.0)
    }

    /// The state with this id, new in the composite being read when it is not known.
    fn touch(&mut self, id: &str, kind: StateKind) -> usize {
        if let Some(&at) = self.state_at.get(id) {
            return at;
        }
        self.state_at.insert(id.to_owned(), self.states.len());
        self.states.push(Draft {
            id: id.to_owned(),
            alias: None,
            descriptions: Vec::new(),
            kind,
            parent: self.current(),
        });
        self.states.len() - 1
    }

    /// The id `[*]` stands for where it is written.
    fn star(&self, start: bool) -> String {
        let owner = match self.current() {
            Some(c) => self.states[c].id.as_str(),
            None => "root",
        };
        format!("{owner}_{}", if start { "start" } else { "end" })
    }

    /// An id or `[*]` at the cursor, with the class a `:::` gives it.
    fn name(&mut self) -> Result<(Name, Option<String>), Error> {
        let rest = self.rest();
        let name = if rest.starts_with("[*]") {
            self.col += 3;
            Name::Star
        } else {
            let id = self.word("a state")?;
            if id.ends_with('@') && self.peek() == b'{' {
                return self.unsupported("the `@{ ... }` form is not supported yet");
            }
            Name::Id(id.to_owned())
        };
        let class = if self.rest().starts_with(":::") {
            self.col += 3;
            Some(self.word("a class name after `:::`")?.to_owned())
        } else {
            None
        };
        Ok((name, class))
    }

    fn word(&mut self, what: &str) -> Result<&'a str, Error> {
        let rest = self.rest();
        let n = rest.as_bytes().iter().take_while(|&&c| !ends_id(c)).count();
        if n == 0 {
            if rest.starts_with("\"`") {
                return self.unsupported("Markdown strings are not supported yet");
            }
            return self.fail(format!("expected {what}, found {}", self.found()));
        }
        self.col += n;
        Ok(&rest[..n])
    }

    /// The state an end of a transition names.
    fn end(&mut self, name: Name, class: Option<String>, start: bool) -> usize {
        let state = match name {
            Name::Star => {
                let id = self.star(start);
                let kind = if start {
                    StateKind::Start
                } else {
                    StateKind::End
                };
                self.touch(&id, kind)
            }
            Name::Id(id) => self.touch(&id, StateKind::State),
        };
        self.give_class(state, class);
        state
    }

    fn give_class(&mut self, state: usize, class: Option<String>) {
        if let Some(class) = class {
            let id = self.states[state].id.clone();
            self.looks.entry(id).or_default().classes.push(class);
        }
    }

    // ---- statements -------------------------------------------------------------

    fn statement(&mut self) -> Result<(), Error> {
        let rest = self.rest();
        if rest.starts_with('}') {
            if self.stack.pop().is_none() {
                return self.fail("`}` closes nothing: no composite state is open");
            }
            self.col += 1;
            return Ok(());
        }
        if rest.starts_with("-->") {
            return self.fail("a transition needs a state before `-->`");
        }
        if rest.starts_with("--") {
            return self.unsupported("concurrent regions (`--`) are not supported yet");
        }
        if self.keyword("state") && rest.len() > 5 {
            self.col += 5;
            self.skip_blanks();
            return self.state();
        }
        if self.keyword("note") && rest.len() > 4 {
            self.col += 4;
            self.skip_blanks();
            return self.note();
        }
        if self.keyword("direction") {
            self.col += 9;
            self.skip_blanks();
            return self.direction();
        }
        if self.keyword("classDef") {
            self.col += 8;
            return self.class_def();
        }
        if self.keyword("class") {
            self.col += 5;
            return self.class();
        }
        if self.keyword("style") {
            self.col += 5;
            return self.style();
        }
        let scale = self.keyword("scale")
            && rest[5..]
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit());
        if scale || rest.starts_with("hide empty description") {
            self.next_line();
            return Ok(());
        }
        for word in ["accTitle", "accDescr"] {
            if let Some(after) = rest.strip_prefix(word) {
                let after = after.trim_start();
                if after.starts_with(':') {
                    self.next_line();
                    return Ok(());
                }
                if word == "accDescr" && after.starts_with('{') {
                    return self.skip_braces();
                }
            }
        }
        for word in ["click", "link", "callback", "title"] {
            if self.keyword(word) {
                // A state may have one of these names: then a transition or a
                // description follows.
                let after = rest[word.len()..].trim_start();
                if !after.is_empty() && !after.starts_with("-->") && !after.starts_with(':') {
                    self.next_line();
                    return Ok(());
                }
            }
        }
        self.plain()
    }

    /// `accDescr { ... }`, over as many lines as it takes.
    fn skip_braces(&mut self) -> Result<(), Error> {
        let opened = self.line();
        while self.at < self.lines.len() {
            let rest = self.rest();
            match rest.find('}') {
                Some(close) => {
                    self.col += close + 1;
                    return Ok(());
                }
                None => self.next_line(),
            }
        }
        Err(Error::parse(opened, "`accDescr {` is not closed"))
    }

    /// `a`, `a : text`, `a --> b` and `a --> b : text`.
    fn plain(&mut self) -> Result<(), Error> {
        let (name, class) = self.name()?;
        self.skip_blanks();
        let rest = self.rest();
        if rest.starts_with("-->") {
            let from = self.end(name, class, true);
            self.col += 3;
            self.skip_blanks();
            if self.rest().is_empty() {
                return self.fail("expected a state after `-->`, found the end of the line");
            }
            let (name, class) = self.name()?;
            let to = self.end(name, class, false);
            self.skip_blanks();
            let mut label = None;
            if self.peek() == b':' {
                self.col += 1;
                let raw = self.take_line();
                let text = self.shown_at(raw, 1)?;
                if !text.is_empty() {
                    label = Some(text);
                }
            }
            self.transitions.push(Transition {
                from: self.states[from].id.clone(),
                to: self.states[to].id.clone(),
                label,
            });
            return Ok(());
        }
        if rest.starts_with("--") || rest.starts_with('-') {
            return self.fail(format!(
                "expected `-->` between two states, found {}",
                self.found()
            ));
        }
        let Name::Id(id) = name else {
            return self.fail("`[*]` stands only at an end of a transition");
        };
        let state = self.touch(&id, StateKind::State);
        self.give_class(state, class);
        if self.peek() == b':' {
            self.col += 1;
            let raw = self.take_line();
            let text = self.shown_at(raw, 1)?;
            self.states[state].descriptions.push(text);
        }
        Ok(())
    }

    /// `shown` for a text whose line the cursor has left, `back` lines ago.
    fn shown_at(&mut self, raw: &str, back: usize) -> Result<String, Error> {
        self.at -= back;
        let text = self.shown(raw);
        self.at += back;
        text
    }

    /// After `state`: `Name`, `Name <<choice>>`, `"Text" as Name`, each with or
    /// without a body.
    fn state(&mut self) -> Result<(), Error> {
        let mut alias = None;
        if self.peek() == b'"' {
            let rest = self.rest();
            let Some(close) = rest[1..].find('"') else {
                return self.fail("the text of the state is not closed: `\"` is missing");
            };
            let text = self.shown(&rest[..close + 2])?;
            self.col += close + 2;
            self.skip_blanks();
            if !self.keyword("as") {
                return self.fail(format!(
                    "expected `as` and a name after the state's text, found {}",
                    self.found()
                ));
            }
            self.col += 2;
            self.skip_blanks();
            alias = Some(text);
        }
        if self.rest().starts_with("[*]") {
            return self.fail("`[*]` cannot be declared: it stands only at an end of a transition");
        }
        let (name, class) = self.name()?;
        let Name::Id(id) = name else {
            return self.fail("expected the name of a state");
        };
        let state = self.touch(&id, StateKind::State);
        self.give_class(state, class);
        if let Some(text) = alias {
            self.states[state].alias = Some(text);
        }
        self.skip_blanks();
        let rest = self.rest();
        let marks = [
            ("<<choice>>", StateKind::Choice),
            ("[[choice]]", StateKind::Choice),
            ("<<fork>>", StateKind::Fork),
            ("[[fork]]", StateKind::Fork),
            ("<<join>>", StateKind::Join),
            ("[[join]]", StateKind::Join),
        ];
        if let Some((mark, kind)) = marks.iter().find(|(mark, _)| rest.starts_with(mark)) {
            if self.states[state].kind != StateKind::Composite {
                self.states[state].kind = *kind;
            }
            self.col += mark.len();
            self.skip_blanks();
        } else if rest.starts_with("<<") || rest.starts_with("[[") {
            return self.fail(format!(
                "expected `<<choice>>`, `<<fork>>` or `<<join>>`, found {}",
                self.found()
            ));
        }
        if self.peek() == b'{' {
            if self.stack.len() >= MAX_DEPTH {
                return self.unsupported(format!(
                    "composite states nested more than {MAX_DEPTH} deep are not supported"
                ));
            }
            self.stack.push((state, self.line()));
            self.states[state].kind = StateKind::Composite;
            self.col += 1;
        }
        Ok(())
    }

    /// After `note`: `left of Name : text`, or the lines up to `end note`.
    fn note(&mut self) -> Result<(), Error> {
        if self.peek() == b'"' {
            return self
                .unsupported("floating notes (`note \"text\" as name`) are not supported yet");
        }
        let placement = if self.keyword("left") {
            self.col += 4;
            StateNotePlacement::Left
        } else if self.keyword("right") {
            self.col += 5;
            StateNotePlacement::Right
        } else {
            return self.fail(format!(
                "expected `left of` or `right of` after `note`, found {}",
                self.found()
            ));
        };
        self.skip_blanks();
        if !self.keyword("of") {
            return self.fail(format!("expected `of`, found {}", self.found()));
        }
        self.col += 2;
        self.skip_blanks();
        if self.rest().starts_with("[*]") {
            return self.fail("a note cannot be attached to `[*]`");
        }
        let id = self.word("the state the note is for")?;
        let state = self.touch(id, StateKind::State);
        self.skip_blanks();
        let text = if self.peek() == b':' {
            self.col += 1;
            let raw = self.take_line();
            self.shown_at(raw, 1)?
        } else if self.rest().is_empty() || self.rest().starts_with("%%") {
            let opened = self.line();
            self.next_line();
            let mut lines: Vec<&str> = Vec::new();
            loop {
                if self.at >= self.lines.len() {
                    return Err(Error::parse(
                        opened,
                        "the note is not closed: `end note` is missing",
                    ));
                }
                let line = self.take_line().trim();
                if let Some(before) = line.strip_suffix("end note") {
                    if !before.trim().is_empty() {
                        lines.push(before.trim());
                    }
                    break;
                }
                lines.push(line);
            }
            let raw = lines.join("\n");
            self.shown_at(&raw, 1)?
        } else {
            return self.fail(format!(
                "expected `:` and the note's text, found {}",
                self.found()
            ));
        };
        self.notes.push(StateNote {
            state: self.states[state].id.clone(),
            placement,
            text,
        });
        Ok(())
    }

    fn direction(&mut self) -> Result<(), Error> {
        let rest = self.rest();
        let n = rest
            .as_bytes()
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        let direction = match &rest[..n] {
            "TB" | "TD" => Direction::TB,
            "BT" => Direction::BT,
            "LR" => Direction::LR,
            "RL" => Direction::RL,
            _ => {
                return self.fail(format!(
                    "expected a direction (TB, TD, BT, LR or RL), found {}",
                    self.found()
                ))
            }
        };
        self.col += n;
        // Inside a composite it is read and not used.
        if self.stack.is_empty() {
            self.direction = direction;
        }
        Ok(())
    }

    /// The rest of a `classDef`, `class` or `style` line, without a comment after it.
    fn tail(&mut self) -> &'a str {
        let rest = self.take_line();
        let rest = match rest.find("%%") {
            Some(at) => &rest[..at],
            None => rest,
        };
        rest.trim().trim_end_matches(';').trim_end()
    }

    /// `fill:#f9f,stroke:#333` as its pieces.
    fn styles(&mut self, text: &str, back: usize) -> Result<Vec<String>, Error> {
        let pieces: Vec<String> = text
            .split([',', ';'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect();
        if pieces.is_empty() {
            self.at -= back;
            let e = self.fail("expected a style such as `fill:#f9f`");
            self.at += back;
            return e;
        }
        Ok(pieces)
    }

    /// The line's first word and what follows it.
    fn head_and_rest(&mut self, what: &str) -> Result<(&'a str, &'a str), Error> {
        let tail = self.tail();
        match tail.split_once(|c: char| c.is_whitespace()) {
            Some((head, rest)) if !rest.trim().is_empty() => Ok((head, rest.trim())),
            _ => {
                self.at -= 1;
                let e = self.fail(format!("expected {what}"));
                self.at += 1;
                e
            }
        }
    }

    fn class_def(&mut self) -> Result<(), Error> {
        let (names, styles) = self.head_and_rest("`classDef name property:value`")?;
        let styles = self.styles(styles, 1)?;
        for name in names.split(',').filter(|n| !n.is_empty()) {
            self.class_defs
                .entry(name.to_owned())
                .or_default()
                .extend(styles.iter().cloned());
        }
        Ok(())
    }

    fn class(&mut self) -> Result<(), Error> {
        let tail = self.tail();
        // The ids may have blanks after their commas; the last word is the class.
        let Some((ids, class)) = tail.rsplit_once(|c: char| c.is_whitespace()) else {
            self.at -= 1;
            let e = self.fail("expected `class state1,state2 name`");
            self.at += 1;
            return e;
        };
        for id in ids.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            self.looks
                .entry(id.to_owned())
                .or_default()
                .classes
                .push(class.to_owned());
        }
        Ok(())
    }

    fn style(&mut self) -> Result<(), Error> {
        let (ids, styles) = self.head_and_rest("`style state property:value`")?;
        let styles = self.styles(styles, 1)?;
        for id in ids.split(',').filter(|i| !i.is_empty()) {
            self.looks
                .entry(id.to_owned())
                .or_default()
                .styles
                .extend(styles.iter().cloned());
        }
        Ok(())
    }

    // ---- the structure ----------------------------------------------------------

    fn finish(self) -> State {
        fn apply(into: &mut Styles, pieces: &[String]) {
            for piece in pieces {
                if let Some((name, value)) = piece.split_once(':') {
                    let name = name.trim();
                    if !name.is_empty() {
                        into.insert(name.to_owned(), value.trim().to_owned());
                    }
                }
            }
        }
        let default = self.class_defs.get("default");
        let ids: Vec<String> = self.states.iter().map(|s| s.id.clone()).collect();
        let states = self
            .states
            .into_iter()
            .map(|s| {
                let look = self.looks.get(&s.id);
                let mut style = Styles::new();
                if let Some(default) = default {
                    apply(&mut style, default);
                }
                let classes = look.map(|l| l.classes.clone()).unwrap_or_default();
                for class in &classes {
                    if let Some(pieces) = self.class_defs.get(class) {
                        apply(&mut style, pieces);
                    }
                }
                if let Some(look) = look {
                    apply(&mut style, &look.styles);
                }
                let mut descriptions = s.descriptions;
                let label = if matches!(s.kind, StateKind::Start | StateKind::End) {
                    String::new()
                } else if let Some(alias) = s.alias {
                    alias
                } else if descriptions.len() == 1 {
                    descriptions.remove(0)
                } else {
                    s.id.clone()
                };
                StateNode {
                    id: s.id,
                    label,
                    descriptions,
                    kind: s.kind,
                    parent: s.parent.map(|p| ids[p].clone()),
                    classes,
                    style,
                }
            })
            .collect();
        State {
            direction: self.direction,
            states,
            transitions: self.transitions,
            notes: self.notes,
        }
    }
}
