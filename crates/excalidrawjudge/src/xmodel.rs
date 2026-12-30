//! The judge's own reading of 07 "Contract (M6, third round): export" as the fourth
//! round ("shapes as images") changes it: from a page of a
//! `.drawio` file to the elements and notes the contract asks for. Written from the
//! contract, the `.drawio` format and Excalidraw's published file format; it shares no
//! code with `diagrove-excalidraw`.
//!
//! The same code is the stand-in `diagrove to-excalidraw` of the seeded faults:
//! `XCtx::fault` bends one rule at a time.

use crate::fault::Faulty;
use crate::num;
use crate::xpage::{XCell, XPage};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

/// What a drawn shape is where the fourth round's ruling 4 leaves it open (a number
/// of its style beyond 1000 either way, or a label of more than 100 000 characters):
/// the image, or the rectangle of the third round.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Oversize {
    /// As the stand-in does: by the size of its own picture, and one in two of the
    /// open cells as a rectangle.
    Standin,
    /// Every open cell is an image.
    Never,
    /// Every open cell is a rectangle.
    LongText,
}

pub struct XCtx {
    pub fault: Faulty,
    pub oversize: Oversize,
}

/// The largest picture, before encoding.
pub const PICTURE_LIMIT: usize = 2_000_000;

impl XCtx {
    pub fn expecting() -> XCtx {
        XCtx {
            fault: Faulty(None),
            oversize: Oversize::Standin,
        }
    }

    pub fn standin(fault: Faulty) -> XCtx {
        XCtx {
            fault,
            oversize: Oversize::Standin,
        }
    }

    pub fn with(oversize: Oversize) -> XCtx {
        XCtx {
            fault: Faulty(None),
            oversize,
        }
    }

    /// Whether the fault is seeded. A fault of the round-trip, holds and hostile-input
    /// areas can be the same bend as one of another area under its own name.
    fn on(&self, name: &str) -> bool {
        self.fault.0.map(same_bend) == Some(name)
    }

    fn any(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.on(n))
    }
}

fn same_bend(name: &str) -> &str {
    match name {
        "x-trip-id" => "x-id-cell-always",
        "x-trip-groups" => "x-group-none",
        "x-trip-heads" => "x-head-fill-ignored",
        "x-trip-box" => "x-geometry-relative",
        "x-trip-font" => "x-fontfamily-cascadia",
        "x-trip-text" => "x-entities-kept",
        "x-trip-type" => "x-arrow-always",
        "x-trip-seed" => "x-seed-attr-ignored",
        "x-trip-roughness" => "x-jiggle-ignored",
        "x-trip-dotted" => "x-trip-dash-fixed",
        "x-trip-container" => "x-container-id-missing",
        "x-trip-frame-id" => "x-frame-id-missing",
        "x-trip-link" => "x-link-dropped",
        "x-trip-angle" => "x-angle-degrees",
        "x-holds-hidden" => "x-hidden-kept",
        "x-holds-label-children" => "x-label-children-kept",
        "x-holds-no-left-line" => "x-empty-text-no-note",
        "x-holds-group-element" => "x-group-cell-rect",
        "x-refs-dup-id" | "x-robust-dup-ids" => "x-id-dup-kept",
        "x-refs-frame-id" => "x-frame-id-cell",
        "x-trip-drawn-id" => "x-id-cell-always",
        "x-refs-drawn-file" => "x-drawn-file-missing",
        other => other,
    }
}

/// What a member of an element must be.
#[derive(Clone, Debug)]
pub enum Want {
    /// This JSON value (numbers by value).
    Is(Value),
    /// A number, rounded to two decimals as the contract says.
    N(f64),
    /// A number that comes from an attached end: within 0.01.
    Loose(f64),
    /// An angle: six decimals.
    Angle(f64),
    /// The points of an edge; `true`: within 0.01 each.
    Points(Vec<(f64, f64)>, bool),
    /// One of these values: the contract can be read both ways.
    Either(Vec<Value>),
    /// An array with these entries in any order.
    Bag(Vec<Value>),
    /// Null, or no such member.
    NullOrAbsent,
    /// A number of two decimals that is held elsewhere (the box of a drawn shape); the
    /// value is what the stand-in writes.
    Free(f64),
}

/// A drawn shape (fourth round): what its image element and picture are held to.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    /// The cell's box, rounded to two decimals.
    pub cell: [f64; 4],
    /// The cell's turn, in radians.
    pub angle: f64,
    /// The picture the stand-in writes.
    pub svg: String,
}

/// A note the contract gives, or leaves to the picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub line: String,
    /// The line may be missing: `label of an image is not exported` for a drawn shape.
    pub optional: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Element {
    /// The ID of the cell it comes from, for messages.
    pub cell: String,
    pub members: Vec<(String, Want)>,
    pub drawn: Option<Drawn>,
}

impl Element {
    pub fn get(&self, key: &str) -> Option<&Want> {
        self.members.iter().find(|(k, _)| k == key).map(|(_, w)| w)
    }

    fn put(&mut self, key: &str, want: Want) {
        match self.members.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = want,
            None => self.members.push((key.to_owned(), want)),
        }
    }

    fn is(&mut self, key: &str, v: Value) {
        self.put(key, Want::Is(v));
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Want::Is(Value::String(s))) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Exported {
    /// `appState.viewBackgroundColor`.
    pub background: String,
    pub elements: Vec<Element>,
    /// Per image: its id and the entry of `files`.
    pub files: Vec<(String, Value)>,
    /// The notes the stand-in prints.
    pub notes: Vec<String>,
    /// The notes the contract gives: those of `notes`, and those it leaves open.
    pub wanted: Vec<Note>,
    /// The ids of the edges attached to a drawn shape, and of their texts: the second
    /// export of a round trip clips them at another box.
    pub loose: Vec<String>,
    /// How many drawn shapes ruling 4 of the fourth round leaves open.
    pub doubtful: usize,
    /// An attached end whose neighbouring point lies on the border of its box: the
    /// contract does not say which side that is, so such a page is not used as a case.
    pub fragile: bool,
}

pub const STROKE: &str = "#000000";
pub const FILL: &str = "#ffffff";

/// 32-bit FNV-1a of a text in UTF-8.
pub fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

fn fnv1(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h = h.wrapping_mul(0x0100_0193);
        h ^= u32::from(b);
    }
    h
}

/// A style as draw.io reads it: tokens without `=`, and keys of which the later wins.
pub struct Style {
    tokens: Vec<String>,
    keys: Vec<(String, String)>,
    /// Under a fault: only plain digits are numbers.
    plain: bool,
    /// Under a fault: any value but `0` sets a flag.
    truthy: bool,
}

impl Style {
    pub fn parse(s: &str, cx: &XCtx) -> Style {
        let mut out = Style {
            tokens: Vec::new(),
            keys: Vec::new(),
            plain: cx.on("x-number-plain-only"),
            truthy: cx.on("x-flag-truthy"),
        };
        for (i, part) in s.split(';').enumerate() {
            if part.is_empty() {
                continue;
            }
            match part.split_once('=') {
                Some((k, v)) => match out.keys.iter_mut().find(|(have, _)| have == k) {
                    Some(slot) => {
                        if !cx.on("x-first-key-wins") {
                            slot.1 = v.to_owned();
                        }
                    }
                    None => out.keys.push((k.to_owned(), v.to_owned())),
                },
                None => {
                    if !(cx.on("x-token-first-only") && i > 0) {
                        out.tokens.push(part.to_owned());
                    }
                }
            }
        }
        out
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn is(&self, key: &str, value: &str) -> bool {
        self.get(key) == Some(value)
    }

    pub fn token(&self, t: &str) -> bool {
        self.tokens.iter().any(|have| have == t)
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(if self.plain {
            digits_number
        } else {
            plain_number
        })
    }

    /// A flag: set only by the exact value `1` (ruling 3).
    fn flag(&self, key: &str) -> bool {
        match self.get(key) {
            Some("1") => true,
            Some(v) => self.truthy && !v.is_empty() && v != "0",
            None => false,
        }
    }
}

/// A number in a style: what a usual decimal float reader takes after trimming white
/// space, when finite (ruling 3).
fn plain_number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The reading before the ruling: digits with an optional sign and fraction.
fn digits_number(s: &str) -> Option<f64> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (whole, frac) = body.split_once('.').unwrap_or((body, "0"));
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if digits(whole) && digits(frac) {
        s.parse::<f64>().ok().filter(|v| v.is_finite())
    } else {
        None
    }
}

/// `#rgb` or `#rrggbb` in any case, as lower-case `#rrggbb`.
pub fn hex(s: &str) -> Option<String> {
    let body = s.strip_prefix('#')?;
    if !body.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    match lower.len() {
        3 => Some(format!(
            "#{}",
            lower.chars().flat_map(|c| [c, c]).collect::<String>()
        )),
        6 => Some(format!("#{lower}")),
        _ => None,
    }
}

fn colour(cx: &XCtx, v: Option<&str>, default: &str, bad: &mut usize) -> String {
    match v {
        None => default.to_owned(),
        Some("default") => {
            if cx.on("x-colour-default-noted") {
                *bad += 1;
            }
            default.to_owned()
        }
        Some("none") => {
            if cx.on("x-colour-none-kept") {
                "none".to_owned()
            } else {
                "transparent".to_owned()
            }
        }
        Some(s) => match hex(s) {
            Some(h) => {
                if cx.on("x-colour-case-kept") {
                    s.to_owned()
                } else if cx.on("x-colour-short-kept") && s.len() == 4 {
                    s.to_ascii_lowercase()
                } else {
                    h
                }
            }
            None => {
                *bad += 1;
                default.to_owned()
            }
        },
    }
}

/// `data:<mime>,<data>` or `data:<mime>;base64,<data>`: the mime type and the data.
pub fn image_url(v: &str) -> Option<(String, String)> {
    let rest = v.strip_prefix("data:")?;
    let (mime, data) = rest.split_once(',')?;
    let mime = mime.strip_suffix(";base64").unwrap_or(mime);
    let sub = mime.strip_prefix("image/")?;
    let sub_ok = !sub.is_empty()
        && sub
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".+-".contains(&b));
    let data_ok = !data.is_empty()
        && data
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b));
    (sub_ok && data_ok).then(|| (mime.to_owned(), data.to_owned()))
}

const BREAKING: [&str; 10] = ["div", "p", "li", "tr", "h1", "h2", "h3", "h4", "h5", "h6"];

