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
    /// About class, state or ER diagrams (the third round).
    pub third: bool,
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

/// Fragments of class, state and ER diagrams that are wrong in a way of their own:
/// statements cut short, marks alone, odd characters.
const NASTY_THIRD: &[(&str, &str)] = &[
    ("class-header-only", "classDiagram\n"),
    ("class-header-no-newline", "classDiagram"),
    ("class-header-v2-direction", "classDiagram-v2 LR\n  class A\n"),
    ("class-keyword-only", "classDiagram\n  class\n"),
    ("class-open-brace-only", "classDiagram\n  class A {\n"),
    ("class-close-brace-only", "classDiagram\n  }\n"),
    ("class-braces-many", "classDiagram\n  class A {{{{\n  }}}}\n"),
    ("class-relation-no-target", "classDiagram\n  A <|--\n"),
    ("class-relation-no-source", "classDiagram\n  <|-- B\n"),
    ("class-arrow-only", "classDiagram\n  <|--|>\n"),
    ("class-arrows-chained", "classDiagram\n  A --> B --> C\n"),
    ("class-ends-doubled", "classDiagram\n  A <|<|--|>|> B\n"),
    ("class-cardinality-unclosed", "classDiagram\n  A \"1 --> \"* B\n"),
    ("class-cardinality-only", "classDiagram\n  \"1\" \"*\"\n"),
    ("class-label-empty", "classDiagram\n  A --> B :\n"),
    ("class-member-empty", "classDiagram\n  A :\n"),
    ("class-member-marks", "classDiagram\n  A : +-#~*$\n  A : ()\n  A : ~~~~\n"),
    ("class-generic-unclosed", "classDiagram\n  class A~T\n"),
    ("class-generic-empty", "classDiagram\n  class A~~\n  class B~ ~\n"),
    ("class-generic-nested-deep", "classDiagram\n  class A~B~C~D~E~F~G~~~~~~\n"),
    ("class-label-unclosed", "classDiagram\n  class A[\"open\n"),
    ("class-label-no-quotes", "classDiagram\n  class A[plain]\n"),
    ("class-annotation-unclosed", "classDiagram\n  <<interface A\n"),
    ("class-annotation-empty", "classDiagram\n  class A\n  <<>> A\n"),
    ("class-annotation-nobody", "classDiagram\n  <<interface>>\n"),
    ("class-namespace-no-name", "classDiagram\n  namespace {\n  class A\n  }\n"),
    ("class-namespace-no-brace", "classDiagram\n  namespace N\n  class A\n"),
    ("class-namespace-unclosed", "classDiagram\n  namespace N {\n  class A\n"),
    ("class-namespace-twice", "classDiagram\n  namespace N {\n  class A\n  }\n  namespace N {\n  class A\n  }\n"),
    ("class-note-no-text", "classDiagram\n  note for A\n"),
    ("class-note-unclosed", "classDiagram\n  note \"open\n"),
    ("class-note-for-nobody", "classDiagram\n  note for \"text\"\n"),
    ("class-css-nobody", "classDiagram\n  cssClass \"\" hot\n  cssClass \"A,,B\"\n"),
    ("class-triple-colon", "classDiagram\n  class A:::\n  class :::hot\n"),
    ("class-named-like-keywords", "classDiagram\n  class class\n  class note\n  class namespace\n  note --> class\n"),
    ("class-self-relations", "classDiagram\n  A <|-- A\n  A *--o A\n  A ()--() A\n"),
    ("class-backtick-unclosed", "classDiagram\n  class `open\n"),
    ("class-nul", "classDiagram\n  class A\0B\n  A --> B\0\n"),
    ("class-unicode-names", "classDiagram\n  class \u{e9}t\u{e9}\n  \u{6771}\u{4eac} <|-- \u{e9}t\u{e9} : \u{1f642}\n"),
    ("class-right-to-left", "classDiagram\n  class A[\"\u{202e}txet\"]\n  A : +\u{202e}dleif\n"),
    ("class-combining", "classDiagram\n  class Z\u{361}\u{361}\u{361}a\u{300}\u{301}\u{302}\n"),
    ("class-carriage-returns", "classDiagram\r\n  class A {\r\n    +x\r\n  }\r\n  A --> B\r\n"),
    ("class-byte-order-mark", "\u{feff}classDiagram\n  class A\n"),
    ("class-direction-bad", "classDiagram\n  direction\n  direction UP\n"),
    ("class-entity-huge", "classDiagram\n  class A[\"#99999999999; #55296; #0; #;\"]\n"),
    ("class-shape-form", "classDiagram\n  class A@{\n"),
    ("class-acc-descr-open", "classDiagram\n  accDescr {\n  class A\n"),
    ("state-header-only", "stateDiagram-v2\n"),
    ("state-header-no-newline", "stateDiagram"),
    ("state-arrow-only", "stateDiagram-v2\n  -->\n"),
    ("state-no-target", "stateDiagram-v2\n  A -->\n"),
    ("state-no-source", "stateDiagram-v2\n  --> B\n"),
    ("state-chain", "stateDiagram-v2\n  A --> B --> C\n"),
    ("state-stars-only", "stateDiagram-v2\n  [*]\n  [*] --> [*]\n  [*] : text\n"),
    ("state-star-unclosed", "stateDiagram-v2\n  [* --> A\n  A --> [*\n"),
    ("state-label-empty", "stateDiagram-v2\n  A --> B :\n  A :\n"),
    ("state-colons", "stateDiagram-v2\n  A --> B ::::::\n  A :::\n  ::: --> B\n"),
    ("state-keyword-only", "stateDiagram-v2\n  state\n"),
    ("state-as-nothing", "stateDiagram-v2\n  state \"Text\" as\n  state \"Text\"\n  state as A\n"),
    ("state-quote-unclosed", "stateDiagram-v2\n  state \"open as A\n"),
    ("state-kind-unknown", "stateDiagram-v2\n  state A <<nothing>>\n  state B <<\n  state C <<fork\n"),
    ("state-open-brace-only", "stateDiagram-v2\n  state A {\n"),
    ("state-close-brace-only", "stateDiagram-v2\n  }\n  }\n"),
    ("state-in-itself", "stateDiagram-v2\n  state A {\n    state A {\n      A --> A\n    }\n  }\n"),
    ("state-edge-into-own-composite", "stateDiagram-v2\n  state A {\n    x --> A\n  }\n  A --> x\n"),
    ("state-composite-twice", "stateDiagram-v2\n  state A {\n    x\n  }\n  state A {\n    y\n  }\n"),
    ("state-kind-then-body", "stateDiagram-v2\n  state A <<choice>>\n  state A {\n    x\n  }\n"),
    ("state-region-outside", "stateDiagram-v2\n  --\n  A --> B\n"),
    ("state-note-no-state", "stateDiagram-v2\n  note left of\n"),
    ("state-note-no-side", "stateDiagram-v2\n  note of A : text\n  note over A : text\n"),
    ("state-note-never-closed", "stateDiagram-v2\n  note right of A\n  text\n"),
    ("state-end-note-only", "stateDiagram-v2\n  end note\n"),
    ("state-note-in-note", "stateDiagram-v2\n  note right of A\n  note left of B\n  end note\n  end note\n"),
    ("state-note-empty", "stateDiagram-v2\n  note right of A\n  end note\n  note left of A :\n"),
    ("state-class-nobody", "stateDiagram-v2\n  class\n  class A\n  class ,, hot\n"),
    ("state-nul", "stateDiagram-v2\n  A --> B\0\n  \0 --> C\n"),
    ("state-unicode-ids", "stateDiagram-v2\n  \u{e9}t\u{e9} --> \u{6771}\u{4eac} : \u{1f642}\n"),
    ("state-right-to-left", "stateDiagram-v2\n  A --> B : \u{202e}txet\n  state \"\u{202e}eman\" as N\n"),
    ("state-carriage-returns", "stateDiagram-v2\r\n  [*] --> A\r\n  state B {\r\n    x\r\n  }\r\n"),
    ("state-byte-order-mark", "\u{feff}stateDiagram-v2\n  A --> B\n"),
    ("state-direction-bad", "stateDiagram-v2\n  direction\n  state A {\n    direction SIDEWAYS\n  }\n"),
    ("state-scale-odd", "stateDiagram-v2\n  scale\n  scale 99999999999999999999 width\n  hide empty\n"),
    ("state-named-like-keywords", "stateDiagram-v2\n  state --> note\n  note --> state\n  end --> class\n"),
    ("er-header-only", "erDiagram\n"),
    ("er-header-no-newline", "erDiagram"),
    ("er-marks-only", "erDiagram\n  ||--o{\n"),
    ("er-no-target", "erDiagram\n  A ||--o{\n"),
    ("er-no-source", "erDiagram\n  ||--o{ B : x\n"),
    ("er-half-marks", "erDiagram\n  A |--| B : x\n  A ||-o{ B : x\n  A ||--o B : x\n  A }{--}{ B : x\n"),
    ("er-marks-reversed", "erDiagram\n  A o{--|| B : x\n  A |{..}| B : x\n"),
    ("er-marks-doubled", "erDiagram\n  A ||--o{||--o{ B : x\n"),
    ("er-chain", "erDiagram\n  A ||--o{ B ||--o{ C : x\n"),
    ("er-label-empty", "erDiagram\n  A ||--o{ B :\n"),
    ("er-label-unclosed", "erDiagram\n  A ||--o{ B : \"open\n"),
    ("er-label-words", "erDiagram\n  A ||--o{ B : several plain words\n"),
    ("er-open-brace-only", "erDiagram\n  A {\n"),
    ("er-close-brace-only", "erDiagram\n  }\n"),
    ("er-attribute-type-only", "erDiagram\n  A {\n    string\n  }\n"),
    ("er-attribute-keys-odd", "erDiagram\n  A {\n    string x PK,\n    string y ,FK\n    string z XK\n    string w PK FK\n  }\n"),
    ("er-attribute-comment-unclosed", "erDiagram\n  A {\n    string x \"open\n  }\n"),
    ("er-attribute-comment-only", "erDiagram\n  A {\n    \"comment\"\n  }\n"),
    ("er-body-in-body", "erDiagram\n  A {\n    B {\n      int x\n    }\n  }\n"),
    ("er-relationship-in-body", "erDiagram\n  A {\n    A ||--o{ B : x\n  }\n"),
    ("er-name-quotes-unclosed", "erDiagram\n  \"open ||--o{ B : x\n"),
    ("er-name-empty-quotes", "erDiagram\n  \"\" ||--o{ \"\" : x\n"),
    ("er-alias-unclosed", "erDiagram\n  A[\"open\n  B[plain]\n  C[]\n"),
    ("er-words-half", "erDiagram\n  A one or B : x\n  A to B : x\n  A only one B : x\n"),
    ("er-self", "erDiagram\n  A ||--|| A : self\n  A }o..o{ A : again\n"),
    ("er-class-nobody", "erDiagram\n  class\n  class A\n  A:::\n  :::hot\n"),
    ("er-nul", "erDiagram\n  A\0 ||--o{ B : x\0\n"),
    ("er-unicode-names", "erDiagram\n  \u{e9}t\u{e9} ||--o{ \u{6771}\u{4eac} : \u{1f642}\n  \u{e9}t\u{e9} {\n    \u{6587}\u{5b57} \u{540d}\u{524d} PK \"\u{1f642}\"\n  }\n"),
    ("er-right-to-left", "erDiagram\n  \"\u{202e}eman\" ||--o{ B : \"\u{202e}lebal\"\n"),
    ("er-carriage-returns", "erDiagram\r\n  A ||--o{ B : x\r\n  A {\r\n    int id PK\r\n  }\r\n"),
    ("er-byte-order-mark", "\u{feff}erDiagram\n  A ||--o{ B : x\n"),
    ("er-direction-bad", "erDiagram\n  direction\n  direction DOWN\n"),
    ("er-named-like-keywords", "erDiagram\n  class ||--o{ style : classDef\n  direction {\n    int x\n  }\n"),
    ("third-headers-mixed", "classDiagram\nstateDiagram-v2\nerDiagram\n  A --> B\n"),
    ("third-header-case", "CLASSDIAGRAM\n  class A\n"),
    ("third-header-v3", "stateDiagram-v3\n  A --> B\n"),
    ("third-markdown-everywhere", "classDiagram\n  class A[\"`x`\"]\n  note \"`y`\"\n  A --> B : \"`z`\"\n"),
    ("third-style-colons", "erDiagram\n  A\n  style A :::::,,,,\n  classDef :,: :,:\n"),
];

