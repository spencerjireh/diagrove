//! The cases and how they run. A case is one area (a rule of the contract, with the
//! sentence it checks) on one source.

pub mod export;
pub mod exportpages;
pub mod flow;
pub mod live;
pub mod m1;
pub mod m3;
pub mod robust;
pub mod seq;
pub mod third;

use crate::corpus::{Accepted, Corpus, Kind};
use crate::drawn::Drawn;
use crate::drive::Driver;
use crate::structure::{Diagram, ErrorKind};
use crate::stub::fault::On;
use diagrove_text::Fonts;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Debug)]
pub struct Area {
    pub key: &'static str,
    /// `M1` to `M5` (docs/specs/12-evals.md, "Mermaid").
    pub group: &'static str,
    pub title: &'static str,
    /// The sentence of 06 the area checks.
    pub cite: &'static str,
}

const fn area(
    key: &'static str,
    group: &'static str,
    title: &'static str,
    cite: &'static str,
) -> Area {
    Area {
        key,
        group,
        title,
        cite,
    }
}

pub const AREAS: &[Area] = &[
    area("m1-flowchart", "M1", "Flowchart structure", "06 Structure: flowchart: the whole section; 12-evals M1: \"The node, edge and label structure upstream Mermaid extracts from the same source\""),
    area("m1-sequence", "M1", "Sequence diagram structure", "06 Structure: sequence diagram: the whole section; 12-evals M1: \"The node, edge and label structure upstream Mermaid extracts from the same source\""),
    area("m1-class", "M1", "Class diagram structure", "06 Structure: class diagram: the whole section, and \"Common to the three\"; 12-evals M1: \"The node, edge and label structure upstream Mermaid extracts from the same source\""),
    area("m1-state", "M1", "State diagram structure", "06 Structure: state diagram: the whole section, and \"Common to the three\"; 12-evals M1: \"The node, edge and label structure upstream Mermaid extracts from the same source\""),
    area("m1-er", "M1", "ER diagram structure", "06 Structure: ER diagram: the whole section, and \"Common to the three\"; 12-evals M1: \"The node, edge and label structure upstream Mermaid extracts from the same source\""),
    area("f-file", "M2", "Flowchart: the file", "06 Command line: \"writes the diagram as a `.drawio` file of one page (a root, one layer, the generated elements)\"; Roles: \"Every generated element carries the property `mermaid` (a draw.io `object` attribute) with its role\""),
    area("f-roles", "M2", "Flowchart: one element per role", "06 Roles: \"`node:<id>` the shape of a flowchart node\", \"`edge:<index>` the edge at that index of `edges`\", \"`subgraph:<id>` the container of a subgraph\""),
    area("f-labels", "M2", "Flowchart: labels", "06 Roles: \"its label is the node's `label`\", \"its label is the edge's `label`\", \"its label is the title\""),
    area("f-connect", "M2", "Flowchart: edges are connected", "06 Roles: \"the edge at that index of `edges`, connected to the shapes of its ends\""),
    area("f-children", "M2", "Flowchart: subgraphs hold their children", "06 Roles: \"the container of a subgraph; its nodes and subgraphs are its children\""),
    area("f-overlap", "M2", "Flowchart: no overlap", "06 Layout: \"No two node shapes overlap, and a node does not overlap a subgraph it is not in.\""),
    area("f-contain", "M2", "Flowchart: containment", "06 Layout: \"A subgraph's box contains the boxes of everything inside it, and two subgraphs overlap only when one is inside the other.\""),
    area("f-direction", "M2", "Flowchart: edges point in the direction", "06 Layout: \"An edge whose ends are not on a common cycle points in the diagram's direction: for `TB` the target's top is below the source's bottom, and likewise for the others.\""),
    area("f-own-direction", "M2", "Flowchart: a subgraph's own direction", "06 Layout: \"A subgraph with its own `direction` whose members have no edge to anything outside it lays its members out in that direction; otherwise the diagram's direction governs.\""),
    area("f-length", "M2", "Flowchart: link length", "06 Layout: \"A longer link is at least as long: the gap between the ends of an edge of `length` n is not smaller than that of an edge of length 1 in the same diagram.\""),
    area("f-size", "M2", "Flowchart: nodes fit their labels", "06 Layout: \"A node is at least as large as its label needs\""),
    area("f-circle", "M2", "Flowchart: circles are round", "06 Layout: \"a `circle` and a `double_circle` are as wide as tall.\""),
    area("f-shapes", "M2", "Flowchart: shapes as draw.io styles", "06 Layout: \"`diamond` is `rhombus`, `circle` `ellipse`, `double_circle` `ellipse;shape=doubleEllipse`, `cylinder` `shape=cylinder3`, `hexagon` `shape=hexagon`, `lean_right` `shape=parallelogram`, `trapezoid` `shape=trapezoid`, `subroutine` `shape=process`, `round` `rounded=1`, `stadium` `rounded=1` with `arcSize=50`\""),
    area("f-lines", "M2", "Flowchart: dotted, thick and invisible edges", "06 Layout: \"A dotted edge has `dashed=1`, a thick one a larger `strokeWidth` than a normal one, an invisible one is not drawn\""),
    area("f-ends", "M2", "Flowchart: edge ends", "06 Layout: \"ends are `endArrow` and `startArrow` of `classic` (or `block`), `oval`, `cross` or `none`.\""),
    area("f-styles", "M2", "Flowchart: style properties", "06 Layout: \"`fill`, `stroke`, `stroke-width`, `color` and `stroke-dasharray` in `style` set `fillColor`, `strokeColor`, `strokeWidth`, `fontColor` and `dashed`.\""),
    area("f-same", "M2", "Flowchart: the same file twice", "06 Command line: \"The result depends only on the source and the bundled fonts: the same source gives a byte-identical file.\""),
    area("s-file", "M2", "Sequence: the file", "06 Command line: \"writes the diagram as a `.drawio` file of one page (a root, one layer, the generated elements)\"; Roles: \"Every generated element carries the property `mermaid` (a draw.io `object` attribute) with its role\""),
    area("s-roles", "M2", "Sequence: one element per role", "06 Roles: the rows `participant:<id>`, `participant-end:<id>`, `lifeline:<id>`, `message:<index>` \"counted from 0 in document order through the blocks\", `note:<index>` \"counted the same way\", `block:<index>` \"counted in order of their opening\", `box:<index>`, `activation:<index>` \"in order of activation\""),
    area("s-labels", "M2", "Sequence: labels", "06 Roles: \"a message ...; its label is the text (with autonumber, how the number is shown is not fixed)\"; \"the participant's box (or figure) at the top\", \"its copy at the bottom\"; Structure: \"`label` is the alias after `as`, else the id.\""),
    area("s-participants", "M2", "Sequence: participants in a row", "06 Layout: \"Participant boxes stand in the order of `participants` from left to right with their tops aligned, and do not overlap\""),
    area("s-lifelines", "M2", "Sequence: lifelines", "06 Layout: \"each lifeline is vertical, centred under its box, and reaches from the box to its `participant-end`.\""),
    area("s-order", "M2", "Sequence: messages top to bottom", "06 Layout: \"Messages run top to bottom in document order: each is strictly below the one before.\""),
    area("s-messages", "M2", "Sequence: messages between lifelines", "06 Layout: \"A message is horizontal and runs from the sender's lifeline to the receiver's (within 12 of each, for activation bars)\""),
    area("s-self", "M2", "Sequence: a message to oneself", "06 Layout: \"a message to oneself stays on the right of its lifeline.\""),
    area("s-notes", "M2", "Sequence: notes", "06 Layout: \"A note `over` spans the lifelines of its participants; `left` and `right` notes lie wholly on that side of the lifeline. Notes take their place in the vertical order with the messages.\""),
    area("s-frames", "M2", "Sequence: block frames", "06 Layout: \"A block's frame contains every message and note inside it and the frames of blocks nested in it\""),
    area("s-boxes", "M2", "Sequence: boxes", "06 Layout: \"a box contains its participants' boxes.\""),
    area("s-same", "M2", "Sequence: the same file twice", "06 Command line: \"The result depends only on the source and the bundled fonts: the same source gives a byte-identical file.\""),
    area("c-file", "M2", "Class: the file", "06 Command line: \"writes the diagram as a `.drawio` file of one page (a root, one layer, the generated elements)\"; Roles: \"Every generated element carries the property `mermaid` (a draw.io `object` attribute) with its role\"; Roles (third round): \"Everything else generated ... carries `part:<owner role>`.\""),
    area("c-roles", "M2", "Class: one element per role", "06 Roles (third round): the rows `class:<id>`, `member:<class id>:<index>`, `relation:<index>`, `namespace:<id>`, `note:<index>` \"counted in `notes`\""),
    area("c-labels", "M2", "Class: labels", "06 Roles (third round): \"its label is the annotations, each as `«text»` on a line of its own, then the class's `label`\", \"its label is the visibility (when it has one) followed by `text`\", \"its label is the relation's `label`\", \"its label is the id\""),
    area("c-connect", "M2", "Class: relations are connected", "06 Roles (third round): \"a relation, connected to the boxes of its ends\""),
    area("c-children", "M2", "Class: members and namespaces hold their children", "06 Roles (third round): \"a member, a child of its class's box\", \"the container of a namespace; its classes are its children\""),
    area("c-overlap", "M2", "Class: no overlap", "06 Layout (third round): \"No two boxes of classes, states, entities, namespaces or notes overlap, unless one contains the other.\", \"two containers overlap only when one is inside the other.\""),
    area("c-contain", "M2", "Class: containment", "06 Layout (third round): \"A namespace's box contains its classes\""),
    area("c-direction", "M2", "Class: relations point in the direction", "06 Layout (third round): \"A relation, transition or relationship whose ends are not on a common cycle points in the diagram's direction, as a flowchart's edge does: for `TB` the top of `to` is below the bottom of `from`.\""),
    area("c-size", "M2", "Class: boxes fit their text", "06 Layout (third round): \"A box is at least as wide as its label and as each of its members or attributes needs.\""),
    area("c-members", "M2", "Class: members in their box", "06 Layout (third round): \"The members lie inside their class's box below its label, in the order attributes then methods, each group in source order, one below the other without overlapping.\""),
    area("c-style", "M2", "Class: a swimlane, italic and underlined members", "06 Layout (third round): \"The box reads as a class in draw.io: a `swimlane` whose members are its children. An `abstract` member is italic (`fontStyle` bit 2), a `static` one underlined (bit 4).\""),
    area("c-ends", "M2", "Class: relation ends", "06 Layout (third round): \"Ends: `extension` is `block` with fill off (`endFill=0` or `startFill=0`), `composition` `diamondThin` or `diamond` with fill on, `aggregation` the same with fill off, `dependency` `open`, `lollipop` `oval` with fill off, `none` `none`; the `from` end is `startArrow`, the `to` end `endArrow`.\""),
    area("c-lines", "M2", "Class: dotted relations", "06 Layout (third round): \"A dotted line has `dashed=1`.\""),
    area("c-notes", "M2", "Class: notes for a class", "06 Layout (third round): \"A note for a class lies outside every class box and is joined to its class by a `part:note:<index>` edge.\""),
    area("c-cardinality", "M2", "Class: cardinalities are shown", "06 Roles (third round): \"Everything else generated (the line between attributes and methods, a cardinality's text, ...) carries `part:<owner role>`.\""),
    area("c-same", "M2", "Class: the same file twice", "06 Command line: \"The result depends only on the source and the bundled fonts: the same source gives a byte-identical file.\""),
    area("t-file", "M2", "State: the file", "06 Command line: \"writes the diagram as a `.drawio` file of one page (a root, one layer, the generated elements)\"; Roles: \"Every generated element carries the property `mermaid` (a draw.io `object` attribute) with its role\"; Roles (third round): \"Everything else generated ... carries `part:<owner role>`.\""),
    area("t-roles", "M2", "State: one element per role", "06 Roles (third round): the rows `state:<id>`, `transition:<index>`, `note:<index>` \"counted in `notes`\""),
    area("t-labels", "M2", "State: labels", "06 Roles (third round): \"a state ...; its label is the state's `label`\", \"its label is the transition's `label`\"; Structure: state diagram: \"`label` is empty\" (of `[*]`)"),
    area("t-connect", "M2", "State: transitions are connected", "06 Roles (third round): \"a transition, connected to the shapes of its ends\""),
    area("t-children", "M2", "State: composites hold their states", "06 Roles (third round): \"a composite is a container whose states are its children\""),
    area("t-overlap", "M2", "State: no overlap", "06 Layout (third round): \"No two boxes of classes, states, entities, namespaces or notes overlap, unless one contains the other.\", \"two containers overlap only when one is inside the other.\""),
    area("t-contain", "M2", "State: containment", "06 Layout (third round): \"a composite's box its states\""),
    area("t-direction", "M2", "State: transitions point in the direction", "06 Layout (third round): \"A relation, transition or relationship whose ends are not on a common cycle points in the diagram's direction, as a flowchart's edge does: for `TB` the top of `to` is below the bottom of `from`.\""),
    area("t-size", "M2", "State: boxes fit their labels", "06 Layout (third round): \"A box is at least as wide as its label and as each of its members or attributes needs.\""),
    area("t-shapes", "M2", "State: start, end, choice, fork, join and state shapes", "06 Layout (third round): \"A `start` state is a filled `ellipse` as wide as tall; an `end` state is as wide as tall and drawn as a ring around a filled circle (`ellipse;shape=endState` or two ellipses); a `choice` is a `rhombus`; a `fork` and a `join` are filled bars at least four times as long as thick, lying across the diagram's direction (wide for `TB` and `BT`); a `state` is `rounded=1`.\""),
    area("t-notes", "M2", "State: notes on their side", "06 Layout (third round): \"A note lies wholly on its side of its state (`left`: its right edge is left of the state's left edge) and does not overlap any state.\""),
    area("t-descriptions", "M2", "State: descriptions are shown", "06 Roles (third round): \"Everything else generated (..., a state's descriptions) carries `part:<owner role>`.\""),
    area("t-same", "M2", "State: the same file twice", "06 Command line: \"The result depends only on the source and the bundled fonts: the same source gives a byte-identical file.\""),
    area("e-file", "M2", "ER: the file", "06 Command line: \"writes the diagram as a `.drawio` file of one page (a root, one layer, the generated elements)\"; Roles: \"Every generated element carries the property `mermaid` (a draw.io `object` attribute) with its role\"; Roles (third round): \"Everything else generated ... carries `part:<owner role>`.\""),
    area("e-roles", "M2", "ER: one element per role", "06 Roles (third round): the rows `entity:<id>`, `attribute:<entity id>:<index>`, `relationship:<index>`"),
    area("e-labels", "M2", "ER: labels", "06 Roles (third round): \"its label is the entity's `label`\", \"its label is the type, the name, the keys joined by `,` and the comment, separated by single spaces, leaving out what is absent\", \"its label is the relationship's `label`\""),
    area("e-connect", "M2", "ER: relationships are connected", "06 Roles (third round): \"a relationship, connected to the boxes of its ends\""),
    area("e-children", "M2", "ER: entities hold their attributes", "06 Roles (third round): \"an attribute, a child of its entity's box\""),
    area("e-overlap", "M2", "ER: no overlap", "06 Layout (third round): \"No two boxes of classes, states, entities, namespaces or notes overlap, unless one contains the other.\", \"two containers overlap only when one is inside the other.\""),
    area("e-direction", "M2", "ER: relationships point in the direction", "06 Layout (third round): \"A relation, transition or relationship whose ends are not on a common cycle points in the diagram's direction, as a flowchart's edge does: for `TB` the top of `to` is below the bottom of `from`.\""),
    area("e-size", "M2", "ER: boxes fit their text", "06 Layout (third round): \"A box is at least as wide as its label and as each of its members or attributes needs.\""),
    area("e-attributes", "M2", "ER: attributes in their box", "06 Layout (third round): \"The attributes lie inside their entity's box below its label, in source order, one below the other without overlapping.\""),
    area("e-ends", "M2", "ER: relationship ends", "06 Layout (third round): \"Ends, `startArrow` beside `from` and `endArrow` beside `to`: `exactly_one` is `ERmandOne`, `zero_or_one` `ERzeroToOne`, `one_or_more` `ERoneToMany`, `zero_or_more` `ERzeroToMany`.\""),
    area("e-lines", "M2", "ER: relationships that are not identifying", "06 Layout (third round): \"A relationship that is not identifying has `dashed=1`.\""),
    area("e-same", "M2", "ER: the same file twice", "06 Command line: \"The result depends only on the source and the bundled fonts: the same source gives a byte-identical file.\""),
    area("m3-parse", "M3", "Refused: invalid source", "06 Command line: \"For a refused source it prints `{\"error\":{\"kind\",\"line\",\"message\"}}`, writes `<file>: line <n>: <message>` to standard error and exits 2.\", \"A refused source writes nothing.\"; Source: \"anything else with kind `parse`. Line numbers in errors count from 1 in the source as given.\"; Bad source: \"An error names the line of the first thing that is wrong.\""),
    area("m3-type", "M3", "Refused: another diagram type", "06 Source: \"Any other type upstream has is refused with kind `unsupported`\"; Command line: the refusal sentences as for invalid source"),
    area("m3-syntax", "M3", "Refused: syntax not built yet", "06 Source: \"Syntax of a built type that Diagrove does not handle yet is refused with `unsupported` and the line, never drawn wrongly. In this round that is: Markdown strings, the `@{ shape: ... }` form, ..., icons (`fa:`), and in sequence diagrams `create`, `destroy`, `link`, `links` and `properties`.\""),
    area("m3-large", "M3", "Bad source: 1 MB", "06 Bad source: \"No source makes the parser panic, loop or use memory out of proportion (a source of 1 MB is answered within 5 s).\""),
    area("m3-fragments", "M3", "Bad source: fragments", "06 Bad source: \"No source makes the parser panic, loop or use memory out of proportion\"; Command line: exit status 0 with the structure, or 2 with the error"),
    area("m3-generated", "M3", "Bad source: generated lines", "06 Bad source: \"No source makes the parser panic, loop or use memory out of proportion\"; Command line: exit status 0 with the structure, or 2 with the error"),
    area("m3-mutated", "M3", "Bad source: mutated sources", "06 Bad source: \"No source makes the parser panic, loop or use memory out of proportion\"; Command line: exit status 0 with the structure, or 2 with the error"),
    area("l-tree", "M4", "Live: the tree of generated elements", "06 Expansion, Tree: \"the generated elements that are at the top of the natural diagram are children of the block; the others keep their natural parents (a subgraph's nodes under its container). Geometry is relative to the parent as in any `.drawio` file. Generated children come before the block's ordinary children, in the natural diagram's order.\""),
    area("l-roles", "M4", "Live: roles", "06 Expansion, Roles: \"each generated element carries the property `mermaid` with its role, as in \"Roles\".\""),
    area("l-scale", "M4", "Live: one scale", "06 Expansion, Fit: \"the scale is `s = min(w / nw, h / nh)`, or 1 when any of the four is not positive. Each generated element's geometry (box, waypoints, free ends, label offsets) is its natural geometry scaled by `s`\""),
    area("l-centre", "M4", "Live: centred in the block's box", "06 Expansion, Fit: \"placed so that the scaled natural box is centred in the block's box\"; Natural diagram: \"Its natural box is the union of the `bounds` (09) of its generated elements.\""),
    area("l-font", "M4", "Live: font sizes", "06 Expansion, Fit: \"every generated element's `fontSize` is its natural font size times `s`.\""),
    area("l-lengths", "M4", "Live: style lengths", "06 Settled before integration (2026-12-26): \"besides `fontSize`, a generated element's `startSize`, `spacing`, `spacingTop`, `spacingBottom`, `spacingLeft` and `spacingRight` are multiplied by the block's scale `s` when its natural style has them; a key the natural style lacks is not added\""),
    area("l-unscaled", "M4", "Live: nothing else is scaled", "06 Expansion, Fit: \"Nothing else is scaled.\"; Settled before integration (2026-12-26): \"stroke widths and arrow sizes still do not scale\""),
    area("l-form", "M4", "Live: the file form", "06 File form: \"The file form is the expansion, with the source moved out of the label: the block's label is empty and it carries the attribute `mermaid-source` with the source, immediately after its `mermaid` attribute.\"; The block: \"Its label is the Mermaid source, always plain text whatever its style says.\", \"Elements a writer puts under it are ordinary children\""),
    area("l-ids", "M4", "Live: IDs are unique", "06 Expansion, IDs: \"unique in the page and the same for the same page; otherwise not fixed.\""),
    area("l-same", "M4", "Live: the same file twice", "06 Expansion: \"It depends only on the page and the bundled fonts.\"; IDs: \"the same for the same page\""),
    area("l-hidden", "M4", "Live: blocks that are not shown", "06 Expansion: \"A block that is not visible, or inside a collapsed container, expands as any other.\""),
    area("l-error", "M4", "Live: a refused source", "06 Expansion, Refused source: \"a source that `render` refuses ... gives one generated element of role `error`: a shape filling the block's box whose label is plain text and begins `line <n>: <message>` followed by a line break and the source's first 2,000 characters\""),
    area("l-limit", "M4", "Live: the 100,000 byte limit", "06 Expansion, Refused source: \"or that is longer than 100,000 bytes (refused with the kind `unsupported` and the message `source too long`)\", \"(for a source that is too long, line 1)\""),
    area("l-read", "M4", "Live: reading the file form", "06 File form, Reading: \"an element whose `mermaid` is `block` and that has a `mermaid-source` attribute becomes the block: its label is that attribute's value, the attribute is removed, and every descendant that carries a `mermaid` property is dropped with everything below it.\", \"A block without `mermaid-source` is already a block and is read as it is.\""),
    area("l-repoint", "M4", "Live: edges to dropped elements", "06 File form, Reading: \"An edge outside the block whose end was a dropped element is connected to the block instead.\""),
    area("l-not-kept", "M4", "Live: changes to generated shapes", "06 File form: \"Changes made to the generated shapes in another editor are not kept\""),
    area("l-roundtrip", "M4", "Live: round trips", "06 File form: \"So `import(export(d))` is `d`, and `export(import(f))` is `f` for a file Diagrove wrote.\""),
    area("l-block", "M4", "Live: mermaid --block", "06 File form: \"`diagrove mermaid <file> --block -o <out.drawio>` writes instead a page with a root, one layer and one live block at 0,0 with its natural size, the editor's style and the ID `block`.\", \"The first round's `diagrove mermaid <file> -o` is unchanged: its page holds the generated elements without a block.\""),
    area("l-ops", "M4", "Live: the ordinary operations", "06 The block: \"It is created, moved, resized, restyled, connected to and deleted with the ordinary operations, and its source is edited with `SetLabel` and `SpliceLabel`. No operation checks the source.\", \"A live block is a shape whose property `mermaid` is `block`.\", \"Edges connect to the block as to any shape.\""),
    area("l-detach-block", "M4", "Live: Detach, the block", "06 Detach: \"the block stays, with the same ID, geometry, style and edges, its label empty and its `mermaid` property removed\""),
    area("l-detach-children", "M4", "Live: Detach, the children", "06 Detach: \"its expansion's generated elements become real children of it, with the IDs, geometry, styles, labels and roles the expansion gives.\", \"the file differs from the block's file form only in the block's two attributes.\""),
    area("l-detach-refused", "M4", "Live: Detach refused", "06 Detach: \"is refused (`Invalid`) when the element is not a live block or its source is refused.\"; 03 `diagrove apply`: \"If an operation is refused, nothing is written, the `OpError` is printed on standard error as `error: operation <index> (<name>) refused: <message>` ... and the exit status is 2.\""),
    area("l-picture", "M4", "Live: pictures show the diagram", "06 Expansion: \"every picture of a page (editor, viewer, image export, the agent API's image routes) shows the diagram.\"; Detach: \"After a detach, exporting the page gives the same pictures as before it\"; The block: \"The block's own shape is drawn from its style as any shape is, without a label.\""),
    area("l-odd", "M4", "Live: odd files", "06 Expansion: \"Expansion never fails and never panics\"; Detach: \"refused (`Invalid`) when the element is not a live block or its source is refused\""),
    area("l-robust", "M4", "Live: bad sources in blocks", "06 Expansion: \"Expansion never fails and never panics\"; Refused source: \"gives one generated element of role `error`\""),
    area("l-time", "M4", "Live: a hundred large blocks", "06 Expansion: \"a page with 100 blocks of 100,000 bytes each expands within 30 s\""),
    area("x-classify", "M5", "Export: what is exported", "06 What is exported: \"A **label shape** is a shape whose parent is an edge. It is not a node\", \"A **group** is a shape, not a label shape, with at least one child that is a shape.\", \"A **node** is every other shape ... A shape whose only children are edges is a node. A live block is a node with no text\", \"Visibility, layers being hidden or locked, and collapsed state change nothing.\", \"the children of every layer are the top level, layers in document order\""),
    area("x-ids", "M5", "Export: IDs", "06 IDs: \"Nodes are named `n1`, `n2`, ... in document order, counting nodes only; groups `g1`, `g2`, ... in document order, counting groups only. The IDs of the file are not used.\""),
    area("x-form", "M5", "Export: the source", "06 The source: \"The first line is `flowchart TB`, always.\", \"Then the top level, depth first ... Each level inside a group is indented two more spaces; the top level has two.\", \"Then the exported edges, in document order, each on one line with two spaces of indentation, whatever their parent\", \"A page with no nodes, groups or edges gives the first line alone.\""),
    area("x-shapes", "M5", "Export: node shapes", "06 The source: \"Node shape, by the element's style, the first rule that matches\" and every row of its table"),
    area("x-links", "M5", "Export: links", "06 The source: \"The line is dotted when `dashed=1`, normal otherwise. Stroke width is not looked at.\", \"The mark at the end follows `endArrow` ... The mark at the start follows `startArrow` in the same way, except that no `startArrow` at all is no mark.\", \"An edge with a mark at its start and none at its end is written the other way round\", and every row of the table of links"),
    area("x-left-out", "M5", "Export: edges left out", "06 What is exported: \"An **edge** is exported when its source and its target each name a node or a group of the page. Any other edge (an end not attached, or attached to an edge or to a label shape) is left out.\""),
    area("x-edge-text", "M5", "Export: the text of an edge", "06 Text: \"The text of an edge is its own text followed by the texts of its label shapes in document order, the non-empty ones joined by a line break. An edge with no text has no label.\""),
    area("x-html", "M5", "Export: HTML labels", "06 Text: \"When its style has `html=1`: every `<br>` (also `<br/>`, `<br />`) is a line break; the end of a `div`, `p`, `li`, `tr` or `h1` to `h6` element is a line break; all other tags are removed, with the content of `style` and `script` elements; then the references ... are decoded. Otherwise the label is taken as it is.\""),
    area("x-space", "M5", "Export: whitespace, control characters, empty texts", "06 Text: \"Control characters other than the line break are removed (a tab is a space). Each line loses the spaces at its ends, runs of spaces inside it become one space, and empty lines are dropped.\", \"A node or group whose text is empty has its own new ID as its text\""),
    area("x-escape", "M5", "Export: escaped characters", "06 Text: \"A text is written between double quotes, with `#` as `#35;`, `\"` as `#34;`, `<` as `#60;`, `>` as `#62;`, `|` as `#124;`, `&` as `#38;`, a backtick as `#96;`, and a line break as `<br/>`. Nothing else is changed.\""),
    area("x-mixed", "M5", "Export: pages mixed from a seed", "06 \"Contract (M5, fourth round)\": What is exported, IDs, Text and The source, together"),
    area("x-stderr", "M5", "Export: standard error", "06 Command line: \"For each edge left out (below) it writes one line `left out edge <id>` to standard error, in document order, with the edge's ID in the file. Standard error has nothing else on success.\""),
    area("x-readback", "M5", "Export: read back by mermaid --structure", "06 What holds: \"`diagrove mermaid --structure` accepts every exported source, and reads from it: the nodes in the order of their lines with the IDs, texts (as labels, a line break as `\\n`) and shapes above; the edges in document order with their ends, line, marks, `length` 1 and label; the groups as `subgraphs` in the order of their lines, each with its text as title, its own nodes and the groups directly inside it.\""),
    area("x-upstream", "M5", "Export: read by upstream Mermaid", "06 What holds: \"Upstream Mermaid 13.0.0 parses every exported source to the same structure (the oracle of M1).\""),
    area("x-same", "M5", "Export: the same source twice", "06 Command line: \"The source depends only on the page: the same page gives the same bytes.\""),
    area("x-lines", "M5", "Export: lines", "06 Command line: \"It is UTF-8, its lines end with `\\n`, the last one too, and no line has trailing spaces.\"; The source: \"The first line is `flowchart TB`, always.\""),
    area("x-output", "M5", "Export: -o", "06 Command line: \"writes the source for page `n` of a `.drawio` file ... to the file given, or to standard output without `-o`, and exits 0.\""),
    area("x-command", "M5", "Export: pages and failures", "06 Command line: \"(pages count from 1; the default is 1)\", \"A file that cannot be read, or a page that does not exist: a message on standard error, exit status 1, nothing on standard output and no file written.\""),
    area("x-roundtrip", "M5", "Export: a flowchart drawn and exported again", "06 What holds: \"For a flowchart source S whose node shapes are among the ten above, whose links are normal or dotted and whose subgraphs each hold a node or a subgraph: exporting the page `diagrove mermaid S -o` writes gives a source with as many nodes, edges and subgraphs as S, the same labels and titles in the same containment, and edges joining the same labels with the same line and marks (an edge written the other way round counts as the same edge).\""),
    area("x-roundtrip-shapes", "M5", "Export: the shapes of a flowchart drawn and exported again", "06 Layout (first round): \"`diamond` is `rhombus`, `circle` `ellipse`, ... `round` `rounded=1`\" with the table \"Node shape, by the element's style\" of the fourth round: the ten shapes come back as they were"),
    area("x-roundtrip-detached", "M5", "Export: a detached block exported", "06 What holds: \"The same holds after a live block of S is detached.\""),
    area("x-robust", "M5", "Export: malformed files", "06 Command line: \"A file that cannot be read ...: a message on standard error, exit status 1, nothing on standard output\", else exit 0 with a source; 12-evals M5: malformed input never crashes or hangs the command"),
    area("x-huge", "M5", "Export: huge files", "12-evals M5: a huge input never crashes or hangs the command (answered within 30 s); 06 Command line: exit status 0 with the source, or 1 with a message"),
];

