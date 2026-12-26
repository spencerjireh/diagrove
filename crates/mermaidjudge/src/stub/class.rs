//! The reference stub's class diagram reader: 06, "Structure: class diagram", read
//! line by line. Written for this crate only.

use super::fault::Faulty;
use super::source::{Refused, Source};
use super::third::{css, is_ident, word, Common, Cur};
use crate::structure::{
    Class, ClassDiagram, ClassNote, Classifier, Member, MemberKind, MessageLine, Namespace,
    Relation, RelationEnd,
};
use std::collections::HashMap;

struct Rec {
    id: String,
    generic: Option<String>,
    label: Option<String>,
    annotations: Vec<String>,
    /// Members with whether they came from a body.
    members: Vec<(Member, bool)>,
    namespace: Option<String>,
}

struct Reader {
    common: Common,
    fault: Faulty,
    classes: Vec<Rec>,
    ix: HashMap<String, usize>,
    relations: Vec<Relation>,
    namespaces: Vec<Namespace>,
    namespace_ix: HashMap<String, usize>,
    notes: Vec<ClassNote>,
    /// The open namespace and the line of its keyword.
    namespace: Option<(usize, usize)>,
    /// The class whose body is open and the line that opened it.
    body: Option<(usize, usize)>,
}

/// `~T~` written `<T>`: a `~` opens when an identifier follows it (and, inside a
/// generic, one precedes it); otherwise it closes.
pub fn generics(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut depth = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        if c != '~' {
            out.push(c);
            continue;
        }
        let next = chars.get(i + 1).copied().is_some_and(is_ident);
        let prev = i > 0 && is_ident(chars[i - 1]);
        if next && (depth == 0 || prev) {
            depth += 1;
            out.push('<');
        } else if depth > 0 {
            depth -= 1;
            out.push('>');
        } else {
            out.push(c);
        }
    }
    out
}

/// A member from its text (06: "A first character `+`, `-`, `#` or `~` is the
/// `visibility` ...").
pub fn member(raw: &str, fault: Faulty) -> Member {
    let mut t = raw.trim().to_owned();
    let mut visibility = None;
    if let Some(c) = t.chars().next().filter(|c| "+-#~".contains(*c)) {
        if !fault.on("cl-visibility-kept") {
            visibility = Some(c.to_string());
            t = t[c.len_utf8()..].trim().to_owned();
        }
    }
    let kind = if t.contains('(') && !fault.on("cl-paren-not-method") {
        MemberKind::Method
    } else {
        MemberKind::Attribute
    };
    let mut classifier = None;
    let mark = |c: char| match c {
        '*' => Some(Classifier::Abstract),
        '$' => Some(Classifier::Static),
        _ => None,
    };
    if !fault.on("cl-classifier-kept") {
        let after_paren = t.rfind(')').filter(|_| t.contains('(')).and_then(|at| {
            t[at + 1..]
                .chars()
                .next()
                .and_then(mark)
                .map(|k| (at + 1, k))
        });
        if let Some((at, k)) = after_paren {
            classifier = Some(k);
            t.remove(at);
        } else if let Some(k) = t.chars().last().and_then(mark) {
            classifier = Some(k);
            t.pop();
        }
    }
    if fault.on("cl-static-is-abstract") && classifier == Some(Classifier::Static) {
        classifier = Some(Classifier::Abstract);
    }
    let text = if fault.on("cl-member-generic-kept") {
        t.trim().to_owned()
    } else {
        generics(t.trim())
    };
    Member {
        kind,
        visibility,
        text,
        classifier,
    }
}

pub fn parse(src: &Source, fault: Faulty) -> Result<ClassDiagram, Refused> {
    let mut r = Reader {
        common: Common::new(fault),
        fault,
        classes: Vec::new(),
        ix: HashMap::new(),
        relations: Vec::new(),
        namespaces: Vec::new(),
        namespace_ix: HashMap::new(),
        notes: Vec::new(),
        namespace: None,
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
        if !fault.on("cl-unclosed-body-accepted") {
            return Err(Refused::parse(n, "a class body is not closed by }"));
        }
    }
    if let Some((_, n)) = r.namespace {
        return Err(Refused::parse(n, "a namespace is not closed by }"));
    }
    Ok(r.finish())
}

