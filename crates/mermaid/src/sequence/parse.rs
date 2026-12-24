//! The sequence diagram's parser: source lines to the structure. Written by hand
//! against the behaviour of upstream Mermaid (06, MM1); nothing here is ported.
//!
//! A line holds one or more statements separated by `;`. A `#` that does not start an
//! entity code (`#35;`, `#quot;`) and a `%%` at the start of a statement begin a
//! comment that runs to the end of the line. The first word of a statement decides
//! what it is, without regard to case, as upstream's lexer does; a statement that
//! starts with no keyword is a message.

use std::collections::HashMap;

use crate::source::Source;
use crate::structure::{
    Block, BlockKind, Error, Item, Message, MessageHead, MessageLine, Note, NotePlacement,
    Participant, ParticipantBox, ParticipantKind, Section, Sequence,
};

/// Blocks nested deeper than this are refused: the structure is walked recursively
/// when it is written and laid out.
pub(super) const MAX_DEPTH: usize = 64;

/// The arrows of a message, longest first so that a prefix never wins.
const ARROWS: &[(&str, MessageLine, MessageHead)] = &[
    ("<<-->>", MessageLine::Dotted, MessageHead::Both),
    ("<<->>", MessageLine::Solid, MessageHead::Both),
    ("-->>", MessageLine::Dotted, MessageHead::Arrow),
    ("->>", MessageLine::Solid, MessageHead::Arrow),
    ("--x", MessageLine::Dotted, MessageHead::Cross),
    ("--)", MessageLine::Dotted, MessageHead::Open),
    ("-->", MessageLine::Dotted, MessageHead::None),
    ("-x", MessageLine::Solid, MessageHead::Cross),
    ("-)", MessageLine::Solid, MessageHead::Open),
    ("->", MessageLine::Solid, MessageHead::None),
];

/// Characters that end a participant's name in a message.
const NAME_STOP: &[char] = &['+', '<', '=', '>', ':', ',', ';'];

struct Open {
    kind: BlockKind,
    line: usize,
    sections: Vec<Section>,
}

#[derive(Default)]
struct Parser {
    participants: Vec<Participant>,
    index: HashMap<String, usize>,
    boxes: Vec<ParticipantBox>,
    /// The box each participant is in.
    boxed: HashMap<String, usize>,
    /// The line of the `box` that is open.
    open_box: Option<usize>,
    autonumber: bool,
    items: Vec<Item>,
    stack: Vec<Open>,
    /// Blocks opened beyond `MAX_DEPTH`: only their kinds are kept, so that their
    /// `else`, `and`, `option` and `end` are still checked.
    overflow: Vec<BlockKind>,
    /// The line of the first block that was too deep.
    too_deep: Option<usize>,
    /// How many activations each participant has open.
    active: HashMap<String, usize>,
    /// The line of an `accDescr {` whose `}` has not come yet.
    in_descr: Option<usize>,
}

pub fn parse(src: &Source<'_>) -> Result<Sequence, Error> {
    let mut p = Parser::default();
    let header = src.header.1.trim_start();
    let rest = header
        .char_indices()
        .find(|&(_, c)| c.is_whitespace() || c == ';')
        .map_or("", |(i, _)| &header[i..]);
    p.line(src.header.0, rest)?;
    for &(n, raw) in &src.lines {
        p.line(n, raw)?;
    }
    p.finish()
}

/// Whether `s`, which starts with `#`, starts with an entity code (`#35;`,
/// `#quot;`); its length if so.
fn entity_len(s: &str) -> Option<usize> {
    let word = s[1..]
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    (word > 0 && s.as_bytes().get(1 + word) == Some(&b';')).then_some(word + 2)
}

/// The statements of one line.
fn statements(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    loop {
        if i == start && line[start..].trim_start().starts_with("%%") {
            return out;
        }
        match bytes.get(i) {
            None => {
                out.push(&line[start..]);
                return out;
            }
            Some(b'#') => match entity_len(&line[i..]) {
                Some(len) => i += len,
                None => {
                    out.push(&line[start..i]);
                    return out;
                }
            },
            Some(b';') => {
                out.push(&line[start..i]);
                i += 1;
                start = i;
            }
            Some(_) => i += 1,
        }
    }
}

