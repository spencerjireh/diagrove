//! The bad sources of M3: mutated copies of the judge's sources, hand-written
//! fragments, generated lines and sources of 1 MB. All are made here from a fixed
//! seed, so every run judges the same sources.

use crate::corpus::Corpus;

pub struct Robust {
    pub area: &'static str,
    pub name: String,
    /// Whether `-o` is given too. The 1 MB sources ask for the structure only: the
    /// contract's bound is on the parser.
    pub write: bool,
    pub make: Box<dyn Fn() -> Vec<(String, String)> + Send + Sync>,
}

struct Rng(u64);

impl Rng {
    fn new(seed: &str) -> Rng {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in seed.bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Rng(h | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

const FRAGMENTS: &[&str] = &[
    "-->",
    "---",
    "-.->",
    "==>",
    "~~~",
    "<-->",
    "--o",
    "--x",
    "[",
    "]",
    "(",
    ")",
    "{",
    "}",
    "((",
    "))",
    "[[",
    "]]",
    "[/",
    "\\]",
    ">",
    "|",
    "\"",
    "&",
    ";",
    "subgraph ",
    "end",
    "direction LR",
    ":::",
    "%%",
    "%%{",
    "}%%",
    "---\n",
    "<br>",
    "#35;",
    "#quot;",
    "->>",
    "-->>",
    "-x",
    "-)",
    "<<->>",
    "+",
    "-",
    ":",
    "Note over ",
    "Note left of ",
    "loop ",
    "alt ",
    "else",
    "and",
    "par ",
    "option",
    "critical ",
    "rect ",
    "break ",
    "\n",
    "\t",
    " ",
    "@{",
    "`",
    "\u{0}",
    "é",
    "\u{202e}",
    "\r\n",
    "style ",
    "classDef ",
    "class ",
    "linkStyle 9 ",
    "click ",
    "participant ",
    "actor ",
    " as ",
    "box ",
    "activate ",
    "deactivate ",
    "autonumber",
    "flowchart TB",
    "sequenceDiagram",
    "graph",
    "a",
    "B",
    "0",
];

fn mutate(text: &str, rng: &mut Rng) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(chars.len() + 1);
        match rng.below(8) {
            0 => {
                let n = 1 + rng.below(8);
                let end = (at + n).min(chars.len());
                chars.drain(at.min(end)..end);
            }
            1 => {
                let f: Vec<char> = rng.pick(FRAGMENTS).chars().collect();
                chars.splice(at..at, f);
            }
            2..=4 | 7 => {
                let joined: String = chars.iter().collect();
                let mut lines: Vec<String> = joined.split('\n').map(str::to_owned).collect();
                let i = rng.below(lines.len());
                let j = rng.below(lines.len());
                match rng.below(4) {
                    0 => lines.insert(i, lines[j].clone()),
                    1 if lines.len() > 1 => {
                        lines.remove(i);
                    }
                    2 => lines.swap(i, j),
                    _ => lines[i].push_str(rng.pick(FRAGMENTS)),
                }
                chars = lines.join("\n").chars().collect();
            }
            5 => chars.truncate(at),
            _ => {
                if at < chars.len() {
                    let f: Vec<char> = rng.pick(FRAGMENTS).chars().collect();
                    chars.splice(at..at + 1, f);
                }
            }
        }
    }
    chars.into_iter().collect()
}

/// Fragments that are wrong in a way of their own, written for this judge.
const NASTY: &[(&str, &str)] = &[
    ("trailing-amp", "flowchart TB\n  a --> b &\n"),
    ("only-amp", "flowchart TB\n  &\n"),
    ("nul", "flowchart TB\n  a --> b\0\n  b --> c\n"),
    ("nul-first", "\0flowchart TB\n  a --> b\n"),
    (
        "open-directive",
        "%%{init: {\"theme\":\nflowchart TB\n  a --> b\n",
    ),
    ("directive-never-closed", "%%{\nflowchart TB\n  a --> b\n"),
    (
        "front-matter-twice",
        "---\n---\n---\n---\nflowchart TB\n  a --> b\n",
    ),
    ("front-matter-only", "---\ntitle: x\n---\n"),
    ("header-only-flowchart", "flowchart TB\n"),
    ("header-only-sequence", "sequenceDiagram\n"),
    ("header-no-newline", "flowchart"),
    (
        "carriage-returns",
        "flowchart TB\r\n  a --> b\r\n  b --> c\r\n",
    ),
    ("old-mac-line-ends", "flowchart TB\r  a --> b\r  b --> c\r"),
    ("byte-order-mark", "\u{feff}flowchart TB\n  a --> b\n"),
    ("tabs-everywhere", "flowchart\tTB\n\ta\t-->\tb\n"),
    ("lone-quote", "flowchart TB\n  a[\"]\n"),
    ("lone-backtick", "flowchart TB\n  a[\"`\"]\n"),
    ("empty-quotes", "flowchart TB\n  a[\"\"] --> b\n"),
    ("empty-pipe-label", "flowchart TB\n  a -->|| b\n"),
    ("only-links", "flowchart TB\n  --> --> -->\n"),
    ("only-brackets", "flowchart TB\n  [[[[((((\n"),
    ("only-closers", "flowchart TB\n  ]]]]))))\n"),
    ("subgraph-no-name", "flowchart TB\n  subgraph\n  a\n  end\n"),
    ("ends-only", "flowchart TB\n  end\n  end\n  end\n"),
    (
        "subgraph-in-itself",
        "flowchart TB\n  subgraph s\n    s --> s\n  end\n",
    ),
    (
        "edge-into-own-subgraph",
        "flowchart TB\n  subgraph s\n    a --> s\n  end\n  s --> a\n",
    ),
    (
        "subgraph-named-twice",
        "flowchart TB\n  subgraph s\n    a\n  end\n  subgraph s\n    b\n  end\n",
    ),
    (
        "node-named-like-subgraph",
        "flowchart TB\n  s[Node]\n  subgraph s\n    a\n  end\n  a --> s\n",
    ),
    (
        "direction-nowhere",
        "flowchart TB\n  direction LR\n  a --> b\n",
    ),
    ("triple-colon-only", "flowchart TB\n  :::\n"),
    (
        "class-of-nothing",
        "flowchart TB\n  class nobody ghost\n  classDef ghost fill:#000\n",
    ),
    (
        "linkstyle-huge",
        "flowchart TB\n  a --> b\n  linkStyle 99999999999999999999 stroke:#000\n",
    ),
    (
        "style-colons",
        "flowchart TB\n  a --> b\n  style a :::::,,,,\n",
    ),
    (
        "entity-huge",
        "flowchart TB\n  a[\"#99999999999;\"] --> b[\"#;\"]\n",
    ),
    (
        "entity-surrogate",
        "flowchart TB\n  a[\"#55296;\"] --> b[\"#0;\"]\n",
    ),
    ("break-unclosed", "flowchart TB\n  a[one<br] --> b[<br\n"),
    (
        "long-link",
        "flowchart TB\n  a ------------------------------------------------------------> b\n",
    ),
    (
        "self-loops",
        "flowchart TB\n  a --> a --> a --> a\n  a & a --> a & a\n",
    ),
    ("unicode-ids", "flowchart TB\n  é --> 東京 --> 🙂\n"),
    (
        "right-to-left-mark",
        "flowchart TB\n  a[\u{202e}txet] --> b\n",
    ),
    ("message-no-sender", "sequenceDiagram\n  ->>B: hi\n"),
    ("message-only-arrow", "sequenceDiagram\n  ->>\n"),
    ("message-many-colons", "sequenceDiagram\n  A->>B::::::\n"),
    ("message-plus-minus", "sequenceDiagram\n  A->>+-+-B: hi\n"),
    ("note-over-nobody", "sequenceDiagram\n  Note over : hi\n"),
    (
        "note-over-many",
        "sequenceDiagram\n  Note over A,B,C,D: hi\n",
    ),
    ("ends-only-sequence", "sequenceDiagram\n  end\n  end\n"),
    ("else-first", "sequenceDiagram\n  else\n  and\n  option\n"),
    (
        "box-in-box",
        "sequenceDiagram\n  box A\n  box B\n  participant C\n  end\n  end\n",
    ),
    (
        "box-in-loop",
        "sequenceDiagram\n  loop x\n  box B\n  participant C\n  end\n  end\n",
    ),
    (
        "participant-twice",
        "sequenceDiagram\n  participant A\n  participant A as Again\n  actor A\n  A->>A: hi\n",
    ),
    (
        "deactivate-many",
        "sequenceDiagram\n  A->>+B: hi\n  deactivate B\n  deactivate B\n  deactivate B\n",
    ),
    (
        "activate-never-ended",
        "sequenceDiagram\n  A->>+B: a\n  A->>+B: b\n  A->>+B: c\n",
    ),
    (
        "rect-no-colour",
        "sequenceDiagram\n  rect\n  A->>B: hi\n  end\n",
    ),
    (
        "autonumber-arguments",
        "sequenceDiagram\n  autonumber 10 5\n  A->>B: hi\n",
    ),
    (
        "empty-sections",
        "sequenceDiagram\n  alt\n  else\n  else\n  end\n  par\n  and\n  end\n",
    ),
    (
        "two-headers",
        "flowchart TB\nsequenceDiagram\n  A->>B: hi\n",
    ),
    ("header-case", "FLOWCHART TB\n  a --> b\n"),
    ("only-semicolons", "flowchart TB\n  ;;;;;;\n"),
    (
        "comment-after-statement",
        "flowchart TB\n  a --> b %% trailing\n",
    ),
];

const FLOW_WORDS: &[&str] = &[
    "a",
    "b",
    "c",
    "node_1",
    "-->",
    "---",
    "-.->",
    "==>",
    "~~~",
    "<-->",
    "o--o",
    "x--x",
    "--o",
    "--x",
    "--->",
    "-- text -->",
    "-->|t|",
    "&",
    ";",
    "[text]",
    "(text)",
    "{text}",
    "((text))",
    "[[text]]",
    "[(text)]",
    "([text])",
    "{{text}}",
    ">text]",
    "[/text/]",
    "[\\text\\]",
    "[\"quoted\"]",
    ":::k",
    "subgraph",
    "subgraph s [T]",
    "end",
    "direction LR",
    "style a fill:#f00",
    "classDef k fill:#0f0",
    "class a,b k",
    "linkStyle 0 stroke:#00f",
    "linkStyle default stroke:#000",
    "click a \"u\"",
    "%% c",
    "[",
    "]",
    "(",
    "|",
    "\"",
];

const SEQUENCE_WORDS: &[&str] = &[
    "A",
    "B",
    "C",
    "->>",
    "-->>",
    "->",
    "-->",
    "-x",
    "--x",
    "-)",
    "--)",
    "<<->>",
    "+",
    "-",
    ":",
    ": text",
    "participant A",
    "actor B",
    "participant C as Third",
    "Note over A,B: n",
    "Note left of A: n",
    "Note right of B: n",
    "loop l",
    "alt a",
    "else e",
    "opt o",
    "par p",
    "and q",
    "critical c",
    "option o",
    "break b",
    "rect rgb(1,2,3)",
    "end",
    "activate A",
    "deactivate A",
    "autonumber",
    "box Aqua T",
    "create participant D",
    "destroy A",
    "%% c",
    "A->>B: m",
    "B-->>A: r",
    "A->>+B: on",
    "B-->>-A: off",
];

fn generated(header: &str, words: &'static [&'static str], seed: &str) -> Vec<(String, String)> {
    let mut rng = Rng::new(seed);
    (0..6)
        .map(|k| {
            let mut text = format!("{header}\n");
            for _ in 0..4 + rng.below(12) {
                text.push_str("  ");
                // A line is one statement, or several words side by side.
                let n = if rng.below(3) == 0 {
                    1
                } else {
                    2 + rng.below(5)
                };
                let line: Vec<&str> = (0..n).map(|_| rng.pick(words)).collect();
                text.push_str(&line.join(if rng.below(4) == 0 { "" } else { " " }));
                text.push('\n');
            }
            (format!("source {k}"), text)
        })
        .collect()
}

