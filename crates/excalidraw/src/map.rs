//! From a scene to the page (07, "Elements read", "What each element becomes",
//! "Notes").
//!
//! The work goes in passes over the elements, each linear in the size of the scene:
//! which elements are read, what each one is on its own (points, box, image data),
//! which texts are labels, which groups and frames hold what, the order of the cells
//! and their IDs, and last the cells themselves.

use std::collections::HashMap;
use std::f64::consts::PI;

use diagrove_geom::Point;
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;

use crate::json::Value;
use crate::text::{arrowhead, attribute, colour, font_family, in_note, label, number, round2};
use crate::Imported;

/// A number member above this in size takes its default.
const LARGEST: f64 = 1e9;
const STROKE: &str = "#1e1e1e";
const NO_COLOUR: &str = "none";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// rectangle, stickynote
    Rectangle,
    Ellipse,
    Diamond,
    Text,
    Line,
    Arrow,
    Freedraw,
    Image,
    /// frame, magicframe
    Frame,
    /// embeddable, iframe
    Embed,
}

impl Kind {
    fn of(name: &str) -> Option<Kind> {
        Some(match name {
            "rectangle" | "stickynote" => Kind::Rectangle,
            "ellipse" => Kind::Ellipse,
            "diamond" => Kind::Diamond,
            "text" => Kind::Text,
            "line" => Kind::Line,
            "arrow" => Kind::Arrow,
            "freedraw" => Kind::Freedraw,
            "image" => Kind::Image,
            "frame" | "magicframe" => Kind::Frame,
            "embeddable" | "iframe" => Kind::Embed,
            _ => return None,
        })
    }

    fn is_edge(self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow | Kind::Freedraw)
    }

    /// Whether a text can be this element's label.
    fn takes_text(self) -> bool {
        matches!(
            self,
            Kind::Rectangle | Kind::Ellipse | Kind::Diamond | Kind::Arrow
        )
    }
}

/// A number that is not above 1e9 in size.
fn bounded(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) if n.abs() <= LARGEST => Some(*n),
        _ => None,
    }
}

/// The members of one element, each with its default.
#[derive(Clone, Copy)]
struct Members<'a>(&'a Value);

impl<'a> Members<'a> {
    fn get(self, key: &str) -> Option<&'a Value> {
        self.0.get(key)
    }

    fn num(self, key: &str, default: f64) -> f64 {
        bounded(self.get(key)).unwrap_or(default)
    }

    fn str(self, key: &str) -> Option<&'a str> {
        self.get(key).and_then(Value::as_str)
    }

    fn is_true(self, key: &str) -> bool {
        self.get(key) == Some(&Value::Bool(true))
    }

    fn has_object(self, key: &str) -> bool {
        self.get(key).is_some_and(Value::is_object)
    }

    /// A colour member: its value, or the default when it is missing or not a
    /// string; a string that is not a colour also gives the default and sets `bad`.
    fn colour(self, key: &str, default: &str, bad: &mut bool) -> String {
        match self.str(key) {
            Some(s) => colour(s).unwrap_or_else(|| {
                *bad = true;
                default.to_owned()
            }),
            None => default.to_owned(),
        }
    }

    /// `None` for no roundness, else the radius factor's source: its `type` and
    /// `value` when they are numbers.
    fn roundness(self) -> Option<(Option<f64>, Option<f64>)> {
        match self.get("roundness") {
            Some(r @ Value::Object(_)) => {
                let number = |key| match r.get(key) {
                    Some(Value::Number(n)) => Some(*n),
                    _ => None,
                };
                Some((number("type"), number("value")))
            }
            Some(Value::Null) => None,
            _ => (self.str("strokeSharpness") == Some("round")).then_some((Some(2.0), None)),
        }
    }

    /// An arrowhead member: a string, or `None` for JSON null; `default` when the
    /// member is missing or of another type.
    fn head(self, key: &str, default: Option<&'static str>) -> Option<&'a str> {
        match self.get(key) {
            Some(Value::String(s)) => Some(s),
            Some(Value::Null) => None,
            _ => default,
        }
    }

    /// `text` and `originalText`, each defaulting to the other, or empty.
    fn texts(self) -> (&'a str, &'a str) {
        let text = self.str("text");
        let original = self.str("originalText");
        (
            text.or(original).unwrap_or(""),
            original.or(text).unwrap_or(""),
        )
    }

    /// The outermost group: the last entry of `groupIds`.
    fn group(self) -> Option<&'a str> {
        self.get("groupIds")
            .and_then(Value::as_array)?
            .iter()
            .rev()
            .find_map(Value::as_str)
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
    fn around(points: &[Point]) -> Bounds {
        let mut min = points[0];
        let mut max = points[0];
        for p in points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        Bounds {
            x: min.x,
            y: min.y,
            width: max.x - min.x,
            height: max.y - min.y,
        }
    }

    fn union(self, other: Bounds) -> Bounds {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Bounds {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }

    fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }
}

