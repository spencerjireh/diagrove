//! HTML labels: markup in, filled paths out.
//!
//! draw.io draws an HTML label as three nested boxes inside an SVG `foreignObject`:
//! a flex container that places the label, a box that carries the alignment and any
//! fixed size, and an inline block with the font settings that holds the markup.
//! [`layout_label`] lays out that structure the way Chromium does and returns paths.
//! The caller (the scene builder) decides the numbers of the outer two boxes from the
//! cell style and places the result.

use diagrove_geom::{Point, Rect};

pub use crate::css::Rgba;
use crate::font::{resolve_family, Fonts};
use crate::html;
use crate::layout::{Avail, Engine, Laid};
use crate::paint::Painter;
pub use crate::paint::{Op, Word};
use crate::style::{
    Border, BorderStyle, DecoLine, DecoStyle, Decoration, Size, Style, TextAlign, WhiteSpace,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Middle,
    Bottom,
}

/// The font settings of the label's inner box, from the cell style.
#[derive(Clone, Debug)]
pub struct LabelFont<'a> {
    /// A CSS family list.
    pub family: &'a str,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub color: Rgba,
}

/// Background and border of the label, from `labelBackgroundColor`,
/// `labelBorderColor` and related keys.
#[derive(Clone, Copy, Debug, Default)]
pub struct LabelFrame {
    pub background: Option<Rgba>,
    /// Border colour and width.
    pub border: Option<(Rgba, f64)>,
    /// Padding in the order top, right, bottom, left.
    pub padding: Option<[f64; 4]>,
    /// The frame belongs to the outer box (clipped and sized labels), not to the
    /// inner box around the text.
    pub on_item: bool,
    /// The inner box takes negative margins so that the frame grows around the text
    /// without moving it.
    pub grow_around_text: bool,
}

/// The boxes draw.io generates around the markup.
#[derive(Clone, Debug)]
pub struct LabelBox {
    /// Size of the flex container.
    pub flex_width: f64,
    pub flex_height: f64,
    /// Where the label sits in the flex container.
    pub justify: HAlign,
    pub align_items: VAlign,
    /// Fixed size of the middle box, when the overflow mode sets one.
    pub item_width: Option<f64>,
    pub item_height: Option<f64>,
    pub item_max_height: Option<f64>,
    /// The middle box clips its content.
    pub clip: bool,
    pub text_align: HAlign,
    /// The inner box is as wide, or as high, as the middle box.
    pub fill_width: bool,
    pub fill_height: bool,
    /// `white-space: normal` instead of `nowrap`.
    pub wrap: bool,
    /// The label is drawn at a multiple of 90 degrees. Chromium then fits glyphs
    /// to the pixel grid; at other angles it draws them as they are.
    pub upright: bool,
    pub frame: LabelFrame,
}

/// A laid-out label. Coordinates are relative to the flex container's origin.
#[derive(Clone, Debug, Default)]
pub struct RichLabel {
    /// Filled paths in paint order.
    pub ops: Vec<Op>,
    /// The middle box, whose size draw.io measures for the label's bounding box.
    pub item: Rect,
    /// What could not be rendered faithfully.
    pub notes: Vec<String>,
    /// Word boxes, for comparing layout with a browser.
    pub words: Vec<Word>,
}

/// Text bytes shaped per label before layout gives up on exactness. Far above any
/// real label; bounds the time spent on adversarial input.
const SHAPE_BUDGET: usize = 4 << 20;

/// Whether a label value has markup or character references, i.e. whether its HTML
/// rendering can differ from plain text with line breaks.
pub fn has_markup(value: &str) -> bool {
    value.contains(['<', '&'])
}

