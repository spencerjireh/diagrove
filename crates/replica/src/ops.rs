//! The operation set (docs/specs/03-document-model.md, "Operations"). Every edit to
//! a document is one of these values handed to [`crate::Replica::apply`].

use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, Geometry, PageSettings, Passthrough};

/// The stable handle of a page. Equal to the page's `id` for imported pages with a
/// usable ID; page positions shift when someone reorders pages, keys do not.
pub type PageKey = String;

/// Where an element goes among the children of its parent.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Place {
    /// In front of every sibling.
    #[default]
    Top,
    /// Behind every sibling.
    Bottom,
    /// Directly in front of the named sibling.
    Above(String),
    /// Directly behind the named sibling.
    Below(String),
}

/// Which end of an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum End {
    Source,
    Target,
}

/// A value for one style key.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum StyleValue {
    /// `key=value`.
    Value(String),
    /// The bare token `key`, such as `ellipse` or `text`.
    Token,
    /// Neither the pair nor the token.
    Unset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum Flag {
    Visible,
    Connectable,
    Collapsed,
}

/// Everything about a new element except where it goes.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct ElementInit {
    pub kind: ElementKind,
    #[cfg_attr(feature = "serde", serde(default))]
    pub label: String,
    /// A style string, as in a `.drawio` file.
    #[cfg_attr(feature = "serde", serde(default))]
    pub style: String,
    #[cfg_attr(feature = "serde", serde(default))]
    pub geometry: Option<Geometry>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub source: Option<String>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub target: Option<String>,
    #[cfg_attr(feature = "serde", serde(default = "yes"))]
    pub visible: bool,
    #[cfg_attr(feature = "serde", serde(default = "yes"))]
    pub connectable: bool,
    #[cfg_attr(feature = "serde", serde(default))]
    pub collapsed: bool,
    /// Custom properties, in order.
    #[cfg_attr(feature = "serde", serde(default))]
    pub properties: Vec<(String, String)>,
    #[cfg_attr(feature = "serde", serde(default))]
    pub passthrough: Passthrough,
}

/// The default of `visible` and `connectable` when the JSON form leaves them out.
#[cfg(feature = "serde")]
fn yes() -> bool {
    true
}

impl ElementInit {
    pub fn shape(style: &str, label: &str, rect: Rect) -> Self {
        Self {
            kind: ElementKind::Shape,
            label: label.to_owned(),
            style: style.to_owned(),
            geometry: Some(Geometry {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: rect.height,
                ..Geometry::default()
            }),
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            properties: Vec::new(),
            passthrough: Vec::new(),
        }
    }

    pub fn edge(style: &str, source: Option<&str>, target: Option<&str>) -> Self {
        Self {
            kind: ElementKind::Edge,
            geometry: Some(Geometry {
                relative: true,
                ..Geometry::default()
            }),
            source: source.map(str::to_owned),
            target: target.map(str::to_owned),
            ..Self::shape(style, "", Rect::default())
        }
    }
}

