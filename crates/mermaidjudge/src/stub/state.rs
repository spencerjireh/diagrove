//! The reference stub's state diagram reader: 06, "Structure: state diagram", read
//! line by line. Written for this crate only.

use super::fault::Faulty;
use super::source::{Refused, Source};
use super::third::{css, word, Common, Cur, DEPTH};
use crate::structure::{Side, State, StateDiagram, StateKind, StateNote, Transition};
use std::collections::HashMap;

struct Rec {
    id: String,
    named: Option<String>,
    descriptions: Vec<String>,
    kind: StateKind,
    parent: Option<String>,
}

struct OpenNote {
    state: String,
    placement: Side,
    lines: Vec<String>,
    line: usize,
}

struct Reader {
    common: Common,
    fault: Faulty,
    states: Vec<Rec>,
    ix: HashMap<String, usize>,
    transitions: Vec<Transition>,
    notes: Vec<StateNote>,
    /// The open composites, outermost first, with the lines that opened them.
    open: Vec<(String, usize)>,
    note: Option<OpenNote>,
}

pub fn parse(src: &Source, fault: Faulty) -> Result<StateDiagram, Refused> {
    let mut r = Reader {
        common: Common::new(fault),
        fault,
        states: Vec::new(),
        ix: HashMap::new(),
        transitions: Vec::new(),
        notes: Vec::new(),
        open: Vec::new(),
        note: None,
    };
    let rest = word(src.header.1.trim()).1;
    if !rest.is_empty() {
        return Err(Refused::parse(src.header.0, format!("unexpected {rest}")));
    }
    for &(n, raw) in &src.lines {
        r.line(n, raw)?;
    }
    if let Some(note) = &r.note {
        if !fault.on("st-unclosed-note-accepted") {
            return Err(Refused::parse(
                note.line,
                "a note is not closed by end note",
            ));
        }
    }
    if let Some((_, n)) = r.open.first() {
        return Err(Refused::parse(*n, "a composite state is not closed by }"));
    }
    Ok(r.finish())
}

impl Reader {
    fn state(&mut self, id: &str) -> usize {
        if let Some(&i) = self.ix.get(id) {
            if self.fault.on("st-parent-is-last") {
                self.states[i].parent = self.open.last().map(|(p, _)| p.clone());
            }
            return i;
        }
        self.states.push(Rec {
            id: id.to_owned(),
            named: None,
            descriptions: Vec::new(),
            kind: StateKind::State,
            parent: if self.fault.on("st-parent-null") {
                None
            } else {
                self.open.last().map(|(p, _)| p.clone())
            },
        });
        self.ix.insert(id.to_owned(), self.states.len() - 1);
        self.states.len() - 1
    }

    /// An end of a transition: `[*]` or a state id, with an optional `:::name`.
    fn end(&mut self, n: usize, c: &mut Cur, source: bool) -> Result<String, Refused> {
        if c.take("[*]") {
            let scope = match self.open.last() {
                Some((p, _)) if !self.fault.on("st-star-is-root") => p.clone(),
                _ => "root".to_owned(),
            };
            let start = source || self.fault.on("st-star-always-start");
            let id = format!("{scope}_{}", if start { "start" } else { "end" });
            let i = self.state(&id);
            self.states[i].kind = if start {
                StateKind::Start
            } else {
                StateKind::End
            };
            return Ok(id);
        }
        let id = c.ident();
        if id.is_empty() {
            return Err(Refused::parse(
                n,
                format!("a state such as A or [*] is expected before {:?}", c.rest()),
            ));
        }
        self.state(&id);
        if let Some(name) = css(c, n)? {
            self.common.add_class(&id, &name);
        }
        Ok(id)
    }

    fn line(&mut self, n: usize, raw: &str) -> Result<(), Refused> {
        let t = raw.trim();
        if let Some(note) = &mut self.note {
            if t == "end note" {
                let note = self.note.take().unwrap_or_else(|| unreachable!());
                // Reading: the block's text is trimmed as a whole, as upstream does,
                // so a line keeps what it is indented by beyond the first.
                let joined = if self.fault.on("st-note-lines-spaced") {
                    note.lines.join(" ")
                } else {
                    note.lines.join("\n")
                };
                let text = self.common.text(joined.trim());
                self.notes.push(StateNote {
                    state: note.state,
                    placement: note.placement,
                    text,
                });
            } else {
                note.lines.push(raw.trim_end().to_owned());
            }
            return Ok(());
        }
        if self.common.line(n, t, self.open.is_empty(), "class")? {
            return Ok(());
        }
        let (first, rest) = word(t);
        if t == "hide empty description" || first == "scale" {
            return Ok(());
        }
        if t == "}" {
            return match self.open.pop() {
                Some(_) => Ok(()),
                None => Err(Refused::parse(n, "} without a composite state to close")),
            };
        }
        if t == "--" {
            if self.fault.on("st-concurrent-accepted") {
                return Ok(());
            }
            return Err(self
                .common
                .unsupported(n, "concurrent regions are not supported yet"));
        }
        if first == "note" {
            return self.note(n, rest);
        }
        if first == "state" {
            return self.declare(n, rest);
        }
        let mut c = Cur::new(t);
        let from = self.end(n, &mut c, true)?;
        c.ws();
        if c.take("-->") {
            c.ws();
            let to = self.end(n, &mut c, false)?;
            c.ws();
            let mut label = None;
            if c.take(":") {
                let text = self.common.plain(n, &c.rest())?;
                if !text.is_empty() {
                    label = Some(text);
                }
            } else if !c.done() {
                return Err(Refused::parse(n, format!("unexpected {}", c.rest())));
            }
            if self.fault.on("st-label-not-null") && label.is_none() {
                label = Some(String::new());
            }
            self.transitions.push(Transition { from, to, label });
            return Ok(());
        }
        if c.take(":") {
            if from.ends_with("_start") && t.starts_with("[*]") {
                return Err(Refused::parse(n, "[*] has no description"));
            }
            let text = self.common.plain(n, &c.rest())?;
            let i = self.state(&from);
            self.states[i].descriptions.push(text);
            return Ok(());
        }
        if c.done() && !t.starts_with("[*]") {
            return Ok(());
        }
        Err(Refused::parse(
            n,
            format!("a transition is written A --> B; unexpected {:?}", c.rest()),
        ))
    }

