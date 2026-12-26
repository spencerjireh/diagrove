//! The ER diagram parser (06, "Structure: ER diagram"), written by hand line by line.
//! The contract says what the structure is; where it is silent the source is read as
//! upstream Mermaid 13.0.0 reads it. No grammar or code is taken from upstream. It
//! stops at the first thing that is wrong.

use std::collections::HashMap;

use crate::class::shared::{
    class_def, direction, find_outside_quotes, ignored, keyword, quoted, shown, strip_comment,
    style_pieces, ClassDefs, Ignored,
};
use crate::source::Source;
use crate::structure::{Attribute, Cardinality, Direction, Entity, Er, Error, Relationship};

struct Entry {
    id: String,
    label: Option<String>,
    attributes: Vec<Attribute>,
    classes: Vec<String>,
    styles: Vec<String>,
}

enum State {
    Body(usize),
    /// `accDescr { ... }`.
    Ignored,
}

#[derive(Default)]
struct Parser {
    direction: Option<Direction>,
    entities: Vec<Entry>,
    entity_at: HashMap<String, usize>,
    relationships: Vec<Relationship>,
    defs: ClassDefs,
    /// What is open, with the line that opened it.
    open: Option<(State, usize)>,
}

/// The first words of the cardinalities and lines upstream also takes as words.
const WORDS: &[&str] = &[
    "one",
    "zero",
    "only",
    "many",
    "to",
    "optionally",
    "1",
    "0",
    "1+",
    "0+",
];

fn blank(text: &str) -> bool {
    strip_comment(text).trim().is_empty()
}

fn found(text: &str) -> String {
    let t: String = text.trim().chars().take(16).collect();
    if t.is_empty() {
        "the end of the line".to_owned()
    } else {
        format!("{t:?}")
    }
}

fn trailing<T>(text: &str, line: usize) -> Result<T, Error> {
    Err(Error::parse(line, format!("unexpected {}", found(text))))
}

/// A refusal where a mark or a line of a relationship was expected: written as a
/// word it is not built yet, anything else is wrong.
fn no_mark<T>(text: &str, what: &str, line: usize) -> Result<T, Error> {
    let t = text.trim_start();
    let word_end = t
        .find(|c: char| !(c.is_alphanumeric() || c == '+'))
        .unwrap_or(t.len());
    let word = &t[..word_end];
    if WORDS.contains(&word) || (word == "many" && t[word_end..].starts_with('(')) {
        return Err(Error::unsupported(
            line,
            "cardinalities and lines written as words are not supported yet",
        ));
    }
    Err(Error::parse(
        line,
        format!("expected {what}, found {}", found(t)),
    ))
}

/// The end of a bare entity name at the start of `text`.
fn bare_end(text: &str) -> usize {
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, c)| c);
        let stop = c.is_whitespace()
            || matches!(c, '"' | '[' | ']' | '{' | '}' | ':' | '|' | '`' | '@')
            // Two are a line.
            || ((c == '-' || c == '.') && next == Some(c));
        if stop {
            return i;
        }
    }
    text.len()
}

pub(super) fn parse(src: &Source<'_>) -> Result<Er, Error> {
    let (header_line, header) = src.header;
    let after = header.trim_start();
    let word_end = after
        .find(|c: char| c.is_whitespace() || c == ';')
        .unwrap_or(after.len());
    let after = after[word_end..].trim_start_matches(';');
    if !blank(after) {
        return trailing(after, header_line);
    }
    let mut p = Parser::default();
    for &(line, text) in &src.lines {
        p.feed(text, line)?;
    }
    if let Some((state, line)) = &p.open {
        let what = match state {
            State::Body(_) => "entity's body",
            State::Ignored => "accDescr block",
        };
        return Err(Error::parse(*line, format!("the {what} is not closed")));
    }
    Ok(p.finish())
}

impl Parser {
    fn entity(&mut self, id: &str) -> usize {
        match self.entity_at.get(id) {
            Some(&at) => at,
            None => {
                self.entity_at.insert(id.to_owned(), self.entities.len());
                self.entities.push(Entry {
                    id: id.to_owned(),
                    label: None,
                    attributes: Vec::new(),
                    classes: Vec::new(),
                    styles: Vec::new(),
                });
                self.entities.len() - 1
            }
        }
    }