/// One edit. Element operations name the page by key and the element by ID.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub enum Op {
    /// Adds an element under `parent`. With `id: None` a fresh ID is generated; the
    /// `ElementAdded` change carries it.
    CreateElement {
        page: PageKey,
        id: Option<String>,
        parent: String,
        #[cfg_attr(feature = "serde", serde(default))]
        place: Place,
        init: Box<ElementInit>,
    },
    /// Deletes elements with everything below them. Edges attached to a deleted
    /// element (or to anything below it) are deleted too when `include_edges` is
    /// set; otherwise they stay and that end becomes a free point where the
    /// element's centre was. Layers are removed with `RemoveLayer`.
    DeleteElements {
        page: PageKey,
        ids: Vec<String>,
        include_edges: bool,
    },
    /// Sets `x`, `y`.
    Move {
        page: PageKey,
        id: String,
        to: Point,
    },
    /// Sets position and size.
    Resize {
        page: PageKey,
        id: String,
        to: Rect,
    },
    /// Sets the rotation in degrees (the `rotation` style key).
    Rotate {
        page: PageKey,
        id: String,
        degrees: f64,
    },
    /// Sets or clears the geometry offset (label and relative-child placement).
    SetOffset {
        page: PageKey,
        id: String,
        offset: Option<Point>,
    },
    SetStyle {
        page: PageKey,
        id: String,
        key: String,
        value: StyleValue,
    },
    /// Replaces the whole style string, discarding per-key edits.
    ReplaceStyle {
        page: PageKey,
        id: String,
        style: String,
    },
    /// Replaces the label. Stored as the smallest text edit that gets there, so it
    /// merges with concurrent typing.
    SetLabel {
        page: PageKey,
        id: String,
        text: String,
    },
    /// Replaces `delete` characters at character index `at` with `insert`.
    SpliceLabel {
        page: PageKey,
        id: String,
        at: usize,
        delete: usize,
        insert: String,
    },
    /// Moves an element (with everything below it) under another parent. With
    /// `keep_position` its geometry is shifted so it stays where it was on the page.
    Reparent {
        page: PageKey,
        id: String,
        parent: String,
        #[cfg_attr(feature = "serde", serde(default))]
        place: Place,
        keep_position: bool,
    },
    /// Changes z-order among siblings.
    Reorder {
        page: PageKey,
        id: String,
        #[cfg_attr(feature = "serde", serde(default))]
        place: Place,
    },
    /// Connects (`terminal: Some`) or disconnects (`None`) one end of an edge.
    /// `point`, when given, also sets that end's free point.
    SetTerminal {
        page: PageKey,
        edge: String,
        end: End,
        terminal: Option<String>,
        point: Option<Point>,
    },
    SetWaypoints {
        page: PageKey,
        edge: String,
        points: Vec<Point>,
    },
    /// Puts sibling elements into a new group sized to their bounds.
    Group {
        page: PageKey,
        ids: Vec<String>,
        group_id: Option<String>,
        /// Style of the group element; draw.io uses `group`.
        style: String,
    },
    /// Moves a group's children to its parent and deletes the group.
    Ungroup {
        page: PageKey,
        id: String,
    },
    /// Turns a live Mermaid block (docs/specs/06-mermaid.md, "Detach") into ordinary
    /// elements: the block stays, its label empty and its `mermaid` property removed,
    /// and the generated elements of its expansion become real children of it.
    /// Refused (`Invalid`) when the element is not a live block or its source is
    /// refused.
    Detach {
        page: PageKey,
        id: String,
    },
    SetFlag {
        page: PageKey,
        id: String,
        flag: Flag,
        value: bool,
    },
    /// Sets (`Some`) or removes (`None`) a custom property.
    SetProperty {
        page: PageKey,
        id: String,
        key: String,
        value: Option<String>,
    },
    /// Adds a layer in front of the others. Rename a layer with `SetLabel`, reorder
    /// it with `Reorder`, hide it with `SetFlag`.
    AddLayer {
        page: PageKey,
        id: Option<String>,
        name: String,
    },
    /// Deletes a layer and its contents. The last layer cannot be removed.
    RemoveLayer {
        page: PageKey,
        id: String,
    },
    /// Adds a page with a root and one layer at position `index` (clamped).
    AddPage {
        key: Option<PageKey>,
        name: String,
        index: usize,
    },
    /// Removes a page. The last page cannot be removed.
    RemovePage {
        page: PageKey,
    },
    RenamePage {
        page: PageKey,
        name: String,
    },
    /// Moves a page to position `index` (clamped) among the pages.
    MovePage {
        page: PageKey,
        index: usize,
    },
    SetPageSettings {
        page: PageKey,
        settings: PageSettings,
    },
}