/// Repeats `piece` up to `size` bytes, between `head` and `tail`.
fn repeat(head: &str, piece: &str, tail: &str, size: usize) -> String {
    let n = size.saturating_sub(head.len() + tail.len()) / piece.len().max(1);
    let mut out = String::with_capacity(size + piece.len());
    out.push_str(head);
    for _ in 0..n {
        out.push_str(piece);
    }
    out.push_str(tail);
    out
}

fn numbered(
    head: &str,
    each: impl Fn(usize) -> String,
    tail: impl Fn(usize) -> String,
    size: usize,
) -> String {
    let mut out = String::with_capacity(size + 64);
    out.push_str(head);
    let mut n = 0;
    while out.len() + tail(n).len() < size {
        out.push_str(&each(n));
        n += 1;
    }
    out.push_str(&tail(n));
    out
}

const MB: usize = 1_000_000;

type Large = (&'static str, fn() -> String);

const LARGE: &[Large] = &[
    ("flowchart-same-edge", || {
        repeat("flowchart TB\n", "  a --> b\n", "", MB)
    }),
    ("flowchart-many-nodes", || {
        numbered(
            "flowchart TB\n",
            |i| format!("  n{i} --> n{}\n", i + 1),
            |_| String::new(),
            MB,
        )
    }),
    ("flowchart-one-chain-line", || {
        repeat("flowchart LR\n  a", " --> a", "\n", MB)
    }),
    ("flowchart-one-amp-line", || {
        repeat("flowchart LR\n  a", " & a", " --> b\n", MB)
    }),
    ("flowchart-long-text", || {
        repeat("flowchart TB\n  a[\"", "text ", "\"] --> b\n", MB)
    }),
    ("flowchart-long-id", || {
        repeat("flowchart TB\n  ", "a", " --> b\n", MB)
    }),
    ("flowchart-nested-subgraphs", || {
        let half = numbered(
            "flowchart TB\n",
            |i| format!("subgraph s{i}\n"),
            |_| String::new(),
            MB * 4 / 5,
        );
        let depth = half.lines().count() - 1;
        format!("{half}  a --> b\n{}", "end\n".repeat(depth))
    }),
    ("flowchart-subgraphs-never-closed", || {
        numbered(
            "flowchart TB\n",
            |i| format!("subgraph s{i}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("flowchart-open-brackets", || {
        repeat("flowchart TB\n  a", "[", "\n", MB)
    }),
    ("flowchart-open-rounds", || {
        repeat("flowchart TB\n  a", "((", "\n", MB)
    }),
    ("flowchart-comments", || {
        repeat("flowchart TB\n", "%% a comment line\n", "  a --> b\n", MB)
    }),
    ("flowchart-blank-lines", || {
        repeat("flowchart TB\n", "\n", "  a --> b\n", MB)
    }),
    ("flowchart-styles", || {
        repeat(
            "flowchart TB\n  a --> b\n",
            "  style a fill:#123456\n",
            "",
            MB,
        )
    }),
    ("flowchart-classes", || {
        numbered(
            "flowchart TB\n  a --> b\n",
            |i| format!("  classDef c{i} fill:#123456\n  class a c{i}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("flowchart-semicolons", || {
        repeat("flowchart TB\n  a --> b", ";a --> b", "\n", MB)
    }),
    ("flowchart-quotes-never-closed", || {
        repeat("flowchart TB\n", "  a[\"open\n", "", MB)
    }),
    ("front-matter-never-closed", || {
        repeat("---\n", "key: value\n", "", MB)
    }),
    ("directive-never-closed", || {
        repeat("%%{init: {\n", "\"k\": 1,\n", "", MB)
    }),
    ("no-line-ends", || repeat("", "x", "", MB)),
    ("only-line-ends", || repeat("", "\n", "", MB)),
    ("sequence-same-message", || {
        repeat("sequenceDiagram\n", "  A->>B: m\n", "", MB)
    }),
    ("sequence-many-participants", || {
        numbered(
            "sequenceDiagram\n",
            |i| format!("  participant p{i}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("sequence-many-notes", || {
        repeat("sequenceDiagram\n", "  Note over A,B: n\n", "", MB)
    }),
    ("sequence-long-text", || {
        repeat("sequenceDiagram\n  A->>B: ", "text ", "\n", MB)
    }),
    ("sequence-nested-loops", || {
        let n = MB / 9;
        format!(
            "sequenceDiagram\n{}  A->>B: m\n{}",
            "loop\n".repeat(n),
            "end\n".repeat(n)
        )
    }),
    ("sequence-blocks-never-closed", || {
        repeat("sequenceDiagram\n", "alt x\n", "", MB)
    }),
    ("sequence-many-sections", || {
        repeat(
            "sequenceDiagram\nalt a\n",
            "else b\nA->>B: m\n",
            "end\n",
            MB,
        )
    }),
    ("sequence-activations", || {
        repeat("sequenceDiagram\n", "  A->>+B: m\n", "", MB)
    }),
    ("sequence-ends-only", || {
        repeat("sequenceDiagram\n", "end\n", "", MB)
    }),
];

pub fn cases(corpus: &Corpus) -> Vec<Robust> {
    let mut out = Vec::new();
    for &(name, make) in LARGE {
        out.push(Robust {
            area: "m3-large",
            name: name.to_owned(),
            write: false,
            make: Box::new(move || vec![("1 MB".to_owned(), make())]),
        });
    }
    for &(name, text) in NASTY {
        out.push(Robust {
            area: "m3-fragments",
            name: name.to_owned(),
            write: true,
            make: Box::new(move || vec![("the source".to_owned(), text.to_owned())]),
        });
    }
    for k in 0..12 {
        let (header, words, kind) = if k % 2 == 0 {
            (
                ["flowchart TB", "graph LR", "flowchart"][k / 2 % 3],
                FLOW_WORDS,
                "flowchart",
            )
        } else {
            ("sequenceDiagram", SEQUENCE_WORDS, "sequence")
        };
        let name = format!("{kind}-{}", k / 2);
        let seed = name.clone();
        out.push(Robust {
            area: "m3-generated",
            name,
            write: true,
            make: Box::new(move || generated(header, words, &seed)),
        });
    }
    let texts = corpus
        .accepted
        .iter()
        .map(|a| (&a.name, &a.text))
        .step_by(4)
        .chain(corpus.refused.iter().map(|r| (&r.name, &r.text)).step_by(3));
    for (name, text) in texts {
        let (name, text) = (name.clone(), text.clone());
        let seed = name.clone();
        out.push(Robust {
            area: "m3-mutated",
            name,
            write: true,
            make: Box::new(move || {
                let mut rng = Rng::new(&seed);
                (0..6)
                    .map(|k| (format!("mutation {k}"), mutate(&text, &mut rng)))
                    .collect()
            }),
        });
    }
    out
}