pub fn area_of(key: &str) -> &'static Area {
    AREAS
        .iter()
        .find(|a| a.key == key)
        .unwrap_or_else(|| panic!("no area {key}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail(String),
}

#[derive(Clone, Debug)]
pub struct CaseResult {
    pub area: &'static Area,
    /// The source the case is about.
    pub source: String,
    pub outcome: Outcome,
    /// The written file, when the case judged one.
    pub file: Option<PathBuf>,
    /// The picture in the report, relative to the output directory.
    pub picture: Option<String>,
}

impl CaseResult {
    pub fn name(&self) -> String {
        format!("{}/{}", self.area.key, self.source)
    }

    pub fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Fail(_))
    }
}

pub struct Options {
    pub corpus: PathBuf,
    pub driver: Driver,
    /// Where the written files and reports go.
    pub out: PathBuf,
    /// Cases whose name contains the text, or whose group or area is the text.
    pub only: Option<String>,
    /// Sources a seeded fault can show on.
    pub on: On,
    /// Stop when a case has failed (seeded runs in `cargo test`).
    pub stop_at_failure: bool,
    pub jobs: usize,
}

/// Whether a case is of the third round: about a class, state or ER diagram. The
/// areas of the three types are; in the areas shared with the first two rounds
/// (refusals, bad source, live blocks) the source's name says so: `cl-`, `st-`,
/// `er-` (corpus sources, after `no-` or `un-` when refused), `class-`, `state-`,
/// `er-`, `third-` (bad sources), `lv-class-` and the like (live sources), each also
/// after the word a live case puts before a bad source (`fragments-`, `mutated-`).
pub fn third(area: &Area, source: &str) -> bool {
    if area.group == "M5" {
        return false;
    }
    if matches!(area.key, "m1-class" | "m1-state" | "m1-er")
        || ["c-", "t-", "e-"].iter().any(|p| area.key.starts_with(p))
    {
        return true;
    }
    let mut s = source;
    for word in ["fragments-", "large-", "generated-", "mutated-"] {
        s = s.strip_prefix(word).unwrap_or(s);
    }
    // A fragment of the first round, about a flowchart's `class` statement.
    if s == "class-of-nothing" {
        return false;
    }
    if let Some(live) = s.strip_prefix("lv-").or_else(|| s.strip_prefix("lr-")) {
        return ["class-", "state-", "er-"]
            .iter()
            .any(|p| live.starts_with(p));
    }
    let s = s
        .strip_prefix("no-")
        .or_else(|| s.strip_prefix("un-"))
        .unwrap_or(s);
    ["cl-", "st-", "er-", "class-", "state-", "third-"]
        .iter()
        .any(|p| s.starts_with(p))
}