/// Lays out an HTML label.
pub fn layout_label(fonts: &Fonts, markup: &str, font: &LabelFont<'_>, b: &LabelBox) -> RichLabel {
    let mut engine = Engine::new(fonts);
    let family = resolve_family(font.family);
    if let Some(note) = &family.note {
        engine.notes.add(note.clone());
    }
    let mut root = Style::root(
        family.family,
        family.stand,
        font.size,
        font.bold,
        font.italic,
        font.color,
    );
    root.white_space = if b.wrap {
        WhiteSpace::Normal
    } else {
        WhiteSpace::Nowrap
    };
    root.text_align = match b.text_align {
        HAlign::Left => TextAlign::Left,
        HAlign::Center => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    };
    let deco_font = root.font();
    for (on, line) in [
        (font.underline, DecoLine::Underline),
        (font.strike, DecoLine::LineThrough),
    ] {
        if on {
            root.decorations.push(Decoration {
                line,
                style: DecoStyle::Solid,
                color: font.color,
                font: deco_font,
            });
        }
    }
    let frame = b.frame;
    let border_width = frame.border.map_or(0.0, |(_, w)| w);
    let padding = frame.padding.unwrap_or([0.0; 4]);
    if !frame.on_item {
        root.background = frame.background;
        if let Some((color, width)) = frame.border {
            root.border = [Border {
                width,
                style: BorderStyle::Solid,
                color: Some(color),
            }; 4];
        }
        for (slot, p) in root.padding.iter_mut().zip(padding) {
            *slot = Size::Px(p);
        }
        if frame.grow_around_text {
            let grow = if frame.border.is_some() {
                border_width - 1.0
            } else {
                0.0
            };
            for (slot, p) in root.margin.iter_mut().zip(padding) {
                *slot = Size::Px(-p - grow);
            }
        }
    }

    // draw.io turns line feeds in the value into line breaks before the markup is
    // parsed, and makes trailing ones visible.
    if b.fill_height {
        engine.root_height = b.item_height.map(|h| {
            (h - if frame.on_item {
                padding[0] + padding[2] + 2.0 * border_width
            } else {
                0.0
            })
            .max(0.0)
        });
    }
    let prepared = prepare_markup(markup);
    let nodes = html::parse(&prepared);
    let lbox = engine.build_root(root, &nodes);
    let style = std::rc::Rc::clone(&lbox.style);

    // The middle box: explicit size, or the content clamped by the flex container.
    let item_extra = if frame.on_item {
        // box-sizing: border-box; the frame is inside the given size.
        (
            padding[3] + padding[1] + 2.0 * border_width,
            padding[0] + padding[2] + 2.0 * border_width,
        )
    } else {
        (0.0, 0.0)
    };
    let margin_x = style.margin[3].or_zero(None) + style.margin[1].or_zero(None);
    let margin_y = style.margin[0].or_zero(None) + style.margin[2].or_zero(None);
    let item_content_width = match b.item_width {
        Some(w) => (w - item_extra.0).max(0.0),
        None => {
            let (min, max) = engine.intrinsic(&lbox);
            let (min, max) = (min + margin_x, max + margin_x);
            // A flex item shrinks to its container but not below its min-content
            // width, unless it clips (then its automatic minimum is zero).
            let floor = if b.clip { 0.0 } else { min };
            (max.min(floor.max(b.flex_width - item_extra.0))).max(0.0)
        }
    };
    let laid: Laid = if b.fill_width {
        let (l, r) = Engine::inline_extras(&style, None);
        engine.layout_at_width(&lbox, item_content_width + l + r, Some(item_content_width))
    } else {
        engine.layout_shrink(&lbox, Avail::Definite(item_content_width))
    };
    let mut frag = laid.frag;
    if b.fill_height {
        if let Some(h) = b.item_height {
            frag.h = frag.h.max((h - item_extra.1).max(0.0));
        }
    }
    let root_outer_width = frag.w + margin_x;
    let root_outer_height = (frag.h + margin_y).max(0.0);
    let item_width = b.item_width.unwrap_or(item_content_width + item_extra.0);
    let mut item_height = b.item_height.unwrap_or(root_outer_height + item_extra.1);
    if let Some(max) = b.item_max_height {
        item_height = item_height.min(max);
    }

    // Flex placement. `unsafe` alignment keeps centring when the label is larger
    // than the container; halves truncate on the layout unit grid.
    let half = |v: f64| (v * 64.0 / 2.0).trunc() / 64.0;
    let item_x = match b.justify {
        HAlign::Left => 0.0,
        HAlign::Center => half(b.flex_width - item_width),
        HAlign::Right => b.flex_width - item_width,
    };
    let item_y = match b.align_items {
        VAlign::Top => 0.0,
        VAlign::Middle => half(b.flex_height - item_height),
        VAlign::Bottom => b.flex_height - item_height,
    };
    let item = Rect::new(item_x, item_y, item_width, item_height);

    // The inner box is an inline block on a line of the middle box.
    let inner_left = item_x
        + if frame.on_item {
            padding[3] + border_width
        } else {
            0.0
        };
    let inner_top = item_y
        + if frame.on_item {
            padding[0] + border_width
        } else {
            0.0
        };
    let free = (item_content_width - root_outer_width).max(0.0);
    let dx = match b.text_align {
        HAlign::Left => 0.0,
        HAlign::Center => (free * 64.0 / 2.0).floor() / 64.0,
        HAlign::Right => free,
    };
    frag.x = style.margin[3].or_zero(None);
    frag.y = style.margin[0].or_zero(None);

    let mut painter = Painter {
        fonts,
        ops: Vec::new(),
        words: Vec::new(),
        clip: b.clip.then_some(item),
        clipped_partially: false,
        scalers: std::collections::HashMap::new(),
        upright: b.upright,
    };
    if frame.on_item {
        painter.paint_frame(crate::paint::snap(item), frame.background, frame.border);
    }
    painter.paint_box(&frag, Point::new(inner_left + dx, inner_top));
    if painter.clipped_partially {
        engine
            .notes
            .add("label content cut by the clip edge is drawn whole or left out, not cut");
    }
    if engine.budget > SHAPE_BUDGET {
        engine
            .notes
            .add("label is very large; layout may be inexact");
    }
    RichLabel {
        ops: painter.ops,
        item,
        notes: engine.notes.set.into_iter().collect(),
        words: painter.words,
    }
}

