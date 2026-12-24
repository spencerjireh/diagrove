//! The reference stub's sequence diagram reader: enough of 06 ("Structure: sequence
//! diagram") to read the judge's own sources. Written for this crate only.

use super::fault::Faulty;
use super::source::{text, Refused, Source};
use crate::structure::{
    Block, BlockKind, Head, Item, Message, MessageLine, Note, Participant, ParticipantBox,
    ParticipantKind, Placement, Section, Sequence,
};
use std::collections::HashMap;

/// Blocks nested deeper than this are refused, so that no source can overflow.
const MAX_DEPTH: usize = 500;

struct Open {
    kind: BlockKind,
    line: usize,
    sections: Vec<Section>,
}

struct Reader {
    fault: Faulty,
    participants: Vec<Participant>,
    declared: Vec<Participant>,
    seen: HashMap<String, usize>,
    boxes: Vec<ParticipantBox>,
    in_box: Option<usize>,
    autonumber: bool,
    /// The blocks that are open; items go to the last section of the last one.
    open: Vec<Open>,
    items: Vec<Item>,
    /// With the fault that lists a nested block after its parent.
    late: Vec<Item>,
    active: HashMap<String, usize>,
    errors: Vec<Refused>,
}

fn is_id(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The CSS colour names, lower case.
const COLOURS: &[&str] = &[
    "aliceblue",
    "antiquewhite",
    "aqua",
    "aquamarine",
    "azure",
    "beige",
    "bisque",
    "black",
    "blanchedalmond",
    "blue",
    "blueviolet",
    "brown",
    "burlywood",
    "cadetblue",
    "chartreuse",
    "chocolate",
    "coral",
    "cornflowerblue",
    "cornsilk",
    "crimson",
    "cyan",
    "darkblue",
    "darkcyan",
    "darkgoldenrod",
    "darkgray",
    "darkgreen",
    "darkgrey",
    "darkkhaki",
    "darkmagenta",
    "darkolivegreen",
    "darkorange",
    "darkorchid",
    "darkred",
    "darksalmon",
    "darkseagreen",
    "darkslateblue",
    "darkslategray",
    "darkslategrey",
    "darkturquoise",
    "darkviolet",
    "deeppink",
    "deepskyblue",
    "dimgray",
    "dimgrey",
    "dodgerblue",
    "firebrick",
    "floralwhite",
    "forestgreen",
    "fuchsia",
    "gainsboro",
    "ghostwhite",
    "gold",
    "goldenrod",
    "gray",
    "green",
    "greenyellow",
    "grey",
    "honeydew",
    "hotpink",
    "indianred",
    "indigo",
    "ivory",
    "khaki",
    "lavender",
    "lavenderblush",
    "lawngreen",
    "lemonchiffon",
    "lightblue",
    "lightcoral",
    "lightcyan",
    "lightgoldenrodyellow",
    "lightgray",
    "lightgreen",
    "lightgrey",
    "lightpink",
    "lightsalmon",
    "lightseagreen",
    "lightskyblue",
    "lightslategray",
    "lightslategrey",
    "lightsteelblue",
    "lightyellow",
    "lime",
    "limegreen",
    "linen",
    "magenta",
    "maroon",
    "mediumaquamarine",
    "mediumblue",
    "mediumorchid",
    "mediumpurple",
    "mediumseagreen",
    "mediumslateblue",
    "mediumspringgreen",
    "mediumturquoise",
    "mediumvioletred",
    "midnightblue",
    "mintcream",
    "mistyrose",
    "moccasin",
    "navajowhite",
    "navy",
    "oldlace",
    "olive",
    "olivedrab",
    "orange",
    "orangered",
    "orchid",
    "palegoldenrod",
    "palegreen",
    "paleturquoise",
    "palevioletred",
    "papayawhip",
    "peachpuff",
    "peru",
    "pink",
    "plum",
    "powderblue",
    "purple",
    "rebeccapurple",
    "red",
    "rosybrown",
    "royalblue",
    "saddlebrown",
    "salmon",
    "sandybrown",
    "seagreen",
    "seashell",
    "sienna",
    "silver",
    "skyblue",
    "slateblue",
    "slategray",
    "slategrey",
    "snow",
    "springgreen",
    "steelblue",
    "tan",
    "teal",
    "thistle",
    "tomato",
    "turquoise",
    "violet",
    "wheat",
    "white",
    "whitesmoke",
    "yellow",
    "yellowgreen",
];

/// Arrows, longest first.
const ARROWS: &[(&str, MessageLine, Head)] = &[
    ("<<-->>", MessageLine::Dotted, Head::Both),
    ("<<->>", MessageLine::Solid, Head::Both),
    ("-->>", MessageLine::Dotted, Head::Arrow),
    ("->>", MessageLine::Solid, Head::Arrow),
    ("--x", MessageLine::Dotted, Head::Cross),
    ("--)", MessageLine::Dotted, Head::Open),
    ("-->", MessageLine::Dotted, Head::None),
    ("-x", MessageLine::Solid, Head::Cross),
    ("-)", MessageLine::Solid, Head::Open),
    ("->", MessageLine::Solid, Head::None),
];

pub fn parse(src: &Source, fault: Faulty) -> Result<Sequence, Refused> {
    let (line, header) = src.header;
    if header.trim().trim_end_matches(';') != "sequenceDiagram" {
        return Err(Refused::parse(
            if fault.on("line-zero") { 0 } else { line },
            "nothing may follow sequenceDiagram on its line",
        ));
    }
    let mut r = Reader {
        fault,
        participants: Vec::new(),
        declared: Vec::new(),
        seen: HashMap::new(),
        boxes: Vec::new(),
        in_box: None,
        autonumber: false,
        open: Vec::new(),
        items: Vec::new(),
        late: Vec::new(),
        active: HashMap::new(),
        errors: Vec::new(),
    };
    let mut box_line = 0;
    for &(n, raw) in &src.lines {
        let was_in_box = r.in_box.is_some();
        if let Err(e) = r.line(n, raw.trim()) {
            if fault.on("line-of-last-error") {
                r.errors.push(e);
            } else {
                return Err(e);
            }
        }
        if !was_in_box && r.in_box.is_some() {
            box_line = n;
        }
        if r.open.len() > 2000 && fault.on("panic-when-deep") {
            panic!("nested too deeply");
        }
    }
    if let Some(e) = r.errors.pop() {
        return Err(e);
    }
    if r.in_box.is_some() {
        return Err(Refused::parse(box_line, "a box is not closed by end"));
    }
    if let Some(first) = r.open.first() {
        return Err(Refused::parse(first.line, "a block is not closed by end"));
    }
    let mut items = r.items;
    items.extend(r.late);
    let mut participants = r.participants;
    if fault.on("participants-declared-first") {
        let declared = r.declared;
        participants.retain(|p| !declared.iter().any(|d| d.id == p.id));
        let mut all = declared;
        all.extend(participants);
        participants = all;
    }
    Ok(Sequence {
        participants,
        boxes: r.boxes,
        autonumber: r.autonumber && !fault.on("autonumber-false"),
        items,
    })
}

impl Reader {
    fn mention(&mut self, id: &str) {
        if !self.seen.contains_key(id) {
            self.seen.insert(id.to_owned(), self.participants.len());
            self.participants.push(Participant {
                id: id.to_owned(),
                label: id.to_owned(),
                kind: ParticipantKind::Participant,
            });
        }
    }

    fn push(&mut self, item: Item) {
        match self.open.last_mut() {
            Some(o) => match o.sections.last_mut() {
                Some(s) => s.items.push(item),
                None => unreachable!("an open block has a section"),
            },
            None => self.items.push(item),
        }
    }

    fn unsupported(&self, n: usize, message: String) -> Refused {
        if self.fault.on("unsupported-syntax-is-parse") {
            Refused::parse(n, message)
        } else {
            Refused::unsupported(n, message)
        }
    }

    fn line(&mut self, n: usize, t: &str) -> Result<(), Refused> {
        let word: String = t.chars().take_while(|&c| is_id(c)).collect();
        let after = &t[word.len()..];
        let keyword = after.is_empty() || after.starts_with([' ', '\t']);
        let rest = after.trim();
        if keyword {
            match word.as_str() {
                "participant" | "actor" => return self.participant(n, &word, rest),
                "create" | "destroy" if self.fault.on("create-ignored") => return Ok(()),
                "create" | "destroy" | "link" | "links" | "properties" => {
                    return Err(self.unsupported(n, format!("{word} is not supported yet")));
                }
                _ => {}
            }
        }
        if self.in_box.is_some() {
            if keyword && word == "end" {
                self.in_box = None;
                return Ok(());
            }
            return Err(Refused::parse(n, "only participants may stand in a box"));
        }
        if !keyword {
            return self.message(n, t);
        }
        let block = |kind| (kind, rest.to_owned());
        let opened = match word.as_str() {
            "loop" => Some(block(BlockKind::Loop)),
            "alt" => Some(block(BlockKind::Alt)),
            "opt" => Some(block(BlockKind::Opt)),
            "par" => Some(block(BlockKind::Par)),
            "critical" => Some(block(BlockKind::Critical)),
            "break" => Some(block(BlockKind::Break)),
            "rect" => Some(block(BlockKind::Rect)),
            _ => None,
        };
        if let Some((kind, label)) = opened {
            if self.open.len() >= MAX_DEPTH && !self.fault.on("panic-when-deep") {
                return Err(Refused::parse(n, "blocks are nested too deeply"));
            }
            if kind == BlockKind::Rect && label.is_empty() {
                return Err(Refused::parse(n, "rect without a colour"));
            }
            let label = if self.fault.on("section-label-dropped")
                || (kind == BlockKind::Rect && self.fault.on("rect-label-empty"))
            {
                String::new()
            } else {
                text(&label, self.fault)
            };
            self.open.push(Open {
                kind,
                line: n,
                sections: vec![Section {
                    label,
                    items: Vec::new(),
                }],
            });
            return Ok(());
        }
        match word.as_str() {
            "box" => {
                if !self.open.is_empty() {
                    return Err(Refused::parse(n, "a box may not stand in a block"));
                }
                let (color, label) = self.box_head(rest);
                self.boxes.push(ParticipantBox {
                    label,
                    color,
                    participants: Vec::new(),
                });
                self.in_box = Some(self.boxes.len() - 1);
                Ok(())
            }
            "end" => {
                let Some(o) = self.open.pop() else {
                    if self.fault.on("end-without-block-accepted") {
                        return Ok(());
                    }
                    return Err(Refused::parse(n, "end without a block"));
                };
                let item = Item::Block(Block {
                    kind: o.kind,
                    sections: o.sections,
                });
                if self.fault.on("blocks-flattened") && !self.open.is_empty() {
                    self.late.push(item);
                } else {
                    self.push(item);
                }
                Ok(())
            }
            "else" | "and" | "option" => {
                let wanted = match word.as_str() {
                    "else" => BlockKind::Alt,
                    "and" => BlockKind::Par,
                    _ => BlockKind::Critical,
                };
                let fault = self.fault;
                match self.open.last_mut() {
                    Some(o) if o.kind == wanted => {
                        if fault.on("else-not-a-section") && wanted == BlockKind::Alt {
                            return Ok(());
                        }
                        o.sections.push(Section {
                            label: if fault.on("section-label-dropped") {
                                String::new()
                            } else {
                                text(rest, fault)
                            },
                            items: Vec::new(),
                        });
                        Ok(())
                    }
                    _ => Err(Refused::parse(n, format!("{word} has no block to divide"))),
                }
            }
            "autonumber" => {
                self.autonumber = true;
                Ok(())
            }
            "activate" | "deactivate" => {
                if rest.is_empty() || !rest.chars().all(is_id) {
                    return Err(Refused::parse(n, format!("{word} needs a participant")));
                }
                self.mention(rest);
                if word == "activate" {
                    *self.active.entry(rest.to_owned()).or_default() += 1;
                    self.push(Item::Activate(rest.to_owned()));
                } else {
                    self.end_activation(n, rest)?;
                    self.push(Item::Deactivate(rest.to_owned()));
                }
                Ok(())
            }
            w if w.eq_ignore_ascii_case("note") => self.note(n, rest),
            _ => self.message(n, t),
        }
    }

    fn end_activation(&mut self, n: usize, who: &str) -> Result<(), Refused> {
        let count = self.active.entry(who.to_owned()).or_default();
        if *count == 0 {
            if self.fault.on("deactivate-inactive-accepted") {
                return Ok(());
            }
            return Err(Refused::parse(n, format!("{who} is not active")));
        }
        *count -= 1;
        Ok(())
    }

    fn participant(&mut self, n: usize, word: &str, rest: &str) -> Result<(), Refused> {
        let id: String = rest.chars().take_while(|&c| is_id(c)).collect();
        if id.is_empty() {
            return Err(Refused::parse(n, format!("{word} needs a name")));
        }
        let tail = rest[id.len()..].trim();
        let label = match tail.strip_prefix("as") {
            Some(l) if l.starts_with([' ', '\t']) && !self.fault.on("alias-ignored") => {
                text(l.trim(), self.fault)
            }
            Some(l) if l.starts_with([' ', '\t']) || l.is_empty() => id.clone(),
            _ if tail.is_empty() => id.clone(),
            _ => return Err(Refused::parse(n, format!("unexpected {tail}"))),
        };
        let kind = if word == "actor" && !self.fault.on("actor-is-participant") {
            ParticipantKind::Actor
        } else {
            ParticipantKind::Participant
        };
        self.mention(&id);
        let at = self.seen[&id];
        self.participants[at].label = label;
        self.participants[at].kind = kind;
        self.declared.push(self.participants[at].clone());
        if let Some(b) = self.in_box {
            self.boxes[b].participants.push(id);
        }
        Ok(())
    }

    /// `box [colour] [label]`: a first word that is a CSS colour name, `rgb(...)`,
    /// `rgba(...)` or `transparent` is the colour.
    fn box_head(&self, rest: &str) -> (Option<String>, Option<String>) {
        let lower = rest.to_ascii_lowercase();
        let functional = lower.starts_with("rgb(") || lower.starts_with("rgba(");
        let cut = if functional {
            rest.find(')').map(|p| p + 1)
        } else {
            let first = lower.split_whitespace().next().unwrap_or("");
            (first == "transparent" || COLOURS.contains(&first)).then_some(first.len())
        };
        let missed =
            self.fault.on("box-colour-missed") && (functional || lower.starts_with("transparent"));
        let cut = if missed { None } else { cut };
        let (color, label) = match cut {
            Some(c) => (Some(rest[..c].to_owned()), rest[c..].trim()),
            None => (None, rest),
        };
        let label = if label.is_empty() {
            self.fault.on("box-label-not-null").then(String::new)
        } else {
            Some(text(label, self.fault))
        };
        (color, label)
    }

    fn note(&mut self, n: usize, rest: &str) -> Result<(), Refused> {
        let (head, body) = rest
            .split_once(':')
            .ok_or_else(|| Refused::parse(n, "a note needs a text after a colon"))?;
        let head = head.trim();
        let (placement, who) = if let Some(w) = head.strip_prefix("left of ") {
            (Placement::Left, w)
        } else if let Some(w) = head.strip_prefix("right of ") {
            (Placement::Right, w)
        } else if let Some(w) = head.strip_prefix("over ") {
            (Placement::Over, w)
        } else {
            return Err(Refused::parse(n, "a note is left of, right of or over"));
        };
        let mut who: Vec<String> = who.split(',').map(|w| w.trim().to_owned()).collect();
        let most = if placement == Placement::Over { 2 } else { 1 };
        if who.len() > most || who.iter().any(|w| w.is_empty() || !w.chars().all(is_id)) {
            return Err(Refused::parse(
                n,
                "a note names one participant, or two for over",
            ));
        }
        for w in &who {
            self.mention(w);
        }
        if self.fault.on("note-over-one") {
            who.truncate(1);
        }
        self.push(Item::Note(Note {
            placement,
            participants: who,
            text: text(body.trim(), self.fault),
        }));
        Ok(())
    }

    fn message(&mut self, n: usize, t: &str) -> Result<(), Refused> {
        let bad = || Refused::parse(n, format!("not a statement: {t}"));
        let from: String = t.chars().take_while(|&c| is_id(c)).collect();
        if from.is_empty() {
            return Err(bad());
        }
        let rest = t[from.len()..].trim_start();
        let &(arrow, line, head) = ARROWS
            .iter()
            .find(|(a, _, _)| rest.starts_with(a))
            .ok_or_else(bad)?;
        let mut rest = &rest[arrow.len()..];
        let (mut activate, mut deactivate) = (false, false);
        if let Some(r) = rest.strip_prefix('+') {
            activate = true;
            rest = r;
        } else if let Some(r) = rest.strip_prefix('-') {
            deactivate = true;
            rest = r;
        }
        let rest = rest.trim_start();
        let to: String = rest.chars().take_while(|&c| is_id(c)).collect();
        if to.is_empty() {
            return Err(bad());
        }
        let body = rest[to.len()..]
            .trim_start()
            .strip_prefix(':')
            .ok_or_else(bad)?;
        self.mention(&from);
        self.mention(&to);
        if activate {
            *self.active.entry(to.clone()).or_default() += 1;
        }
        if deactivate {
            self.end_activation(n, &from)?;
        }
        let f = self.fault;
        if f.on("activate-flag-dropped") {
            activate = false;
        }
        if f.on("deactivate-on-receiver") && deactivate {
            deactivate = false;
            activate = true;
        }
        let body = if f.on("text-untrimmed") {
            body.trim_end_matches(['\r', '\n'])
        } else {
            body.trim()
        };
        self.push(Item::Message(Message {
            from,
            to,
            text: text(body, f),
            line: if f.on("dotted-message-solid") {
                MessageLine::Solid
            } else {
                line
            },
            head: match head {
                Head::Open if f.on("open-head-is-arrow") => Head::Arrow,
                Head::Both if f.on("both-is-arrow") => Head::Arrow,
                h => h,
            },
            activate,
            deactivate,
        }));
        Ok(())
    }
}