/// An element that is read: it has an id of its own and a known type.
struct Item<'a> {
    /// Place in the scene's array, from 0.
    pos: usize,
    id: &'a str,
    el: Members<'a>,
    kind: Kind,
    left_out: bool,
    /// For edges: the points in page coordinates.
    points: Vec<Point>,
    bounds: Bounds,
    /// For images: the URL in the style.
    image: String,
    /// For texts: the item this text is the label of.
    container: Option<usize>,
    /// The text that is this item's label.
    text: Option<usize>,
    /// The group cell this item is a member of.
    group: Option<usize>,
    /// The ID of the item's cell, once the order is known.
    cell: Option<String>,
}

impl Item<'_> {
    fn is_cell(&self) -> bool {
        !self.left_out && self.container.is_none()
    }

    fn is_shape(&self) -> bool {
        self.is_cell() && !self.kind.is_edge()
    }
}

struct Group {
    members: Vec<usize>,
    frame: Option<usize>,
    bounds: Bounds,
    cell: String,
}

#[derive(Clone, Copy)]
enum Node {
    Item(usize),
    Group(usize),
}

#[derive(Clone, Copy)]
enum Parent {
    Layer,
    Frame(usize),
    Group(usize),
}

/// Notes with their element's place and their rank within one element.
struct Notes(Vec<(usize, u8, String)>);

impl Notes {
    fn left_out(&mut self, pos: usize, id: &str, reason: &str) {
        self.0
            .push((pos, 0, format!("left out {}: {reason}", in_note(id))));
    }

    fn approximated(&mut self, item: &Item, rank: u8, reason: &str) {
        self.0.push((
            item.pos,
            rank,
            format!("approximated {}: {reason}", in_note(item.id)),
        ));
    }
}

const RANK_ARC: u8 = 1;
const RANK_EMBED: u8 = 2;
const RANK_CROP: u8 = 3;
const RANK_LINE_FILL: u8 = 4;
const RANK_COLOUR: u8 = 5;

/// The keys of one style, in the order they are added.
#[derive(Default)]
struct Keys(String);

impl Keys {
    fn token(&mut self, token: &str) {
        self.0.push_str(token);
        self.0.push(';');
    }

    fn set(&mut self, key: &str, value: &str) {
        self.0.push_str(key);
        self.0.push('=');
        self.0.push_str(value);
        self.0.push(';');
    }

    fn num(&mut self, key: &str, value: f64) {
        self.set(key, &number(value));
    }

    fn style(self) -> Style {
        Style::parse(&self.0)
    }
}

/// The points of a line, arrow or freedraw in page coordinates, turned by the
/// element's angle about the centre of their box.
fn edge_points(el: Members) -> Vec<Point> {
    let x = el.num("x", 0.0);
    let y = el.num("y", 0.0);
    let mut points: Vec<Point> = el
        .get("points")
        .and_then(Value::as_array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|entry| match entry.as_array()? {
            [px, py] => Some(Point::new(x + bounded(Some(px))?, y + bounded(Some(py))?)),
            _ => None,
        })
        .collect();
    let angle = el.num("angle", 0.0);
    if angle != 0.0 && !points.is_empty() {
        let b = Bounds::around(&points);
        let cx = b.x + b.width / 2.0;
        let cy = b.y + b.height / 2.0;
        let (sin, cos) = angle.sin_cos();
        for p in &mut points {
            let dx = p.x - cx;
            let dy = p.y - cy;
            *p = Point::new(cx + (dx * cos - dy * sin), cy + (dx * sin + dy * cos));
        }
    }
    points
}

