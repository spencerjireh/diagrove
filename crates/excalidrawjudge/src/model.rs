//! The judge's own reading of 07 "Contract (M6, first round): import": from a scene
//! (JSON) to the cells and notes the contract asks for. Written from the contract and
//! Excalidraw's published file format; it shares no code with `diagrove-excalidraw`.
//!
//! The same code is the stand-in `diagrove` of the seeded faults: `Ctx::fault` bends
//! one rule at a time.

use crate::fault::Faulty;
use crate::num;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

pub struct Ctx {
    pub fault: Faulty,
    /// Expected numbers may stand for two texts (see `num`); off for the stand-in.
    pub alts: bool,
}

impl Ctx {
    pub fn expecting() -> Ctx {
        Ctx {
            fault: Faulty(None),
            alts: true,
        }
    }

    fn on(&self, name: &str) -> bool {
        self.fault.on(name)
    }

    fn write(&self, v: f64, turned: bool) -> String {
        if self.on("number-three-decimals") {
            let t = format!("{:.3}", v);
            let t = t.trim_end_matches('0').trim_end_matches('.');
            return if t == "-0" { "0".into() } else { t.into() };
        }
        if self.on("number-half-even") {
            let t = format!("{:.2}", v);
            let t = t.trim_end_matches('0').trim_end_matches('.');
            return if t == "-0" { "0".into() } else { t.into() };
        }
        if self.on("number-trailing-zeros") {
            return format!("{:.2}", v);
        }
        if self.on("number-truncated") {
            return num::round2((v * 100.0).trunc() / 100.0);
        }
        if self.alts {
            num::expect(v, turned)
        } else {
            num::round2(v)
        }
    }

    fn n(&self, v: f64) -> String {
        self.write(v, false)
    }

    /// A number that comes out of a turn.
    fn nt(&self, v: f64) -> String {
        self.write(v, true)
    }

    /// A coordinate or size of a geometry.
    fn g(&self, v: f64, turned: bool) -> String {
        if self.on("geometry-rounded-whole") {
            return num::round2(v.round());
        }
        self.write(v, turned)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Of {
    pub id: String,
    pub seed: Option<String>,
    pub link: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub id: String,
    /// The element the cell comes from; none for a group cell.
    pub of: Option<Of>,
    pub label: String,
    /// Tokens (no value) and keys.
    pub style: Vec<(String, Option<String>)>,
    pub edge: bool,
    pub parent: String,
    pub source: Option<String>,
    pub target: Option<String>,
    /// x, y, width, height of a shape.
    pub bbox: [String; 4],
    /// Of an edge: source point, waypoints, target point.
    pub points: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub background: Option<String>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, Default)]
pub struct Converted {
    pub page: Page,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Rect,
    Ellipse,
    Diamond,
    Text,
    Line,
    Arrow,
    Freedraw,
    Image,
    Frame,
    Embed,
}

impl Kind {
    fn is_edge(self) -> bool {
        matches!(self, Kind::Line | Kind::Arrow | Kind::Freedraw)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Parent {
    Layer,
    Frame(usize),
    Group(usize),
}

struct Item<'a> {
    pos: usize,
    id: &'a str,
    m: &'a Map<String, Value>,
    kind: Kind,
    left: bool,
    /// For a text: the container it is the label of.
    bound_to: Option<usize>,
    /// For a container: its text.
    text: Option<usize>,
    pts: Vec<(f64, f64)>,
    url: Option<String>,
    /// Absolute box: of a shape before rotation, of an edge around its points.
    bx: [f64; 4],
    parent: Parent,
}

impl Item<'_> {
    fn is_cell(&self) -> bool {
        !self.left && self.bound_to.is_none()
    }
}

struct Group {
    members: Vec<usize>,
    bx: [f64; 4],
    frame: Option<usize>,
    place: usize,
}

#[derive(Clone, Copy)]
enum Node {
    El(usize),
    Gr(usize),
}

struct Style(Vec<(String, Option<String>)>);

impl Style {
    fn tok(&mut self, t: &str) {
        self.0.push((t.to_owned(), None));
    }
    fn kv(&mut self, k: &str, v: impl Into<String>) {
        self.0.push((k.to_owned(), Some(v.into())));
    }
}

fn number(cx: &Ctx, m: &Map<String, Value>, key: &str, default: f64) -> f64 {
    match m.get(key) {
        Some(Value::Number(n)) => match n.as_f64() {
            Some(v) if v.abs() <= 1e9 || (cx.on("huge-number-kept") && v.is_finite()) => v,
            _ => default,
        },
        Some(Value::String(s)) if cx.on("wrong-type-number-parsed") => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(default),
        _ => default,
    }
}

fn string<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    m.get(key).and_then(Value::as_str)
}

/// A colour as the contract writes it: `none` or lower-case `#rrggbb`.
pub fn colour(s: &str) -> Option<String> {
    if s == "transparent" {
        return Some("none".to_owned());
    }
    let hex = s.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    match hex.len() {
        3 | 4 => Some(format!(
            "#{}",
            hex[..3].chars().flat_map(|c| [c, c]).collect::<String>()
        )),
        6 | 8 => Some(format!("#{}", &hex[..6])),
        _ => None,
    }
}

fn faulty_colour(cx: &Ctx, s: &str) -> Option<String> {
    let good = colour(s)?;
    if s == "transparent" {
        return Some(if cx.on("transparent-kept") {
            "transparent".to_owned()
        } else {
            good
        });
    }
    let hex = &s[1..];
    if cx.on("colour-case-kept") && matches!(hex.len(), 6) {
        return Some(s.to_owned());
    }
    if cx.on("colour-short-kept") && hex.len() == 3 {
        return Some(s.to_ascii_lowercase());
    }
    if cx.on("colour-alpha-kept") && hex.len() == 8 {
        return Some(s.to_ascii_lowercase());
    }
    if cx.on("colour-short-alpha-bad") && hex.len() == 4 {
        return None;
    }
    Some(good)
}

/// The colour of a member; counts in `bad` a string that is not understood.
fn member_colour(
    cx: &Ctx,
    m: &Map<String, Value>,
    key: &str,
    default: &str,
    bad: &mut usize,
) -> String {
    let default = if key == "strokeColor" && cx.on("default-stroke-black") {
        "#000000"
    } else {
        default
    };
    let fallback = colour(default).unwrap_or_default();
    match m.get(key) {
        Some(Value::String(s)) => match faulty_colour(cx, s) {
            Some(c) => c,
            None => {
                *bad += 1;
                if cx.on("bad-colour-kept") {
                    s.replace(';', "")
                } else if cx.on("bad-colour-none") {
                    "none".to_owned()
                } else {
                    fallback
                }
            }
        },
        _ => fallback,
    }
}

/// A label's HTML.
pub fn html_label(cx: &Ctx, s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' if !cx.on("label-not-escaped") => out.push_str("&amp;"),
            '<' if !cx.on("label-not-escaped") => out.push_str("&lt;"),
            '>' if !cx.on("label-not-escaped") => out.push_str("&gt;"),
            '"' if cx.on("label-quote-escaped") => out.push_str("&quot;"),
            '\r' => {
                let crlf = chars.peek() == Some(&'\n');
                if crlf && !cx.on("label-crlf-double") {
                    chars.next();
                }
                if !crlf && cx.on("label-cr-dropped") {
                    continue;
                }
                out.push_str(if cx.on("label-newline-kept") {
                    "\n"
                } else {
                    "<br>"
                });
            }
            '\n' => out.push_str(if cx.on("label-newline-kept") {
                "\n"
            } else {
                "<br>"
            }),
            c if c.is_control() => {
                if cx.on("label-controls-kept") {
                    out.push(' ');
                }
            }
            '\u{fffe}' | '\u{ffff}' if !cx.on("label-noncharacters-kept") => {}
            c => out.push(c),
        }
    }
    out
}

fn note_id(cx: &Ctx, id: &str) -> String {
    let body: String = id
        .chars()
        .map(|c| {
            if c.is_control() {
                if cx.on("note-id-controls-kept") {
                    ' '
                } else {
                    '?'
                }
            } else {
                c
            }
        })
        .collect();
    if cx.on("note-id-quoted") {
        format!("\"{body}\"")
    } else {
        body
    }
}

