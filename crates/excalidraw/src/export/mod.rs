//! From a page to a scene (07, "Contract (M6, third round): export" and "Contract
//! (M6, fourth round): shapes as images").
//!
//! The work goes in passes, each linear in the size of the page except for the
//! `groupIds`, which the contract makes as long as the nesting is deep: which cells
//! are read and what each one is, the paths of the edges, which cells give an
//! element, the order of the elements and their ids, and last the elements.

mod label;
mod picture;

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use base64::Engine as _;
use diagrove_geom::Point;
use diagrove_model::{Element, ElementKind, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;

use crate::json::{self, Value};
use crate::text::{in_note, round2};
use crate::Exported;

const BLACK: &str = "#000000";
const WHITE: &str = "#ffffff";
const TRANSPARENT: &str = "transparent";

/// The tokens that keep a shape from being a rectangle (rule 8), in the order a
/// note names the first of them.
const OTHER_SHAPES: [&str; 9] = [
    "swimlane", "triangle", "hexagon", "cylinder", "cloud", "actor", "line", "label", "icon",
];

/// What a cell that is read is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A shape whose parent is an edge: left out.
    EdgeLabel,
    /// A shape with the token `group`: a group id only.
    GroupCell,
    Frame,
    Text,
    /// A text shape without text: left out.
    EmptyText,
    Image,
    /// A shape Excalidraw has no element for, as a picture of it.
    Drawn,
    Ellipse,
    Diamond,
    Rectangle,
    Edge,
}

impl Kind {
    /// A shape that gives an element other than a frame: an edge can be attached to
    /// it.
    fn takes_edges(self) -> bool {
        matches!(
            self,
            Kind::Text
                | Kind::Image
                | Kind::Drawn
                | Kind::Ellipse
                | Kind::Diamond
                | Kind::Rectangle
        )
    }

    /// A shape that is a group when a cell below it gives an element.
    fn can_group(self) -> bool {
        matches!(self, Kind::GroupCell | Kind::EmptyText) || self.takes_edges()
    }
}

/// A box in page coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    fn centre(self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

/// A cell that is read: neither the root, a layer nor dropped.
struct Node<'a> {
    /// Place in the file, from 0.
    file: usize,
    el: &'a Element,
    kind: Kind,
    /// One past the last node below this one; nodes are in depth-first order.
    end: usize,
    parent: Option<usize>,
    /// The geometry offsets of the ancestors, added up.
    offset: Point,
    /// The frame among the ancestors.
    frame: Option<usize>,
    /// For shapes: the box as it is written.
    bounds: Bounds,
    text: String,
    /// For images: the type and the data.
    image: Option<(String, String)>,
    /// For drawn shapes: the picture.
    picture: Option<picture::Picture>,
    /// For edges: the path as it is written, and the shapes its ends are attached to.
    path: Vec<Point>,
    attached: [Option<usize>; 2],
    left_out: bool,
    /// Whether a cell below gives an element.
    below: bool,
    /// The `approximated` notes with their rank within the cell.
    notes: Vec<(u8, String)>,
}

impl Node<'_> {
    fn gives(&self) -> bool {
        match self.kind {
            Kind::EdgeLabel | Kind::GroupCell | Kind::EmptyText => false,
            Kind::Edge => !self.left_out,
            _ => true,
        }
    }

    fn note(&mut self, rank: u8, reason: String) {
        self.notes.push((rank, reason));
    }
}

const RANK_SHAPE: u8 = 1;
const RANK_IMAGE: u8 = 2;
const RANK_IMAGE_LABEL: u8 = 3;
const RANK_FORMATTING: u8 = 4;
const RANK_START_HEAD: u8 = 5;
const RANK_END_HEAD: u8 = 6;
const RANK_ROUTE: u8 = 7;
const RANK_COLOUR: u8 = 8;

fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// Rounded to six decimals, halves away from zero; `-0` is `0`.
fn round6(v: f64) -> f64 {
    let r = (v * 1e6).round() / 1e6;
    if r == 0.0 || !r.is_finite() {
        0.0
    } else {
        r
    }
}

fn flag(style: &Style, key: &str) -> bool {
    style.get(key) == Some("1")
}

/// `#rgb` and `#rrggbb` as lower-case `#rrggbb`.
fn hex(value: &str) -> Option<String> {
    let digits = value.strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = digits.to_ascii_lowercase();
    match lower.len() {
        3 => Some(lower.chars().fold(String::from("#"), |mut out, c| {
            out.push(c);
            out.push(c);
            out
        })),
        6 => Some(format!("#{lower}")),
        _ => None,
    }
}

/// A colour of a style: `none` is `transparent`, a missing key and `default` give
/// the default; anything that is not a colour also gives the default and sets `bad`.
fn colour(value: Option<&str>, default: &str, bad: &mut bool) -> String {
    match value {
        None | Some("default") => default.to_owned(),
        Some("none") => TRANSPARENT.to_owned(),
        Some(v) => hex(v).unwrap_or_else(|| {
            *bad = true;
            default.to_owned()
        }),
    }
}