    /// `state "Text" as Name`, `state Name`, `state Name <<choice>>`, each with an
    /// optional `{`.
    fn declare(&mut self, n: usize, rest: &str) -> Result<(), Refused> {
        let mut c = Cur::new(rest);
        let mut named = None;
        if let Some(q) = c.quoted() {
            named = Some(self.common.plain(n, &q)?);
            c.ws();
            if !(c.take("as ") || c.take("as\t")) {
                return Err(Refused::parse(n, "write it as state \"Text\" as Name"));
            }
            c.ws();
        }
        let id = c.ident();
        if id.is_empty() {
            return Err(Refused::parse(
                n,
                format!("a state name is expected before {:?}", c.rest()),
            ));
        }
        let i = self.state(&id);
        if named.is_some() && !self.fault.on("st-as-ignored") {
            self.states[i].named = named;
        }
        if let Some(name) = css(&mut c, n)? {
            self.common.add_class(&id, &name);
        }
        c.ws();
        let tail = c.rest();
        let kind = match tail.as_str() {
            "" => None,
            "{" => Some(StateKind::Composite),
            "<<choice>>" | "[[choice]]" => Some(StateKind::Choice),
            "<<fork>>" | "[[fork]]" => Some(StateKind::Fork),
            "<<join>>" | "[[join]]" => Some(StateKind::Join),
            other => return Err(Refused::parse(n, format!("unexpected {other}"))),
        };
        if let Some(k) = kind {
            self.states[i].kind = match k {
                StateKind::Join if self.fault.on("st-join-is-fork") => StateKind::Fork,
                StateKind::Choice if self.fault.on("st-choice-is-state") => StateKind::State,
                StateKind::Composite if self.fault.on("st-composite-is-state") => StateKind::State,
                k => k,
            };
        }
        if kind == Some(StateKind::Composite) {
            let deep = self.open.len() >= DEPTH;
            if deep && self.fault.on("st-panic-when-deep") {
                panic!("nested too deeply");
            }
            if deep && !self.fault.on("st-deep-accepted") {
                return Err(self
                    .common
                    .unsupported(n, "composite states nest deeper than 64"));
            }
            self.open.push((id, n));
        }
        Ok(())
    }

    /// `note left of Name : text`, or `note right of Name` with the text on the
    /// lines up to `end note`.
    fn note(&mut self, n: usize, rest: &str) -> Result<(), Refused> {
        let bad = || {
            Refused::parse(
                n,
                "write a note as note left of State : text, or note right of State ... end note",
            )
        };
        let (side, rest) = word(rest);
        let placement = match side {
            "left" => Side::Left,
            "right" => Side::Right,
            _ => return Err(bad()),
        };
        let placement = if self.fault.on("st-note-side-swapped") {
            match placement {
                Side::Left => Side::Right,
                Side::Right => Side::Left,
            }
        } else {
            placement
        };
        let (of, rest) = word(rest);
        if of != "of" {
            return Err(bad());
        }
        let mut c = Cur::new(rest);
        let id = c.ident();
        if id.is_empty() {
            return Err(bad());
        }
        c.ws();
        if !self.fault.on("st-note-no-state") {
            self.state(&id);
        }
        if c.take(":") {
            let text = self.common.plain(n, &c.rest())?;
            self.notes.push(StateNote {
                state: id,
                placement,
                text,
            });
            return Ok(());
        }
        if !c.done() {
            return Err(bad());
        }
        self.note = Some(OpenNote {
            state: id,
            placement,
            lines: Vec::new(),
            line: n,
        });
        Ok(())
    }

    fn finish(mut self) -> StateDiagram {
        let f = self.fault;
        if f.on("st-states-sorted") {
            self.states.sort_by(|a, b| a.id.cmp(&b.id));
        }
        let states = self
            .states
            .into_iter()
            .map(|mut rec| {
                let star = matches!(rec.kind, StateKind::Start | StateKind::End);
                let label = if star {
                    if f.on("st-star-label-is-id") {
                        rec.id.clone()
                    } else {
                        String::new()
                    }
                } else if let Some(named) = rec.named.take() {
                    named
                } else if (rec.descriptions.len() == 1 && !f.on("st-description-not-label"))
                    || (!rec.descriptions.is_empty() && f.on("st-first-description-is-label"))
                {
                    rec.descriptions.remove(0)
                } else {
                    rec.id.clone()
                };
                State {
                    label,
                    descriptions: rec.descriptions,
                    kind: rec.kind,
                    parent: rec.parent,
                    classes: self.common.classes_of(&rec.id),
                    style: self.common.style_of(&rec.id),
                    id: rec.id,
                }
            })
            .collect();
        StateDiagram {
            direction: self.common.direction,
            states,
            transitions: self.transitions,
            notes: self.notes,
        }
    }
}