impl Painter<'_> {
    fn paint_frame(&mut self, rect: Rect, background: Option<Rgba>, border: Option<(Rgba, f64)>) {
        use diagrove_geom::Path;
        if let Some(bg) = background {
            if bg.a > 0 {
                self.ops.push(Op {
                    path: Path::rect(rect),
                    color: bg,
                    text: false,
                });
            }
        }
        if let Some((color, w)) = border {
            if w > 0.0 && color.a > 0 {
                let mut path = Path::rect(Rect::new(rect.x, rect.y, rect.width, w));
                path.extend(&Path::rect(Rect::new(
                    rect.x,
                    rect.bottom() - w,
                    rect.width,
                    w,
                )));
                path.extend(&Path::rect(Rect::new(
                    rect.x,
                    rect.y + w,
                    w,
                    rect.height - 2.0 * w,
                )));
                path.extend(&Path::rect(Rect::new(
                    rect.right() - w,
                    rect.y + w,
                    w,
                    rect.height - 2.0 * w,
                )));
                self.ops.push(Op {
                    path,
                    color,
                    text: false,
                });
            }
        }
    }
}

/// What draw.io does to the value before it becomes markup: trailing line feeds
/// become an empty block each so they show, the others become line breaks.
fn prepare_markup(value: &str) -> String {
    let trimmed = value.trim_end_matches('\n');
    let trailing = value.len() - trimmed.len();
    let mut out = trimmed.replace('\n', "<br/>");
    for _ in 0..trailing {
        out.push_str("<div><br></div>");
    }
    out
}

/// The pixel size of an image embedded as a `data:` URI, read from its header.
/// PNG, GIF and JPEG are recognised.
pub(crate) fn data_uri_size(src: &str) -> Option<(f64, f64)> {
    let src = src.trim();
    let rest = src.strip_prefix("data:")?;
    let comma = rest.find(',')?;
    let (meta, data) = (&rest[..comma], &rest[comma + 1..]);
    if !meta.to_ascii_lowercase().ends_with(";base64") {
        return None;
    }
    // The header is at the front; JPEG may need a little more.
    let bytes = base64_prefix(data, 64 * 1024);
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return Some((f64::from(w), f64::from(h)));
    }
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]);
        let h = u16::from_le_bytes([bytes[8], bytes[9]]);
        return Some((f64::from(w), f64::from(h)));
    }
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut at = 2;
        while at + 9 < bytes.len() {
            if bytes[at] != 0xff {
                at += 1;
                continue;
            }
            let marker = bytes[at + 1];
            if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
                let h = u16::from_be_bytes([bytes[at + 5], bytes[at + 6]]);
                let w = u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]);
                return Some((f64::from(w), f64::from(h)));
            }
            if matches!(marker, 0xd0..=0xd9 | 0x01 | 0xff) {
                at += 2;
                continue;
            }
            let len = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
            at += 2 + len.max(2);
        }
    }
    None
}

