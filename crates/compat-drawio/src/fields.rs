//! The only place the importer and exporter touch `diagrove_model` types.
//!
//! Import builds the plain structs below and converts them with `into_model`; export
//! starts from `from_model`. What is read from the model is exactly:
//!
//! - `Document`: `pages`, `passthrough`.
//! - `Page`: `id`, `name`, `settings` (all six fields), `passthrough`, `elements()`.
//! - `Element`: every public field.
//!
//! Passthrough entries whose key starts with `#` hold source text kept for a lossless
//! export (an XML attribute name cannot start with `#`, so they never collide with
//! attributes of the file). All other entries are XML attributes the editor does not
//! interpret.

use diagrove_geom::{Point, Rect};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page, PageSettings};
use diagrove_style::Style;

pub type Attrs = Vec<(String, String)>;

/// Source text kept alongside the interpreted data, by key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source(Vec<(&'static str, String)>);

/// Every source key. A passthrough key outside this list is not ours.
const KEYS: &[&str] = &[
    "#bare",
    "#prolog",
    "#open",
    "#close",
    "#tail",
    "#epilog",
    "#lead",
    "#compressed",
    "#empty",
    "#packed-pre",
    "#packed-post",
    "#model-pre",
    "#model-open",
    "#model-close",
    "#model-post",
    "#root-pre",
    "#root-open",
    "#root-close",
    "#root-tail",
    "#model-tail",
    "#raw",
    "#wrapper",
];

impl Source {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Text for `key`, empty when absent.
    pub fn text(&self, key: &str) -> &str {
        self.get(key).unwrap_or_default()
    }

    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn set(&mut self, key: &'static str, value: impl Into<String>) {
        debug_assert!(KEYS.contains(&key));
        self.0.push((key, value.into()));
    }

    /// Stores `value` unless it is empty.
    pub fn set_nonempty(&mut self, key: &'static str, value: impl Into<String>) {
        let value = value.into();
        if !value.is_empty() {
            self.set(key, value);
        }
    }

    pub fn set_opt(&mut self, key: &'static str, value: Option<&str>) {
        if let Some(v) = value {
            self.set(key, v);
        }
    }
}

fn split(passthrough: &[(String, String)]) -> (Attrs, Source) {
    let mut attrs = Attrs::new();
    let mut source = Source::default();
    for (k, v) in passthrough {
        match KEYS.iter().find(|key| *key == k) {
            Some(key) => source.0.push((key, v.clone())),
            None if k.starts_with('#') => {}
            None => attrs.push((k.clone(), v.clone())),
        }
    }
    (attrs, source)
}

fn join(attrs: Attrs, source: Source) -> Vec<(String, String)> {
    let mut out = attrs;
    out.extend(source.0.into_iter().map(|(k, v)| (k.to_owned(), v)));
    out
}

#[derive(Clone, Debug, Default)]
pub struct DocFields {
    /// Attributes of `<mxfile>`.
    pub attrs: Attrs,
    pub source: Source,
    pub pages: Vec<PageFields>,
}

#[derive(Clone, Debug, Default)]
pub struct PageFields {
    pub id: String,
    pub name: String,
    pub settings: Settings,
    /// Attributes of `<mxGraphModel>` other than the settings.
    pub attrs: Attrs,
    pub source: Source,
    pub root: Option<String>,
    pub cells: Vec<CellFields>,
}

#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub page_width: Option<f64>,
    pub page_height: Option<f64>,
    pub background: Option<String>,
    pub grid: bool,
    pub shadow: bool,
    pub math: bool,
}

/// True when two numbers are the same value written the same way: unlike `==` this
/// tells `0` from `-0`, so a cell is only "unchanged" if its text still says exactly
/// what the model holds.
pub fn same_number(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

pub fn same_point(a: Option<Point>, b: Option<Point>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_number(a.x, b.x) && same_number(a.y, b.y),
        (None, None) => true,
        _ => false,
    }
}

pub fn same_rect(a: Option<Rect>, b: Option<Rect>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            same_number(a.x, b.x)
                && same_number(a.y, b.y)
                && same_number(a.width, b.width)
                && same_number(a.height, b.height)
        }
        (None, None) => true,
        _ => false,
    }
}

pub fn same_points(a: &[Point], b: &[Point]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_point(Some(*a), Some(*b)))
}

pub fn same_geometry(a: Option<&Geometry>, b: Option<&Geometry>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            same_number(a.x, b.x)
                && same_number(a.y, b.y)
                && same_number(a.width, b.width)
                && same_number(a.height, b.height)
                && a.relative == b.relative
                && same_point(a.offset, b.offset)
                && same_point(a.source_point, b.source_point)
                && same_point(a.target_point, b.target_point)
                && same_points(&a.points, &b.points)
                && same_rect(a.alternate_bounds, b.alternate_bounds)
        }
        (None, None) => true,
        _ => false,
    }
}

