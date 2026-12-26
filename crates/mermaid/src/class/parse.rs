//! The class diagram parser (06, "Structure: class diagram"), written by hand line by
//! line. The contract says what the structure is; where it is silent the source is
//! read as upstream Mermaid 13.0.0 reads it. No grammar or code is taken from
//! upstream. It stops at the first thing that is wrong.

use std::collections::HashMap;

use super::shared::{
    class_def, direction, find_outside_quotes, ignored, is_name_char, keyword, quoted, shown,
    strip_comment, style_pieces, ClassDefs, Ignored, MAX_DEPTH,
};
use crate::flowchart::text::decode;
use crate::source::Source;
use crate::structure::{
    Class, ClassBox, ClassNote, Classifier, Direction, Error, Member, MemberKind, Namespace,
    Relation, RelationEnd, RelationLine,
};

struct Entry {
    id: String,
    /// The name with its generic part as `<T>`.
    name: String,
    /// The text of `class Name["Text"]`.
    label: Option<String>,
    annotations: Vec<String>,
    members: Vec<Member>,
    namespace: Option<String>,
    classes: Vec<String>,
    styles: Vec<String>,
}

enum State {
    Namespace(usize),
    Body(usize),
    /// `accDescr { ... }`.
    Ignored,
}

#[derive(Default)]
struct Parser {
    direction: Option<Direction>,
    classes: Vec<Entry>,
    class_at: HashMap<String, usize>,
    relations: Vec<Relation>,
    namespaces: Vec<Namespace>,
    namespace_at: HashMap<String, usize>,
    notes: Vec<ClassNote>,
    defs: ClassDefs,
    /// What is open, with the line that opened it.
    open: Vec<(State, usize)>,
}

/// Whether a `~` followed by `next` opens a generic part (it closes one otherwise).
fn opens(next: Option<char>) -> bool {
    next.is_some_and(is_name_char)
}

/// `text` with every generic part `~T~` written `<T>`. A `~` that pairs with nothing
/// stays as written.
fn generics(text: &str, line: usize) -> Result<String, Error> {
    if !text.contains('~') {
        return Ok(text.to_owned());
    }
    let mut out = String::with_capacity(text.len());
    // Where each open `<` stands in `out`.
    let mut open: Vec<usize> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        if opens(chars.peek().copied()) {
            if open.len() >= MAX_DEPTH {
                return Err(Error::unsupported(
                    line,
                    format!("generic types nested deeper than {MAX_DEPTH} are not supported"),
                ));
            }
            open.push(out.len());
            out.push('<');
        } else if open.pop().is_some() {
            out.push('>');
        } else {
            out.push('~');
        }
    }
    for at in open {
        out.replace_range(at..at + 1, "~");
    }
    Ok(out)
}

