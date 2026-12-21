//! Computed style for label markup: Chromium's default stylesheet for the elements
//! labels contain, presentational attributes, and inline `style` attributes.

use std::collections::BTreeSet;

use crate::css::{self, Length, Rgba};
use crate::font::{resolve_family, Family, FontRef, Fonts, Stand};
use crate::html::Element;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Display {
    None,
    Inline,
    Block,
    InlineBlock,
    ListItem,
    Table,
    InlineTable,
    RowGroup,
    Row,
    Cell,
    Caption,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineHeight {
    Normal,
    Number(f64),
    Px(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhiteSpace {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}

impl WhiteSpace {
    pub fn wraps(self) -> bool {
        matches!(self, Self::Normal | Self::PreWrap | Self::PreLine)
    }
    pub fn collapses_spaces(self) -> bool {
        matches!(self, Self::Normal | Self::Nowrap | Self::PreLine)
    }
    pub fn keeps_newlines(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::PreLine)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListStyle {
    None,
    Disc,
    Circle,
    Square,
    Decimal,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum VAlign {
    Baseline,
    Sub,
    Super,
    Top,
    Bottom,
    Middle,
    TextTop,
    TextBottom,
    /// Raised by this many pixels (negative lowers).
    Shift(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextTransform {
    None,
    Upper,
    Lower,
    Capitalize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Size {
    Auto,
    Px(f64),
    Percent(f64),
}

impl Size {
    /// The used value on Chromium's layout grid of 1/64 px (lengths truncate).
    pub fn resolve(self, base: Option<f64>) -> Option<f64> {
        let snap = |v: f64| (v * 64.0).trunc() / 64.0;
        match self {
            Size::Auto => None,
            Size::Px(v) => Some(snap(v)),
            Size::Percent(p) => base.map(|b| snap(b * p / 100.0)),
        }
    }
    /// For margins and paddings: percentages of an unknown base and `auto` are zero.
    pub fn or_zero(self, base: Option<f64>) -> f64 {
        self.resolve(base).unwrap_or(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BorderStyle {
    None,
    Solid,
    Dashed,
    Dotted,
    Double,
    Inset,
    Outset,
    Groove,
    Ridge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Border {
    pub width: f64,
    pub style: BorderStyle,
    /// `None` is the element's text colour.
    pub color: Option<Rgba>,
}

impl Border {
    pub const NONE: Border = Border {
        width: 3.0,
        style: BorderStyle::None,
        color: None,
    };
    /// Used width: zero unless the style draws.
    pub fn used(&self) -> f64 {
        if self.style == BorderStyle::None {
            0.0
        } else {
            self.width
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecoLine {
    Underline,
    Overline,
    LineThrough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecoStyle {
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// A text decoration in effect, with the font of the box that declared it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Decoration {
    pub line: DecoLine,
    pub style: DecoStyle,
    pub color: Rgba,
    pub font: FontRef,
}

/// Sides are in the order top, right, bottom, left.
pub(crate) const TOP: usize = 0;
pub(crate) const RIGHT: usize = 1;
pub(crate) const BOTTOM: usize = 2;
pub(crate) const LEFT: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Style {
    // Inherited.
    pub family: Family,
    pub stand: Option<Stand>,
    pub weight: u16,
    pub italic: bool,
    pub font_size: f64,
    pub color: Rgba,
    pub line_height: LineHeight,
    pub white_space: WhiteSpace,
    pub text_align: TextAlign,
    pub list_style: ListStyle,
    pub text_transform: TextTransform,
    pub letter_spacing: f64,
    pub word_spacing: f64,
    pub text_indent: Size,
    /// `overflow-wrap: break-word | anywhere` or `word-break: break-word`.
    pub break_word: bool,
    /// `word-break: break-all`.
    pub break_all: bool,
    pub border_collapse: bool,
    pub border_spacing: (f64, f64),
    pub visible: bool,
    /// Block-level boxes centre in their container (`<center>`, `align=center`).
    pub center_blocks: bool,
    /// Decorations in effect, outermost first.
    pub decorations: Vec<Decoration>,

    // Not inherited.
    pub display: Display,
    pub background: Option<Rgba>,
    pub vertical_align: VAlign,
    pub margin: [Size; 4],
    pub padding: [Size; 4],
    pub border: [Border; 4],
    pub width: Size,
    pub height: Size,
    pub min_width: Size,
    pub max_width: Size,
    pub min_height: Size,
    pub max_height: Size,
    pub border_box: bool,
    pub overflow_hidden: bool,
}

impl Style {
    /// The style of a label's content box before any markup applies.
    pub fn root(
        family: Family,
        stand: Option<Stand>,
        font_size: f64,
        bold: bool,
        italic: bool,
        color: Rgba,
    ) -> Self {
        Self {
            family,
            stand,
            weight: if bold { 700 } else { 400 },
            italic,
            font_size,
            color,
            line_height: LineHeight::Number(1.2),
            white_space: WhiteSpace::Nowrap,
            text_align: TextAlign::Center,
            list_style: ListStyle::Disc,
            text_transform: TextTransform::None,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            text_indent: Size::Px(0.0),
            break_word: false,
            break_all: false,
            border_collapse: false,
            border_spacing: (0.0, 0.0),
            visible: true,
            center_blocks: false,
            decorations: Vec::new(),
            display: Display::InlineBlock,
            background: None,
            vertical_align: VAlign::Baseline,
            margin: [Size::Px(0.0); 4],
            padding: [Size::Px(0.0); 4],
            border: [Border::NONE; 4],
            width: Size::Auto,
            height: Size::Auto,
            min_width: Size::Auto,
            max_width: Size::Auto,
            min_height: Size::Auto,
            max_height: Size::Auto,
            border_box: false,
            overflow_hidden: false,
        }
    }

    pub fn bold(&self) -> bool {
        self.weight >= 600
    }

    pub fn font(&self) -> FontRef {
        FontRef {
            face: Fonts::face_of(self.family, self.bold(), self.italic),
            size: self.font_size,
            stand: self.stand,
        }
    }

    /// The style an anonymous box or a child starts from: inherited properties kept,
    /// the rest reset.
    pub fn inherit(&self, display: Display) -> Style {
        Style {
            display,
            background: None,
            vertical_align: VAlign::Baseline,
            margin: [Size::Px(0.0); 4],
            padding: [Size::Px(0.0); 4],
            border: [Border::NONE; 4],
            width: Size::Auto,
            height: Size::Auto,
            min_width: Size::Auto,
            max_width: Size::Auto,
            min_height: Size::Auto,
            max_height: Size::Auto,
            border_box: false,
            overflow_hidden: false,
            ..self.clone()
        }
    }

    /// The used line height in pixels, as a layout unit.
    pub fn line_height_px(&self, fonts: &Fonts) -> f64 {
        match self.line_height {
            LineHeight::Normal => {
                let m = fonts.metrics(self.font());
                m.ascent + m.descent + m.line_gap
            }
            LineHeight::Number(n) => lu_floor(n * self.font_size),
            LineHeight::Px(v) => lu_floor(v),
        }
    }

    pub fn border_color(&self, side: usize) -> Rgba {
        self.border[side].color.unwrap_or(self.color)
    }
}

/// Rounds down to Chromium's layout unit, 1/64 of a pixel.
pub(crate) fn lu_floor(v: f64) -> f64 {
    (v * 64.0).floor() / 64.0
}

/// Rounds up to the layout unit.
pub(crate) fn lu_ceil(v: f64) -> f64 {
    (v * 64.0 - 1e-9).ceil() / 64.0
}

/// Rounds to the nearest layout unit.
pub(crate) fn lu_round(v: f64) -> f64 {
    (v * 64.0).round() / 64.0
}

/// Pixel sizes of the CSS absolute size keywords, `xx-small` to `xxx-large`, at the
/// default medium size of 16px. `<font size=1..7>` maps to entries 1 to 7.
const KEYWORD_SIZES: [f64; 8] = [9.0, 10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];

/// Collects what the style pass could not honour.
#[derive(Default)]
pub(crate) struct Notes {
    pub set: BTreeSet<String>,
}

impl Notes {
    pub fn add(&mut self, note: impl Into<String>) {
        self.set.insert(note.into());
    }
}

/// How deep in lists an element sits, for the default bullet style.
#[derive(Clone, Copy, Default)]
pub(crate) struct Context {
    pub list_depth: u32,
    /// `cellpadding` of the table whose cells are being styled.
    pub cell_padding: Option<f64>,
    /// The table has a `border` attribute, which gives its cells a border too.
    pub cell_border: bool,
}

fn set_family(style: &mut Style, list: &str, notes: &mut Notes) {
    let lower = list.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "inherit" | "initial" | "unset" | "") {
        return;
    }
    let m = resolve_family(list);
    if let Some(note) = &m.note {
        notes.add(note.clone());
    }
    style.family = m.family;
    style.stand = m.stand;
}

fn font_size(value: &str, parent_size: f64) -> Option<f64> {
    let v = value.trim().to_ascii_lowercase();
    let keyword = match v.as_str() {
        "xx-small" => Some(0),
        "x-small" => Some(1),
        "small" => Some(2),
        "medium" => Some(3),
        "large" => Some(4),
        "x-large" => Some(5),
        "xx-large" => Some(6),
        "xxx-large" | "-webkit-xxx-large" => Some(7),
        _ => None,
    };
    if let Some(index) = keyword {
        return Some(KEYWORD_SIZES[index]);
    }
    match v.as_str() {
        "larger" => return Some(parent_size * 1.2),
        "smaller" => return Some(parent_size / 1.2),
        _ => {}
    }
    let size = css::length(&v, false)?.resolve(parent_size, Some(parent_size))?;
    (size >= 0.0).then_some(size)
}

/// `<font size>`: 1 to 7, or relative to 3 with a sign.
fn legacy_font_size(value: &str) -> Option<f64> {
    let v = value.trim();
    let (relative, digits) = match v.as_bytes().first()? {
        b'+' => (1, &v[1..]),
        b'-' => (-1, &v[1..]),
        _ => (0, v),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    let n: i64 = digits[..end].parse().ok()?;
    let n = match relative {
        1 => 3 + n,
        -1 => 3 - n,
        _ => n,
    };
    Some(KEYWORD_SIZES[n.clamp(1, 7) as usize])
}

fn size_value(value: &str, font_size: f64, unitless_px: bool) -> Option<Size> {
    let v = value.trim();
    if v.eq_ignore_ascii_case("auto") {
        return Some(Size::Auto);
    }
    Some(match css::length(v, unitless_px)? {
        Length::Px(px) => Size::Px(px),
        Length::Em(em) => Size::Px(em * font_size),
        Length::Percent(p) => Size::Percent(p),
    })
}

/// A width or height from an HTML attribute: pixels or a percentage.
fn attr_size(value: &str) -> Option<Size> {
    let v = value.trim();
    let end = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(v.len());
    let n: f64 = v[..end].parse().ok()?;
    Some(if v[end..].trim_start().starts_with('%') {
        Size::Percent(n)
    } else {
        Size::Px(n)
    })
}

fn border_style(v: &str) -> Option<BorderStyle> {
    Some(match v {
        "none" | "hidden" => BorderStyle::None,
        "solid" => BorderStyle::Solid,
        "dashed" => BorderStyle::Dashed,
        "dotted" => BorderStyle::Dotted,
        "double" => BorderStyle::Double,
        "inset" => BorderStyle::Inset,
        "outset" => BorderStyle::Outset,
        "groove" => BorderStyle::Groove,
        "ridge" => BorderStyle::Ridge,
        _ => return None,
    })
}

fn border_width(v: &str, font_size: f64) -> Option<f64> {
    match v {
        "thin" => Some(1.0),
        "medium" => Some(3.0),
        "thick" => Some(5.0),
        _ => match css::length(v, false)? {
            Length::Px(px) => Some(px),
            Length::Em(em) => Some(em * font_size),
            Length::Percent(_) => None,
        },
    }
    .filter(|w| *w >= 0.0)
    // Chromium snaps border widths down to whole pixels, keeping at least one.
    .map(|w| if w > 0.0 && w < 1.0 { 1.0 } else { w.floor() })
}

/// Applies a `border`-style shorthand (width, style and colour in any order).
fn apply_border_shorthand(style: &mut Style, sides: &[usize], value: &str) {
    let mut border = Border::NONE;
    for word in css::words(&value.to_ascii_lowercase()) {
        if let Some(s) = border_style(word) {
            border.style = s;
        } else if let Some(w) = border_width(word, style.font_size) {
            border.width = w;
        } else if let Some(c) = css::color(word) {
            border.color = Some(c);
        }
    }
    for &side in sides {
        style.border[side] = border;
    }
}

/// Expands a 1 to 4 value shorthand to top, right, bottom, left.
fn four<T: Copy>(values: &[T]) -> Option<[T; 4]> {
    Some(match values {
        [a] => [*a; 4],
        [a, b] => [*a, *b, *a, *b],
        [a, b, c] => [*a, *b, *c, *b],
        [a, b, c, d] => [*a, *b, *c, *d],
        _ => return None,
    })
}

fn text_align(v: &str) -> Option<TextAlign> {
    Some(match v {
        "left" | "start" | "-webkit-left" => TextAlign::Left,
        "center" | "-webkit-center" => TextAlign::Center,
        "right" | "end" | "-webkit-right" => TextAlign::Right,
        "justify" => TextAlign::Justify,
        _ => return None,
    })
}

fn vertical_align(v: &str, style: &Style, fonts: &Fonts) -> Option<VAlign> {
    Some(match v {
        "baseline" => VAlign::Baseline,
        "sub" => VAlign::Sub,
        "super" => VAlign::Super,
        "top" => VAlign::Top,
        "bottom" => VAlign::Bottom,
        "middle" => VAlign::Middle,
        "text-top" => VAlign::TextTop,
        "text-bottom" => VAlign::TextBottom,
        _ => match css::length(v, false)? {
            Length::Px(px) => VAlign::Shift(px),
            Length::Em(em) => VAlign::Shift(em * style.font_size),
            Length::Percent(p) => VAlign::Shift(style.line_height_px(fonts) * p / 100.0),
        },
    })
}

fn list_style(v: &str) -> Option<ListStyle> {
    Some(match v {
        "none" => ListStyle::None,
        "disc" => ListStyle::Disc,
        "circle" => ListStyle::Circle,
        "square" => ListStyle::Square,
        "decimal" => ListStyle::Decimal,
        "lower-alpha" | "lower-latin" => ListStyle::LowerAlpha,
        "upper-alpha" | "upper-latin" => ListStyle::UpperAlpha,
        "lower-roman" => ListStyle::LowerRoman,
        "upper-roman" => ListStyle::UpperRoman,
        _ => return None,
    })
}

fn add_decoration(style: &mut Style, line: DecoLine, deco_style: DecoStyle, color: Option<Rgba>) {
    let font = style.font();
    let color = color.unwrap_or(style.color);
    style.decorations.push(Decoration {
        line,
        style: deco_style,
        color,
        font,
    });
}

/// Applies the user-agent defaults for `el`.
fn apply_defaults(style: &mut Style, el: &Element, parent: &Style, cx: Context, notes: &mut Notes) {
    let em = |style: &Style, n: f64| Size::Px(n * style.font_size);
    let heading = |style: &mut Style, scale: f64, margin: f64| {
        style.display = Display::Block;
        style.font_size = parent.font_size * scale;
        style.weight = 700;
        style.margin[TOP] = Size::Px(margin * style.font_size);
        style.margin[BOTTOM] = Size::Px(margin * style.font_size);
    };
    match el.tag.as_str() {
        "div" | "address" | "article" | "aside" | "details" | "figcaption" | "footer"
        | "header" | "main" | "nav" | "section" | "form" | "summary" | "hgroup" | "legend"
        | "optgroup" | "dt" => {
            style.display = Display::Block;
            if el.tag == "address" {
                style.italic = true;
            }
        }
        "p" | "dl" => {
            style.display = Display::Block;
            style.margin[TOP] = em(style, 1.0);
            style.margin[BOTTOM] = em(style, 1.0);
        }
        "h1" => heading(style, 2.0, 0.67),
        "h2" => heading(style, 1.5, 0.83),
        "h3" => heading(style, 1.17, 1.0),
        "h4" => heading(style, 1.0, 1.33),
        "h5" => heading(style, 0.83, 1.67),
        "h6" => heading(style, 0.67, 2.33),
        "blockquote" | "figure" => {
            style.display = Display::Block;
            style.margin = [
                em(style, 1.0),
                Size::Px(40.0),
                em(style, 1.0),
                Size::Px(40.0),
            ];
        }
        "dd" => {
            style.display = Display::Block;
            style.margin[LEFT] = Size::Px(40.0);
        }
        "center" => {
            style.display = Display::Block;
            style.text_align = TextAlign::Center;
            style.center_blocks = true;
        }
        "pre" | "xmp" | "listing" | "plaintext" => {
            style.display = Display::Block;
            style.white_space = WhiteSpace::Pre;
            style.margin[TOP] = em(style, 1.0);
            style.margin[BOTTOM] = em(style, 1.0);
            set_family(style, "monospace", notes);
        }
        "ul" | "ol" | "menu" | "dir" => {
            style.display = Display::Block;
            if cx.list_depth == 0 {
                style.margin[TOP] = em(style, 1.0);
                style.margin[BOTTOM] = em(style, 1.0);
            }
            style.padding[LEFT] = Size::Px(40.0);
            style.list_style = if el.tag == "ol" {
                ListStyle::Decimal
            } else {
                match cx.list_depth {
                    0 => ListStyle::Disc,
                    1 => ListStyle::Circle,
                    _ => ListStyle::Square,
                }
            };
        }
        "li" => style.display = Display::ListItem,
        "hr" => {
            style.display = Display::Block;
            style.margin = [em(style, 0.5), Size::Auto, em(style, 0.5), Size::Auto];
            style.color = Rgba::rgb(128, 128, 128);
            style.border = [Border {
                width: 1.0,
                style: BorderStyle::Inset,
                color: None,
            }; 4];
            style.overflow_hidden = true;
        }
        "table" => {
            style.display = Display::Table;
            style.border_collapse = false;
            style.border_spacing = (2.0, 2.0);
            style.border_box = true;
            style.text_indent = Size::Px(0.0);
        }
        "tbody" | "thead" | "tfoot" => {
            style.display = Display::RowGroup;
            style.vertical_align = VAlign::Middle;
        }
        "tr" => {
            style.display = Display::Row;
            style.vertical_align = parent.vertical_align;
        }
        "td" | "th" => {
            style.display = Display::Cell;
            style.padding = [Size::Px(cx.cell_padding.unwrap_or(1.0)); 4];
            if cx.cell_border {
                style.border = [Border {
                    width: 1.0,
                    style: BorderStyle::Inset,
                    color: None,
                }; 4];
            }
            style.vertical_align = parent.vertical_align;
            if el.tag == "th" {
                style.weight = 700;
            }
        }
        "caption" => {
            style.display = Display::Caption;
            style.text_align = TextAlign::Center;
        }
        "colgroup" | "col" => style.display = Display::None,
        "b" | "strong" => style.weight = bolder(parent.weight),
        "i" | "em" | "cite" | "var" | "dfn" => style.italic = true,
        "u" | "ins" => add_decoration(style, DecoLine::Underline, DecoStyle::Solid, None),
        "s" | "strike" | "del" => {
            add_decoration(style, DecoLine::LineThrough, DecoStyle::Solid, None)
        }
        "sub" => {
            style.vertical_align = VAlign::Sub;
            style.font_size = parent.font_size / 1.2;
        }
        "sup" => {
            style.vertical_align = VAlign::Super;
            style.font_size = parent.font_size / 1.2;
        }
        "small" => style.font_size = parent.font_size / 1.2,
        "big" => style.font_size = parent.font_size * 1.2,
        "code" | "kbd" | "samp" | "tt" => set_family(style, "monospace", notes),
        "mark" => {
            style.background = Some(Rgba::rgb(255, 255, 0));
            style.color = Rgba::BLACK;
        }
        "nobr" => style.white_space = WhiteSpace::Nowrap,
        "a" => {
            if el.attr("href").is_some() {
                style.color = Rgba::rgb(0, 0, 238);
                add_decoration(style, DecoLine::Underline, DecoStyle::Solid, None);
            }
        }
        "img" => style.display = Display::InlineBlock,
        "script" | "style" | "head" | "title" | "template" | "noscript" | "meta" | "link"
        | "base" | "param" | "source" | "track" | "area" | "datalist" | "noembed" | "noframes" => {
            style.display = Display::None;
        }
        "iframe" | "object" | "embed" | "audio" | "video" | "canvas" | "svg" | "math"
        | "textarea" | "select" | "input" | "button" | "progress" | "meter" => {
            notes.add(format!("<{}> in a label is not rendered", el.tag));
            style.display = Display::None;
        }
        _ => {}
    }
}

fn bolder(weight: u16) -> u16 {
    match weight {
        0..=349 => 400,
        350..=549 => 700,
        _ => 900,
    }
}

fn lighter(weight: u16) -> u16 {
    match weight {
        0..=549 => 100,
        550..=749 => 400,
        _ => 700,
    }
}

/// Applies presentational attributes.
fn apply_attributes(style: &mut Style, el: &Element, parent: &Style, notes: &mut Notes) {
    let tag = el.tag.as_str();
    if tag == "font" {
        if let Some(size) = el.attr("size").and_then(legacy_font_size) {
            style.font_size = size;
        }
        if let Some(color) = el.attr("color").and_then(css::legacy_color) {
            style.color = color;
        }
        if let Some(face) = el.attr("face") {
            set_family(style, face, notes);
        }
    }
    if let Some(align) = el.attr("align").map(str::to_ascii_lowercase) {
        match tag {
            "table" => match align.as_str() {
                "center" => {
                    style.margin[LEFT] = Size::Auto;
                    style.margin[RIGHT] = Size::Auto;
                }
                "left" | "right" => notes.add("floated tables in labels are not supported"),
                _ => {}
            },
            "img" => {}
            "hr" => match align.as_str() {
                "left" => style.margin[LEFT] = Size::Px(0.0),
                "right" => style.margin[RIGHT] = Size::Px(0.0),
                _ => {}
            },
            _ => {
                if let Some(a) = text_align(&align) {
                    style.text_align = a;
                    // On block containers `align` also places block children.
                    style.center_blocks = matches!(
                        tag,
                        "div" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot"
                    ) && a == TextAlign::Center;
                }
            }
        }
    }
    if matches!(tag, "td" | "th" | "tr" | "tbody" | "thead" | "tfoot") {
        if let Some(valign) = el.attr("valign") {
            match valign.to_ascii_lowercase().as_str() {
                "top" => style.vertical_align = VAlign::Top,
                "middle" => style.vertical_align = VAlign::Middle,
                "bottom" => style.vertical_align = VAlign::Bottom,
                "baseline" => style.vertical_align = VAlign::Baseline,
                _ => {}
            }
        }
    }
    if matches!(
        tag,
        "table" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot"
    ) {
        if let Some(color) = el.attr("bgcolor").and_then(css::legacy_color) {
            style.background = Some(color);
        }
    }
    if matches!(tag, "table" | "td" | "th" | "img" | "hr") {
        if let Some(width) = el.attr("width").and_then(attr_size) {
            style.width = width;
        }
    }
    if matches!(tag, "table" | "td" | "th" | "img" | "tr") {
        if let Some(height) = el.attr("height").and_then(attr_size) {
            style.height = height;
        }
    }
    match tag {
        "table" => {
            if let Some(border) = el.attr("border") {
                let width = border.trim().parse::<f64>().unwrap_or(1.0).max(0.0).floor();
                style.border = [Border {
                    width,
                    style: if width > 0.0 {
                        BorderStyle::Outset
                    } else {
                        BorderStyle::None
                    },
                    color: el.attr("bordercolor").and_then(css::legacy_color),
                }; 4];
            }
            if let Some(spacing) = el
                .attr("cellspacing")
                .and_then(|v| v.trim().parse::<f64>().ok())
            {
                style.border_spacing = (spacing.max(0.0), spacing.max(0.0));
            }
        }
        "td" | "th" => {
            if el.attr("nowrap").is_some() {
                style.white_space = WhiteSpace::Nowrap;
            }
        }
        "hr" => {
            if let Some(color) = el.attr("color").and_then(css::legacy_color) {
                style.color = color;
                style.background = Some(color);
                for b in &mut style.border {
                    b.style = BorderStyle::Solid;
                }
            }
            if let Some(size) = el.attr("size").and_then(|v| v.trim().parse::<f64>().ok()) {
                if size >= 2.0 {
                    style.height = Size::Px(size - 2.0);
                }
            }
            if el.attr("noshade").is_some() {
                for b in &mut style.border {
                    b.style = BorderStyle::Solid;
                }
                style.background = Some(style.color);
            }
        }
        "ul" | "ol" | "li" => {
            if let Some(kind) = el.attr("type") {
                let mapped = match kind.trim() {
                    "1" => Some(ListStyle::Decimal),
                    "a" => Some(ListStyle::LowerAlpha),
                    "A" => Some(ListStyle::UpperAlpha),
                    "i" => Some(ListStyle::LowerRoman),
                    "I" => Some(ListStyle::UpperRoman),
                    other => list_style(&other.to_ascii_lowercase()),
                };
                if let Some(mapped) = mapped {
                    style.list_style = mapped;
                }
            }
        }
        "img" => {
            if let Some(border) = el.attr("border").and_then(|v| v.trim().parse::<f64>().ok()) {
                if border > 0.0 {
                    style.border = [Border {
                        width: border.floor(),
                        style: BorderStyle::Solid,
                        color: None,
                    }; 4];
                }
            }
            if let Some(space) = el.attr("hspace").and_then(|v| v.trim().parse::<f64>().ok()) {
                style.margin[LEFT] = Size::Px(space);
                style.margin[RIGHT] = Size::Px(space);
            }
            if let Some(space) = el.attr("vspace").and_then(|v| v.trim().parse::<f64>().ok()) {
                style.margin[TOP] = Size::Px(space);
                style.margin[BOTTOM] = Size::Px(space);
            }
        }
        _ => {}
    }
    let _ = parent;
}

/// Applies one inline declaration.
fn apply_declaration(
    style: &mut Style,
    parent: &Style,
    name: &str,
    value: &str,
    fonts: &Fonts,
    notes: &mut Notes,
) {
    let lower = value.trim().to_ascii_lowercase();
    let v = lower.as_str();
    let sides = |style: &mut Style, target: fn(&mut Style) -> &mut [Size; 4], allow_auto: bool| {
        let fs = style.font_size;
        let parsed: Option<Vec<Size>> = css::words(v)
            .iter()
            .map(|w| size_value(w, fs, false).filter(|s| allow_auto || *s != Size::Auto))
            .collect();
        if let Some(values) = parsed.as_deref().and_then(four) {
            *target(style) = values;
        }
    };
    let side = |style: &mut Style,
                target: fn(&mut Style) -> &mut [Size; 4],
                index: usize,
                allow_auto: bool| {
        if let Some(s) =
            size_value(v, style.font_size, false).filter(|s| allow_auto || *s != Size::Auto)
        {
            target(style)[index] = s;
        }
    };
    fn margin(s: &mut Style) -> &mut [Size; 4] {
        &mut s.margin
    }
    fn padding(s: &mut Style) -> &mut [Size; 4] {
        &mut s.padding
    }
    let inherit = v == "inherit";
    match name {
        "color" => {
            if inherit {
                style.color = parent.color;
            } else if let Some(c) = css::color(v) {
                style.color = c;
            }
        }
        "background-color" | "background" => {
            if name == "background" {
                let color = css::words(v).into_iter().find_map(css::color);
                if color.is_none() && (v.contains("url(") || v.contains("gradient(")) {
                    notes.add("background images and gradients in labels are not rendered");
                }
                if let Some(c) = color {
                    style.background = (c.a > 0).then_some(c);
                } else if v == "none" || v == "transparent" {
                    style.background = None;
                }
            } else if inherit {
                style.background = parent.background;
            } else if let Some(c) = css::color(v) {
                style.background = (c.a > 0).then_some(c);
            }
        }
        "font-size" => {
            if let Some(size) = font_size(v, parent.font_size) {
                style.font_size = size;
            }
        }
        "font-family" => set_family(style, value, notes),
        "font-weight" => {
            style.weight = match v {
                "normal" => 400,
                "bold" => 700,
                "bolder" => bolder(parent.weight),
                "lighter" => lighter(parent.weight),
                "inherit" => parent.weight,
                _ => v
                    .parse::<f64>()
                    .ok()
                    .filter(|n| (1.0..=1000.0).contains(n))
                    .map_or(style.weight, |n| n as u16),
            };
        }
        "font-style" => match v {
            "italic" => style.italic = true,
            "normal" => style.italic = false,
            "inherit" => style.italic = parent.italic,
            _ if v.starts_with("oblique") => style.italic = true,
            _ => {}
        },
        "font" => {
            // [style] [weight] size[/line-height] family
            let words = css::words(value);
            let size_at = words.iter().position(|w| {
                let w = w.split('/').next().unwrap_or(w);
                font_size(w, parent.font_size).is_some()
            });
            if let Some(at) = size_at {
                style.italic = false;
                style.weight = 400;
                for w in &words[..at] {
                    match w.to_ascii_lowercase().as_str() {
                        "italic" | "oblique" => style.italic = true,
                        "bold" => style.weight = 700,
                        "bolder" => style.weight = bolder(parent.weight),
                        other => {
                            if let Ok(n) = other.parse::<u16>() {
                                style.weight = n;
                            }
                        }
                    }
                }
                let mut parts = words[at].splitn(2, '/');
                if let Some(size) = parts.next().and_then(|w| font_size(w, parent.font_size)) {
                    style.font_size = size;
                }
                style.line_height = LineHeight::Normal;
                if let Some(lh) = parts.next() {
                    apply_declaration(style, parent, "line-height", lh, fonts, notes);
                }
                let family = words[at + 1..].join(" ");
                if !family.is_empty() {
                    set_family(style, &family, notes);
                }
            }
        }
        "line-height" => {
            if v == "normal" {
                style.line_height = LineHeight::Normal;
            } else if inherit {
                style.line_height = parent.line_height;
            } else if let Ok(n) = v.parse::<f64>() {
                if n >= 0.0 {
                    style.line_height = LineHeight::Number(n);
                }
            } else if let Some(len) = css::length(v, false) {
                let px = match len {
                    Length::Px(px) => px,
                    Length::Em(em) => em * style.font_size,
                    Length::Percent(p) => p / 100.0 * style.font_size,
                };
                if px >= 0.0 {
                    style.line_height = LineHeight::Px(px);
                }
            }
        }
        "text-decoration" | "text-decoration-line" => {
            let mut deco_style = DecoStyle::Solid;
            let mut color = None;
            let mut lines = Vec::new();
            for w in css::words(v) {
                match w {
                    "underline" => lines.push(DecoLine::Underline),
                    "overline" => lines.push(DecoLine::Overline),
                    "line-through" => lines.push(DecoLine::LineThrough),
                    "double" => deco_style = DecoStyle::Double,
                    "dotted" => deco_style = DecoStyle::Dotted,
                    "dashed" => deco_style = DecoStyle::Dashed,
                    "wavy" => deco_style = DecoStyle::Wavy,
                    "none" | "solid" => {}
                    other => {
                        if let Some(c) = css::color(other) {
                            color = Some(c);
                        }
                    }
                }
            }
            // The declaration replaces what this element set itself (for example
            // the underline of a link), not what it inherited.
            style.decorations.truncate(parent.decorations.len());
            if !inherit {
                for line in lines {
                    add_decoration(style, line, deco_style, color);
                }
            }
        }
        "text-align" => {
            if inherit {
                style.text_align = parent.text_align;
            } else if let Some(a) = text_align(v) {
                style.text_align = a;
                style.center_blocks = v == "-webkit-center";
            }
        }
        "vertical-align" => {
            if let Some(a) = vertical_align(v, style, fonts) {
                style.vertical_align = a;
            }
        }
        "white-space" => {
            style.white_space = match v {
                "normal" => WhiteSpace::Normal,
                "nowrap" => WhiteSpace::Nowrap,
                "pre" => WhiteSpace::Pre,
                "pre-wrap" | "break-spaces" => WhiteSpace::PreWrap,
                "pre-line" => WhiteSpace::PreLine,
                "inherit" => parent.white_space,
                _ => style.white_space,
            };
        }
        "word-wrap" | "overflow-wrap" => style.break_word = matches!(v, "break-word" | "anywhere"),
        "word-break" => {
            style.break_all = v == "break-all";
            if v == "break-word" {
                style.break_word = true;
            }
        }
        "text-transform" => {
            style.text_transform = match v {
                "uppercase" => TextTransform::Upper,
                "lowercase" => TextTransform::Lower,
                "capitalize" => TextTransform::Capitalize,
                "none" => TextTransform::None,
                _ => style.text_transform,
            };
        }
        "letter-spacing" => {
            if v == "normal" {
                style.letter_spacing = 0.0;
            } else if let Some(px) =
                css::length(v, false).and_then(|l| l.resolve(style.font_size, None))
            {
                style.letter_spacing = px;
            }
        }
        "word-spacing" => {
            if v == "normal" {
                style.word_spacing = 0.0;
            } else if let Some(px) =
                css::length(v, false).and_then(|l| l.resolve(style.font_size, None))
            {
                style.word_spacing = px;
            }
        }
        "text-indent" => {
            if let Some(s) = size_value(v, style.font_size, false) {
                style.text_indent = s;
            }
        }
        "display" => {
            style.display = match v {
                "none" => Display::None,
                "inline" | "contents" => Display::Inline,
                "block" | "flow-root" => Display::Block,
                "inline-block" => Display::InlineBlock,
                "list-item" => Display::ListItem,
                "table" => Display::Table,
                "inline-table" => Display::InlineTable,
                "table-row-group" | "table-header-group" | "table-footer-group" => {
                    Display::RowGroup
                }
                "table-row" => Display::Row,
                "table-cell" => Display::Cell,
                "table-caption" => Display::Caption,
                "flex" | "grid" => {
                    notes.add(format!("display: {v} in a label is laid out as a block"));
                    Display::Block
                }
                "inline-flex" | "inline-grid" => {
                    notes.add(format!(
                        "display: {v} in a label is laid out as an inline block"
                    ));
                    Display::InlineBlock
                }
                _ => style.display,
            };
        }
        "visibility" => style.visible = !matches!(v, "hidden" | "collapse"),
        "margin" => sides(style, margin, true),
        "margin-top" => side(style, margin, TOP, true),
        "margin-right" => side(style, margin, RIGHT, true),
        "margin-bottom" => side(style, margin, BOTTOM, true),
        "margin-left" => side(style, margin, LEFT, true),
        "padding" => sides(style, padding, false),
        "padding-top" => side(style, padding, TOP, false),
        "padding-right" => side(style, padding, RIGHT, false),
        "padding-bottom" => side(style, padding, BOTTOM, false),
        "padding-left" => side(style, padding, LEFT, false),
        "border" => apply_border_shorthand(style, &[TOP, RIGHT, BOTTOM, LEFT], v),
        "border-top" => apply_border_shorthand(style, &[TOP], v),
        "border-right" => apply_border_shorthand(style, &[RIGHT], v),
        "border-bottom" => apply_border_shorthand(style, &[BOTTOM], v),
        "border-left" => apply_border_shorthand(style, &[LEFT], v),
        "border-width" => {
            let fs = style.font_size;
            let parsed: Option<Vec<f64>> =
                css::words(v).iter().map(|w| border_width(w, fs)).collect();
            if let Some(values) = parsed.as_deref().and_then(four) {
                for (b, w) in style.border.iter_mut().zip(values) {
                    b.width = w;
                }
            }
        }
        "border-style" => {
            let parsed: Option<Vec<BorderStyle>> =
                css::words(v).iter().map(|w| border_style(w)).collect();
            if let Some(values) = parsed.as_deref().and_then(four) {
                for (b, s) in style.border.iter_mut().zip(values) {
                    b.style = s;
                }
            }
        }
        "border-color" => {
            let parsed: Option<Vec<Option<Rgba>>> = css::words(v)
                .iter()
                .map(|w| {
                    if *w == "currentcolor" || *w == "inherit" {
                        Some(None)
                    } else {
                        css::color(w).map(Some)
                    }
                })
                .collect();
            if let Some(values) = parsed.as_deref().and_then(four) {
                for (b, c) in style.border.iter_mut().zip(values) {
                    b.color = c;
                }
            }
        }
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => {
            if let Some(w) = border_width(v, style.font_size) {
                style.border[side_index(name)].width = w;
            }
        }
        "border-top-style" | "border-right-style" | "border-bottom-style" | "border-left-style" => {
            if let Some(s) = border_style(v) {
                style.border[side_index(name)].style = s;
            }
        }
        "border-top-color" | "border-right-color" | "border-bottom-color" | "border-left-color" => {
            if let Some(c) = css::color(v) {
                style.border[side_index(name)].color = Some(c);
            }
        }
        "border-collapse" => style.border_collapse = v == "collapse",
        "border-spacing" => {
            let fs = style.font_size;
            let values: Vec<f64> = css::words(v)
                .iter()
                .filter_map(|w| css::length(w, false).and_then(|l| l.resolve(fs, None)))
                .collect();
            match values.as_slice() {
                [a] => style.border_spacing = (*a, *a),
                [a, b] => style.border_spacing = (*a, *b),
                _ => {}
            }
        }
        "width" => {
            if let Some(s) = size_value(v, style.font_size, false) {
                style.width = s;
            } else if matches!(v, "max-content" | "min-content" | "fit-content") {
                notes.add(format!("width: {v} in a label is treated as auto"));
            }
        }
        "height" => {
            if let Some(s) = size_value(v, style.font_size, false) {
                style.height = s;
            }
        }
        "min-width" => {
            if let Some(s) = size_value(v, style.font_size, false) {
                style.min_width = s;
            }
        }
        "max-width" => {
            if v == "none" {
                style.max_width = Size::Auto;
            } else if let Some(s) = size_value(v, style.font_size, false) {
                style.max_width = s;
            }
        }
        "min-height" => {
            if let Some(s) = size_value(v, style.font_size, false) {
                style.min_height = s;
            }
        }
        "max-height" => {
            if v == "none" {
                style.max_height = Size::Auto;
            } else if let Some(s) = size_value(v, style.font_size, false) {
                style.max_height = s;
            }
        }
        "box-sizing" => style.border_box = v == "border-box",
        "list-style-type" | "list-style" => {
            for w in css::words(v) {
                if let Some(l) = list_style(w) {
                    style.list_style = l;
                }
            }
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            if matches!(v, "hidden" | "clip" | "scroll" | "auto") {
                style.overflow_hidden = true;
                notes.add("overflow clipping inside a label is not applied");
            }
        }
        "float" => {
            if v != "none" {
                notes.add("floats in labels are not supported; laid out in flow");
            }
        }
        "position" => {
            if !matches!(v, "static" | "relative") {
                notes.add(format!(
                    "position: {v} in a label is not supported; laid out in flow"
                ));
            }
        }
        "transform" | "opacity" | "filter" | "text-shadow" | "box-shadow" | "border-radius"
        | "writing-mode" | "direction" | "column-count" | "columns"
            if !matches!(
                v,
                "none" | "1" | "normal" | "ltr" | "horizontal-tb" | "0" | "0px" | "auto"
            ) =>
        {
            notes.add(format!("CSS {name} in a label is not rendered"));
        }
        _ => {}
    }
}

fn side_index(name: &str) -> usize {
    if name.contains("-top-") {
        TOP
    } else if name.contains("-right-") {
        RIGHT
    } else if name.contains("-bottom-") {
        BOTTOM
    } else {
        LEFT
    }
}

/// Computes the style of `el` from its parent's.
pub(crate) fn compute(
    el: &Element,
    parent: &Style,
    cx: Context,
    fonts: &Fonts,
    notes: &mut Notes,
) -> Style {
    let mut style = parent.inherit(Display::Inline);
    // Decorations do not reach into atomic inline boxes; that is settled once the
    // display is known, below.
    apply_defaults(&mut style, el, parent, cx, notes);
    apply_attributes(&mut style, el, parent, notes);
    if let Some(inline) = el.attr("style") {
        // font-size first: em lengths in the same declaration list depend on it.
        let declarations = css::declarations(inline);
        for (name, value) in declarations
            .iter()
            .filter(|(n, _)| n == "font-size" || n == "font")
        {
            apply_declaration(&mut style, parent, name, value, fonts, notes);
        }
        if (style.font_size - parent.font_size).abs() > 0.0 {
            rescale_em_defaults(&mut style, el, parent);
        }
        for (name, value) in declarations
            .iter()
            .filter(|(n, _)| n != "font-size" && n != "font")
        {
            apply_declaration(&mut style, parent, name, value, fonts, notes);
        }
    }
    if matches!(style.display, Display::InlineBlock | Display::InlineTable) {
        // Atomic inlines do not take their ancestors' decorations.
        let own = style.decorations.split_off(parent.decorations.len());
        style.decorations = own;
    }
    if matches!(el.tag.as_str(), "table" | "td" | "th") {
        // Table borders in the text colour shade like a stated colour (measured);
        // settle the colour here so that painting treats it as one.
        let color = style.color;
        for b in &mut style.border {
            if b.color.is_none() && matches!(b.style, BorderStyle::Inset | BorderStyle::Outset) {
                b.color = Some(color);
            }
        }
    }
    // The decorating box's font is the element's final font.
    let font = style.font();
    let own_color = style.color;
    let inherited = parent.decorations.len().min(style.decorations.len());
    let inherited = if matches!(style.display, Display::InlineBlock | Display::InlineTable) {
        0
    } else {
        inherited
    };
    for deco in &mut style.decorations[inherited..] {
        deco.font = font;
        let _ = own_color;
    }
    style
}

/// Default margins in `em` follow the element's own font size; recompute them when
/// an inline `font-size` changed it after the defaults were applied.
fn rescale_em_defaults(style: &mut Style, el: &Element, parent: &Style) {
    let default_scale = match el.tag.as_str() {
        "h1" => 2.0,
        "h2" => 1.5,
        "h3" => 1.17,
        "h5" => 0.83,
        "h6" => 0.67,
        "sub" | "sup" | "small" => 1.0 / 1.2,
        "big" => 1.2,
        _ => 1.0,
    };
    let old = parent.font_size * default_scale;
    if old <= 0.0 {
        return;
    }
    let factor = style.font_size / old;
    let em_margins = matches!(
        el.tag.as_str(),
        "p" | "dl"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "figure"
            | "pre"
            | "ul"
            | "ol"
            | "menu"
            | "dir"
            | "hr"
            | "xmp"
            | "listing"
            | "plaintext"
    );
    if em_margins {
        for index in [TOP, BOTTOM] {
            if let Size::Px(px) = style.margin[index] {
                style.margin[index] = Size::Px(px * factor);
            }
        }
    }
}