/// 06 "Text", step 1, on a label with `html=1`: the text without tags, and whether a
/// tag other than `br`, `div` and `p` was removed.
fn strip_tags(label: &str, cx: &XCtx) -> (String, bool) {
    let b: Vec<char> = label.chars().collect();
    let n = b.len();
    let mut out = String::new();
    let mut formatted = false;
    let mut i = 0;
    while i < n {
        if b[i] != '<' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let closing = b.get(j) == Some(&'/');
        if closing {
            j += 1;
        }
        let start = j;
        while j < n && b[j].is_ascii_alphanumeric() {
            j += 1;
        }
        let name: String = b[start..j].iter().collect::<String>().to_ascii_lowercase();
        let end = (j..n).find(|k| b[*k] == '>');
        let (Some(end), false) = (end, name.is_empty()) else {
            out.push('<');
            i += 1;
            continue;
        };
        i = end + 1;
        if name == "br" {
            if cx.on("x-br-removed") {
                continue;
            }
            out.push('\n');
            continue;
        }
        if BREAKING.contains(&name.as_str()) && closing && !cx.on("x-block-no-break") {
            out.push('\n');
        }
        if matches!(name.as_str(), "style" | "script") && !closing && !cx.on("x-style-content-kept")
        {
            let close: Vec<char> = format!("</{name}").chars().collect();
            let mut k = i;
            let mut found = None;
            while k + close.len() <= n {
                if b[k..k + close.len()]
                    .iter()
                    .zip(&close)
                    .all(|(a, c)| a.to_ascii_lowercase() == *c)
                {
                    found = Some(k);
                    break;
                }
                k += 1;
            }
            match found {
                Some(k) => i = (k..n).find(|e| b[*e] == '>').map_or(n, |e| e + 1),
                None => i = n,
            }
        }
        if !matches!(name.as_str(), "div" | "p") || cx.on("x-format-note-for-div") {
            formatted = true;
        }
    }
    (out, formatted)
}

fn decode_refs(s: &str, cx: &XCtx) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest
            .char_indices()
            .take(12)
            .find(|(_, c)| *c == ';')
            .map(|(i, _)| i);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(if cx.on("x-nbsp-kept") { '\u{a0}' } else { ' ' }),
                _ => {
                    let code = match name.strip_prefix("#x") {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => name.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()),
                    };
                    code.and_then(char::from_u32)
                }
            };
            c.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The text of a cell, and whether formatting was removed from its label.
pub fn label_text(label: &str, html: bool, cx: &XCtx) -> (String, bool) {
    let html = (html || cx.on("x-html-always")) && !cx.on("x-html-never");
    let (text, formatted) = if html {
        let (t, f) = strip_tags(label, cx);
        if cx.on("x-entities-kept") {
            (t, f)
        } else {
            (decode_refs(&t, cx), f)
        }
    } else {
        (label.to_owned(), false)
    };
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push('\n'),
            '\t' => {
                if !cx.on("x-tab-removed") {
                    out.push(' ');
                }
            }
            c if (c as u32) < 0x20
                || c as u32 == 0x7f
                || ((0x80..=0x9f).contains(&(c as u32)) && !cx.on("x-control-c1-kept")) =>
            {
                if cx.on("x-control-kept") {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
    }
    if !cx.on("x-ends-kept") {
        out = out.trim_matches('\n').to_owned();
    }
    if cx.on("x-spaces-trimmed") {
        out = out
            .split('\n')
            .map(str::trim)
            .collect::<Vec<_>>()
            .join("\n");
    }
    if cx.on("x-spaces-collapsed") {
        while out.contains("  ") {
            out = out.replace("  ", " ");
        }
    }
    (out, formatted)
}

const RULE_8: [&str; 9] = [
    "swimlane", "triangle", "hexagon", "cylinder", "cloud", "actor", "line", "label", "icon",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Layer,
    /// Neither a shape nor an edge: the contract does not say; it gives nothing.
    Other,
    LabelCell,
    GroupCell,
    Frame,
    Text,
    Image,
    Ellipse,
    Diamond,
    Rect,
    Edge,
}

struct Path {
    pts: Vec<(f64, f64)>,
    /// The nodes the two ends are attached to.
    ends: [Option<usize>; 2],
}

struct Node<'a> {
    c: &'a XCell,
    st: Style,
    parent: Option<usize>,
    depth: usize,
    off: (f64, f64),
    kind: Kind,
    /// Rule 9: the name in the note.
    shape_name: Option<String>,
    not_embedded: bool,
    text: String,
    formatted: bool,
    /// The box rounded to two decimals.
    bx: [f64; 4],
    /// The box as computed.
    raw: [f64; 4],
    gives: bool,
    path: Option<Path>,
    /// A drawn shape: its picture.
    pic: Option<Pic>,
}

struct Pic {
    /// The element's box as the stand-in writes it.
    at: [f64; 4],
    svg: String,
    /// The picture shows the label.
    shows: bool,
}

fn xml_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push('\n'),
            c if (c as u32) < 0x20 || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => out.push(c),
        }
    }
    out
}

/// The stand-in's picture of a drawn shape and the box of its element: the cell's box
/// with room for half the stroke on every side, and below it for a label that sits
/// under the shape. A turned box is grown on both sides, so that it stays centred on
/// the cell's box (fourth round, ruling 5).
fn picture(cx: &XCtx, n: &Node) -> Pic {
    let b = n.bx;
    let stroke = stroke_width(&XCtx::expecting(), &n.st).min(100.0);
    let mut pad = stroke / 2.0;
    if cx.on("x-drawn-box-inside") {
        pad = -(b[2].min(b[3]) / 4.0).min(1.0);
    }
    if cx.on("x-drawn-box-huge") {
        pad = 2100.0;
    }
    let lines = n.text.split('\n').count().min(10) as f64;
    let under = if n.st.is("verticalLabelPosition", "bottom") && !n.text.is_empty() {
        15.0 * lines
    } else {
        0.0
    };
    let turned = angle(&XCtx::expecting(), &n.st).abs() > 5e-7;
    let over = if turned && !cx.on("x-drawn-box-off-centre") {
        under
    } else {
        0.0
    };
    let (w, h) = (r2(b[2] + 2.0 * pad), r2(b[3] + 2.0 * pad + under + over));
    let at = [b[0] - pad, b[1] - pad - over, w, h];
    let shows = !n.text.is_empty() && !label_unseen(n) && fnv1a(&n.c.id) % 2 == 0;

    let t = |v: f64| num::round_to(v, 2);
    let (pw, ph) = if cx.on("x-picture-size-cell") {
        (t(b[2]), t(b[3]))
    } else {
        (t(w), t(h))
    };
    let mut root = String::new();
    if !cx.on("x-picture-no-namespace") {
        root.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
    }
    if cx.on("x-picture-xlink-outside") {
        root.push_str(" xmlns:xlink=\"http://www.w3.org/1999/xlink\"");
    }
    if !cx.on("x-picture-width-missing") {
        let unit = if cx.on("x-picture-width-px") {
            "px"
        } else {
            ""
        };
        let _ = write!(root, " width=\"{pw}{unit}\"");
    }
    let _ = write!(root, " height=\"{ph}\"");
    if cx.on("x-picture-viewbox-cell") {
        let _ = write!(root, " viewBox=\"0 0 {} {}\"", t(b[2]), t(b[3]));
    } else if !cx.on("x-picture-viewbox-missing") {
        let _ = write!(root, " viewBox=\"0 0 {pw} {ph}\"");
    }
    if cx.on("x-picture-event") {
        root.push_str(" onload=\"draw()\"");
    }
    let fill = if cx.on("x-picture-url-outside") {
        "url(https://example.org/paint.svg#p)"
    } else if cx.on("x-picture-url-dangling") {
        "url(#nothing)"
    } else {
        "url(#paint)"
    };
    let flip = match (n.st.flag("flipH"), n.st.flag("flipV")) {
        (false, false) => String::new(),
        (fh, fv) => format!(
            " transform=\"translate({} {}) scale({} {})\"",
            if fh { t(w) } else { "0".into() },
            if fv { t(h) } else { "0".into() },
            if fh { -1 } else { 1 },
            if fv { -1 } else { 1 }
        ),
    };
    let mut body = format!(
        "<defs><linearGradient id=\"paint\"><stop offset=\"0\" stop-color=\"#ffffff\"/></linearGradient></defs><g{flip}><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{fill}\" stroke=\"#000000\" stroke-width=\"{}\"/></g>",
        t(pad.max(0.0)),
        t(pad.max(0.0) + over),
        t(b[2]),
        t(b[3]),
        t(stroke)
    );
    if cx.on("x-picture-empty") {
        body = "<defs><linearGradient id=\"paint\"/></defs><g/>".to_owned();
    }
    if shows {
        let _ = write!(
            body,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" text-anchor=\"middle\">{}</text>",
            t(w / 2.0),
            t(h / 2.0),
            xml_text(&n.text)
        );
    }
    if cx.on("x-picture-script") {
        body.push_str("<script>draw()</script>");
    }
    if cx.on("x-picture-foreign-object") {
        body.push_str("<foreignObject width=\"10\" height=\"10\"><div xmlns=\"http://www.w3.org/1999/xhtml\">x</div></foreignObject>");
    }
    if cx.on("x-picture-href-outside") {
        body.push_str("<image href=\"https://example.org/a.png\" width=\"1\" height=\"1\"/>");
    }
    if cx.on("x-picture-xlink-outside") {
        body.push_str("<use xlink:href=\"shapes.svg#a\"/>");
    }
    if cx.on("x-picture-href-dangling") {
        body.push_str("<use href=\"#nothing\"/>");
    }
    if cx.on("x-picture-style-url") {
        body.push_str("<style>rect { fill: url(\"https://example.org/x.svg#a\") }</style>");
    }
    if cx.on("x-picture-too-big") {
        body.push_str("<!--");
        body.push_str(&"x".repeat(PICTURE_LIMIT));
        body.push_str("-->");
    }
    let name = if cx.on("x-picture-root-other") {
        "picture"
    } else {
        "svg"
    };
    let lead = if cx.on("x-picture-declaration") {
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
    } else if cx.on("x-picture-doctype") {
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n"
    } else {
        ""
    };
    let svg = if cx.on("x-picture-not-xml") {
        format!("{lead}<{name}{root}>{body}")
    } else {
        format!("{lead}<{name}{root}>{body}</{name}>")
    };
    Pic { at, svg, shows }
}

/// A text no picture shows (fourth round, ruling 9): spaces only, or `noLabel=1`.
fn label_unseen(n: &Node) -> bool {
    !n.text.is_empty() && (n.text.chars().all(|c| c == ' ') || n.st.flag("noLabel"))
}

/// Ruling 4 of the fourth round: a number of the style above 1000 or below -1000, or
/// a label of more than 100 000 characters.
fn open_to_either(n: &Node) -> bool {
    n.c.label.chars().count() > 100_000
        || n.st.keys.iter().any(|(_, v)| {
            v.trim()
                .parse::<f64>()
                .is_ok_and(|x| x > 1000.0 || x < -1000.0)
        })
}

fn cut_name(cx: &XCtx, name: &str) -> String {
    let cut: String = if cx.on("x-note-name-not-cut") {
        name.to_owned()
    } else {
        name.chars().take(40).collect()
    };
    note_form(cx, &cut)
}

