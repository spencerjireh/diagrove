//! The reference stub's ER diagram reader: 06, "Structure: ER diagram", read line by
//! line. Written for this crate only.

use super::fault::Faulty;
use super::source::{Refused, Source};
use super::third::{css, word, Common, Cur};
use crate::structure::{Attribute, Cardinality, Entity, ErDiagram, Relationship};
use std::collections::HashMap;

struct Rec {
    id: String,
    label: Option<String>,
    attributes: Vec<Attribute>,
}

struct Reader {
    common: Common,
    fault: Faulty,
    entities: Vec<Rec>,
    ix: HashMap<String, usize>,
    relationships: Vec<Relationship>,
    /// The entity whose body is open and the line that opened it.
    body: Option<(usize, usize)>,
}

/// Words that write a cardinality or a line (06: "cardinalities and lines written as
/// words").
const WORDS: &[&str] = &[
    "one",
    "zero",
    "only",
    "many",
    "1+",
    "0+",
    "1",
    "many(0)",
    "many(1)",
    "to",
    "optionally",
];

pub fn parse(src: &Source, fault: Faulty) -> Result<ErDiagram, Refused> {
    let mut r = Reader {
        common: Common::new(fault),
        fault,
        entities: Vec::new(),
        ix: HashMap::new(),
        relationships: Vec::new(),
        body: None,
    };
    let rest = word(src.header.1.trim()).1;
    if !rest.is_empty() {
        return Err(Refused::parse(src.header.0, format!("unexpected {rest}")));
    }
    for &(n, raw) in &src.lines {
        r.line(n, raw.trim())?;
    }
    if let Some((_, n)) = r.body {
        return Err(Refused::parse(n, "an attribute block is not closed by }"));
    }
    Ok(r.finish())
}

fn left(mark: &str) -> Option<Cardinality> {
    Some(match mark {
        "||" => Cardinality::ExactlyOne,
        "|o" => Cardinality::ZeroOrOne,
        "}|" => Cardinality::OneOrMore,
        "}o" => Cardinality::ZeroOrMore,
        _ => return None,
    })
}

fn right(mark: &str) -> Option<Cardinality> {
    Some(match mark {
        "||" => Cardinality::ExactlyOne,
        "o|" => Cardinality::ZeroOrOne,
        "|{" => Cardinality::OneOrMore,
        "o{" => Cardinality::ZeroOrMore,
        _ => return None,
    })
}

impl Reader {
    fn entity(&mut self, id: &str) -> usize {
        if let Some(&i) = self.ix.get(id) {
            return i;
        }
        self.entities.push(Rec {
            id: id.to_owned(),
            label: None,
            attributes: Vec::new(),
        });
        self.ix.insert(id.to_owned(), self.entities.len() - 1);
        self.entities.len() - 1
    }

    /// An entity name at the cursor: a word, or a quoted name with spaces.
    fn name(&self, n: usize, c: &mut Cur) -> Result<String, Refused> {
        if let Some(q) = c.quoted() {
            let inner = q[1..q.len() - 1].to_owned();
            if inner.starts_with('`') {
                return Err(self
                    .common
                    .unsupported(n, "Markdown strings are not supported yet"));
            }
            if inner.trim().is_empty() {
                return Err(Refused::parse(n, "an entity name is empty"));
            }
            return Ok(if self.fault.on("er-quoted-name-keeps-quotes") {
                q
            } else {
                inner
            });
        }
        let start = c.at;
        while c
            .peek()
            .is_some_and(|x| x.is_alphanumeric() || x == '_' || x == '-')
        {
            // A name stops before a relationship's line.
            if c.peek() == Some('-') && c.peek_at(1) == Some('-') {
                break;
            }
            c.at += 1;
        }
        let id: String = c.s[start..c.at].iter().collect();
        if id.is_empty() {
            return Err(Refused::parse(
                n,
                format!("an entity name is expected before {:?}", c.rest()),
            ));
        }
        Ok(id)
    }