    /// An entity's name, bare or quoted, with an optional `[label]` and `:::classes`.
    fn mention<'a>(&mut self, text: &'a str, line: usize) -> Result<(usize, &'a str), Error> {
        let t = text.trim_start();
        let (id, mut rest) = if t.starts_with('"') {
            let Some((inner, rest)) = quoted(t) else {
                return Err(Error::parse(line, "the quoted name is not closed"));
            };
            if inner.trim_start().starts_with('`') {
                return Err(Error::unsupported(
                    line,
                    "Markdown strings are not supported yet",
                ));
            }
            if inner.trim().is_empty() {
                return Err(Error::parse(line, "an entity's name cannot be empty"));
            }
            (inner, rest)
        } else {
            let end = bare_end(t);
            if end == 0 {
                return Err(Error::parse(
                    line,
                    format!("expected an entity's name, found {}", found(t)),
                ));
            }
            (&t[..end], &t[end..])
        };
        let at = self.entity(id);
        if let Some(after) = rest.strip_prefix('[') {
            let Some(end) = find_outside_quotes(after, "]") else {
                return Err(Error::parse(line, "the label's `[` is not closed"));
            };
            self.entities[at].label = Some(shown(&after[..end], line)?);
            rest = &after[end + 1..];
        }
        if let Some(after) = rest.strip_prefix(":::") {
            let end = after
                .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | ',')))
                .unwrap_or(after.len());
            let names: Vec<&str> = after[..end].split(',').filter(|n| !n.is_empty()).collect();
            if names.is_empty() {
                return Err(Error::parse(line, "expected a class name after `:::`"));
            }
            self.entities[at]
                .classes
                .extend(names.into_iter().map(str::to_owned));
            rest = &after[end..];
        }
        Ok((at, rest))
    }

    fn feed(&mut self, raw: &str, line: usize) -> Result<(), Error> {
        let mut rest = raw;
        loop {
            match self.open {
                Some((State::Ignored, _)) => {
                    let Some(end) = rest.find('}') else {
                        return Ok(());
                    };
                    self.open = None;
                    rest = &rest[end + 1..];
                }
                Some((State::Body(entity), _)) => match find_outside_quotes(rest, "}") {
                    None => return self.attribute(entity, rest, line),
                    Some(at) => {
                        self.attribute(entity, &rest[..at], line)?;
                        self.open = None;
                        rest = &rest[at + 1..];
                    }
                },
                None => {
                    rest = self.statement(rest.trim_start(), line)?;
                    if self.open.is_none() && !blank(rest) {
                        return trailing(rest, line);
                    }
                }
            }
            if blank(rest) {
                return Ok(());
            }
        }
    }

    /// One statement. Gives back what follows it on the line: only what opens a body
    /// leaves anything.
    fn statement<'a>(&mut self, t: &'a str, line: usize) -> Result<&'a str, Error> {
        if find_outside_quotes(strip_comment(t), "@{").is_some() {
            return Err(Error::unsupported(
                line,
                "the `@{ ... }` form is not supported yet",
            ));
        }
        match ignored(t) {
            Ignored::Line => return Ok(""),
            Ignored::Block => {
                self.open = Some((State::Ignored, line));
                let at = t.find('{').map_or(t.len(), |i| i + 1);
                return Ok(&t[at..]);
            }
            Ignored::No => {}
        }
        if let Some(rest) = keyword(t, "direction") {
            self.direction = Some(direction(strip_comment(rest), line)?);
            return Ok("");
        }
        if let Some(rest) = keyword(t, "classDef") {
            class_def(&mut self.defs, strip_comment(rest), line)?;
            return Ok("");
        }
        if let Some(rest) = keyword(t, "class") {
            return self.class(strip_comment(rest), line).map(|()| "");
        }
        if let Some(rest) = keyword(t, "style") {
            return self.style(strip_comment(rest), line).map(|()| "");
        }
        self.entity_or_relationship(t, line)
    }

    /// `class a,b name`, after the keyword.
    fn class(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let mut words = rest.split_whitespace();
        let (Some(ids), Some(names), None) = (words.next(), words.next(), words.next()) else {
            return Err(Error::parse(
                line,
                "expected entity names and a class name after `class`",
            ));
        };
        for id in ids.split(',') {
            if let Some(&at) = self.entity_at.get(id) {
                self.entities[at].classes.extend(
                    names
                        .split(',')
                        .filter(|n| !n.is_empty())
                        .map(str::to_owned),
                );
            }
        }
        Ok(())
    }

    /// `style id pieces`, after the keyword.
    fn style(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let t = rest.trim_start();
        let (ids, after) = match quoted(t) {
            Some(found) => found,
            None if t.starts_with('"') => {
                return Err(Error::parse(line, "the quoted name is not closed"));
            }
            None => {
                let end = t.find(char::is_whitespace).unwrap_or(t.len());
                (&t[..end], &t[end..])
            }
        };
        if ids.is_empty() {
            return Err(Error::parse(
                line,
                "expected an entity's name after `style`",
            ));
        }
        let pieces = style_pieces(after, line)?;
        let all = [ids];
        // A quoted name is one id; bare names may be a list.
        let ids: Vec<&str> = if t.starts_with('"') {
            all.to_vec()
        } else {
            ids.split(',').collect()
        };
        for id in ids {
            if let Some(&at) = self.entity_at.get(id) {
                self.entities[at].styles.extend(pieces.iter().cloned());
            }
        }
        Ok(())
    }

    /// `A`, `A { ... }` or `A ||--o{ B : label`.
    fn entity_or_relationship<'a>(&mut self, t: &'a str, line: usize) -> Result<&'a str, Error> {
        let (from, rest) = self.mention(t, line)?;
        let t = rest.trim_start();
        if let Some(after) = t.strip_prefix('{') {
            self.open = Some((State::Body(from), line));
            return Ok(after);
        }
        let t = strip_comment(t).trim_end();
        if t.is_empty() {
            return Ok("");
        }
        let left = match t.get(..2) {
            Some("||") => Cardinality::ExactlyOne,
            Some("|o") => Cardinality::ZeroOrOne,
            Some("}|") => Cardinality::OneOrMore,
            Some("}o") => Cardinality::ZeroOrMore,
            _ => return no_mark(t, "a cardinality such as `||` or `}o`", line),
        };
        let t = &t[2..];
        let identifying = match t.get(..2) {
            Some("--") => true,
            Some("..") => false,
            _ => return no_mark(t, "`--` or `..`", line),
        };
        let t = &t[2..];
        let right = match t.get(..2) {
            Some("||") => Cardinality::ExactlyOne,
            Some("o|") => Cardinality::ZeroOrOne,
            Some("|{") => Cardinality::OneOrMore,
            Some("o{") => Cardinality::ZeroOrMore,
            _ => return no_mark(t, "a cardinality such as `||` or `o{`", line),
        };
        let (to, after) = self.mention(&t[2..], line)?;
        let after = after.trim_start();
        let label = match after.strip_prefix(':') {
            Some(label) => Some(shown(label, line)?).filter(|l| !l.is_empty()),
            None if after.is_empty() => None,
            None => return trailing(after, line),
        };
        self.relationships.push(Relationship {
            from: self.entities[from].id.clone(),
            to: self.entities[to].id.clone(),
            from_cardinality: left,
            to_cardinality: right,
            identifying,
            label,
        });
        Ok("")
    }

    /// A line of an entity's body: a type, a name, keys and a quoted comment.
    fn attribute(&mut self, entity: usize, raw: &str, line: usize) -> Result<(), Error> {
        let t = raw.trim();
        if t.is_empty() {
            return Ok(());
        }
        let word = |t: &str| -> usize {
            t.find(|c: char| c.is_whitespace() || matches!(c, '"' | '{'))
                .unwrap_or(t.len())
        };
        let end = word(t);
        let ty = &t[..end];
        let rest = t[end..].trim_start();
        let end = word(rest);
        let name = &rest[..end];
        if ty.is_empty() || name.is_empty() {
            return Err(Error::parse(
                line,
                format!("an attribute is a type and a name, found {}", found(t)),
            ));
        }
        let mut rest = rest[end..].trim_start();
        let mut keys = Vec::new();
        loop {
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            if end == 0 {
                break;
            }
            let key = &rest[..end];
            if !matches!(key, "PK" | "FK" | "UK") {
                return Err(Error::parse(
                    line,
                    format!("expected PK, FK, UK or a quoted comment, found {key:?}"),
                ));
            }
            keys.push(key.to_owned());
            rest = rest[end..].trim_start();
            match rest.strip_prefix(',') {
                Some(after) => {
                    rest = after.trim_start();
                    if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                        return Err(Error::parse(line, "expected a key after `,`"));
                    }
                }
                None => break,
            }
        }
        let mut comment = None;
        if rest.starts_with('"') {
            let Some((_, after)) = quoted(rest) else {
                return Err(Error::parse(line, "the comment's quote is not closed"));
            };
            comment = Some(shown(&rest[..rest.len() - after.len()], line)?);
            rest = after;
        }
        if !blank(rest) {
            return trailing(rest, line);
        }
        self.entities[entity].attributes.push(Attribute {
            ty: ty.to_owned(),
            name: name.to_owned(),
            keys,
            comment,
        });
        Ok(())
    }

    fn finish(self) -> Er {
        let entities = self
            .entities
            .into_iter()
            .map(|e| Entity {
                style: self.defs.resolve(&e.classes, &e.styles),
                label: e.label.unwrap_or_else(|| e.id.clone()),
                id: e.id,
                attributes: e.attributes,
                classes: e.classes,
            })
            .collect();
        Er {
            direction: self.direction.unwrap_or(Direction::TB),
            entities,
            relationships: self.relationships,
        }
    }
}
