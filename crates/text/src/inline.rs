//! Inline formatting: line breaking and line boxes.
//!
//! Follows Chromium's LayoutNG where its choices are visible in the output:
//!
//! - Each run of text between inline box boundaries is shaped on its own (no kerning
//!   across a tag) and its width is rounded up to the layout unit.
//! - The part of a run on a line is shaped again as that substring, without the
//!   space the line ends in.
//! - Font ascent and descent are whole pixels; the half-leading above the text is
//!   rounded down to a whole pixel and the rest goes below.
//! - Every inline box that is open on a line contributes its strut, even when empty,
//!   but a line with no content at all has no height.

use std::rc::Rc;

use crate::layout::{
    Avail, BoxFrag, Engine, InlineBoxFrag, Inlines, Item, Kind, LBox, LineFrag, LineItem, TextFrag,
};
use crate::linebreak;
use crate::style::{
    lu_ceil, lu_floor, lu_round, Display, Style, TextAlign, VAlign, BOTTOM, LEFT, RIGHT, TOP,
};

pub(crate) struct InlineResult {
    pub lines: Vec<LineFrag>,
    /// Width of the widest line.
    pub width: f64,
    pub height: f64,
    pub first_baseline: Option<f64>,
    pub last_baseline: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Cursor {
    item: usize,
    off: usize,
}

struct Prep {
    /// Start offset of each item in the concatenated text.
    starts: Vec<usize>,
    /// Whether a break is allowed before each byte offset of the concatenated text.
    opp: Vec<bool>,
}

const EPS: f64 = 1e-6;

enum SegKind {
    Text { item: usize, from: usize, to: usize },
    Open { style: usize, edge: bool },
    Close { style: usize, edge: bool },
    Atomic { item: usize },
    Break,
}

struct Seg {
    kind: SegKind,
    x: f64,
    w: f64,
}

/// Ascent and descent of a box's own text, and the same with half-leading added.
#[derive(Clone, Copy)]
struct BoxMetrics {
    ascent: f64,
    descent: f64,
    line_ascent: f64,
    line_descent: f64,
}

struct OpenBox {
    style: usize,
    /// Baseline offset below the baseline of the alignment context.
    shift: f64,
    ctx: usize,
    x0: f64,
    left_edge: bool,
    metrics: BoxMetrics,
}

#[derive(Clone, Copy, PartialEq)]
enum CtxAlign {
    Root,
    Top,
    Bottom,
}

/// A subtree that is aligned to the line as a unit (`vertical-align: top | bottom`).
struct Ctx {
    ascent: f64,
    descent: f64,
    align: CtxAlign,
}

fn trim_end_spaces(text: &str) -> &str {
    text.trim_end_matches(' ')
}

impl Engine<'_> {
    fn box_metrics(&self, style: &Style) -> BoxMetrics {
        let m = self.fonts.metrics(style.font());
        let line_height = style.line_height_px(self.fonts);
        let half = ((line_height - (m.ascent + m.descent)) / 2.0).floor();
        let line_ascent = m.ascent + half;
        BoxMetrics {
            ascent: m.ascent,
            descent: m.descent,
            line_ascent,
            line_descent: line_height - line_ascent,
        }
    }

