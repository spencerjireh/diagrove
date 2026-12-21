//! Box tree construction and block layout for label markup.
//!
//! The model is CSS 2 block and inline formatting as Chromium implements it, limited
//! to what labels contain: normal flow only, no floats and no positioning. Lengths
//! are kept on Chromium's layout unit grid (1/64 pixel) at the points where it
//! snaps them, because label positions depend on that rounding.

use std::collections::HashMap;
use std::rc::Rc;

use crate::font::{FontRef, Fonts, ShapedGlyph};
use crate::html::{Element, Node};
use crate::style::{
    self, lu_floor, Context, Display, ListStyle, Notes, Size, Style, TextTransform, BOTTOM, LEFT,
    RIGHT, TOP,
};
use crate::table;

pub(crate) struct LBox {
    pub style: Rc<Style>,
    pub kind: Kind,
    pub marker: Option<Marker>,
    /// Column and row span, for table cells.
    pub span: (usize, usize),
}

pub(crate) enum Kind {
    Block(Vec<LBox>),
    Inline(Inlines),
    Table(Box<table::TableBox>),
    Image(Image),
}

#[derive(Clone, Debug)]
pub(crate) struct Image {
    /// Natural size, when the source is embedded and its header could be read.
    pub natural: Option<(f64, f64)>,
}

#[derive(Clone, Debug)]
pub(crate) enum Marker {
    Symbol(ListStyle),
    Text(String),
}

pub(crate) struct Inlines {
    pub items: Vec<Item>,
    /// Styles of the inline boxes; index 0 is the containing block's.
    pub styles: Vec<Rc<Style>>,
}

pub(crate) enum Item {
    Text {
        text: String,
        style: usize,
    },
    /// Start of an inline box. `edge` is false where a box continues after a block
    /// that split it.
    Open {
        style: usize,
        edge: bool,
    },
    Close {
        style: usize,
        edge: bool,
    },
    Break,
    Atomic {
        lbox: Box<LBox>,
        style: usize,
    },
}

// ---------------------------------------------------------------------------
// Fragments: the result of layout.
// ---------------------------------------------------------------------------

pub(crate) struct BoxFrag {
    /// Border box, relative to the border-box origin of the containing fragment.
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub style: Rc<Style>,
    pub content: Content,
    pub marker: Option<MarkerFrag>,
    /// Anonymous boxes paint no background or border.
    pub anonymous: bool,
    /// Per-side border widths as painted (tables with collapsed borders differ
    /// from the style).
    pub border: [f64; 4],
}

pub(crate) enum Content {
    Empty,
    Blocks(Vec<BoxFrag>),
    Lines(Vec<LineFrag>),
    Image,
    /// A table grid: its cells, then collapsed border rules painted over them.
    Table(Vec<BoxFrag>, Vec<(diagrove_geom::Rect, crate::css::Rgba)>),
}

pub(crate) struct LineFrag {
    pub items: Vec<LineItem>,
}

pub(crate) enum LineItem {
    Text(TextFrag),
    Box(InlineBoxFrag),
    Atomic(BoxFrag),
}

pub(crate) struct TextFrag {
    /// Left edge and baseline, relative to the containing fragment's border box.
    pub x: f64,
    pub baseline: f64,
    pub width: f64,
    pub font: FontRef,
    pub style: Rc<Style>,
    pub glyphs: Rc<Shaped>,
    pub text: String,
}

pub(crate) struct InlineBoxFrag {
    pub x0: f64,
    pub x1: f64,
    pub top: f64,
    pub bottom: f64,
    pub style: Rc<Style>,
    pub left_edge: bool,
    pub right_edge: bool,
}

pub(crate) struct MarkerFrag {
    pub marker: Marker,
    /// Baseline of the line the marker sits on, relative to the list item's border
    /// box, and the left edge of that line's containing block content box.
    pub baseline: f64,
    pub x: f64,
}

pub(crate) struct Shaped {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f64,
}

/// Collapsing margins: the largest positive and the most negative adjoining margin.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Margins {
    pos: f64,
    neg: f64,
}

