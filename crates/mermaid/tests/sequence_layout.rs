//! The sequence diagram's layout: the rules of 06 ("Layout: Sequence diagram") checked
//! on fixtures and on generated diagrams, roles, determinism and size. The sources are
//! written for this project.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use diagrove_mermaid::structure::{
    BlockKind, Item, MessageHead, MessageLine, NotePlacement, Sequence,
};
use diagrove_mermaid::{render, Diagram, ROLE};
use diagrove_model::{Document, Element, ElementKind, Page};
use diagrove_text::Fonts;
use proptest::prelude::*;

/// A box: left, top, right, bottom.
type Rect = [f64; 4];

fn role(e: &Element) -> Option<&str> {
    e.metadata
        .iter()
        .find(|(k, _)| k == ROLE)
        .map(|(_, v)| v.as_str())
}

/// A shape's rectangle; an edge's is the box of its points.
fn bounds(e: &Element) -> Rect {
    let g = e
        .geometry
        .as_ref()
        .expect("a generated element has a geometry");
    match e.kind {
        ElementKind::Edge => {
            let points: Vec<_> = g
                .source_point
                .iter()
                .chain(&g.points)
                .chain(&g.target_point)
                .collect();
            assert!(points.len() >= 2, "an edge has two ends");
            let xs = points.iter().map(|p| p.x);
            let ys = points.iter().map(|p| p.y);
            [
                xs.clone().fold(f64::INFINITY, f64::min),
                ys.clone().fold(f64::INFINITY, f64::min),
                xs.fold(f64::NEG_INFINITY, f64::max),
                ys.fold(f64::NEG_INFINITY, f64::max),
            ]
        }
        _ => [g.x, g.y, g.x + g.width, g.y + g.height],
    }
}

fn contains(outer: Rect, inner: Rect) -> bool {
    outer[0] <= inner[0] && outer[1] <= inner[1] && outer[2] >= inner[2] && outer[3] >= inner[3]
}

struct Drawn {
    diagram: Sequence,
    page: Page,
}

impl Drawn {
    fn of(source: &str, fonts: &Fonts) -> Drawn {
        let rendered = render(source, fonts).unwrap_or_else(|e| panic!("refused: {e}\n{source}"));
        let Diagram::Sequence(diagram) = rendered.structure else {
            panic!("not a sequence diagram");
        };
        Drawn {
            diagram,
            page: rendered.page,
        }
    }

    fn by_role(&self) -> HashMap<&str, &Element> {
        let mut map = HashMap::new();
        for e in self.page.elements() {
            if e.kind == ElementKind::Structural {
                continue;
            }
            let r = role(e).expect("every generated element has a role");
            if !r.starts_with("part:") {
                assert!(map.insert(r, e).is_none(), "role {r} is given twice");
            }
        }
        map
    }