impl Reader {
    fn class(&mut self, id: &str, generic: Option<String>) -> usize {
        let i = match self.ix.get(id) {
            Some(&i) => i,
            None => {
                self.classes.push(Rec {
                    id: id.to_owned(),
                    generic: None,
                    label: None,
                    annotations: Vec::new(),
                    members: Vec::new(),
                    namespace: None,
                });
                self.ix.insert(id.to_owned(), self.classes.len() - 1);
                self.classes.len() - 1
            }
        };
        if generic.is_some() && self.classes[i].generic.is_none() {
            self.classes[i].generic = generic;
        }
        i
    }

    /// A class name at the cursor: the id and its generic part without the outer
    /// marks.
    fn name(&self, n: usize, c: &mut Cur) -> Result<(String, Option<String>), Refused> {
        if c.peek() == Some('`') {
            if self.fault.on("cl-backtick-accepted") {
                c.at += 1;
                let id = c.ident();
                c.take("`");
                return Ok((id, None));
            }
            return Err(self
                .common
                .unsupported(n, "names in backticks are not supported yet"));
        }
        let id = c.ident();
        if id.is_empty() {
            return Err(Refused::parse(
                n,
                format!("a class name is expected before {:?}", c.rest()),
            ));
        }
        if c.peek() != Some('~') {
            return Ok((id, None));
        }
        let start = c.at;
        let mut depth = 0usize;
        while let Some(x) = c.peek() {
            if x == '~' {
                let next = c.peek_at(1).is_some_and(is_ident);
                let prev = c.at > start && is_ident(c.s[c.at - 1]);
                if next && (depth == 0 || prev) {
                    depth += 1;
                } else if depth > 0 {
                    depth -= 1;
                } else {
                    return Err(Refused::parse(n, "a generic part is written ~T~"));
                }
            }
            c.at += 1;
            if depth == 0 {
                break;
            }
        }
        if depth != 0 {
            return Err(Refused::parse(n, "a generic part is not closed by ~"));
        }
        let inner: String = c.s[start + 1..c.at - 1].iter().collect();
        if self.fault.on("cl-generic-in-id") {
            let whole: String = c.s[start..c.at].iter().collect();
            return Ok((format!("{id}{whole}"), None));
        }
        Ok((id, Some(inner)))
    }

    fn line(&mut self, n: usize, t: &str) -> Result<(), Refused> {
        if let Some((i, _)) = self.body {
            if t == "}" {
                self.body = None;
                return Ok(());
            }
            if let Some(a) = annotation(t) {
                if a.1.is_empty() {
                    self.annotate(i, a.0);
                    return Ok(());
                }
            }
            let m = member(t, self.fault);
            self.classes[i].members.push((m, true));
            return Ok(());
        }
        if self
            .common
            .line(n, t, self.namespace.is_none(), "cssClass")?
        {
            return Ok(());
        }
        let (first, rest) = word(t);
        if t == "}" {
            return match self.namespace.take() {
                Some(_) => Ok(()),
                None => Err(Refused::parse(n, "} without a body to close")),
            };
        }
        if first == "namespace" {
            if self.namespace.is_some() && !self.fault.on("cl-nested-namespace-accepted") {
                return Err(self
                    .common
                    .unsupported(n, "a namespace inside a namespace is not supported yet"));
            }
            let name = rest.strip_suffix('{').map(str::trim).unwrap_or("");
            if name.is_empty() || !name.chars().all(|c| is_ident(c) || c == '.') {
                return Err(Refused::parse(n, "write a namespace as namespace Name {"));
            }
            let at = match self.namespace_ix.get(name) {
                Some(&at) => at,
                None => {
                    self.namespace_ix
                        .insert(name.to_owned(), self.namespaces.len());
                    self.namespaces.push(Namespace {
                        id: name.to_owned(),
                        classes: Vec::new(),
                    });
                    self.namespaces.len() - 1
                }
            };
            self.namespace = Some((at, n));
            return Ok(());
        }
        if first == "class" {
            return self.declare(n, rest);
        }
        if first == "note" {
            return self.note(n, rest);
        }
        if self.namespace.is_some() {
            return Err(Refused::parse(
                n,
                "only class statements go inside a namespace",
            ));
        }
        if let Some((a, name)) = annotation(t) {
            let mut c = Cur::new(name);
            let (id, generic) = self.name(n, &mut c)?;
            if !c.done() {
                return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
            }
            if !self.fault.on("cl-annotation-line-ignored") {
                let i = self.class(&id, generic);
                self.annotate(i, a);
            }
            return Ok(());
        }
        self.relation(n, t)
    }

