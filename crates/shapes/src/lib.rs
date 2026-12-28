// Shape outlines ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/
// (mxRectangleShape.js, mxRhombus.js, mxTriangle.js) and
// src/main/webapp/js/grapheditor/Shapes.js at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Built-in shape geometry (docs/specs/05-rendering-and-text.md).
//!
//! Geometry follows draw.io's shape code (mxgraph/src/shape/*.js and
//! js/grapheditor/Shapes.js at the pinned commit) so outlines land on the same
//! coordinates. Each shape is a function that draws into a [`canvas::Canvas`], which
//! records the fills and strokes as [`Part`]s. Stencils and the `mxgraph.*` shape
//! libraries are not implemented.

mod actors;
mod basic;
mod canvas;
mod containers;
mod cylinder;
mod flowchart;
mod label_bounds;
mod named;
mod uml;

use diagrove_geom::{Path, Rect};
use diagrove_style::{Color, Style};

pub use containers::{swimlane_horizontal, title_size};
pub use label_bounds::label_bounds;
pub use named::{named_default, resolve_named};

pub mod rounding;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    /// `rectangle`, and `label`, which is a rectangle that also draws the cell's
    /// `image`. A cell with no `shape` is a `label`.
    Rectangle,
    Ellipse,
    Rhombus,
    Triangle,
    Hexagon,
    /// `cylinder3`.
    Cylinder,
    Parallelogram,
    Swimlane,
    Table,
    TableRow,
    PartialRectangle,
    Image,
    Line,
    Cloud,
    Actor,
    UmlActor,
    Note,
    Cube,
    Folder,
    Card,
    Tape,
    Document,
    Trapezoid,
    Step,
    Process,
    Callout,
    UmlLifeline,
    UmlFrame,
    InternalStorage,
    DataStorage,
    Ext,
    Delay,
    Display,
    ManualInput,
    OffPageConnector,
    Or,
    Xor,
    SumEllipse,
    OrEllipse,
    LineEllipse,
    TapeData,
    DoubleEllipse,
    Cylinder1,
    Cylinder2,
    DataStore,
    Message,
    Module,
    Component,
    SingleArrow,
    DoubleArrow,
    LoopLimit,
    Cross,
    Corner,
    Tee,
    Crossbar,
    Plus,
    Waypoint,
    CurlyBracket,
    EndState,
    StartState,
    UmlBoundary,
    UmlEntity,
    UmlControl,
    UmlDestroy,
    Lollipop,
    AssociativeEntity,
    Transparent,
    /// An edge shape (`flexArrow`, `arrow`, `link`, `connector`, `filledEdge`) on a
    /// vertex: draw.io paints nothing.
    Empty,
    /// `text` and `group` cells: a rectangle whose fill and stroke default to none.
    None,
    /// A shape name this version does not know. Rendered as a placeholder.
    Unknown(String),
}

/// A fill that is not the cell's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillColor {
    /// No fill.
    None,
    /// The cell's stroke colour.
    Stroke,
    /// A colour of its own. The cell's opacity still applies.
    Color(Color),
}

/// Where the cell's image is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageBox {
    pub rect: Rect,
    /// Keep the image's aspect ratio, centred in `rect`; otherwise stretch it.
    pub aspect: bool,
}

/// One paint operation of a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub path: Path,
    pub fill: bool,
    pub stroke: bool,
    /// Used instead of the cell's fill when `fill` is set.
    pub fill_color: Option<FillColor>,
    /// Used instead of the cell's stroke colour when `stroke` is set.
    pub stroke_color: Option<Color>,
    /// Overrides the cell's `dashed` for this part.
    pub dashed: Option<bool>,
    /// The cell's image goes here; `path` is empty and nothing else is painted.
    pub image: Option<ImageBox>,
    /// The canvas call `path` came from, when it was not built from segments.
    pub prim: Option<Prim>,
    /// draw.io's painter of this shape first moves the canvas to the cell's corner
    /// and draws from there (`c.translate(x, y)`). Only the sketch style can tell.
    pub local: bool,
}