/// The box of a shape: a negative width or height is made positive by moving the
/// corner.
fn shape_bounds(el: Members) -> Bounds {
    let mut b = Bounds {
        x: el.num("x", 0.0),
        y: el.num("y", 0.0),
        width: el.num("width", 0.0),
        height: el.num("height", 0.0),
    };
    if b.width < 0.0 {
        b.x += b.width;
        b.width = -b.width;
    }
    if b.height < 0.0 {
        b.y += b.height;
        b.height = -b.height;
    }
    b
}

/// `data:<mime>,<data>` for a file's `data:<mime>;base64,<data>`.
fn image_url(file: Option<&Value>) -> Option<String> {
    let url = file?.get("dataURL")?.as_str()?;
    let rest = url.strip_prefix("data:")?;
    let (mime, data) = rest.split_once(";base64,")?;
    let subtype = mime.strip_prefix("image/")?;
    let mime_ok = !subtype.is_empty()
        && subtype.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-')
        });
    let data_ok = !data.is_empty()
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    (mime_ok && data_ok).then(|| format!("data:{mime},{data}"))
}

pub(crate) fn build(scene: &Value) -> Imported {
    let elements = scene
        .get("elements")
        .and_then(Value::as_array)
        .unwrap_or(&[]);
    let mut files: HashMap<&str, &Value> = HashMap::new();
    if let Some(Value::Object(members)) = scene.get("files") {
        for (name, file) in members {
            files.insert(name, file);
        }
    }
    let background = scene
        .get("appState")
        .and_then(|a| a.get("viewBackgroundColor"))
        .and_then(Value::as_str)
        .and_then(colour)
        .filter(|c| c != NO_COLOUR);

    let mut notes = Notes(Vec::new());

    // Which elements are read, and what each is on its own.
    let mut items: Vec<Item> = Vec::new();
    // Every id of an element that is not deleted, with its item when it is read.
    let mut by_id: HashMap<&str, Option<usize>> = HashMap::new();
    for (pos, value) in elements.iter().enumerate() {
        let Some(id) = value.get("id").and_then(Value::as_str) else {
            notes
                .0
                .push((pos, 0, format!("left out element {}: no id", pos + 1)));
            continue;
        };
        let el = Members(value);
        if el.is_true("isDeleted") {
            continue;
        }
        if by_id.contains_key(id) {
            notes.left_out(pos, id, "duplicate id");
            continue;
        }
        let Some(kind) = el.str("type").and_then(Kind::of) else {
            by_id.insert(id, None);
            let given: String = el
                .str("type")
                .filter(|t| !t.is_empty())
                .unwrap_or("?")
                .chars()
                .take(40)
                .collect();
            notes.left_out(
                pos,
                id,
                &format!("unknown element type {}", in_note(&given)),
            );
            continue;
        };
        by_id.insert(id, Some(items.len()));
        let mut item = Item {
            pos,
            id,
            el,
            kind,
            left_out: false,
            points: Vec::new(),
            bounds: Bounds::default(),
            image: String::new(),
            container: None,
            text: None,
            group: None,
            cell: None,
        };
        if kind.is_edge() {
            item.points = edge_points(el);
            if item.points.is_empty() {
                item.left_out = true;
                notes.left_out(pos, id, "no points");
            } else {
                item.bounds = Bounds::around(&item.points);
            }
        } else {
            item.bounds = shape_bounds(el);
            if kind == Kind::Image {
                let file = el.str("fileId").and_then(|f| files.get(f).copied());
                match image_url(file) {
                    Some(url) => item.image = url,
                    None => {
                        item.left_out = true;
                        notes.left_out(pos, id, "image data missing");
                    }
                }
            }
        }
        items.push(item);
    }
    let item_of = |id: Option<&str>| id.and_then(|id| by_id.get(id).copied().flatten());

    // Which texts are labels: the first text naming a container takes it.
    for t in 0..items.len() {
        if items[t].kind != Kind::Text {
            continue;
        }
        let Some(c) = item_of(items[t].el.str("containerId")) else {
            continue;
        };
        if items[c].kind.takes_text() && !items[c].left_out && items[c].text.is_none() {
            items[c].text = Some(t);
            items[t].container = Some(c);
        }
    }

    // Groups: the cells sharing an outermost group, when there are two or more.
    let frame_of =
        |item: &Item| item_of(item.el.str("frameId")).filter(|&f| items[f].kind == Kind::Frame);
    let mut groups: Vec<Group> = Vec::new();
    {
        let mut by_group: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut names: Vec<&str> = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if !item.is_cell() || item.kind == Kind::Frame {
                continue;
            }
            if let Some(name) = item.el.group() {
                let members = by_group.entry(name).or_default();
                if members.is_empty() {
                    names.push(name);
                }
                members.push(i);
            }
        }
        for name in names {
            let members = by_group.remove(name).unwrap_or_default();
            if members.len() < 2 {
                continue;
            }
            let bounds = members[1..]
                .iter()
                .fold(items[members[0]].bounds, |b, &m| b.union(items[m].bounds));
            groups.push(Group {
                frame: frame_of(&items[members[0]]),
                members,
                bounds,
                cell: String::new(),
            });
        }
    }
    let frames: Vec<Option<usize>> = items
        .iter()
        .map(|item| {
            if item.kind == Kind::Frame {
                None
            } else {
                frame_of(item)
            }
        })
        .collect();
    for (g, group) in groups.iter().enumerate() {
        for &m in &group.members {
            items[m].group = Some(g);
        }
    }

    // The order: parents first, siblings by the smallest scene position below them.
    let mut top: Vec<(usize, Node)> = Vec::new();
    let mut in_frame: HashMap<usize, Vec<(usize, Node)>> = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        if !item.is_cell() || item.group.is_some() {
            continue;
        }
        match frames[i] {
            Some(f) => in_frame
                .entry(f)
                .or_default()
                .push((item.pos, Node::Item(i))),
            None => top.push((item.pos, Node::Item(i))),
        }
    }
    for (g, group) in groups.iter().enumerate() {
        let place = items[group.members[0]].pos;
        match group.frame {
            Some(f) => in_frame.entry(f).or_default().push((place, Node::Group(g))),
            None => top.push((place, Node::Group(g))),
        }
    }
    for children in in_frame.values_mut() {
        children.sort_by_key(|(place, _)| *place);
    }
    for (place, node) in &mut top {
        if let Node::Item(i) = node {
            if let Some((first, _)) = in_frame.get(i).and_then(|c| c.first()) {
                *place = (*place).min(*first);
            }
        }
    }
    top.sort_by_key(|(place, _)| *place);

    let mut order: Vec<(Node, Parent)> = Vec::new();
    for &(_, node) in &top {
        order.push((node, Parent::Layer));
        match node {
            Node::Group(g) => {
                order.extend(
                    groups[g]
                        .members
                        .iter()
                        .map(|&m| (Node::Item(m), Parent::Group(g))),
                );
            }
            Node::Item(f) => {
                for &(_, child) in in_frame.get(&f).map_or(&[][..], Vec::as_slice) {
                    order.push((child, Parent::Frame(f)));
                    if let Node::Group(g) = child {
                        order.extend(
                            groups[g]
                                .members
                                .iter()
                                .map(|&m| (Node::Item(m), Parent::Group(g))),
                        );
                    }
                }
            }
        }
    }
    for (n, (node, _)) in order.iter().enumerate() {
        let id = format!("x{}", n + 1);
        match *node {
            Node::Item(i) => items[i].cell = Some(id),
            Node::Group(g) => groups[g].cell = id,
        }
    }

    // The cells.
    let mut page = Page::new("excalidraw".to_owned(), "Page-1".to_owned());
    page.settings.background = background.clone();
    page.root = Some("0".to_owned());
    page.push(blank("0".to_owned(), None, ElementKind::Structural));
    page.push(blank(
        "1".to_owned(),
        Some("0".to_owned()),
        ElementKind::Structural,
    ));
    let writer = Writer {
        items: &items,
        by_id: &by_id,
        label_background: background.as_deref().unwrap_or("#ffffff"),
    };
    for &(node, parent) in &order {
        let (parent_id, origin) = match parent {
            Parent::Layer => ("1".to_owned(), Point::ZERO),
            Parent::Frame(f) => (
                items[f].cell.clone().unwrap_or_default(),
                items[f].bounds.origin(),
            ),
            Parent::Group(g) => (groups[g].cell.clone(), groups[g].bounds.origin()),
        };
        let element = match node {
            Node::Group(g) => {
                let group = &groups[g];
                Element {
                    style: Style::parse("group"),
                    geometry: Some(box_geometry(group.bounds, origin)),
                    connectable: false,
                    ..blank(group.cell.clone(), Some(parent_id), ElementKind::Shape)
                }
            }
            Node::Item(i) => writer.cell(i, parent_id, origin, &mut notes),
        };
        page.push(element);
    }

    notes.0.sort_by_key(|(pos, rank, _)| (*pos, *rank));
    Imported {
        document: Document {
            pages: vec![page],
            passthrough: Vec::new(),
        },
        notes: notes.0.into_iter().map(|(_, _, line)| line).collect(),
    }
}

