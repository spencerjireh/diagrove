//! The agent routes of 09 "Agent API contract (M4)": pages, outline,
//! elements, image, export and the batch.

use std::collections::HashSet;
use std::io::Cursor;

use diagrove_authjudge::http::{self, Request, Response};
use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Page};
use diagrove_replica::{Change, Op, OpError, Replica};
use diagrove_syncjudge::proto;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::layout::{self, Algorithm, Direction};
use super::{err, invalid, not_found, Author, Caller, Fault, Role, State, Stub};

/// 08 V6: a label.
const MAX_LABEL: usize = 1024 * 1024;
/// 09 "Pages": the largest picture.
const MAX_PIXELS: f64 = 16_000_000.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spacing {
    #[serde(default = "node_default")]
    node: f64,
    #[serde(default = "rank_default")]
    rank: f64,
}

fn node_default() -> f64 {
    40.0
}
fn rank_default() -> f64 {
    60.0
}

impl Default for Spacing {
    fn default() -> Self {
        Spacing {
            node: 40.0,
            rank: 60.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutOp {
    page: String,
    #[serde(default)]
    ids: Option<Vec<String>>,
    algorithm: Algorithm,
    #[serde(default)]
    direction: Direction,
    #[serde(default)]
    spacing: Spacing,
}

enum Parsed {
    Op(Box<Op>),
    Layout(LayoutOp),
}

type Refused = (&'static str, String);

fn code_of(e: &OpError) -> &'static str {
    match e {
        OpError::NoPage(_) => "no_page",
        OpError::PageExists(_) => "page_exists",
        OpError::NoElement(_) => "no_element",
        OpError::ElementExists(_) => "element_exists",
        OpError::WrongKind { .. } => "wrong_kind",
        OpError::Cycle { .. } => "cycle",
        OpError::BadParent { .. } => "bad_parent",
        OpError::NotASibling { .. } => "not_a_sibling",
        OpError::BadTerminal(_) => "bad_terminal",
        OpError::Root => "root",
        OpError::IsLayer(_) => "is_layer",
        OpError::NotALayer(_) => "not_a_layer",
        OpError::LastLayer => "last_layer",
        OpError::LastPage => "last_page",
        OpError::MixedParents => "mixed_parents",
        OpError::NothingToGroup => "nothing_to_group",
        _ => "invalid_value",
    }
}

fn page_mut(op: &mut Op) -> Option<&mut String> {
    match op {
        Op::CreateElement { page, .. }
        | Op::DeleteElements { page, .. }
        | Op::Move { page, .. }
        | Op::Resize { page, .. }
        | Op::Rotate { page, .. }
        | Op::SetOffset { page, .. }
        | Op::SetStyle { page, .. }
        | Op::ReplaceStyle { page, .. }
        | Op::SetLabel { page, .. }
        | Op::SpliceLabel { page, .. }
        | Op::Reparent { page, .. }
        | Op::Reorder { page, .. }
        | Op::SetTerminal { page, .. }
        | Op::SetWaypoints { page, .. }
        | Op::Group { page, .. }
        | Op::Ungroup { page, .. }
        | Op::Detach { page, .. }
        | Op::SetFlag { page, .. }
        | Op::SetProperty { page, .. }
        | Op::AddLayer { page, .. }
        | Op::RemoveLayer { page, .. }
        | Op::RemovePage { page }
        | Op::RenamePage { page, .. }
        | Op::MovePage { page, .. }
        | Op::SetPageSettings { page, .. } => Some(page),
        Op::AddPage { .. } => None,
    }
}

fn rect_json(r: Rect) -> Value {
    json!({"x": r.x, "y": r.y, "width": r.width, "height": r.height})
}

fn point_json(p: Option<Point>) -> Value {
    match p {
        Some(p) => json!({"x": p.x, "y": p.y}),
        None => Value::Null,
    }
}

/// Where the segment from the centre of `r` towards `to` leaves `r`.
fn clip(r: Rect, to: Point) -> Point {
    let c = r.center();
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let tx = if dx != 0.0 {
        (r.width / 2.0) / dx.abs()
    } else {
        f64::INFINITY
    };
    let ty = if dy != 0.0 {
        (r.height / 2.0) / dy.abs()
    } else {
        f64::INFINITY
    };
    let t = tx.min(ty).min(1.0);
    Point::new(c.x + dx * t, c.y + dy * t)
}

/// The origin of the coordinates the children of `id` are stored in.
fn origin(page: &Page, id: Option<&str>, depth: usize) -> Point {
    let Some(p) = id.and_then(|i| page.get(i)) else {
        return Point::ZERO;
    };
    if p.kind != ElementKind::Shape || depth > 64 {
        return Point::ZERO;
    }
    bounds_at(page, p, depth + 1)
        .map(|b| Point::new(b.x, b.y))
        .unwrap_or(Point::ZERO)
}

/// An element's box on the page (09: `bounds`).
pub(crate) fn bounds(page: &Page, e: &Element) -> Option<Rect> {
    bounds_at(page, e, 0)
}

fn bounds_at(page: &Page, e: &Element, depth: usize) -> Option<Rect> {
    if depth > 64 {
        return None;
    }
    match e.kind {
        ElementKind::Structural => None,
        ElementKind::Shape => {
            let g = e.geometry.clone().unwrap_or_default();
            let parent = e.parent.as_deref().and_then(|p| page.get(p));
            let off = g.offset.unwrap_or(Point::ZERO);
            match parent {
                Some(p) if p.kind == ElementKind::Edge => {
                    let pb = bounds_at(page, p, depth + 1).unwrap_or_default();
                    let c = pb.center();
                    Some(Rect::new(
                        c.x + off.x - g.width / 2.0,
                        c.y + off.y - g.height / 2.0,
                        g.width,
                        g.height,
                    ))
                }
                Some(p) if p.kind == ElementKind::Shape => {
                    let pb = bounds_at(page, p, depth + 1).unwrap_or_default();
                    if g.relative {
                        Some(Rect::new(
                            pb.x + g.x * pb.width + off.x,
                            pb.y + g.y * pb.height + off.y,
                            g.width,
                            g.height,
                        ))
                    } else {
                        Some(Rect::new(pb.x + g.x, pb.y + g.y, g.width, g.height))
                    }
                }
                _ => Some(Rect::new(g.x, g.y, g.width, g.height)),
            }
        }
        ElementKind::Edge => {
            let g = e.geometry.clone().unwrap_or_default();
            let o = origin(page, e.parent.as_deref(), depth);
            let at = |p: Point| Point::new(p.x + o.x, p.y + o.y);
            let way: Vec<Point> = g.points.iter().map(|p| at(*p)).collect();
            let end = |id: &Option<String>, free: Option<Point>| -> (Option<Rect>, Option<Point>) {
                match id.as_deref().and_then(|i| page.get(i)) {
                    Some(t) => {
                        let b = bounds_at(page, t, depth + 1);
                        (b, b.map(|b| b.center()))
                    }
                    None => (None, free.map(at)),
                }
            };
            let (sb, sp) = end(&e.source, g.source_point);
            let (tb, tp) = end(&e.target, g.target_point);
            let mut pts: Vec<Point> = Vec::new();
            if let Some(p) = sp {
                let next = way.first().copied().or(tp).unwrap_or(p);
                pts.push(sb.map_or(p, |b| clip(b, next)));
            }
            pts.extend(way.iter().copied());
            if let Some(p) = tp {
                let prev = way.last().copied().or(sp).unwrap_or(p);
                pts.push(tb.map_or(p, |b| clip(b, prev)));
            }
            let first = *pts.first()?;
            let mut b = Rect::from_points(first, first);
            for p in &pts[1..] {
                b = b.union(&Rect::from_points(*p, *p));
            }
            Some(b)
        }
    }
}

/// The box of everything drawn on a page.
pub(crate) fn page_bounds(page: &Page) -> Option<Rect> {
    let mut out: Option<Rect> = None;
    for e in page.elements() {
        if e.kind == ElementKind::Structural || !page.is_effectively_visible(e) {
            continue;
        }
        if let Some(b) = bounds(page, e) {
            out = Some(out.map_or(b, |o| o.union(&b)));
        }
    }
    out
}

/// `label` as plain text (09: `text`).
pub(crate) fn plain(label: &str) -> String {
    let mut out = String::new();
    let mut rest = label;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(end) = rest.find('>') {
                let tag = rest[1..end].trim().to_ascii_lowercase();
                let name: String = tag
                    .trim_start_matches('/')
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                let block = matches!(
                    name.as_str(),
                    "div"
                        | "p"
                        | "li"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "tr"
                        | "blockquote"
                        | "pre"
                );
                if name == "br" || (tag.starts_with('/') && block) {
                    out.push('\n');
                }
                rest = &rest[end + 1..];
                continue;
            }
        }
        if c == '&' {
            if let Some(end) = rest.find(';').filter(|e| *e <= 10) {
                let ent = &rest[1..end];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    _ => ent
                        .strip_prefix("#x")
                        .or_else(|| ent.strip_prefix("#X"))
                        .and_then(|h| u32::from_str_radix(h, 16).ok())
                        .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                        .and_then(char::from_u32),
                };
                if let Some(d) = decoded {
                    out.push(d);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

fn whole(v: f64) -> i64 {
    v.round() as i64
}

impl Stub {
    fn text_of(&self, e: &Element) -> String {
        if e.style.get("html") == Some("1") && !self.has(Fault::TextKeepsMarkup) {
            plain(&e.label)
        } else {
            e.label.clone()
        }
    }

    pub(crate) fn state_of(&self, r: &Replica) -> String {
        if self.has(Fault::StateConstant) {
            return "0".into();
        }
        let h = Sha256::digest(r.version());
        h.iter().take(12).map(|b| format!("{b:02x}")).collect()
    }

    /// A page key from a key or `@N`.
    pub(crate) fn resolve_page(&self, r: &Replica, spec: &str) -> Option<String> {
        let keys: Vec<&str> = r.page_keys().collect();
        if let Some(n) = spec.strip_prefix('@') {
            let n: usize = n.parse().ok()?;
            let i = if self.has(Fault::PageIndexFromZero) {
                n
            } else {
                n.checked_sub(1)?
            };
            return keys.get(i).map(|k| (*k).to_owned());
        }
        keys.iter().find(|k| **k == spec).map(|k| (*k).to_owned())
    }

    /// Elements in paint order: back to front, parents before children.
    fn paint_order<'a>(&self, page: &'a Page) -> Vec<&'a Element> {
        fn walk<'a>(page: &'a Page, e: &'a Element, rev: bool, out: &mut Vec<&'a Element>) {
            out.push(e);
            let mut kids: Vec<&Element> = page.children(&e.id).collect();
            if rev {
                kids.reverse();
            }
            for k in kids {
                if out.len() > page.elements().len() {
                    return;
                }
                walk(page, k, rev, out);
            }
        }
        let mut out = Vec::new();
        for e in page.elements().iter().filter(|e| e.parent.is_none()) {
            walk(page, e, self.has(Fault::PaintOrderReversed), &mut out);
        }
        out
    }

    fn element_json(&self, page: &Page, e: &Element) -> Value {
        let kind = match e.kind {
            ElementKind::Shape => "shape",
            ElementKind::Edge => "edge",
            ElementKind::Structural if e.parent.is_none() => "root",
            ElementKind::Structural => "layer",
        };
        let b = bounds(page, e);
        let geometry = match &e.geometry {
            Some(g) => {
                let (x, y) = match b {
                    Some(b) if self.has(Fault::GeometryAbsolute) && kind == "shape" => (b.x, b.y),
                    _ => (g.x, g.y),
                };
                json!({
                    "x": x, "y": y, "width": g.width, "height": g.height,
                    "relative": g.relative, "offset": point_json(g.offset),
                    "points": g.points.iter().map(|p| json!({"x": p.x, "y": p.y})).collect::<Vec<_>>(),
                    "source_point": point_json(g.source_point),
                    "target_point": point_json(g.target_point),
                })
            }
            None => Value::Null,
        };
        let bounds = match (b, &e.geometry) {
            (Some(_), Some(g)) if self.has(Fault::BoundsRelative) && kind == "shape" => {
                rect_json(Rect::new(g.x, g.y, g.width, g.height))
            }
            (Some(b), _) => rect_json(b),
            (None, _) => Value::Null,
        };
        json!({
            "id": e.id, "kind": kind, "parent": e.parent, "label": e.label,
            "text": self.text_of(e), "style": e.style.to_string(),
            "geometry": geometry, "bounds": bounds,
            "source": e.source, "target": e.target,
            "visible": e.visible, "connectable": e.connectable, "collapsed": e.collapsed,
            "properties": e.metadata.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        })
    }

    fn quote(&self, s: &str) -> String {
        let cut: String = if self.has(Fault::OutlineNoTruncation) {
            s.to_owned()
        } else {
            s.chars().take(200).collect()
        };
        let long = cut.len() < s.len();
        let mut out = String::from("\"");
        for c in cut.chars() {
            match c {
                _ if self.has(Fault::OutlineNoEscape) => out.push(c),
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                c => out.push(c),
            }
        }
        if long {
            out.push('…');
        }
        out.push('"');
        out
    }

    fn bare(&self, id: &str) -> String {
        if id.contains([' ', '"', '(', ')']) && !self.has(Fault::OutlineIdsUnquoted) {
            self.quote(id)
        } else {
            id.to_owned()
        }
    }

    /// The outline of a page (09 "Outline (`outline 1`)").
    fn outline(&self, page: &Page, key: &str) -> String {
        let (w, h) = page_bounds(page)
            .map(|b| (whole(b.width), whole(b.height)))
            .unwrap_or((0, 0));
        let mut out = format!(
            "outline 1 page {} {} {w}x{h}\n",
            self.bare(key),
            self.quote(&page.name)
        );
        let mut layers = page.layers();
        if self.has(Fault::OutlineDocumentOrder) {
            layers.reverse();
        }
        for l in layers {
            out.push_str(&format!("layer {}", self.bare(&l.id)));
            if !l.label.is_empty() {
                out.push_str(&format!(" {}", self.quote(&l.label)));
            }
            if !l.visible && !self.has(Fault::OutlineHiddenOmitted) {
                out.push_str(" hidden");
            }
            out.push('\n');
            for c in page.children(&l.id) {
                self.outline_element(page, c, 1, &mut out);
            }
        }
        out
    }

    fn outline_element(&self, page: &Page, e: &Element, depth: usize, out: &mut String) {
        if depth > 64 {
            return;
        }
        let step = if self.has(Fault::OutlineIndentFour) {
            4
        } else {
            2
        };
        out.push_str(&" ".repeat(depth * step));
        match e.kind {
            ElementKind::Edge => {
                let g = e.geometry.clone().unwrap_or_default();
                let o = origin(page, e.parent.as_deref(), 0);
                let end = |id: &Option<String>, p: Option<Point>| match (id, p) {
                    (Some(id), _) => self.bare(id),
                    (None, Some(p)) => format!("({},{})", whole(p.x + o.x), whole(p.y + o.y)),
                    (None, None) if self.has(Fault::OutlineEndsAsZero) => "(0,0)".to_owned(),
                    (None, None) => "(?)".to_owned(),
                };
                out.push_str(&format!(
                    "edge {} {} -> {}",
                    self.bare(&e.id),
                    end(&e.source, g.source_point),
                    end(&e.target, g.target_point)
                ));
                if !e.label.is_empty() {
                    out.push_str(&format!(" {}", self.quote(&self.text_of(e))));
                }
            }
            _ => {
                let kind = e
                    .style
                    .get("shape")
                    .map(str::to_owned)
                    .or_else(|| {
                        if self.has(Fault::OutlineKindShapeOnly) {
                            None
                        } else {
                            e.style.tokens().next().map(str::to_owned)
                        }
                    })
                    .unwrap_or_else(|| "rect".to_owned());
                let b = bounds(page, e).unwrap_or_default();
                out.push_str(&format!(
                    "shape {} {} {kind} @{},{} {}x{}",
                    self.bare(&e.id),
                    self.quote(&self.text_of(e)),
                    whole(b.x),
                    whole(b.y),
                    whole(b.width),
                    whole(b.height)
                ));
                if !self.has(Fault::OutlineHiddenOmitted) {
                    if e.collapsed {
                        out.push_str(" collapsed");
                    }
                    if !e.visible {
                        out.push_str(" hidden");
                    }
                }
            }
        }
        out.push('\n');
        let flat = e.kind == ElementKind::Edge && self.has(Fault::OutlineLabelsFlat);
        for c in page.children(&e.id) {
            self.outline_element(page, c, if flat { depth } else { depth + 1 }, out);
        }
    }

    /// A picture of `area` of the page at `scale`: (width, height, RGBA).
    fn raster(&self, page: &Page, area: Option<Rect>, scale: f64) -> (u32, u32, Vec<u8>) {
        let Some(area) = area.filter(|a| a.width > 0.0 && a.height > 0.0) else {
            if self.has(Fault::ImageEmptyPageBlank) {
                return (100, 100, vec![0; 100 * 100 * 4]);
            }
            return (1, 1, vec![0; 4]);
        };
        let w = (area.width * scale).ceil().max(1.0) as u32;
        let h = (area.height * scale).ceil().max(1.0) as u32;
        let mut px = vec![0u8; w as usize * h as usize * 4];
        if self.has(Fault::ImageStatic) {
            return (w, h, px);
        }
        for e in self.paint_order(page) {
            if e.kind != ElementKind::Shape || !page.is_effectively_visible(e) {
                continue;
            }
            let Some(b) = bounds(page, e) else { continue };
            let mut hash = Sha256::new();
            hash.update(e.style.to_string().as_bytes());
            hash.update(e.label.as_bytes());
            let c = hash.finalize();
            let x0 = (((b.x - area.x) * scale).floor().max(0.0) as u32).min(w);
            let y0 = (((b.y - area.y) * scale).floor().max(0.0) as u32).min(h);
            let x1 = (((b.right() - area.x) * scale).ceil().max(0.0) as u32).min(w);
            let y1 = (((b.bottom() - area.y) * scale).ceil().max(0.0) as u32).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y as usize * w as usize + x as usize) * 4;
                    px[i] = c[0];
                    px[i + 1] = c[1];
                    px[i + 2] = c[2];
                    px[i + 3] = 255;
                }
            }
        }
        (w, h, px)
    }

    fn png(&self, page: &Page, area: Option<Rect>, scale: f64) -> Vec<u8> {
        let (w, h, px) = self.raster(page, area, scale);
        let mut out = Vec::new();
        if let Some(img) = image::RgbaImage::from_raw(w, h, px) {
            let _ = img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png);
        }
        out
    }

    fn svg(&self, page: &Page, area: Option<Rect>) -> Vec<u8> {
        let a = area
            .filter(|a| a.width > 0.0 && a.height > 0.0)
            .unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0));
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">",
            a.width, a.height, a.x, a.y, a.width, a.height
        );
        for e in self.paint_order(page) {
            if e.kind != ElementKind::Shape || !page.is_effectively_visible(e) {
                continue;
            }
            if let Some(b) = bounds(page, e) {
                out.push_str(&format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#000\"/>",
                    b.x, b.y, b.width, b.height
                ));
            }
        }
        out.push_str("</svg>");
        out.into_bytes()
    }

    /// The part of a page a picture shows, from `ids` and `region`.
    fn area(&self, r: &Request, page: &Page) -> Result<Option<Rect>, Response> {
        let ids = r.param("ids").filter(|_| !self.has(Fault::ImageIgnoresIds));
        let region = r
            .param("region")
            .filter(|_| !self.has(Fault::ImageIgnoresRegion));
        if r.param("ids").is_some()
            && r.param("region").is_some()
            && !self.has(Fault::ImageBothAccepted)
        {
            return Err(invalid("at most one of ids and region"));
        }
        if let Some(region) = region {
            let n: Vec<f64> = region
                .split(',')
                .filter_map(|x| x.trim().parse::<f64>().ok())
                .filter(|x| x.is_finite())
                .collect();
            if n.len() != 4 || region.split(',').count() != 4 || n[2] < 0.0 || n[3] < 0.0 {
                return Err(invalid("region is x,y,w,h"));
            }
            return Ok(Some(Rect::new(n[0], n[1], n[2], n[3])));
        }
        if let Some(ids) = ids {
            let mut out: Option<Rect> = None;
            for id in ids.split(',').filter(|i| !i.is_empty()) {
                let Some(e) = page.get(id) else {
                    return Err(not_found());
                };
                if let Some(b) = bounds(page, e) {
                    out = Some(out.map_or(b, |o| o.union(&b)));
                }
            }
            return Ok(out);
        }
        Ok(page_bounds(page))
    }

    fn scale(&self, r: &Request) -> Result<f64, Response> {
        match r.param("scale") {
            None => Ok(1.0),
            Some(s) => match s.parse::<f64>() {
                Ok(v) if (0.1..=4.0).contains(&v) => Ok(if self.has(Fault::ImageIgnoresScale) {
                    1.0
                } else {
                    v
                }),
                _ => Err(invalid("scale is 0.1 to 4")),
            },
        }
    }

    fn picture(&self, r: &Request, page: &Page, format: &str) -> Response {
        let area = match self.area(r, page) {
            Ok(a) => a,
            Err(resp) => return resp,
        };
        if format == "svg" {
            let kind = if self.has(Fault::SvgAsPng) {
                "image/png"
            } else {
                "image/svg+xml"
            };
            return Response::new(200)
                .with("Content-Type", kind)
                .body(self.svg(page, area));
        }
        let scale = match self.scale(r) {
            Ok(s) => s,
            Err(resp) => return resp,
        };
        if let Some(a) = area {
            let pixels = (a.width * scale).ceil() * (a.height * scale).ceil();
            if pixels > MAX_PIXELS && !self.has(Fault::ImageNoPixelCap) {
                return err(413, "too_large", "a picture over 16,000,000 pixels");
            }
        }
        Response::new(200)
            .with("Content-Type", "image/png")
            .body(self.png(page, area, scale))
    }

    pub(crate) fn agent_route(
        &self,
        st: &mut State,
        r: &Request,
        caller: &Caller,
        id: &str,
        rest: &[&str],
    ) -> Response {
        if r.method == "POST" {
            if let Caller::Session { sid, .. } = caller {
                if !self.csrf_ok(st, r, sid) && !self.has(Fault::NoCsrfOnOps) {
                    return err(403, "csrf", "the CSRF header or Origin is missing");
                }
            }
        }
        let open = matches!(caller, Caller::None)
            && r.method == "GET"
            && self.has(Fault::SignedOutReads)
            && st.docs.contains_key(id);
        let (role, write) = if open {
            (Role::Viewer, false)
        } else {
            match self.access(st, caller, id) {
                Ok(a) => a,
                Err(resp) => return resp,
            }
        };
        if r.method == "POST" {
            return self.ops(st, r, caller, id, role, write);
        }
        if self.has(Fault::ReadsSeal) {
            self.seal(st, id);
        }
        let Some(d) = st.docs.get(id) else {
            return not_found();
        };
        let sealed = || {
            let text = &d.versions.last()?.text;
            let doc = diagrove_compat_drawio::import(text).ok()?.document;
            Replica::from_document(&doc, 1).ok()
        };
        let replica = if self.has(Fault::SocketEditsUnseen) {
            sealed()
        } else {
            d.replica(1)
        };
        let Some(replica) = replica else {
            return err(500, "internal", "the live document does not load");
        };
        let state = self.state_of(&replica);
        match rest {
            ["pages"] => {
                let list: Vec<Value> = replica
                    .page_keys()
                    .enumerate()
                    .filter_map(|(i, k)| Some((i, k, replica.page(k)?)))
                    .map(|(i, k, p)| {
                        let n = p
                            .elements()
                            .iter()
                            .filter(|e| {
                                e.kind != ElementKind::Structural
                                    || self.has(Fault::PageCountsLayers)
                            })
                            .count();
                        json!({
                            "key": k, "name": p.name, "index": i, "elements": n,
                            "bounds": page_bounds(p).map(rect_json),
                        })
                    })
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ["export"] => {
                let format = r.param("format").unwrap_or_default();
                let title = http::encode(&d.title);
                let attach = |resp: Response, ext: &str| {
                    if self.has(Fault::ExportNoDisposition) {
                        resp
                    } else {
                        resp.with(
                            "Content-Disposition",
                            &format!("attachment; filename=\"{title}.{ext}\""),
                        )
                    }
                };
                match format.as_str() {
                    "drawio" => {
                        if r.param("page").is_some() {
                            return invalid("page is not allowed with format=drawio");
                        }
                        let source = if self.has(Fault::ExportSealed) {
                            sealed().unwrap_or(replica)
                        } else {
                            replica
                        };
                        let text = diagrove_compat_drawio::export(source.document());
                        attach(
                            Response::new(200)
                                .with("Content-Type", "application/xml")
                                .body(text.into_bytes()),
                            "drawio",
                        )
                    }
                    "svg" | "png" => {
                        let spec = r.param("page").unwrap_or_else(|| "@1".into());
                        let Some(page) = self
                            .resolve_page(&replica, &spec)
                            .and_then(|k| replica.page(&k))
                        else {
                            return not_found();
                        };
                        if r.param("ids").is_some() || r.param("region").is_some() {
                            return invalid("the export takes format, page and scale");
                        }
                        let resp = self.picture(r, page, &format);
                        if resp.status == 200 {
                            attach(resp, &format)
                        } else {
                            resp
                        }
                    }
                    _ => invalid("format is drawio, svg or png"),
                }
            }
            ["pages", spec, what] => {
                let spec = http::decode_pct(spec);
                let Some(key) = self.resolve_page(&replica, &spec) else {
                    return not_found();
                };
                let Some(page) = replica.page(&key) else {
                    return not_found();
                };
                match *what {
                    "outline" => Response::new(200)
                        .with("Content-Type", "text/plain; charset=utf-8")
                        .with("X-Diagrove-State", &state)
                        .body(self.outline(page, &key).into_bytes()),
                    "elements" => {
                        let mut list = self.paint_order(page);
                        if let Some(ids) = r.param("ids") {
                            let want: Vec<&str> =
                                ids.split(',').filter(|i| !i.is_empty()).collect();
                            if !self.has(Fault::UnknownIdIgnored)
                                && want.iter().any(|i| page.get(i).is_none())
                            {
                                return not_found();
                            }
                            if !self.has(Fault::IdsFilterIgnored) {
                                list.retain(|e| want.contains(&e.id.as_str()));
                            }
                        }
                        let s = &page.settings;
                        Response::json(
                            200,
                            &json!({
                                "page": {"key": key, "name": page.name, "settings": {
                                    "page_width": s.page_width, "page_height": s.page_height,
                                    "background": s.background, "grid": s.grid,
                                    "shadow": s.shadow, "math": s.math,
                                }},
                                "elements": list.iter().map(|e| self.element_json(page, e)).collect::<Vec<_>>(),
                            }),
                        )
                        .with("X-Diagrove-State", &state)
                    }
                    "image" => {
                        let format = r.param("format").unwrap_or_else(|| "png".into());
                        if !matches!(format.as_str(), "png" | "svg") {
                            return invalid("format is png or svg");
                        }
                        self.picture(r, page, &format)
                    }
                    _ => not_found(),
                }
            }
            _ => not_found(),
        }
    }

    /// `POST /api/documents/{id}/ops` (09 "Batch").
    fn ops(
        &self,
        st: &mut State,
        r: &Request,
        caller: &Caller,
        doc: &str,
        role: Role,
        write: bool,
    ) -> Response {
        if !write {
            return err(
                403,
                "forbidden",
                "editors and up, by session or an edit token",
            );
        }
        let (user, token) = match caller {
            Caller::Session { user, .. } => (user.clone(), None),
            Caller::Token(i) => (st.tokens[*i].user.clone(), Some(st.tokens[*i].id.clone())),
            Caller::None => return err(401, "unauthenticated", "sign in"),
        };
        if st.docs.get(doc).is_some_and(|d| d.readonly) && !self.has(Fault::ReadonlyWritable) {
            return err(403, "forbidden", "the document is read-only for its size");
        }
        if !self.batch_rate(st, &user, token.as_deref()) {
            return err(429, "rate_limited", "too many batches").with("Retry-After", "30");
        }
        let Ok(body) = serde_json::from_slice::<Value>(&r.body) else {
            return invalid("the body is not JSON");
        };
        let Some(obj) = body.as_object() else {
            return invalid("the body is an object");
        };
        if obj.keys().any(|k| k != "ops" && k != "if_state") {
            return invalid("unknown field");
        }
        let Some(list) = obj.get("ops").and_then(Value::as_array) else {
            return invalid("ops is an array");
        };
        if list.is_empty() && !self.has(Fault::EmptyOpsAccepted) {
            return invalid("ops is empty");
        }
        if list.len() > 500 && !self.has(Fault::OpsCapIgnored) {
            return invalid("more than 500 operations");
        }
        let if_state = match obj.get("if_state") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return invalid("if_state is a string"),
        };
        let mut parsed = Vec::new();
        for (i, v) in list.iter().enumerate() {
            let one = match v.as_object().filter(|o| o.len() == 1) {
                Some(o) if o.contains_key("Layout") => {
                    serde_json::from_value::<LayoutOp>(o["Layout"].clone())
                        .map(Parsed::Layout)
                        .map_err(|e| e.to_string())
                }
                Some(_) => serde_json::from_value::<Op>(v.clone())
                    .map(|op| Parsed::Op(Box::new(op)))
                    .map_err(|e| e.to_string()),
                None => Err("an operation is an object with one key".to_owned()),
            };
            match one {
                Ok(p) => parsed.push(p),
                Err(e) if self.has(Fault::MalformedAsRefusal) => {
                    return Response::json(
                        422,
                        &json!({"error": "invalid", "message": e, "op": i, "code": "invalid_value"}),
                    );
                }
                Err(e) => return invalid(&format!("operation {i}: {e}")),
            }
        }
        let peer = st.new_peer();
        let Some(d) = st.docs.get(doc) else {
            return not_found();
        };
        let Some(mut staging) = d.replica(peer) else {
            return err(500, "internal", "the live document does not load");
        };
        let before = staging.version();
        let state_before = self.state_of(&staging);
        if let Some(s) = &if_state {
            if *s != state_before && !self.has(Fault::IfStateIgnored) {
                return err(409, "conflict", "the document changed since that state");
            }
        }
        let mut created: Vec<Value> = Vec::new();
        let mut changed: Vec<String> = Vec::new();
        let mut steps: Vec<Vec<u8>> = Vec::new();
        let mut sel_page = String::new();
        let mut refusal: Option<(usize, Refused)> = None;
        let count = parsed.len();
        for (i, p) in parsed.into_iter().enumerate() {
            let step_from = staging.version();
            let mut creates = None;
            let res: Result<Vec<Change>, Refused> = match p {
                Parsed::Op(mut op) => {
                    if let Some(page) = page_mut(&mut op) {
                        if page.starts_with('@') {
                            if let Some(k) = self.resolve_page(&staging, page) {
                                *page = k;
                            }
                        }
                    }
                    if let Op::CreateElement { id, .. } = op.as_mut() {
                        if self.has(Fault::IdsNotKept) {
                            *id = None;
                        }
                    }
                    creates = match op.as_ref() {
                        Op::CreateElement { .. } | Op::Group { .. } | Op::AddLayer { .. } => {
                            Some(false)
                        }
                        Op::AddPage { .. } => Some(true),
                        _ => None,
                    };
                    staging.apply(*op).map_err(|e| (code_of(&e), e.to_string()))
                }
                Parsed::Layout(l) => self.layout_op(&mut staging, &l),
            };
            match res {
                Err(e) => {
                    refusal = Some((i, e));
                    break;
                }
                Ok(changes) => {
                    if let Some(page_op) = creates {
                        let id = changes.iter().find_map(|c| match c {
                            Change::PageAdded { page } if page_op => Some(page.clone()),
                            Change::ElementAdded { id, .. } if !page_op => Some(id.clone()),
                            _ => None,
                        });
                        if let Some(id) = id {
                            created.push(json!({"op": i, "id": id}));
                        }
                    }
                    for c in changes {
                        match c {
                            Change::ElementAdded { page, id }
                            | Change::ElementChanged { page, id, .. } => {
                                if !changed.contains(&id) {
                                    changed.push(id);
                                }
                                sel_page = page;
                            }
                            Change::ElementRemoved { id, .. } => {
                                if !self.has(Fault::ChangedKeepsRemoved) {
                                    changed.retain(|c| *c != id);
                                }
                            }
                            Change::PageReloaded { page } => {
                                if let Some(p) = staging.page(&page) {
                                    for e in p.elements() {
                                        if !changed.contains(&e.id) {
                                            changed.push(e.id.clone());
                                        }
                                    }
                                }
                                sel_page = page;
                            }
                            _ => {}
                        }
                    }
                    if let Ok(u) = staging.updates_since(&step_from) {
                        steps.push(u);
                    }
                }
            }
        }
        if let Some((i, (code, message))) = &refusal {
            if !self.has(Fault::NonAtomic) {
                let mut body = json!({
                    "error": "invalid", "message": message,
                    "op": if self.has(Fault::WrongOpIndex) { i + 1 } else { *i },
                    "code": code,
                });
                if self.has(Fault::RefusalWithoutCode) {
                    if let Some(o) = body.as_object_mut() {
                        o.remove("code");
                    }
                }
                return Response::json(422, &body);
            }
        }
        // 08 V6, as for any update.
        let oversize = staging.page_keys().any(|k| {
            staging
                .page(k)
                .is_some_and(|p| p.elements().iter().any(|e| e.label.len() > MAX_LABEL))
        });
        if oversize && !self.has(Fault::OversizeLabelAccepted) {
            return err(413, "too_large", "a label over 1 MiB");
        }
        let update = staging.updates_since(&before).unwrap_or_default();
        let state_after = self.state_of(&staging);
        let snapshot = staging.snapshot();
        // 08 "Limits": sealed text over 10 MB would make the document
        // read-only; such a batch is refused whole.
        let labels: usize = staging
            .page_keys()
            .filter_map(|k| staging.page(k))
            .map(|p| p.elements().iter().map(|e| e.label.len()).sum::<usize>())
            .sum();
        if labels > super::MAX_SEALED / 2
            && !self.has(Fault::SealedSizeIgnored)
            && diagrove_compat_drawio::export(staging.document()).len() > super::MAX_SEALED
        {
            return err(413, "too_large", "the document would pass 10 MB");
        }
        let Some(d) = st.docs.get_mut(doc) else {
            return not_found();
        };
        d.snapshot = snapshot;
        d.unsealed = true;
        d.pending.insert(Author {
            user: user.clone(),
            token: token.clone().filter(|_| !self.has(Fault::NoAttribution)),
        });
        let frames: Vec<Vec<u8>> = if self.has(Fault::NoBroadcast) {
            Vec::new()
        } else if self.has(Fault::BatchPerOp) {
            steps
        } else {
            vec![update]
        };
        let mut seq = d.log_seq;
        d.log_seq += frames.len().max(1) as u64;
        for f in frames {
            seq += 1;
            self.send_update(st, doc, None, &proto::server_update(seq, &f));
        }
        if self.has(Fault::BatchSeals) {
            self.seal(st, doc);
        }
        match &token {
            Some(t) => self.seat(st, doc, &user, t, role.name(), &sel_page, &changed),
            None if self.has(Fault::SessionListed) => {
                self.seat(st, doc, &user, "session", role.name(), &sel_page, &changed);
            }
            None => {}
        }
        if !self.has(Fault::NoBatchAudit) {
            let actor = match &token {
                Some(t) => ("token", Some(t.as_str())),
                None => ("user", Some(user.as_str())),
            };
            self.audit(st, actor, "ops_applied", doc, json!({"operations": count}));
        }
        if let Some((i, (code, message))) = refusal {
            return Response::json(
                422,
                &json!({"error": "invalid", "message": message, "op": i, "code": code}),
            );
        }
        Response::json(
            200,
            &json!({
                "state": if self.has(Fault::BatchStateStale) { state_before } else { state_after },
                "created": if self.has(Fault::CreatedMissing) { Vec::new() } else { created },
                "changed": changed,
            }),
        )
    }

    /// The `Layout` operation: positions from the stub's own layout, written
    /// as moves, with the waypoints of the edges that took part cleared.
    fn layout_op(&self, staging: &mut Replica, l: &LayoutOp) -> Result<Vec<Change>, Refused> {
        let key = self
            .resolve_page(staging, &l.page)
            .ok_or(("no_page", format!("no page {:?}", l.page)))?;
        if !(0.0..=1000.0).contains(&l.spacing.node) || !(0.0..=1000.0).contains(&l.spacing.rank) {
            return Err(("invalid_value", "spacing is 0 to 1000".into()));
        }
        let page = staging.page(&key).ok_or(("no_page", key.clone()))?;
        let ids: Vec<String> = match &l.ids {
            Some(ids) => {
                let mut parent: Option<&str> = None;
                for id in ids {
                    let e = page
                        .get(id)
                        .ok_or(("no_element", format!("no element {id:?}")))?;
                    if e.kind != ElementKind::Shape {
                        return Err(("wrong_kind", format!("{id:?} is not a shape")));
                    }
                    let p = e.parent.as_deref().unwrap_or("");
                    if parent.is_some_and(|q| q != p) && !self.has(Fault::LayoutMixedParents) {
                        return Err(("mixed_parents", "the shapes must share one parent".into()));
                    }
                    parent = Some(p);
                }
                ids.clone()
            }
            None => page
                .layers()
                .iter()
                .filter(|l| l.visible)
                .flat_map(|l| page.children(&l.id))
                .filter(|e| e.kind == ElementKind::Shape)
                .map(|e| e.id.clone())
                .collect(),
        };
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let nodes: Vec<layout::Node> = ids
            .iter()
            .filter_map(|id| page.get(id))
            .map(|e| {
                let g = e.geometry.clone().unwrap_or_default();
                layout::Node {
                    id: e.id.clone(),
                    rect: Rect::new(g.x, g.y, g.width, g.height),
                }
            })
            .collect();
        let edges: Vec<&Element> = page
            .elements()
            .iter()
            .filter(|e| e.kind == ElementKind::Edge)
            .filter(|e| {
                e.source.as_deref().is_some_and(|s| set.contains(s))
                    && e.target.as_deref().is_some_and(|t| set.contains(t))
            })
            .collect();
        let pairs: Vec<(String, String)> = edges
            .iter()
            .filter_map(|e| Some((e.source.clone()?, e.target.clone()?)))
            .collect();
        let direction = if self.has(Fault::LayoutDirectionIgnored) {
            Direction::Down
        } else {
            l.direction
        };
        let (node, rank) = if self.has(Fault::LayoutNoSpacing) {
            (0.0, 0.0)
        } else {
            (l.spacing.node, l.spacing.rank)
        };
        let placed = layout::run(
            &nodes,
            &pairs,
            l.algorithm,
            direction,
            node,
            rank,
            &layout::Bent {
                overlap: self.has(Fault::LayoutOverlap),
                moves_origin: self.has(Fault::LayoutMovesOrigin),
                shuffled: self.has(Fault::LayoutNondeterministic),
                call: self
                    .layout_calls
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst),
                dag_as_tree: self.has(Fault::TreeAcceptsDag),
                not_centred: self.has(Fault::TreeNotCentred),
                floor_grid: self.has(Fault::GridWrongWidth),
            },
        )
        .map_err(|m| ("layout", m))?;
        let mut ops: Vec<Op> = Vec::new();
        for (n, to) in nodes.iter().zip(&placed) {
            if self.has(Fault::LayoutResizes) {
                ops.push(Op::Resize {
                    page: key.clone(),
                    id: n.id.clone(),
                    to: Rect::new(to.x, to.y, n.rect.width + 10.0, n.rect.height),
                });
            } else if to.x != n.rect.x || to.y != n.rect.y {
                ops.push(Op::Move {
                    page: key.clone(),
                    id: n.id.clone(),
                    to: *to,
                });
            }
            if self.has(Fault::LayoutChildrenLeft) {
                let (dx, dy) = (to.x - n.rect.x, to.y - n.rect.y);
                for c in page.children(&n.id) {
                    if let Some(g) = c.geometry.as_ref().filter(|g| !g.relative) {
                        ops.push(Op::Move {
                            page: key.clone(),
                            id: c.id.clone(),
                            to: Point::new(g.x - dx, g.y - dy),
                        });
                    }
                }
            }
        }
        if !self.has(Fault::LayoutKeepsWaypoints) {
            for e in &edges {
                if e.geometry.as_ref().is_some_and(|g| !g.points.is_empty()) {
                    ops.push(Op::SetWaypoints {
                        page: key.clone(),
                        edge: e.id.clone(),
                        points: Vec::new(),
                    });
                }
            }
        }
        let mut changes = Vec::new();
        for op in ops {
            changes.extend(
                staging
                    .apply(op)
                    .map_err(|e| (code_of(&e), e.to_string()))?,
            );
        }
        Ok(changes)
    }
}