/// A whole-figure call of draw.io's canvas (`rect`, `ellipse`, `roundrect`). The
/// sketch style draws these from their measures, not from the path
/// (docs/specs/05-rendering-and-text.md, "Sketch").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prim {
    Rect(Rect),
    Ellipse(Rect),
    /// A rectangle with corners of the given radius.
    RoundRect(Rect, f64),
}

impl Part {
    pub fn new(path: Path, fill: bool, stroke: bool) -> Part {
        Part {
            path,
            fill,
            stroke,
            fill_color: None,
            stroke_color: None,
            dashed: None,
            image: None,
            prim: None,
            local: false,
        }
    }

    /// A part that is both filled and stroked, made by the canvas call `prim`.
    pub(crate) fn of(path: Path, prim: Prim) -> Part {
        Part {
            prim: Some(prim),
            ..Part::new(path, true, true)
        }
    }
}

impl ShapeKind {
    /// Whether draw.io's painter moves the canvas to the cell's corner first. A
    /// table does when it is painted as a swimlane, which its style decides.
    ///
    /// `mxActor`, `mxCylinder`, `mxSwimlane` and the painters in Shapes.js that
    /// call `c.translate(x, y)` do, and then draw in coordinates from that corner;
    /// the rectangle, the ellipse, the rhombus and the painters built on them draw
    /// at page positions. The list was checked shape by shape against draw.io's
    /// sketch output, the only place the difference shows
    /// (docs/specs/05-rendering-and-text.md, "Sketch").
    pub fn paints_from_corner(&self) -> bool {
        use ShapeKind::*;
        matches!(
            self,
            Actor
                | Callout
                | Card
                | Cloud
                | Component
                | Corner
                | Cross
                | Crossbar
                | Cube
                | CurlyBracket
                | Cylinder
                | Cylinder1
                | Cylinder2
                | DataStorage
                | DataStore
                | Delay
                | Display
                | Document
                | DoubleArrow
                | Folder
                | Hexagon
                | Lollipop
                | LoopLimit
                | ManualInput
                | Message
                | Module
                | Note
                | OffPageConnector
                | Or
                | Parallelogram
                | SingleArrow
                | Step
                | Swimlane
                | Tape
                | Tee
                | Trapezoid
                | Triangle
                | UmlActor
                | UmlBoundary
                | UmlControl
                | UmlDestroy
                | Xor
        )
    }

    /// Resolves the shape of a vertex from its style: an explicit `shape=` wins,
    /// otherwise the named-style tokens decide, otherwise it is a rectangle.
    pub fn from_style(style: &Style) -> ShapeKind {
        if let Some(name) = style.get("shape") {
            return ShapeKind::from_name(name);
        }
        for token in style.tokens() {
            match token {
                "ellipse" => return ShapeKind::Ellipse,
                "rhombus" => return ShapeKind::Rhombus,
                "triangle" => return ShapeKind::Triangle,
                "text" | "group" | "edgeLabel" => return ShapeKind::None,
                "swimlane" => return ShapeKind::Swimlane,
                "image" | "roundImage" | "rhombusImage" => return ShapeKind::Image,
                "line" => return ShapeKind::Line,
                "arrow" => return ShapeKind::Empty,
                _ => {}
            }
        }
        ShapeKind::Rectangle
    }