fn note_form(cx: &XCtx, s: &str) -> String {
    if cx.on("x-note-control-raw") {
        return s.replace('\n', " ");
    }
    s.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

fn classify(cx: &XCtx, c: &XCell, st: &Style, parent: Kind) -> (Kind, Option<String>, bool) {
    if c.edge {
        return (Kind::Edge, None, false);
    }
    if !c.vertex {
        return (Kind::Other, None, false);
    }
    if parent == Kind::Edge && !cx.on("x-label-cell-exported") {
        return (Kind::LabelCell, None, false);
    }
    if st.token("group") && !cx.on("x-group-cell-rect") {
        return (Kind::GroupCell, None, false);
    }
    let frame = st.flag("container")
        && (parent == Kind::Layer || cx.on("x-frame-any-parent"))
        && (st.get("rotation").is_none()
            || cx.on("x-frame-rotated")
            || (cx.on("x-frame-rotation-zero") && st.number("rotation") == Some(0.0)))
        && !cx.on("x-trip-frame-wrapped-lost");
    let frame = frame
        || (cx.on("x-trip-frame-wrapped-lost")
            && st.flag("container")
            && parent == Kind::Layer
            && st.get("rotation").is_none()
            && c.attr("excalidrawId").is_none());
    let text = st.token("text");
    if text && cx.on("x-text-before-frame") {
        return (Kind::Text, None, false);
    }
    if frame {
        return (Kind::Frame, None, false);
    }
    if text {
        return (Kind::Text, None, false);
    }
    if st.token("image") || st.is("shape", "image") {
        let good = st
            .get("image")
            .is_some_and(|v| image_url(v).is_some() || (cx.on("x-image-any-url") && !v.is_empty()))
            && !(cx.on("x-trip-image-aspect") && st.get("imageAspect").is_some());
        return if good {
            (Kind::Image, None, false)
        } else {
            (Kind::Rect, None, true)
        };
    }
    // The `shape` key wins over a token (fourth round, ruling 12): the token makes
    // the shape only without a `shape` key or with the key saying the same.
    let token_of = |token: &str, fault: &str| {
        st.token(token) && (st.get("shape").is_none_or(|v| v == token) || cx.on(fault))
    };
    if token_of("ellipse", "x-ellipse-token-wins")
        || (st.is("shape", "ellipse") && !cx.on("x-ellipse-token-only"))
    {
        return (Kind::Ellipse, None, false);
    }
    if (token_of("rhombus", "x-rhombus-token-wins") || st.is("shape", "rhombus"))
        && !cx.on("x-diamond-as-rect")
    {
        return (Kind::Diamond, None, false);
    }
    let token = if cx.on("x-shape-name-style-order") {
        st.tokens
            .iter()
            .find_map(|have| RULE_8.iter().find(|t| *t == have))
    } else {
        RULE_8.iter().find(|t| st.token(t))
    };
    let name = if cx.on("x-shape-name-token") {
        token
            .map(|t| (*t).to_owned())
            .or(st.get("shape").map(str::to_owned))
    } else {
        st.get("shape")
            .map(str::to_owned)
            .or(token.map(|t| (*t).to_owned()))
    };
    match name {
        Some(n) if n.is_empty() && cx.on("x-drawn-empty-name-rect") => (Kind::Rect, None, false),
        Some(_) if cx.on("x-shape-key-ignored") && token.is_none() => (Kind::Rect, None, false),
        Some(n) => (Kind::Rect, Some(cut_name(cx, &n)), false),
        None => (Kind::Rect, None, false),
    }
}

/// Where the straight line from the centre of a box to a point leaves the box; the
/// centre when the point is inside. Also: whether the point lies on the border.
/// The attached end on a box towards a point (both already rounded, ruling 14): the
/// centre when the point is strictly inside the box or is the centre, else where the
/// ray from the centre leaves the box. Rounded values are multiples of 0.01, so a
/// margin within 1e-9 of zero is a point on the border.
fn attach(cx: &XCtx, bx: [f64; 4], to: (f64, f64)) -> (f64, f64) {
    let (hw, hh) = (bx[2] / 2.0, bx[3] / 2.0);
    let c = (bx[0] + hw, bx[1] + hh);
    let (dx, dy) = (to.0 - c.0, to.1 - c.1);
    if (dx.abs() < 1e-9 && dy.abs() < 1e-9) || cx.on("x-attached-centre") {
        return c;
    }
    let margin = (dx.abs() - hw).max(dy.abs() - hh);
    let inside = margin < -1e-9 || (cx.on("x-border-is-centre") && margin < 1e-9);
    if inside && !cx.on("x-inside-not-centre") {
        return c;
    }
    let mut t = f64::INFINITY;
    if dx.abs() >= 1e-9 {
        t = t.min(hw / dx.abs());
    }
    if dy.abs() >= 1e-9 {
        t = t.min(hh / dy.abs());
    }
    (c.0 + dx * t, c.1 + dy * t)
}

fn head(cx: &XCtx, marker: &str, filled: bool) -> (Value, Option<String>) {
    let pick = |full: &str, outline: &str| json!(if filled { full } else { outline });
    let v = match marker {
        "none" => Value::Null,
        "" if cx.on("x-head-empty-none") => Value::Null,
        "open" | "openThin" => {
            if cx.on("x-head-open-triangle") {
                json!("triangle")
            } else {
                json!("arrow")
            }
        }
        "classic" | "classicThin" | "block" | "blockThin" => {
            if cx.on("x-head-fill-ignored") {
                json!("triangle")
            } else {
                pick("triangle", "triangle_outline")
            }
        }
        "oval" => {
            if cx.on("x-head-oval-dot") {
                pick("dot", "circle_outline")
            } else {
                pick("circle", "circle_outline")
            }
        }
        "diamond" => pick("diamond", "diamond_outline"),
        "diamondThin" => {
            if cx.on("x-head-thin-unknown") {
                return (json!("arrow"), Some(cut_name(cx, marker)));
            }
            pick("diamond", "diamond_outline")
        }
        "baseDash" | "dash" => json!("bar"),
        "ERone" => json!(if cx.on("x-head-er-swapped") {
            "crowfoot_many"
        } else {
            "crowfoot_one"
        }),
        "ERmany" => json!(if cx.on("x-head-er-swapped") {
            "crowfoot_one"
        } else {
            "crowfoot_many"
        }),
        "ERoneToMany" => json!("crowfoot_one_or_many"),
        "ERmandOne" => json!(if cx.on("x-head-er-legacy") {
            "cardinality_one"
        } else {
            "cardinality_exactly_one"
        }),
        "ERzeroToOne" => json!("cardinality_zero_or_one"),
        "ERzeroToMany" => json!("cardinality_zero_or_many"),
        other => {
            if cx.on("x-head-other-null") {
                return (Value::Null, Some(cut_name(cx, other)));
            }
            return (json!("arrow"), Some(cut_name(cx, other)));
        }
    };
    (v, None)
}

fn font_family(cx: &XCtx, st: &Style) -> Value {
    let name = st.get("fontFamily").unwrap_or("");
    let n = match name {
        "Virgil" => 1,
        "Helvetica" => 2,
        "Cascadia" => 3,
        "Excalifont" => 5,
        "Nunito" => 6,
        "Lilita One" => 7,
        "Comic Shanns" => 8,
        "Liberation Sans" => 9,
        "Assistant" => 10,
        _ => {
            if cx.on("x-fontfamily-default-5") {
                5
            } else {
                2
            }
        }
    };
    if cx.on("x-fontfamily-name") && n != 2 {
        return json!(name);
    }
    if cx.on("x-fontfamily-cascadia") && n == 3 {
        return json!(4);
    }
    json!(n)
}

fn valid_seed(cx: &XCtx, s: &str) -> Option<u64> {
    if cx.on("x-seed-not-digits") {
        if let Ok(v) = s.parse::<f64>() {
            if v >= 0.0 && v.fract() == 0.0 && v <= 9_007_199_254_740_992.0 {
                return Some(v as u64);
            }
        }
    }
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let trimmed = s.trim_start_matches('0');
    if trimmed.len() > 19 {
        return None;
    }
    let v: u64 = if trimmed.is_empty() {
        0
    } else {
        trimmed.parse().ok()?
    };
    (v <= 9_007_199_254_740_992 || cx.on("x-seed-above-2-53")).then_some(v)
}

fn hash_seed(cx: &XCtx, id: &str) -> u64 {
    let h = if cx.on("x-seed-fnv1") {
        fnv1(id)
    } else {
        fnv1a(id)
    };
    if h == 0 && !cx.on("x-seed-zero-kept") {
        1
    } else {
        u64::from(h)
    }
}

fn link_of(cx: &XCtx, c: &XCell) -> Option<String> {
    let l = c.attr("link")?;
    let ok = ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| l.starts_with(p))
        || (cx.on("x-link-any") && !l.is_empty());
    (ok && !cx.any(&["x-link-dropped", "x-trip-link"])).then(|| l.to_owned())
}

fn stroke_width(cx: &XCtx, st: &Style) -> f64 {
    let default = if cx.on("x-strokewidth-default-2") {
        2.0
    } else {
        1.0
    };
    let v = st
        .number("strokeWidth")
        .filter(|v| *v > 0.0 || (cx.on("x-strokewidth-zero-kept") && *v >= 0.0))
        .unwrap_or(default);
    if cx.on("x-trip-width-grows") && st.flag("sketch") {
        v + 1.0
    } else {
        v
    }
}

fn stroke_style(cx: &XCtx, st: &Style) -> &'static str {
    let dashed =
        st.flag("dashed") || (cx.on("x-dashed-without-flag") && st.get("dashPattern").is_some());
    if !dashed {
        return "solid";
    }
    let first = st
        .get("dashPattern")
        .and_then(|p| {
            if cx.on("x-dash-space-only") {
                p.split(' ').find(|t| !t.is_empty())
            } else {
                p.split_whitespace().next()
            }
        })
        .and_then(plain_number);
    let limit = if cx.on("x-dotted-threshold") {
        4.000001
    } else {
        4.0
    };
    let dotted = first.is_some_and(|f| f < limit)
        && !cx.on("x-dotted-never")
        && !(cx.any(&["x-trip-dash-fixed", "x-trip-dotted"]) && st.get("fixDash").is_some());
    if dotted {
        "dotted"
    } else {
        "dashed"
    }
}

fn roughness(cx: &XCtx, st: &Style) -> f64 {
    let sketch = st.flag("sketch");
    let jiggle = st.number("jiggle").filter(|v| *v >= 0.0);
    let v = if sketch {
        if cx.any(&["x-jiggle-ignored", "x-trip-roughness"]) {
            1.0
        } else {
            jiggle.unwrap_or(if cx.on("x-roughness-default-0") {
                0.0
            } else {
                1.0
            })
        }
    } else if cx.on("x-roughness-no-sketch") {
        jiggle.unwrap_or(0.0)
    } else {
        0.0
    };
    if cx.on("x-trip-curve-fitting") && st.get("curveFitting").is_some() {
        v + 1.0
    } else {
        v
    }
}

fn fill_style(cx: &XCtx, st: &Style) -> String {
    if cx.on("x-fillstyle-always-solid") {
        return "solid".to_owned();
    }
    match st.get("fillStyle") {
        Some(v)
            if matches!(v, "hachure" | "cross-hatch" | "zigzag" | "solid")
                && !cx.on("x-trip-fillstyle") =>
        {
            if cx.on("x-fillstyle-zigzag") && v == "zigzag" {
                "hachure".to_owned()
            } else {
                v.to_owned()
            }
        }
        Some(v) if cx.on("x-fillstyle-any") => v.to_owned(),
        _ => {
            if st.flag("sketch") && !cx.on("x-fillstyle-sketch-ignored") {
                "hachure".to_owned()
            } else {
                "solid".to_owned()
            }
        }
    }
}