/// The length of the generic part that starts `text` (at a `~`), when it closes.
fn generic_len(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '~' {
            if depth == 0 {
                return None;
            }
            continue;
        }
        if opens(chars.peek().map(|&(_, c)| c)) {
            depth += 1;
        } else {
            if depth == 0 {
                return None;
            }
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

/// A class name at the start of `text`: its id, the name with generics as `<T>`, and
/// what follows.
fn name(text: &str, line: usize) -> Result<(String, String, &str), Error> {
    let text = text.trim_start();
    if text.starts_with('`') {
        return Err(Error::unsupported(
            line,
            "names in backticks are not supported yet",
        ));
    }
    let mut end = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let next = chars.peek().map(|&(_, c)| c);
        // A single `-` or `.` inside a name belongs to it; two are a line.
        let inner = (c == '-' || c == '.') && i > 0 && next.is_some_and(is_name_char);
        if is_name_char(c) || inner {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        let found: String = text.chars().take(12).collect();
        return Err(Error::parse(
            line,
            if found.is_empty() {
                "expected a class name, found the end of the line".to_owned()
            } else {
                format!("expected a class name, found {found:?}")
            },
        ));
    }
    let id = &text[..end];
    let rest = &text[end..];
    if rest.starts_with('~') {
        let Some(len) = generic_len(rest) else {
            return Err(Error::parse(
                line,
                format!("the generic type of {id} is not closed"),
            ));
        };
        let shown = format!("{id}{}", generics(&rest[..len], line)?);
        return Ok((id.to_owned(), shown, &rest[len..]));
    }
    Ok((id.to_owned(), id.to_owned(), rest))
}

/// A CSS class name after `:::`.
fn css_name(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !(is_name_char(c) || c == '-'))
        .unwrap_or(text.len());
    (&text[..end], &text[end..])
}

fn blank(text: &str) -> bool {
    strip_comment(text).trim().is_empty()
}

fn trailing<T>(text: &str, line: usize) -> Result<T, Error> {
    let found: String = text.trim().chars().take(16).collect();
    Err(Error::parse(line, format!("unexpected {found:?}")))
}

pub(super) fn parse(src: &Source<'_>) -> Result<Class, Error> {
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
    if let Some((state, line)) = p.open.last() {
        let what = match state {
            State::Namespace(_) => "namespace",
            State::Body(_) => "class body",
            State::Ignored => "accDescr block",
        };
        return Err(Error::parse(*line, format!("the {what} is not closed")));
    }
    Ok(p.finish())
}

impl Parser {
    /// The class `id`, new at the end of the list when it is not there yet.
    fn class(&mut self, id: &str, shown: &str) -> usize {
        let at = match self.class_at.get(id) {
            Some(&at) => at,
            None => {
                self.class_at.insert(id.to_owned(), self.classes.len());
                self.classes.push(Entry {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    label: None,
                    annotations: Vec::new(),
                    members: Vec::new(),
                    namespace: None,
                    classes: Vec::new(),
                    styles: Vec::new(),
                });
                self.classes.len() - 1
            }
        };
        if shown != id {
            self.classes[at].name = shown.to_owned();
        }
        at
    }

    /// A class name with an optional `:::css` after it.
    fn mention<'a>(&mut self, text: &'a str, line: usize) -> Result<(usize, &'a str), Error> {
        let (id, shown, mut rest) = name(text, line)?;
        let at = self.class(&id, &shown);
        if let Some(after) = rest.strip_prefix(":::") {
            let (css, after) = css_name(after);
            if css.is_empty() {
                return Err(Error::parse(line, "expected a class name after `:::`"));
            }
            self.classes[at].classes.push(css.to_owned());
            rest = after;
        }
        Ok((at, rest))
    }

    fn feed(&mut self, raw: &str, line: usize) -> Result<(), Error> {
        let mut rest = raw;
        loop {
            match self.open.last() {
                Some((State::Ignored, _)) => {
                    let Some(end) = rest.find('}') else {
                        return Ok(());
                    };
                    self.open.pop();
                    rest = &rest[end + 1..];
                }
                Some(&(State::Body(class), _)) => match rest.find(['{', '}']) {
                    None => return self.member(class, rest, line),
                    Some(at) if rest.as_bytes()[at] == b'}' => {
                        self.member(class, &rest[..at], line)?;
                        self.open.pop();
                        rest = &rest[at + 1..];
                    }
                    Some(_) => {
                        return Err(Error::parse(line, "unexpected `{` in a class body"));
                    }
                },
                Some(&(State::Namespace(ns), _)) => {
                    let t = rest.trim_start();
                    if let Some(after) = t.strip_prefix('}') {
                        self.open.pop();
                        rest = after;
                    } else if let Some(after) = keyword(t, "class") {
                        rest = self.class_statement(after, Some(ns), line)?;
                    } else if keyword(t, "namespace").is_some() {
                        return Err(Error::unsupported(
                            line,
                            "a namespace inside a namespace is not supported yet",
                        ));
                    } else {
                        let found: String = t.chars().take(16).collect();
                        return Err(Error::parse(
                            line,
                            format!("expected `class` or `}}` in a namespace, found {found:?}"),
                        ));
                    }
                }
                None => {
                    let depth = self.open.len();
                    rest = self.statement(rest.trim_start(), line)?;
                    if self.open.len() == depth && !blank(rest) {
                        return trailing(rest, line);
                    }
                }
            }
            if blank(rest) {
                return Ok(());
            }
        }
    }

    /// One statement at the top level. Gives back what follows it on the line: only
    /// what opens a body leaves anything.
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
                self.open.push((State::Ignored, line));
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
        if let Some(rest) = keyword(t, "cssClass") {
            return self.css_class(strip_comment(rest), line).map(|()| "");
        }
        if let Some(rest) = keyword(t, "style") {
            return self.style(strip_comment(rest), line).map(|()| "");
        }
        if let Some(rest) = keyword(t, "class") {
            return self.class_statement(rest, None, line);
        }
        if let Some(rest) = keyword(t, "namespace") {
            return self.namespace(rest, line);
        }
        if let Some(rest) = keyword(t, "note") {
            return self.note(strip_comment(rest), line).map(|()| "");
        }
        if let Some(rest) = t.strip_prefix("<<") {
            return self.annotation(strip_comment(rest), line).map(|()| "");
        }
        self.relation_or_member(t, line).map(|()| "")
    }

    /// `class Name`, with a generic part, a `["label"]`, a `:::css` and a `{` that
    /// opens the body. Gives back what follows.
    fn class_statement<'a>(
        &mut self,
        text: &'a str,
        namespace: Option<usize>,
        line: usize,
    ) -> Result<&'a str, Error> {
        let (at, mut rest) = self.mention(text, line)?;
        if let Some(ns) = namespace {
            if self.classes[at].namespace.is_none() {
                let id = self.namespaces[ns].id.clone();
                self.classes[at].namespace = Some(id);
                let class = self.classes[at].id.clone();
                self.namespaces[ns].classes.push(class);
            }
        }
        loop {
            let t = rest.trim_start();
            if let Some(after) = t.strip_prefix('[') {
                let after = after.trim_start();
                let Some((_, tail)) = quoted(after) else {
                    return Err(Error::parse(
                        line,
                        "expected a quoted label in `[ ]` after the class name",
                    ));
                };
                let text_len = after.len() - tail.len();
                let Some(tail) = tail.trim_start().strip_prefix(']') else {
                    return Err(Error::parse(line, "the label's `[` is not closed"));
                };
                self.classes[at].label = Some(shown(&after[..text_len], line)?);
                rest = tail;
            } else if let Some(after) = t.strip_prefix(":::") {
                let (css, after) = css_name(after);
                if css.is_empty() {
                    return Err(Error::parse(line, "expected a class name after `:::`"));
                }
                self.classes[at].classes.push(css.to_owned());
                rest = after;
            } else if let Some(after) = t.strip_prefix('{') {
                self.open.push((State::Body(at), line));
                return Ok(after);
            } else {
                return Ok(t);
            }
        }
    }

    fn namespace<'a>(&mut self, text: &'a str, line: usize) -> Result<&'a str, Error> {
        let t = text.trim_start();
        if t.starts_with('`') {
            return Err(Error::unsupported(
                line,
                "names in backticks are not supported yet",
            ));
        }
        let end = t
            .find(|c: char| !(is_name_char(c) || c == '.' || c == '-'))
            .unwrap_or(t.len());
        if end == 0 {
            return Err(Error::parse(line, "expected a name after `namespace`"));
        }
        let id = &t[..end];
        let Some(after) = t[end..].trim_start().strip_prefix('{') else {
            return Err(Error::parse(
                line,
                format!("expected `{{` after the namespace {id}"),
            ));
        };
        let at = match self.namespace_at.get(id) {
            Some(&at) => at,
            None => {
                self.namespace_at
                    .insert(id.to_owned(), self.namespaces.len());
                self.namespaces.push(Namespace {
                    id: id.to_owned(),
                    classes: Vec::new(),
                });
                self.namespaces.len() - 1
            }
        };
        self.open.push((State::Namespace(at), line));
        Ok(after)
    }

    /// A line of a class body or the text of `Name : text`.
    fn member(&mut self, class: usize, raw: &str, line: usize) -> Result<(), Error> {
        let t = raw.trim();
        if t.is_empty() {
            return Ok(());
        }
        if let Some(inner) = t.strip_prefix("<<").and_then(|r| r.strip_suffix(">>")) {
            self.classes[class].annotations.push(decode(inner.trim()));
            return Ok(());
        }
        let mut body = t;
        let visibility = match body.chars().next() {
            Some(c @ ('+' | '-' | '#' | '~')) => {
                body = &body[1..];
                Some(c.to_string())
            }
            _ => None,
        };
        let kind = if body.contains('(') {
            MemberKind::Method
        } else {
            MemberKind::Attribute
        };
        let mark = |c: Option<char>| match c {
            Some('*') => Some(Classifier::Abstract),
            Some('$') => Some(Classifier::Static),
            _ => None,
        };
        let mut classifier = None;
        let mut text = body.trim_end().to_owned();
        if kind == MemberKind::Method {
            if let Some(close) = text.rfind(')') {
                classifier = mark(text[close + 1..].chars().next());
                if classifier.is_some() {
                    text.replace_range(close + 1..close + 2, "");
                }
            }
        }
        if classifier.is_none() {
            classifier = mark(text.chars().last());
            if classifier.is_some() {
                text.pop();
            }
        }
        let text = decode(generics(&text, line)?.trim());
        self.classes[class].members.push(Member {
            kind,
            visibility,
            text,
            classifier,
        });
        Ok(())
    }

    /// `<<text>> Name`, after the `<<`.
    fn annotation(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let Some((text, after)) = rest.split_once(">>") else {
            return Err(Error::parse(line, "the annotation's `<<` is not closed"));
        };
        let (at, after) = self.mention(after, line)?;
        if !blank(after) {
            return trailing(after, line);
        }
        self.classes[at].annotations.push(decode(text.trim()));
        Ok(())
    }

    /// `note "text"` and `note for Name "text"`, after the keyword.
    fn note(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let mut t = rest.trim_start();
        let mut for_class = None;
        if let Some(after) = keyword(t, "for") {
            let (at, after) = self.mention(after, line)?;
            for_class = Some(self.classes[at].id.clone());
            t = after.trim_start();
        }
        let Some((_, after)) = quoted(t) else {
            return Err(Error::parse(line, "expected the note's text in quotes"));
        };
        if !blank(after) {
            return trailing(after, line);
        }
        let text = shown(&t[..t.len() - after.len()], line)?;
        self.notes.push(ClassNote { for_class, text });
        Ok(())
    }

    /// `cssClass "a,b" name`, after the keyword.
    fn css_class(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let t = rest.trim_start();
        let Some((ids, after)) = quoted(t) else {
            return Err(Error::parse(
                line,
                "expected the class ids in quotes after `cssClass`",
            ));
        };
        let (css, after) = css_name(after.trim_start());
        if css.is_empty() {
            return Err(Error::parse(
                line,
                "expected a class name after the ids of `cssClass`",
            ));
        }
        if !blank(after) {
            return trailing(after, line);
        }
        for id in ids.split(',').map(str::trim) {
            if let Some(&at) = self.class_at.get(id) {
                self.classes[at].classes.push(css.to_owned());
            }
        }
        Ok(())
    }

    /// `style id pieces`, after the keyword.
    fn style(&mut self, rest: &str, line: usize) -> Result<(), Error> {
        let (id, _, after) = name(rest, line)?;
        let pieces = style_pieces(after, line)?;
        if let Some(&at) = self.class_at.get(&id) {
            self.classes[at].styles.extend(pieces);
        }
        Ok(())
    }

    /// One end mark of a link at the start of `text`.
    fn end_mark(text: &str, left: bool) -> (RelationEnd, &str) {
        let wide = if left { "<|" } else { "|>" };
        let narrow = if left { '<' } else { '>' };
        if let Some(rest) = text.strip_prefix(wide) {
            return (RelationEnd::Extension, rest);
        }
        if let Some(rest) = text.strip_prefix("()") {
            return (RelationEnd::Lollipop, rest);
        }
        if let Some(rest) = text.strip_prefix(narrow) {
            return (RelationEnd::Dependency, rest);
        }
        if let Some(rest) = text.strip_prefix('*') {
            return (RelationEnd::Composition, rest);
        }
        if let Some(rest) = text.strip_prefix('o') {
            // Before the line an `o` is a mark when the line follows; after it, when
            // a blank or a cardinality does (else it starts the name).
            let mark = if left {
                rest.starts_with("--") || rest.starts_with("..")
            } else {
                rest.starts_with(|c: char| c.is_whitespace() || c == '"')
            };
            if mark {
                return (RelationEnd::Aggregation, rest);
            }
        }
        (RelationEnd::None, text)
    }

    /// `Name : member` or `A "1" <|-- "*" B : label`.
    fn relation_or_member(&mut self, text: &str, line: usize) -> Result<(), Error> {
        let (from, rest) = self.mention(text, line)?;
        let t = rest.trim_start();
        if let Some(member) = t.strip_prefix(':') {
            return self.member(from, member, line);
        }
        let t = strip_comment(t);
        let mut t = t.trim_start();
        let mut from_cardinality = None;
        if let Some((_, after)) = quoted(t) {
            from_cardinality =
                Some(shown(&t[..t.len() - after.len()], line)?).filter(|c| !c.is_empty());
            t = after.trim_start();
        }
        let (from_end, after) = Self::end_mark(t, true);
        let (relation_line, after) = if let Some(rest) = after.strip_prefix("--") {
            (RelationLine::Solid, rest)
        } else if let Some(rest) = after.strip_prefix("..") {
            (RelationLine::Dotted, rest)
        } else {
            let found: String = t.chars().take(16).collect();
            return Err(Error::parse(
                line,
                if found.is_empty() {
                    format!(
                        "expected a relation or `: member` after {}",
                        self.classes[from].id
                    )
                } else {
                    format!("expected a relation such as `-->` or `: member`, found {found:?}")
                },
            ));
        };
        let (to_end, after) = Self::end_mark(after, false);
        let mut t = after.trim_start();
        let mut to_cardinality = None;
        if let Some((_, after)) = quoted(t) {
            to_cardinality =
                Some(shown(&t[..t.len() - after.len()], line)?).filter(|c| !c.is_empty());
            t = after.trim_start();
        }
        let (to, after) = self.mention(t, line)?;
        let after = after.trim_start();
        let label = match after.strip_prefix(':') {
            Some(label) => Some(shown(label, line)?).filter(|l| !l.is_empty()),
            None if after.is_empty() => None,
            None => return trailing(after, line),
        };
        self.relations.push(Relation {
            from: self.classes[from].id.clone(),
            to: self.classes[to].id.clone(),
            line: relation_line,
            from_end,
            to_end,
            from_cardinality,
            to_cardinality,
            label,
        });
        Ok(())
    }

    fn finish(self) -> Class {
        let classes = self
            .classes
            .into_iter()
            .map(|c| ClassBox {
                style: self.defs.resolve(&c.classes, &c.styles),
                label: c.label.unwrap_or(c.name),
                id: c.id,
                annotations: c.annotations,
                members: c.members,
                namespace: c.namespace,
                classes: c.classes,
            })
            .collect();
        Class {
            direction: self.direction.unwrap_or(Direction::TB),
            classes,
            relations: self.relations,
            namespaces: self.namespaces,
            notes: self.notes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_parts() {
        assert_eq!(generics("List~int~", 1).unwrap(), "List<int>");
        assert_eq!(
            generics("Map~K, List~V~~ get(List~int~ a, Set~T~ b)", 1).unwrap(),
            "Map<K, List<V>> get(List<int> a, Set<T> b)"
        );
        assert_eq!(generics("a ~ b", 1).unwrap(), "a ~ b");
        assert_eq!(generics("List~int", 1).unwrap(), "List~int");
        assert_eq!(generic_len("~T~ x"), Some(3));
        assert_eq!(generic_len("~Map~K~~{"), Some(8));
        assert_eq!(generic_len("~T"), None);
        let deep = "A~".repeat(70);
        assert!(generics(&deep, 1).is_err());
    }
}