    /// The shape registered under `name` (`shape=name`).
    pub fn from_name(name: &str) -> ShapeKind {
        match name {
            "rectangle" => ShapeKind::Rectangle,
            "label" => ShapeKind::Rectangle,
            "rect" => ShapeKind::Rectangle,
            "ellipse" => ShapeKind::Ellipse,
            "rhombus" => ShapeKind::Rhombus,
            "triangle" => ShapeKind::Triangle,
            "hexagon" => ShapeKind::Hexagon,
            "cylinder3" => ShapeKind::Cylinder,
            "parallelogram" => ShapeKind::Parallelogram,
            "swimlane" => ShapeKind::Swimlane,
            "table" => ShapeKind::Table,
            "tableRow" => ShapeKind::TableRow,
            "partialRectangle" => ShapeKind::PartialRectangle,
            "image" => ShapeKind::Image,
            "line" => ShapeKind::Line,
            "cloud" => ShapeKind::Cloud,
            "actor" => ShapeKind::Actor,
            "umlActor" => ShapeKind::UmlActor,
            "note" => ShapeKind::Note,
            "note2" => ShapeKind::Note,
            "cube" => ShapeKind::Cube,
            "folder" => ShapeKind::Folder,
            "card" => ShapeKind::Card,
            "tape" => ShapeKind::Tape,
            "document" => ShapeKind::Document,
            "trapezoid" => ShapeKind::Trapezoid,
            "step" => ShapeKind::Step,
            "process" => ShapeKind::Process,
            "process2" => ShapeKind::Process,
            "callout" => ShapeKind::Callout,
            "umlLifeline" => ShapeKind::UmlLifeline,
            "umlFrame" => ShapeKind::UmlFrame,
            "internalStorage" => ShapeKind::InternalStorage,
            "dataStorage" => ShapeKind::DataStorage,
            "ext" => ShapeKind::Ext,
            "delay" => ShapeKind::Delay,
            "display" => ShapeKind::Display,
            "manualInput" => ShapeKind::ManualInput,
            "offPageConnector" => ShapeKind::OffPageConnector,
            "or" => ShapeKind::Or,
            "xor" => ShapeKind::Xor,
            "sumEllipse" => ShapeKind::SumEllipse,
            "orEllipse" => ShapeKind::OrEllipse,
            "lineEllipse" => ShapeKind::LineEllipse,
            "tapeData" => ShapeKind::TapeData,
            "doubleEllipse" => ShapeKind::DoubleEllipse,
            "cylinder" => ShapeKind::Cylinder1,
            "cylinder2" => ShapeKind::Cylinder2,
            "datastore" => ShapeKind::DataStore,
            "message" => ShapeKind::Message,
            "module" => ShapeKind::Module,
            "component" => ShapeKind::Component,
            "singleArrow" => ShapeKind::SingleArrow,
            "doubleArrow" => ShapeKind::DoubleArrow,
            "loopLimit" => ShapeKind::LoopLimit,
            "cross" => ShapeKind::Cross,
            "corner" => ShapeKind::Corner,
            "tee" => ShapeKind::Tee,
            "crossbar" => ShapeKind::Crossbar,
            "plus" => ShapeKind::Plus,
            "waypoint" => ShapeKind::Waypoint,
            "curlyBracket" => ShapeKind::CurlyBracket,
            "endState" => ShapeKind::EndState,
            "startState" => ShapeKind::StartState,
            "umlBoundary" => ShapeKind::UmlBoundary,
            "umlEntity" => ShapeKind::UmlEntity,
            "umlControl" => ShapeKind::UmlControl,
            "umlDestroy" => ShapeKind::UmlDestroy,
            "lollipop" => ShapeKind::Lollipop,
            "associativeEntity" => ShapeKind::AssociativeEntity,
            "transparent" => ShapeKind::Transparent,
            "flexArrow" => ShapeKind::Empty,
            "arrow" => ShapeKind::Empty,
            "link" => ShapeKind::Empty,
            "connector" => ShapeKind::Empty,
            "filledEdge" => ShapeKind::Empty,
            other => ShapeKind::Unknown(other.to_owned()),
        }
    }