const CLASS_WORDS: &[&str] = &[
    "A",
    "B",
    "Animal",
    "List~int~",
    "class",
    "class A",
    "class B~T~",
    "class C[\"See\"]",
    "{",
    "}",
    "<|--",
    "--|>",
    "*--",
    "--*",
    "o--",
    "--o",
    "-->",
    "<--",
    "..>",
    "..|>",
    "--",
    "..",
    "()--",
    "--()",
    "\"1\"",
    "\"0..*\"",
    ":",
    ": label",
    "+int x",
    "-run() void",
    "#y*",
    "~z()$",
    "<<interface>>",
    "<<enum>> A",
    "namespace N {",
    "note \"n\"",
    "note for A \"n\"",
    "direction LR",
    "classDef k fill:#0f0",
    "cssClass \"A,B\" k",
    "style A fill:#f00",
    ":::k",
    "click A href \"u\"",
    "%% c",
    "~",
    "\"",
    "`",
];

const STATE_WORDS: &[&str] = &[
    "A",
    "B",
    "Idle",
    "[*]",
    "-->",
    ":",
    ": go",
    "state",
    "state A",
    "state \"Text\" as T",
    "state A {",
    "}",
    "<<choice>>",
    "<<fork>>",
    "<<join>>",
    "state C <<choice>>",
    "--",
    "note left of A : n",
    "note right of B",
    "end note",
    "A : text",
    "direction LR",
    "classDef k fill:#0f0",
    "class A,B k",
    "style A fill:#f00",
    ":::k",
    "hide empty description",
    "scale 350 width",
    "%% c",
    "[*] --> A",
    "A --> [*]",
    "A --> B : t",
    "\"",
    "{",
];