    /// Every rule of the contract.
    fn check(&self) {
        let d = &self.diagram;
        let page = &self.page;

        // One page: a root, one layer, the generated elements in it.
        let root = page.root.as_deref().expect("a root");
        let layers = page.layers();
        assert_eq!(layers.len(), 1);
        let layer = &layers[0].id;
        assert!(page.validate().is_empty(), "{:?}", page.validate());
        for e in page.elements() {
            if e.id == root || &e.id == layer {
                continue;
            }
            assert_eq!(e.parent.as_ref(), Some(layer));
            let r = role(e).expect("a role");
            if let Some(owner) = r.strip_prefix("part:") {
                assert!(
                    page.elements().iter().any(|o| role(o) == Some(owner)),
                    "part of a missing {owner}"
                );
            }
            for v in bounds(e) {
                assert!(v.is_finite());
            }
        }
        let by = self.by_role();
        let get = |r: String| {
            *by.get(r.as_str())
                .unwrap_or_else(|| panic!("no element {r}"))
        };

        // Participants: in order, tops aligned, apart; lifelines centred under them.
        let mut lifeline = HashMap::new();
        let mut previous: Option<Rect> = None;
        for p in &d.participants {
            let top = get(format!("participant:{}", p.id));
            let end = get(format!("participant-end:{}", p.id));
            let line = get(format!("lifeline:{}", p.id));
            assert_eq!(top.label, p.label);
            assert_eq!(end.label, p.label);
            assert_eq!(top.kind, ElementKind::Shape);
            assert_eq!(line.kind, ElementKind::Edge);
            let (t, e, l) = (bounds(top), bounds(end), bounds(line));
            if let Some(before) = previous {
                assert!(
                    t[0] >= before[2],
                    "participants overlap or are out of order"
                );
                assert_eq!(t[1], before[1], "tops are aligned");
            }
            previous = Some(t);
            assert_eq!(l[0], l[2], "a lifeline is vertical");
            assert!(
                (l[0] - (t[0] + t[2]) / 2.0).abs() < 0.01,
                "centred under its box"
            );
            assert!((l[0] - (e[0] + e[2]) / 2.0).abs() < 0.01);
            assert_eq!(l[1], t[3], "starts at the box");
            assert_eq!(l[3], e[1], "ends at the copy");
            assert!(e[1] > t[3]);
            lifeline.insert(p.id.as_str(), l[0]);
        }

        // Boxes hold their participants' boxes.
        for (i, b) in d.boxes.iter().enumerate() {
            let around = get(format!("box:{i}"));
            assert_eq!(around.label, b.label.clone().unwrap_or_default());
            for id in &b.participants {
                assert!(contains(
                    bounds(around),
                    bounds(get(format!("participant:{id}")))
                ));
                assert!(contains(
                    bounds(around),
                    bounds(get(format!("participant-end:{id}")))
                ));
            }
        }

        // Items in document order.
        let mut walk = Walk {
            by: &by,
            lifeline: &lifeline,
            below: previous.map_or(f64::NEG_INFINITY, |t| t[3]),
            last_message: f64::NEG_INFINITY,
            messages: 0,
            notes: 0,
            blocks: 0,
            activations: 0,
            numbered: d.autonumber,
            page,
        };
        let mut inside = Vec::new();
        walk.items(&d.items, &mut inside);
        let ends_top = d
            .participants
            .first()
            .map(|p| bounds(get(format!("participant-end:{}", p.id)))[1]);
        if let Some(ends_top) = ends_top {
            assert!(walk.below <= ends_top, "rows end above the bottom copies");
        }

        // Nothing is generated beyond what the structure has.
        let count = |prefix: &str| by.keys().filter(|r| r.starts_with(prefix)).count();
        assert_eq!(count("message:"), walk.messages);
        assert_eq!(count("note:"), walk.notes);
        assert_eq!(count("block:"), walk.blocks);
        assert_eq!(count("activation:"), walk.activations);
        assert_eq!(count("participant:"), d.participants.len());
        assert_eq!(count("participant-end:"), d.participants.len());
        assert_eq!(count("lifeline:"), d.participants.len());
        assert_eq!(count("box:"), d.boxes.len());
        for i in 0..walk.activations {
            let bar = bounds(get(format!("activation:{i}")));
            assert!(bar[3] > bar[1]);
            let near = lifeline
                .values()
                .any(|x| bar[0] <= *x + 12.0 && bar[2] >= *x - 12.0);
            assert!(near, "an activation bar is on a lifeline");
        }
    }
}

struct Walk<'a> {
    by: &'a HashMap<&'a str, &'a Element>,
    lifeline: &'a HashMap<&'a str, f64>,
    /// The bottom of the last message or note.
    below: f64,
    last_message: f64,
    messages: usize,
    notes: usize,
    blocks: usize,
    activations: usize,
    numbered: bool,
    page: &'a Page,
}