fn blank(id: String, parent: Option<String>, kind: ElementKind) -> Element {
    Element {
        id,
        parent,
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

fn box_geometry(bounds: Bounds, origin: Point) -> Geometry {
    Geometry {
        x: round2(bounds.x - origin.x),
        y: round2(bounds.y - origin.y),
        width: round2(bounds.width),
        height: round2(bounds.height),
        ..Geometry::default()
    }
}

fn relative(p: Point, origin: Point) -> Point {
    Point::new(round2(p.x - origin.x), round2(p.y - origin.y))
}

struct Writer<'a> {
    items: &'a [Item<'a>],
    by_id: &'a HashMap<&'a str, Option<usize>>,
    /// Behind an arrow's label: the page background, or white.
    label_background: &'a str,
}

impl Writer<'_> {
    /// The cell of item `i`.
    fn cell(&self, i: usize, parent: String, origin: Point, notes: &mut Notes) -> Element {
        let item = &self.items[i];
        let el = item.el;
        let mut keys = Keys::default();
        let mut text = String::new();
        // Set when a colour of this element is not understood.
        let mut bad = false;

        match item.kind {
            Kind::Rectangle | Kind::Ellipse | Kind::Diamond | Kind::Embed => {
                match item.kind {
                    Kind::Rectangle => match el.roundness() {
                        None => keys.set("rounded", "0"),
                        Some(roundness) => {
                            keys.set("rounded", "1");
                            keys.set("absoluteArcSize", "1");
                            keys.num("arcSize", 2.0 * radius(roundness, item.bounds));
                        }
                    },
                    Kind::Ellipse => {
                        keys.token("ellipse");
                        if el.has_object("arc") {
                            notes.approximated(
                                item,
                                RANK_ARC,
                                "ellipse arc drawn as a whole ellipse",
                            );
                        }
                    }
                    Kind::Diamond => {
                        keys.token("rhombus");
                        keys.set("rounded", if el.roundness().is_some() { "1" } else { "0" });
                    }
                    _ => {
                        keys.set("rounded", "0");
                        notes.approximated(item, RANK_EMBED, "embed drawn as a box with its link");
                        text = label(el.str("link").unwrap_or(""));
                    }
                }
                keys.set("whiteSpace", "wrap");
                keys.set("html", "1");
                keys.set("strokeColor", &el.colour("strokeColor", STROKE, &mut bad));
                let fill = el.colour("backgroundColor", NO_COLOUR, &mut bad);
                keys.set("fillColor", &fill);
                keys.num("strokeWidth", el.num("strokeWidth", 2.0));
                if fill != NO_COLOUR {
                    keys.set(
                        "fillStyle",
                        match el.get("fillStyle") {
                            Some(Value::String(s)) => match s.as_str() {
                                "cross-hatch" => "cross-hatch",
                                "zigzag" => "zigzag",
                                "solid" => "solid",
                                _ => "hachure",
                            },
                            _ => "solid",
                        },
                    );
                }
                dash(&mut keys, el);
                if item.kind != Kind::Embed {
                    sketch(&mut keys, el);
                }
                opacity(&mut keys, el);
                rotation(&mut keys, el);
                if let Some(t) = item.text {
                    let t = &self.items[t];
                    text = label(t.el.texts().1);
                    self.font(&mut keys, t, notes);
                    align(&mut keys, t.el, "center", "middle");
                }
            }
            Kind::Text => {
                keys.token("text");
                keys.set("html", "1");
                keys.set("strokeColor", NO_COLOUR);
                keys.set("fillColor", NO_COLOUR);
                self.font(&mut keys, item, notes);
                align(&mut keys, el, "left", "top");
                opacity(&mut keys, el);
                rotation(&mut keys, el);
                let fixed = el.get("autoResize") == Some(&Value::Bool(false));
                if fixed {
                    keys.set("whiteSpace", "wrap");
                }
                let (shown, original) = el.texts();
                text = label(if fixed { original } else { shown });
            }
            Kind::Image => {
                keys.set("shape", "image");
                keys.set("imageAspect", "0");
                keys.set("image", &item.image);
                keys.set("html", "1");
                let scale = el.get("scale").and_then(Value::as_array).unwrap_or(&[]);
                let negative =
                    |n: usize| matches!(scale.get(n), Some(Value::Number(v)) if *v < 0.0);
                if negative(0) {
                    keys.set("flipH", "1");
                }
                if negative(1) {
                    keys.set("flipV", "1");
                }
                opacity(&mut keys, el);
                rotation(&mut keys, el);
                if el.has_object("crop") {
                    notes.approximated(item, RANK_CROP, "image crop is not kept");
                }
            }
            Kind::Frame => {
                for (key, value) in [
                    ("rounded", "0"),
                    ("whiteSpace", "wrap"),
                    ("html", "1"),
                    ("container", "1"),
                    ("collapsible", "0"),
                    ("fillColor", "none"),
                    ("strokeColor", "#bbbbbb"),
                    ("strokeWidth", "2"),
                    ("align", "left"),
                    ("verticalAlign", "bottom"),
                    ("labelPosition", "center"),
                    ("verticalLabelPosition", "top"),
                    ("fontColor", "#999999"),
                    ("fontSize", "14"),
                ] {
                    keys.set(key, value);
                }
                text = label(el.str("name").unwrap_or(""));
            }
            Kind::Line | Kind::Arrow | Kind::Freedraw => {
                let freedraw = item.kind == Kind::Freedraw;
                let several = item.points.len() >= 3;
                keys.set("rounded", "0");
                keys.set("html", "1");
                keys.set("strokeColor", &el.colour("strokeColor", STROKE, &mut bad));
                let width = el.num("strokeWidth", 2.0);
                keys.num("strokeWidth", if freedraw { 2.5 * width } else { width });
                dash(&mut keys, el);
                opacity(&mut keys, el);
                let curved =
                    several && (freedraw || (el.roundness().is_some() && !el.is_true("elbowed")));
                if curved {
                    keys.set("curved", "1");
                }
                if !freedraw {
                    sketch(&mut keys, el);
                }
                let (start, end) = if freedraw {
                    (None, None)
                } else {
                    let default_end = (item.kind == Kind::Arrow).then_some("arrow");
                    (
                        el.head("startArrowhead", None),
                        el.head("endArrowhead", default_end),
                    )
                };
                let (marker, fill) = arrowhead(start);
                keys.set("startArrow", marker);
                keys.num("startFill", f64::from(fill));
                let (marker, fill) = arrowhead(end);
                keys.set("endArrow", marker);
                keys.num("endFill", f64::from(fill));
                if item.kind == Kind::Line
                    && el.colour("backgroundColor", NO_COLOUR, &mut bad) != NO_COLOUR
                    && several
                {
                    notes.approximated(item, RANK_LINE_FILL, "fill of a line is not kept");
                }
                if let Some(t) = item.text {
                    let t = &self.items[t];
                    text = label(t.el.texts().1);
                    self.font(&mut keys, t, notes);
                    keys.set("labelBackgroundColor", self.label_background);
                }
            }
        }
        if bad {
            notes.approximated(item, RANK_COLOUR, "colour not understood");
        }

        let mut metadata = vec![("excalidrawId".to_owned(), attribute(item.id))];
        if let Some(Value::Number(seed)) = el.get("seed") {
            if seed.fract() == 0.0 && seed.abs() <= 9_007_199_254_740_992.0 {
                metadata.push(("excalidrawSeed".to_owned(), format!("{}", *seed as i64)));
            }
        }
        if let Some(link) = el.str("link") {
            if ["http://", "https://", "mailto:"]
                .iter()
                .any(|p| link.starts_with(p))
            {
                metadata.push(("link".to_owned(), attribute(link)));
            }
        }

        let id = item.cell.clone().unwrap_or_default();
        if item.kind.is_edge() {
            let last = item.points.len() - 1;
            let (source, target) = if item.kind == Kind::Freedraw {
                (None, None)
            } else {
                (self.bound(i, "startBinding"), self.bound(i, "endBinding"))
            };
            Element {
                label: text,
                style: keys.style(),
                geometry: Some(Geometry {
                    relative: true,
                    source_point: Some(relative(item.points[0], origin)),
                    target_point: Some(relative(item.points[last], origin)),
                    points: item.points[1..last.max(1)]
                        .iter()
                        .map(|&p| relative(p, origin))
                        .collect(),
                    ..Geometry::default()
                }),
                source,
                target,
                metadata,
                ..blank(id, Some(parent), ElementKind::Edge)
            }
        } else {
            Element {
                label: text,
                style: keys.style(),
                geometry: Some(box_geometry(item.bounds, origin)),
                metadata,
                ..blank(id, Some(parent), ElementKind::Shape)
            }
        }
    }

    /// The cell an end of edge `i` is bound to: another element that became a shape.
    fn bound(&self, i: usize, member: &str) -> Option<String> {
        let id = self.items[i].el.get(member)?.get("elementId")?.as_str()?;
        let j = self.by_id.get(id).copied().flatten()?;
        let other = &self.items[j];
        (j != i && other.is_shape())
            .then(|| other.cell.clone())
            .flatten()
    }

    /// The font keys a text gives to the cell it is shown in.
    fn font(&self, keys: &mut Keys, text: &Item, notes: &mut Notes) {
        let mut bad = false;
        keys.num("fontSize", text.el.num("fontSize", 20.0));
        keys.set(
            "fontColor",
            &text.el.colour("strokeColor", STROKE, &mut bad),
        );
        keys.set("fontFamily", font_family(text.el.num("fontFamily", 5.0)));
        if bad {
            notes.approximated(text, RANK_COLOUR, "colour not understood");
        }
    }
}

