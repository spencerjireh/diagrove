//! The structure of a diagram: what the source says, before any layout. Its JSON form
//! is fixed by docs/specs/06-mermaid.md ("Structure") and is what the evals compare
//! with upstream Mermaid, so a change here is a change to that contract.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Resolved CSS-like properties (`fill`, `stroke`, `stroke-width`, `color`,
/// `stroke-dasharray`, ...), by name.
pub type Styles = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Diagram {
    Flowchart(Flowchart),
    Sequence(Sequence),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    TB,
    BT,
    LR,
    RL,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flowchart {
    pub direction: Direction,
    /// In order of first appearance.
    pub nodes: Vec<Node>,
    /// In source order; a chain or an `&` list is one edge per pair.
    pub edges: Vec<Edge>,
    /// In the order of their `subgraph` keywords.
    pub subgraphs: Vec<Subgraph>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    /// The text shown: the id when the node has no text of its own.
    pub label: String,
    pub shape: NodeShape,
    /// Class names in the order they were given.
    pub classes: Vec<String>,
    /// `classDef default`, then the node's classes in order, then `style`.
    pub style: Styles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeShape {
    /// `a` and `a[text]`
    Rect,
    /// `a(text)`
    Round,
    /// `a([text])`
    Stadium,
    /// `a[[text]]`
    Subroutine,
    /// `a[(text)]`
    Cylinder,
    /// `a((text))`
    Circle,
    /// `a(((text)))`
    DoubleCircle,
    /// `a>text]`
    Asymmetric,
    /// `a{text}`
    Diamond,
    /// `a{{text}}`
    Hexagon,
    /// `a[/text/]`
    LeanRight,
    /// `a[\text\]`
    LeanLeft,
    /// `a[/text\]`
    Trapezoid,
    /// `a[\text/]`
    InvTrapezoid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    /// A node id or a subgraph id.
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub line: EdgeLine,
    pub start: EdgeEnd,
    pub end: EdgeEnd,
    /// 1 for the shortest form of the link (`-->`, `---`, `-.->`, `==>`), one more
    /// for each extra `-`, `.` or `=`.
    pub length: u32,
    /// `linkStyle default`, then `linkStyle <index>`.
    pub style: Styles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeLine {
    Normal,
    Thick,
    Dotted,
    /// `~~~`
    Invisible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeEnd {
    None,
    Arrow,
    Circle,
    Cross,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subgraph {
    pub id: String,
    pub title: String,
    pub direction: Option<Direction>,
    /// The nodes directly inside, in order of appearance there.
    pub nodes: Vec<String>,
    /// The subgraphs directly inside, in order.
    pub subgraphs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    /// In order of declaration or first mention.
    pub participants: Vec<Participant>,
    pub boxes: Vec<ParticipantBox>,
    pub autonumber: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Participant {
    pub id: String,
    /// The alias after `as`, else the id.
    pub label: String,
    pub kind: ParticipantKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParticipantKind {
    Participant,
    Actor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParticipantBox {
    pub label: Option<String>,
    pub color: Option<String>,
    pub participants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Item {
    Message(Message),
    Note(Note),
    /// `activate X`
    Activate(String),
    /// `deactivate X`
    Deactivate(String),
    Block(Block),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub from: String,
    pub to: String,
    pub text: String,
    pub line: MessageLine,
    pub head: MessageHead,
    /// `+` before the receiver: it is activated by this message.
    pub activate: bool,
    /// `-` before the receiver: the sender is deactivated by this message.
    pub deactivate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageLine {
    Solid,
    Dotted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageHead {
    /// `->` and `-->`
    None,
    /// `->>` and `-->>`
    Arrow,
    /// `-x` and `--x`
    Cross,
    /// `-)` and `--)`
    Open,
    /// `<<->>` and `<<-->>`
    Both,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub placement: NotePlacement,
    /// One participant, or two for `over A,B`.
    pub participants: Vec<String>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotePlacement {
    Left,
    Right,
    Over,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub kind: BlockKind,
    /// One section, or one per `else`, `and` or `option` after the first.
    pub sections: Vec<Section>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockKind {
    Loop,
    Alt,
    Opt,
    Par,
    Critical,
    Break,
    /// `rect <colour>`: the section's label is the colour.
    Rect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// The text after the keyword; empty without one.
    pub label: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorKind {
    /// The source is not valid for its diagram type.
    Parse,
    /// A diagram type or a piece of syntax that upstream has and Diagrove does not
    /// build yet.
    Unsupported,
}

/// A source that cannot be drawn. `line` counts from 1 in the source as given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Error {
    pub kind: ErrorKind,
    pub line: usize,
    pub message: String,
}

impl Error {
    pub fn parse(line: usize, message: impl Into<String>) -> Self {
        Error {
            kind: ErrorKind::Parse,
            line,
            message: message.into(),
        }
    }

    pub fn unsupported(line: usize, message: impl Into<String>) -> Self {
        Error {
            kind: ErrorKind::Unsupported,
            line,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}