fn opacity(cx: &XCtx, st: &Style) -> f64 {
    let v = match st.number("opacity") {
        Some(v) if cx.on("x-opacity-unclamped") => v,
        Some(v) => v.clamp(0.0, 100.0),
        None => 100.0,
    };
    if cx.on("x-opacity-fraction") {
        v / 100.0
    } else if cx.on("x-trip-opacity") && v < 100.0 {
        v / 2.0
    } else {
        v
    }
}

fn angle(cx: &XCtx, st: &Style) -> f64 {
    let Some(deg) = st.number("rotation") else {
        return 0.0;
    };
    if cx.any(&["x-angle-degrees", "x-trip-angle"]) {
        return deg.rem_euclid(360.0);
    }
    let deg = if cx.on("x-angle-not-wrapped") {
        deg
    } else if cx.on("x-trip-angle-negative") {
        (-deg).rem_euclid(360.0)
    } else {
        deg.rem_euclid(360.0)
    };
    let deg = if deg >= 360.0 { 0.0 } else { deg };
    let a = deg * std::f64::consts::PI / 180.0;
    if cx.on("x-angle-two-decimals") {
        (a * 100.0).round() / 100.0
    } else {
        a
    }
}

fn abs_box(cx: &XCtx, c: &XCell, off: (f64, f64)) -> [f64; 4] {
    let Some(g) = &c.geom else {
        return if cx.on("x-no-geometry-offset") {
            [0.0; 4]
        } else {
            [off.0, off.1, 0.0, 0.0]
        };
    };
    let (mut x, mut y, mut w, mut h) = (off.0 + g.x, off.1 + g.y, g.w, g.h);
    if !cx.on("x-negative-size-kept") {
        if w < 0.0 {
            x += w;
            w = -w;
        }
        if h < 0.0 {
            y += h;
            h = -h;
        }
    }
    [x, y, w, h]
}

/// Whether a value lies so near a half of the second decimal that it may round
/// either way.
fn near_half(v: f64) -> bool {
    let t = (v * 100.0).abs();
    (t - t.floor() - 0.5).abs() < 1e-4
}

/// Rounded to two decimals, halves away from zero.
fn r2(v: f64) -> f64 {
    num::round_to(v, 2).parse().unwrap_or(v)
}

fn bounds(pts: &[(f64, f64)]) -> [f64; 4] {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in pts {
        b[0] = b[0].min(p.0);
        b[1] = b[1].min(p.1);
        b[2] = b[2].max(p.0);
        b[3] = b[3].max(p.1);
    }
    if pts.is_empty() {
        return [0.0; 4];
    }
    [b[0], b[1], b[2] - b[0], b[3] - b[1]]
}

/// The point at half the length of a path.
fn half_way(pts: &[(f64, f64)]) -> (f64, f64) {
    let len = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let total: f64 = pts.windows(2).map(|w| len(w[0], w[1])).sum();
    let mut left = total / 2.0;
    for w in pts.windows(2) {
        let l = len(w[0], w[1]);
        if l > 0.0 && left <= l {
            let t = left / l;
            return (
                w[0].0 + (w[1].0 - w[0].0) * t,
                w[0].1 + (w[1].1 - w[0].1) * t,
            );
        }
        left -= l;
    }
    pts.first().copied().unwrap_or((0.0, 0.0))
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Main(usize),
    Text(usize),
}