impl PartialEq for CellFields {
    fn eq(&self, o: &Self) -> bool {
        self.id == o.id
            && self.parent == o.parent
            && self.kind == o.kind
            && self.label == o.label
            && self.style == o.style
            && same_geometry(self.geometry.as_ref(), o.geometry.as_ref())
            && self.source == o.source
            && self.target == o.target
            && self.visible == o.visible
            && self.connectable == o.connectable
            && self.collapsed == o.collapsed
            && self.metadata == o.metadata
            && self.attrs == o.attrs
            && self.wrapper == o.wrapper
    }
}

#[derive(Clone, Debug)]
pub struct CellFields {
    pub id: String,
    pub parent: Option<String>,
    pub kind: ElementKind,
    pub label: String,
    pub style: String,
    pub geometry: Option<Geometry>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub visible: bool,
    pub connectable: bool,
    pub collapsed: bool,
    /// Attributes of the `UserObject` / `object` wrapper other than `id` and `label`.
    pub metadata: Attrs,
    /// Attributes of `<mxCell>` the editor does not interpret.
    pub attrs: Attrs,
    /// Element name of the wrapper, if the cell has one.
    pub wrapper: Option<String>,
    /// Source text: `#raw` is the cell as written, `#lead` whatever preceded it
    /// inside `<root>`. Not part of equality between cells.
    pub text: CellText,
}

/// Source text of a cell.
#[derive(Clone, Debug, Default)]
pub struct CellText {
    pub lead: String,
    pub raw: Option<String>,
}

impl DocFields {
    pub fn from_model(doc: &Document) -> Self {
        let (attrs, source) = split(&doc.passthrough);
        Self {
            attrs,
            source,
            pages: doc.pages.iter().map(PageFields::from_model).collect(),
        }
    }

    /// Builds the document. The caller has already dropped cells whose ID repeats
    /// an earlier one in the same page.
    pub fn into_model(self) -> Document {
        Document {
            pages: self.pages.into_iter().map(PageFields::into_model).collect(),
            passthrough: join(self.attrs, self.source),
        }
    }
}

impl PageFields {
    fn from_model(page: &Page) -> Self {
        let (attrs, source) = split(&page.passthrough);
        let s = &page.settings;
        Self {
            id: page.id.clone(),
            name: page.name.clone(),
            settings: Settings {
                page_width: s.page_width,
                page_height: s.page_height,
                background: s.background.clone(),
                grid: s.grid,
                shadow: s.shadow,
                math: s.math,
            },
            attrs,
            source,
            root: page.root.clone(),
            cells: page.elements().iter().map(CellFields::from_model).collect(),
        }
    }

    fn into_model(self) -> Page {
        let mut page = Page::new(self.id, self.name);
        let s = self.settings;
        page.settings = PageSettings {
            page_width: s.page_width,
            page_height: s.page_height,
            background: s.background,
            grid: s.grid,
            shadow: s.shadow,
            math: s.math,
        };
        page.passthrough = join(self.attrs, self.source);
        page.root = self.root;
        for cell in self.cells {
            let added = page.push(cell.into_model());
            debug_assert!(added, "the importer filters duplicate ids");
        }
        page
    }
}

impl CellFields {
    /// A cell with nothing set, as `<mxCell/>` reads.
    pub fn blank() -> Self {
        Self {
            id: String::new(),
            parent: None,
            kind: ElementKind::Structural,
            label: String::new(),
            style: String::new(),
            geometry: None,
            source: None,
            target: None,
            visible: true,
            connectable: true,
            collapsed: false,
            metadata: Attrs::new(),
            attrs: Attrs::new(),
            wrapper: None,
            text: CellText::default(),
        }
    }

    pub(crate) fn from_model(e: &Element) -> Self {
        let (attrs, source) = split(&e.passthrough);
        Self {
            id: e.id.clone(),
            parent: e.parent.clone(),
            kind: e.kind,
            label: e.label.clone(),
            style: e.style.to_string(),
            geometry: e.geometry.clone(),
            source: e.source.clone(),
            target: e.target.clone(),
            visible: e.visible,
            connectable: e.connectable,
            collapsed: e.collapsed,
            metadata: e.metadata.clone(),
            attrs,
            wrapper: source.get("#wrapper").map(str::to_owned),
            text: CellText {
                lead: source.text("#lead").to_owned(),
                raw: source.get("#raw").map(str::to_owned),
            },
        }
    }

    fn into_model(self) -> Element {
        let mut source = Source::default();
        source.set_opt("#wrapper", self.wrapper.as_deref());
        source.set_nonempty("#lead", self.text.lead);
        source.set_opt("#raw", self.text.raw.as_deref());
        Element {
            id: self.id,
            parent: self.parent,
            kind: self.kind,
            label: self.label,
            style: Style::parse(&self.style),
            geometry: self.geometry,
            source: self.source,
            target: self.target,
            visible: self.visible,
            connectable: self.connectable,
            collapsed: self.collapsed,
            metadata: self.metadata,
            passthrough: join(self.attrs, source),
        }
    }
}

pub fn same_option(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same_number(a, b),
        (None, None) => true,
        _ => false,
    }
}

impl Settings {
    pub fn is_default(&self) -> bool {
        self.page_width.is_none()
            && self.page_height.is_none()
            && self.background.is_none()
            && !self.grid
            && !self.shadow
            && !self.math
    }
}