/// The text rules: trimmed, `<br>` forms as a line break, entity codes decoded.
pub(super) fn text(s: &str) -> String {
    let s = s.trim();
    if !s.contains(['<', '#']) {
        return s.to_owned();
    }
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut plain = 0;
    while i < bytes.len() {
        let taken = match bytes[i] {
            b'<' => br_len(&bytes[i..]).map(|len| (len, "\n".to_owned())),
            b'#' => entity_len(&s[i..]).and_then(|len| {
                decode_entity(&s[i + 1..i + len - 1]).map(|decoded| (len, decoded))
            }),
            _ => None,
        };
        match taken {
            Some((len, replacement)) => {
                out.push_str(&s[plain..i]);
                out.push_str(&replacement);
                i += len;
                plain = i;
            }
            None => i += 1,
        }
    }
    out.push_str(&s[plain..]);
    out
}

/// The length of a `<br>`, `<br/>` or `<br />` at the start of `b`.
fn br_len(b: &[u8]) -> Option<usize> {
    if b.len() < 4 || !b[1..3].eq_ignore_ascii_case(b"br") {
        return None;
    }
    let mut i = 3;
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    if b.get(i) == Some(&b'/') {
        i += 1;
    }
    (b.get(i) == Some(&b'>')).then_some(i + 1)
}

/// What the entity code `#<code>;` stands for: a character number or a name.
fn decode_entity(code: &str) -> Option<String> {
    if code.bytes().all(|b| b.is_ascii_digit()) {
        let c = code.parse::<u32>().ok().and_then(char::from_u32)?;
        return (c != '\0').then(|| c.to_string());
    }
    let reference = format!("&{code};");
    let decoded = diagrove_text::html::decode_entities(&reference, false);
    (decoded != reference).then_some(decoded)
}

/// Splits a statement into its first word and the rest.
fn first_word(s: &str) -> (&str, &str) {
    let end = s
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || b == b'_'))
        .unwrap_or(s.len());
    s.split_at(end)
}

/// Where the participant's name that starts at `start` ends, as upstream's lexer
/// reads it: a name holds no `+ < = > : , ;`, and a `-` only when it does not begin an
/// arrow.
fn name_end(s: &str, start: usize) -> usize {
    let mut i = start;
    while let Some(c) = s[i..].chars().next() {
        if NAME_STOP.contains(&c) {
            break;
        }
        if c != '-' {
            i += c.len_utf8();
            continue;
        }
        let here = &s[i..];
        if ["-x", "--x", "-)", "--)"]
            .iter()
            .any(|a| here.starts_with(a))
        {
            break;
        }
        let after = i + here.bytes().take_while(|&b| b == b'-').count();
        match s[after..].chars().next() {
            Some(c) if !NAME_STOP.contains(&c) => i = after,
            _ => break,
        }
    }
    i
}

/// Removes `word` from the start of `s`, without regard to case, when a word ends
/// there.
fn strip_word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
    let (first, rest) = first_word(s);
    first.eq_ignore_ascii_case(word).then_some(rest)
}