impl Margins {
    pub(crate) fn of(v: f64) -> Self {
        let mut m = Self::default();
        m.add(v);
        m
    }
    fn add(&mut self, v: f64) {
        if v >= 0.0 {
            self.pos = self.pos.max(v);
        } else {
            self.neg = self.neg.min(v);
        }
    }
    fn merge(&mut self, other: Margins) {
        self.pos = self.pos.max(other.pos);
        self.neg = self.neg.min(other.neg);
    }
    pub fn value(&self) -> f64 {
        self.pos + self.neg
    }
}

pub(crate) struct Laid {
    pub frag: BoxFrag,
    pub margin_top: Margins,
    pub margin_bottom: Margins,
    /// The box is empty and its top and bottom margins collapse through it.
    pub through: bool,
    /// Baselines of the first and last line, from the border-box top.
    pub first_baseline: Option<f64>,
    pub last_baseline: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Avail {
    Definite(f64),
    MinContent,
    MaxContent,
}

#[derive(Hash, PartialEq, Eq)]
struct ShapeKey {
    face: usize,
    size: u64,
    spacing: (u64, u64),
    text: String,
}

pub(crate) struct Engine<'a> {
    pub fonts: &'a Fonts,
    pub notes: Notes,
    shapes: HashMap<ShapeKey, Rc<Shaped>>,
    intrinsic: HashMap<*const LBox, (f64, f64)>,
    /// Total text bytes shaped so far, to bound work on adversarial input.
    pub budget: usize,
    /// The definite height of the label's root box, when the overflow mode gives
    /// it one; percentage heights of its children resolve against it.
    pub root_height: Option<f64>,
}

/// Elements nested deeper than this are laid out as empty boxes.
const MAX_BOX_DEPTH: usize = 200;

impl<'a> Engine<'a> {
    pub fn new(fonts: &'a Fonts) -> Self {
        Self {
            fonts,
            notes: Notes::default(),
            shapes: HashMap::new(),
            intrinsic: HashMap::new(),
            budget: 0,
            root_height: None,
        }
    }

    /// Shapes `text` in the font of `style`, with its letter and word spacing.
    pub fn shape(&mut self, style: &Style, text: &str) -> Rc<Shaped> {
        let font = style.font();
        let key = ShapeKey {
            face: font.face,
            size: font.size.to_bits(),
            spacing: (style.letter_spacing.to_bits(), style.word_spacing.to_bits()),
            text: text.to_owned(),
        };
        if let Some(found) = self.shapes.get(&key) {
            return Rc::clone(found);
        }
        self.budget += text.len();
        let mut glyphs = self.fonts.shape(font, text);
        if glyphs.iter().any(|g| g.id == 0) {
            let missing = glyphs
                .iter()
                .filter(|g| g.id == 0)
                .filter_map(|g| text[g.cluster.min(text.len())..].chars().next())
                .find(|c| !c.is_control());
            if let Some(c) = missing {
                self.notes.add(format!(
                    "no bundled font has a glyph for U+{:04X}; drawn as a missing-glyph box",
                    c as u32
                ));
            }
        }
        if style.letter_spacing != 0.0 || style.word_spacing != 0.0 {
            let bytes = text.as_bytes();
            for i in 0..glyphs.len() {
                // Spacing follows the last glyph of each cluster.
                let last_of_cluster = glyphs
                    .get(i + 1)
                    .is_none_or(|next| next.cluster != glyphs[i].cluster);
                if !last_of_cluster {
                    continue;
                }
                glyphs[i].advance += style.letter_spacing;
                if bytes.get(glyphs[i].cluster) == Some(&b' ') {
                    glyphs[i].advance += style.word_spacing;
                }
            }
        }
        let width = glyphs.iter().map(|g| g.advance).sum();
        let shaped = Rc::new(Shaped { glyphs, width });
        self.shapes.insert(key, Rc::clone(&shaped));
        shaped
    }

    // -----------------------------------------------------------------------
    // Box tree
    // -----------------------------------------------------------------------