impl Walk<'_> {
    fn get(&self, r: String) -> &Element {
        self.by
            .get(r.as_str())
            .unwrap_or_else(|| panic!("no element {r}"))
    }

    /// Checks the items and adds the boxes of what they drew to `inside`.
    fn items(&mut self, items: &[Item], inside: &mut Vec<Rect>) {
        for item in items {
            match item {
                Item::Message(m) => {
                    let index = self.messages;
                    self.messages += 1;
                    let e = self.get(format!("message:{index}"));
                    assert_eq!(e.kind, ElementKind::Edge);
                    assert_eq!(e.label, m.text);
                    assert!(e.source.is_none() && e.target.is_none());
                    let dashed = e.style.get("dashed") == Some("1");
                    assert_eq!(dashed, m.line == MessageLine::Dotted);
                    let end = e.style.get("endArrow").unwrap_or("classic");
                    let start = e.style.get("startArrow").unwrap_or("none");
                    let heads = match m.head {
                        MessageHead::None => ("none", "none"),
                        MessageHead::Arrow => ("none", "block"),
                        MessageHead::Cross => ("none", "cross"),
                        MessageHead::Open => ("none", "open"),
                        MessageHead::Both => ("block", "block"),
                    };
                    assert_eq!((start, end), heads);
                    let g = e.geometry.as_ref().unwrap();
                    let (s, t) = (g.source_point.unwrap(), g.target_point.unwrap());
                    let (from, to) = (self.lifeline[m.from.as_str()], self.lifeline[m.to.as_str()]);
                    assert!(
                        (s.x - from).abs() <= 12.0,
                        "starts at the sender's lifeline"
                    );
                    assert!((t.x - to).abs() <= 12.0, "ends at the receiver's lifeline");
                    let b = bounds(e);
                    if m.from == m.to {
                        assert!(b[0] >= from, "a self message stays on the right");
                        assert!(b[2] > from + 12.0, "and is a loop");
                        assert!(t.y > s.y);
                    } else {
                        assert_eq!(b[1], b[3], "a message is horizontal");
                        assert!(g.points.is_empty());
                        assert_eq!(s.x < t.x, from < to, "it points at the receiver");
                    }
                    assert!(b[1] > self.last_message, "strictly below the one before");
                    assert!(b[1] > self.below, "below the note or message before");
                    self.last_message = b[3];
                    self.below = b[3];
                    inside.push(b);
                    if m.activate {
                        self.activations += 1;
                    }
                    let numbers = self
                        .page
                        .elements()
                        .iter()
                        .filter(|n| role(n) == Some(&format!("part:message:{index}")))
                        .count();
                    assert_eq!(numbers, usize::from(self.numbered), "autonumber is shown");
                }
                Item::Note(n) => {
                    let index = self.notes;
                    self.notes += 1;
                    let e = self.get(format!("note:{index}"));
                    assert_eq!(e.kind, ElementKind::Shape);
                    assert_eq!(e.label, n.text);
                    let b = bounds(e);
                    let xs: Vec<f64> = n
                        .participants
                        .iter()
                        .map(|p| self.lifeline[p.as_str()])
                        .collect();
                    match n.placement {
                        NotePlacement::Left => assert!(b[2] < xs[0], "wholly left"),
                        NotePlacement::Right => assert!(b[0] > xs[0], "wholly right"),
                        NotePlacement::Over => {
                            for x in xs {
                                assert!(b[0] < x && x < b[2], "spans its lifelines");
                            }
                        }
                    }
                    assert!(b[1] > self.below, "in the vertical order");
                    self.below = b[3];
                    inside.push(b);
                }
                Item::Activate(_) => self.activations += 1,
                Item::Deactivate(_) => {}
                Item::Block(block) => {
                    let index = self.blocks;
                    self.blocks += 1;
                    let frame = bounds(self.get(format!("block:{index}")));
                    let mut within = Vec::new();
                    for s in &block.sections {
                        self.items(&s.items, &mut within);
                    }
                    for b in within {
                        assert!(contains(frame, b), "block {index} {frame:?} holds {b:?}");
                    }
                    let parts = self
                        .page
                        .elements()
                        .iter()
                        .filter(|p| role(p) == Some(&format!("part:block:{index}")));
                    let dividers = parts
                        .clone()
                        .filter(|p| p.kind == ElementKind::Edge)
                        .inspect(|p| assert!(contains(frame, bounds(p))))
                        .count();
                    assert_eq!(dividers, block.sections.len() - 1, "a divider per section");
                    let rect = block.kind == BlockKind::Rect;
                    let labels = parts.filter(|p| p.kind == ElementKind::Shape).count();
                    let named = block
                        .sections
                        .iter()
                        .filter(|s| !s.label.is_empty())
                        .count();
                    assert_eq!(
                        labels,
                        if rect { 0 } else { named },
                        "a label per named section"
                    );
                    assert!(frame[1] < frame[3]);
                    self.below = self.below.max(frame[1]);
                    inside.push(frame);
                }
            }
        }
    }
}

