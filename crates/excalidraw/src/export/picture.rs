//! The picture of a drawn shape (07, "Contract (M6, fourth round): shapes as
//! images").
//!
//! Nothing is drawn here. The cell is put alone on a page of its own, without its
//! turn, its shadow and its opacity, and the SVG export draws that page; this file
//! only cuts the picture so that it holds the cell's box and everything painted.

use std::fmt::Write as _;

use diagrove_export::{Frame, Options};
use diagrove_model::{Document, Element, ElementKind, Page, PageSettings};
use diagrove_style::Style;
use diagrove_text::Fonts;

use super::Bounds;
use crate::text::round2;

/// The largest picture that is written, in bytes before encoding; also the longest
/// label a drawn shape is drawn with.
pub(super) const MAX_BYTES: usize = 2_000_000;
/// The most characters other than white space a label is drawn with: more cannot
/// fit in `MAX_BYTES` as outlines.
pub(super) const MAX_GLYPHS: usize = 100_000;
/// How much wider or higher than the cell's box the element may be.
const MAX_GROWTH: f64 = 4096.0;
/// Room around what is painted, for the stroke.
const BORDER: f64 = 1.0;
/// The elements that draw something.
const DRAWING: [&str; 9] = [
    "<path",
    "<rect",
    "<ellipse",
    "<circle",
    "<line",
    "<polyline",
    "<polygon",
    "<text",
    "<image",
];

pub(super) struct Picture {
    /// The SVG document.
    pub svg: String,
    /// The element's box, before turning.
    pub bounds: Bounds,
    /// Whether the cell's label is in the picture.
    pub shows_label: bool,
}

/// A number of a picture: two decimals at most, no exponent.
fn number(v: f64) -> String {
    let text = format!("{:.2}", round2(v));
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".to_owned()
    } else {
        text.to_owned()
    }
}

/// Up to the next hundredth; a value that is a hundredth but for float error stays.
fn ceil2(v: f64) -> f64 {
    ((v * 100.0) - 1e-6).ceil() / 100.0
}

/// The page that holds the cell alone, in its box `cell`, as the picture shows it.
fn alone(el: &Element, cell: Bounds, settings: &PageSettings) -> Page {
    // Two ids for the root and the layer that are not the cell's.
    let mut free = ["0", "1", "2"].into_iter().filter(|id| *id != el.id);
    let root = free.next().unwrap_or("0").to_owned();
    let layer = free.next().unwrap_or("1").to_owned();

    let mut copy = el.clone();
    copy.parent = Some(layer.clone());
    copy.kind = ElementKind::Shape;
    copy.visible = true;
    copy.source = None;
    copy.target = None;
    // The element carries the turn and the opacity; no shadow is drawn.
    for key in ["rotation", "shadow", "opacity"] {
        copy.style.remove(key);
    }
    // A live block is drawn as the cells it generates, which are cells below it.
    copy.metadata.retain(|(key, _)| key != "mermaid");
    let mut geometry = copy.geometry.take().unwrap_or_default();
    geometry.x = cell.x;
    geometry.y = cell.y;
    geometry.width = cell.width;
    geometry.height = cell.height;
    geometry.relative = false;
    geometry.offset = None;
    copy.geometry = Some(geometry);

    let structural = |id: &str, parent: Option<&str>| Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind: ElementKind::Structural,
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
    };
    let mut page = Page::new("picture".to_owned(), "picture".to_owned());
    page.settings = settings.clone();
    page.root = Some(root.clone());
    page.push(structural(&root, None));
    page.push(structural(&layer, Some(&root)));
    page.push(copy);
    page
}

/// The picture of the cell `el` whose box is `cell`; `turned` when the element has
/// an angle. `None` when no picture can be written: the SVG export draws nothing
/// that can be framed, or the picture is too large in bytes or in size.
pub(super) fn draw(
    el: &Element,
    cell: Bounds,
    turned: bool,
    settings: &PageSettings,
    fonts: &Fonts,
) -> Option<Picture> {
    let document = Document {
        pages: vec![alone(el, cell, settings)],
        ..Document::default()
    };
    let options = Options {
        scale: 1.0,
        border: BORDER,
        transparent: true,
        shadow: Some(false),
        frame: Frame::Dialog,
        ..Options::default()
    };
    let drawing = diagrove_export::svg_drawing(&document, 0, fonts, &options).ok()?;
    let (tx, ty) = drawing.translate;
    let (width, height) = drawing.size;
    if ![tx, ty, width, height].iter().all(|v| v.is_finite()) {
        return None;
    }

    // What the export shows, in page coordinates, joined with the cell's box.
    let mut left = cell.x.min(-tx);
    let mut top = cell.y.min(-ty);
    let mut right = (cell.x + cell.width).max(width - tx);
    let mut bottom = (cell.y + cell.height).max(height - ty);
    if turned {
        // The element turns about the centre of its own box, the cell about the
        // centre of the cell's: the two are made the same point.
        let centre = cell.centre();
        let half_width = ceil2((centre.x - left).max(right - centre.x));
        let half_height = ceil2((centre.y - top).max(bottom - centre.y));
        left = centre.x - half_width;
        right = centre.x + half_width;
        top = centre.y - half_height;
        bottom = centre.y + half_height;
    }
    let bounds = Bounds {
        x: round2(left),
        y: round2(top),
        width: round2(right - left),
        height: round2(bottom - top),
    };
    let fits = |size: f64, of_cell: f64| size > 0.0 && size - of_cell <= MAX_GROWTH;
    if !(fits(bounds.width, cell.width) && fits(bounds.height, cell.height)) {
        return None;
    }

    let mut svg = String::with_capacity(drawing.body.len() + 256);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\">",
        w = number(bounds.width),
        h = number(bounds.height),
        x = number(bounds.x + tx),
        y = number(bounds.y + ty),
    );
    svg.push_str(&drawing.body);
    if !DRAWING.iter().any(|tag| drawing.body.contains(tag)) {
        // A cell that paints nothing still gives a picture that draws something:
        // its box, without paint.
        let _ = writeln!(
            svg,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"none\"/>",
            number(cell.x + tx),
            number(cell.y + ty),
            number(cell.width),
            number(cell.height),
        );
    }
    svg.push_str("</svg>\n");
    if svg.len() > MAX_BYTES {
        return None;
    }
    Some(Picture {
        svg,
        bounds,
        shows_label: drawing.labels > 0,
    })
}