/// `(mime, data)` of an `image` style value of the form `data:<mime>,<data>` or
/// `data:<mime>;base64,<data>`.
fn image_data(value: &str) -> Option<(String, String)> {
    let (head, data) = value.strip_prefix("data:")?.split_once(',')?;
    let mime = head.strip_suffix(";base64").unwrap_or(head);
    let subtype = mime.strip_prefix("image/")?;
    let mime_ok = !subtype.is_empty()
        && subtype.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-')
        });
    let data_ok = !data.is_empty()
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    (mime_ok && data_ok).then(|| (mime.to_owned(), data.to_owned()))
}

/// A name inside a note: at most 40 characters, control characters as `?`.
fn name_in_note(name: &str) -> String {
    in_note(&name.chars().take(40).collect::<String>())
}

/// The box of a shape in page coordinates, as it is written: a negative width or
/// height is made positive by moving the corner.
fn shape_bounds(el: &Element, offset: Point) -> Bounds {
    let (mut x, mut y, mut width, mut height) =
        el.geometry.as_ref().map_or((0.0, 0.0, 0.0, 0.0), |g| {
            (finite(g.x), finite(g.y), finite(g.width), finite(g.height))
        });
    x += offset.x;
    y += offset.y;
    if width < 0.0 {
        x += width;
        width = -width;
    }
    if height < 0.0 {
        y += height;
        height = -height;
    }
    Bounds {
        x: round2(x),
        y: round2(y),
        width: round2(width),
        height: round2(height),
    }
}

/// The start and end markers of an edge.
fn markers(style: &Style) -> (&str, &str) {
    (
        style.get("startArrow").unwrap_or("none"),
        style.get("endArrow").unwrap_or("classic"),
    )
}

/// The arrowhead for a marker and its fill, and whether the marker is not one the
/// table names.
fn arrowhead(marker: &str, filled: bool) -> (Option<&'static str>, bool) {
    let pick =
        |full: &'static str, outline: &'static str| Some(if filled { full } else { outline });
    let head = match marker {
        "none" => None,
        "open" | "openThin" => Some("arrow"),
        "classic" | "classicThin" | "block" | "blockThin" => pick("triangle", "triangle_outline"),
        "oval" => pick("circle", "circle_outline"),
        "diamond" | "diamondThin" => pick("diamond", "diamond_outline"),
        "baseDash" | "dash" => Some("bar"),
        "ERone" => Some("crowfoot_one"),
        "ERmany" => Some("crowfoot_many"),
        "ERoneToMany" => Some("crowfoot_one_or_many"),
        "ERmandOne" => Some("cardinality_exactly_one"),
        "ERzeroToOne" => Some("cardinality_zero_or_one"),
        "ERzeroToMany" => Some("cardinality_zero_or_many"),
        _ => return (Some("arrow"), true),
    };
    (head, false)
}

/// The number a font name stands for.
fn font_family(name: Option<&str>) -> f64 {
    match name {
        Some("Virgil") => 1.0,
        Some("Cascadia") => 3.0,
        Some("Excalifont") => 5.0,
        Some("Nunito") => 6.0,
        Some("Lilita One") => 7.0,
        Some("Comic Shanns") => 8.0,
        Some("Liberation Sans") => 9.0,
        Some("Assistant") => 10.0,
        _ => 2.0,
    }
}

/// The 32-bit FNV-1a hash of an id, with 0 made 1.
fn fnv1a(id: &str) -> u32 {
    let hash = id.bytes().fold(0x811c_9dc5_u32, |hash, b| {
        (hash ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    hash.max(1)
}

fn attribute<'a>(el: &'a Element, name: &str) -> Option<&'a str> {
    el.metadata
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// The seed a cell carries: a whole number from 0 to 2^53 written in digits only.
fn kept_seed(el: &Element) -> Option<f64> {
    let digits = attribute(el, "excalidrawSeed")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let significant = digits.trim_start_matches('0');
    if significant.len() > 16 {
        return None;
    }
    let value: u64 = if significant.is_empty() {
        0
    } else {
        significant.parse().ok()?
    };
    // Every whole number up to 2^53 is a float exactly.
    (value <= 1 << 53).then_some(value as f64)
}

fn kept_link(el: &Element) -> Value {
    match attribute(el, "link") {
        Some(link)
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|p| link.starts_with(p)) =>
        {
            Value::String(link.to_owned())
        }
        _ => Value::Null,
    }
}

/// `angle` of a cell: its `rotation` in degrees brought into [0, 360), in radians.
fn angle(style: &Style) -> f64 {
    let degrees = style.f64("rotation").unwrap_or(0.0).rem_euclid(360.0);
    if (0.0..360.0).contains(&degrees) {
        round6(degrees * PI / 180.0)
    } else {
        0.0
    }
}

fn opacity(style: &Style) -> f64 {
    style
        .f64("opacity")
        .map_or(100.0, |v| round2(v.clamp(0.0, 100.0)))
}

fn stroke_width(style: &Style) -> f64 {
    style
        .f64("strokeWidth")
        .filter(|v| *v > 0.0)
        .map_or(1.0, round2)
}

fn stroke_style(style: &Style) -> &'static str {
    if !flag(style, "dashed") {
        return "solid";
    }
    let first = style
        .get("dashPattern")
        .and_then(|p| p.split_whitespace().next())
        .and_then(|n| n.parse::<f64>().ok());
    match first {
        Some(n) if n < 4.0 => "dotted",
        _ => "dashed",
    }
}