    fn text_width(&mut self, style: &Style, text: &str) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        lu_ceil(self.shape(style, text).width)
    }

    fn atomic_outer_width(&mut self, lbox: &LBox, avail: Avail) -> f64 {
        let cb = match avail {
            Avail::Definite(w) => Some(w),
            _ => None,
        };
        let style = &lbox.style;
        let margins = style.margin[LEFT].or_zero(cb) + style.margin[RIGHT].or_zero(cb);
        let (min, max) = self.intrinsic(lbox);
        let width = match (&lbox.kind, style.width.resolve(cb)) {
            (Kind::Image(_), _) | (_, None) => match avail {
                Avail::Definite(w) => max.min(min.max(w - margins)),
                Avail::MinContent => min,
                Avail::MaxContent => max,
            },
            (Kind::Table(_), Some(w)) => w.max(min),
            (_, Some(w)) => {
                let (l, r) = Self::inline_extras(style, cb);
                if style.border_box {
                    w.max(l + r)
                } else {
                    w + l + r
                }
            }
        };
        width + margins
    }

    fn prepare(inl: &Inlines) -> Prep {
        let mut all = String::new();
        let mut starts = Vec::with_capacity(inl.items.len());
        for item in &inl.items {
            starts.push(all.len());
            match item {
                Item::Text { text, .. } => all.push_str(text),
                Item::Atomic { .. } => all.push('\u{fffc}'),
                Item::Break => all.push('\n'),
                Item::Open { .. } | Item::Close { .. } => {}
            }
        }
        let opp = linebreak::opportunities(&all);
        Prep { starts, opp }
    }

    /// The cursor for a break in front of content item `j`: inline boxes that close
    /// just before it stay on the line that ends, those that open go to the next.
    fn boundary(inl: &Inlines, j: usize) -> Cursor {
        let mut k = j;
        let mut first_open = j;
        while k > 0 {
            match inl.items[k - 1] {
                Item::Open { .. } => first_open = k - 1,
                Item::Close { .. } => {}
                _ => break,
            }
            k -= 1;
        }
        Cursor {
            item: first_open,
            off: 0,
        }
    }

    /// Finds where the line starting at `start` ends.
    fn find_break(&mut self, inl: &Inlines, prep: &Prep, start: Cursor, avail: Avail) -> Cursor {
        let limit = match avail {
            Avail::Definite(w) => w,
            Avail::MinContent => 0.0,
            Avail::MaxContent => f64::INFINITY,
        };
        let emergency_ok = matches!(avail, Avail::Definite(_));
        let n = inl.items.len();
        let mut x = 0.0;
        let mut has_content = false;
        let mut last_fit: Option<Cursor> = None;
        let mut overflowing = false;
        let mut prev_wraps = false;
        let mut i = start.item;
        while i < n {
            match &inl.items[i] {
                Item::Open { style, edge } => {
                    if *edge {
                        let st = &inl.styles[*style];
                        x += st.margin[LEFT].or_zero(None) + Self::inline_extras(st, None).0;
                    }
                }
                Item::Close { style, edge } => {
                    if *edge {
                        let st = &inl.styles[*style];
                        x += st.margin[RIGHT].or_zero(None) + Self::inline_extras(st, None).1;
                    }
                }
                Item::Break => {
                    return Cursor {
                        item: i + 1,
                        off: 0,
                    }
                }
                Item::Atomic { lbox, style } => {
                    if has_content && prep.opp[prep.starts[i]] && prev_wraps {
                        let at = Self::boundary(inl, i);
                        if overflowing {
                            return at;
                        }
                        last_fit = Some(at);
                    }
                    let w = self.atomic_outer_width(lbox, avail);
                    if !overflowing && x + w > limit + EPS {
                        if let Some(fit) = last_fit {
                            return fit;
                        }
                        overflowing = true;
                    }
                    x += w;
                    has_content = true;
                    prev_wraps = inl.styles[*style].white_space.wraps();
                }
                Item::Text { text, style } => {
                    let st = Rc::clone(&inl.styles[*style]);
                    let ws = st.white_space;
                    let mut from = if i == start.item { start.off } else { 0 };
                    if !has_content && ws.collapses_spaces() {
                        while text[from..].starts_with(' ') {
                            from += 1;
                        }
                    }
                    if from >= text.len() {
                        i += 1;
                        continue;
                    }
                    let newline = if ws.keeps_newlines() {
                        text[from..].find('\n').map(|p| from + p)
                    } else {
                        None
                    };
                    let seg_end = newline.unwrap_or(text.len());
                    let wraps = ws.wraps();
                    if from == 0 && has_content && prep.opp[prep.starts[i]] && prev_wraps {
                        let at = Self::boundary(inl, i);
                        if overflowing {
                            return at;
                        }
                        last_fit = Some(at);
                    }
                    let base = prep.starts[i];
                    // With no width limit (max-content measuring) no break candidate
                    // can overflow, so their widths are never used. Measuring each one
                    // would shape every prefix of the text: quadratic in its length
                    // (EV-22).
                    if wraps && limit.is_finite() {
                        let mut o = from + 1;
                        while o < seg_end {
                            let allowed =
                                text.is_char_boundary(o) && (prep.opp[base + o] || st.break_all);
                            if allowed {
                                let cand = Cursor { item: i, off: o };
                                if overflowing {
                                    return cand;
                                }
                                let w = self.text_width(&st, trim_end_spaces(&text[from..o]));
                                if x + w <= limit + EPS {
                                    last_fit = Some(cand);
                                } else {
                                    if let Some(fit) = last_fit {
                                        return fit;
                                    }
                                    if emergency_ok && st.break_word {
                                        if let Some(at) =
                                            self.emergency(&st, text, from, o, limit - x)
                                        {
                                            return Cursor { item: i, off: at };
                                        }
                                    }
                                    return cand;
                                }
                            }
                            o += 1;
                        }
                    }
                    let chunk = &text[from..seg_end];
                    let w_trim = self.text_width(&st, trim_end_spaces(chunk));
                    if !overflowing && x + w_trim > limit + EPS {
                        if let Some(fit) = last_fit {
                            return fit;
                        }
                        if emergency_ok && st.break_word && wraps {
                            if let Some(at) = self.emergency(&st, text, from, seg_end, limit - x) {
                                return Cursor { item: i, off: at };
                            }
                        }
                        overflowing = true;
                    }
                    if let Some(nl) = newline {
                        return if nl + 1 >= text.len() {
                            Cursor {
                                item: i + 1,
                                off: 0,
                            }
                        } else {
                            Cursor {
                                item: i,
                                off: nl + 1,
                            }
                        };
                    }
                    x += self.text_width(&st, chunk);
                    has_content = true;
                    prev_wraps = wraps;
                }
            }
            i += 1;
        }
        Cursor { item: n, off: 0 }
    }

    /// The last offset in `(from, to)` up to which `text` fits in `room` pixels,
    /// breaking anywhere; at least one character is taken.
    fn emergency(
        &mut self,
        style: &Style,
        text: &str,
        from: usize,
        to: usize,
        room: f64,
    ) -> Option<usize> {
        let shaped = self.shape(style, &text[from..to]);
        let mut best = None;
        let mut x = 0.0;
        let mut glyphs = shaped.glyphs.iter().peekable();
        while let Some(g) = glyphs.next() {
            x += g.advance;
            let end = glyphs.peek().map_or(to - from, |next| next.cluster);
            if end <= g.cluster {
                continue;
            }
            let at = from + end;
            if x <= room + EPS || best.is_none() {
                if at < to && text.is_char_boundary(at) {
                    best = Some(at);
                }
                if x > room + EPS {
                    break;
                }
            } else {
                break;
            }
        }
        best.filter(|at| *at > from)
    }

    /// Collects the segments of the line `[start, end)`, removes the white space at
    /// its ends and places the segments.
    fn line_segments(
        &mut self,
        inl: &Inlines,
        start: Cursor,
        end: Cursor,
        avail: Avail,
    ) -> (Vec<Seg>, bool) {
        let mut segs: Vec<Seg> = Vec::new();
        let mut has_content = false;
        let last = if end.off > 0 { end.item + 1 } else { end.item };
        for i in start.item..last.min(inl.items.len()) {
            let kind = match &inl.items[i] {
                Item::Open { style, edge } => SegKind::Open {
                    style: *style,
                    edge: *edge,
                },
                Item::Close { style, edge } => SegKind::Close {
                    style: *style,
                    edge: *edge,
                },
                Item::Break => {
                    has_content = true;
                    SegKind::Break
                }
                Item::Atomic { .. } => {
                    has_content = true;
                    SegKind::Atomic { item: i }
                }
                Item::Text { text, style } => {
                    let ws = inl.styles[*style].white_space;
                    let mut from = if i == start.item { start.off } else { 0 };
                    let mut to = if i == end.item { end.off } else { text.len() };
                    if !has_content && ws.collapses_spaces() {
                        while from < to && text[from..].starts_with(' ') {
                            from += 1;
                        }
                    }
                    if ws.keeps_newlines() && to > from && text[..to].ends_with('\n') {
                        to -= 1;
                        // A line that a newline ends is a line even when empty.
                        has_content = true;
                    }
                    if from >= to {
                        continue;
                    }
                    has_content = true;
                    SegKind::Text { item: i, from, to }
                }
            };
            segs.push(Seg {
                kind,
                x: 0.0,
                w: 0.0,
            });
        }
        // Spaces the line ends in are removed.
        for seg in segs.iter_mut().rev() {
            match &mut seg.kind {
                SegKind::Text { item, from, to } => {
                    let Item::Text { text, style } = &inl.items[*item] else {
                        unreachable!("text segment of a text item");
                    };
                    let ws = inl.styles[*style].white_space;
                    if ws.collapses_spaces() || ws.wraps() {
                        while *to > *from && text[..*to].ends_with(' ') {
                            *to -= 1;
                        }
                    }
                    if *to > *from {
                        break;
                    }
                }
                SegKind::Atomic { .. } => break,
                _ => {}
            }
        }
        let mut x = 0.0;
        let mut any = false;
        for seg in &mut segs {
            seg.x = x;
            seg.w = match &seg.kind {
                SegKind::Text { item, from, to } => {
                    let Item::Text { text, style } = &inl.items[*item] else {
                        unreachable!("text segment of a text item");
                    };
                    if to > from {
                        any = true;
                    }
                    let st = Rc::clone(&inl.styles[*style]);
                    self.text_width(&st, &text[*from..*to])
                }
                SegKind::Open { style, edge } => {
                    let st = &inl.styles[*style];
                    let w = if *edge {
                        st.margin[LEFT].or_zero(None) + Self::inline_extras(st, None).0
                    } else {
                        0.0
                    };
                    any |= w != 0.0;
                    w
                }
                SegKind::Close { style, edge } => {
                    let st = &inl.styles[*style];
                    let w = if *edge {
                        st.margin[RIGHT].or_zero(None) + Self::inline_extras(st, None).1
                    } else {
                        0.0
                    };
                    any |= w != 0.0;
                    w
                }
                SegKind::Atomic { item } => {
                    let Item::Atomic { lbox, .. } = &inl.items[*item] else {
                        unreachable!("atomic segment of an atomic item");
                    };
                    any = true;
                    self.atomic_outer_width(lbox, avail)
                }
                SegKind::Break => {
                    any = true;
                    0.0
                }
            };
            x += seg.w;
        }
        (segs, has_content && any || has_content)
    }

    fn shift_for(
        &self,
        valign: VAlign,
        parent: &OpenBox,
        parent_style: &Style,
        line_ascent: f64,
        line_descent: f64,
    ) -> Option<f64> {
        Some(match valign {
            VAlign::Baseline => parent.shift,
            VAlign::Sub => parent.shift + lu_floor(parent_style.font_size / 5.0) + 1.0,
            VAlign::Super => parent.shift - (lu_floor(parent_style.font_size / 3.0) + 1.0),
            VAlign::Shift(v) => parent.shift - lu_floor(v),
            VAlign::Middle => {
                let x_height = self.fonts.metrics(parent_style.font()).x_height;
                parent.shift - lu_round(x_height / 2.0)
                    + lu_floor((line_ascent - line_descent) / 2.0)
            }
            VAlign::TextTop => parent.shift - parent.metrics.ascent + line_ascent,
            VAlign::TextBottom => parent.shift + parent.metrics.descent - line_descent,
            VAlign::Top | VAlign::Bottom => return None,
        })
    }

    pub(crate) fn strut_line(&mut self, style: &Style) -> InlineResult {
        let m = self.box_metrics(style);
        InlineResult {
            lines: vec![LineFrag { items: Vec::new() }],
            width: 0.0,
            height: m.line_ascent + m.line_descent,
            first_baseline: Some(m.line_ascent),
            last_baseline: Some(m.line_ascent),
        }
    }

    pub(crate) fn layout_inlines(&mut self, inl: &Inlines, avail: Avail) -> InlineResult {
        let prep = Self::prepare(inl);
        let measure = !matches!(avail, Avail::Definite(_));
        let root_style = Rc::clone(&inl.styles[0]);
        let root_metrics = self.box_metrics(&root_style);
        let mut result = InlineResult {
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
            first_baseline: None,
            last_baseline: None,
        };
        let n = inl.items.len();
        let mut cur = Cursor { item: 0, off: 0 };
        // Inline boxes open at the start of the line.
        let mut open: Vec<usize> = Vec::new();
        let full_avail = avail;
        let mut first_line = true;
        while cur.item < n {
            // The first line starts after the text indent and has that much less room.
            let indent = if first_line {
                root_style.text_indent.or_zero(match full_avail {
                    Avail::Definite(w) => Some(w),
                    _ => None,
                })
            } else {
                0.0
            };
            let avail = match full_avail {
                Avail::Definite(w) => Avail::Definite(w - indent),
                other => other,
            };
            let end = self.find_break(inl, &prep, cur, avail);
            let end = if end == cur {
                // Never loop without progress.
                Cursor {
                    item: cur.item + 1,
                    off: 0,
                }
            } else {
                end
            };
            let (segs, has_content) = self.line_segments(inl, cur, end, avail);
            let line_width = segs.last().map_or(0.0, |s| s.x + s.w);
            // Track which boxes stay open for the next line.
            let mut next_open = open.clone();
            for seg in &segs {
                match seg.kind {
                    SegKind::Open { style, .. } => next_open.push(style),
                    SegKind::Close { .. } => {
                        next_open.pop();
                    }
                    _ => {}
                }
            }
            if !has_content {
                open = next_open;
                cur = end;
                continue;
            }
            first_line = false;
            result.width = result.width.max(line_width + indent);
            if measure {
                open = next_open;
                cur = end;
                continue;
            }
            let Avail::Definite(avail_width) = avail else {
                unreachable!("measuring returned above");
            };
            let align_dx = indent
                + match root_style.text_align {
                    TextAlign::Left | TextAlign::Justify => 0.0,
                    TextAlign::Center => lu_floor((avail_width - line_width).max(0.0) / 2.0),
                    TextAlign::Right => (avail_width - line_width).max(0.0),
                };

            // Vertical placement, relative to the baseline of each alignment context.
            let mut ctxs = vec![Ctx {
                ascent: root_metrics.line_ascent,
                descent: root_metrics.line_descent,
                align: CtxAlign::Root,
            }];
            let mut stack: Vec<OpenBox> = vec![OpenBox {
                style: 0,
                shift: 0.0,
                ctx: 0,
                x0: 0.0,
                left_edge: false,
                metrics: root_metrics,
            }];
            let mut items: Vec<(LineItem, usize)> = Vec::new();
            let push_box = |engine: &Self,
                            stack: &mut Vec<OpenBox>,
                            ctxs: &mut Vec<Ctx>,
                            style: usize,
                            x0: f64,
                            left_edge: bool| {
                let st = &inl.styles[style];
                let metrics = engine.box_metrics(st);
                let parent = stack.last().expect("root box");
                let parent_style = &inl.styles[parent.style];
                let (shift, ctx) = match engine.shift_for(
                    st.vertical_align,
                    parent,
                    parent_style,
                    metrics.line_ascent,
                    metrics.line_descent,
                ) {
                    Some(shift) => (shift, parent.ctx),
                    None => {
                        ctxs.push(Ctx {
                            ascent: 0.0,
                            descent: 0.0,
                            align: if st.vertical_align == VAlign::Top {
                                CtxAlign::Top
                            } else {
                                CtxAlign::Bottom
                            },
                        });
                        (0.0, ctxs.len() - 1)
                    }
                };
                let c = &mut ctxs[ctx];
                c.ascent = c.ascent.max(metrics.line_ascent - shift);
                c.descent = c.descent.max(metrics.line_descent + shift);
                stack.push(OpenBox {
                    style,
                    shift,
                    ctx,
                    x0,
                    left_edge,
                    metrics,
                });
            };
            for &style in &open {
                push_box(self, &mut stack, &mut ctxs, style, 0.0, false);
            }
            for seg in &segs {
                match &seg.kind {
                    SegKind::Open { style, edge } => {
                        let st = &inl.styles[*style];
                        let x0 = seg.x
                            + if *edge {
                                st.margin[LEFT].or_zero(None)
                            } else {
                                0.0
                            };
                        push_box(self, &mut stack, &mut ctxs, *style, x0, *edge);
                    }
                    SegKind::Close { style, edge } => {
                        if stack.len() > 1 {
                            let b = stack.pop().expect("open box");
                            let st = &inl.styles[*style];
                            let x1 = seg.x + seg.w
                                - if *edge {
                                    st.margin[RIGHT].or_zero(None)
                                } else {
                                    0.0
                                };
                            items.push((inline_box_frag(&b, st, x1, *edge), b.ctx));
                        }
                    }
                    SegKind::Break => {}
                    SegKind::Text { item, from, to } => {
                        let Item::Text { text, style } = &inl.items[*item] else {
                            unreachable!("text segment of a text item");
                        };
                        if to <= from {
                            continue;
                        }
                        let st = Rc::clone(&inl.styles[*style]);
                        let b = stack.last().expect("root box");
                        let glyphs = self.shape(&st, &text[*from..*to]);
                        items.push((
                            LineItem::Text(TextFrag {
                                x: seg.x,
                                baseline: b.shift,
                                width: seg.w,
                                font: st.font(),
                                style: st,
                                glyphs,
                                text: text[*from..*to].to_owned(),
                            }),
                            b.ctx,
                        ));
                    }
                    SegKind::Atomic { item } => {
                        let Item::Atomic { lbox, .. } = &inl.items[*item] else {
                            unreachable!("atomic segment of an atomic item");
                        };
                        let laid = self.layout_shrink(lbox, avail);
                        let st = &lbox.style;
                        let mt = st.margin[TOP].or_zero(Some(avail_width));
                        let mb = st.margin[BOTTOM].or_zero(Some(avail_width));
                        let ml = st.margin[LEFT].or_zero(Some(avail_width));
                        let height = laid.frag.h + mt + mb;
                        let baseline = match (&lbox.kind, st.display) {
                            (Kind::Image(_), _) => None,
                            (_, Display::InlineTable) => laid.first_baseline,
                            _ if st.overflow_hidden => None,
                            _ => laid.last_baseline,
                        };
                        let ascent = baseline.map_or(height, |b| b + mt);
                        let descent = height - ascent;
                        let parent = stack.last().expect("root box");
                        let parent_style = &inl.styles[parent.style];
                        let (shift, ctx) = match self.shift_for(
                            st.vertical_align,
                            parent,
                            parent_style,
                            ascent,
                            descent,
                        ) {
                            Some(shift) => (shift, parent.ctx),
                            None => {
                                ctxs.push(Ctx {
                                    ascent: 0.0,
                                    descent: 0.0,
                                    align: if st.vertical_align == VAlign::Top {
                                        CtxAlign::Top
                                    } else {
                                        CtxAlign::Bottom
                                    },
                                });
                                (0.0, ctxs.len() - 1)
                            }
                        };
                        let c = &mut ctxs[ctx];
                        c.ascent = c.ascent.max(ascent - shift);
                        c.descent = c.descent.max(descent + shift);
                        let mut frag: BoxFrag = laid.frag;
                        frag.x = seg.x + ml;
                        frag.y = shift - ascent + mt;
                        items.push((LineItem::Atomic(frag), ctx));
                    }
                }
            }
            // Boxes still open continue on the next line.
            while stack.len() > 1 {
                let b = stack.pop().expect("open box");
                let st = &inl.styles[b.style];
                items.push((inline_box_frag(&b, st, line_width, false), b.ctx));
            }

            let (mut ascent, mut descent) = (ctxs[0].ascent, ctxs[0].descent);
            for c in &ctxs[1..] {
                let extra = c.ascent + c.descent - (ascent + descent);
                if extra > 0.0 {
                    match c.align {
                        CtxAlign::Top | CtxAlign::Root => descent += extra,
                        CtxAlign::Bottom => ascent += extra,
                    }
                }
            }
            let line_top = result.height;
            let line_height = ascent + descent;
            let baseline = line_top + ascent;
            let bases: Vec<f64> = ctxs
                .iter()
                .map(|c| match c.align {
                    CtxAlign::Root => baseline,
                    CtxAlign::Top => line_top + c.ascent,
                    CtxAlign::Bottom => line_top + line_height - c.descent,
                })
                .collect();
            let mut line = LineFrag {
                items: Vec::with_capacity(items.len()),
            };
            for (mut item, ctx) in items {
                let base = bases[ctx];
                match &mut item {
                    LineItem::Text(t) => {
                        t.x += align_dx;
                        t.baseline += base;
                    }
                    LineItem::Box(b) => {
                        b.x0 += align_dx;
                        b.x1 += align_dx;
                        b.top += base;
                        b.bottom += base;
                    }
                    LineItem::Atomic(a) => {
                        a.x += align_dx;
                        a.y += base;
                    }
                }
                line.items.push(item);
            }
            result.lines.push(line);
            if result.first_baseline.is_none() {
                result.first_baseline = Some(baseline);
            }
            result.last_baseline = Some(baseline);
            result.height += line_height;
            open = next_open;
            cur = end;
        }
        result
    }
}

fn inline_box_frag(b: &OpenBox, st: &Rc<Style>, x1: f64, right_edge: bool) -> LineItem {
    let pad_top = st.padding[TOP].or_zero(None).max(0.0) + st.border[TOP].used();
    let pad_bottom = st.padding[BOTTOM].or_zero(None).max(0.0) + st.border[BOTTOM].used();
    LineItem::Box(InlineBoxFrag {
        x0: b.x0,
        x1,
        top: b.shift - b.metrics.ascent - pad_top,
        bottom: b.shift + b.metrics.descent + pad_bottom,
        style: Rc::clone(st),
        left_edge: b.left_edge,
        right_edge,
    })
}