    fn annotate(&mut self, i: usize, raw: &str) {
        let a = if self.fault.on("cl-annotation-untrimmed") {
            raw.to_owned()
        } else {
            raw.trim().to_owned()
        };
        self.classes[i].annotations.push(self.common.text(&a));
    }

    /// `class Name~T~["Label"]:::css {`.
    fn declare(&mut self, n: usize, rest: &str) -> Result<(), Refused> {
        let mut c = Cur::new(rest);
        let (id, generic) = self.name(n, &mut c)?;
        let i = self.class(&id, generic);
        c.ws();
        if c.take("[") {
            let label = c
                .quoted()
                .ok_or_else(|| Refused::parse(n, "a class label is written [\"text\"]"))?;
            if !c.take("]") {
                return Err(Refused::parse(n, "a class label is not closed by ]"));
            }
            let label = self.common.plain(n, &label)?;
            if !self.fault.on("cl-label-is-id") {
                self.classes[i].label = Some(label);
            }
        }
        if let Some(name) = css(&mut c, n)? {
            self.common.add_class(&id, &name);
        }
        if let Some((at, _)) = self.namespace {
            if !self.fault.on("cl-namespace-null") {
                self.classes[i].namespace = Some(self.namespaces[at].id.clone());
            }
            if !self.namespaces[at].classes.contains(&id) {
                self.namespaces[at].classes.push(id.clone());
            }
        }
        c.ws();
        if c.take("{") {
            c.ws();
            let inner = c.rest();
            match inner.strip_suffix('}') {
                Some(one) => {
                    if !one.trim().is_empty() {
                        let m = member(one, self.fault);
                        self.classes[i].members.push((m, true));
                    }
                }
                None if inner.is_empty() => self.body = Some((i, n)),
                None => return Err(Refused::parse(n, format!("unexpected {inner}"))),
            }
            return Ok(());
        }
        if !c.done() {
            return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
        }
        Ok(())
    }

    /// `note "text"` and `note for Name "text"`.
    fn note(&mut self, n: usize, rest: &str) -> Result<(), Refused> {
        let mut c = Cur::new(rest);
        let mut of = None;
        if c.starts("for ") || c.starts("for\t") {
            c.at += 3;
            c.ws();
            let (id, generic) = self.name(n, &mut c)?;
            if !self.fault.on("cl-note-for-no-class") {
                self.class(&id, generic);
            }
            of = Some(id);
            c.ws();
        }
        let text = c
            .quoted()
            .ok_or_else(|| Refused::parse(n, "a note is written note \"text\""))?;
        if !c.done() {
            return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
        }
        if self.fault.on("cl-note-for-dropped") {
            of = None;
        }
        let text = self.common.plain(n, &text)?;
        self.notes.push(ClassNote { of, text });
        Ok(())
    }