fn drawio(page: &Page) -> String {
    diagrove_compat_drawio::export(&Document {
        pages: vec![page.clone()],
        ..Document::default()
    })
}

const EVERYTHING: &str = "sequenceDiagram
    autonumber
    actor U as End user
    participant W as Web app
    box LightYellow Back office
        participant O as Orders
        participant L as Ledger<br/>service
    end
    U->>+W: open cart
    rect rgb(230, 245, 255)
        W->>+O: list items
        O->>O: price each item
        O-->>-W: 3 items
    end
    Note left of U: Signed in<br>since 09:00
    loop until the stock is confirmed
        W-)O: reserve
        break out of stock
            O--xW: none left
        end
        O<<->>L: reconcile
    end
    par
        W->>O: one
    and second
        W->>L: two
    and
    end
    Note over O,L: Posted at night
    Note right of L: Late
    Note over W: Idle
    W-->>-U: cart page
    activate U
    U->W: idle
    U->>+U: think
    U->>+U: think again
    U->>+U: and again
";

#[test]
fn a_diagram_with_everything_meets_the_rules() {
    let fonts = Fonts::bundled();
    let drawn = Drawn::of(EVERYTHING, &fonts);
    drawn.check();
    let by = drawn.by_role();
    // The fill of a rect and of a box come from their colours.
    assert_eq!(by["block:0"].style.get("fillColor"), Some("#E6F5FF"));
    assert_eq!(by["box:0"].style.get("fillColor"), Some("#FFFFE0"));
    // A frame names its kind.
    assert_eq!(by["block:1"].label, "loop");
    assert_eq!(by["block:1"].style.get("shape"), Some("umlFrame"));
    assert_eq!(by["block:2"].label, "break");
    // An actor is a figure.
    let figure = drawn
        .page
        .elements()
        .iter()
        .find(|e| role(e) == Some("part:participant:U"))
        .expect("the actor's figure");
    assert_eq!(figure.style.get("shape"), Some("umlActor"));
    assert!(contains(bounds(by["participant:U"]), bounds(figure)));
    // Numbers count from one in document order.
    let numbers: Vec<&str> = (0..12)
        .map(|i| {
            drawn
                .page
                .elements()
                .iter()
                .find(|e| role(e) == Some(&format!("part:message:{i}")))
                .map(|e| e.label.as_str())
                .unwrap()
        })
        .collect();
    assert_eq!(
        numbers,
        ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"]
    );
}

#[test]
fn the_fixtures_have_their_counts() {
    let fonts = Fonts::bundled();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/fixtures/mermaid");
    let expected = std::fs::read_to_string(format!("{dir}/expected.tsv")).unwrap();
    let mut seen = 0;
    for row in expected.lines().skip(1) {
        let cells: Vec<&str> = row.split('\t').collect();
        if cells[1] != "sequence" {
            continue;
        }
        seen += 1;
        let source = std::fs::read_to_string(format!("{dir}/{}", cells[0])).unwrap();
        let drawn = Drawn::of(&source, &fonts);
        drawn.check();
        let by = drawn.by_role();
        let count = |prefix: &str| by.keys().filter(|r| r.starts_with(prefix)).count();
        let counts = [
            count("participant:"),
            count("message:"),
            count("block:") + count("box:"),
        ];
        let wanted: Vec<usize> = cells[2..5].iter().map(|c| c.parse().unwrap()).collect();
        assert_eq!(counts.as_slice(), wanted.as_slice(), "{}", cells[0]);
    }
    assert_eq!(seen, 3);
}