    /// The draw.io perimeter this shape uses when the style does not name one.
    pub fn default_perimeter(&self) -> &'static str {
        match self {
            ShapeKind::Ellipse => "ellipsePerimeter",
            ShapeKind::Rhombus => "rhombusPerimeter",
            ShapeKind::Triangle => "trianglePerimeter",
            _ => "rectanglePerimeter",
        }
    }

    /// True when `rounded=1` is honoured for this shape in this version, or has no
    /// effect on it in draw.io.
    pub fn supports_rounding(&self) -> bool {
        !matches!(self, ShapeKind::Unknown(_))
    }

    /// True for the swimlane family, whose label sits in the title area.
    pub fn is_swimlane(&self) -> bool {
        matches!(
            self,
            ShapeKind::Swimlane | ShapeKind::Table | ShapeKind::TableRow
        )
    }
}

/// The names `shape=` accepts for a shape that is drawn (the edge shapes, which
/// paint nothing on a vertex, are not listed).
pub const SHAPE_NAMES: &[&str] = &[
    "rectangle",
    "label",
    "rect",
    "ellipse",
    "rhombus",
    "triangle",
    "hexagon",
    "cylinder3",
    "parallelogram",
    "swimlane",
    "table",
    "tableRow",
    "partialRectangle",
    "image",
    "line",
    "cloud",
    "actor",
    "umlActor",
    "note",
    "note2",
    "cube",
    "folder",
    "card",
    "tape",
    "document",
    "trapezoid",
    "step",
    "process",
    "process2",
    "callout",
    "umlLifeline",
    "umlFrame",
    "internalStorage",
    "dataStorage",
    "ext",
    "delay",
    "display",
    "manualInput",
    "offPageConnector",
    "or",
    "xor",
    "sumEllipse",
    "orEllipse",
    "lineEllipse",
    "tapeData",
    "doubleEllipse",
    "cylinder",
    "cylinder2",
    "datastore",
    "message",
    "module",
    "component",
    "singleArrow",
    "doubleArrow",
    "loopLimit",
    "cross",
    "corner",
    "tee",
    "crossbar",
    "plus",
    "waypoint",
    "curlyBracket",
    "endState",
    "startState",
    "umlBoundary",
    "umlEntity",
    "umlControl",
    "umlDestroy",
    "lollipop",
    "associativeEntity",
    "transparent",
];

/// Builds the paint parts for `kind` inside `r`, in unrotated coordinates.
pub fn build(kind: &ShapeKind, r: Rect, style: &Style) -> Vec<Part> {
    let mut parts = build_parts(kind, r, style);
    let local = match kind {
        // A table is painted as a swimlane only when it has a title.
        ShapeKind::Table | ShapeKind::TableRow => containers::table_is_lane(style),
        _ => kind.paints_from_corner(),
    };
    if local {
        for part in &mut parts {
            part.local = true;
        }
    }
    parts
}