    /// `A "1" <|-- "*" B : label`, or the member statement `A : text`.
    fn relation(&mut self, n: usize, t: &str) -> Result<(), Refused> {
        let mut c = Cur::new(t);
        let (from, from_generic) = self.name(n, &mut c)?;
        let from_css = css(&mut c, n)?;
        c.ws();
        if c.peek() == Some(':') {
            c.at += 1;
            let i = self.class(&from, from_generic);
            let m = member(&c.rest(), self.fault);
            self.classes[i].members.push((m, false));
            return Ok(());
        }
        let from_card = c.quoted();
        c.ws();
        let bad = |c: &Cur| {
            Refused::parse(
                n,
                format!(
                    "a relation such as <|-- or --> is expected before {:?}",
                    c.rest()
                ),
            )
        };
        let mut from_end = if c.take("<|") {
            RelationEnd::Extension
        } else if c.take("()") {
            RelationEnd::Lollipop
        } else if c.take("*") {
            RelationEnd::Composition
        } else if c.take("<") {
            RelationEnd::Dependency
        } else if c.peek() == Some('o') && matches!(c.peek_at(1), Some('-' | '.')) {
            c.at += 1;
            RelationEnd::Aggregation
        } else {
            RelationEnd::None
        };
        let line = if c.take("--") {
            MessageLine::Solid
        } else if c.take("..") {
            MessageLine::Dotted
        } else {
            return Err(bad(&c));
        };
        let mut to_end = if c.take("|>") {
            RelationEnd::Extension
        } else if c.take("()") {
            RelationEnd::Lollipop
        } else if c.take("*") {
            RelationEnd::Composition
        } else if c.take(">") {
            RelationEnd::Dependency
        } else if c.peek() == Some('o') && c.peek_at(1).is_none_or(|x| x == ' ' || x == '"') {
            c.at += 1;
            RelationEnd::Aggregation
        } else {
            RelationEnd::None
        };
        c.ws();
        let to_card = c.quoted();
        c.ws();
        let (to, to_generic) = self.name(n, &mut c)?;
        let to_css = css(&mut c, n)?;
        c.ws();
        let mut label = None;
        if c.take(":") {
            let raw = c.rest();
            if raw.trim().is_empty() {
                return Err(Refused::parse(n, "a label is expected after :"));
            }
            label = Some(self.common.plain(n, &raw)?);
        } else if !c.done() {
            return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
        }
        self.class(&from, from_generic);
        self.class(&to, to_generic);
        if let Some(name) = from_css {
            self.common.add_class(&from, &name);
        }
        if let Some(name) = to_css {
            self.common.add_class(&to, &name);
        }
        let f = self.fault;
        let bend = |e: RelationEnd| match e {
            RelationEnd::Extension if f.on("cl-triangle-is-dependency") => RelationEnd::Dependency,
            RelationEnd::Aggregation if f.on("cl-aggregation-is-composition") => {
                RelationEnd::Composition
            }
            RelationEnd::Lollipop if f.on("cl-lollipop-is-none") => RelationEnd::None,
            e => e,
        };
        from_end = bend(from_end);
        to_end = bend(to_end);
        if f.on("cl-ends-swapped") {
            std::mem::swap(&mut from_end, &mut to_end);
        }
        let card = |q: Option<String>| -> Result<Option<String>, Refused> {
            match q {
                Some(q) if !f.on("cl-cardinality-dropped") => Ok(Some(self.common.plain(n, &q)?)),
                _ => Ok(None),
            }
        };
        let (mut from_cardinality, mut to_cardinality) = (card(from_card)?, card(to_card)?);
        if f.on("cl-cardinalities-swapped") {
            std::mem::swap(&mut from_cardinality, &mut to_cardinality);
        }
        if f.on("cl-label-not-null") && label.is_none() {
            label = Some(String::new());
        }
        self.relations.push(Relation {
            from,
            to,
            line: if f.on("cl-dotted-is-solid") {
                MessageLine::Solid
            } else {
                line
            },
            from_end,
            to_end,
            from_cardinality,
            to_cardinality,
            label,
        });
        Ok(())
    }

    fn finish(mut self) -> ClassDiagram {
        let f = self.fault;
        if f.on("cl-classes-sorted") {
            self.classes.sort_by(|a, b| a.id.cmp(&b.id));
        }
        if f.on("cl-namespaces-sorted") {
            self.namespaces.sort_by(|a, b| a.id.cmp(&b.id));
        }
        let classes = self
            .classes
            .into_iter()
            .map(|mut rec| {
                if f.on("cl-body-members-first") {
                    rec.members.sort_by_key(|(_, body)| !*body);
                }
                let label = match (rec.label, &rec.generic) {
                    (Some(l), _) => l,
                    (None, Some(g)) if !f.on("cl-generic-label-plain") => {
                        format!("{}<{}>", rec.id, generics(g))
                    }
                    _ => rec.id.clone(),
                };
                Class {
                    label,
                    annotations: rec.annotations,
                    members: rec.members.into_iter().map(|(m, _)| m).collect(),
                    namespace: rec.namespace,
                    classes: self.common.classes_of(&rec.id),
                    style: self.common.style_of(&rec.id),
                    id: rec.id,
                }
            })
            .collect();
        ClassDiagram {
            direction: self.common.direction,
            classes,
            relations: self.relations,
            namespaces: self.namespaces,
            notes: self.notes,
        }
    }
}

/// `<<text>> rest`: the text between the marks and what follows.
fn annotation(t: &str) -> Option<(&str, &str)> {
    let inner = t.strip_prefix("<<")?;
    let (a, rest) = inner.split_once(">>")?;
    Some((a, rest.trim()))
}