fn roughness(style: &Style) -> f64 {
    if !flag(style, "sketch") {
        return 0.0;
    }
    style
        .f64("jiggle")
        .filter(|v| *v >= 0.0)
        .map_or(1.0, round2)
}

fn fill_style(style: &Style) -> &'static str {
    match style.get("fillStyle") {
        Some("hachure") => "hachure",
        Some("cross-hatch") => "cross-hatch",
        Some("zigzag") => "zigzag",
        Some("solid") => "solid",
        _ if flag(style, "sketch") => "hachure",
        _ => "solid",
    }
}

fn font_size(style: &Style) -> f64 {
    style
        .f64("fontSize")
        .filter(|v| *v > 0.0)
        .map(round2)
        .filter(|v| *v > 0.0)
        .unwrap_or(12.0)
}

/// The point where the straight line from the centre of `bounds` to `near` leaves
/// the box; the centre when `near` is inside the box or is the centre.
fn leave(bounds: Bounds, near: Point) -> Point {
    let centre = bounds.centre();
    let dx = near.x - centre.x;
    let dy = near.y - centre.y;
    let along = |half: f64, d: f64| {
        if d == 0.0 {
            f64::INFINITY
        } else {
            half / d.abs()
        }
    };
    let t = along(bounds.width / 2.0, dx).min(along(bounds.height / 2.0, dy));
    if t > 1.0 {
        // Inside, or the centre itself (`t` is infinite).
        centre
    } else {
        Point::new(centre.x + dx * t, centre.y + dy * t)
    }
}

/// The point at half the length of a path.
fn halfway(path: &[Point]) -> Point {
    let length = |a: Point, b: Point| (b.x - a.x).hypot(b.y - a.y);
    let total: f64 = path.windows(2).map(|w| length(w[0], w[1])).sum();
    let mut left = total / 2.0;
    for w in path.windows(2) {
        let l = length(w[0], w[1]);
        if l > 0.0 && left <= l {
            let t = left / l;
            return Point::new(
                w[0].x + (w[1].x - w[0].x) * t,
                w[0].y + (w[1].y - w[0].y) * t,
            );
        }
        left -= l;
    }
    path[0]
}

fn string(s: &str) -> Value {
    Value::String(s.to_owned())
}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
    )
}

/// How an element is drawn.
struct Look {
    stroke: String,
    background: String,
    fill_style: &'static str,
    stroke_width: f64,
    stroke_style: &'static str,
    roughness: f64,
    opacity: f64,
    roundness: Option<f64>,
}

impl Look {
    /// The look of an element that has none of its own.
    fn fixed(stroke: &str, stroke_width: f64, opacity: f64) -> Look {
        Look {
            stroke: stroke.to_owned(),
            background: TRANSPARENT.to_owned(),
            fill_style: "solid",
            stroke_width,
            stroke_style: "solid",
            roughness: 0.0,
            opacity,
            roundness: None,
        }
    }
}

/// The members every element has.
struct Common<'a> {
    id: &'a str,
    kind: &'static str,
    bounds: Bounds,
    angle: f64,
    look: Look,
    seed: f64,
    link: Value,
    groups: &'a [&'a str],
    frame: Option<&'a str>,
    bound: Vec<Value>,
}

impl Common<'_> {
    fn members(self) -> Vec<(&'static str, Value)> {
        let look = self.look;
        vec![
            ("id", string(self.id)),
            ("type", string(self.kind)),
            ("x", Value::Number(self.bounds.x)),
            ("y", Value::Number(self.bounds.y)),
            ("width", Value::Number(self.bounds.width)),
            ("height", Value::Number(self.bounds.height)),
            ("angle", Value::Number(self.angle)),
            ("strokeColor", Value::String(look.stroke)),
            ("backgroundColor", Value::String(look.background)),
            ("fillStyle", string(look.fill_style)),
            ("strokeWidth", Value::Number(look.stroke_width)),
            ("strokeStyle", string(look.stroke_style)),
            ("roughness", Value::Number(look.roughness)),
            ("opacity", Value::Number(look.opacity)),
            (
                "roundness",
                look.roundness.map_or(Value::Null, |kind| {
                    object(vec![("type", Value::Number(kind))])
                }),
            ),
            ("seed", Value::Number(self.seed)),
            ("version", Value::Number(1.0)),
            ("versionNonce", Value::Number(0.0)),
            ("isDeleted", Value::Bool(false)),
            ("updated", Value::Number(1.0)),
            ("locked", Value::Bool(false)),
            ("index", Value::Null),
            ("link", self.link),
            (
                "groupIds",
                Value::Array(self.groups.iter().map(|g| string(g)).collect()),
            ),
            ("frameId", self.frame.map_or(Value::Null, string)),
            ("boundElements", Value::Array(self.bound)),
        ]
    }
}

/// Which element of a node a place in the scene holds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The element of the cell itself.
    Main,
    /// The text of a rectangle, ellipse, diamond or edge.
    Label,
}

/// Gives ids in the order the elements are written: one already given gets `-2`,
/// `-3`, ... added, the first that is free.
#[derive(Default)]
struct Ids {
    given: HashSet<String>,
    /// For an id that was taken: the number to try next.
    next: HashMap<String, u64>,
}