fn build_parts(kind: &ShapeKind, r: Rect, style: &Style) -> Vec<Part> {
    use canvas::Canvas;
    let mut c = Canvas::for_style(style);
    let (x, y, w, h) = (r.x, r.y, r.width, r.height);
    let sw = style.f64_or("strokeWidth", 1.0).max(0.0);
    match kind {
        ShapeKind::Rectangle => {
            let mut parts = basic::rectangle(r, style);
            // mxLabel: the default vertex shape draws the cell's image.
            if style.get("image").is_some() && style.get("shape").is_none_or(|s| s == "label") {
                containers::label_image(&mut c, x, y, w, h, style);
                parts.extend(c.finish());
            }
            return parts;
        }
        ShapeKind::None => return basic::rectangle(r, style),
        ShapeKind::Ellipse => return vec![Part::of(Path::ellipse(r), Prim::Ellipse(r))],
        ShapeKind::Rhombus => return basic::rhombus(r, style),
        ShapeKind::Triangle => return basic::triangle(r, style),
        ShapeKind::Hexagon => return basic::hexagon(r, style),
        ShapeKind::Parallelogram => return basic::parallelogram(r, style),
        ShapeKind::Cylinder => return cylinder::cylinder3(r, style),
        ShapeKind::Unknown(_) => return vec![Part::of(Path::rect(r), Prim::Rect(r))],
        ShapeKind::Empty => return Vec::new(),

        ShapeKind::Swimlane => containers::swimlane(&mut c, x, y, w, h, style),
        ShapeKind::Table => containers::table(&mut c, x, y, w, h, style),
        ShapeKind::TableRow => containers::table(&mut c, x, y, w, h, style),
        ShapeKind::PartialRectangle => containers::partial_rectangle(&mut c, x, y, w, h, style),
        ShapeKind::Image => containers::image(&mut c, x, y, w, h, style),
        ShapeKind::Line => flowchart::line(&mut c, x, y, w, h, style),
        ShapeKind::Transparent => {}

        ShapeKind::Cloud => actors::cloud(&mut c, x, y, w, h),
        ShapeKind::Actor => actors::actor(&mut c, x, y, w, h),
        ShapeKind::Card => actors::card(&mut c, x, y, w, h, style),
        ShapeKind::Tape => actors::tape(&mut c, x, y, w, h, style),
        ShapeKind::Document => actors::document(&mut c, x, y, w, h, style),
        ShapeKind::Trapezoid => actors::trapezoid(&mut c, x, y, w, h, style),
        ShapeKind::Step => actors::step(&mut c, x, y, w, h, style),
        ShapeKind::Callout => actors::callout(&mut c, x, y, w, h, style),
        ShapeKind::ManualInput => actors::manual_input(&mut c, x, y, w, h, style),
        ShapeKind::SingleArrow => actors::single_arrow(&mut c, x, y, w, h, style),
        ShapeKind::DoubleArrow => actors::double_arrow(&mut c, x, y, w, h, style),
        ShapeKind::DataStorage => actors::data_storage(&mut c, x, y, w, h, style),
        ShapeKind::Or => actors::or(&mut c, x, y, w, h, style),
        ShapeKind::Xor => actors::xor(&mut c, x, y, w, h, style),
        ShapeKind::LoopLimit => actors::loop_limit(&mut c, x, y, w, h, style),
        ShapeKind::OffPageConnector => actors::off_page_connector(&mut c, x, y, w, h, style),
        ShapeKind::Delay => actors::delay(&mut c, x, y, w, h),
        ShapeKind::Cross => actors::cross(&mut c, x, y, w, h, style),
        ShapeKind::Display => actors::display(&mut c, x, y, w, h, style),
        ShapeKind::Corner => actors::corner(&mut c, x, y, w, h, style),
        ShapeKind::Tee => actors::tee(&mut c, x, y, w, h, style),
        ShapeKind::Crossbar => actors::crossbar(&mut c, x, y, w, h),
        ShapeKind::CurlyBracket => actors::curly_bracket(&mut c, x, y, w, h, style),

        ShapeKind::Note => flowchart::note(&mut c, x, y, w, h, style),
        ShapeKind::Cube => flowchart::cube(&mut c, x, y, w, h, style),
        ShapeKind::Folder => flowchart::folder(&mut c, x, y, w, h, style),
        ShapeKind::Process => flowchart::process(&mut c, r, style),
        ShapeKind::InternalStorage => flowchart::internal_storage(&mut c, r, style),
        ShapeKind::Ext => flowchart::ext(&mut c, r, style, sw),
        ShapeKind::Plus => flowchart::plus(&mut c, r, style),
        ShapeKind::AssociativeEntity => flowchart::associative_entity(&mut c, r, style),
        ShapeKind::SumEllipse => flowchart::sum_ellipse(&mut c, x, y, w, h),
        ShapeKind::OrEllipse => flowchart::or_ellipse(&mut c, x, y, w, h),
        ShapeKind::LineEllipse => flowchart::line_ellipse(&mut c, x, y, w, h, style),
        ShapeKind::TapeData => flowchart::tape_data(&mut c, x, y, w, h),
        ShapeKind::DoubleEllipse => flowchart::double_ellipse(&mut c, x, y, w, h, style, sw),
        ShapeKind::EndState => flowchart::state(&mut c, x, y, w, h, true),
        ShapeKind::StartState => flowchart::state(&mut c, x, y, w, h, false),
        ShapeKind::Waypoint => flowchart::waypoint(&mut c, x, y, w, h, style, sw),
        ShapeKind::Cylinder1 => cylinder::cylinder(&mut c, x, y, w, h, style),
        ShapeKind::Cylinder2 => cylinder::cylinder2(&mut c, x, y, w, h, style),
        ShapeKind::DataStore => cylinder::datastore(&mut c, x, y, w, h, style, sw),
        ShapeKind::Message => cylinder::message(&mut c, x, y, w, h),
        ShapeKind::Module => cylinder::module(&mut c, x, y, w, h, style, false),
        ShapeKind::Component => cylinder::module(&mut c, x, y, w, h, style, true),

        ShapeKind::UmlActor => uml::actor(&mut c, x, y, w, h),
        ShapeKind::UmlLifeline => uml::lifeline(&mut c, r, style),
        ShapeKind::UmlFrame => uml::frame(&mut c, x, y, w, h, style),
        ShapeKind::UmlBoundary => uml::boundary(&mut c, x, y, w, h),
        ShapeKind::UmlEntity => uml::entity(&mut c, x, y, w, h),
        ShapeKind::UmlControl => uml::control(&mut c, x, y, w, h),
        ShapeKind::UmlDestroy => uml::destroy(&mut c, x, y, w, h),
        ShapeKind::Lollipop => uml::lollipop(&mut c, x, y, w, h, style),
    }
    c.finish()
}