/// Why an operation was refused. A refused operation changes nothing.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum OpError {
    #[error("no page {0:?}")]
    NoPage(PageKey),
    #[error("page {0:?} already exists")]
    PageExists(PageKey),
    #[error("no element {0:?}")]
    NoElement(String),
    #[error("element {0:?} already exists")]
    ElementExists(String),
    #[error("{id:?} is {found:?}; the operation needs {expected}")]
    WrongKind {
        id: String,
        found: ElementKind,
        expected: &'static str,
    },
    #[error("moving {id:?} under {parent:?} would make it its own ancestor")]
    Cycle { id: String, parent: String },
    #[error("{id:?} cannot be placed under {parent:?}: {reason}")]
    BadParent {
        id: String,
        parent: String,
        reason: &'static str,
    },
    #[error("{sibling:?} is not a sibling under {parent:?}")]
    NotASibling { sibling: String, parent: String },
    #[error("an edge cannot be connected to {0:?}")]
    BadTerminal(String),
    #[error("the root element cannot be changed this way")]
    Root,
    #[error("{0:?} is a layer; use RemoveLayer")]
    IsLayer(String),
    #[error("{0:?} is not a layer")]
    NotALayer(String),
    #[error("the last layer cannot be removed")]
    LastLayer,
    #[error("the last page cannot be removed")]
    LastPage,
    #[error("invalid value: {0}")]
    Invalid(&'static str),
    #[error("the elements to group must share one parent")]
    MixedParents,
    #[error("nothing to group: no element with a size")]
    NothingToGroup,
    #[error("the document was written by a newer version (schema {found})")]
    SchemaTooNew { found: i64 },
    #[error("storage error: {0}")]
    Storage(String),
}

impl From<loro::LoroError> for OpError {
    fn from(e: loro::LoroError) -> Self {
        OpError::Storage(e.to_string())
    }
}

/// What changed, precisely enough to repaint only that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    ElementAdded {
        page: PageKey,
        id: String,
    },
    ElementRemoved {
        page: PageKey,
        id: String,
    },
    ElementChanged {
        page: PageKey,
        id: String,
        fields: Fields,
    },
    PageAdded {
        page: PageKey,
    },
    PageRemoved {
        page: PageKey,
    },
    /// Name, settings or passthrough of the page.
    PageChanged {
        page: PageKey,
    },
    /// The page was rebuilt from storage; treat every element as changed.
    PageReloaded {
        page: PageKey,
    },
    PagesReordered,
    /// Document-level passthrough.
    DocumentChanged,
}

/// The parts of an element that changed: a set of the constants below.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct Fields(pub u16);

impl Fields {
    pub const GEOMETRY: Fields = Fields(1);
    pub const STYLE: Fields = Fields(1 << 1);
    pub const LABEL: Fields = Fields(1 << 2);
    pub const PARENT: Fields = Fields(1 << 3);
    /// Position in z-order.
    pub const ORDER: Fields = Fields(1 << 4);
    pub const TERMINALS: Fields = Fields(1 << 5);
    pub const PROPERTIES: Fields = Fields(1 << 6);
    /// Visible, connectable, collapsed.
    pub const FLAGS: Fields = Fields(1 << 7);
    pub const PASSTHROUGH: Fields = Fields(1 << 8);

    pub fn contains(self, other: Fields) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for Fields {
    type Output = Fields;
    fn bitor(self, rhs: Fields) -> Fields {
        Fields(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for Fields {
    fn bitor_assign(&mut self, rhs: Fields) {
        self.0 |= rhs.0;
    }
}

impl std::fmt::Debug for Fields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const NAMES: [&str; 9] = [
            "geometry",
            "style",
            "label",
            "parent",
            "order",
            "terminals",
            "properties",
            "flags",
            "passthrough",
        ];
        let names: Vec<&str> = NAMES
            .iter()
            .enumerate()
            .filter(|(i, _)| self.0 & (1 << i) != 0)
            .map(|(_, n)| *n)
            .collect();
        write!(f, "Fields({})", names.join("|"))
    }
}