impl Ids {
    fn give(&mut self, wanted: String) -> String {
        if self.given.insert(wanted.clone()) {
            return wanted;
        }
        let mut n = self.next.get(&wanted).copied().unwrap_or(2);
        loop {
            let candidate = format!("{wanted}-{n}");
            n += 1;
            if self.given.insert(candidate.clone()) {
                self.next.insert(wanted, n);
                return candidate;
            }
        }
    }
}

/// What a shape is, by the first rule that fits; with the notes of the rule. A
/// drawn shape comes back as a rectangle with its name in `drawn`.
fn classify(
    el: &Element,
    parent_is_layer: bool,
    text: &str,
    notes: &mut Vec<(u8, String)>,
    drawn: &mut Option<String>,
) -> (Kind, Option<(String, String)>) {
    let style = &el.style;
    if style.has_token("group") {
        return (Kind::GroupCell, None);
    }
    if flag(style, "container") && parent_is_layer && style.get("rotation").is_none() {
        return (Kind::Frame, None);
    }
    if style.has_token("text") {
        let kind = if text.is_empty() {
            Kind::EmptyText
        } else {
            Kind::Text
        };
        return (kind, None);
    }
    let shape = style.get("shape");
    if style.has_token("image") || shape == Some("image") {
        return match style.get("image").and_then(image_data) {
            Some(image) => (Kind::Image, Some(image)),
            None => {
                notes.push((RANK_IMAGE, "image is not embedded".to_owned()));
                (Kind::Rectangle, None)
            }
        };
    }
    // The `shape` key wins over a token, as in draw.io (fourth round, ruling 12).
    if shape == Some("ellipse") || (shape.is_none() && style.has_token("ellipse")) {
        return (Kind::Ellipse, None);
    }
    if shape == Some("rhombus") || (shape.is_none() && style.has_token("rhombus")) {
        return (Kind::Diamond, None);
    }
    let name = shape.or_else(|| {
        OTHER_SHAPES
            .iter()
            .copied()
            .find(|token| style.has_token(token))
    });
    // With a name the shape is a drawn shape (rule 9): a picture when one can be
    // made, else a rectangle.
    *drawn = name.map(name_in_note);
    (Kind::Rectangle, None)
}