/// One part that is both filled and stroked.
pub(crate) fn solid(path: Path) -> Vec<Part> {
    vec![Part::new(path, true, true)]
}

/// A numeric style value as draw.io's `parseFloat(mxUtils.getValue(...))` reads it;
/// `default` when the key is absent or not a finite number.
pub(crate) fn num(style: &Style, key: &str, default: f64) -> f64 {
    style.f64_or(key, default)
}

/// `mxUtils.getValue(style, 'fixedSize', '0') != '0'`.
pub(crate) fn fixed_size(style: &Style) -> bool {
    style.get("fixedSize").is_some_and(|v| v.trim() != "0")
}

/// The arc size the polygon shapes round their corners with.
pub(crate) fn line_arc(style: &Style) -> f64 {
    num(style, "arcSize", 20.0) / 2.0
}

pub(crate) fn rounded(style: &Style) -> bool {
    style.flag("rounded", false)
}

/// mxShape.getArcSize: the corner radius of a rounded rectangle.
pub(crate) fn arc_size(style: &Style, w: f64, h: f64) -> f64 {
    if style.flag("absoluteArcSize", false) {
        (w / 2.0).min((h / 2.0).min(num(style, "arcSize", 20.0) / 2.0))
    } else {
        let f = num(style, "arcSize", 15.0) / 100.0;
        (w * f).min(h * f)
    }
}