#[test]
fn the_same_source_gives_the_same_bytes() {
    let fonts = Fonts::bundled();
    let first = drawio(&render(EVERYTHING, &fonts).unwrap().page);
    for _ in 0..3 {
        let again = drawio(&render(EVERYTHING, &Fonts::bundled()).unwrap().page);
        assert_eq!(first, again);
    }
    // The file reads back with every role.
    let read = diagrove_compat_drawio::import_str(&first).unwrap();
    let page = &read.document.pages[0];
    let roles = |p: &Page| -> Vec<String> {
        p.elements()
            .iter()
            .filter_map(|e| role(e).map(str::to_owned))
            .collect()
    };
    assert_eq!(
        roles(page),
        roles(&render(EVERYTHING, &fonts).unwrap().page)
    );
}

#[test]
fn small_and_odd_diagrams_are_drawn() {
    let fonts = Fonts::bundled();
    for source in [
        "sequenceDiagram\n",
        "sequenceDiagram\nparticipant A\n",
        "sequenceDiagram\nactor A\n",
        "sequenceDiagram\nloop nobody\nend\n",
        "sequenceDiagram\nA->>A: alone\n",
        "sequenceDiagram\nA->>B:\n",
        "sequenceDiagram\nNote left of A: far left\nNote right of A: far right\n",
        "sequenceDiagram\nbox Empty\nend\nA->>B: x\n",
        "sequenceDiagram\nA->>C: x\nbox Late\nparticipant A\nparticipant C\nend\nA->>B: y\n",
        "sequenceDiagram\nrect not a colour\nA->>B: x\nend\nrect\nend\n",
        "sequenceDiagram\nactivate A\nactivate A\nactivate A\nactivate A\nA->>B: x\n",
        "sequenceDiagram\nA->>+B: x\ndeactivate B\nA->>+B: y\n",
        "sequenceDiagram\nNote over A,A: twice\n",
        "sequenceDiagram\nA->>B: a very long message that needs the lifelines far apart from each other\n",
        "sequenceDiagram\nparticipant A as A very long name for a participant box\nA->>B: x\n",
        "sequenceDiagram\nalt\nelse\nelse\nend\n",
    ] {
        Drawn::of(source, &fonts).check();
    }
}

#[test]
fn a_structure_that_names_an_unknown_participant_is_refused() {
    let fonts = Fonts::bundled();
    let Diagram::Sequence(mut d) =
        diagrove_mermaid::structure("sequenceDiagram\nA->>B: x\n").unwrap()
    else {
        panic!()
    };
    d.participants.pop();
    assert!(diagrove_mermaid::sequence::layout(&d, &fonts).is_err());
}

#[test]
fn a_large_diagram_is_drawn_in_time() {
    let fonts = Fonts::bundled();
    let mut source = String::from("sequenceDiagram\n");
    let mut i = 0;
    while source.len() < 1 << 20 {
        source.push_str(match i % 4 {
            0 => "A->>+B: request\n",
            1 => "loop retry\nB->>C: forward\nend\n",
            2 => "Note over B,C: noted\n",
            _ => "B-->>-A: reply\n",
        });
        i += 1;
    }
    let started = Instant::now();
    let rendered = render(&source, &fonts).unwrap();
    let took = started.elapsed();
    assert!(rendered.page.elements().len() > 50_000);
    assert!(took < Duration::from_secs(20), "{took:?}");
}

// Generated diagrams.

#[derive(Clone, Debug)]
enum Op {
    Message {
        from: usize,
        to: usize,
        arrow: usize,
        text: usize,
        flag: usize,
    },
    Note {
        placement: usize,
        a: usize,
        b: usize,
        text: usize,
    },
    Activate(usize),
    Deactivate(usize),
    Block {
        kind: usize,
        labels: Vec<usize>,
        sections: Vec<Vec<Op>>,
    },
}

