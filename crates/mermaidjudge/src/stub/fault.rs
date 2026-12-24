//! The seeded faults of the reference stub. Each bends one rule of the contract and
//! must be caught by a case of the group it is seeded for (`run --seeded-faults`,
//! `cargo test`).

/// The fault the stub runs with, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faulty(pub Option<&'static str>);

impl Faulty {
    pub fn on(self, name: &str) -> bool {
        self.0 == Some(name)
    }

    pub fn named(name: &str) -> Option<Faulty> {
        FAULTS
            .iter()
            .find(|f| f.name == name)
            .map(|f| Faulty(Some(f.name)))
    }
}

/// Which sources a fault can show on, so a seeded run need not try the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Flowchart,
    Sequence,
    Any,
}

pub struct Fault {
    pub name: &'static str,
    /// `M1`, `M2` or `M3`: a case of this group must fail.
    pub group: &'static str,
    pub on: On,
    pub what: &'static str,
}

const fn f(name: &'static str, group: &'static str, on: On, what: &'static str) -> Fault {
    Fault {
        name,
        group,
        on,
        what,
    }
}

pub const FAULTS: &[Fault] = &[
    // M1: the structure.
    f(
        "td-not-tb",
        "M1",
        On::Flowchart,
        "a header TD gives the direction LR",
    ),
    f(
        "nodes-sorted",
        "M1",
        On::Flowchart,
        "nodes are listed by id, not by first appearance",
    ),
    f(
        "later-text-ignored",
        "M1",
        On::Flowchart,
        "a later statement does not replace a node's text and shape",
    ),
    f(
        "stadium-is-round",
        "M1",
        On::Flowchart,
        "a([t]) is read as round",
    ),
    f(
        "trapezoids-swapped",
        "M1",
        On::Flowchart,
        "a[/t\\] and a[\\t/] are swapped",
    ),
    f(
        "quotes-kept",
        "M1",
        On::Flowchart,
        "the quotes around a text stay",
    ),
    f("break-kept", "M1", On::Any, "<br> stays as written"),
    f(
        "entity-kept",
        "M1",
        On::Flowchart,
        "entity codes are not decoded",
    ),
    f(
        "amp-order",
        "M1",
        On::Flowchart,
        "a & b --> c & d gives a-c, b-c, a-d, b-d",
    ),
    f(
        "chain-first-only",
        "M1",
        On::Flowchart,
        "a chain gives only its first edge",
    ),
    f("length-one", "M1", On::Flowchart, "every link has length 1"),
    f(
        "start-ignored",
        "M1",
        On::Flowchart,
        "a leading <, o or x does not set start",
    ),
    f(
        "open-has-arrow",
        "M1",
        On::Flowchart,
        "--- ends in an arrow",
    ),
    f(
        "dotted-is-normal",
        "M1",
        On::Flowchart,
        "a dotted link is read as normal",
    ),
    f(
        "invisible-is-normal",
        "M1",
        On::Flowchart,
        "~~~ is read as a normal link",
    ),
    f(
        "inline-label-dropped",
        "M1",
        On::Flowchart,
        "the text of -- t --> is dropped",
    ),
    f(
        "empty-label-not-null",
        "M1",
        On::Flowchart,
        "an edge without text has the label \"\"",
    ),
    f(
        "style-before-classes",
        "M1",
        On::Flowchart,
        "style a is applied before the node's classes",
    ),
    f(
        "class-default-ignored",
        "M1",
        On::Flowchart,
        "classDef default is not applied",
    ),
    f(
        "linkstyle-default-ignored",
        "M1",
        On::Flowchart,
        "linkStyle default is not applied",
    ),
    f(
        "style-untrimmed",
        "M1",
        On::Flowchart,
        "style values keep their spaces",
    ),
    f(
        "click-adds-class",
        "M1",
        On::Flowchart,
        "a click line adds the class clickable",
    ),
    f(
        "subgraphs-by-end",
        "M1",
        On::Flowchart,
        "subgraphs are listed in the order of their end",
    ),
    f(
        "subgraph-count-all",
        "M1",
        On::Flowchart,
        "subGraph<n> counts every subgraph",
    ),
    f(
        "subgraph-title-is-id",
        "M1",
        On::Flowchart,
        "a subgraph's title is its id",
    ),
    f(
        "node-in-last-subgraph",
        "M1",
        On::Flowchart,
        "a node belongs to every subgraph that mentions it",
    ),
    f(
        "subgraph-end-is-node",
        "M1",
        On::Flowchart,
        "a subgraph named by an edge is also listed as a node",
    ),
    f(
        "subgraph-direction-dropped",
        "M1",
        On::Flowchart,
        "a subgraph's direction is null",
    ),
    f(
        "participants-declared-first",
        "M1",
        On::Sequence,
        "declared participants come before mentioned ones",
    ),
    f(
        "alias-ignored",
        "M1",
        On::Sequence,
        "a participant's label is its id",
    ),
    f(
        "actor-is-participant",
        "M1",
        On::Sequence,
        "an actor has the kind participant",
    ),
    f(
        "open-head-is-arrow",
        "M1",
        On::Sequence,
        "-) has the head arrow",
    ),
    f(
        "dotted-message-solid",
        "M1",
        On::Sequence,
        "a dotted message is solid",
    ),
    f(
        "both-is-arrow",
        "M1",
        On::Sequence,
        "<<->> has the head arrow",
    ),
    f(
        "activate-flag-dropped",
        "M1",
        On::Sequence,
        "+ before the receiver does not set activate",
    ),
    f(
        "deactivate-on-receiver",
        "M1",
        On::Sequence,
        "- sets activate instead of deactivate",
    ),
    f(
        "text-untrimmed",
        "M1",
        On::Sequence,
        "a message's text keeps its spaces",
    ),
    f(
        "else-not-a-section",
        "M1",
        On::Sequence,
        "else does not start a section",
    ),
    f(
        "section-label-dropped",
        "M1",
        On::Sequence,
        "a section's label is empty",
    ),
    f(
        "rect-label-empty",
        "M1",
        On::Sequence,
        "a rect's label is not its colour",
    ),
    f(
        "box-colour-missed",
        "M1",
        On::Sequence,
        "rgb(...) and transparent are not read as a box colour",
    ),
    f(
        "box-label-not-null",
        "M1",
        On::Sequence,
        "a box without a label has the label \"\"",
    ),
    f(
        "autonumber-false",
        "M1",
        On::Sequence,
        "autonumber stays false",
    ),
    f(
        "note-over-one",
        "M1",
        On::Sequence,
        "a note over A,B keeps only A",
    ),
    f(
        "blocks-flattened",
        "M1",
        On::Sequence,
        "a block inside a block is listed after it",
    ),
    // M2: the written file, flowchart.
    f("two-pages", "M2", On::Any, "the file has a second page"),
    f(
        "role-missing",
        "M2",
        On::Flowchart,
        "the last node carries no mermaid property",
    ),
    f(
        "role-twice",
        "M2",
        On::Flowchart,
        "a second element carries the first node's role",
    ),
    f(
        "node-label-is-id",
        "M2",
        On::Flowchart,
        "a node's label is its id",
    ),
    f(
        "edge-label-missing",
        "M2",
        On::Flowchart,
        "edges carry no label",
    ),
    f(
        "subgraph-title-missing",
        "M2",
        On::Flowchart,
        "a subgraph has no label",
    ),
    f(
        "edge-unconnected",
        "M2",
        On::Flowchart,
        "edges have no target",
    ),
    f(
        "edge-to-wrong-end",
        "M2",
        On::Flowchart,
        "an edge to a subgraph is connected to a node inside it",
    ),
    f(
        "children-on-layer",
        "M2",
        On::Flowchart,
        "a subgraph's nodes are children of the layer",
    ),
    f(
        "nodes-overlap",
        "M2",
        On::Flowchart,
        "the nodes of a rank are placed on each other",
    ),
    f(
        "node-over-subgraph",
        "M2",
        On::Flowchart,
        "nodes outside a subgraph are placed in its band",
    ),
    f(
        "subgraph-too-small",
        "M2",
        On::Flowchart,
        "a subgraph's box is half as wide as its contents",
    ),
    f(
        "sibling-subgraphs-overlap",
        "M2",
        On::Flowchart,
        "sibling subgraphs share one band",
    ),
    f(
        "direction-ignored",
        "M2",
        On::Flowchart,
        "every diagram is laid out top to bottom",
    ),
    f(
        "direction-reversed",
        "M2",
        On::Flowchart,
        "the ranks run against the direction",
    ),
    f(
        "own-direction-ignored",
        "M2",
        On::Flowchart,
        "a subgraph's own direction is not used",
    ),
    f(
        "length-shrinks",
        "M2",
        On::Flowchart,
        "a longer link spans fewer ranks than a short one",
    ),
    f(
        "node-too-small",
        "M2",
        On::Flowchart,
        "a node is half as wide as its label",
    ),
    f(
        "circle-not-square",
        "M2",
        On::Flowchart,
        "a circle is as wide as its text and as tall as its rank",
    ),
    f(
        "diamond-not-rhombus",
        "M2",
        On::Flowchart,
        "a diamond is written as a rectangle",
    ),
    f(
        "stadium-no-arc",
        "M2",
        On::Flowchart,
        "a stadium has no arcSize",
    ),
    f(
        "cylinder-old-shape",
        "M2",
        On::Flowchart,
        "a cylinder is shape=cylinder",
    ),
    f(
        "dotted-not-dashed",
        "M2",
        On::Flowchart,
        "a dotted edge has no dashed=1",
    ),
    f(
        "thick-not-thicker",
        "M2",
        On::Flowchart,
        "a thick edge is as wide as a normal one",
    ),
    f(
        "invisible-drawn",
        "M2",
        On::Flowchart,
        "an invisible edge is drawn",
    ),
    f(
        "circle-end-is-arrow",
        "M2",
        On::Flowchart,
        "a circle end is written as an arrow",
    ),
    f(
        "start-arrow-missing",
        "M2",
        On::Flowchart,
        "startArrow is never written",
    ),
    f(
        "open-end-default",
        "M2",
        On::Flowchart,
        "an open end writes no endArrow, which draw.io draws as an arrow",
    ),
    f(
        "fill-not-mapped",
        "M2",
        On::Flowchart,
        "fill does not set fillColor",
    ),
    f(
        "stroke-width-not-mapped",
        "M2",
        On::Flowchart,
        "stroke-width does not set strokeWidth",
    ),
    f(
        "font-colour-not-mapped",
        "M2",
        On::Flowchart,
        "color does not set fontColor",
    ),
    f(
        "dasharray-not-mapped",
        "M2",
        On::Flowchart,
        "stroke-dasharray does not set dashed",
    ),
    f(
        "link-stroke-not-mapped",
        "M2",
        On::Flowchart,
        "an edge's stroke does not set strokeColor",
    ),
    f(
        "not-deterministic",
        "M2",
        On::Any,
        "the file carries the time it was written",
    ),
    // M2: the written file, sequence diagram.
    f(
        "end-box-missing",
        "M2",
        On::Sequence,
        "there is no participant-end",
    ),
    f(
        "participant-label-is-id",
        "M2",
        On::Sequence,
        "a participant's box shows its id",
    ),
    f(
        "message-label-missing",
        "M2",
        On::Sequence,
        "messages carry no text",
    ),
    f(
        "activation-missing",
        "M2",
        On::Sequence,
        "activations are not drawn",
    ),
    f(
        "message-index-by-section",
        "M2",
        On::Sequence,
        "message indexes start again in each block",
    ),
    f(
        "participants-reversed",
        "M2",
        On::Sequence,
        "participants stand right to left",
    ),
    f(
        "tops-stepped",
        "M2",
        On::Sequence,
        "each participant's box is lower than the one before",
    ),
    f(
        "participants-overlap",
        "M2",
        On::Sequence,
        "participant boxes are 20 apart whatever their width",
    ),
    f(
        "lifeline-off-centre",
        "M2",
        On::Sequence,
        "a lifeline starts at its box's left edge",
    ),
    f(
        "lifeline-short",
        "M2",
        On::Sequence,
        "a lifeline stops short of the participant-end",
    ),
    f(
        "messages-same-height",
        "M2",
        On::Sequence,
        "a message straight after another is at the same height",
    ),
    f(
        "message-slanted",
        "M2",
        On::Sequence,
        "a message ends lower than it starts",
    ),
    f(
        "message-to-neighbour",
        "M2",
        On::Sequence,
        "a message stops one lifeline short",
    ),
    f(
        "self-message-left",
        "M2",
        On::Sequence,
        "a message to oneself loops on the left",
    ),
    f(
        "note-over-narrow",
        "M2",
        On::Sequence,
        "a note over two participants covers only the first",
    ),
    f(
        "note-wrong-side",
        "M2",
        On::Sequence,
        "a note left of a participant is on its right",
    ),
    f(
        "note-at-top",
        "M2",
        On::Sequence,
        "notes are placed above the first message",
    ),
    f(
        "frame-misses-last",
        "M2",
        On::Sequence,
        "a block's frame ends above its last message",
    ),
    f(
        "nested-frame-wider",
        "M2",
        On::Sequence,
        "a nested block's frame is wider than the one around it",
    ),
    f(
        "box-misses-last",
        "M2",
        On::Sequence,
        "a box does not reach its last participant",
    ),
    // M3: refusals and bad source.
    f(
        "refusal-exits-one",
        "M3",
        On::Any,
        "a refused source exits with status 1",
    ),
    f(
        "other-type-is-parse",
        "M3",
        On::Any,
        "another diagram type is refused with kind parse",
    ),
    f(
        "unsupported-syntax-is-parse",
        "M3",
        On::Any,
        "syntax not built yet is refused with kind parse",
    ),
    f(
        "markdown-drawn",
        "M3",
        On::Flowchart,
        "a Markdown string is drawn as plain text",
    ),
    f(
        "create-ignored",
        "M3",
        On::Sequence,
        "create and destroy are read and ignored",
    ),
    f(
        "line-off-by-one",
        "M3",
        On::Any,
        "an error names the line after",
    ),
    f(
        "line-after-stripping",
        "M3",
        On::Any,
        "lines are counted without front matter and comments",
    ),
    f(
        "line-of-last-error",
        "M3",
        On::Any,
        "an error names the last wrong line, not the first",
    ),
    f(
        "error-not-on-stdout",
        "M3",
        On::Any,
        "--structure prints nothing for a refused source",
    ),
    f(
        "error-extra-key",
        "M3",
        On::Any,
        "the error JSON has a column",
    ),
    f(
        "stderr-no-line",
        "M3",
        On::Any,
        "standard error does not name the line",
    ),
    f(
        "refused-writes-file",
        "M3",
        On::Any,
        "a refused source writes an empty file",
    ),
    f(
        "unclosed-bracket-accepted",
        "M3",
        On::Flowchart,
        "a node text that is never closed runs to the end of the line",
    ),
    f(
        "end-without-block-accepted",
        "M3",
        On::Any,
        "an end with nothing to close is ignored",
    ),
    f(
        "deactivate-inactive-accepted",
        "M3",
        On::Sequence,
        "deactivating an inactive participant is accepted",
    ),
    f(
        "panic-on-open-directive",
        "M3",
        On::Any,
        "a directive that is not closed on its line panics",
    ),
    f(
        "panic-when-deep",
        "M3",
        On::Any,
        "nesting deeper than 2000 overflows",
    ),
    f(
        "hang-on-trailing-amp",
        "M3",
        On::Flowchart,
        "a line that ends in & is read for ever",
    ),
    f(
        "slow-when-large",
        "M3",
        On::Any,
        "a source over 500 kB takes 8 s",
    ),
    f(
        "exit-three-on-nul",
        "M3",
        On::Any,
        "a NUL character exits with status 3",
    ),
    f(
        "line-zero",
        "M3",
        On::Any,
        "an error in the header names line 0",
    ),
];