/// The cells that are read, in depth-first order, with what each is on its own.
fn read<'a>(
    page: &'a Page,
    fonts: &dyn Fn() -> &'a Fonts,
    left_out: &mut Vec<(usize, String)>,
) -> Vec<Node<'a>> {
    let cells = page.elements();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); cells.len()];
    for (i, cell) in cells.iter().enumerate() {
        if let Some(parent) = cell.parent.as_deref().and_then(|p| page.position(p)) {
            children[parent].push(i);
        }
    }
    let Some(root) = page.root.as_deref().and_then(|r| page.position(r)) else {
        return Vec::new();
    };
    let offset_of = |cell: usize, before: Point| match &cells[cell].geometry {
        Some(g) => Point::new(before.x + finite(g.x), before.y + finite(g.y)),
        None => before,
    };

    enum Step {
        Enter {
            cell: usize,
            parent: Option<usize>,
            offset: Point,
            frame: Option<usize>,
        },
        Leave(usize),
    }

    let mut seen = vec![false; cells.len()];
    seen[root] = true;
    let mut steps: Vec<Step> = Vec::new();
    let root_offset = offset_of(root, Point::ZERO);
    for &layer in children[root].iter().rev() {
        if seen[layer] {
            continue;
        }
        seen[layer] = true;
        if !cells[layer].visible {
            continue;
        }
        let offset = offset_of(layer, root_offset);
        for &cell in children[layer].iter().rev() {
            steps.push(Step::Enter {
                cell,
                parent: None,
                offset,
                frame: None,
            });
        }
    }
    // The layers were pushed last to first and each layer's cells last to first, so
    // the first cell of the first layer is on top.

    let mut nodes: Vec<Node> = Vec::new();
    while let Some(step) = steps.pop() {
        let (cell, parent, offset, frame) = match step {
            Step::Leave(node) => {
                nodes[node].end = nodes.len();
                continue;
            }
            Step::Enter {
                cell,
                parent,
                offset,
                frame,
            } => (cell, parent, offset, frame),
        };
        if seen[cell] {
            continue;
        }
        seen[cell] = true;
        let el = &cells[cell];
        if !el.visible || el.kind == ElementKind::Structural {
            continue;
        }
        let index = nodes.len();
        let mut node = Node {
            file: cell,
            el,
            kind: Kind::Edge,
            end: index + 1,
            parent,
            offset,
            frame,
            bounds: Bounds::default(),
            text: String::new(),
            image: None,
            picture: None,
            path: Vec::new(),
            attached: [None, None],
            left_out: false,
            below: false,
            notes: Vec::new(),
        };
        if el.kind == ElementKind::Shape
            && parent.is_some_and(|p| nodes[p].el.kind == ElementKind::Edge)
        {
            node.kind = Kind::EdgeLabel;
            node.left_out = true;
            left_out.push((cell, "label cell of an edge is not exported".to_owned()));
            nodes.push(node);
            continue;
        }
        let (text, formatting) = label::text(&el.label, flag(&el.style, "html"));
        if el.kind == ElementKind::Shape {
            let mut drawn = None;
            let (kind, image) = classify(el, parent.is_none(), &text, &mut node.notes, &mut drawn);
            node.kind = kind;
            node.image = image;
            node.bounds = shape_bounds(el, offset);
            if let Some(name) = drawn {
                // A picture needs a width and a height above 0 as the file has
                // them: a negative size made positive stays a rectangle.
                let positive = el.geometry.as_ref().is_some_and(|g| {
                    round2(finite(g.width)) > 0.0 && round2(finite(g.height)) > 0.0
                });
                // A label over the limit of a picture is not laid out at all
                // (fourth round, ruling 3). Nor is one with so many characters to
                // draw that their outlines cannot fit in a picture: each takes more
                // than twenty bytes, and laying them out takes seconds (ruling 4
                // leaves labels over 100,000 characters open).
                let drawn_label = el.style.get("noLabel") != Some("1");
                let short = el.label.len() <= picture::MAX_BYTES
                    && !(drawn_label
                        && text
                            .chars()
                            .filter(|c| !c.is_whitespace())
                            .nth(picture::MAX_GLYPHS)
                            .is_some());
                node.picture = if positive && short {
                    picture::draw(
                        el,
                        node.bounds,
                        angle(&el.style) != 0.0,
                        &page.settings,
                        fonts(),
                    )
                } else {
                    None
                };
                let as_what = if node.picture.is_some() {
                    node.kind = Kind::Drawn;
                    "an image"
                } else {
                    "a rectangle"
                };
                node.note(RANK_SHAPE, format!("shape {name} drawn as {as_what}"));
            }
        }
        match node.kind {
            Kind::GroupCell => node.notes.clear(),
            Kind::EmptyText => {
                node.left_out = true;
                node.notes.clear();
                left_out.push((cell, "empty text".to_owned()));
            }
            Kind::Image | Kind::Drawn => {
                // The label of a drawn shape is in its picture, where the SVG
                // export draws one.
                let shown = node.picture.as_ref().is_some_and(|p| p.shows_label);
                if !text.is_empty() && !shown {
                    node.note(
                        RANK_IMAGE_LABEL,
                        "label of an image is not exported".to_owned(),
                    );
                }
            }
            _ => {
                if formatting {
                    node.note(RANK_FORMATTING, "label formatting is not kept".to_owned());
                }
                node.text = text;
            }
        }
        let below_frame = if node.kind == Kind::Frame {
            Some(index)
        } else {
            frame
        };
        nodes.push(node);
        steps.push(Step::Leave(index));
        let below_offset = offset_of(cell, offset);
        for &child in children[cell].iter().rev() {
            steps.push(Step::Enter {
                cell: child,
                parent: Some(index),
                offset: below_offset,
                frame: below_frame,
            });
        }
    }
    nodes
}

/// The paths of the edges; an edge with no usable point at an end is left out.
fn paths(page: &Page, nodes: &mut [Node], left_out: &mut Vec<(usize, String)>) {
    let mut node_of: HashMap<usize, usize> = HashMap::new();
    for (n, node) in nodes.iter().enumerate() {
        node_of.insert(node.file, n);
    }
    for n in 0..nodes.len() {
        if nodes[n].kind != Kind::Edge {
            continue;
        }
        let el = nodes[n].el;
        let offset = nodes[n].offset;
        let absolute = |p: Point| {
            Point::new(
                round2(finite(p.x) + offset.x),
                round2(finite(p.y) + offset.y),
            )
        };
        let attach = |id: &Option<String>| {
            let cell = page.position(id.as_deref()?)?;
            let other = *node_of.get(&cell)?;
            nodes[other].kind.takes_edges().then_some(other)
        };
        let attached = [attach(&el.source), attach(&el.target)];
        let geometry = el.geometry.as_ref();
        let free = [
            geometry.and_then(|g| g.source_point).map(absolute),
            geometry.and_then(|g| g.target_point).map(absolute),
        ];
        // Where an end stands for its neighbour: the centre of its shape, else its
        // point.
        let stand = |side: usize| match attached[side] {
            Some(shape) => Some(nodes[shape].bounds.centre()),
            None => free[side],
        };
        let (Some(source), Some(target)) = (stand(0), stand(1)) else {
            nodes[n].left_out = true;
            nodes[n].notes.clear();
            left_out.push((nodes[n].file, "no points".to_owned()));
            continue;
        };
        let waypoints: Vec<Point> = geometry.map_or_else(Vec::new, |g| {
            g.points.iter().copied().map(absolute).collect()
        });
        let end = |side: usize, own: Point, near: Point| match attached[side] {
            Some(shape) => {
                let p = leave(nodes[shape].bounds, near);
                Point::new(round2(p.x), round2(p.y))
            }
            None => own,
        };
        let mut path = Vec::with_capacity(waypoints.len() + 2);
        path.push(end(0, source, waypoints.first().copied().unwrap_or(target)));
        path.extend(waypoints.iter().copied());
        path.push(end(1, target, waypoints.last().copied().unwrap_or(source)));
        nodes[n].path = path;
        nodes[n].attached = attached;
    }
}