fn font_family(cx: &Ctx, m: &Map<String, Value>) -> String {
    let default = if cx.on("default-font-family-virgil") {
        1.0
    } else {
        5.0
    };
    let v = number(cx, m, "fontFamily", default);
    if cx.on("font-family-number") {
        return cx.n(v);
    }
    let mut n = if v.fract() == 0.0 { v as i64 } else { 0 };
    if cx.on("font-table-shifted") {
        n = match n {
            6 => 7,
            7 => 6,
            n => n,
        };
    }
    match n {
        1 => "Virgil",
        2 => "Helvetica",
        3 => "Cascadia",
        5 => "Excalifont",
        6 => "Nunito",
        7 => "Lilita One",
        8 => "Comic Shanns",
        9 => "Liberation Sans",
        10 => "Assistant",
        _ if cx.on("font-unknown-helvetica") => "Helvetica",
        _ => "Excalifont",
    }
    .to_owned()
}

fn one_of<'a>(m: &'a Map<String, Value>, key: &str, allowed: &[&str], default: &'a str) -> &'a str {
    match string(m, key) {
        Some(s) if allowed.contains(&s) => s,
        _ => default,
    }
}

/// `text` and `originalText`, each falling back to the other.
fn texts<'a>(cx: &Ctx, m: &'a Map<String, Value>) -> (&'a str, &'a str) {
    let t = string(m, "text");
    let o = string(m, "originalText");
    let text = if cx.on("text-no-fallback") {
        t.unwrap_or("")
    } else {
        t.or(o).unwrap_or("")
    };
    (text, o.or(t).unwrap_or(""))
}

/// Marker and fill of an arrowhead.
fn marker(cx: &Ctx, head: Option<&str>) -> (&'static str, u8) {
    let Some(h) = head else { return ("none", 0) };
    let h = match h {
        "cardinality_zero_or_one" if cx.on("arrowhead-er-swapped") => "cardinality_zero_or_many",
        "cardinality_zero_or_many" if cx.on("arrowhead-er-swapped") => "cardinality_zero_or_one",
        "cardinality_exactly_one" if cx.on("arrowhead-exactly-one") => "cardinality_one",
        h => h,
    };
    if cx.on("arrowhead-crowfoot-unknown") && h.starts_with("crowfoot_") {
        return ("open", 0);
    }
    let outline_fill = u8::from(cx.on("arrowhead-outline-filled"));
    match h {
        "arrow" => ("open", 0),
        "bar" => {
            if cx.on("arrowhead-bar-block") {
                ("block", 0)
            } else {
                ("baseDash", 0)
            }
        }
        "circle" => ("oval", 1),
        "dot" => ("oval", u8::from(!cx.on("arrowhead-dot-hollow"))),
        "circle_outline" => ("oval", outline_fill),
        "triangle" => {
            if cx.on("arrowhead-triangle-open") {
                ("open", 0)
            } else {
                ("block", 1)
            }
        }
        "triangle_outline" => ("block", outline_fill),
        "diamond" => ("diamond", 1),
        "diamond_outline" => ("diamond", outline_fill),
        "cardinality_one" | "crowfoot_one" => ("ERone", 0),
        "cardinality_many" | "crowfoot_many" => ("ERmany", 0),
        "cardinality_one_or_many" | "crowfoot_one_or_many" => ("ERoneToMany", 0),
        "cardinality_exactly_one" => ("ERmandOne", 0),
        "cardinality_zero_or_one" => ("ERzeroToOne", 0),
        "cardinality_zero_or_many" => ("ERzeroToMany", 0),
        _ if cx.on("arrowhead-unknown-none") => ("none", 0),
        _ => ("open", 0),
    }
}

/// An arrowhead member: a string, a JSON null (none), or missing or of another type
/// (the default).
fn arrowhead<'a>(
    cx: &Ctx,
    m: &'a Map<String, Value>,
    key: &str,
    default: Option<&'a str>,
) -> Option<&'a str> {
    match m.get(key) {
        Some(Value::String(s)) => Some(s),
        Some(Value::Null) if !cx.on("null-arrowhead-default") => None,
        _ => default,
    }
}

/// The URL of an image's file, or none when the data is missing.
fn image_url(
    cx: &Ctx,
    m: &Map<String, Value>,
    files: Option<&Map<String, Value>>,
) -> Option<String> {
    let file = string(m, "fileId")?;
    let url = files?.get(file)?.get("dataURL")?.as_str()?;
    let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let kind = mime.strip_prefix("image/");
    let mime_ok = match kind {
        Some(k) => {
            !k.is_empty()
                && k.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'.' | b'+' | b'-')
                        || (cx.on("image-mime-upper") && b.is_ascii_uppercase())
                })
        }
        None => cx.on("image-mime-any") && !mime.contains([';', ',']) && !mime.is_empty(),
    };
    if !mime_ok {
        return None;
    }
    if data.is_empty() && !cx.on("image-empty-data") {
        return None;
    }
    let data_ok = data
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
    if !data_ok && !(cx.on("image-data-loose") && !data.contains(';')) {
        return None;
    }
    Some(if cx.on("image-url-base64-kept") {
        format!("data:{mime};base64,{data}")
    } else {
        format!("data:{mime},{data}")
    })
}

/// The absolute points of a line, arrow or freedraw.
fn edge_points(cx: &Ctx, m: &Map<String, Value>) -> Vec<(f64, f64)> {
    let x = number(cx, m, "x", 0.0);
    let y = number(cx, m, "y", 0.0);
    let (ox, oy) = if cx.on("points-not-offset") {
        (0.0, 0.0)
    } else {
        (x, y)
    };
    let mut pts = Vec::new();
    if let Some(list) = m.get("points").and_then(Value::as_array) {
        for p in list {
            let pair = p
                .as_array()
                .filter(|a| a.len() == 2 || (cx.on("point-extra-members-kept") && a.len() > 2))
                .and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)))
                .filter(|(a, b)| (a.abs() <= 1e9 && b.abs() <= 1e9) || cx.on("huge-point-kept"));
            match pair {
                Some((px, py)) => pts.push((ox + px, oy + py)),
                None if cx.on("bad-point-zero") => pts.push((ox, oy)),
                None => {}
            }
        }
    }
    let angle = number(cx, m, "angle", 0.0);
    if pts.is_empty() || angle == 0.0 || cx.on("points-not-turned") {
        return pts;
    }
    let b = bounds(&pts);
    let (cx0, cy0) = if cx.on("points-turned-about-origin") {
        (x, y)
    } else {
        (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)
    };
    let angle = if cx.on("points-turned-backwards") {
        -angle
    } else {
        angle
    };
    let (sin, cos) = angle.sin_cos();
    pts.iter()
        .map(|(px, py)| {
            let (dx, dy) = (px - cx0, py - cy0);
            (cx0 + dx * cos - dy * sin, cy0 + dx * sin + dy * cos)
        })
        .collect()
}

fn bounds(pts: &[(f64, f64)]) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (x, y) in pts {
        x0 = x0.min(*x);
        y0 = y0.min(*y);
        x1 = x1.max(*x);
        y1 = y1.max(*y);
    }
    if pts.is_empty() {
        return [0.0; 4];
    }
    [x0, y0, x1 - x0, y1 - y0]
}

fn union(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let x0 = a[0].min(b[0]);
    let y0 = a[1].min(b[1]);
    let x1 = (a[0] + a[2]).max(b[0] + b[2]);
    let y1 = (a[1] + a[3]).max(b[1] + b[3]);
    [x0, y0, x1 - x0, y1 - y0]
}

/// The box of a turned rectangle.
fn turned_box(b: [f64; 4], angle: f64) -> [f64; 4] {
    let (cx0, cy0) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
    let (sin, cos) = angle.sin_cos();
    let corners: Vec<(f64, f64)> = [
        (b[0], b[1]),
        (b[0] + b[2], b[1]),
        (b[0], b[1] + b[3]),
        (b[0] + b[2], b[1] + b[3]),
    ]
    .iter()
    .map(|(px, py)| {
        let (dx, dy) = (px - cx0, py - cy0);
        (cx0 + dx * cos - dy * sin, cy0 + dx * sin + dy * cos)
    })
    .collect();
    bounds(&corners)
}