/// The scene and the notes the contract gives for a page.
pub fn export(page: &XPage, cx: &XCtx) -> Exported {
    let cells = &page.cells;
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, c) in cells.iter().enumerate() {
        first.entry(c.id.as_str()).or_insert(i);
    }
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); cells.len()];
    let mut root = None;
    for (i, c) in cells.iter().enumerate() {
        match &c.parent {
            None => {
                if root.is_none() {
                    root = Some(i);
                }
            }
            Some(p) => {
                if let Some(&pi) = first.get(p.as_str()) {
                    if pi != i {
                        children[pi].push(i);
                    }
                }
            }
        }
    }

    // The cells of the page in document order, depth first, without what is dropped.
    let mut nodes: Vec<Node> = Vec::new();
    let mut node_of: HashMap<usize, usize> = HashMap::new();
    // A cell, its parent among the nodes, its depth and the offset of its ancestors.
    type Open = (usize, Option<usize>, usize, (f64, f64));
    let mut stack: Vec<Open> = Vec::new();
    if let Some(r) = root {
        for &l in children[r].iter().rev() {
            stack.push((l, None, 0, (0.0, 0.0)));
        }
    }
    while let Some((ci, parent, depth, off)) = stack.pop() {
        let c = &cells[ci];
        let own = c.geom.as_ref().map_or((0.0, 0.0), |g| (g.x, g.y));
        let below =
            if (depth == 0 && cx.on("x-layer-offset-ignored")) || cx.on("x-geometry-relative") {
                (0.0, 0.0)
            } else {
                (off.0 + own.0, off.1 + own.1)
            };
        let kept_hidden = if depth == 0 {
            cx.on("x-hidden-layer-kept")
        } else {
            cx.on("x-hidden-kept")
        };
        if !c.visible && !kept_hidden {
            if cx.on("x-hidden-children-kept") && depth > 0 {
                for &k in children[ci].iter().rev() {
                    stack.push((k, parent, depth, below));
                }
            }
            continue;
        }
        if c.collapsed && cx.on("x-collapsed-dropped") {
            continue;
        }
        let st = Style::parse(&c.style, cx);
        let (kind, shape_name, not_embedded) = match parent {
            None => (Kind::Layer, None, false),
            Some(p) => classify(cx, c, &st, nodes[p].kind),
        };
        if kind == Kind::Layer && cx.on("x-locked-layer-dropped") && st.is("locked", "1") {
            continue;
        }
        // Neither a shape nor an edge: dropped with everything below it (ruling 1).
        if kind == Kind::Other && !cx.on("x-other-children-kept") {
            continue;
        }
        let ni = nodes.len();
        nodes.push(Node {
            c,
            st,
            parent,
            depth,
            off,
            kind,
            shape_name,
            not_embedded,
            text: String::new(),
            formatted: false,
            bx: [0.0; 4],
            raw: [0.0; 4],
            gives: false,
            path: None,
            pic: None,
        });
        node_of.insert(ci, ni);
        if kind == Kind::LabelCell && !cx.on("x-label-children-kept") {
            continue;
        }
        if cx.on("x-drawn-children-dropped") && nodes[ni].shape_name.is_some() {
            continue;
        }
        for &k in children[ci].iter().rev() {
            stack.push((k, Some(ni), depth + 1, below));
        }
    }

    let mut doubtful = 0usize;
    for n in &mut nodes {
        if matches!(
            n.kind,
            Kind::Layer | Kind::Other | Kind::LabelCell | Kind::GroupCell
        ) {
            continue;
        }
        let (text, formatted) = label_text(&n.c.label, n.st.flag("html"), cx);
        n.text = text;
        n.formatted = formatted;
        if cx.on("x-trip-label-background") && n.st.get("labelBackgroundColor").is_some() {
            n.text.clear();
        }
        if n.kind != Kind::Edge {
            n.raw = abs_box(cx, n.c, n.off);
            n.bx = n.raw.map(r2);
            n.gives = match n.kind {
                Kind::Text => !n.text.is_empty() || cx.on("x-empty-text-kept"),
                _ => true,
            };
            // Rule 9 of the fourth round: a drawn shape, when its width and height as
            // the file has them (ruling 1) are above 0 after rounding.
            let (gw, gh) = n.c.geom.as_ref().map_or((0.0, 0.0), |g| (g.w, g.h));
            let above = if cx.on("x-drawn-zero-image") {
                true
            } else if cx.on("x-drawn-negative-image") {
                r2(gw.abs()) > 0.0 && r2(gh.abs()) > 0.0
            } else if cx.on("x-drawn-tiny-unrounded") {
                gw > 0.0 && gh > 0.0
            } else {
                r2(gw) > 0.0 && r2(gh) > 0.0
            };
            let named = n.shape_name.is_some()
                && !(cx.on("x-drawn-token-rect") && n.st.get("shape").is_none());
            let drawn = (named && above && !cx.on("x-drawn-as-rect"))
                || (n.not_embedded && cx.on("x-drawn-not-embedded"));
            if drawn {
                let pic = picture(cx, n);
                let open = named && open_to_either(n);
                doubtful += usize::from(open);
                let too_large = match cx.oversize {
                    Oversize::Standin => {
                        n.c.label.len() > PICTURE_LIMIT
                            || (pic.svg.len() > PICTURE_LIMIT && !cx.on("x-picture-too-big"))
                            || (open && fnv1a(&n.c.id) % 2 == 1)
                    }
                    Oversize::Never => false,
                    Oversize::LongText => open,
                };
                if !too_large {
                    n.pic = Some(pic);
                }
            }
        }
    }

    // Edges: their paths.
    let mut fragile = false;
    for ni in 0..nodes.len() {
        if nodes[ni].kind != Kind::Edge {
            continue;
        }
        let end_shape = |id: &Option<String>| -> Option<usize> {
            let ci = *first.get(id.as_deref()?)?;
            let s = *node_of.get(&ci)?;
            let k = nodes[s].kind;
            let shape = matches!(
                k,
                Kind::Text | Kind::Image | Kind::Ellipse | Kind::Diamond | Kind::Rect
            ) || (k == Kind::Frame && cx.on("x-attached-frame"));
            (shape && nodes[s].gives).then_some(s)
        };
        let n = &nodes[ni];
        let off = if cx.on("x-edge-offsets-ignored") {
            (0.0, 0.0)
        } else {
            n.off
        };
        // The points of a path are rounded first (ruling 14).
        let rounded = !cx.on("x-points-unrounded");
        let at = |p: (f64, f64)| {
            if rounded {
                (r2(p.0 + off.0), r2(p.1 + off.1))
            } else {
                (p.0 + off.0, p.1 + off.1)
            }
        };
        let g = n.c.geom.clone().unwrap_or_default();
        let wps: Vec<(f64, f64)> = if cx.on("x-waypoints-dropped") {
            Vec::new()
        } else {
            g.points.iter().map(|p| at(*p)).collect()
        };
        let mut sp = g.source_point.map(at);
        let mut tp = g.target_point.map(at);
        let s_att = end_shape(&n.c.source);
        let t_att = end_shape(&n.c.target);
        if cx.on("x-no-points-origin") {
            sp = sp.or(Some((0.0, 0.0)));
            tp = tp.or(Some((0.0, 0.0)));
        }
        if (s_att.is_none() && sp.is_none()) || (t_att.is_none() && tp.is_none()) {
            continue;
        }
        let centre = |s: usize| {
            let b = nodes[s].bx;
            (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)
        };
        let other = |att: Option<usize>, pt: Option<(f64, f64)>| match (att, pt) {
            (Some(_), Some(p)) if cx.on("x-neighbour-point") => p,
            (Some(s), _) => centre(s),
            (None, Some(p)) => p,
            (None, None) => (0.0, 0.0),
        };
        let far = cx.on("x-neighbour-far");
        let s_nb = match wps.first() {
            Some(w) if !far => *w,
            _ => other(t_att, tp),
        };
        let t_nb = match wps.last() {
            Some(w) if !far => *w,
            _ => other(s_att, sp),
        };
        let mut end = |att: Option<usize>, pt: Option<(f64, f64)>, nb: (f64, f64)| match att {
            Some(s) => {
                if let (true, Some(p)) = (cx.on("x-attached-source-point"), pt) {
                    return p;
                }
                let clip = match &nodes[s].pic {
                    Some(pic) if cx.on("x-drawn-edge-element-box") => pic.at.map(r2),
                    _ => nodes[s].bx,
                };
                let p = attach(cx, clip, nb);
                // Within reach of a rounding half, the last bit of the division decides.
                fragile |= near_half(p.0) || near_half(p.1);
                if rounded {
                    (r2(p.0), r2(p.1))
                } else {
                    p
                }
            }
            None => pt.unwrap_or((0.0, 0.0)),
        };
        let mut pts = vec![end(s_att, sp, s_nb)];
        pts.extend(wps.iter().copied());
        pts.push(end(t_att, tp, t_nb));
        if cx.on("x-trip-end-shift") && s_att.is_none() && n.c.attr("excalidrawId").is_some() {
            pts[0].0 += 1.0;
        }
        nodes[ni].path = Some(Path {
            pts,
            ends: [s_att, t_att],
        });
        nodes[ni].gives = true;
    }

    // Groups: shapes with an element somewhere below.
    let count = nodes.len();
    let mut below = vec![false; count];
    for ni in (0..count).rev() {
        if let Some(p) = nodes[ni].parent {
            if nodes[ni].gives || below[ni] {
                below[p] = true;
            }
        }
    }
    let is_group = |ni: usize| {
        matches!(
            nodes[ni].kind,
            Kind::GroupCell | Kind::Text | Kind::Image | Kind::Ellipse | Kind::Diamond | Kind::Rect
        ) && (below[ni]
            || (cx.on("x-group-any-children") && nodes.iter().any(|n| n.parent == Some(ni))))
            && !(cx.on("x-empty-text-not-group")
                && nodes[ni].kind == Kind::Text
                && !nodes[ni].gives)
    };

    let has_text = |ni: usize| {
        let n = &nodes[ni];
        let drawn = n.pic.is_some();
        let holder = (matches!(n.kind, Kind::Rect | Kind::Ellipse | Kind::Diamond)
            && (!drawn || cx.any(&["x-drawn-bound-text", "x-drawn-free-text"])))
            || (n.kind == Kind::Edge && n.gives)
            || (n.kind == Kind::Image && cx.on("x-image-label-exported"));
        holder && (!n.text.is_empty() || cx.on("x-empty-bound-text"))
    };

    // The order written: document order, a frame after the last element inside it.
    let mut written: Vec<Part> = Vec::new();
    let mut late: Vec<Part> = Vec::new();
    let mut pending: Option<usize> = None;
    for ni in 0..count {
        if let Some(f) = pending {
            if nodes[ni].depth <= nodes[f].depth {
                written.push(Part::Main(f));
                pending = None;
            }
        }
        if !nodes[ni].gives {
            continue;
        }
        if nodes[ni].kind == Kind::Frame {
            if cx.on("x-frame-first") {
                written.push(Part::Main(ni));
            } else if cx.on("x-frame-last") {
                late.push(Part::Main(ni));
            } else {
                pending = Some(ni);
            }
            continue;
        }
        let text = has_text(ni);
        if text && cx.on("x-text-before-shape") {
            written.push(Part::Text(ni));
        }
        written.push(Part::Main(ni));
        if text && !cx.on("x-text-before-shape") {
            if cx.on("x-text-at-end") {
                late.push(Part::Text(ni));
            } else {
                written.push(Part::Text(ni));
            }
        }
    }
    if let Some(f) = pending {
        written.push(Part::Main(f));
    }
    written.extend(late);

    // Ids, in the order written.
    let natural = |ni: usize| -> String {
        let c = nodes[ni].c;
        match c.attr("excalidrawId") {
            Some(e)
                if (!e.is_empty() || cx.on("x-id-empty-attr")) && !cx.on("x-id-cell-always") =>
            {
                e.to_owned()
            }
            _ => c.id.clone(),
        }
    };
    let mut taken: HashSet<String> = HashSet::new();
    let mut main_id: HashMap<usize, String> = HashMap::new();
    let mut text_id: HashMap<usize, String> = HashMap::new();
    for part in &written {
        let base = match part {
            Part::Main(ni) => natural(*ni),
            Part::Text(ni) => format!(
                "{}{}",
                natural(*ni),
                if cx.on("x-id-label-suffix") {
                    "-text"
                } else {
                    "-label"
                }
            ),
        };
        let mut id = base.clone();
        if taken.contains(&id) && !cx.any(&["x-id-dup-kept", "x-refs-dup-id"]) {
            let mut k = if cx.on("x-id-dup-suffix-1") { 1 } else { 2 };
            loop {
                id = format!("{base}-{k}");
                if !taken.contains(&id) || cx.on("x-id-dup-not-free") {
                    break;
                }
                k += 1;
            }
        }
        taken.insert(id.clone());
        match part {
            Part::Main(ni) => main_id.insert(*ni, id),
            Part::Text(ni) => {
                // Whether the text of an element whose id was changed takes the changed
                // id or the first one before `-label` is not said.
                if main_id.get(ni).is_some_and(|m| *m != natural(*ni)) {
                    fragile = true;
                }
                text_id.insert(*ni, id)
            }
        };
    }

    let group_ids = |ni: usize, own: bool| -> Value {
        if cx.on("x-group-none") {
            return json!([]);
        }
        let gid = |g: usize| {
            if cx.on("x-group-attr-id") {
                natural(g)
            } else {
                nodes[g].c.id.clone()
            }
        };
        let mut ids: Vec<String> = Vec::new();
        let mut up = nodes[ni].parent;
        while let Some(p) = up {
            if is_group(p) || (cx.on("x-frame-in-groups") && nodes[p].kind == Kind::Frame) {
                ids.push(gid(p));
            }
            up = nodes[p].parent;
        }
        if cx.on("x-group-direct-only") {
            ids.truncate(1);
        }
        if cx.on("x-group-farthest-first") {
            ids.reverse();
        }
        if own && is_group(ni) && !cx.on("x-group-self-missing") {
            if cx.on("x-group-self-last") {
                ids.push(gid(ni));
            } else {
                ids.insert(0, gid(ni));
            }
        }
        json!(ids)
    };
    let frame_id = |ni: usize| -> Value {
        if cx.any(&["x-frame-id-missing", "x-trip-frame-id"]) {
            return Value::Null;
        }
        let mut up = nodes[ni].parent;
        let mut direct = true;
        while let Some(p) = up {
            if nodes[p].kind == Kind::Frame {
                if cx.on("x-frame-id-direct") && !direct {
                    return Value::Null;
                }
                return if cx.any(&["x-frame-id-cell", "x-refs-frame-id"]) {
                    json!(nodes[p].c.id)
                } else {
                    json!(main_id.get(&p).cloned().unwrap_or_default())
                };
            }
            direct = false;
            up = nodes[p].parent;
        }
        Value::Null
    };

    // Which arrows are bound to which shape.
    let is_arrow = |ni: usize| {
        let st = &nodes[ni].st;
        let (s, e) = (
            st.get("startArrow")
                .unwrap_or(if cx.on("x-start-default-classic") {
                    "classic"
                } else {
                    "none"
                }),
            st.get("endArrow")
                .unwrap_or(if cx.on("x-end-default-none") {
                    "none"
                } else {
                    "classic"
                }),
        );
        if cx.on("x-line-always") {
            false
        } else if cx.on("x-arrow-always") {
            true
        } else if cx.on("x-arrow-by-end") {
            e != "none"
        } else {
            s != "none" || e != "none"
        }
    };
    let mut bound: HashMap<usize, Vec<Value>> = HashMap::new();
    for part in &written {
        let Part::Main(ni) = part else { continue };
        let n = &nodes[*ni];
        let Some(path) = &n.path else { continue };
        if !(is_arrow(*ni) || cx.on("x-binding-on-line")) || cx.on("x-bound-arrow-unlisted") {
            continue;
        }
        let entry = json!({"id": main_id.get(ni).cloned().unwrap_or_default(), "type": "arrow"});
        let mut seen: Vec<usize> = Vec::new();
        for s in path.ends.iter().flatten() {
            if seen.contains(s) && !cx.on("x-bound-arrow-twice") {
                continue;
            }
            seen.push(*s);
            bound.entry(*s).or_default().push(entry.clone());
        }
    }

    let mut out = Exported {
        background: match page.background.as_deref() {
            _ if cx.on("x-background-ignored") => "#ffffff".to_owned(),
            Some(b) if cx.on("x-background-raw") => b.to_owned(),
            Some("none") if cx.on("x-background-none-transparent") => "transparent".to_owned(),
            Some(b) => hex(b).unwrap_or_else(|| "#ffffff".to_owned()),
            None => {
                if cx.on("x-background-default") {
                    "transparent".to_owned()
                } else {
                    "#ffffff".to_owned()
                }
            }
        },
        fragile,
        doubtful,
        ..Exported::default()
    };
    let mut bad_colours: HashMap<usize, usize> = HashMap::new();

    let common = |el: &mut Element, ni: usize, id: &str, kind: &str| {
        let n = &nodes[ni];
        el.cell = n.c.id.clone();
        el.is("id", json!(id));
        el.is("type", json!(kind));
        let seed =
            n.c.attr("excalidrawSeed")
                .filter(|_| !cx.any(&["x-seed-attr-ignored", "x-trip-seed"]))
                .and_then(|s| valid_seed(cx, s))
                .unwrap_or_else(|| hash_seed(cx, id));
        el.is("seed", json!(seed));
        el.is(
            "version",
            json!(if cx.on("x-element-version") { 2 } else { 1 }),
        );
        el.is("versionNonce", json!(0));
        el.is("isDeleted", json!(false));
        el.is("updated", json!(1));
        el.is(
            "locked",
            json!(cx.on("x-locked-kept") && n.st.is("locked", "1")),
        );
        if !cx.on("x-index-missing") {
            el.is("index", Value::Null);
        }
        match link_of(cx, n.c) {
            Some(l) => el.is("link", json!(l)),
            None => {
                if !cx.on("x-link-null-missing") {
                    el.is("link", Value::Null);
                }
            }
        }
        el.is("frameId", frame_id(ni));
        el.is("boundElements", json!([]));
    };
    let styled = |el: &mut Element, st: &Style, bad: &mut usize| {
        let stroke_default = if cx.on("x-colour-default-stroke") {
            "#1e1e1e"
        } else {
            STROKE
        };
        el.is(
            "strokeColor",
            json!(colour(cx, st.get("strokeColor"), stroke_default, bad)),
        );
        el.put("strokeWidth", Want::N(stroke_width(cx, st)));
        el.is("strokeStyle", json!(stroke_style(cx, st)));
        el.put("roughness", Want::N(roughness(cx, st)));
        el.put("opacity", Want::N(opacity(cx, st)));
    };
    let fixed = |el: &mut Element, stroke: &str, width: f64| {
        el.is("strokeColor", json!(stroke));
        el.is("backgroundColor", json!("transparent"));
        el.is("fillStyle", json!("solid"));
        el.put("strokeWidth", Want::N(width));
        el.is("strokeStyle", json!("solid"));
        el.put("roughness", Want::N(0.0));
        el.is("roundness", Value::Null);
    };
    let boxed = |el: &mut Element, b: [f64; 4], loose: bool| {
        for (k, v) in ["x", "y", "width", "height"].iter().zip(b) {
            el.put(k, if loose { Want::Loose(v) } else { Want::N(v) });
        }
    };

    for part in &written {
        let mut el = Element::default();
        match *part {
            Part::Main(ni) => {
                let n = &nodes[ni];
                let id = main_id.get(&ni).cloned().unwrap_or_default();
                let mut bad = 0usize;
                let mut refs: Vec<Value> = Vec::new();
                if has_text(ni)
                    && !cx.on("x-bound-text-unlisted")
                    && n.kind != Kind::Edge
                    && !(n.pic.is_some() && cx.on("x-drawn-free-text"))
                {
                    let t = text_id.get(&ni).cloned().unwrap_or_default();
                    refs.push(json!({"id": if cx.on("x-refs-bound-text") { format!("{t}-x") } else { t }, "type": "text"}));
                }
                refs.extend(bound.get(&ni).cloned().unwrap_or_default());
                if cx.on("x-bound-arrows-first") && refs.len() > 1 {
                    refs.rotate_left(1);
                }
                match n.kind {
                    Kind::Frame => {
                        common(&mut el, ni, &id, "frame");
                        boxed(&mut el, n.bx, false);
                        el.put("angle", Want::Angle(0.0));
                        if cx.on("x-frame-styled") {
                            styled(&mut el, &n.st, &mut bad);
                            bad = 0;
                            el.is("backgroundColor", json!("transparent"));
                            el.is("fillStyle", json!("solid"));
                            el.is("roundness", Value::Null);
                        } else {
                            fixed(&mut el, "#bbbbbb", 2.0);
                            el.put("opacity", Want::N(100.0));
                        }
                        el.is(
                            "name",
                            if n.text.is_empty() && !cx.on("x-frame-name-empty") {
                                Value::Null
                            } else {
                                json!(n.text)
                            },
                        );
                        el.is("groupIds", json!([]));
                        el.is("frameId", Value::Null);
                        el.is(
                            "boundElements",
                            Value::Array(bound.get(&ni).cloned().unwrap_or_default()),
                        );
                    }
                    Kind::Text => {
                        common(&mut el, ni, &id, "text");
                        boxed(&mut el, n.bx, false);
                        el.put("angle", Want::Angle(angle(cx, &n.st)));
                        text_members(cx, &mut el, &n.st, &n.text, true, &mut bad);
                        el.put("opacity", Want::N(opacity(cx, &n.st)));
                        el.put("containerId", Want::NullOrAbsent);
                        el.is("groupIds", group_ids(ni, true));
                        el.is("boundElements", Value::Array(refs));
                    }
                    Kind::Image => {
                        common(&mut el, ni, &id, "image");
                        // A picture that came back from Excalidraw, for the faults of
                        // the round trip.
                        let back = n.c.attr("excalidrawId").is_some()
                            && n.st
                                .get("image")
                                .is_some_and(|v| v.starts_with("data:image/svg+xml"));
                        let mut b = n.bx;
                        if back && cx.on("x-trip-drawn-box") {
                            b[0] += 0.5;
                        }
                        boxed(&mut el, b, false);
                        el.put(
                            "angle",
                            Want::Angle(
                                angle(cx, &n.st)
                                    + if back && cx.on("x-trip-drawn-angle") {
                                        0.01
                                    } else {
                                        0.0
                                    },
                            ),
                        );
                        if cx.on("x-image-styled") {
                            styled(&mut el, &n.st, &mut bad);
                            bad = 0;
                            el.is("backgroundColor", json!("transparent"));
                            el.is("fillStyle", json!("solid"));
                            el.is("roundness", Value::Null);
                        } else {
                            fixed(&mut el, "transparent", 1.0);
                            el.put("opacity", Want::N(opacity(cx, &n.st)));
                        }
                        let file_id = if cx.on("x-image-file-id") {
                            format!("file-{id}")
                        } else {
                            id.clone()
                        };
                        el.is("fileId", json!(file_id));
                        el.is(
                            "status",
                            json!(if cx.on("x-image-status") {
                                "pending"
                            } else {
                                "saved"
                            }),
                        );
                        let flip = |k: &str| if n.st.flag(k) { -1 } else { 1 };
                        let (sx, sy) = (flip("flipH"), flip("flipV"));
                        el.is(
                            "scale",
                            if cx.on("x-image-scale-ignored") {
                                json!([1, 1])
                            } else if cx.on("x-image-scale-swapped") {
                                json!([sy, sx])
                            } else {
                                json!([sx, sy])
                            },
                        );
                        el.is("crop", Value::Null);
                        el.is("groupIds", group_ids(ni, true));
                        el.is("boundElements", Value::Array(refs));
                        let (mime, data) =
                            n.st.get("image")
                                .and_then(image_url)
                                .unwrap_or_else(|| ("image/png".to_owned(), "AA==".to_owned()));
                        let mime = if cx.on("x-image-mime-fixed") {
                            "image/png".to_owned()
                        } else {
                            mime
                        };
                        let data = if back && cx.on("x-trip-drawn-file") {
                            format!("{data}AAAA")
                        } else {
                            data
                        };
                        let url = if cx.on("x-image-url-comma") {
                            format!("data:{mime},{data}")
                        } else {
                            format!("data:{mime};base64,{data}")
                        };
                        if !cx.any(&["x-image-file-missing", "x-refs-file"]) {
                            out.files.push((
                                file_id.clone(),
                                json!({"id": file_id, "mimeType": mime, "dataURL": url,
                                       "created": if cx.on("x-image-created") { 0 } else { 1 }}),
                            ));
                        }
                    }
                    Kind::Ellipse | Kind::Diamond | Kind::Rect if n.pic.is_some() => {
                        let Some(pic) = &n.pic else { continue };
                        common(&mut el, ni, &id, "image");
                        for (k, v) in ["x", "y", "width", "height"].iter().zip(pic.at) {
                            el.put(k, Want::Free(v));
                        }
                        let turn = angle(cx, &n.st);
                        el.put(
                            "angle",
                            Want::Angle(if cx.on("x-drawn-angle-zero") {
                                0.0
                            } else {
                                turn
                            }),
                        );
                        fixed(&mut el, "transparent", 1.0);
                        let mut seen = 0usize;
                        let stroke = colour(cx, n.st.get("strokeColor"), STROKE, &mut seen);
                        let fill = colour(cx, n.st.get("fillColor"), FILL, &mut seen);
                        if cx.on("x-drawn-stroke-kept") {
                            el.is("strokeColor", json!(stroke));
                        }
                        if cx.on("x-drawn-fill-kept") {
                            el.is("backgroundColor", json!(fill));
                        }
                        if cx.on("x-drawn-colour-note") {
                            bad = seen;
                        }
                        el.put(
                            "opacity",
                            Want::N(if cx.on("x-drawn-opacity-100") {
                                100.0
                            } else {
                                opacity(cx, &n.st)
                            }),
                        );
                        let file_id = if cx.on("x-drawn-file-id") {
                            format!("file-{id}")
                        } else {
                            id.clone()
                        };
                        el.is("fileId", json!(file_id));
                        el.is(
                            "status",
                            json!(if cx.on("x-drawn-status") {
                                "pending"
                            } else {
                                "saved"
                            }),
                        );
                        let flip = |k: &str| if n.st.flag(k) { -1 } else { 1 };
                        el.is(
                            "scale",
                            if cx.on("x-drawn-scale-flips") {
                                json!([flip("flipH"), flip("flipV")])
                            } else {
                                json!([1, 1])
                            },
                        );
                        el.is("crop", Value::Null);
                        el.is(
                            "groupIds",
                            if cx.on("x-drawn-groups-none") {
                                json!([])
                            } else {
                                group_ids(ni, !cx.on("x-drawn-group-self-missing"))
                            },
                        );
                        el.is(
                            "boundElements",
                            Value::Array(if cx.on("x-drawn-bound-arrow-unlisted") {
                                Vec::new()
                            } else {
                                refs
                            }),
                        );
                        if cx.on("x-drawn-link-dropped") {
                            el.is("link", Value::Null);
                        }
                        if cx.on("x-drawn-seed-hash") {
                            el.is("seed", json!(hash_seed(cx, &id)));
                        }
                        if cx.on("x-drawn-frame-id-null") {
                            el.is("frameId", Value::Null);
                        }
                        el.drawn = Some(Drawn {
                            cell: n.bx,
                            angle: turn,
                            svg: pic.svg.clone(),
                        });
                    }
                    Kind::Ellipse | Kind::Diamond | Kind::Rect => {
                        let kind = match n.kind {
                            Kind::Ellipse => "ellipse",
                            Kind::Diamond => "diamond",
                            _ => "rectangle",
                        };
                        common(&mut el, ni, &id, kind);
                        boxed(&mut el, n.bx, false);
                        el.put("angle", Want::Angle(angle(cx, &n.st)));
                        styled(&mut el, &n.st, &mut bad);
                        let fill_default = if cx.on("x-colour-default-fill") {
                            "transparent"
                        } else {
                            FILL
                        };
                        el.is(
                            "backgroundColor",
                            json!(colour(cx, n.st.get("fillColor"), fill_default, &mut bad)),
                        );
                        el.is("fillStyle", json!(fill_style(cx, &n.st)));
                        let rounded = (n.st.flag("rounded")
                            && !(cx.on("x-trip-arc-size")
                                && n.st.get("absoluteArcSize").is_some()))
                            || (cx.on("x-roundness-always") && n.kind == Kind::Rect);
                        let round = match n.kind {
                            Kind::Rect if rounded => {
                                json!({"type": if cx.on("x-roundness-rect-2") { 2 } else { 3 }})
                            }
                            Kind::Diamond if rounded => {
                                json!({"type": if cx.on("x-roundness-diamond-3") { 3 } else { 2 }})
                            }
                            Kind::Ellipse if rounded && cx.on("x-roundness-ellipse") => {
                                json!({"type": 2})
                            }
                            _ => Value::Null,
                        };
                        el.is("roundness", round);
                        el.is("groupIds", group_ids(ni, true));
                        el.is("boundElements", Value::Array(refs));
                        if has_text(ni) || cx.on("x-colour-font-always") {
                            // The font colour of its text is a colour the result uses.
                            let mut scratch = Element::default();
                            text_members(cx, &mut scratch, &n.st, &n.text, false, &mut bad);
                        }
                    }
                    Kind::Edge => {
                        let Some(path) = &n.path else { continue };
                        let arrow = is_arrow(ni);
                        common(&mut el, ni, &id, if arrow { "arrow" } else { "line" });
                        let loose = false;
                        let b = bounds(&path.pts);
                        let origin = path.pts[0];
                        let size = if cx.on("x-edge-box-zero") {
                            (0.0, 0.0)
                        } else {
                            (b[2], b[3])
                        };
                        boxed(&mut el, [origin.0, origin.1, size.0, size.1], loose);
                        let rel: Vec<(f64, f64)> = path
                            .pts
                            .iter()
                            .map(|p| {
                                if cx.on("x-points-absolute") {
                                    *p
                                } else {
                                    (p.0 - origin.0, p.1 - origin.1)
                                }
                            })
                            .collect();
                        el.put("points", Want::Points(rel, loose));
                        el.put(
                            "angle",
                            Want::Angle(if cx.on("x-edge-angle") {
                                angle(cx, &n.st)
                            } else {
                                0.0
                            }),
                        );
                        styled(&mut el, &n.st, &mut bad);
                        let mut unused = 0usize;
                        el.is(
                            "backgroundColor",
                            if cx.on("x-edge-fill") {
                                json!(colour(cx, n.st.get("fillColor"), FILL, &mut unused))
                            } else {
                                json!("transparent")
                            },
                        );
                        el.is("fillStyle", json!("solid"));
                        let curved = n.st.flag("curved")
                            && (path.pts.len() >= 3 || cx.on("x-curved-two-points"))
                            && !cx.on("x-curved-ignored");
                        el.is(
                            "roundness",
                            if curved {
                                json!({"type": 2})
                            } else {
                                Value::Null
                            },
                        );
                        el.is(
                            "elbowed",
                            json!(cx.on("x-elbowed-style") && n.st.get("edgeStyle").is_some()),
                        );
                        el.is("lastCommittedPoint", Value::Null);
                        let fill_default = !cx.on("x-fill-default-0");
                        let filled = |k: &str| match n.st.get(k) {
                            Some(v) if cx.on("x-fill-zero-text") => v != "0",
                            Some(_) => n.st.number(k) != Some(0.0),
                            None => fill_default,
                        };
                        let start =
                            n.st.get("startArrow")
                                .unwrap_or(if cx.on("x-start-default-classic") {
                                    "classic"
                                } else {
                                    "none"
                                });
                        let end =
                            n.st.get("endArrow")
                                .unwrap_or(if cx.on("x-end-default-none") {
                                    "none"
                                } else {
                                    "classic"
                                });
                        let (sh, _) = head(cx, start, filled("startFill"));
                        let (eh, _) = head(cx, end, filled("endFill"));
                        if cx.on("x-heads-swapped") {
                            el.is("startArrowhead", eh);
                            el.is("endArrowhead", sh);
                        } else {
                            el.is("startArrowhead", sh);
                            el.is("endArrowhead", eh);
                        }
                        let binding = |s: Option<usize>| match s {
                            Some(s)
                                if (arrow || cx.on("x-binding-on-line"))
                                    && !cx.on("x-binding-missing")
                                    && !(nodes[s].pic.is_some()
                                        && cx.on("x-drawn-edge-unbound")) =>
                            {
                                let to = if cx.on("x-refs-binding") {
                                    nodes[s].c.id.clone() + "-shape"
                                } else if cx.on("x-binding-cell-id") {
                                    nodes[s].c.id.clone()
                                } else {
                                    main_id.get(&s).cloned().unwrap_or_default()
                                };
                                json!({"elementId": to, "focus": 0,
                                       "gap": if cx.on("x-binding-gap-0") { 0 } else { 1 }})
                            }
                            _ => Value::Null,
                        };
                        el.is("startBinding", binding(path.ends[0]));
                        el.is("endBinding", binding(path.ends[1]));
                        el.is("groupIds", group_ids(ni, false));
                        let mut own = Vec::new();
                        if has_text(ni) && arrow && !cx.on("x-bound-text-unlisted") {
                            own.push(json!({"id": text_id.get(&ni).cloned().unwrap_or_default(), "type": "text"}));
                        }
                        el.is("boundElements", Value::Array(own));
                        if has_text(ni) {
                            let mut scratch = Element::default();
                            text_members(cx, &mut scratch, &n.st, &n.text, false, &mut bad);
                        }
                    }
                    _ => continue,
                }
                bad_colours.insert(ni, bad);
            }
            Part::Text(ni) => {
                let n = &nodes[ni];
                let id = text_id.get(&ni).cloned().unwrap_or_default();
                let owner = main_id.get(&ni).cloned().unwrap_or_default();
                common(&mut el, ni, &id, "text");
                // Its seed is the hash of its own id and its link null (ruling 13).
                if !cx.on("x-text-seed-cell") {
                    el.is("seed", json!(hash_seed(cx, &id)));
                }
                if !cx.on("x-text-link-cell") {
                    el.is("link", Value::Null);
                }
                let mut unused = 0usize;
                text_members(cx, &mut el, &n.st, &n.text, false, &mut unused);
                let fs = match el.get("fontSize") {
                    Some(Want::N(v)) if cx.on("x-text-size-unrounded") => *v,
                    Some(Want::N(v)) => r2(*v),
                    _ => 12.0,
                };
                let lines: Vec<&str> = n.text.split('\n').collect();
                let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
                let w = if cx.on("x-text-width-factor") {
                    0.5
                } else {
                    0.6
                } * fs
                    * longest as f64;
                let h = 1.25
                    * fs
                    * if cx.on("x-text-height-single") {
                        1.0
                    } else {
                        lines.len() as f64
                    };
                let edge = n.kind == Kind::Edge;
                let (centre, loose) = match &n.path {
                    Some(p) => (
                        if cx.on("x-text-edge-midpoint") {
                            let (a, b) = (p.pts[0], p.pts[p.pts.len() - 1]);
                            ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
                        } else {
                            half_way(&p.pts)
                        },
                        false,
                    ),
                    None => ((n.bx[0] + n.bx[2] / 2.0, n.bx[1] + n.bx[3] / 2.0), false),
                };
                let corner = if cx.on("x-text-not-centred") {
                    centre
                } else {
                    (centre.0 - w / 2.0, centre.1 - h / 2.0)
                };
                boxed(&mut el, [corner.0, corner.1, w, h], loose);
                if n.path.is_none() && !cx.on("x-text-not-centred") {
                    // Whether a text is centred on its shape's box before or after the
                    // box is rounded is not said: both are accepted.
                    let other = (
                        n.raw[0] + n.raw[2] / 2.0 - w / 2.0,
                        n.raw[1] + n.raw[3] / 2.0 - h / 2.0,
                    );
                    for (k, a, b) in [("x", corner.0, other.0), ("y", corner.1, other.1)] {
                        let (ta, tb) = (num::round_to(a, 2), num::round_to(b, 2));
                        if ta != tb {
                            let both = [ta, tb]
                                .iter()
                                .filter_map(|t| serde_json::from_str::<Value>(t).ok())
                                .collect();
                            el.put(k, Want::Either(both));
                        }
                    }
                }
                el.put(
                    "angle",
                    Want::Angle(if edge && !cx.on("x-edge-text-angle") {
                        0.0
                    } else {
                        angle(cx, &n.st)
                    }),
                );
                el.put(
                    "opacity",
                    Want::N(if cx.on("x-text-opacity-100") {
                        100.0
                    } else {
                        opacity(cx, &n.st)
                    }),
                );
                let arrow = edge && is_arrow(ni);
                let contained = (!edge || arrow || cx.on("x-line-text-bound"))
                    && !cx.any(&["x-container-id-missing", "x-trip-container"])
                    && !(n.pic.is_some() && cx.on("x-drawn-free-text"));
                el.is(
                    "containerId",
                    if contained {
                        json!(if cx.on("x-refs-container") {
                            format!("{}-shape", n.c.id)
                        } else if cx.on("x-container-cell-id") {
                            n.c.id.clone()
                        } else {
                            owner
                        })
                    } else {
                        Value::Null
                    },
                );
                el.is(
                    "groupIds",
                    group_ids(ni, !edge && !cx.on("x-group-text-not-self")),
                );
            }
        }
        if cx.on("x-holds-doubled") && el.text("type") == Some("ellipse") {
            let mut twin = el.clone();
            let id = format!("{}-twin", el.text("id").unwrap_or_default());
            twin.is("id", json!(id));
            twin.is("boundElements", json!([]));
            out.elements.push(twin);
        }
        out.elements.push(el);
    }
    for (ni, n) in nodes.iter().enumerate() {
        let Some(path) = &n.path else { continue };
        if path.ends.iter().flatten().any(|s| nodes[*s].pic.is_some()) {
            out.loose.extend(main_id.get(&ni).cloned());
            out.loose.extend(text_id.get(&ni).cloned());
        }
    }
    if cx.on("x-holds-silent-drop") {
        let dropped: HashSet<&str> = nodes
            .iter()
            .filter(|n| n.shape_name.is_some())
            .map(|n| n.c.id.as_str())
            .collect();
        out.elements.retain(|e| !dropped.contains(e.cell.as_str()));
    }

    // Notes, in document order of the cells.
    let id_of = |ni: usize| {
        if cx.on("x-note-id-attr") {
            note_form(cx, &natural(ni))
        } else {
            note_form(cx, &nodes[ni].c.id)
        }
    };
    let mut left: Vec<String> = Vec::new();
    for (ni, n) in nodes.iter().enumerate().take(count) {
        let id = id_of(ni);
        let (left_word, approx_word) = (
            if cx.on("x-note-left-as-approx") {
                "approximated"
            } else {
                "left out"
            },
            if cx.on("x-note-approx-as-left") {
                "left out"
            } else {
                "approximated"
            },
        );
        let mut lines: Vec<String> = Vec::new();
        // Lines the contract leaves to the picture, and whether the stand-in prints them.
        let mut open: Vec<(String, bool, bool)> = Vec::new();
        let mut gone = None;
        match n.kind {
            Kind::LabelCell => {
                if !cx.on("x-label-cell-no-note") {
                    gone = Some("label cell of an edge is not exported");
                }
            }
            Kind::Edge if !n.gives && !cx.on("x-no-points-no-note") => {
                gone = Some("no points");
            }
            Kind::Text if n.text.is_empty() && !n.gives && !cx.on("x-empty-text-no-note") => {
                gone = Some("empty text");
            }
            _ => {}
        }
        if let Some(why) = gone {
            let line = format!("{left_word} {id}: {why}");
            out.wanted.push(Note {
                line: line.clone(),
                optional: false,
            });
            if cx.on("x-note-left-first") {
                left.push(line);
            } else {
                out.notes.push(line);
            }
            if cx.on("x-note-left-plus") && n.formatted && n.kind == Kind::Text {
                out.notes
                    .push(format!("{approx_word} {id}: label formatting is not kept"));
            }
            continue;
        }
        if matches!(
            n.kind,
            Kind::Layer | Kind::Other | Kind::GroupCell | Kind::LabelCell
        ) || !n.gives
        {
            continue;
        }
        let drawn = n.pic.is_some();
        if let Some(name) = &n.shape_name {
            if !cx.on("x-note-shape-missing") {
                let as_image = (drawn && !cx.on("x-drawn-note-rectangle"))
                    || (!drawn && cx.on("x-drawn-zero-note"));
                let what = if as_image { "an image" } else { "a rectangle" };
                lines.push(if cx.on("x-note-shape-wording") {
                    format!("shape {name} is drawn as {what}")
                } else {
                    format!("shape {name} drawn as {what}")
                });
            }
        }
        if n.not_embedded && !cx.on("x-note-not-embedded-missing") {
            lines.push("image is not embedded".to_owned());
        }
        if let Some(pic) = &n.pic {
            // A drawn shape: its text is in the picture or is not exported. From the
            // outside the two cannot be told apart, so the line is left open wherever
            // the text is not empty, but for a text no picture shows (ruling 9).
            let line = "label of an image is not exported".to_owned();
            let unseen = label_unseen(n);
            let prints =
                (!n.text.is_empty() && !pic.shows && !(unseen && cx.on("x-drawn-unseen-no-note")))
                    || cx.on("x-drawn-label-note-empty")
                    || (cx.on("x-drawn-note-order") && !n.text.is_empty());
            if cx.on("x-drawn-note-order") {
                if prints {
                    lines.insert(0, line);
                }
            } else if !n.text.is_empty() || prints {
                open.push((line, !unseen, prints));
            }
            if n.formatted && cx.on("x-drawn-format-note") {
                open.push(("label formatting is not kept".to_owned(), false, true));
            }
        }
        let back = n.kind == Kind::Image
            && n.c.attr("excalidrawId").is_some()
            && n.st
                .get("image")
                .is_some_and(|v| v.starts_with("data:image/svg+xml"));
        if back && cx.on("x-trip-drawn-note") {
            lines.push("shape image drawn as an image".to_owned());
        }
        if n.kind == Kind::Image
            && !n.text.is_empty()
            && !cx.any(&["x-note-image-label-missing", "x-image-label-exported"])
        {
            lines.push("label of an image is not exported".to_owned());
        }
        if n.formatted && n.kind != Kind::Image && !drawn && !cx.on("x-note-format-missing") {
            lines.push("label formatting is not kept".to_owned());
        }
        if let (Kind::Edge, Some(path)) = (n.kind, &n.path) {
            let start = n.st.get("startArrow").unwrap_or("none");
            let end = n.st.get("endArrow").unwrap_or("classic");
            let mut heads = Vec::new();
            for m in [start, end] {
                if let (_, Some(name)) = head(cx, m, true) {
                    heads.push(format!("arrowhead {name} drawn as an arrow"));
                }
            }
            if cx.on("x-note-head-once") {
                heads.truncate(1);
            }
            if cx.on("x-note-head-end-first") {
                heads.reverse();
            }
            if !cx.on("x-note-head-missing") {
                lines.extend(heads);
            }
            let straight = n.st.get("edgeStyle").is_some()
                && (path.pts.len() == 2 || cx.on("x-note-route-waypoints"));
            if straight && !cx.on("x-note-route-missing") {
                lines.push("route drawn straight".to_owned());
            }
        }
        let bad = bad_colours.get(&ni).copied().unwrap_or(0);
        let colour_lines = if cx.on("x-colour-bad-no-note") {
            0
        } else if cx.on("x-colour-two-notes") {
            bad
        } else {
            bad.min(1)
        };
        for _ in 0..colour_lines {
            if cx.on("x-note-colour-first") {
                lines.insert(0, "colour not understood".to_owned());
            } else {
                lines.push("colour not understood".to_owned());
            }
        }
        // The lines left open stand right after the line of the shape.
        let at = usize::from(
            lines
                .first()
                .is_some_and(|l| l.starts_with("shape ") && !open.is_empty()),
        );
        let word = if drawn && cx.on("x-drawn-note-left-out") {
            "left out"
        } else {
            approx_word
        };
        let mut all: Vec<(String, bool, bool)> =
            lines.into_iter().map(|l| (l, false, true)).collect();
        for (i, (l, optional, prints)) in open.into_iter().enumerate() {
            all.insert((at + i).min(all.len()), (l, optional, prints));
        }
        for (l, optional, prints) in all {
            let line = format!("{word} {id}: {l}");
            if prints {
                out.notes.push(line.clone());
            }
            out.wanted.push(Note { line, optional });
        }
    }
    if cx.on("x-note-left-first") {
        left.append(&mut out.notes);
        out.notes = left;
    }
    out
}