/// `r` of a rounded rectangle.
fn radius((kind, value): (Option<f64>, Option<f64>), bounds: Bounds) -> f64 {
    let least = bounds.width.min(bounds.height);
    if kind == Some(3.0) {
        let fixed = value.filter(|v| *v > 0.0).unwrap_or(32.0);
        if least > 4.0 * fixed {
            return fixed;
        }
    }
    0.25 * least
}

fn dash(keys: &mut Keys, el: Members) {
    let width = el.num("strokeWidth", 2.0);
    let pattern = match el.str("strokeStyle") {
        Some("dashed") => format!("8 {}", number(8.0 + width)),
        Some("dotted") => format!("1.5 {}", number(6.0 + width)),
        _ => return,
    };
    keys.set("dashed", "1");
    keys.set("fixDash", "1");
    keys.set("dashPattern", &pattern);
}

fn sketch(keys: &mut Keys, el: Members) {
    keys.set("sketch", "1");
    keys.set("curveFitting", "1");
    keys.num("jiggle", el.num("roughness", 1.0));
}

fn opacity(keys: &mut Keys, el: Members) {
    let held = el.num("opacity", 100.0).clamp(0.0, 100.0);
    if held < 100.0 {
        keys.num("opacity", held);
    }
}

fn rotation(keys: &mut Keys, el: Members) {
    let degrees = number((el.num("angle", 0.0) * 180.0 / PI).rem_euclid(360.0));
    if degrees != "0" && degrees != "360" {
        keys.set("rotation", &degrees);
    }
}

fn align(keys: &mut Keys, text: Members, across: &'static str, down: &'static str) {
    keys.set(
        "align",
        match text.str("textAlign") {
            Some(v @ ("left" | "center" | "right")) => v,
            _ => across,
        },
    );
    keys.set(
        "verticalAlign",
        match text.str("verticalAlign") {
            Some(v @ ("top" | "middle" | "bottom")) => v,
            _ => down,
        },
    );
}