fn shape_box(cx: &Ctx, m: &Map<String, Value>) -> [f64; 4] {
    let mut x = number(cx, m, "x", 0.0);
    let mut y = number(cx, m, "y", 0.0);
    let mut w = number(cx, m, "width", 0.0);
    let mut h = number(cx, m, "height", 0.0);
    if cx.on("negative-size-kept") {
        return [x, y, w, h];
    }
    if w < 0.0 {
        if !cx.on("negative-size-abs-only") {
            x += w;
        }
        w = -w;
    }
    if h < 0.0 {
        if !cx.on("negative-size-abs-only") {
            y += h;
        }
        h = -h;
    }
    [x, y, w, h]
}

fn stroke_width(cx: &Ctx, m: &Map<String, Value>) -> f64 {
    let default = if cx.on("default-stroke-width-1") {
        1.0
    } else {
        2.0
    };
    number(cx, m, "strokeWidth", default)
}

fn dash_keys(cx: &Ctx, st: &mut Style, m: &Map<String, Value>, width: f64) {
    let pattern = |first: &str, gap: f64| {
        if cx.on("dash-pattern-fixed") {
            format!("{first} {}", cx.n(gap - width))
        } else {
            format!("{first} {}", cx.n(gap))
        }
    };
    let style = string(m, "strokeStyle").unwrap_or("solid");
    let style = if style == "dotted" && cx.on("dotted-as-dashed") {
        "dashed"
    } else {
        style
    };
    match style {
        "dashed" | "dotted" => {
            st.kv("dashed", "1");
            if !cx.on("dash-no-fix") {
                st.kv("fixDash", "1");
            }
            if style == "dashed" {
                st.kv("dashPattern", pattern("8", 8.0 + width));
            } else {
                st.kv("dashPattern", pattern("1.5", 6.0 + width));
            }
        }
        _ => {
            if cx.on("dash-on-solid") {
                st.kv("dashed", "0");
            }
        }
    }
}

fn sketch_keys(cx: &Ctx, st: &mut Style, m: &Map<String, Value>) {
    let default = if cx.on("default-roughness-0") {
        0.0
    } else {
        1.0
    };
    let roughness = number(cx, m, "roughness", default);
    if cx.on("sketch-off-at-zero") && roughness == 0.0 {
        return;
    }
    st.kv("sketch", "1");
    if !cx.on("curve-fitting-missing") {
        st.kv("curveFitting", "1");
    }
    st.kv(
        "jiggle",
        if cx.on("jiggle-fixed") {
            "1".to_owned()
        } else {
            cx.n(roughness)
        },
    );
}

fn opacity_key(cx: &Ctx, st: &mut Style, m: &Map<String, Value>) {
    let mut v = match m.get("opacity") {
        Some(Value::Number(_)) => number(cx, m, "opacity", 100.0),
        Some(_) if cx.on("default-opacity-0") => 0.0,
        _ => number(cx, m, "opacity", 100.0),
    };
    if !cx.on("opacity-unclamped") {
        v = v.clamp(0.0, 100.0);
    }
    if v < 100.0 || cx.on("opacity-always") || (cx.on("opacity-unclamped") && v != 100.0) {
        if cx.on("opacity-fraction") {
            st.kv("opacity", cx.n(v / 100.0));
        } else {
            st.kv("opacity", cx.n(v));
        }
    }
}

fn rotation_key(cx: &Ctx, st: &mut Style, m: &Map<String, Value>) {
    let angle = number(cx, m, "angle", 0.0);
    if cx.on("rotation-radians") {
        if angle != 0.0 {
            st.kv("rotation", cx.n(angle));
        }
        return;
    }
    let raw = angle * 180.0 / std::f64::consts::PI;
    let deg = if cx.on("rotation-not-wrapped") {
        raw
    } else {
        raw.rem_euclid(360.0)
    };
    let text = num::round2(deg);
    if text == "0" || text == "360" {
        if cx.on("rotation-zero-written") {
            st.kv("rotation", "0");
        }
        return;
    }
    st.kv("rotation", cx.nt(deg));
}

/// Whether the element has a roundness: `Some(Some(o))` for an object, `Some(None)`
/// for the legacy member, which counts when `roundness` is missing or is neither an
/// object nor null.
fn roundness<'a>(cx: &Ctx, m: &'a Map<String, Value>) -> Option<Option<&'a Map<String, Value>>> {
    let legacy = string(m, "strokeSharpness") == Some("round") && !cx.on("sharpness-ignored");
    match m.get("roundness") {
        Some(Value::Object(o)) => Some(Some(o)),
        Some(Value::Null) => (legacy && cx.on("sharpness-over-null")).then_some(None),
        None => legacy.then_some(None),
        Some(_) => (legacy && !cx.on("sharpness-missing-only")).then_some(None),
    }
}

/// The corner radius of a rounded rectangle.
fn radius(cx: &Ctx, round: Option<&Map<String, Value>>, w: f64, h: f64) -> f64 {
    let least = if cx.on("radius-raw-sizes") {
        w.min(h)
    } else {
        w.abs().min(h.abs())
    };
    let kind = round.and_then(|o| o.get("type")).and_then(Value::as_f64);
    let adaptive = kind == Some(3.0) || (cx.on("proportional-as-adaptive") && kind == Some(2.0));
    if !adaptive {
        return 0.25 * least;
    }
    let default = if cx.on("adaptive-default-16") {
        16.0
    } else {
        32.0
    };
    let f = match round.and_then(|o| o.get("value")).and_then(Value::as_f64) {
        Some(v) if v > 0.0 || (cx.on("adaptive-value-any") && v != 0.0) => v,
        _ => default,
    };
    let cutoff = if cx.on("adaptive-cutoff-2f") {
        2.0 * f
    } else {
        4.0 * f
    };
    if least > cutoff || cx.on("adaptive-always-fixed") {
        f
    } else {
        0.25 * least
    }
}

/// The font keys a text gives its container or itself.
fn font_keys(cx: &Ctx, st: &mut Style, t: &Map<String, Value>, bad: &mut usize) {
    let default = if cx.on("default-font-size-16") {
        16.0
    } else {
        20.0
    };
    if !cx.on("bound-font-size-missing") || t.get("containerId").is_none() {
        st.kv("fontSize", cx.n(number(cx, t, "fontSize", default)));
    }
    if !cx.on("font-colour-missing") {
        st.kv(
            "fontColor",
            member_colour(cx, t, "strokeColor", "#1e1e1e", bad),
        );
    } else {
        member_colour(cx, t, "strokeColor", "#1e1e1e", bad);
    }
    st.kv("fontFamily", font_family(cx, t));
}

/// A seed that is an integer: whole and at most 2^53 in size. The number is taken as
/// the double it reads as, so `9007199254740993` (not a double) is 2^53 and kept, and
/// the next double above, `9007199254740994`, is not.
fn seed_text(cx: &Ctx, v: &Value) -> Option<String> {
    const MOST: f64 = 9_007_199_254_740_992.0;
    let Value::Number(n) = v else { return None };
    let f = n.as_f64()?;
    if cx.on("seed-1e9-rule") && f.abs() > 1e9 {
        return None;
    }
    if f.fract() != 0.0 {
        return cx.on("seed-any-number").then(|| n.to_string());
    }
    let most = if cx.on("seed-above-2-53-kept") {
        MOST * 2.0
    } else {
        MOST
    };
    if f.abs() > most || (f.abs() == MOST && cx.on("seed-2-53-dropped")) {
        return None;
    }
    if !(n.is_i64() || n.is_u64()) && cx.on("seed-float-refused") {
        return None;
    }
    Some(format!("{}", f as i64))
}