fn text_members(cx: &XCtx, el: &mut Element, st: &Style, text: &str, shape: bool, bad: &mut usize) {
    el.is("text", json!(text));
    if !cx.on("x-original-text-missing") {
        el.is("originalText", json!(text));
    }
    el.put(
        "lineHeight",
        Want::N(if cx.on("x-line-height") { 1.2 } else { 1.25 }),
    );
    let wrap = st.is("whiteSpace", "wrap");
    el.is(
        "autoResize",
        json!(if cx.on("x-autoresize-always") {
            true
        } else if cx.on("x-autoresize-any-wrap") {
            !wrap
        } else {
            !(shape && wrap)
        }),
    );
    let default_size = if cx.on("x-fontsize-default-20") {
        20.0
    } else {
        12.0
    };
    el.put(
        "fontSize",
        Want::N(
            st.number("fontSize")
                .filter(|v| *v > 0.0)
                .unwrap_or(default_size),
        ),
    );
    el.is("fontFamily", font_family(cx, st));
    let key = if cx.on("x-fontcolor-ignored") {
        "strokeColor"
    } else {
        "fontColor"
    };
    el.is("strokeColor", json!(colour(cx, st.get(key), STROKE, bad)));
    el.is("backgroundColor", json!("transparent"));
    el.is("fillStyle", json!("solid"));
    el.put("strokeWidth", Want::N(1.0));
    el.is("strokeStyle", json!("solid"));
    el.put("roughness", Want::N(0.0));
    el.is("roundness", Value::Null);
    let pick = |key: &str, allowed: [&str; 3], other: &str, for_shape: &str| match st.get(key) {
        Some(v) if allowed.contains(&v) => v.to_owned(),
        _ => (if shape { for_shape } else { other }).to_owned(),
    };
    let (h_other, h_shape) = if cx.on("x-align-default-left") {
        ("left", "left")
    } else if cx.on("x-align-shape-center") {
        ("center", "center")
    } else {
        ("center", "left")
    };
    let (v_other, v_shape) = if cx.on("x-valign-default-top") {
        ("top", "top")
    } else if cx.on("x-valign-shape-middle") {
        ("middle", "middle")
    } else {
        ("middle", "top")
    };
    el.is(
        "textAlign",
        json!(pick("align", ["left", "center", "right"], h_other, h_shape)),
    );
    el.is(
        "verticalAlign",
        json!(pick(
            "verticalAlign",
            ["top", "middle", "bottom"],
            v_other,
            v_shape
        )),
    );
}