impl Options {
    fn wants(&self, area: &Area, source: &str) -> bool {
        match &self.only {
            None => true,
            Some(t) if t == "third" => third(area, source),
            Some(t) if t == "earlier" => area.group != "M5" && !third(area, source),
            Some(t) => {
                area.group == t
                    || area.key == t
                    || format!("{}/{source}", area.key).contains(t.as_str())
            }
        }
    }
}

enum Unit<'a> {
    Accepted(&'a Accepted),
    Refused(&'a crate::corpus::Refused),
    Robust(robust::Robust),
    Live(usize, live::Unit),
}

fn refusal_area(r: &crate::corpus::Refused) -> &'static Area {
    area_of(match r.expect.kind {
        ErrorKind::Parse => "m3-parse",
        ErrorKind::Unsupported if r.name.starts_with("un-type-") => "m3-type",
        ErrorKind::Unsupported => "m3-syntax",
    })
}

/// The areas of M2 that say something about a source, from the structure upstream
/// gives it.
fn layout_areas(a: &Accepted) -> Vec<&'static Area> {
    let keys: Vec<String> = match &a.structure {
        Diagram::Flowchart(f) => flow::applicable(f).into_iter().map(str::to_owned).collect(),
        Diagram::Sequence(s) => seq::applicable(s).into_iter().map(str::to_owned).collect(),
        third => third::applicable(third),
    };
    AREAS
        .iter()
        .filter(|x| keys.iter().any(|k| k == x.key))
        .collect()
}