/// The scene for a page.
///
/// The pictures of drawn shapes are set in `fonts`; without them the bundled fonts
/// are loaded when the first picture is drawn.
pub(crate) fn build(page: &Page, fonts: Option<&Fonts>) -> Exported {
    let bundled = OnceCell::new();
    let fonts = || fonts.unwrap_or_else(|| bundled.get_or_init(Fonts::bundled));
    let mut left_out: Vec<(usize, String)> = Vec::new();
    let mut nodes = read(page, &fonts, &mut left_out);
    paths(page, &mut nodes, &mut left_out);

    // Which cells have a cell below them that gives an element.
    for n in (0..nodes.len()).rev() {
        if nodes[n].gives() || nodes[n].below {
            if let Some(parent) = nodes[n].parent {
                nodes[parent].below = true;
            }
        }
    }

    // The order: depth first, a text after its shape or edge, a frame after the last
    // element in it.
    let mut places: Vec<(usize, Part)> = Vec::new();
    let mut open_frame: Option<usize> = None;
    for n in 0..nodes.len() {
        if let Some(frame) = open_frame {
            if n >= nodes[frame].end {
                places.push((frame, Part::Main));
                open_frame = None;
            }
        }
        let node = &nodes[n];
        match node.kind {
            Kind::Frame => open_frame = Some(n),
            _ if !node.gives() => {}
            Kind::Text | Kind::Image | Kind::Drawn => places.push((n, Part::Main)),
            _ => {
                places.push((n, Part::Main));
                if !node.text.is_empty() {
                    places.push((n, Part::Label));
                }
            }
        }
    }
    if let Some(frame) = open_frame {
        places.push((frame, Part::Main));
    }

    // The ids, in the order written.
    let mut ids = Ids::default();
    let mut main_id: Vec<String> = vec![String::new(); nodes.len()];
    let mut label_id: Vec<String> = vec![String::new(); nodes.len()];
    for &(n, part) in &places {
        match part {
            Part::Main => {
                let el = nodes[n].el;
                let wanted = attribute(el, "excalidrawId")
                    .filter(|id| !id.is_empty())
                    .unwrap_or(&el.id);
                main_id[n] = ids.give(wanted.to_owned());
            }
            Part::Label => label_id[n] = ids.give(format!("{}-label", main_id[n])),
        }
    }

    // The groups of each element, nearest first.
    let mut groups: Vec<Vec<&str>> = vec![Vec::new(); nodes.len()];
    {
        let mut around: Vec<usize> = Vec::new();
        for (n, node) in nodes.iter().enumerate() {
            while around.last().is_some_and(|&a| n >= nodes[a].end) {
                around.pop();
            }
            if node.gives() && node.kind != Kind::Frame {
                let own = (node.kind.can_group() && node.below).then_some(n);
                groups[n] = own
                    .into_iter()
                    .chain(around.iter().rev().copied())
                    .map(|g| nodes[g].el.id.as_str())
                    .collect();
            }
            if node.kind.can_group() {
                around.push(n);
            }
        }
    }

    // The arrows bound to each shape, in the order written.
    let is_arrow = |node: &Node| {
        let (start, end) = markers(&node.el.style);
        start != "none" || end != "none"
    };
    let mut arrows: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (n, node) in nodes.iter().enumerate() {
        if node.kind == Kind::Edge && node.gives() && is_arrow(node) {
            for shape in node.attached.into_iter().flatten() {
                if arrows[shape].last() != Some(&n) {
                    arrows[shape].push(n);
                }
            }
        }
    }

    // The elements.
    let mut elements: Vec<Value> = Vec::with_capacity(places.len());
    let mut files: Vec<(String, Value)> = Vec::new();
    let mut bad_colour = vec![false; nodes.len()];
    let mut heads: Vec<(usize, u8, String)> = Vec::new();
    for &(n, part) in &places {
        let node = &nodes[n];
        let style = &node.el.style;
        let frame = node.frame.map(|f| main_id[f].as_str());
        let bound = |with_text: bool| {
            let mut bound = Vec::new();
            if with_text {
                bound.push(object(vec![
                    ("id", string(&label_id[n])),
                    ("type", string("text")),
                ]));
            }
            for &arrow in &arrows[n] {
                bound.push(object(vec![
                    ("id", string(&main_id[arrow])),
                    ("type", string("arrow")),
                ]));
            }
            bound
        };
        let seed = |id: &str| kept_seed(node.el).unwrap_or_else(|| f64::from(fnv1a(id)));
        let bad = &mut bad_colour[n];

        if part == Part::Label || node.kind == Kind::Text {
            // A text element: the cell itself, or the text of a shape or an edge.
            let own = part == Part::Main;
            let edge = node.kind == Kind::Edge;
            let id = if own { &main_id[n] } else { &label_id[n] };
            let size = font_size(style);
            let bounds = if own {
                node.bounds
            } else {
                let lines = node.text.split('\n').count();
                let longest = node
                    .text
                    .split('\n')
                    .map(|line| line.chars().count())
                    .max()
                    .unwrap_or(0);
                let width = 0.6 * size * longest as f64;
                let height = 1.25 * size * lines as f64;
                let centre = if edge {
                    halfway(&node.path)
                } else {
                    node.bounds.centre()
                };
                Bounds {
                    x: round2(centre.x - width / 2.0),
                    y: round2(centre.y - height / 2.0),
                    width: round2(width),
                    height: round2(height),
                }
            };
            let container = if own || (edge && !is_arrow(node)) {
                Value::Null
            } else {
                string(&main_id[n])
            };
            let align = match style.get("align") {
                Some(v @ ("left" | "center" | "right")) => v,
                _ if own => "left",
                _ => "center",
            };
            let vertical = match style.get("verticalAlign") {
                Some(v @ ("top" | "middle" | "bottom")) => v,
                _ if own => "top",
                _ => "middle",
            };
            let mut members = Common {
                id,
                kind: "text",
                bounds,
                angle: if edge { 0.0 } else { angle(style) },
                look: Look::fixed(
                    &colour(style.get("fontColor"), BLACK, bad),
                    1.0,
                    opacity(style),
                ),
                seed: if own { seed(id) } else { f64::from(fnv1a(id)) },
                link: if own { kept_link(node.el) } else { Value::Null },
                groups: &groups[n],
                frame,
                bound: if own { bound(false) } else { Vec::new() },
            }
            .members();
            members.extend([
                ("text", string(&node.text)),
                ("originalText", string(&node.text)),
                ("lineHeight", Value::Number(1.25)),
                (
                    "autoResize",
                    Value::Bool(!(own && style.get("whiteSpace") == Some("wrap"))),
                ),
                ("fontSize", Value::Number(size)),
                (
                    "fontFamily",
                    Value::Number(font_family(style.get("fontFamily"))),
                ),
                ("textAlign", string(align)),
                ("verticalAlign", string(vertical)),
                ("containerId", container),
            ]);
            elements.push(object(members));
            continue;
        }

        let id = &main_id[n];
        let has_text = !node.text.is_empty();
        match node.kind {
            Kind::Frame => {
                let mut members = Common {
                    id,
                    kind: "frame",
                    bounds: node.bounds,
                    angle: 0.0,
                    look: Look::fixed("#bbbbbb", 2.0, 100.0),
                    seed: seed(id),
                    link: kept_link(node.el),
                    groups: &[],
                    frame: None,
                    bound: Vec::new(),
                }
                .members();
                members.push((
                    "name",
                    if has_text {
                        string(&node.text)
                    } else {
                        Value::Null
                    },
                ));
                elements.push(object(members));
            }
            Kind::Image => {
                let (mime, data) = node.image.clone().unwrap_or_default();
                let flip = |key: &str| Value::Number(if flag(style, key) { -1.0 } else { 1.0 });
                let mut members = Common {
                    id,
                    kind: "image",
                    bounds: node.bounds,
                    angle: angle(style),
                    look: Look::fixed(TRANSPARENT, 1.0, opacity(style)),
                    seed: seed(id),
                    link: kept_link(node.el),
                    groups: &groups[n],
                    frame,
                    bound: bound(false),
                }
                .members();
                members.extend([
                    ("fileId", string(id)),
                    ("status", string("saved")),
                    ("scale", Value::Array(vec![flip("flipH"), flip("flipV")])),
                    ("crop", Value::Null),
                ]);
                elements.push(object(members));
                files.push((
                    id.clone(),
                    object(vec![
                        ("id", string(id)),
                        ("mimeType", string(&mime)),
                        (
                            "dataURL",
                            Value::String(format!("data:{mime};base64,{data}")),
                        ),
                        ("created", Value::Number(1.0)),
                    ]),
                ));
            }
            Kind::Drawn => {
                let Some(picture) = &node.picture else {
                    continue;
                };
                let mut members = Common {
                    id,
                    kind: "image",
                    bounds: picture.bounds,
                    angle: angle(style),
                    look: Look::fixed(TRANSPARENT, 1.0, opacity(style)),
                    seed: seed(id),
                    link: kept_link(node.el),
                    groups: &groups[n],
                    frame,
                    bound: bound(false),
                }
                .members();
                members.extend([
                    ("fileId", string(id)),
                    ("status", string("saved")),
                    (
                        "scale",
                        Value::Array(vec![Value::Number(1.0), Value::Number(1.0)]),
                    ),
                    ("crop", Value::Null),
                ]);
                elements.push(object(members));
                let data = base64::engine::general_purpose::STANDARD.encode(&picture.svg);
                files.push((
                    id.clone(),
                    object(vec![
                        ("id", string(id)),
                        ("mimeType", string("image/svg+xml")),
                        (
                            "dataURL",
                            Value::String(format!("data:image/svg+xml;base64,{data}")),
                        ),
                        ("created", Value::Number(1.0)),
                    ]),
                ));
            }
            Kind::Ellipse | Kind::Diamond | Kind::Rectangle => {
                let rounded = flag(style, "rounded");
                let (kind, roundness) = match node.kind {
                    Kind::Ellipse => ("ellipse", None),
                    Kind::Diamond => ("diamond", rounded.then_some(2.0)),
                    _ => ("rectangle", rounded.then_some(3.0)),
                };
                let look = Look {
                    stroke: colour(style.get("strokeColor"), BLACK, bad),
                    background: colour(style.get("fillColor"), WHITE, bad),
                    fill_style: fill_style(style),
                    stroke_width: stroke_width(style),
                    stroke_style: stroke_style(style),
                    roughness: roughness(style),
                    opacity: opacity(style),
                    roundness,
                };
                elements.push(object(
                    Common {
                        id,
                        kind,
                        bounds: node.bounds,
                        angle: angle(style),
                        look,
                        seed: seed(id),
                        link: kept_link(node.el),
                        groups: &groups[n],
                        frame,
                        bound: bound(has_text),
                    }
                    .members(),
                ));
            }
            _ => {
                // An edge.
                let path = &node.path;
                let first = path[0];
                let (mut right, mut bottom) = (first.x, first.y);
                let (mut left, mut top) = (first.x, first.y);
                for p in path {
                    left = left.min(p.x);
                    top = top.min(p.y);
                    right = right.max(p.x);
                    bottom = bottom.max(p.y);
                }
                let arrow = is_arrow(node);
                let (start, end) = markers(style);
                let filled = |key: &str| style.f64(key) != Some(0.0);
                let mut head = |marker: &str, key: &str, rank: u8| {
                    let (head, unknown) = arrowhead(marker, filled(key));
                    if unknown {
                        heads.push((
                            n,
                            rank,
                            format!("arrowhead {} drawn as an arrow", name_in_note(marker)),
                        ));
                    }
                    head.map_or(Value::Null, string)
                };
                let start_head = head(start, "startFill", RANK_START_HEAD);
                let end_head = head(end, "endFill", RANK_END_HEAD);
                if style.get("edgeStyle").is_some() && path.len() == 2 {
                    heads.push((n, RANK_ROUTE, "route drawn straight".to_owned()));
                }
                let binding = |side: usize| match node.attached[side] {
                    Some(shape) if arrow => object(vec![
                        ("elementId", string(&main_id[shape])),
                        ("focus", Value::Number(0.0)),
                        ("gap", Value::Number(1.0)),
                    ]),
                    _ => Value::Null,
                };
                let look = Look {
                    stroke: colour(style.get("strokeColor"), BLACK, bad),
                    background: TRANSPARENT.to_owned(),
                    fill_style: "solid",
                    stroke_width: stroke_width(style),
                    stroke_style: stroke_style(style),
                    roughness: roughness(style),
                    opacity: opacity(style),
                    roundness: (flag(style, "curved") && path.len() >= 3).then_some(2.0),
                };
                let mut members = Common {
                    id,
                    kind: if arrow { "arrow" } else { "line" },
                    bounds: Bounds {
                        x: first.x,
                        y: first.y,
                        width: round2(right - left),
                        height: round2(bottom - top),
                    },
                    angle: 0.0,
                    look,
                    seed: seed(id),
                    link: kept_link(node.el),
                    groups: &groups[n],
                    frame,
                    bound: if arrow && has_text {
                        vec![object(vec![
                            ("id", string(&label_id[n])),
                            ("type", string("text")),
                        ])]
                    } else {
                        Vec::new()
                    },
                }
                .members();
                members.extend([
                    (
                        "points",
                        Value::Array(
                            path.iter()
                                .map(|p| {
                                    Value::Array(vec![
                                        Value::Number(round2(p.x - first.x)),
                                        Value::Number(round2(p.y - first.y)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("lastCommittedPoint", Value::Null),
                    ("startBinding", binding(0)),
                    ("endBinding", binding(1)),
                    ("startArrowhead", start_head),
                    ("endArrowhead", end_head),
                    ("elbowed", Value::Bool(false)),
                ]);
                elements.push(object(members));
            }
        }
    }
    for (n, rank, reason) in heads {
        nodes[n].note(rank, reason);
    }
    for (n, bad) in bad_colour.into_iter().enumerate() {
        if bad {
            nodes[n].note(RANK_COLOUR, "colour not understood".to_owned());
        }
    }

    // The notes, in document order of their cells.
    let mut notes: Vec<(usize, u8, String)> = left_out
        .into_iter()
        .map(|(cell, reason)| {
            let id = in_note(&page.elements()[cell].id);
            (cell, 0, format!("left out {id}: {reason}"))
        })
        .collect();
    for node in &nodes {
        if node.left_out {
            continue;
        }
        let id = in_note(&node.el.id);
        for (rank, reason) in &node.notes {
            notes.push((node.file, *rank, format!("approximated {id}: {reason}")));
        }
    }
    notes.sort_by_key(|(cell, rank, _)| (*cell, *rank));

    let background = page
        .settings
        .background
        .as_deref()
        .and_then(hex)
        .unwrap_or_else(|| WHITE.to_owned());
    let scene = object(vec![
        ("type", string("excalidraw")),
        ("version", Value::Number(2.0)),
        ("source", string("diagrove")),
        ("elements", Value::Array(elements)),
        (
            "appState",
            object(vec![
                ("viewBackgroundColor", Value::String(background)),
                ("gridSize", Value::Null),
            ]),
        ),
        ("files", Value::Object(files)),
    ]);
    let mut text = String::new();
    json::write(&scene, &mut text);
    Exported {
        scene: text,
        notes: notes.into_iter().map(|(_, _, line)| line).collect(),
    }
}