/// `value` limited to `0.0..=max`. Unlike `f64::clamp` this does not panic when
/// `max` is negative or NaN, which a cell with a negative or overflowing size gives;
/// the result is then zero.
pub(crate) fn limit(value: f64, max: f64) -> f64 {
    value.max(0.0).min(max.max(0.0))
}
#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect::new(10.0, 20.0, 120.0, 60.0);

    fn kind(s: &str) -> ShapeKind {
        ShapeKind::from_style(&Style::parse(s))
    }

    #[test]
    fn parts_say_whether_the_painter_draws_from_the_corner() {
        let local = |style: &str| {
            let style = Style::parse(style);
            let parts = build(&ShapeKind::from_style(&style), R, &style);
            assert!(!parts.is_empty());
            parts.iter().all(|p| p.local)
        };
        assert!(!local("rounded=0;"));
        assert!(!local("ellipse;"));
        assert!(!local("rhombus;"));
        assert!(!local("shape=process;"));
        assert!(local("shape=callout;"));
        assert!(local("shape=cylinder3;"));
        assert!(local("swimlane;"));
        // A table is the swimlane's painter only with a title.
        assert!(local("shape=table;startSize=30;"));
        assert!(!local("shape=table;startSize=0;"));
    }

    #[test]
    fn a_sketched_datastore_has_its_three_lines_in_one_place() {
        let lines = |style: &str| {
            let style = Style::parse(style);
            let parts = build(&ShapeKind::DataStore, R, &style);
            let starts: Vec<f64> = parts[1]
                .path
                .els
                .iter()
                .filter_map(|el| match el {
                    diagrove_geom::PathEl::MoveTo(p) => Some(p.y),
                    _ => None,
                })
                .collect();
            starts
        };
        let plain = lines("shape=datastore;");
        assert_eq!(plain.len(), 3);
        assert!(plain[0] < plain[1] && plain[1] < plain[2]);
        let rough = lines("shape=datastore;sketch=1;");
        assert_eq!(rough, vec![plain[0]; 3]);
    }

    #[test]
    fn resolves_kinds() {
        assert_eq!(kind("rounded=0;html=1;"), ShapeKind::Rectangle);
        assert_eq!(kind("ellipse;html=1;"), ShapeKind::Ellipse);
        assert_eq!(kind("shape=cylinder3;boundedLbl=1;"), ShapeKind::Cylinder);
        assert_eq!(kind("text;html=1;"), ShapeKind::None);
        assert_eq!(
            kind("shape=mxgraph.aws4.lambda;"),
            ShapeKind::Unknown("mxgraph.aws4.lambda".into())
        );
        // An explicit shape wins over a token.
        assert_eq!(kind("ellipse;shape=rhombus;"), ShapeKind::Rhombus);
    }

    #[test]
    fn every_shape_stays_inside_its_bounds() {
        for s in [
            "",
            "rounded=1;",
            "ellipse;",
            "rhombus;",
            "triangle;",
            "shape=hexagon;",
            "shape=parallelogram;",
            "shape=cylinder3;",
        ] {
            let style = Style::parse(s);
            let parts = build(&ShapeKind::from_style(&style), R, &style);
            assert!(!parts.is_empty(), "{s}");
            for part in parts {
                let b = part.path.bounds().unwrap();
                assert!(b.x >= R.x - 1e-9 && b.right() <= R.right() + 1e-9, "{s}");
                assert!(b.y >= R.y - 1e-9 && b.bottom() <= R.bottom() + 1e-9, "{s}");
            }
        }
    }

    /// Found by the hostile-document property test in `diagrove-robust`: a fixed
    /// `size` was clamped to a negative or NaN upper bound, which panics.
    #[test]
    fn negative_and_non_finite_sizes_do_not_panic() {
        let rects = [
            Rect::new(0.0, 0.0, -1e308, 40.0),
            Rect::new(0.0, 0.0, 40.0, -10.0),
            Rect::new(0.0, 0.0, f64::NAN, f64::NAN),
            Rect::new(f64::INFINITY, 0.0, f64::INFINITY, f64::NEG_INFINITY),
            Rect::new(0.0, 0.0, 0.0, 0.0),
        ];
        for s in [
            "shape=hexagon;fixedSize=1;",
            "shape=hexagon;size=1e308;",
            "shape=parallelogram;fixedSize=1;size=-5;",
            "shape=parallelogram;",
            "shape=cylinder3;",
            "shape=cylinder3;size=1e308;",
            "rounded=1;arcSize=1e308;",
            "rounded=1;absoluteArcSize=1;arcSize=-1e308;",
            "ellipse;",
            "rhombus;",
            "triangle;",
        ] {
            let style = Style::parse(s);
            for r in rects {
                let _ = build(&ShapeKind::from_style(&style), r, &style);
            }
        }
        assert_eq!(limit(20.0, -5.0), 0.0);
        assert_eq!(limit(20.0, f64::NAN), 0.0);
        assert_eq!(limit(-1.0, 10.0), 0.0);
        assert_eq!(limit(20.0, 10.0), 10.0);
        assert_eq!(limit(5.0, 10.0), 5.0);
    }

    #[test]
    fn every_named_shape_is_known_and_draws_finite_paths() {
        for name in SHAPE_NAMES {
            assert!(
                !matches!(ShapeKind::from_name(name), ShapeKind::Unknown(_)),
                "{name}"
            );
            for extra in [
                "",
                "rounded=1;",
                "direction=north;",
                "size=10;",
                "dashed=1;",
            ] {
                let style =
                    Style::parse(&format!("shape={name};{extra}image=data:image/png,AAAA;"));
                let kind = ShapeKind::from_style(&style);
                for r in [
                    R,
                    Rect::new(-5.0, 7.5, 3.0, 200.0),
                    Rect::new(0.0, 0.0, 1.0, 1.0),
                ] {
                    for part in build(&kind, r, &style) {
                        if let Some(b) = part.path.bounds() {
                            let reach = r.width.max(r.height) * 2.0 + 100.0;
                            assert!(
                                b.x >= r.x - reach
                                    && b.right() <= r.right() + reach
                                    && b.y >= r.y - reach
                                    && b.bottom() <= r.bottom() + reach,
                                "{name} {extra} leaves its bounds by far: {b:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_sizes_and_bounds_do_not_panic_for_any_shape() {
        let rects = [
            Rect::new(0.0, 0.0, -1e308, 40.0),
            Rect::new(0.0, 0.0, 40.0, -10.0),
            Rect::new(0.0, 0.0, f64::NAN, f64::NAN),
            Rect::new(f64::INFINITY, 0.0, f64::INFINITY, f64::NEG_INFINITY),
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Rect::new(1e300, -1e300, 1e308, 1e308),
        ];
        let extras = [
            "",
            "size=1e308;",
            "size=-1e308;fixedSize=1;",
            "size=NaN;dx=inf;dy=-inf;",
            "rounded=1;arcSize=1e308;",
            "rounded=1;absoluteArcSize=1;arcSize=-1e308;",
            "startSize=1e308;horizontal=0;rounded=1;",
            "startSize=-5;swimlaneLine=0;swimlaneFillColor=#ff0000;",
            "position=1e308;position2=-1e308;base=NaN;",
            "tabWidth=1e308;tabHeight=-1e308;tabPosition=right;",
            "width=1e308;height=1e308;margin=1e308;",
            "imageWidth=1e308;imageHeight=-1;imageAlign=right;imageVerticalAlign=bottom;",
            "arrowWidth=5;arrowSize=-3;notch=1e308;",
            "jettyWidth=1e308;jettyHeight=1e308;strokeWidth=1e308;",
            "top=0;left=0;strokeWidth=-1e308;",
            "darkOpacity=1e308;darkOpacity2=NaN;lid=0;",
        ];
        for name in SHAPE_NAMES {
            for extra in extras {
                let style = Style::parse(&format!("shape={name};{extra}image=x;"));
                let kind = ShapeKind::from_style(&style);
                for r in rects {
                    let _ = build(&kind, r, &style);
                    let _ = label_bounds(&kind, r, &style);
                }
            }
        }
    }

    #[test]
    fn edge_shapes_paint_nothing_on_a_vertex() {
        for name in ["flexArrow", "arrow", "link", "connector"] {
            let style = Style::parse(&format!("shape={name};"));
            assert!(build(&ShapeKind::from_style(&style), R, &style).is_empty());
        }
    }

    #[test]
    fn rounded_radius_follows_arc_size() {
        let style = Style::parse("rounded=1;arcSize=50;");
        let parts = build(&ShapeKind::Rectangle, R, &style);
        // Radius is min(w, h) * 0.5 = 30: the path starts 30 in from the left.
        assert_eq!(
            parts[0].path.els[0],
            diagrove_geom::PathEl::MoveTo(diagrove_geom::Point::new(40.0, 20.0))
        );
    }
}