impl Parser {
    fn line(&mut self, n: usize, raw: &str) -> Result<(), Error> {
        let mut raw = raw;
        if self.in_descr.is_some() {
            match raw.find('}') {
                Some(end) => {
                    self.in_descr = None;
                    raw = &raw[end + 1..];
                }
                None => return Ok(()),
            }
        }
        for s in statements(raw) {
            let s = s.trim();
            if !s.is_empty() {
                self.statement(n, s)?;
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<Sequence, Error> {
        if let Some(line) = self.in_descr {
            return Err(Error::parse(line, "this accDescr block is not closed"));
        }
        let unclosed_block = self.stack.first().map(|o| (o.line, o.kind));
        match (self.open_box, unclosed_block) {
            (Some(b), Some((line, _))) if b < line => {
                return Err(Error::parse(b, "this box is not closed with end"));
            }
            (_, Some((line, kind))) => {
                return Err(Error::parse(
                    line,
                    format!("this {} block is not closed with end", keyword(kind)),
                ));
            }
            (Some(b), None) => return Err(Error::parse(b, "this box is not closed with end")),
            (None, None) => {}
        }
        if let Some(line) = self.too_deep {
            return Err(Error::unsupported(
                line,
                format!("blocks nested more than {MAX_DEPTH} deep are not supported"),
            ));
        }
        Ok(Sequence {
            participants: std::mem::take(&mut self.participants),
            boxes: std::mem::take(&mut self.boxes),
            autonumber: self.autonumber,
            items: std::mem::take(&mut self.items),
        })
    }

    fn statement(&mut self, n: usize, s: &str) -> Result<(), Error> {
        let (word, rest) = first_word(s);
        let word = word.to_ascii_lowercase();
        if self.open_box.is_some() && !matches!(word.as_str(), "participant" | "actor" | "end") {
            return Err(match word.as_str() {
                "box" => Error::parse(n, "a box cannot be inside a box"),
                "create" => unsupported(n, "create"),
                _ => Error::parse(n, "only participants can be declared inside a box"),
            });
        }
        match word.as_str() {
            "participant" => self.declare(n, rest, ParticipantKind::Participant),
            "actor" => self.declare(n, rest, ParticipantKind::Actor),
            "box" => {
                self.open_box = Some(n);
                self.boxes.push(box_header(rest));
                Ok(())
            }
            "end" => self.end(n, rest),
            "loop" => self.open(n, BlockKind::Loop, rest),
            "alt" => self.open(n, BlockKind::Alt, rest),
            "opt" => self.open(n, BlockKind::Opt, rest),
            "par" => self.open(n, BlockKind::Par, rest),
            "critical" => self.open(n, BlockKind::Critical, rest),
            "break" => self.open(n, BlockKind::Break, rest),
            "rect" => self.open(n, BlockKind::Rect, rest),
            "else" => self.section(n, BlockKind::Alt, "else", rest),
            "and" => self.section(n, BlockKind::Par, "and", rest),
            "option" => self.section(n, BlockKind::Critical, "option", rest),
            "autonumber" => self.autonumber(n, rest),
            "activate" => {
                let id = self.named(n, rest, "activate")?;
                *self.active.entry(id.clone()).or_default() += 1;
                self.push(Item::Activate(id));
                Ok(())
            }
            "deactivate" => {
                let id = self.named(n, rest, "deactivate")?;
                self.deactivate(n, &id)?;
                self.push(Item::Deactivate(id));
                Ok(())
            }
            "note" => self.note(n, rest),
            "title" => Ok(()),
            "acctitle" if rest.trim_start().starts_with(':') => Ok(()),
            "accdescr" if rest.trim_start().starts_with(':') => Ok(()),
            "accdescr" if rest.trim_start().starts_with('{') => {
                if !rest.contains('}') {
                    self.in_descr = Some(n);
                }
                Ok(())
            }
            "create" | "destroy" | "link" | "links" | "properties" | "details" | "par_over" => {
                Err(unsupported(n, &word))
            }
            _ => self.message(n, s),
        }
    }

    /// The items the next statement is added to.
    fn push(&mut self, item: Item) {
        match self.stack.last_mut() {
            // Inside a block that is too deep nothing is kept: the source is refused.
            Some(_) if !self.overflow.is_empty() => {}
            Some(open) => match open.sections.last_mut() {
                Some(section) => section.items.push(item),
                None => unreachable!("an open block has a section"),
            },
            None => self.items.push(item),
        }
    }

    /// The participant `id`, declared by this mention when it is new.
    fn mention(&mut self, id: &str) {
        if !self.index.contains_key(id) {
            self.index.insert(id.to_owned(), self.participants.len());
            self.participants.push(Participant {
                id: id.to_owned(),
                label: id.to_owned(),
                kind: ParticipantKind::Participant,
            });
        }
    }

    fn declare(&mut self, n: usize, rest: &str, kind: ParticipantKind) -> Result<(), Error> {
        let rest = rest.trim();
        if rest.contains("@{") {
            return Err(Error::unsupported(
                n,
                "a participant's @{ ... } settings are not supported yet",
            ));
        }
        // The id runs up to the first ` as `; the alias is the rest of the line.
        let lower = rest.to_ascii_lowercase();
        let alias_at = lower.match_indices("as").map(|(i, _)| i).find(|&i| {
            let before = lower[..i].chars().next_back();
            let after = lower[i + 2..].chars().next();
            i > 0
                && before.is_some_and(char::is_whitespace)
                && after.is_some_and(char::is_whitespace)
        });
        let (id, alias) = match alias_at {
            Some(i) => (rest[..i].trim(), Some(text(&rest[i + 2..]))),
            None => (rest, None),
        };
        if id.is_empty() {
            return Err(Error::parse(n, "a participant needs a name"));
        }
        if let Some(c) = id.chars().find(|c| [':', ',', '<', '>'].contains(c)) {
            return Err(Error::parse(
                n,
                format!("a participant's name cannot hold {c:?}"),
            ));
        }
        match self.index.get(id) {
            // A later declaration keeps the kind and may give a new alias.
            Some(&i) => {
                if let Some(alias) = alias {
                    self.participants[i].label = alias;
                }
            }
            None => {
                self.index.insert(id.to_owned(), self.participants.len());
                self.participants.push(Participant {
                    id: id.to_owned(),
                    label: alias.unwrap_or_else(|| id.to_owned()),
                    kind,
                });
            }
        }
        if self.open_box.is_some() {
            let current = self.boxes.len() - 1;
            match self.boxed.get(id) {
                Some(&b) if b != current => {
                    return Err(Error::parse(
                        n,
                        format!("participant {id:?} is already in another box"),
                    ));
                }
                Some(_) => {}
                None => {
                    self.boxed.insert(id.to_owned(), current);
                    self.boxes[current].participants.push(id.to_owned());
                }
            }
        }
        Ok(())
    }

    fn end(&mut self, n: usize, rest: &str) -> Result<(), Error> {
        if !rest.trim().is_empty() {
            return Err(Error::parse(n, "nothing can follow end on its line"));
        }
        if self.open_box.take().is_some() {
            return Ok(());
        }
        if self.overflow.pop().is_some() {
            return Ok(());
        }
        let Some(open) = self.stack.pop() else {
            return Err(Error::parse(n, "end without a block to close"));
        };
        self.push(Item::Block(Block {
            kind: open.kind,
            sections: open.sections,
        }));
        Ok(())
    }

    fn open(&mut self, n: usize, kind: BlockKind, rest: &str) -> Result<(), Error> {
        if self.stack.len() >= MAX_DEPTH {
            self.too_deep.get_or_insert(n);
            self.overflow.push(kind);
            return Ok(());
        }
        self.stack.push(Open {
            kind,
            line: n,
            sections: vec![Section {
                label: text(rest),
                items: Vec::new(),
            }],
        });
        Ok(())
    }

    fn section(&mut self, n: usize, kind: BlockKind, word: &str, rest: &str) -> Result<(), Error> {
        let innermost = self
            .overflow
            .last()
            .copied()
            .or_else(|| self.stack.last().map(|o| o.kind));
        if innermost != Some(kind) {
            return Err(Error::parse(
                n,
                format!("{word} outside {} block", article(kind)),
            ));
        }
        if self.overflow.is_empty() {
            if let Some(open) = self.stack.last_mut() {
                open.sections.push(Section {
                    label: text(rest),
                    items: Vec::new(),
                });
            }
        }
        Ok(())
    }

    fn autonumber(&mut self, n: usize, rest: &str) -> Result<(), Error> {
        let words: Vec<&str> = rest.split_whitespace().collect();
        let number = |w: &&str| w.parse::<f64>().is_ok_and(f64::is_finite);
        self.autonumber = match words.as_slice() {
            [] => true,
            [w] if w.eq_ignore_ascii_case("off") => false,
            [start] if number(start) => true,
            [start, step] if number(start) && number(step) => true,
            [start, step, w] if number(start) && number(step) && w.eq_ignore_ascii_case("off") => {
                false
            }
            _ => {
                return Err(Error::parse(
                    n,
                    "autonumber takes a start, a start and a step, or off",
                ));
            }
        };
        Ok(())
    }

    /// The participant an `activate` or `deactivate` names.
    fn named(&mut self, n: usize, rest: &str, word: &str) -> Result<String, Error> {
        let id = rest.trim();
        if id.is_empty() {
            return Err(Error::parse(n, format!("{word} needs a participant")));
        }
        self.mention(id);
        Ok(id.to_owned())
    }

    fn deactivate(&mut self, n: usize, id: &str) -> Result<(), Error> {
        match self.active.get_mut(id) {
            Some(count) if *count > 0 => {
                *count -= 1;
                Ok(())
            }
            _ => Err(Error::parse(
                n,
                format!("{id:?} is deactivated without being active"),
            )),
        }
    }

    fn note(&mut self, n: usize, rest: &str) -> Result<(), Error> {
        let rest = rest.trim_start();
        let side = |word| {
            strip_word(rest, word).and_then(|r| {
                strip_word(r.trim_start(), "of").filter(|_| r.starts_with(char::is_whitespace))
            })
        };
        let (placement, rest) = if let Some(r) = side("left") {
            (NotePlacement::Left, r)
        } else if let Some(r) = side("right") {
            (NotePlacement::Right, r)
        } else if let Some(r) = strip_word(rest, "over") {
            (NotePlacement::Over, r)
        } else {
            return Err(Error::parse(
                n,
                "a note is left of, right of or over a participant",
            ));
        };
        let Some((names, body)) = rest.split_once(':') else {
            return Err(Error::parse(n, "a note needs a colon and its text"));
        };
        let names: Vec<&str> = names.split(',').map(str::trim).collect();
        if names.iter().any(|name| name.is_empty()) {
            return Err(Error::parse(n, "a note needs a participant"));
        }
        let allowed = if placement == NotePlacement::Over {
            2
        } else {
            1
        };
        if names.len() > allowed {
            return Err(Error::parse(
                n,
                if allowed == 2 {
                    "a note is over one or two participants"
                } else {
                    "a note is beside one participant"
                },
            ));
        }
        for name in &names {
            self.mention(name);
        }
        self.push(Item::Note(Note {
            placement,
            participants: names.into_iter().map(str::to_owned).collect(),
            text: body_text(body),
        }));
        Ok(())
    }

    fn message(&mut self, n: usize, s: &str) -> Result<(), Error> {
        let from_end = name_end(s, 0);
        let from = s[..from_end].trim();
        let rest = &s[from_end..];
        let Some(&(arrow, line, head)) = ARROWS.iter().find(|(a, _, _)| rest.starts_with(a)) else {
            let seen: String = rest
                .chars()
                .take_while(|c| !c.is_whitespace())
                .take(8)
                .collect();
            return Err(Error::parse(
                n,
                if seen.is_empty() || seen.starts_with(':') {
                    "not a statement of a sequence diagram".to_owned()
                } else {
                    format!("unknown arrow {seen:?}")
                },
            ));
        };
        if from.is_empty() {
            return Err(Error::parse(n, "a message needs a sender"));
        }
        let mut rest = rest[arrow.len()..].trim_start();
        let (activate, deactivate) = match rest.chars().next() {
            Some('+') => (true, false),
            Some('-') => (false, true),
            _ => (false, false),
        };
        if activate || deactivate {
            rest = &rest[1..];
        }
        let to_end = name_end(rest, 0);
        let to = rest[..to_end].trim();
        let Some(body) = rest[to_end..].strip_prefix(':') else {
            return Err(Error::parse(
                n,
                if rest[to_end..].is_empty() {
                    "a message needs a colon and its text".to_owned()
                } else {
                    let seen: String = rest[to_end..].chars().take(8).collect();
                    format!("unknown arrow or receiver near {seen:?}")
                },
            ));
        };
        if to.is_empty() {
            return Err(Error::parse(n, "a message needs a receiver"));
        }
        self.mention(from);
        self.mention(to);
        if activate {
            *self.active.entry(to.to_owned()).or_default() += 1;
        }
        if deactivate {
            self.deactivate(n, from)?;
        }
        self.push(Item::Message(Message {
            from: from.to_owned(),
            to: to.to_owned(),
            text: body_text(body),
            line,
            head,
            activate,
            deactivate,
        }));
        Ok(())
    }
}

/// The text after a colon: a leading `wrap:` or `nowrap:` is a setting, not text.
fn body_text(body: &str) -> String {
    let body = body.trim_start();
    let body = ["nowrap:", "wrap:"]
        .iter()
        .find_map(|w| {
            body.get(..w.len())
                .filter(|head| head.eq_ignore_ascii_case(w))
                .map(|_| &body[w.len()..])
        })
        .unwrap_or(body);
    text(body)
}

/// A box's colour and label: a first word that is a colour is the colour, the rest
/// the label.
fn box_header(rest: &str) -> ParticipantBox {
    let rest = rest.trim();
    let lower = rest.to_ascii_lowercase();
    let function = ["rgba", "rgb", "hsla", "hsl"].iter().any(|f| {
        lower
            .strip_prefix(f)
            .is_some_and(|r| r.trim_start().starts_with('('))
    });
    let split = if function {
        rest.rfind(')').map(|i| i + 1)
    } else {
        let (word, _) = first_word(rest);
        let is_colour = word.eq_ignore_ascii_case("transparent")
            || (word.chars().all(|c| c.is_ascii_alphabetic())
                && diagrove_style::Color::parse(word).is_some());
        (is_colour && !word.is_empty()).then_some(word.len())
    };
    let (color, label) = match split {
        Some(i) => (Some(rest[..i].to_owned()), text(&rest[i..])),
        None => (None, text(rest)),
    };
    ParticipantBox {
        label: (!label.is_empty()).then_some(label),
        color,
        participants: Vec::new(),
    }
}

fn unsupported(n: usize, word: &str) -> Error {
    Error::unsupported(n, format!("{word} is not supported yet"))
}

fn keyword(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Loop => "loop",
        BlockKind::Alt => "alt",
        BlockKind::Opt => "opt",
        BlockKind::Par => "par",
        BlockKind::Critical => "critical",
        BlockKind::Break => "break",
        BlockKind::Rect => "rect",
    }
}

fn article(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Alt => "an alt",
        BlockKind::Par => "a par",
        _ => "a critical",
    }
}