const ARROWS: [&str; 10] = [
    "->", "-->", "->>", "-->>", "-x", "--x", "-)", "--)", "<<->>", "<<-->>",
];
const TEXTS: [&str; 8] = [
    "ok",
    "",
    "a longer piece of text that takes room",
    "two<br>lines",
    "three<br/>short<br />lines",
    "x",
    "POST /orders/42",
    "caf\u{e9} #35;1",
];
const BLOCKS: [(&str, &str); 7] = [
    ("loop", ""),
    ("alt", "else"),
    ("opt", ""),
    ("par", "and"),
    ("critical", "option"),
    ("break", ""),
    ("rect", ""),
];

fn ops() -> impl Strategy<Value = Vec<Op>> {
    let leaf = prop_oneof![
        6 => (0..6usize, 0..6usize, 0..10usize, 0..8usize, 0..4usize)
            .prop_map(|(from, to, arrow, text, flag)| Op::Message { from, to, arrow, text, flag }),
        2 => (0..3usize, 0..6usize, 0..6usize, 0..8usize)
            .prop_map(|(placement, a, b, text)| Op::Note { placement, a, b, text }),
        1 => (0..6usize).prop_map(Op::Activate),
        1 => (0..6usize).prop_map(Op::Deactivate),
    ];
    let op = leaf.prop_recursive(4, 40, 4, |inner| {
        (
            0..7usize,
            prop::collection::vec(0..8usize, 3),
            prop::collection::vec(prop::collection::vec(inner, 0..4), 1..4),
        )
            .prop_map(|(kind, labels, sections)| Op::Block {
                kind,
                labels,
                sections,
            })
    });
    prop::collection::vec(op, 0..12)
}

struct Writer {
    names: Vec<String>,
    active: Vec<usize>,
    out: String,
}

impl Writer {
    fn write(&mut self, ops: &[Op]) {
        for op in ops {
            match op {
                Op::Message {
                    from,
                    to,
                    arrow,
                    text,
                    flag,
                } => {
                    let (from, to) = (from % self.names.len(), to % self.names.len());
                    let flag = match flag {
                        1 => {
                            self.active[to] += 1;
                            "+"
                        }
                        2 if self.active[from] > 0 => {
                            self.active[from] -= 1;
                            "-"
                        }
                        _ => "",
                    };
                    self.out.push_str(&format!(
                        "{}{}{flag}{}: {}\n",
                        self.names[from], ARROWS[*arrow], self.names[to], TEXTS[*text]
                    ));
                }
                Op::Note {
                    placement,
                    a,
                    b,
                    text,
                } => {
                    let (a, b) = (a % self.names.len(), b % self.names.len());
                    let who = match placement {
                        0 => format!("left of {}", self.names[a]),
                        1 => format!("right of {}", self.names[a]),
                        _ if a == b => format!("over {}", self.names[a]),
                        _ => format!("over {},{}", self.names[a], self.names[b]),
                    };
                    self.out
                        .push_str(&format!("Note {who}: {}\n", TEXTS[*text]));
                }
                Op::Activate(a) => {
                    let a = a % self.names.len();
                    self.active[a] += 1;
                    self.out.push_str(&format!("activate {}\n", self.names[a]));
                }
                Op::Deactivate(a) => {
                    let a = a % self.names.len();
                    if self.active[a] > 0 {
                        self.active[a] -= 1;
                        self.out
                            .push_str(&format!("deactivate {}\n", self.names[a]));
                    }
                }
                Op::Block {
                    kind,
                    labels,
                    sections,
                } => {
                    let (open, next) = BLOCKS[*kind];
                    let sections = if next.is_empty() {
                        &sections[..1]
                    } else {
                        &sections[..]
                    };
                    for (i, section) in sections.iter().enumerate() {
                        let word = if i == 0 { open } else { next };
                        let label = if open == "rect" {
                            "rgba(0, 120, 255, 0.1)"
                        } else {
                            TEXTS[labels[i]]
                        };
                        self.out.push_str(&format!("{word} {label}\n"));
                        self.write(section);
                    }
                    self.out.push_str("end\n");
                }
            }
        }
    }
}