fn m1_area(a: &Accepted) -> &'static Area {
    area_of(match a.kind {
        Kind::Flowchart => "m1-flowchart",
        Kind::Sequence => "m1-sequence",
        Kind::Class => "m1-class",
        Kind::State => "m1-state",
        Kind::Er => "m1-er",
    })
}

/// The units of M4 (live blocks) and of M5 (export): pages the judge writes itself.
fn staged(corpus: &Corpus) -> Vec<live::Unit> {
    let mut units = live::units(corpus);
    units.extend(export::units(corpus));
    units
}

/// Every case as (area, source), in the order they run.
pub fn cases(corpus: &Corpus) -> Vec<(&'static Area, String)> {
    let mut out = Vec::new();
    for a in &corpus.accepted {
        out.push((m1_area(a), a.name.clone()));
        out.extend(layout_areas(a).into_iter().map(|x| (x, a.name.clone())));
    }
    for r in &corpus.refused {
        out.push((refusal_area(r), r.name.clone()));
    }
    for r in robust::cases(corpus) {
        out.push((area_of(r.area), r.name));
    }
    for u in staged(corpus) {
        out.extend(u.cases.into_iter().map(|(a, name)| (area_of(a), name)));
    }
    out
}

pub struct Run {
    pub results: Vec<CaseResult>,
    /// False when the run stopped at its first failure.
    pub complete: bool,
}

