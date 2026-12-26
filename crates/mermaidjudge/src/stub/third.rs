//! What the reference stub's class, state and ER readers share (06, "Contract (M5,
//! third round)", "Common to the three"): `direction`, `classDef`, `class` or
//! `cssClass`, `style`, the lines that are read and ignored, and the text rules.

use super::fault::Faulty;
use super::source::{text, Refused};
use crate::structure::{Direction, Styles};
use std::collections::HashMap;

pub type Props = Vec<(String, String)>;

/// "Nesting deeper than 64 is refused."
pub const DEPTH: usize = 64;

pub struct Common {
    pub fault: Faulty,
    pub direction: Direction,
    directed: bool,
    defs: HashMap<String, Props>,
    /// `class a,b name` and `:::name`, per id in the order given.
    classes: HashMap<String, Vec<String>>,
    styles: HashMap<String, Props>,
    clicked: std::collections::HashSet<String>,
    /// Inside `accDescr { ... }`.
    describing: bool,
}

pub fn direction(word: &str) -> Option<Direction> {
    match word {
        "TB" | "TD" => Some(Direction::TB),
        "BT" => Some(Direction::BT),
        "LR" => Some(Direction::LR),
        "RL" => Some(Direction::RL),
        _ => None,
    }
}

/// `fill:#f9f, stroke : #333` as pairs; `None` when a part has no colon.
fn props(s: &str) -> Option<Props> {
    let mut out = Props::new();
    for part in s.split(',') {
        let (k, v) = part.split_once(':')?;
        if k.trim().is_empty() {
            return None;
        }
        out.push((k.trim().to_owned(), v.trim().to_owned()));
    }
    (!out.is_empty()).then_some(out)
}

/// The first word of a line and what follows it.
pub fn word(t: &str) -> (&str, &str) {
    match t.split_once(char::is_whitespace) {
        Some((w, rest)) => (w, rest.trim()),
        None => (t, ""),
    }
}

/// Whether `what` stands in `t` outside double quotes.
pub fn outside_quotes(t: &str, what: &str) -> bool {
    let mut quoted = false;
    for (i, c) in t.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && t[i..].starts_with(what) {
            return true;
        }
    }
    false
}

impl Common {
    pub fn new(fault: Faulty) -> Common {
        Common {
            fault,
            direction: Direction::TB,
            directed: false,
            defs: HashMap::new(),
            classes: HashMap::new(),
            styles: HashMap::new(),
            clicked: std::collections::HashSet::new(),
            describing: false,
        }
    }

    pub fn unsupported(&self, n: usize, message: &str) -> Refused {
        if self.fault.on("th-unsupported-is-parse") {
            Refused::parse(n, message)
        } else {
            Refused::unsupported(n, message)
        }
    }

    /// A text without its quotes, with `<br>` forms as line feeds and entity codes
    /// decoded. A Markdown string is refused.
    pub fn plain(&self, n: usize, raw: &str) -> Result<String, Refused> {
        let t = raw.trim();
        let quoted = t.len() >= 2 && t.starts_with('"') && t.ends_with('"');
        let inner = if quoted { &t[1..t.len() - 1] } else { t };
        if quoted && inner.starts_with('`') && !self.fault.on("th-markdown-drawn") {
            return Err(self.unsupported(n, "Markdown strings are not supported yet"));
        }
        if quoted && self.fault.on("th-quotes-kept") {
            return Ok(self.text(t));
        }
        Ok(self.text(inner))
    }

    pub fn text(&self, raw: &str) -> String {
        if self.fault.on("th-break-kept") {
            return text(&raw.replace('<', "\u{1}"), Faulty(None)).replace('\u{1}', "<");
        }
        if self.fault.on("th-entity-kept") {
            return text(&raw.replace('#', "\u{1}"), Faulty(None)).replace('\u{1}', "#");
        }
        text(raw, Faulty(None))
    }

    pub fn add_class(&mut self, id: &str, name: &str) {
        let of = self.classes.entry(id.to_owned()).or_default();
        if !of.iter().any(|c| c == name) {
            of.push(name.to_owned());
        }
    }