/// A text for `excalidrawId` or `link`: control characters, U+FFFE and U+FFFF as `?`.
fn attribute_text(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// The ID of a written cell; the layer's for one that was not written.
fn ident(ids: &HashMap<usize, String>, i: usize) -> String {
    ids.get(&i).cloned().unwrap_or_else(|| "1".to_owned())
}

const SCENE_TYPES: [&str; 2] = ["excalidraw", "excalidraw/clipboard"];

/// The cells and notes of a scene, or why it cannot be read.
pub fn convert(scene: &Value, cx: &Ctx) -> Result<Converted, String> {
    let empty = Vec::new();
    let top_owned;
    let top = match scene {
        Value::Object(m) => m,
        Value::Array(a) if cx.on("top-array-accepted") => {
            let mut m = Map::new();
            m.insert("elements".to_owned(), Value::Array(a.clone()));
            top_owned = m;
            &top_owned
        }
        _ => return Err("the scene is not an object".to_owned()),
    };
    if let Some(t) = top.get("type") {
        let known = t.as_str().is_some_and(|s| {
            SCENE_TYPES.contains(&s) && !(cx.on("clipboard-refused") && s == SCENE_TYPES[1])
        });
        if !known && !cx.on("type-unchecked") {
            return Err("the scene has another type".to_owned());
        }
    }
    let elements = match top.get("elements").and_then(Value::as_array) {
        Some(a) => a,
        None if cx.on("elements-missing-empty") => &empty,
        None => return Err("the scene has no elements".to_owned()),
    };
    let files = top.get("files").and_then(Value::as_object);
    let view = top
        .get("appState")
        .and_then(|a| a.get("viewBackgroundColor"))
        .and_then(Value::as_str);
    let background = view.and_then(colour).filter(|c| c != "none");
    let written_background = if cx.on("background-missing") {
        None
    } else if cx.on("background-transparent") && view == Some("transparent") {
        Some("transparent".to_owned())
    } else if cx.on("background-raw") && background.is_some() {
        view.map(str::to_owned)
    } else {
        background.clone()
    };

    // (scene position, rank within the element, line)
    let mut notes: Vec<(usize, u8, String)> = Vec::new();
    let left_word = if cx.on("note-wording-left-out") {
        "skipped"
    } else {
        "left out"
    };
    let colon = if cx.on("note-colon-missing") { "" } else { ":" };
    let left_out = |id: &str, why: &str| format!("{left_word} {}{colon} {why}", note_id(cx, id));

    let mut items: Vec<Item> = Vec::new();
    let mut used: HashSet<&str> = HashSet::new();
    let mut duplicates: Vec<usize> = Vec::new();
    for (pos, e) in elements.iter().enumerate() {
        let found = e.as_object().and_then(|m| match m.get("id") {
            Some(Value::String(id)) => Some((m, id.as_str())),
            _ => None,
        });
        let Some((m, id)) = found else {
            if cx.on("no-id-number-accepted") {
                if let Some(m) = e.as_object() {
                    if m.get("id").is_some_and(Value::is_number) {
                        continue;
                    }
                }
            }
            if !cx.on("no-id-silent") {
                let n = if cx.on("no-id-zero-based") {
                    pos
                } else {
                    pos + 1
                };
                notes.push((pos, 0, format!("{left_word} element {n}{colon} no id")));
            }
            continue;
        };
        let deleted = match m.get("isDeleted") {
            Some(Value::Bool(true)) => true,
            Some(Value::Number(n)) => cx.on("deleted-truthy") && n.as_f64() != Some(0.0),
            _ => false,
        };
        if deleted && !cx.on("deleted-kept") {
            if cx.on("deleted-noted") {
                notes.push((pos, 0, left_out(id, "deleted")));
            }
            if cx.on("duplicate-after-deleted") {
                used.insert(id);
            }
            continue;
        }
        if !used.insert(id) {
            if !cx.on("duplicate-kept") {
                if !cx.on("duplicate-silent") {
                    notes.push((pos, 0, left_out(id, "duplicate id")));
                    if cx.on("holds-twice") {
                        notes.push((pos, 0, left_out(id, "duplicate id")));
                    }
                }
                continue;
            }
            duplicates.push(items.len());
        }
        let kind = match string(m, "type") {
            Some("rectangle") => Some(Kind::Rect),
            Some("stickynote") if !cx.on("stickynote-unknown") => Some(Kind::Rect),
            Some("ellipse") => Some(Kind::Ellipse),
            Some("diamond") => Some(Kind::Diamond),
            Some("text") => Some(Kind::Text),
            Some("line") => Some(Kind::Line),
            Some("arrow") => Some(Kind::Arrow),
            Some("freedraw") => Some(Kind::Freedraw),
            Some("image") => Some(Kind::Image),
            Some("frame") => Some(Kind::Frame),
            Some("magicframe") if !cx.on("magicframe-unknown") => Some(Kind::Frame),
            Some("embeddable" | "iframe") => Some(Kind::Embed),
            _ if cx.on("unknown-type-rectangle") => Some(Kind::Rect),
            _ => None,
        };
        let Some(kind) = kind else {
            if !cx.on("unknown-type-silent") {
                let name: String = match string(m, "type") {
                    Some(t) if !t.is_empty() || cx.on("empty-type-empty") => {
                        let cut: String = if cx.on("unknown-type-untruncated") {
                            t.to_owned()
                        } else {
                            t.chars().take(40).collect()
                        };
                        if cx.on("unknown-type-controls-kept") {
                            cut
                        } else {
                            cut.chars()
                                .map(|c| if c.is_control() { '?' } else { c })
                                .collect()
                        }
                    }
                    Some(_) => "?".to_owned(),
                    None if cx.on("unknown-type-missing-word") => "undefined".to_owned(),
                    None => "?".to_owned(),
                };
                notes.push((
                    pos,
                    0,
                    left_out(id, &format!("unknown element type {name}")),
                ));
            }
            continue;
        };
        items.push(Item {
            pos,
            id,
            m,
            kind,
            left: false,
            bound_to: None,
            text: None,
            pts: Vec::new(),
            url: None,
            bx: [0.0; 4],
            parent: Parent::Layer,
        });
    }

    // What is left out for want of points or image data.
    for it in &mut items {
        if it.kind.is_edge() {
            it.pts = edge_points(cx, it.m);
            if it.pts.is_empty() {
                if cx.on("no-points-empty-edge") {
                    let p = (number(cx, it.m, "x", 0.0), number(cx, it.m, "y", 0.0));
                    it.pts = vec![p];
                } else {
                    it.left = true;
                    if !cx.on("no-points-silent") {
                        let why = if cx.on("note-no-points-wording") {
                            "no point"
                        } else {
                            "no points"
                        };
                        notes.push((it.pos, 0, left_out(it.id, why)));
                    }
                }
            } else if it.pts.len() == 1 && cx.on("single-point-left-out") {
                it.left = true;
                notes.push((it.pos, 0, left_out(it.id, "no points")));
            } else if it.pts.len() == 1 && cx.on("holds-cell-and-line") {
                notes.push((it.pos, 0, left_out(it.id, "no points")));
            }
            it.bx = bounds(&it.pts);
            if cx.on("group-box-edge-raw") {
                it.bx = shape_box(cx, it.m);
            }
        } else {
            it.bx = shape_box(cx, it.m);
            if it.kind == Kind::Image {
                it.url = image_url(cx, it.m, files);
                if it.url.is_none() && !cx.on("image-missing-empty-cell") {
                    it.left = true;
                    if !cx.on("holds-vanish") {
                        let why = if cx.on("image-missing-wording") {
                            "image file missing"
                        } else {
                            "image data missing"
                        };
                        notes.push((it.pos, 0, left_out(it.id, why)));
                    }
                }
                if cx.on("image-crop-applied") {
                    if let Some(c) = it.m.get("crop").and_then(Value::as_object) {
                        it.bx[2] = number(cx, c, "width", it.bx[2]);
                        it.bx[3] = number(cx, c, "height", it.bx[3]);
                    }
                }
            }
        }
    }

    // id -> the element that becomes something.
    let mut becomes: HashMap<&str, usize> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        if !it.left && !duplicates.contains(&i) {
            becomes.entry(it.id).or_insert(i);
        }
    }

    // Bound texts, in scene order.
    for i in 0..items.len() {
        if items[i].kind != Kind::Text || items[i].left {
            continue;
        }
        let Some(&c) = string(items[i].m, "containerId").and_then(|id| becomes.get(id)) else {
            continue;
        };
        let holds = match items[c].kind {
            Kind::Rect | Kind::Ellipse | Kind::Diamond | Kind::Arrow => true,
            Kind::Line => cx.on("bound-to-line"),
            Kind::Embed => cx.on("bound-to-embed"),
            _ => false,
        };
        if !holds || (cx.on("bound-later-only") && c > i) {
            continue;
        }
        if items[c].text.is_some() {
            if cx.on("second-text-overwrites") {
                items[c].text = Some(i);
                items[i].bound_to = Some(c);
            } else if cx.on("second-text-dropped") {
                items[i].left = true;
            }
            continue;
        }
        items[c].text = Some(i);
        if !cx.on("bound-text-own-cell") {
            items[i].bound_to = Some(c);
        }
    }

    let frame_named = |items: &[Item], m: &Map<String, Value>| -> Option<usize> {
        if cx.on("frame-child-not-parented") {
            return None;
        }
        let f = *becomes.get(string(m, "frameId")?)?;
        (items[f].kind == Kind::Frame || (cx.on("frame-id-any") && items[f].kind == Kind::Rect))
            .then_some(f)
    };

    // Groups: the outermost group of each element that becomes a cell.
    let mut groups: Vec<Group> = Vec::new();
    {
        let mut by_name: Vec<(String, Vec<usize>, usize)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            let counts = if it.kind == Kind::Frame {
                cx.on("frame-in-group") && it.is_cell()
            } else {
                it.is_cell() || (cx.on("group-counts-bound-text") && it.bound_to.is_some())
            };
            if !counts {
                continue;
            }
            let ids: Vec<&str> =
                it.m.get("groupIds")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
            let last_is_string =
                it.m.get("groupIds")
                    .and_then(Value::as_array)
                    .and_then(|a| a.last())
                    .is_some_and(Value::is_string);
            let name = if cx.on("group-innermost") {
                ids.first()
            } else if last_is_string {
                ids.last()
            } else {
                None
            };
            let Some(name) = name else { continue };
            let nested = ids.join("/");
            let name = if cx.on("group-nested") {
                &nested.as_str()
            } else {
                name
            };
            match by_name.iter_mut().find(|g| g.0 == *name) {
                Some(g) => {
                    g.2 += 1;
                    if it.is_cell() {
                        g.1.push(i);
                    }
                }
                None => by_name.push((
                    (*name).to_owned(),
                    if it.is_cell() { vec![i] } else { vec![] },
                    1,
                )),
            }
        }
        let least = if cx.on("group-single-kept") { 1 } else { 2 };
        for (_, members, count) in by_name {
            if count < least || members.is_empty() {
                continue;
            }
            let g = groups.len();
            let first = members[0];
            let last = members[members.len() - 1];
            let frame = if cx.on("group-parent-layer") {
                None
            } else if cx.on("group-frame-last-member") {
                frame_named(&items, items[last].m)
            } else {
                frame_named(&items, items[first].m)
            };
            let boxed = |i: usize| {
                let it = &items[i];
                if cx.on("group-box-turned") && !it.kind.is_edge() {
                    turned_box(it.bx, number(cx, it.m, "angle", 0.0))
                } else {
                    it.bx
                }
            };
            let mut bx = boxed(first);
            if !cx.on("group-box-first-member") {
                for &i in &members[1..] {
                    bx = union(bx, boxed(i));
                }
            }
            let place = if cx.on("order-group-last-member") {
                items[last].pos
            } else {
                items[first].pos
            };
            for &i in &members {
                let in_frame = frame_named(&items, items[i].m);
                items[i].parent = match in_frame {
                    Some(f) if cx.on("group-member-frame-parent") && f != i => Parent::Frame(f),
                    _ => Parent::Group(g),
                };
            }
            groups.push(Group {
                members,
                bx,
                frame,
                place,
            });
        }
    }

    // Parents of the ungrouped.
    for i in 0..items.len() {
        if !items[i].is_cell() || items[i].parent != Parent::Layer {
            continue;
        }
        if items[i].kind == Kind::Frame {
            if cx.on("frame-in-frame") {
                if let Some(f) = frame_named(&items, items[i].m) {
                    if items[f].pos < items[i].pos && items[f].parent == Parent::Layer {
                        items[i].parent = Parent::Frame(f);
                    }
                }
            }
            continue;
        }
        if let Some(f) = frame_named(&items, items[i].m) {
            if f != i {
                items[i].parent = Parent::Frame(f);
            }
        }
    }
    // A cell whose frame is itself not written at the top (only under a fault) goes
    // back to the layer, so that the walk below reaches every cell.
    for i in 0..items.len() {
        if let Parent::Frame(f) = items[i].parent {
            if !items[f].is_cell() || matches!(items[f].parent, Parent::Group(_)) {
                items[i].parent = Parent::Layer;
            }
        }
    }
    for g in &mut groups {
        if let Some(f) = g.frame {
            if !items[f].is_cell() || matches!(items[f].parent, Parent::Group(_)) {
                g.frame = None;
            }
        }
    }

    // The tree, each node with its place.
    let children = |items: &[Item], groups: &[Group], of: Parent| -> Vec<(usize, Node)> {
        let mut out: Vec<(usize, Node)> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if it.is_cell() && it.parent == of {
                let mut place = it.pos;
                if it.kind == Kind::Frame && !cx.on("order-frame-own-place") {
                    for other in items.iter() {
                        if other.is_cell() && other.parent == Parent::Frame(i) {
                            place = place.min(other.pos);
                        }
                    }
                    for g in groups {
                        if g.frame == Some(i) {
                            place = place.min(g.place);
                        }
                    }
                }
                out.push((place, Node::El(i)));
            }
        }
        for (g, group) in groups.iter().enumerate() {
            let parent = match group.frame {
                Some(f) => Parent::Frame(f),
                None => Parent::Layer,
            };
            if parent == of
                && group
                    .members
                    .iter()
                    .any(|&i| items[i].parent == Parent::Group(g))
            {
                out.push((group.place, Node::Gr(g)));
            }
        }
        if cx.on("order-kind-first") {
            out.sort_by_key(|(place, n)| {
                (matches!(n, Node::El(i) if items[*i].kind.is_edge()), *place)
            });
        } else {
            out.sort_by_key(|(place, _)| *place);
        }
        if cx.on("order-reversed") {
            out.reverse();
        }
        out
    };
    let mut order: Vec<Node> = Vec::new();
    if cx.on("order-children-after-all") {
        let mut queue: std::collections::VecDeque<Parent> = [Parent::Layer].into();
        while let Some(p) = queue.pop_front() {
            for (_, n) in children(&items, &groups, p) {
                order.push(n);
                match n {
                    Node::El(i) if items[i].kind == Kind::Frame => {
                        queue.push_back(Parent::Frame(i))
                    }
                    Node::Gr(g) => queue.push_back(Parent::Group(g)),
                    Node::El(_) => {}
                }
            }
        }
    } else {
        let mut stack: Vec<Node> = children(&items, &groups, Parent::Layer)
            .into_iter()
            .rev()
            .map(|(_, n)| n)
            .collect();
        while let Some(n) = stack.pop() {
            order.push(n);
            let below = match n {
                Node::El(i) if items[i].kind == Kind::Frame || cx.on("frame-id-any") => {
                    Parent::Frame(i)
                }
                Node::Gr(g) => Parent::Group(g),
                Node::El(_) => continue,
            };
            for (_, c) in children(&items, &groups, below).into_iter().rev() {
                stack.push(c);
            }
        }
    }

    // IDs in the order written.
    let prefix = if cx.on("ids-prefix") { "e" } else { "x" };
    let first = usize::from(!cx.on("ids-from-zero"));
    let mut el_id: HashMap<usize, String> = HashMap::new();
    let mut gr_id: HashMap<usize, String> = HashMap::new();
    if cx.on("ids-elements-first") {
        let mut n = first;
        for node in &order {
            if let Node::El(i) = node {
                el_id.insert(*i, format!("{prefix}{n}"));
                n += 1;
            }
        }
        for node in &order {
            if let Node::Gr(g) = node {
                gr_id.insert(*g, format!("{prefix}{n}"));
                n += 1;
            }
        }
    } else {
        for (n, node) in order.iter().enumerate() {
            let id = format!("{prefix}{}", n + first);
            match node {
                Node::El(i) => el_id.insert(*i, id),
                Node::Gr(g) => gr_id.insert(*g, id),
            };
        }
    }
    if cx.on("holds-duplicate-cell-id") && order.len() > 1 {
        if let (Node::El(a), Node::El(b)) = (order[0], order[order.len() - 1]) {
            let id = ident(&el_id, a);
            el_id.insert(b, id);
        }
    }

    let mut cells = Vec::new();
    for node in &order {
        match *node {
            Node::Gr(g) => {
                let group = &groups[g];
                let (ox, oy) = match group.frame {
                    Some(f) if !cx.on("frame-child-absolute") => (items[f].bx[0], items[f].bx[1]),
                    _ => (0.0, 0.0),
                };
                let mut st = Style(Vec::new());
                st.tok("group");
                if cx.on("group-style-extra") {
                    st.kv("html", "1");
                }
                cells.push(Cell {
                    id: ident(&gr_id, g),
                    of: cx.on("group-has-id").then(|| Of {
                        id: format!("group-{g}"),
                        ..Of::default()
                    }),
                    label: String::new(),
                    style: st.0,
                    edge: false,
                    parent: group
                        .frame
                        .map_or_else(|| "1".to_owned(), |f| ident(&el_id, f)),
                    source: None,
                    target: None,
                    bbox: [
                        cx.g(group.bx[0] - ox, false),
                        cx.g(group.bx[1] - oy, false),
                        cx.g(group.bx[2], false),
                        cx.g(group.bx[3], false),
                    ],
                    points: Vec::new(),
                });
            }
            Node::El(i) => {
                let it = &items[i];
                let m = it.m;
                let (parent, ox, oy) = match it.parent {
                    Parent::Layer => ("1".to_owned(), 0.0, 0.0),
                    Parent::Frame(f) => {
                        let absolute = cx.on("frame-child-absolute")
                            || (cx.on("edge-in-frame-absolute") && it.kind.is_edge());
                        if absolute {
                            (ident(&el_id, f), 0.0, 0.0)
                        } else {
                            (ident(&el_id, f), items[f].bx[0], items[f].bx[1])
                        }
                    }
                    Parent::Group(g) => {
                        let id = if cx.on("holds-bad-parent") {
                            format!("g{g}")
                        } else {
                            ident(&gr_id, g)
                        };
                        if cx.on("member-geometry-absolute") {
                            (id, 0.0, 0.0)
                        } else {
                            (id, groups[g].bx[0], groups[g].bx[1])
                        }
                    }
                };
                let mut bad = 0usize;
                let mut st = Style(Vec::new());
                let mut label = String::new();
                let mut rank_notes: Vec<(u8, &str)> = Vec::new();
                if !cx.on("html-missing") || it.kind.is_edge() || it.kind == Kind::Frame {
                    st.kv("html", "1");
                }
                let bound = it.text.map(|t| items[t].m);
                match it.kind {
                    Kind::Rect | Kind::Ellipse | Kind::Diamond | Kind::Embed => {
                        if !cx.on("wrap-missing") {
                            st.kv("whiteSpace", "wrap");
                        }
                        let round = roundness(cx, m);
                        match it.kind {
                            Kind::Rect => match round {
                                Some(r) => {
                                    st.kv("rounded", "1");
                                    if !cx.on("rect-rounded-relative") {
                                        st.kv("absoluteArcSize", "1");
                                    }
                                    let r = if cx.on("radius-raw-sizes") {
                                        radius(
                                            cx,
                                            r,
                                            number(cx, m, "width", 0.0),
                                            number(cx, m, "height", 0.0),
                                        )
                                    } else {
                                        radius(cx, r, it.bx[2], it.bx[3])
                                    };
                                    let size = if cx.on("arc-size-r") { r } else { 2.0 * r };
                                    st.kv("arcSize", cx.n(size));
                                }
                                None => {
                                    if !cx.on("rect-rounded-key-missing") {
                                        st.kv("rounded", "0");
                                    }
                                }
                            },
                            Kind::Ellipse => {
                                if cx.on("ellipse-token-shape") {
                                    st.kv("shape", "ellipse");
                                } else {
                                    st.tok("ellipse");
                                }
                                if cx.on("ellipse-rounded-key") {
                                    st.kv("rounded", "0");
                                }
                                if m.get("arc").is_some_and(Value::is_object)
                                    && !cx.on("arc-no-note")
                                {
                                    rank_notes.push((
                                        1,
                                        if cx.on("note-arc-wording") {
                                            "drawn as an ellipse"
                                        } else {
                                            "ellipse arc drawn as a whole ellipse"
                                        },
                                    ));
                                }
                            }
                            Kind::Diamond => {
                                if !cx.on("diamond-token-missing") {
                                    st.tok("rhombus");
                                }
                                let rounded = round.is_some() && !cx.on("diamond-never-rounded");
                                st.kv("rounded", if rounded { "1" } else { "0" });
                                if rounded && cx.on("diamond-arc-size") {
                                    st.kv("absoluteArcSize", "1");
                                    st.kv(
                                        "arcSize",
                                        cx.n(2.0 * radius(cx, round.flatten(), it.bx[2], it.bx[3])),
                                    );
                                }
                            }
                            _ => {
                                if cx.on("embed-rounded") && round.is_some() {
                                    st.kv("rounded", "1");
                                } else {
                                    st.kv("rounded", "0");
                                }
                                if !cx.on("embed-label-empty") {
                                    label = html_label(cx, string(m, "link").unwrap_or(""));
                                }
                                if !cx.on("embed-no-note") {
                                    rank_notes.push((
                                        2,
                                        if cx.on("note-embed-wording") {
                                            "embed drawn as a box"
                                        } else {
                                            "embed drawn as a box with its link"
                                        },
                                    ));
                                }
                            }
                        }
                        st.kv(
                            "strokeColor",
                            member_colour(cx, m, "strokeColor", "#1e1e1e", &mut bad),
                        );
                        let fill = member_colour(cx, m, "backgroundColor", "transparent", &mut bad);
                        st.kv("fillColor", fill.clone());
                        let width = stroke_width(cx, m);
                        if !(cx.on("stroke-width-missing") && width == 2.0) {
                            st.kv("strokeWidth", cx.n(width));
                        }
                        if (fill != "none" || cx.on("fill-style-always"))
                            && !cx.on("fill-style-missing")
                        {
                            let default = if cx.on("default-fill-style-hachure") {
                                "hachure"
                            } else {
                                "solid"
                            };
                            let fs = match m.get("fillStyle") {
                                Some(Value::String(s)) => match s.as_str() {
                                    "zigzag" if cx.on("zigzag-as-hachure") => "hachure",
                                    "cross-hatch" if cx.on("cross-hatch-spelling") => "crosshatch",
                                    "hachure" | "cross-hatch" | "zigzag" | "solid" => s.as_str(),
                                    _ if cx.on("fill-style-other-solid") => "solid",
                                    _ => "hachure",
                                },
                                _ => default,
                            };
                            st.kv("fillStyle", fs);
                        }
                        dash_keys(cx, &mut st, m, width);
                        if it.kind != Kind::Embed || cx.on("embed-sketch") {
                            sketch_keys(cx, &mut st, m);
                        }
                        opacity_key(cx, &mut st, m);
                        rotation_key(cx, &mut st, m);
                        if let Some(t) = bound {
                            let (text, original) = texts(cx, t);
                            label = html_label(
                                cx,
                                if cx.on("bound-text-uses-text") {
                                    text
                                } else {
                                    original
                                },
                            );
                            let mut text_bad = 0;
                            font_keys(cx, &mut st, t, &mut text_bad);
                            if cx.on("bound-font-missing") {
                                st.0.retain(|(k, _)| k != "fontFamily");
                            }
                            if !cx.on("bound-align-missing") {
                                let default = if cx.on("bound-default-align-left") {
                                    "left"
                                } else {
                                    "center"
                                };
                                st.kv(
                                    "align",
                                    one_of(t, "textAlign", &["left", "center", "right"], default),
                                );
                                let default = if cx.on("bound-valign-default-top") {
                                    "top"
                                } else {
                                    "middle"
                                };
                                st.kv(
                                    "verticalAlign",
                                    one_of(
                                        t,
                                        "verticalAlign",
                                        &["top", "middle", "bottom"],
                                        default,
                                    ),
                                );
                            }
                        }
                    }
                    Kind::Text => {
                        if !cx.on("text-token-missing") {
                            st.tok("text");
                        }
                        if cx.on("text-has-stroke") {
                            let mut unused = 0;
                            st.kv(
                                "strokeColor",
                                member_colour(cx, m, "strokeColor", "#1e1e1e", &mut unused),
                            );
                        } else {
                            st.kv("strokeColor", "none");
                        }
                        st.kv("fillColor", "none");
                        font_keys(cx, &mut st, m, &mut bad);
                        let default = if cx.on("text-default-align-center") {
                            "center"
                        } else {
                            "left"
                        };
                        st.kv(
                            "align",
                            one_of(m, "textAlign", &["left", "center", "right"], default),
                        );
                        let default = if cx.on("text-valign-middle") {
                            "middle"
                        } else {
                            "top"
                        };
                        st.kv(
                            "verticalAlign",
                            one_of(m, "verticalAlign", &["top", "middle", "bottom"], default),
                        );
                        if !cx.on("text-opacity-missing") {
                            opacity_key(cx, &mut st, m);
                        }
                        rotation_key(cx, &mut st, m);
                        let auto = match m.get("autoResize") {
                            Some(Value::Bool(b)) => *b,
                            _ => !cx.on("auto-resize-default-false"),
                        };
                        if (!auto || cx.on("text-wrap-always")) && !cx.on("text-wrap-never") {
                            st.kv("whiteSpace", "wrap");
                        }
                        let (text, original) = texts(cx, m);
                        let original_label = (!auto || cx.on("text-label-original-always"))
                            && !cx.on("text-label-text-always");
                        label = html_label(cx, if original_label { original } else { text });
                    }
                    Kind::Line | Kind::Arrow | Kind::Freedraw => {
                        if !cx.on("edge-rounded-missing") {
                            st.kv("rounded", "0");
                        }
                        st.kv(
                            "strokeColor",
                            member_colour(cx, m, "strokeColor", "#1e1e1e", &mut bad),
                        );
                        if cx.on("edge-fill-colour") {
                            st.kv("fillColor", "none");
                        }
                        let width = stroke_width(cx, m);
                        let free = it.kind == Kind::Freedraw;
                        let drawn = if free && !cx.on("freedraw-width-plain") {
                            2.5 * width
                        } else {
                            width
                        };
                        st.kv("strokeWidth", cx.n(drawn));
                        let dash_width = if cx.on("freedraw-dash-scaled") {
                            drawn
                        } else {
                            width
                        };
                        dash_keys(cx, &mut st, m, dash_width);
                        // A line's background is judged as a colour, whatever becomes of it.
                        if it.kind == Kind::Line && !cx.on("line-background-unjudged") {
                            if let Some(b) = string(m, "backgroundColor") {
                                if colour(b).is_none() {
                                    bad += 1;
                                }
                            }
                        }
                        opacity_key(cx, &mut st, m);
                        if cx.on("edge-rotation-key") {
                            rotation_key(cx, &mut st, m);
                        }
                        let n = it.pts.len();
                        let curved = if free {
                            n >= 3 && !cx.on("curved-freedraw-missing")
                        } else {
                            let round = roundness(cx, m).is_some() || cx.on("curved-sharp");
                            let elbowed = m.get("elbowed") == Some(&Value::Bool(true))
                                && !cx.on("curved-elbowed");
                            round && (n >= 3 || (cx.on("curved-two-points") && n == 2)) && !elbowed
                        };
                        if curved {
                            st.kv("curved", "1");
                        }
                        if (!free && !cx.on("line-sketch-missing"))
                            || (free && cx.on("freedraw-sketch"))
                        {
                            sketch_keys(cx, &mut st, m);
                        }
                        let (mut start, mut end) = if free {
                            (None, None)
                        } else {
                            let arrow = it.kind == Kind::Arrow;
                            let default_end = if (arrow && !cx.on("default-end-arrowhead-none"))
                                || (!arrow && cx.on("default-end-arrowhead-line"))
                            {
                                Some("arrow")
                            } else {
                                None
                            };
                            (
                                arrowhead(cx, m, "startArrowhead", None),
                                arrowhead(cx, m, "endArrowhead", default_end),
                            )
                        };
                        if cx.on("arrowhead-ends-swapped") {
                            std::mem::swap(&mut start, &mut end);
                        }
                        if !(free && cx.on("freedraw-arrowheads-missing")) {
                            let (sm, sf) = marker(cx, start);
                            let (em, ef) = marker(cx, end);
                            st.kv("startArrow", sm);
                            st.kv("endArrow", em);
                            if !cx.on("arrowhead-fill-missing") {
                                st.kv("startFill", sf.to_string());
                                st.kv("endFill", ef.to_string());
                            }
                        }
                        let filled = string(m, "backgroundColor")
                            .and_then(colour)
                            .is_some_and(|c| c != "none");
                        let line_note = match it.kind {
                            Kind::Line => n >= 3 || (cx.on("line-fill-two-points") && n == 2),
                            Kind::Arrow => cx.on("arrow-fill-note") && n >= 3,
                            _ => false,
                        };
                        if filled && line_note && !cx.on("line-fill-no-note") {
                            rank_notes.push((
                                4,
                                if cx.on("note-fill-wording") {
                                    "line fill is not kept"
                                } else {
                                    "fill of a line is not kept"
                                },
                            ));
                        }
                        if let Some(t) = bound {
                            let (text, original) = texts(cx, t);
                            label = html_label(
                                cx,
                                if cx.on("bound-text-uses-text") {
                                    text
                                } else {
                                    original
                                },
                            );
                            let mut text_bad = 0;
                            font_keys(cx, &mut st, t, &mut text_bad);
                            if cx.on("bound-font-missing") {
                                st.0.retain(|(k, _)| k != "fontFamily");
                            }
                            if cx.on("arrow-label-align") {
                                st.kv("align", "center");
                                st.kv("verticalAlign", "middle");
                            }
                            if !cx.on("arrow-label-background-missing") {
                                let page = if cx.on("arrow-label-background-white") {
                                    None
                                } else {
                                    background.clone()
                                };
                                st.kv(
                                    "labelBackgroundColor",
                                    page.unwrap_or_else(|| "#ffffff".to_owned()),
                                );
                            }
                        }
                    }
                    Kind::Image => {
                        if cx.on("unused-colour-noted") {
                            member_colour(cx, m, "strokeColor", "#1e1e1e", &mut bad);
                        }
                        if !cx.on("image-shape-token") {
                            st.kv("shape", "image");
                        }
                        if !cx.on("image-aspect-missing") {
                            st.kv("imageAspect", "0");
                        }
                        if let Some(url) = &it.url {
                            st.kv("image", url.clone());
                        }
                        if cx.on("image-has-stroke") {
                            st.kv("strokeColor", "none");
                        }
                        if cx.on("image-wrap") {
                            st.kv("whiteSpace", "wrap");
                        }
                        let scale = |n: usize| {
                            m.get("scale")
                                .and_then(Value::as_array)
                                .and_then(|a| a.get(n))
                                .and_then(Value::as_f64)
                                .is_some_and(|v| v < 0.0)
                        };
                        if !cx.on("image-flip-ignored") {
                            let (h, v) = if cx.on("image-flips-swapped") {
                                ("flipV", "flipH")
                            } else {
                                ("flipH", "flipV")
                            };
                            if scale(0) {
                                st.kv(h, "1");
                            }
                            if scale(1) {
                                st.kv(v, "1");
                            }
                        }
                        opacity_key(cx, &mut st, m);
                        if !cx.on("image-rotation-missing") {
                            rotation_key(cx, &mut st, m);
                        }
                        if m.get("crop").is_some_and(Value::is_object)
                            && !cx.on("image-crop-no-note")
                        {
                            rank_notes.push((
                                3,
                                if cx.on("note-crop-wording") {
                                    "image crop not kept"
                                } else {
                                    "image crop is not kept"
                                },
                            ));
                        }
                    }
                    Kind::Frame => {
                        st.kv("rounded", "0");
                        st.kv("whiteSpace", "wrap");
                        if !cx.on("frame-not-container") {
                            st.kv("container", "1");
                        }
                        if !cx.on("frame-collapsible") {
                            st.kv("collapsible", "0");
                        }
                        st.kv("fillColor", "none");
                        let mut unused = 0;
                        st.kv(
                            "strokeColor",
                            if cx.on("frame-own-style") {
                                member_colour(cx, m, "strokeColor", "#bbbbbb", &mut unused)
                            } else {
                                "#bbbbbb".to_owned()
                            },
                        );
                        st.kv("strokeWidth", "2");
                        st.kv("align", "left");
                        st.kv("verticalAlign", "bottom");
                        if !cx.on("frame-label-position") {
                            st.kv("labelPosition", "center");
                            st.kv("verticalLabelPosition", "top");
                        }
                        st.kv("fontColor", "#999999");
                        st.kv("fontSize", if cx.on("frame-font") { "12" } else { "14" });
                        if cx.on("frame-rotated") {
                            rotation_key(cx, &mut st, m);
                        }
                        if cx.on("frame-opacity") {
                            opacity_key(cx, &mut st, m);
                        }
                        if cx.on("unused-colour-noted") {
                            member_colour(cx, m, "strokeColor", "#1e1e1e", &mut bad);
                        }
                        label = match string(m, "name") {
                            Some(n) => html_label(cx, n),
                            None if cx.on("frame-name-default") => "Frame".to_owned(),
                            None => String::new(),
                        };
                    }
                }
                if bad > 0 && !cx.on("bad-colour-silent") {
                    let times = if cx.on("bad-colour-two-notes") {
                        bad
                    } else {
                        1
                    };
                    for _ in 0..times {
                        rank_notes.push((
                            if cx.on("notes-inner-order") { 0 } else { 5 },
                            if cx.on("note-colour-spelling") {
                                "color not understood"
                            } else {
                                "colour not understood"
                            },
                        ));
                    }
                }
                let word = if cx.on("note-wording-approximated") {
                    "approximate"
                } else {
                    "approximated"
                };
                for (rank, why) in rank_notes {
                    notes.push((
                        it.pos,
                        rank,
                        format!("{word} {}{colon} {why}", note_id(cx, it.id)),
                    ));
                }

                let seed = m.get("seed").and_then(|v| seed_text(cx, v));
                let link = string(m, "link").filter(|l| {
                    cx.on("link-any")
                        || l.starts_with("http://")
                        || l.starts_with("https://")
                        || (l.starts_with("mailto:") && !cx.on("link-mailto-missing"))
                });
                let of = Of {
                    id: if cx.on("id-controls-kept") {
                        it.id.to_owned()
                    } else {
                        attribute_text(it.id)
                    },
                    seed: seed.filter(|_| !cx.on("seed-missing")),
                    link: link.filter(|_| !cx.on("link-missing")).map(|l| {
                        if cx.on("link-controls-kept") {
                            l.to_owned()
                        } else {
                            attribute_text(l)
                        }
                    }),
                };
                let mut cell = Cell {
                    id: ident(&el_id, i),
                    of: Some(of),
                    label,
                    style: st.0,
                    edge: it.kind.is_edge(),
                    parent,
                    ..Cell::default()
                };
                if it.kind.is_edge() {
                    let turned = number(cx, m, "angle", 0.0) != 0.0;
                    let mut pts = it.pts.clone();
                    if it.kind != Kind::Freedraw || cx.on("freedraw-binding") {
                        let reads = it.kind != Kind::Line || !cx.on("line-binding-ignored");
                        let bind = |key: &str| -> Option<usize> {
                            if cx.on("binding-ignored") || !reads {
                                return None;
                            }
                            let id = m.get(key)?.get("elementId")?.as_str()?;
                            let &t = becomes.get(id)?;
                            if t == i {
                                return None;
                            }
                            let target = &items[t];
                            if target.bound_to.is_some() {
                                return if cx.on("binding-to-bound-text") {
                                    target.bound_to
                                } else {
                                    None
                                };
                            }
                            if target.kind.is_edge() && !cx.on("binding-to-edge") {
                                return None;
                            }
                            Some(t)
                        };
                        let (mut s, mut t) = (bind("startBinding"), bind("endBinding"));
                        if cx.on("binding-ends-swapped") {
                            std::mem::swap(&mut s, &mut t);
                        }
                        if cx.on("binding-snaps") {
                            if let Some(s) = s {
                                let b = items[s].bx;
                                pts[0] = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
                            }
                        }
                        cell.source = s.map(|s| ident(&el_id, s));
                        cell.target = t.map(|t| ident(&el_id, t));
                        if cx.on("holds-dangling-source") && cell.source.is_some() {
                            cell.source = Some("x0".to_owned());
                        }
                    }
                    if cx.on("ends-swapped") {
                        pts.reverse();
                    }
                    let mut out: Vec<(String, String)> = pts
                        .iter()
                        .map(|(px, py)| (cx.g(px - ox, turned), cx.g(py - oy, turned)))
                        .collect();
                    if out.len() == 1 {
                        out.push(out[0].clone());
                    }
                    if cx.on("waypoints-include-ends") && out.len() > 2 {
                        let (a, b) = (out[0].clone(), out[out.len() - 1].clone());
                        out.insert(1, a);
                        out.insert(out.len() - 1, b);
                    }
                    if cx.on("waypoints-dropped") && out.len() > 2 {
                        out = vec![out[0].clone(), out[out.len() - 1].clone()];
                    }
                    cell.points = out;
                } else {
                    cell.bbox = [
                        cx.g(it.bx[0] - ox, false),
                        cx.g(it.bx[1] - oy, false),
                        cx.g(it.bx[2], false),
                        cx.g(it.bx[3], false),
                    ];
                }
                cells.push(cell);
            }
        }
    }

    // Notes of texts that are labels: a colour not understood.
    for it in &items {
        if it.bound_to.is_some() && !cx.on("bad-colour-silent") {
            let mut bad = 0;
            member_colour(cx, it.m, "strokeColor", "#1e1e1e", &mut bad);
            if bad > 0 {
                let word = if cx.on("note-wording-approximated") {
                    "approximate"
                } else {
                    "approximated"
                };
                let why = if cx.on("note-colour-spelling") {
                    "color not understood"
                } else {
                    "colour not understood"
                };
                notes.push((
                    it.pos,
                    5,
                    format!("{word} {}{colon} {why}", note_id(cx, it.id)),
                ));
            }
        }
    }

    if cx.on("left-out-also-approximated") {
        for it in &items {
            if it.left && it.m.get("crop").is_some_and(Value::is_object) {
                notes.push((
                    it.pos,
                    3,
                    format!(
                        "approximated {}: image crop is not kept",
                        note_id(cx, it.id)
                    ),
                ));
            }
        }
    }
    notes.sort_by_key(|(pos, rank, _)| (*pos, *rank));
    if cx.on("notes-kind-order") {
        notes.sort_by_key(|(_, _, line)| !line.starts_with("left out"));
    }
    if cx.on("notes-reversed") {
        notes.reverse();
    }
    let mut lines: Vec<String> = notes.into_iter().map(|(_, _, line)| line).collect();
    if cx.on("notes-deduplicated") {
        let mut seen: HashSet<String> = HashSet::new();
        lines.retain(|l| {
            let why = l.split_once(": ").map_or(l.as_str(), |(_, w)| w).to_owned();
            !l.starts_with("approximated") || seen.insert(why)
        });
    }
    Ok(Converted {
        page: Page {
            background: written_background,
            cells,
        },
        notes: lines,
    })
}