/// A number as the stand-in writes it.
fn number_text(cx: &XCtx, v: f64, places: usize) -> String {
    if !v.is_finite() {
        return "0".to_owned();
    }
    if cx.on("x-number-three-decimals") && places == 2 {
        return num::round_to(v, 3);
    }
    if cx.on("x-number-truncated") && places == 2 {
        return num::round_to((v * 100.0).trunc() / 100.0, 2);
    }
    if cx.on("x-number-half-even") && places == 2 {
        let t = format!("{v:.2}");
        let t = t.trim_end_matches('0').trim_end_matches('.');
        return if t == "-0" { "0".into() } else { t.into() };
    }
    if cx.on("x-number-exponent") && v.abs() >= 100.0 {
        return format!("{v:e}");
    }
    num::round_to(v, places)
}

fn want_text(cx: &XCtx, w: &Want) -> Option<String> {
    Some(match w {
        Want::Is(v) => v.to_string(),
        Want::N(v) | Want::Loose(v) | Want::Free(v) => number_text(cx, *v, 2),
        Want::Angle(v) => number_text(cx, *v, 6),
        Want::Points(p, _) => format!(
            "[{}]",
            p.iter()
                .map(|(x, y)| format!("[{},{}]", number_text(cx, *x, 2), number_text(cx, *y, 2)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Want::Either(v) => v.first().map(Value::to_string)?,
        Want::Bag(v) => Value::Array(v.clone()).to_string(),
        Want::NullOrAbsent => "null".to_owned(),
    })
}

/// The scene as the stand-in writes it. `stamp`: text that differs from run to run,
/// under a fault.
pub fn scene_text(e: &Exported, cx: &XCtx, stamp: Option<&str>) -> String {
    use base64::Engine as _;
    let mut out = String::from("{\n");
    let any_drawn = e.elements.iter().any(|el| el.drawn.is_some());
    // The entries of `files` of the drawn shapes.
    let mut files = e.files.clone();
    for el in &e.elements {
        let (Some(d), Some(id)) = (&el.drawn, el.text("fileId")) else {
            continue;
        };
        if cx.on("x-drawn-file-missing") {
            continue;
        }
        let mut svg = d.svg.clone();
        if cx.on("x-drawn-not-deterministic") {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default();
            let _ = write!(svg, "<!-- {now} -->");
        }
        let mime = if cx.on("x-drawn-mime") {
            "image/svg"
        } else {
            "image/svg+xml"
        };
        let url = if cx.on("x-drawn-url-plain") {
            format!("data:{mime};utf8,{svg}")
        } else if cx.on("x-drawn-url-unpadded") {
            while svg.len() % 3 == 0 {
                svg.push('\n');
            }
            format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD_NO_PAD.encode(&svg)
            )
        } else if cx.on("x-drawn-url-urlsafe") {
            // A character that the two alphabets write differently.
            svg.push_str("<!--\u{ff}\u{ff}\u{ff}-->");
            format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::URL_SAFE.encode(&svg)
            )
        } else {
            format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&svg)
            )
        };
        let entry_id = if cx.on("x-drawn-file-entry-id") {
            "file"
        } else {
            id
        };
        files.push((
            id.to_owned(),
            json!({"id": entry_id, "mimeType": mime, "dataURL": url,
                   "created": if cx.on("x-drawn-created-0") { 0 } else { 1 }}),
        ));
    }
    let kind = if cx.on("x-refs-rejected") || (cx.on("x-refs-drawn-rejected") && any_drawn) {
        "diagrove"
    } else if cx.on("x-scene-type") {
        "excalidraw/clipboard"
    } else {
        "excalidraw"
    };
    let _ = writeln!(out, "  \"type\": \"{kind}\",");
    let _ = writeln!(
        out,
        "  \"version\": {},",
        if cx.on("x-scene-version") { 1 } else { 2 }
    );
    let source = match stamp {
        Some(s) => format!("diagrove {s}"),
        None if cx.on("x-scene-source") => "https://diagrove.example".to_owned(),
        None => "diagrove".to_owned(),
    };
    let _ = writeln!(out, "  \"source\": {},", json!(source));
    out.push_str("  \"elements\": [");
    for (i, el) in e.elements.iter().enumerate() {
        out.push_str(if i == 0 { "\n    {" } else { ",\n    {" });
        let mut firstm = true;
        for (k, w) in &el.members {
            let Some(text) = want_text(cx, w) else {
                continue;
            };
            if !firstm {
                out.push_str(", ");
            }
            firstm = false;
            let _ = write!(out, "{}: {text}", json!(k));
        }
        out.push('}');
    }
    out.push_str("\n  ],\n");
    let grid = if cx.on("x-grid-size-missing") {
        String::new()
    } else {
        ", \"gridSize\": null".to_owned()
    };
    let _ = writeln!(
        out,
        "  \"appState\": {{\"viewBackgroundColor\": {}{grid}}},",
        json!(e.background)
    );
    if cx.on("x-files-missing") && files.is_empty() {
        out.truncate(out.trim_end().len() - 1);
        out.push_str("\n}\n");
        return out;
    }
    out.push_str("  \"files\": {");
    for (i, (id, v)) in files.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\n    {}: {v}", json!(id));
    }
    out.push_str("}\n}\n");
    out
}