/// Decodes up to `limit` bytes of base64, stopping at the first invalid character.
fn base64_prefix(data: &str, limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in data.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'\r' | b'\n' | b' ' | b'\t' => continue,
            _ => break,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_uri_sizes() {
        // A 1x1 PNG.
        let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
        assert_eq!(data_uri_size(png), Some((1.0, 1.0)));
        assert_eq!(data_uri_size("http://example.com/a.png"), None);
        assert_eq!(data_uri_size("data:image/png;base64,AAAA"), None);
    }

    fn wrapping_box(width: f64) -> LabelBox {
        LabelBox {
            flex_width: width,
            flex_height: 1.0,
            justify: HAlign::Center,
            align_items: VAlign::Middle,
            item_width: None,
            item_height: None,
            item_max_height: None,
            clip: false,
            text_align: HAlign::Center,
            fill_width: false,
            fill_height: false,
            wrap: true,
            upright: true,
            frame: LabelFrame::default(),
        }
    }

    fn helvetica() -> LabelFont<'static> {
        LabelFont {
            family: "Helvetica",
            size: 12.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: Rgba::BLACK,
        }
    }

    #[test]
    fn word_boxes_match_the_reference_browser() {
        let fonts = Fonts::bundled();
        let mut failures = Vec::new();
        for (index, (markup, width, expected)) in crate::chromium_cases::CASES.iter().enumerate() {
            let label = layout_label(&fonts, markup, &helvetica(), &wrapping_box(*width));
            if label.words.len() != expected.len() {
                failures.push(format!(
                    "case {index}: {} words, expected {}",
                    label.words.len(),
                    expected.len()
                ));
                continue;
            }
            for (word, (text, x, y, w, h)) in label.words.iter().zip(expected.iter()) {
                let r = word.rect;
                // The measurement leaves leading no-break spaces out of a word; our
                // word boxes include them, so those compare by their right edge.
                let off = if word.text.starts_with('\u{a0}') {
                    (r.x + r.width - x - w).abs().max((r.y - y).abs())
                } else {
                    (r.x - x)
                        .abs()
                        .max((r.y - y).abs())
                        .max((r.width - w).abs())
                        .max((r.height - h).abs())
                };
                if off > 0.04 {
                    failures.push(format!(
                        "case {index} {text:?}: {r:?} expected ({x}, {y}, {w}, {h})"
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn a_label_in_an_excalidraw_family_is_set_in_that_font() {
        let fonts = Fonts::bundled();
        let width = |family: &'static str| {
            let font = LabelFont {
                family,
                ..helvetica()
            };
            let label = layout_label(&fonts, "Hand drawn", &font, &wrapping_box(400.0));
            assert_eq!(label.notes, Vec::<String>::new(), "{family}");
            assert!(!label.ops.is_empty(), "{family}");
            label.words.iter().map(|w| w.rect.width).sum::<f64>()
        };
        let liberation = [width("Helvetica"), width("Times"), width("Courier")];
        let mut seen = Vec::new();
        for family in [
            "Excalifont",
            "Virgil",
            "Cascadia",
            "Nunito",
            "Lilita One",
            "Comic Shanns",
            "Assistant",
        ] {
            let w = width(family);
            assert!(!liberation.contains(&w), "{family} measures as Liberation");
            assert!(!seen.contains(&w), "{family} measures as another family");
            seen.push(w);
        }
    }

    #[test]
    fn linefeeds_become_breaks() {
        assert_eq!(prepare_markup("a\nb"), "a<br/>b");
        assert_eq!(prepare_markup("a\n\n"), "a<div><br></div><div><br></div>");
    }
}