const ER_WORDS: &[&str] = &[
    "A",
    "B",
    "ORDER",
    "\"Line Item\"",
    "||--||",
    "||--o{",
    "}|..|{",
    "}o--o|",
    "|o..||",
    ":",
    ": has",
    ": \"has many\"",
    "{",
    "}",
    "string name",
    "int id PK",
    "date at FK, UK \"c\"",
    "A[\"Label\"]",
    "direction LR",
    "classDef k fill:#0f0",
    "class A,B k",
    "style A fill:#f00",
    ":::k",
    "one or more",
    "to",
    "only one",
    "%% c",
    "A ||--o{ B : r",
    "||",
    "o{",
    "--",
    "..",
    "\"",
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
    ("class-same-relation", || {
        repeat("classDiagram\n", "  Animal <|-- Duck\n", "", MB)
    }),
    ("class-many-classes", || {
        numbered(
            "classDiagram\n",
            |i| format!("  class K{i}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("class-many-relations", || {
        numbered(
            "classDiagram\n",
            |i| format!("  K{i} \"1\" *-- \"many\" K{} : owns\n", i + 1),
            |_| String::new(),
            MB,
        )
    }),
    ("class-one-body", || {
        repeat("classDiagram\nclass Big {\n", "  +int field\n", "}\n", MB)
    }),
    ("class-body-never-closed", || {
        repeat("classDiagram\nclass Big {\n", "  +run() void\n", "", MB)
    }),
    ("class-member-statements", || {
        repeat("classDiagram\n", "Big : -List~int~ items$\n", "", MB)
    }),
    ("class-long-member", || {
        repeat("classDiagram\nBig : +run(", "int a, ", "int z) void*\n", MB)
    }),
    ("class-long-generic", || {
        repeat("classDiagram\nclass Big~", "T, ", "T~\n", MB)
    }),
    ("class-tildes", || {
        repeat("classDiagram\nclass Big", "~", "\n", MB)
    }),
    ("class-namespaces-open", || {
        numbered(
            "classDiagram\n",
            |i| format!("namespace N{i} {{\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("class-many-namespaces", || {
        numbered(
            "classDiagram\n",
            |i| format!("namespace N{i} {{\n  class K{i}\n}}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("class-many-notes", || {
        repeat(
            "classDiagram\nclass Big\n",
            "note for Big \"again<br>and again\"\n",
            "",
            MB,
        )
    }),
    ("class-annotations", || {
        repeat("classDiagram\nclass Big\n", "<<interface>> Big\n", "", MB)
    }),
    ("class-styled", || {
        numbered(
            "classDiagram\n",
            |i| format!("class K{i}:::hot\nstyle K{i} fill:#123456\ncssClass \"K{i}\" cold\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("class-long-label", || {
        repeat("classDiagram\nclass Big[\"", "text ", "\"]\n", MB)
    }),
    ("state-same-transition", || {
        repeat("stateDiagram-v2\n", "  Idle --> Busy : go\n", "", MB)
    }),
    ("state-many-states", || {
        numbered(
            "stateDiagram-v2\n",
            |i| format!("  s{i} --> s{}\n", i + 1),
            |_| String::new(),
            MB,
        )
    }),
    ("state-stars", || {
        repeat("stateDiagram-v2\n", "  [*] --> [*]\n", "", MB)
    }),
    ("state-nested-composites", || {
        let half = numbered(
            "stateDiagram-v2\n",
            |i| format!("state c{i} {{\n"),
            |_| String::new(),
            MB * 4 / 5,
        );
        let depth = half.lines().count() - 1;
        format!("{half}  a --> b\n{}", "}\n".repeat(depth))
    }),
    ("state-composites-never-closed", || {
        repeat("stateDiagram-v2\n", "state Same {\n", "", MB)
    }),
    ("state-many-composites", || {
        numbered(
            "stateDiagram-v2\n",
            |i| format!("state c{i} {{\n  [*] --> in{i}\n}}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("state-closers-only", || {
        repeat("stateDiagram-v2\n", "}\n", "", MB)
    }),
    ("state-note-never-closed", || {
        repeat(
            "stateDiagram-v2\nnote right of Idle\n",
            "  a line of the note\n",
            "",
            MB,
        )
    }),
    ("state-many-notes", || {
        repeat("stateDiagram-v2\n", "note left of Idle : again\n", "", MB)
    }),
    ("state-descriptions", || {
        repeat("stateDiagram-v2\n", "Idle : one more line\n", "", MB)
    }),
    ("state-long-description", || {
        repeat("stateDiagram-v2\nIdle : ", "text ", "\n", MB)
    }),
    ("state-declarations", || {
        numbered(
            "stateDiagram-v2\n",
            |i| format!("state \"Name {i}\" as n{i}\nstate k{i} <<choice>>\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("state-styled", || {
        numbered(
            "stateDiagram-v2\nclassDef hot fill:#123456\n",
            |i| format!("s{i}:::hot --> t{i}\nclass t{i} hot\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("state-regions", || {
        repeat("stateDiagram-v2\nstate Split {\n", "  --\n", "}\n", MB)
    }),
    ("er-same-relationship", || {
        repeat("erDiagram\n", "  CUSTOMER ||--o{ ORDER : places\n", "", MB)
    }),
    ("er-many-entities", || {
        numbered(
            "erDiagram\n",
            |i| format!("  E{i} }}|..|{{ E{} : links\n", i + 1),
            |_| String::new(),
            MB,
        )
    }),
    ("er-one-body", || {
        repeat(
            "erDiagram\nBIG {\n",
            "  string field PK \"a comment\"\n",
            "}\n",
            MB,
        )
    }),
    ("er-body-never-closed", || {
        repeat("erDiagram\nBIG {\n", "  int n FK\n", "", MB)
    }),
    ("er-many-bodies", || {
        numbered(
            "erDiagram\n",
            |i| format!("E{i} {{\n  int id PK\n}}\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("er-long-comment", || {
        repeat(
            "erDiagram\nBIG {\n  string field \"",
            "text ",
            "\"\n}\n",
            MB,
        )
    }),
    ("er-many-keys", || {
        repeat("erDiagram\nBIG {\n  string field PK", ", FK", "\n}\n", MB)
    }),
    ("er-quoted-names", || {
        numbered(
            "erDiagram\n",
            |i| format!("\"Entity number {i}\"[\"Label {i}\"]\n"),
            |_| String::new(),
            MB,
        )
    }),
    ("er-words", || {
        repeat(
            "erDiagram\n",
            "  A one or more to zero or one B : x\n",
            "",
            MB,
        )
    }),
    ("er-marks-only", || {
        repeat("erDiagram\n  A ", "||--o{", " B : x\n", MB)
    }),
    ("er-styled", || {
        numbered(
            "erDiagram\nclassDef hot fill:#123456\n",
            |i| format!("E{i}:::hot\nclass E{i} hot\nstyle E{i} stroke:#000\n"),
            |_| String::new(),
            MB,
        )
    }),
];

/// The first words of the sources of the third round.
fn third_name(name: &str) -> bool {
    // A fragment of the first round, about a flowchart's `class` statement.
    if name == "class-of-nothing" {
        return false;
    }
    ["class-", "state-", "er-", "third-"]
        .iter()
        .any(|p| name.starts_with(p))
}

/// Sources of the first round that are sources no longer: the three types they
/// started are built. They keep their places in the list the mutated sources are
/// drawn from, so every other mutated case is the one it was.
const RETIRED: &[&str] = &[
    "un-type-classdiagram",
    "un-type-classdiagram-v2",
    "un-type-erdiagram",
    "un-type-statediagram",
    "un-type-statediagram-v2",
];

pub fn cases(corpus: &Corpus) -> Vec<Robust> {
    use crate::corpus::Kind;
    let mut out = Vec::new();
    for &(name, make) in LARGE {
        out.push(Robust {
            area: "m3-large",
            name: name.to_owned(),
            write: false,
            third: third_name(name),
            make: Box::new(move || vec![("1 MB".to_owned(), make())]),
        });
    }
    for (third, list) in [(false, NASTY), (true, NASTY_THIRD)] {
        for &(name, text) in list {
            out.push(Robust {
                area: "m3-fragments",
                name: name.to_owned(),
                write: true,
                third,
                make: Box::new(move || vec![("the source".to_owned(), text.to_owned())]),
            });
        }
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
            third: false,
            make: Box::new(move || generated(header, words, &seed)),
        });
    }
    for k in 0..18 {
        let (header, words, kind) = match k % 3 {
            0 => (
                ["classDiagram", "classDiagram-v2"][k / 3 % 2],
                CLASS_WORDS,
                "class",
            ),
            1 => (
                ["stateDiagram-v2", "stateDiagram"][k / 3 % 2],
                STATE_WORDS,
                "state",
            ),
            _ => ("erDiagram", ER_WORDS, "er"),
        };
        let name = format!("{kind}-{}", k / 3);
        let seed = name.clone();
        out.push(Robust {
            area: "m3-generated",
            name,
            write: true,
            third: true,
            make: Box::new(move || generated(header, words, &seed)),
        });
    }
    // The first round's sources, drawn as they were: every fourth accepted source,
    // every third refused one.
    let is_third = |name: &str| {
        [Kind::Class, Kind::State, Kind::Er]
            .iter()
            .any(|k| name.contains(k.mark()))
    };
    let first = |kind: Kind| matches!(kind, Kind::Flowchart | Kind::Sequence);
    let mut texts: Vec<(String, String, bool)> = corpus
        .accepted
        .iter()
        .filter(|a| first(a.kind))
        .map(|a| (a.name.clone(), a.text.clone(), false))
        .step_by(4)
        .collect();
    let mut refused: Vec<(String, Option<String>)> = corpus
        .refused
        .iter()
        .filter(|r| !is_third(&r.name))
        .map(|r| (r.name.clone(), Some(r.text.clone())))
        .collect();
    for (at, name) in RETIRED.iter().enumerate() {
        // Where the source stood: `unsupported/` follows `invalid/`, each by name.
        let place = refused
            .iter()
            .position(|(n, _)| n.starts_with("un-") && n.as_str() > *name)
            .unwrap_or(refused.len());
        let _ = at;
        refused.insert(place, ((*name).to_owned(), None));
    }
    texts.extend(
        refused
            .into_iter()
            .step_by(3)
            .filter_map(|(name, text)| text.map(|t| (name, t, false))),
    );
    // The third round's, drawn the same way.
    texts.extend(
        corpus
            .accepted
            .iter()
            .filter(|a| !first(a.kind))
            .map(|a| (a.name.clone(), a.text.clone(), true))
            .step_by(4),
    );
    texts.extend(
        corpus
            .refused
            .iter()
            .filter(|r| is_third(&r.name))
            .map(|r| (r.name.clone(), r.text.clone(), true))
            .step_by(3),
    );
    for (name, text, third) in texts {
        let seed = name.clone();
        out.push(Robust {
            area: "m3-mutated",
            name,
            write: true,
            third,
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