    fn line(&mut self, n: usize, t: &str) -> Result<(), Refused> {
        if let Some((i, _)) = self.body {
            if t == "}" {
                self.body = None;
                return Ok(());
            }
            let a = self.attribute(n, t)?;
            self.entities[i].attributes.push(a);
            return Ok(());
        }
        if self.common.line(n, t, true, "class")? {
            return Ok(());
        }
        let mut c = Cur::new(t);
        let from = self.name(n, &mut c)?;
        let mut label = None;
        if c.take("[") {
            let q = c
                .quoted()
                .ok_or_else(|| Refused::parse(n, "an entity label is written [\"text\"]"))?;
            if !c.take("]") {
                return Err(Refused::parse(n, "an entity label is not closed by ]"));
            }
            label = Some(self.common.plain(n, &q)?);
        }
        let mut classes = Vec::new();
        if let Some(name) = css(&mut c, n)? {
            classes.push(name);
            while c.take(",") {
                classes.push(c.ident());
            }
        }
        c.ws();
        let rest = c.rest();
        if rest.is_empty() || rest == "{" || rest == "{}" || rest == "{ }" {
            let i = self.entity(&from);
            if label.is_some() && !self.fault.on("er-label-is-id") {
                self.entities[i].label = label;
            }
            for name in classes {
                self.common.add_class(&from, &name);
            }
            if rest == "{" {
                if self.fault.on("er-second-body-replaces") {
                    self.entities[i].attributes.clear();
                }
                self.body = Some((i, n));
            }
            return Ok(());
        }
        // A relationship: the marks, the other entity, and a label.
        let (mark, after) = word(&rest);
        let chars: Vec<char> = mark.chars().collect();
        let symbols = chars.len() == 6
            && mark.is_ascii()
            && (chars[2..4] == ['-', '-'] || chars[2..4] == ['.', '.'])
            && left(&mark[..2]).is_some()
            && right(&mark[4..]).is_some();
        if !symbols {
            let worded = rest.split_whitespace().take(6).any(|w| WORDS.contains(&w));
            if worded {
                if self.fault.on("er-words-accepted") {
                    return Ok(());
                }
                return Err(self.common.unsupported(
                    n,
                    "cardinalities and lines written as words are not supported yet",
                ));
            }
            return Err(Refused::parse(
                n,
                format!("a relationship such as ||--o{{ is expected, not {mark:?}"),
            ));
        }
        let f = self.fault;
        let mut from_cardinality = left(&mark[..2]).unwrap_or(Cardinality::ExactlyOne);
        let mut to_cardinality = right(&mark[4..]).unwrap_or(Cardinality::ExactlyOne);
        if f.on("er-cardinalities-swapped") {
            std::mem::swap(&mut from_cardinality, &mut to_cardinality);
        }
        let bend = |k: Cardinality| match k {
            Cardinality::ZeroOrOne if f.on("er-zero-or-one-is-one") => Cardinality::ExactlyOne,
            Cardinality::OneOrMore if f.on("er-one-or-more-is-zero-or-more") => {
                Cardinality::ZeroOrMore
            }
            k => k,
        };
        let identifying = &mark[2..4] == "--" || f.on("er-always-identifying");
        let mut c = Cur::new(after);
        let to = self.name(n, &mut c)?;
        if let Some(name) = css(&mut c, n)? {
            self.common.add_class(&to, &name);
        }
        c.ws();
        let mut text = None;
        if c.take(":") {
            let raw = c.rest();
            if raw.trim().is_empty() {
                return Err(Refused::parse(n, "a label is expected after :"));
            }
            let t = raw.trim();
            if t.starts_with('"') && (t.len() < 2 || !t.ends_with('"')) {
                return Err(Refused::parse(n, "the label's quote is not closed"));
            }
            let plain = self.common.plain(n, &raw)?;
            if !plain.is_empty() || f.on("er-empty-label-kept") {
                text = Some(plain);
            }
        } else if !c.done() {
            return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
        }
        if label.is_some() {
            return Err(Refused::parse(
                n,
                "an entity's label is given in its own statement",
            ));
        }
        self.entity(&from);
        self.entity(&to);
        for name in classes {
            self.common.add_class(&from, &name);
        }
        self.relationships.push(Relationship {
            from,
            to,
            from_cardinality: bend(from_cardinality),
            to_cardinality: bend(to_cardinality),
            identifying,
            label: text,
        });
        Ok(())
    }

    /// `type name PK, FK "comment"`.
    fn attribute(&self, n: usize, t: &str) -> Result<Attribute, Refused> {
        let (kind, rest) = word(t);
        let (name, rest) = word(rest);
        if name.is_empty() || name.starts_with('"') || kind.starts_with('"') {
            if self.fault.on("er-attribute-no-name-accepted") {
                return Ok(Attribute {
                    kind: kind.to_owned(),
                    name: String::new(),
                    keys: Vec::new(),
                    comment: None,
                });
            }
            return Err(Refused::parse(
                n,
                "an attribute is written type name, with optional keys and a comment",
            ));
        }
        let (keys_part, comment_part) = match rest.find('"') {
            Some(at) => (&rest[..at], Some(&rest[at..])),
            None => (rest, None),
        };
        let mut keys = Vec::new();
        for k in keys_part.split(',').map(str::trim) {
            match k {
                "" if keys_part.trim().is_empty() => {}
                "PK" | "FK" | "UK" => keys.push(k.to_owned()),
                other => {
                    return Err(Refused::parse(
                        n,
                        format!("a key is PK, FK or UK, not {other:?}"),
                    ))
                }
            }
        }
        if self.fault.on("er-first-key-only") {
            keys.truncate(1);
        }
        let comment = match comment_part {
            Some(q) => {
                let q = q.trim();
                if q.len() < 2 || !q.ends_with('"') {
                    return Err(Refused::parse(n, "a comment is not closed by a quote"));
                }
                Some(self.common.plain(n, q)?)
            }
            None => None,
        };
        let comment = if self.fault.on("er-comment-not-null") {
            Some(comment.unwrap_or_default())
        } else if self.fault.on("er-comment-dropped") {
            None
        } else {
            comment
        };
        let (kind, name) = if self.fault.on("er-type-name-swapped") {
            (name, kind)
        } else {
            (kind, name)
        };
        Ok(Attribute {
            kind: kind.to_owned(),
            name: name.to_owned(),
            keys,
            comment,
        })
    }

    fn finish(mut self) -> ErDiagram {
        if self.fault.on("er-entities-sorted") {
            self.entities.sort_by(|a, b| a.id.cmp(&b.id));
        }
        let entities = self
            .entities
            .into_iter()
            .map(|rec| Entity {
                label: rec.label.unwrap_or_else(|| rec.id.clone()),
                attributes: rec.attributes,
                classes: self.common.classes_of(&rec.id),
                style: self.common.style_of(&rec.id),
                id: rec.id,
            })
            .collect();
        ErDiagram {
            direction: self.common.direction,
            entities,
            relationships: self.relationships,
        }
    }
}
