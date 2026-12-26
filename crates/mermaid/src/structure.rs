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
    Class(Class),
    State(State),
    Er(Er),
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

/// A class diagram (06, "Structure: class diagram").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Class {
    pub direction: Direction,
    /// In order of first appearance.
    pub classes: Vec<ClassBox>,
    /// In source order.
    pub relations: Vec<Relation>,
    /// In the order of their `namespace` keywords.
    pub namespaces: Vec<Namespace>,
    /// In source order.
    pub notes: Vec<ClassNote>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassBox {
    /// The name without its generic part.
    pub id: String,
    /// The bracketed text, else the name with `~T~` written `<T>`.
    pub label: String,
    /// The texts of `<<...>>`, in order.
    pub annotations: Vec<String>,
    /// In source order.
    pub members: Vec<Member>,
    pub namespace: Option<String>,
    /// CSS class names in the order they were given.
    pub classes: Vec<String>,
    pub style: Styles,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub kind: MemberKind,
    /// `+`, `-`, `#` or `~`.
    pub visibility: Option<String>,
    /// Without the visibility and the classifier, generics as `<T>`.
    pub text: String,
    pub classifier: Option<Classifier>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemberKind {
    Attribute,
    Method,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Classifier {
    /// A trailing `*`.
    Abstract,
    /// A trailing `$`.
    Static,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relation {
    pub from: String,
    pub to: String,
    pub line: RelationLine,
    pub from_end: RelationEnd,
    pub to_end: RelationEnd,
    pub from_cardinality: Option<String>,
    pub to_cardinality: Option<String>,
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationLine {
    /// `--`
    Solid,
    /// `..`
    Dotted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RelationEnd {
    None,
    /// `<|` or `|>`
    Extension,
    /// `*`
    Composition,
    /// `o`
    Aggregation,
    /// `<` or `>`
    Dependency,
    /// `()`
    Lollipop,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Namespace {
    pub id: String,
    /// The classes declared in it, in order.
    pub classes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassNote {
    /// The class of `note for Name "text"`.
    #[serde(rename = "for")]
    pub for_class: Option<String>,
    pub text: String,
}

/// A state diagram (06, "Structure: state diagram").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub direction: Direction,
    /// In order of first appearance.
    pub states: Vec<StateNode>,
    /// In source order through the bodies.
    pub transitions: Vec<Transition>,
    /// In source order.
    pub notes: Vec<StateNote>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateNode {
    /// `root_start`, `root_end`, `<composite>_start` and `<composite>_end` for `[*]`.
    pub id: String,
    /// The `state "Text" as Name` text, else the only description, else the id;
    /// empty for a start and an end.
    pub label: String,
    /// The description lines that are not the label, in order.
    pub descriptions: Vec<String>,
    pub kind: StateKind,
    /// The composite in whose body the state first appears.
    pub parent: Option<String>,
    pub classes: Vec<String>,
    pub style: Styles,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateKind {
    State,
    Start,
    End,
    Choice,
    Fork,
    Join,
    Composite,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateNote {
    pub state: String,
    pub placement: StateNotePlacement,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateNotePlacement {
    Left,
    Right,
}

/// An ER diagram (06, "Structure: ER diagram").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Er {
    pub direction: Direction,
    /// In order of first appearance.
    pub entities: Vec<Entity>,
    /// In source order.
    pub relationships: Vec<Relationship>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: String,
    /// The bracketed text, else the id.
    pub label: String,
    /// In source order.
    pub attributes: Vec<Attribute>,
    pub classes: Vec<String>,
    pub style: Styles,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attribute {
    #[serde(rename = "type")]
    pub ty: String,
    pub name: String,
    /// `PK`, `FK`, `UK`, in the order written.
    pub keys: Vec<String>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Relationship {
    pub from: String,
    pub to: String,
    /// The mark beside `from`.
    pub from_cardinality: Cardinality,
    pub to_cardinality: Cardinality,
    /// `--` is identifying, `..` is not.
    pub identifying: bool,
    pub label: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cardinality {
    ExactlyOne,
    ZeroOrOne,
    OneOrMore,
    ZeroOrMore,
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