    /// Builds the box for the label content: `nodes` inside a container of `style`.
    pub fn build_root(&mut self, style: Style, nodes: &[Node]) -> LBox {
        let style = Rc::new(style);
        let kind = self.build_container(
            &style,
            nodes,
            Context::default(),
            &mut ListCounter::default(),
            0,
        );
        LBox {
            style,
            kind,
            marker: None,
            span: (1, 1),
        }
    }

    pub(crate) fn build_container(
        &mut self,
        style: &Rc<Style>,
        nodes: &[Node],
        cx: Context,
        counter: &mut ListCounter,
        depth: usize,
    ) -> Kind {
        let mut flows = Vec::new();
        let mut styles = vec![Rc::clone(style)];
        self.collect(nodes, 0, cx, counter, depth, &mut flows, &mut styles);
        group_flows(flows, styles, style)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect(
        &mut self,
        nodes: &[Node],
        parent: usize,
        cx: Context,
        counter: &mut ListCounter,
        depth: usize,
        flows: &mut Vec<Flow>,
        styles: &mut Vec<Rc<Style>>,
    ) {
        for node in nodes {
            let el = match node {
                Node::Text(text) => {
                    flows.push(Flow::Item(Item::Text {
                        text: text.clone(),
                        style: parent,
                    }));
                    continue;
                }
                Node::Element(el) => el,
            };
            if depth >= MAX_BOX_DEPTH {
                self.notes
                    .add("label markup is nested too deeply; inner content was dropped");
                continue;
            }
            let parent_style = Rc::clone(&styles[parent]);
            let computed = style::compute(el, &parent_style, cx, self.fonts, &mut self.notes);
            let mut display = computed.display;
            if el.tag == "br" {
                if display != Display::None {
                    styles.push(Rc::new(computed));
                    flows.push(Flow::Item(Item::Break));
                }
                continue;
            }
            if el.tag == "wbr" {
                flows.push(Flow::Item(Item::Text {
                    text: "\u{200b}".to_owned(),
                    style: parent,
                }));
                continue;
            }
            // Table parts outside a table are approximated by plain boxes.
            match display {
                Display::RowGroup | Display::Row | Display::Caption => {
                    self.notes
                        .add("table parts outside a table are laid out as blocks");
                    display = Display::Block;
                }
                Display::Cell => {
                    self.notes
                        .add("table cells outside a table are laid out as inline blocks");
                    display = Display::InlineBlock;
                }
                _ => {}
            }
            match display {
                Display::None => {}
                Display::Inline => {
                    styles.push(Rc::new(computed));
                    let index = styles.len() - 1;
                    flows.push(Flow::Item(Item::Open {
                        style: index,
                        edge: true,
                    }));
                    self.collect(&el.children, index, cx, counter, depth + 1, flows, styles);
                    flows.push(Flow::Item(Item::Close {
                        style: index,
                        edge: true,
                    }));
                }
                Display::InlineBlock | Display::InlineTable => {
                    let mut computed = computed;
                    computed.display = display;
                    let lbox = self.build_box(el, computed, cx, counter, depth + 1);
                    flows.push(Flow::Item(Item::Atomic {
                        lbox: Box::new(lbox),
                        style: parent,
                    }));
                }
                _ => {
                    let mut computed = computed;
                    computed.display = display;
                    let lbox = self.build_box(el, computed, cx, counter, depth + 1);
                    flows.push(Flow::Block(lbox));
                }
            }
        }
    }

    pub(crate) fn build_box(
        &mut self,
        el: &Element,
        computed: Style,
        cx: Context,
        counter: &mut ListCounter,
        depth: usize,
    ) -> LBox {
        let style = Rc::new(computed);
        let mut marker = None;
        if style.display == Display::ListItem {
            if let Some(value) = el.attr("value").and_then(|v| v.trim().parse::<i64>().ok()) {
                counter.next = value;
            }
            marker = marker_for(style.list_style, counter.next);
            counter.next += counter.step;
        }
        if el.tag == "img" {
            return LBox {
                kind: Kind::Image(self.image(el)),
                style,
                marker: None,
                span: (1, 1),
            };
        }
        if matches!(style.display, Display::Table | Display::InlineTable) {
            let table = table::build(self, el, &style, cx, depth);
            return LBox {
                kind: Kind::Table(Box::new(table)),
                style,
                marker,
                span: (1, 1),
            };
        }
        let is_list = matches!(el.tag.as_str(), "ul" | "ol" | "menu" | "dir");
        let child_cx = Context {
            list_depth: cx.list_depth + u32::from(is_list),
            ..cx
        };
        let mut own_counter = ListCounter::default();
        if is_list {
            if let Some(start) = el.attr("start").and_then(|v| v.trim().parse::<i64>().ok()) {
                own_counter.next = start;
            }
            if el.attr("reversed").is_some() {
                let items = el
                    .children
                    .iter()
                    .filter(|n| matches!(n, Node::Element(e) if e.tag == "li"))
                    .count() as i64;
                if el.attr("start").is_none() {
                    own_counter.next = items;
                }
                own_counter.step = -1;
            }
        }
        // A list starts its own numbering; any other box passes its parent's on, so
        // that list items wrapped in other elements still count.
        let kind = if is_list || style.display == Display::ListItem {
            self.build_container(&style, &el.children, child_cx, &mut own_counter, depth)
        } else {
            self.build_container(&style, &el.children, child_cx, counter, depth)
        };
        let span = (
            el.attr("colspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .map_or(1, |n| n.clamp(1, 1000)),
            el.attr("rowspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .map_or(1, |n| n.clamp(1, 65534)),
        );
        LBox {
            style,
            kind,
            marker,
            span,
        }
    }

    fn image(&mut self, el: &Element) -> Image {
        let src = el.attr("src").unwrap_or_default();
        let natural = crate::rich::data_uri_size(src);
        if src.trim_start().starts_with("data:") {
            self.notes
                .add("images in labels are drawn as a placeholder box of their size");
        } else {
            self.notes.add(
                "external images in labels are not fetched; drawn as a placeholder box of the stated size",
            );
        }
        Image { natural }
    }

    // -----------------------------------------------------------------------
    // Sizing
    // -----------------------------------------------------------------------

    /// Horizontal border and padding of `style`: (left, right).
    pub(crate) fn inline_extras(style: &Style, cb_width: Option<f64>) -> (f64, f64) {
        (
            style.border[LEFT].used() + style.padding[LEFT].or_zero(cb_width).max(0.0),
            style.border[RIGHT].used() + style.padding[RIGHT].or_zero(cb_width).max(0.0),
        )
    }

    fn block_extras(style: &Style, cb_width: Option<f64>) -> (f64, f64) {
        (
            style.border[TOP].used() + style.padding[TOP].or_zero(cb_width).max(0.0),
            style.border[BOTTOM].used() + style.padding[BOTTOM].or_zero(cb_width).max(0.0),
        )
    }

    /// Minimum and maximum content widths of the border box.
    pub(crate) fn intrinsic(&mut self, b: &LBox) -> (f64, f64) {
        let key = b as *const LBox;
        if let Some(found) = self.intrinsic.get(&key) {
            return *found;
        }
        let style = &b.style;
        let (left, right) = Self::inline_extras(style, None);
        let extras = left + right;
        let result = if let Kind::Table(t) = &b.kind {
            table::intrinsic(self, t, style)
        } else {
            let (mut min, mut max) = match &b.kind {
                Kind::Block(children) => {
                    let mut min: f64 = 0.0;
                    let mut max: f64 = 0.0;
                    for child in children {
                        let (cmin, cmax) = self.intrinsic(child);
                        let margins = child.style.margin[LEFT].or_zero(None)
                            + child.style.margin[RIGHT].or_zero(None);
                        min = min.max(cmin + margins);
                        max = max.max(cmax + margins);
                    }
                    (min, max)
                }
                Kind::Inline(inlines) => {
                    let min = self.layout_inlines(inlines, Avail::MinContent).width;
                    let max = self.layout_inlines(inlines, Avail::MaxContent).width;
                    (min, max)
                }
                Kind::Image(image) => {
                    let (w, _) = image_size(style, image, None);
                    (w, w)
                }
                Kind::Table(_) => unreachable!("handled above"),
            };
            if let Size::Px(w) = style.width {
                if !matches!(b.kind, Kind::Image(_)) {
                    let w = if style.border_box {
                        (w - extras).max(0.0)
                    } else {
                        w
                    };
                    min = w;
                    max = w;
                }
            }
            if let Size::Px(w) = style.min_width {
                let w = if style.border_box {
                    (w - extras).max(0.0)
                } else {
                    w
                };
                min = min.max(w);
                max = max.max(w);
            }
            if let Size::Px(w) = style.max_width {
                let w = if style.border_box {
                    (w - extras).max(0.0)
                } else {
                    w
                };
                min = min.min(w);
                max = max.min(w);
            }
            (min + extras, max + extras)
        };
        self.intrinsic.insert(key, result);
        result
    }

    /// Lays out an atomic inline or other shrink-to-fit box in `avail` pixels.
    pub(crate) fn layout_shrink(&mut self, b: &LBox, avail: Avail) -> Laid {
        let style = Rc::clone(&b.style);
        let cb = match avail {
            Avail::Definite(w) => Some(w),
            _ => None,
        };
        let margins = style.margin[LEFT].or_zero(cb) + style.margin[RIGHT].or_zero(cb);
        if let Kind::Table(t) = &b.kind {
            return table::layout(self, b, t, avail);
        }
        let (left, right) = Self::inline_extras(&style, cb);
        let width = match style.width.resolve(cb) {
            Some(w) if !matches!(b.kind, Kind::Image(_)) => {
                if style.border_box {
                    w.max(left + right)
                } else {
                    w + left + right
                }
            }
            _ => {
                let (min, max) = self.intrinsic(b);
                match avail {
                    Avail::Definite(w) => max.min(min.max(w - margins)),
                    Avail::MinContent => min,
                    Avail::MaxContent => max,
                }
            }
        };
        let width = self.clamp_width(&style, width, cb);
        self.layout_at_width(b, width, cb)
    }

    fn clamp_width(&self, style: &Style, width: f64, cb: Option<f64>) -> f64 {
        let (left, right) = Self::inline_extras(style, cb);
        let outer = |v: f64| {
            if style.border_box {
                v
            } else {
                v + left + right
            }
        };
        let mut width = width;
        if let Some(max) = style.max_width.resolve(cb) {
            width = width.min(outer(max));
        }
        if let Some(min) = style.min_width.resolve(cb) {
            width = width.max(outer(min));
        }
        width.max(left + right)
    }

    /// Lays out a block-level box in a containing block `cb` pixels wide.
    pub(crate) fn layout_block_level(&mut self, b: &LBox, cb: f64) -> Laid {
        if let Kind::Table(t) = &b.kind {
            return table::layout(self, b, t, Avail::Definite(cb));
        }
        let style = Rc::clone(&b.style);
        let (left, right) = Self::inline_extras(&style, Some(cb));
        let ml = style.margin[LEFT].or_zero(Some(cb));
        let mr = style.margin[RIGHT].or_zero(Some(cb));
        let width = match style.width.resolve(Some(cb)) {
            Some(w) => {
                if style.border_box {
                    w.max(left + right)
                } else {
                    w + left + right
                }
            }
            None => (cb - ml - mr).max(left + right),
        };
        let width = self.clamp_width(&style, width, Some(cb));
        let mut laid = self.layout_at_width(b, width, Some(cb));
        laid.frag.x = block_x(&style, width, cb);
        laid
    }

    /// Lays out the content of `b` given its border-box width.
    pub(crate) fn layout_at_width(&mut self, b: &LBox, width: f64, cb: Option<f64>) -> Laid {
        let style = Rc::clone(&b.style);
        let (left, right) = Self::inline_extras(&style, cb);
        let (top, bottom) = Self::block_extras(&style, cb);
        let content_width = (width - left - right).max(0.0);
        let mut first_baseline = None;
        let mut last_baseline = None;
        let mut margin_top = Margins::of(style.margin[TOP].or_zero(cb));
        let mut margin_bottom = Margins::of(style.margin[BOTTOM].or_zero(cb));
        let mut through = false;
        // Boxes that establish a formatting context keep their children's margins.
        let is_root =
            !matches!(style.display, Display::Block | Display::ListItem) || style.overflow_hidden;
        let specified_height = style.height.resolve(None).map(|h| {
            if style.border_box {
                (h - top - bottom).max(0.0)
            } else {
                h
            }
        });

        let (content, mut content_height) = match &b.kind {
            Kind::Image(image) => {
                let (w, h) = image_size(&style, image, cb);
                let _ = w;
                (Content::Image, h)
            }
            Kind::Inline(inlines) => {
                let mut result = self.layout_inlines(inlines, Avail::Definite(content_width));
                if result.lines.is_empty() && b.marker.is_some() {
                    // An empty list item still has a line for its marker.
                    result = self.strut_line(&style);
                }
                first_baseline = result.first_baseline.map(|v| v + top);
                last_baseline = result.last_baseline.map(|v| v + top);
                for line in &mut result.lines {
                    offset_line(line, left, top);
                }
                through = result.lines.is_empty();
                (Content::Lines(result.lines), result.height)
            }
            Kind::Block(children) => {
                let collapse_top = !is_root && top == 0.0;
                let collapse_bottom = !is_root && bottom == 0.0 && specified_height.is_none();
                let mut frags = Vec::with_capacity(children.len());
                let mut y = 0.0;
                let mut pending = Margins::default();
                let mut at_top = true;
                for child in children {
                    let mut laid = self.layout_block_level(child, content_width);
                    if laid.through {
                        pending.merge(laid.margin_top);
                        pending.merge(laid.margin_bottom);
                        laid.frag.x += left;
                        laid.frag.y = top
                            + y
                            + if at_top && collapse_top {
                                0.0
                            } else {
                                pending.value()
                            };
                        frags.push(laid.frag);
                        continue;
                    }
                    pending.merge(laid.margin_top);
                    if at_top && collapse_top {
                        margin_top.merge(pending);
                    } else {
                        y += pending.value();
                    }
                    at_top = false;
                    laid.frag.x += left;
                    laid.frag.y = top + y;
                    if first_baseline.is_none() {
                        first_baseline = laid.first_baseline.map(|v| v + top + y);
                    }
                    if laid.last_baseline.is_some() {
                        last_baseline = laid.last_baseline.map(|v| v + top + y);
                    }
                    y += laid.frag.h;
                    pending = laid.margin_bottom;
                    frags.push(laid.frag);
                }
                if at_top {
                    // No child has any height: the margins met with nothing between.
                    if collapse_top && collapse_bottom {
                        through = true;
                        margin_top.merge(pending);
                    } else if collapse_top {
                        margin_top.merge(pending);
                    } else {
                        y += pending.value();
                    }
                } else if collapse_bottom {
                    margin_bottom.merge(pending);
                } else {
                    y += pending.value();
                }
                (Content::Blocks(frags), y.max(0.0))
            }
            Kind::Table(_) => unreachable!("tables are laid out by the table module"),
        };

        if let Some(h) = specified_height {
            content_height = h;
            through = false;
        }
        if let Some(max) = style.max_height.resolve(None) {
            content_height = content_height.min(if style.border_box {
                (max - top - bottom).max(0.0)
            } else {
                max
            });
        }
        if let Some(min) = style.min_height.resolve(None) {
            let min = if style.border_box {
                (min - top - bottom).max(0.0)
            } else {
                min
            };
            if min > 0.0 {
                through = false;
            }
            content_height = content_height.max(min);
        }
        if top + bottom > 0.0 || is_root {
            through = false;
        }
        if through {
            margin_top.merge(margin_bottom);
            margin_bottom = margin_top;
        }
        let width = if let Kind::Image(image) = &b.kind {
            image_size(&style, image, cb).0 + left + right
        } else {
            width
        };
        let height = top + content_height + bottom;
        let marker = b.marker.as_ref().map(|marker| MarkerFrag {
            marker: marker.clone(),
            baseline: first_baseline.unwrap_or(top),
            x: left,
        });
        Laid {
            frag: BoxFrag {
                x: 0.0,
                y: 0.0,
                w: width,
                h: height,
                border: [
                    style.border[TOP].used(),
                    style.border[RIGHT].used(),
                    style.border[BOTTOM].used(),
                    style.border[LEFT].used(),
                ],
                style,
                content,
                marker,
                anonymous: false,
            },
            margin_top,
            margin_bottom,
            through,
            first_baseline,
            last_baseline,
        }
    }
}

/// The horizontal offset of a block of border-box width `width` in a containing
/// block `cb` wide: its left margin, or centred or right-aligned by auto margins.
pub(crate) fn block_x(style: &Style, width: f64, cb: f64) -> f64 {
    let ml = style.margin[LEFT];
    let mr = style.margin[RIGHT];
    let free = cb - width - ml.or_zero(Some(cb)) - mr.or_zero(Some(cb));
    match (ml, mr) {
        (Size::Auto, Size::Auto) => lu_floor(free.max(0.0) / 2.0),
        (Size::Auto, _) => free.max(0.0),
        _ => ml.or_zero(Some(cb)),
    }
}

/// The used content-box size of an image.
pub(crate) fn image_size(style: &Style, image: &Image, cb: Option<f64>) -> (f64, f64) {
    let w = style.width.resolve(cb);
    let h = style.height.resolve(None);
    match (w, h, image.natural) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((nw, nh))) if nw > 0.0 => (w, w * nh / nw),
        (None, Some(h), Some((nw, nh))) if nh > 0.0 => (h * nw / nh, h),
        (Some(w), None, _) => (w, w),
        (None, Some(h), _) => (h, h),
        (None, None, Some(natural)) => natural,
        // A broken image with no size: Chromium's 16 by 16 placeholder icon box.
        (None, None, None) => (16.0, 16.0),
    }
}

fn offset_line(line: &mut LineFrag, dx: f64, dy: f64) {
    for item in &mut line.items {
        match item {
            LineItem::Text(t) => {
                t.x += dx;
                t.baseline += dy;
            }
            LineItem::Box(b) => {
                b.x0 += dx;
                b.x1 += dx;
                b.top += dy;
                b.bottom += dy;
            }
            LineItem::Atomic(a) => {
                a.x += dx;
                a.y += dy;
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ListCounter {
    pub next: i64,
    pub step: i64,
}

impl Default for ListCounter {
    fn default() -> Self {
        Self { next: 1, step: 1 }
    }
}

fn marker_for(list_style: ListStyle, ordinal: i64) -> Option<Marker> {
    Some(match list_style {
        ListStyle::None => return None,
        ListStyle::Disc | ListStyle::Circle | ListStyle::Square => Marker::Symbol(list_style),
        ListStyle::Decimal => Marker::Text(format!("{ordinal}. ")),
        ListStyle::LowerAlpha => Marker::Text(format!("{}. ", alpha(ordinal, b'a'))),
        ListStyle::UpperAlpha => Marker::Text(format!("{}. ", alpha(ordinal, b'A'))),
        ListStyle::LowerRoman => Marker::Text(format!("{}. ", roman(ordinal).to_lowercase())),
        ListStyle::UpperRoman => Marker::Text(format!("{}. ", roman(ordinal))),
    })
}

fn alpha(n: i64, base: u8) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut n = n;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(base + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn roman(n: i64) -> String {
    if !(1..=3999).contains(&n) {
        return n.to_string();
    }
    const TABLE: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut n = n;
    let mut out = String::new();
    for (value, digits) in TABLE {
        while n >= value {
            out.push_str(digits);
            n -= value;
        }
    }
    out
}

enum Flow {
    Item(Item),
    Block(LBox),
}

/// Turns the flat child list of a block container into its content: inline items
/// when there is no block-level child, otherwise blocks, with runs of inline content
/// wrapped in anonymous blocks. Inline boxes that a block splits are closed before it
/// and reopened after it.
fn group_flows(flows: Vec<Flow>, styles: Vec<Rc<Style>>, container: &Rc<Style>) -> Kind {
    let has_block = flows.iter().any(|f| matches!(f, Flow::Block(_)));
    if !has_block {
        let mut items: Vec<Item> = flows
            .into_iter()
            .map(|f| match f {
                Flow::Item(item) => item,
                Flow::Block(_) => unreachable!("no block flows"),
            })
            .collect();
        collapse_whitespace(&mut items, &styles);
        return Kind::Inline(Inlines { items, styles });
    }
    let anonymous_style = Rc::new(container.inherit(Display::Block));
    let mut anon_styles = styles.clone();
    anon_styles[0] = Rc::clone(&anonymous_style);
    let mut blocks = Vec::new();
    let mut run: Vec<Item> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let flush = |run: &mut Vec<Item>, open: &[usize], blocks: &mut Vec<LBox>| {
        if run.is_empty() {
            return;
        }
        let mut items = std::mem::take(run);
        for &style in open.iter().rev() {
            items.push(Item::Close { style, edge: false });
        }
        collapse_whitespace(&mut items, &anon_styles);
        let blank = items.iter().all(|item| match item {
            Item::Text { text, style } => {
                anon_styles[*style].white_space.collapses_spaces() && text.chars().all(|c| c == ' ')
            }
            Item::Open { .. } | Item::Close { .. } => true,
            Item::Break | Item::Atomic { .. } => false,
        });
        if blank {
            return;
        }
        blocks.push(LBox {
            style: Rc::clone(&anonymous_style),
            kind: Kind::Inline(Inlines {
                items,
                styles: anon_styles.clone(),
            }),
            marker: None,
            span: (1, 1),
        });
    };
    for flow in flows {
        match flow {
            Flow::Item(item) => {
                match &item {
                    Item::Open { style, .. } => open.push(*style),
                    Item::Close { .. } => {
                        open.pop();
                    }
                    _ => {}
                }
                run.push(item);
            }
            Flow::Block(lbox) => {
                flush(&mut run, &open, &mut blocks);
                blocks.push(lbox);
                for &style in &open {
                    run.push(Item::Open { style, edge: false });
                }
            }
        }
    }
    // The trailing run closes its own boxes.
    flush(&mut run, &[], &mut blocks);
    Kind::Block(blocks)
}

/// White space processing that does not depend on line breaks: runs of collapsible
/// white space become one space, also across inline box boundaries, and text is
/// transformed. Spaces at line starts and ends are removed during line layout.
fn collapse_whitespace(items: &mut Vec<Item>, styles: &[Rc<Style>]) {
    let mut prev_space = false;
    for item in items.iter_mut() {
        match item {
            Item::Text { text, style } => {
                let st = &styles[*style];
                let ws = st.white_space;
                let mut out = String::with_capacity(text.len());
                if ws.collapses_spaces() {
                    for c in text.chars() {
                        let newline = c == '\n';
                        if newline && ws.keeps_newlines() {
                            // Spaces around a preserved newline go away.
                            while out.ends_with(' ') {
                                out.pop();
                            }
                            out.push('\n');
                            prev_space = true;
                        } else if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                            if !prev_space {
                                out.push(' ');
                            }
                            prev_space = true;
                        } else {
                            out.push(c);
                            prev_space = false;
                        }
                    }
                } else {
                    let mut column = 0usize;
                    for c in text.chars() {
                        match c {
                            '\r' => {}
                            '\t' => {
                                let stop = 8 - column % 8;
                                out.extend(std::iter::repeat_n(' ', stop));
                                column += stop;
                            }
                            '\n' => {
                                out.push('\n');
                                column = 0;
                            }
                            _ => {
                                out.push(c);
                                column += 1;
                            }
                        }
                    }
                    prev_space = false;
                }
                *text = match st.text_transform {
                    TextTransform::None => out,
                    TextTransform::Upper => out.to_uppercase(),
                    TextTransform::Lower => out.to_lowercase(),
                    TextTransform::Capitalize => capitalize(&out),
                };
            }
            Item::Atomic { .. } => prev_space = false,
            Item::Break => prev_space = true,
            Item::Open { .. } | Item::Close { .. } => {}
        }
    }
    items.retain(|item| !matches!(item, Item::Text { text, .. } if text.is_empty()));
}

fn capitalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            start = false;
        } else {
            out.push(c);
            if !c.is_alphanumeric() && c != '\'' {
                start = true;
            }
        }
    }
    out
}