    /// The statements all three types share. `Ok(true)` when the line was one of
    /// them. `top` is false inside a body, where a `direction` is read and not used;
    /// `class_word` is `class` (state, ER) or `cssClass` (class diagram).
    pub fn line(
        &mut self,
        n: usize,
        t: &str,
        top: bool,
        class_word: &str,
    ) -> Result<bool, Refused> {
        if self.describing {
            self.describing = !t.contains('}');
            return Ok(true);
        }
        if outside_quotes(t, "@{") {
            return Err(self.unsupported(n, "the @{ } form is not supported yet"));
        }
        let (first, rest) = word(t);
        match first {
            "direction" => {
                let d = direction(rest)
                    .ok_or_else(|| Refused::parse(n, format!("unknown direction {rest}")))?;
                let keep_first = self.fault.on("th-direction-first-wins") && self.directed;
                let inner = !top && !self.fault.on("st-inner-direction-used");
                if !keep_first && !inner {
                    self.direction = if self.fault.on("th-td-is-lr") && rest == "TD" {
                        Direction::LR
                    } else {
                        d
                    };
                    self.directed = true;
                }
                Ok(true)
            }
            "classDef" => {
                let (names, styles) = word(rest);
                let p =
                    props(styles).ok_or_else(|| Refused::parse(n, "classDef without styles"))?;
                for name in names.split(',') {
                    self.defs.insert(name.trim().to_owned(), p.clone());
                }
                Ok(true)
            }
            "style" => {
                let (id, styles) = if let Some(quoted) = rest.strip_prefix('"') {
                    let (id, after) = quoted
                        .split_once('"')
                        .ok_or_else(|| Refused::parse(n, "a quoted name is not closed"))?;
                    (id, after.trim())
                } else {
                    word(rest)
                };
                let p =
                    props(styles).ok_or_else(|| Refused::parse(n, "style without properties"))?;
                self.styles.entry(id.to_owned()).or_default().extend(p);
                Ok(true)
            }
            w if w == class_word && (w == "cssClass" || !rest.is_empty()) => {
                // `class a,b name`; `cssClass "a,b" name`.
                let (ids, name) = if let Some(quoted) = rest.strip_prefix('"') {
                    let (ids, after) = quoted
                        .split_once('"')
                        .ok_or_else(|| Refused::parse(n, "a quoted list is not closed"))?;
                    (ids, after.trim())
                } else {
                    word(rest)
                };
                if name.is_empty() || ids.trim().is_empty() {
                    return Err(Refused::parse(n, format!("{w} without a class name")));
                }
                if !self.fault.on("th-class-statement-ignored") {
                    for id in ids.split(',') {
                        self.add_class(id.trim(), name);
                    }
                }
                Ok(true)
            }
            "click" | "link" | "callback" => {
                if let Some(id) = rest.split_whitespace().next() {
                    self.clicked.insert(id.to_owned());
                }
                Ok(true)
            }
            "title" if !self.fault.on("th-title-is-statement") => Ok(true),
            "accDescr" if rest.starts_with('{') => {
                self.describing = !rest.contains('}');
                Ok(true)
            }
            w if w == "accTitle"
                || w == "accDescr"
                || w.starts_with("accTitle:")
                || w.starts_with("accDescr:") =>
            {
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// The classes of an id, in the order given.
    pub fn classes_of(&self, id: &str) -> Vec<String> {
        let mut out: Vec<String> = self.classes.get(id).cloned().unwrap_or_default();
        if self.fault.on("th-click-adds-class") && self.clicked.contains(id) {
            out.push("clickable".to_owned());
        }
        out
    }

    /// `classDef default`, then the classes in order, then `style`.
    pub fn style_of(&self, id: &str) -> Styles {
        let mut out = Styles::new();
        let mut put = |p: &Props| {
            for (k, v) in p {
                out.insert(k.clone(), v.clone());
            }
        };
        if !self.fault.on("th-class-default-ignored") {
            if let Some(p) = self.defs.get("default") {
                put(p);
            }
        }
        let own = self.styles.get(id);
        if self.fault.on("th-style-before-classes") {
            own.iter().for_each(|p| put(p));
        }
        for c in self.classes.get(id).into_iter().flatten() {
            if let Some(p) = self.defs.get(c) {
                put(p);
            }
        }
        if !self.fault.on("th-style-before-classes") {
            own.iter().for_each(|p| put(p));
        }
        out
    }
}

/// A line read character by character.
pub struct Cur {
    pub s: Vec<char>,
    pub at: usize,
}

impl Cur {
    pub fn new(t: &str) -> Cur {
        Cur {
            s: t.chars().collect(),
            at: 0,
        }
    }

    pub fn peek(&self) -> Option<char> {
        self.s.get(self.at).copied()
    }

    pub fn peek_at(&self, n: usize) -> Option<char> {
        self.s.get(self.at + n).copied()
    }

    pub fn starts(&self, what: &str) -> bool {
        what.chars()
            .enumerate()
            .all(|(i, c)| self.peek_at(i) == Some(c))
    }

    pub fn take(&mut self, what: &str) -> bool {
        let ok = self.starts(what);
        if ok {
            self.at += what.chars().count();
        }
        ok
    }

    pub fn ws(&mut self) {
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.at += 1;
        }
    }

    pub fn done(&self) -> bool {
        self.at >= self.s.len()
    }

    pub fn rest(&self) -> String {
        self.s[self.at.min(self.s.len())..].iter().collect()
    }

    pub fn ident(&mut self) -> String {
        let start = self.at;
        while self.peek().is_some_and(is_ident) {
            self.at += 1;
        }
        self.s[start..self.at].iter().collect()
    }

    /// A `"quoted"` text at the cursor, with its quotes.
    pub fn quoted(&mut self) -> Option<String> {
        if self.peek() != Some('"') {
            return None;
        }
        let end = self.s[self.at + 1..].iter().position(|&c| c == '"')? + self.at + 1;
        let out: String = self.s[self.at..=end].iter().collect();
        self.at = end + 1;
        Some(out)
    }
}

pub fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// `:::name` at the cursor.
pub fn css(c: &mut Cur, n: usize) -> Result<Option<String>, Refused> {
    if !c.take(":::") {
        return Ok(None);
    }
    let name = c.ident();
    if name.is_empty() {
        return Err(Refused::parse(n, "::: without a class name"));
    }
    Ok(Some(name))
}