/// A source: `count` participants, the first `declared` of them declared (some as
/// actors, the first `boxed` in a box), the rest named by their first mention.
fn source(
    count: usize,
    declared: usize,
    boxed: usize,
    actors: usize,
    numbered: bool,
    ops: &[Op],
) -> String {
    let names: Vec<String> = (0..count)
        .map(|i| match i % 3 {
            0 => format!("P{i}"),
            1 => format!("svc-{i}"),
            _ => format!("Long name {i}"),
        })
        .collect();
    let mut out = String::from("sequenceDiagram\n");
    if numbered {
        out.push_str("autonumber\n");
    }
    let declared = declared.min(count);
    let boxed = boxed.min(declared);
    if boxed > 0 {
        out.push_str("box Aqua Group of some\n");
    }
    for (i, name) in names.iter().enumerate().take(declared) {
        let word = if actors >> i & 1 == 1 {
            "actor"
        } else {
            "participant"
        };
        let alias = if i % 2 == 0 {
            format!(" as Alias {i}<br>line")
        } else {
            String::new()
        };
        out.push_str(&format!("{word} {name}{alias}\n"));
        if i + 1 == boxed {
            out.push_str("end\n");
        }
    }
    let mut writer = Writer {
        active: vec![0; names.len()],
        names,
        out,
    };
    writer.write(ops);
    writer.out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    #[test]
    fn generated_diagrams_meet_the_rules(
        count in 1..7usize,
        declared in 0..7usize,
        boxed in 0..4usize,
        actors in 0..64usize,
        numbered in any::<bool>(),
        ops in ops(),
    ) {
        let fonts = Fonts::bundled();
        let source = source(count, declared, boxed, actors, numbered, &ops);
        let drawn = Drawn::of(&source, &fonts);
        drawn.check();
        // The same source, the same bytes.
        let again = Drawn::of(&source, &fonts);
        prop_assert_eq!(drawio(&drawn.page), drawio(&again.page));
    }

    /// No text makes the parser panic; a refusal names a line of the source.
    #[test]
    fn any_text_is_answered(lines in prop::collection::vec("[ -~\u{e9}\n]{0,40}", 0..30), cut in 0..400usize) {
        let mut text = String::from("sequenceDiagram\n");
        text.push_str(&source(4, 3, 2, 5, true, &[]));
        text.push_str(&lines.join("\n"));
        let at = (0..=cut.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap();
        for candidate in [text.as_str(), &text[at..], &text[..at]] {
            let candidate = format!("sequenceDiagram\n{candidate}");
            match diagrove_mermaid::structure(&candidate) {
                Ok(_) => {}
                Err(e) => prop_assert!(e.line >= 1 && e.line <= candidate.lines().count().max(1)),
            }
        }
    }

    /// Statements of the grammar in any order: accepted ones are drawn within the
    /// rules, the others are refused with a line.
    #[test]
    fn shuffled_statements_are_drawn_or_refused(picks in prop::collection::vec(0..24usize, 0..40)) {
        const STATEMENTS: [&str; 24] = [
            "A->>B: go", "B-->>-A: back", "A->>+B: in", "loop l", "alt a", "else e", "end",
            "opt o", "par p", "and q", "critical c", "option o", "break b", "rect red",
            "Note over A,B: n", "Note left of B: n", "activate A", "deactivate A",
            "participant C as Third", "actor D", "box Blue Team", "autonumber", "C-)C: self",
            "A--xD: lost",
        ];
        let mut text = String::from("sequenceDiagram\n");
        for p in picks {
            text.push_str(STATEMENTS[p]);
            text.push('\n');
        }
        let fonts = Fonts::bundled();
        match render(&text, &fonts) {
            Ok(_) => Drawn::of(&text, &fonts).check(),
            Err(e) => prop_assert!(e.line >= 2 && e.line <= text.lines().count()),
        }
    }
}

#[test]
fn roles_are_written_as_object_attributes() {
    let fonts = Fonts::bundled();
    let file = drawio(&render("sequenceDiagram\nA->>B: hi\n", &fonts).unwrap().page);
    for r in [
        "participant:A",
        "participant-end:B",
        "lifeline:A",
        "message:0",
    ] {
        assert!(file.contains(&format!("mermaid=\"{r}\"")), "{r} in {file}");
    }
}