pub fn run(opts: &Options) -> Result<Run, String> {
    let corpus = Corpus::load(&opts.corpus)?;
    let work = opts.out.join("work");
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    // A refused source is of the type its name gives (`no-fc-`, `un-cl-`); the others
    // (another type, no type at all) are of none.
    let of = |name: &str, kind: Kind| name.contains(kind.mark());
    let third = |name: &str| {
        [Kind::Class, Kind::State, Kind::Er]
            .iter()
            .any(|k| of(name, *k))
    };
    let mut units: Vec<Unit> = Vec::new();
    for a in &corpus.accepted {
        let fits = match opts.on {
            On::Any => true,
            On::Flowchart => a.kind == Kind::Flowchart,
            On::Sequence => a.kind == Kind::Sequence,
            On::Class => a.kind == Kind::Class,
            On::State => a.kind == Kind::State,
            On::Er => a.kind == Kind::Er,
            On::Third => matches!(a.kind, Kind::Class | Kind::State | Kind::Er),
            On::Live(_) => false,
        };
        if fits {
            units.push(Unit::Accepted(a));
        }
    }
    for r in &corpus.refused {
        let fits = match opts.on {
            On::Any => true,
            On::Flowchart => !of(&r.name, Kind::Sequence) && !third(&r.name),
            On::Sequence => !of(&r.name, Kind::Flowchart) && !third(&r.name),
            On::Class => of(&r.name, Kind::Class),
            On::State => of(&r.name, Kind::State),
            On::Er => of(&r.name, Kind::Er),
            On::Third => third(&r.name),
            On::Live(_) => false,
        };
        if fits {
            units.push(Unit::Refused(r));
        }
    }
    let robust_fits = |r: &robust::Robust| match opts.on {
        On::Any => true,
        On::Live(_) => false,
        On::Flowchart | On::Sequence => !r.third,
        On::Class | On::State | On::Er | On::Third => r.third,
    };
    units.extend(
        robust::cases(&corpus)
            .into_iter()
            .filter(robust_fits)
            .map(Unit::Robust),
    );
    for (i, u) in staged(&corpus).into_iter().enumerate() {
        let fits = match opts.on {
            On::Live(key) => u.cases.iter().any(|(a, _)| *a == key),
            _ => true,
        };
        if fits {
            units.push(Unit::Live(i, u));
        }
    }

    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let done: Mutex<Vec<(usize, Vec<CaseResult>)>> = Mutex::new(Vec::new());
    let failure: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..opts.jobs.max(1) {
            scope.spawn(|| {
                let fonts = Fonts::bundled();
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(unit) = units.get(i) else { return };
                    match run_unit(opts, unit, &work, &fonts) {
                        Ok(results) => {
                            if opts.stop_at_failure && results.iter().any(CaseResult::failed) {
                                stop.store(true, Ordering::Relaxed);
                            }
                            if let Ok(mut d) = done.lock() {
                                d.push((i, results));
                            }
                        }
                        Err(e) => {
                            stop.store(true, Ordering::Relaxed);
                            if let Ok(mut f) = failure.lock() {
                                f.get_or_insert(e);
                            }
                            return;
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().ok().flatten() {
        return Err(e);
    }
    let mut done = done.into_inner().unwrap_or_default();
    done.sort_by_key(|(i, _)| *i);
    Ok(Run {
        complete: !stop.load(Ordering::Relaxed),
        results: done.into_iter().flat_map(|(_, r)| r).collect(),
    })
}

/// Runs the cases of one source. `Err` is a failure of the judge itself (the binary
/// cannot be run, a file cannot be written), not of a case.
fn run_unit(
    opts: &Options,
    unit: &Unit,
    work: &std::path::Path,
    fonts: &Fonts,
) -> Result<Vec<CaseResult>, String> {
    let result = |area: &'static Area,
                  source: &str,
                  r: Result<(), String>,
                  file: Option<PathBuf>| CaseResult {
        area,
        source: source.to_owned(),
        outcome: match r {
            Ok(()) => Outcome::Pass,
            Err(e) => Outcome::Fail(e),
        },
        file,
        picture: None,
    };
    match unit {
        Unit::Accepted(a) => {
            let mut out = Vec::new();
            let m1 = m1_area(a);
            if opts.wants(m1, &a.name) {
                let ran = opts.driver.mermaid(&a.path, true, None, m3::LIMIT)?;
                out.push(result(m1, &a.name, m1::check(&a.expected, &ran), None));
            }
            let areas: Vec<&'static Area> = layout_areas(a)
                .into_iter()
                .filter(|x| opts.wants(x, &a.name))
                .collect();
            if areas.is_empty() {
                return Ok(out);
            }
            let file = work.join(format!("{}.drawio", a.name));
            let again = work.join(format!("{}.again.drawio", a.name));
            let _ = std::fs::remove_file(&file);
            let _ = std::fs::remove_file(&again);
            // The file is judged against the structure the same run printed: M1 holds
            // that structure to upstream's, M2 holds the file to the structure.
            let drawn = (|| {
                let ran = opts.driver.mermaid(&a.path, true, Some(&file), m3::LIMIT)?;
                if ran.timed_out || ran.status != Some(0) {
                    return Ok(Err(format!("--structure -o: {}", ran.describe())));
                }
                let structure: Diagram = match serde_json::from_slice(&ran.stdout) {
                    Ok(s) => s,
                    Err(e) => return Ok(Err(format!("standard output is not a structure: {e}"))),
                };
                let bytes = match std::fs::read(&file) {
                    Ok(b) => b,
                    Err(_) => return Ok(Err("-o wrote no file".to_owned())),
                };
                Ok::<_, String>(Drawn::read(&bytes).map(|d| (structure, d, bytes)))
            })()?;
            let same = (|| {
                let ran = opts
                    .driver
                    .mermaid(&a.path, false, Some(&again), m3::LIMIT)?;
                if ran.timed_out || ran.status != Some(0) {
                    return Ok(Err(format!("the second run: {}", ran.describe())));
                }
                Ok::<_, String>(
                    std::fs::read(&again).map_err(|_| "the second run wrote no file".to_owned()),
                )
            })()?;
            for x in areas {
                let r = match &drawn {
                    Err(e) => Err(e.clone()),
                    Ok((structure, d, bytes)) => {
                        if x.key.ends_with("-same") {
                            match &same {
                                Err(e) => Err(e.clone()),
                                Ok(second) if second == bytes => Ok(()),
                                Ok(second) => Err(format!(
                                    "the second run wrote a different file ({} and {} bytes; the first difference is at byte {})",
                                    bytes.len(),
                                    second.len(),
                                    bytes.iter().zip(second).position(|(p, q)| p != q).unwrap_or(bytes.len().min(second.len()))
                                )),
                            }
                        } else {
                            match structure {
                                Diagram::Flowchart(f) if a.kind == Kind::Flowchart => {
                                    flow::check(x.key, f, d, fonts)
                                }
                                Diagram::Sequence(s) if a.kind == Kind::Sequence => {
                                    seq::check(x.key, s, d)
                                }
                                Diagram::Class(_) if a.kind == Kind::Class => {
                                    third::check(x.key, structure, d, fonts)
                                }
                                Diagram::State(_) if a.kind == Kind::State => {
                                    third::check(x.key, structure, d, fonts)
                                }
                                Diagram::Er(_) if a.kind == Kind::Er => {
                                    third::check(x.key, structure, d, fonts)
                                }
                                _ => Err("the structure is of another diagram type".to_owned()),
                            }
                        }
                    }
                };
                out.push(result(x, &a.name, r, Some(file.clone())));
            }
            let _ = std::fs::remove_file(&again);
            Ok(out)
        }
        Unit::Refused(r) => {
            let x = refusal_area(r);
            if !opts.wants(x, &r.name) {
                return Ok(Vec::new());
            }
            // A failure to run the binary at all is the judge's, not the case's.
            let checked = m3::refused(&opts.driver, r, work);
            if let Err(e) = &checked {
                if e.starts_with("cannot run ") {
                    return Err(e.clone());
                }
            }
            Ok(vec![result(x, &r.name, checked, None)])
        }
        Unit::Robust(r) => {
            let x = area_of(r.area);
            if !opts.wants(x, &r.name) {
                return Ok(Vec::new());
            }
            let mut verdict = Ok(());
            for (k, (label, text)) in (r.make)().into_iter().enumerate() {
                let stem = format!("{}-{}-{k}", r.area, r.name);
                let one = m3::answered(&opts.driver, &label, &text, r.write, work, &stem);
                if let Err(e) = one {
                    if e.contains("cannot run ") {
                        return Err(e);
                    }
                    verdict = Err(e);
                    break;
                }
            }
            Ok(vec![result(x, &r.name, verdict, None)])
        }
        Unit::Live(index, u) => {
            let wanted: Vec<bool> = u
                .cases
                .iter()
                .map(|(a, name)| opts.wants(area_of(a), name))
                .collect();
            if !wanted.contains(&true) {
                return Ok(Vec::new());
            }
            let stem: String = u.cases[0]
                .1
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let dir = work.join("live").join(format!("{index}-{stem}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let verdicts = (u.run)(&live::Ctx {
                driver: &opts.driver,
                dir: dir.clone(),
            });
            if let Some(e) = verdicts
                .iter()
                .filter_map(|v| v.as_ref().err())
                .find(|e| e.contains("cannot run"))
            {
                return Err(e.clone());
            }
            // What a case wrote is kept only when one of the unit's cases failed.
            if verdicts.iter().all(Result::is_ok) {
                let _ = std::fs::remove_dir_all(&dir);
            }
            Ok(u.cases
                .iter()
                .zip(verdicts)
                .zip(wanted)
                .filter(|(_, w)| *w)
                .map(|(((a, name), v), _)| result(area_of(a), name, v, None))
                .collect())
        }
    }
}
