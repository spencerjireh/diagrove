//! Turns laid-out fragments into filled paths.

use diagrove_geom::{Path, Point, Rect};

use crate::css::Rgba;
use std::collections::HashMap;

use skrifa::ScalerFont;

use crate::font::{FontRef, Fonts};
use crate::layout::{BoxFrag, Content, LineItem, Marker, MarkerFrag, TextFrag};
use crate::style::{BorderStyle, DecoLine, DecoStyle, ListStyle, Style, BOTTOM, LEFT, RIGHT, TOP};

/// A filled path.
#[derive(Clone, Debug)]
pub struct Op {
    pub path: Path,
    pub color: Rgba,
    /// Glyph outlines, as opposed to boxes and rules.
    pub text: bool,
}

/// One word of laid-out text and the box a browser reports for it.
#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
}

/// Chromium paints backgrounds and borders on whole pixels: each edge of the box
/// rounds to the nearest pixel.
pub(crate) fn snap(rect: Rect) -> Rect {
    let r = |v: f64| (v + 0.5).floor();
    let (x0, y0) = (r(rect.x), r(rect.y));
    Rect::new(x0, y0, r(rect.right()) - x0, r(rect.bottom()) - y0)
}

pub(crate) struct Painter<'a> {
    pub fonts: &'a Fonts,
    pub ops: Vec<Op>,
    pub words: Vec<Word>,
    /// Content outside this rectangle is not drawn.
    pub clip: Option<Rect>,
    pub clipped_partially: bool,
    /// Hinted scalers by face and size.
    pub scalers: HashMap<(usize, u64), ScalerFont>,
    /// The label is drawn along the pixel grid (not rotated by an odd angle), so
    /// glyphs are hinted and snapped.
    pub upright: bool,
}

impl Painter<'_> {
    /// Appends a glyph the way Chromium rasterises upright text: the baseline on a
    /// whole pixel, the pen position on a quarter pixel, the outline hinted.
    fn glyph(&mut self, path: &mut Path, font: FontRef, id: u16, origin: Point) {
        let fonts = self.fonts;
        if !self.upright {
            // The baseline still sits on a whole pixel of the label's own grid.
            fonts.append_glyph(
                path,
                font,
                id,
                Point::new(origin.x, (origin.y + 0.5).floor()),
            );
            return;
        }
        let scaler = self
            .scalers
            .entry((font.face, font.size.to_bits()))
            .or_insert_with(|| fonts.hinted_scaler(font));
        let origin = Point::new(
            (origin.x * 4.0 + 0.5).floor() / 4.0,
            (origin.y + 0.5).floor(),
        );
        Fonts::append_hinted_glyph(scaler, path, id, origin);
    }

    fn fill_rect(&mut self, rect: Rect, color: Rgba) {
        if color.a == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let rect = match self.clip {
            Some(clip) => {
                let x0 = rect.x.max(clip.x);
                let y0 = rect.y.max(clip.y);
                let x1 = rect.right().min(clip.right());
                let y1 = rect.bottom().min(clip.bottom());
                if x1 <= x0 || y1 <= y0 {
                    return;
                }
                Rect::new(x0, y0, x1 - x0, y1 - y0)
            }
            None => rect,
        };
        self.push(Path::rect(rect), color, false);
    }

    fn fill_path(&mut self, path: Path, color: Rgba) {
        if color.a == 0 {
            return;
        }
        if let (Some(clip), Some(bounds)) = (self.clip, path.bounds()) {
            if bounds.right() <= clip.x
                || bounds.x >= clip.right()
                || bounds.bottom() <= clip.y
                || bounds.y >= clip.bottom()
            {
                return;
            }
            if bounds.x < clip.x
                || bounds.right() > clip.right()
                || bounds.y < clip.y
                || bounds.bottom() > clip.bottom()
            {
                self.clipped_partially = true;
            }
        }
        self.push(path, color, false);
    }

    fn push(&mut self, path: Path, color: Rgba, text: bool) {
        if path.is_empty() {
            return;
        }
        if let Some(last) = self.ops.last_mut() {
            if last.color == color && last.text == text {
                last.path.extend(&path);
                return;
            }
        }
        self.ops.push(Op { path, color, text });
    }

    pub fn paint_box(&mut self, frag: &BoxFrag, origin: Point) {
        let x = origin.x + frag.x;
        let y = origin.y + frag.y;
        let style = &frag.style;
        if !style.visible {
            // Hidden boxes keep their space; visible descendants are not handled.
            return;
        }
        if !frag.anonymous {
            let rect = snap(Rect::new(x, y, frag.w, frag.h));
            if let Some(bg) = style.background {
                self.fill_rect(rect, bg);
            }
            self.paint_border(rect, style, frag.border, true, true);
        }
        if let Some(marker) = &frag.marker {
            self.paint_marker(marker, style, Point::new(x, y));
        }
        match &frag.content {
            Content::Empty => {}
            Content::Image => self.paint_image(Rect::new(
                x + frag.border[LEFT] + style.padding[LEFT].or_zero(None),
                y + frag.border[TOP] + style.padding[TOP].or_zero(None),
                frag.w
                    - frag.border[LEFT]
                    - frag.border[RIGHT]
                    - style.padding[LEFT].or_zero(None)
                    - style.padding[RIGHT].or_zero(None),
                frag.h
                    - frag.border[TOP]
                    - frag.border[BOTTOM]
                    - style.padding[TOP].or_zero(None)
                    - style.padding[BOTTOM].or_zero(None),
            )),
            Content::Blocks(children) => {
                for child in children {
                    self.paint_box(child, Point::new(x, y));
                }
            }
            Content::Table(cells, rules) => {
                for child in cells {
                    self.paint_box(child, Point::new(x, y));
                }
                for (rect, color) in rules {
                    self.fill_rect(
                        snap(Rect::new(x + rect.x, y + rect.y, rect.width, rect.height)),
                        *color,
                    );
                }
            }
            Content::Lines(lines) => {
                for line in lines {
                    // Inline boxes: the outermost closes last, so paint in reverse.
                    for item in line.items.iter().rev() {
                        if let LineItem::Box(b) = item {
                            if !b.style.visible {
                                continue;
                            }
                            let rect = snap(Rect::new(
                                x + b.x0,
                                y + b.top,
                                b.x1 - b.x0,
                                b.bottom - b.top,
                            ));
                            if let Some(bg) = b.style.background {
                                self.fill_rect(rect, bg);
                            }
                            let border = [
                                b.style.border[TOP].used(),
                                b.style.border[RIGHT].used(),
                                b.style.border[BOTTOM].used(),
                                b.style.border[LEFT].used(),
                            ];
                            self.paint_border(rect, &b.style, border, b.left_edge, b.right_edge);
                        }
                    }
                    for item in &line.items {
                        if let LineItem::Text(t) = item {
                            self.paint_decorations(t, x, y, false);
                        }
                    }
                    for item in &line.items {
                        match item {
                            LineItem::Text(t) => self.paint_text(t, x, y),
                            LineItem::Atomic(a) => self.paint_box(a, Point::new(x, y)),
                            LineItem::Box(_) => {}
                        }
                    }
                    for item in &line.items {
                        if let LineItem::Text(t) = item {
                            self.paint_decorations(t, x, y, true);
                        }
                    }
                }
            }
        }
    }

    fn paint_text(&mut self, t: &TextFrag, ox: f64, oy: f64) {
        let metrics = self.fonts.metrics(t.font);
        let left = ox + t.x;
        let baseline = oy + t.baseline;
        // Words, for comparison with a browser's layout.
        // Glyphs come in visual order: in right-to-left text their clusters fall,
        // so a word is the byte range from its lowest cluster to the start of the
        // next cluster after its highest (the end of the text if none).
        let bytes = t.text.as_bytes();
        let mut clusters: Vec<usize> = t.glyphs.glyphs.iter().map(|g| g.cluster).collect();
        clusters.sort_unstable();
        clusters.dedup();
        // (lowest cluster, highest cluster, pen where the word starts)
        let mut word: Option<(usize, usize, f64)> = None;
        let mut pen = 0.0;
        let flush = |words: &mut Vec<Word>, (lo, hi, from): (usize, usize, f64), pen: f64| {
            let next = clusters.partition_point(|&c| c <= hi);
            let end = clusters.get(next).copied().unwrap_or(t.text.len());
            words.push(Word {
                text: t.text.get(lo..end).unwrap_or_default().to_owned(),
                rect: Rect::new(
                    left + from,
                    baseline - metrics.ascent,
                    pen - from,
                    metrics.ascent + metrics.descent,
                ),
            });
        };
        for g in &t.glyphs.glyphs {
            let is_space = bytes.get(g.cluster).is_some_and(u8::is_ascii_whitespace);
            if is_space {
                if let Some(w) = word.take() {
                    flush(&mut self.words, w, pen);
                }
            } else {
                word = Some(match word {
                    None => (g.cluster, g.cluster, pen),
                    Some((lo, hi, from)) => (lo.min(g.cluster), hi.max(g.cluster), from),
                });
            }
            pen += g.advance;
        }
        if let Some(w) = word {
            flush(&mut self.words, w, pen);
        }
        if !t.style.visible || t.style.color.a == 0 {
            return;
        }
        if let Some(clip) = self.clip {
            let top = baseline - metrics.ascent;
            let bottom = baseline + metrics.descent;
            if bottom <= clip.y
                || top >= clip.bottom()
                || left >= clip.right()
                || left + t.width <= clip.x
            {
                return;
            }
            if top < clip.y || bottom > clip.bottom() {
                self.clipped_partially = true;
            }
        }
        let mut path = Path::new();
        let mut pen = 0.0;
        for g in &t.glyphs.glyphs {
            let gx = left + pen + g.x_offset;
            let visible = match self.clip {
                Some(clip) => {
                    let inside = gx + g.advance > clip.x && gx < clip.right();
                    if inside && (gx < clip.x || gx + g.advance > clip.right()) {
                        self.clipped_partially = true;
                    }
                    inside
                }
                None => true,
            };
            if visible {
                self.glyph(
                    &mut path,
                    t.font,
                    g.id,
                    Point::new(gx, baseline - g.y_offset),
                );
            }
            pen += g.advance;
        }
        self.push(path, t.style.color, true);
    }

    fn paint_decorations(&mut self, t: &TextFrag, ox: f64, oy: f64, through: bool) {
        if !t.style.visible {
            return;
        }
        for deco in &t.style.decorations {
            if (deco.line == DecoLine::LineThrough) != through {
                continue;
            }
            // Measured against Chromium: the line is a tenth of the decorating box's
            // font size thick (whole pixels, at least one). An underline starts half
            // that, rounded up, below the baseline; a line-through is centred two
            // thirds of the rounded ascent below the top of the text. Both land on
            // whole pixels.
            let m = self.fonts.metrics(deco.font);
            let auto = (deco.font.size / 10.0).max(1.0);
            let thickness = auto.floor().max(1.0);
            let baseline = oy + t.baseline;
            let top = match deco.line {
                DecoLine::Underline => (baseline + (auto / 2.0).ceil().max(1.0) + 0.5).floor(),
                DecoLine::Overline => (baseline - m.ascent + 0.5).floor(),
                DecoLine::LineThrough => {
                    (baseline - m.ascent + 2.0 * m.ascent / 3.0 - auto / 2.0 + 0.5).floor()
                }
            };
            let x0 = ox + t.x;
            let rect = Rect::new(x0, top, t.width, thickness);
            match deco.style {
                DecoStyle::Solid | DecoStyle::Wavy => self.fill_rect(rect, deco.color),
                DecoStyle::Double => {
                    self.fill_rect(rect, deco.color);
                    self.fill_rect(
                        Rect::new(x0, top + 2.0 * thickness, t.width, thickness),
                        deco.color,
                    );
                }
                DecoStyle::Dotted | DecoStyle::Dashed => {
                    let on = if deco.style == DecoStyle::Dotted {
                        thickness
                    } else {
                        3.0 * thickness
                    };
                    let period = if deco.style == DecoStyle::Dotted {
                        2.0 * thickness
                    } else {
                        5.0 * thickness
                    };
                    let mut at = 0.0;
                    while at < t.width {
                        let w = on.min(t.width - at);
                        self.fill_rect(Rect::new(x0 + at, top, w, thickness), deco.color);
                        at += period;
                    }
                }
            }
        }
    }

    fn paint_border(
        &mut self,
        rect: Rect,
        style: &Style,
        widths: [f64; 4],
        left_edge: bool,
        right_edge: bool,
    ) {
        let [top, right, bottom, left] = widths;
        let right = if right_edge { right } else { 0.0 };
        let left = if left_edge { left } else { 0.0 };
        if top + right + bottom + left <= 0.0 {
            return;
        }
        let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
        let (ix0, iy0, ix1, iy1) = (x0 + left, y0 + top, x1 - right, y1 - bottom);
        let sides = [
            (TOP, top, [(x0, y0), (x1, y0), (ix1, iy0), (ix0, iy0)]),
            (RIGHT, right, [(x1, y0), (x1, y1), (ix1, iy1), (ix1, iy0)]),
            (BOTTOM, bottom, [(x1, y1), (x0, y1), (ix0, iy1), (ix1, iy1)]),
            (LEFT, left, [(x0, y1), (x0, y0), (ix0, iy0), (ix0, iy1)]),
        ];
        for (side, width, quad) in sides {
            if width <= 0.0 {
                continue;
            }
            let b = style.border[side];
            let base = style.border_color(side);
            let explicit = b.color.is_some();
            let near = side == TOP || side == LEFT;
            let color = match b.style {
                BorderStyle::None => continue,
                BorderStyle::Inset => shade(base, explicit, near),
                BorderStyle::Outset => shade(base, explicit, !near),
                BorderStyle::Groove | BorderStyle::Ridge => {
                    // Two halves: a groove is an inset border around an outset one.
                    let outer_dark = (b.style == BorderStyle::Groove) == near;
                    let mid: Vec<Point> = (0..4)
                        .map(|i| {
                            let (ox, oy) = quad[i];
                            let (ix, iy) = quad[3 - i];
                            if i < 2 {
                                Point::new((ox + ix) / 2.0, (oy + iy) / 2.0)
                            } else {
                                Point::new(ox, oy)
                            }
                        })
                        .collect();
                    let outer = [
                        Point::new(quad[0].0, quad[0].1),
                        Point::new(quad[1].0, quad[1].1),
                        mid[1],
                        mid[0],
                    ];
                    let inner = [mid[0], mid[1], mid[2], mid[3]];
                    self.fill_path(
                        Path::polygon(&outer, true),
                        shade(base, explicit, outer_dark),
                    );
                    self.fill_path(
                        Path::polygon(&inner, true),
                        shade(base, explicit, !outer_dark),
                    );
                    continue;
                }
                _ => base,
            };
            let points: Vec<Point> = quad.iter().map(|&(px, py)| Point::new(px, py)).collect();
            match b.style {
                BorderStyle::Dashed | BorderStyle::Dotted => {
                    let horizontal = side == TOP || side == BOTTOM;
                    let length = if horizontal { x1 - x0 } else { y1 - y0 };
                    let on = if b.style == BorderStyle::Dotted {
                        width
                    } else {
                        2.0 * width
                    };
                    let period = if b.style == BorderStyle::Dotted {
                        2.0 * width
                    } else {
                        3.0 * width
                    };
                    let mut at = 0.0;
                    while at < length {
                        let run = on.min(length - at);
                        let r = match side {
                            TOP => Rect::new(x0 + at, y0, run, width),
                            BOTTOM => Rect::new(x0 + at, y1 - width, run, width),
                            LEFT => Rect::new(x0, y0 + at, width, run),
                            _ => Rect::new(x1 - width, y0 + at, width, run),
                        };
                        self.fill_rect(r, color);
                        at += period;
                    }
                }
                BorderStyle::Double if width >= 3.0 => {
                    let third = (width / 3.0).floor().max(1.0);
                    let (outer, inner) = match side {
                        TOP => (
                            Rect::new(x0, y0, x1 - x0, third),
                            Rect::new(
                                x0 + left - third.min(left),
                                iy0 - third,
                                (x1 - x0) - (left + right) + 2.0 * third.min(left.max(right)),
                                third,
                            ),
                        ),
                        BOTTOM => (
                            Rect::new(x0, y1 - third, x1 - x0, third),
                            Rect::new(
                                x0 + left - third.min(left),
                                iy1,
                                (x1 - x0) - (left + right) + 2.0 * third.min(left.max(right)),
                                third,
                            ),
                        ),
                        LEFT => (
                            Rect::new(x0, y0, third, y1 - y0),
                            Rect::new(
                                ix0 - third,
                                iy0 - third.min(top),
                                third,
                                (iy1 - iy0) + 2.0 * third.min(top.max(bottom)),
                            ),
                        ),
                        _ => (
                            Rect::new(x1 - third, y0, third, y1 - y0),
                            Rect::new(
                                ix1,
                                iy0 - third.min(top),
                                third,
                                (iy1 - iy0) + 2.0 * third.min(top.max(bottom)),
                            ),
                        ),
                    };
                    self.fill_rect(outer, color);
                    self.fill_rect(inner, color);
                }
                _ => self.fill_path(Path::polygon(&points, true), color),
            }
        }
    }

    fn paint_marker(&mut self, marker: &MarkerFrag, style: &Style, origin: Point) {
        if !style.visible {
            return;
        }
        let font = style.font();
        let m = self.fonts.metrics(font);
        let baseline = origin.y + marker.baseline;
        let content_left = origin.x + marker.x;
        match &marker.marker {
            Marker::Symbol(kind) => {
                // Chromium's symbol marker, measured: a box of about a third of the
                // ascent on whole pixels, set back from the content edge.
                let ascent = m.ascent;
                let size = ((ascent * 2.0 / 3.0).floor() + 1.0) / 2.0;
                let size = size.floor();
                let offset = (ascent * 2.0 / 3.0).floor();
                let x = content_left - offset - 7.0;
                let y = baseline - ascent + (3.0 * (ascent - offset) / 2.0).floor();
                let rect = snap(Rect::new(x, y, size, size));
                match kind {
                    ListStyle::Square => self.fill_rect(rect, style.color),
                    ListStyle::Circle => {
                        // A one pixel stroke centred on the box's ellipse.
                        let mut path = Path::ellipse_arcs(rect.grow(0.5));
                        let inner = Path::ellipse_arcs(rect.grow(-0.5));
                        // The inner contour is reversed so the ring fills under
                        // either fill rule.
                        path.extend(&reversed_ellipse(&inner));
                        self.fill_path(path, style.color);
                    }
                    _ => self.fill_path(Path::ellipse_arcs(rect), style.color),
                }
            }
            Marker::Text(text) => {
                let glyphs = self.fonts.shape(font, text);
                let width: f64 = glyphs.iter().map(|g| g.advance).sum();
                let mut path = Path::new();
                let mut pen = content_left - width;
                for g in &glyphs {
                    self.glyph(
                        &mut path,
                        font,
                        g.id,
                        Point::new(pen + g.x_offset, baseline - g.y_offset),
                    );
                    pen += g.advance;
                }
                if let (Some(clip), Some(bounds)) = (self.clip, path.bounds()) {
                    if bounds.right() <= clip.x
                        || bounds.x >= clip.right()
                        || bounds.bottom() <= clip.y
                        || bounds.y >= clip.bottom()
                    {
                        return;
                    }
                }
                self.push(path, style.color, true);
            }
        }
    }

    fn paint_image(&mut self, rect: Rect) {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        // A placeholder: a light box with a one pixel frame.
        self.fill_rect(rect, Rgba::rgb(235, 235, 235));
        let frame = Rgba::rgb(160, 160, 160);
        let t = 1.0f64.min(rect.width / 2.0).min(rect.height / 2.0);
        self.fill_rect(Rect::new(rect.x, rect.y, rect.width, t), frame);
        self.fill_rect(Rect::new(rect.x, rect.bottom() - t, rect.width, t), frame);
        self.fill_rect(Rect::new(rect.x, rect.y, t, rect.height), frame);
        self.fill_rect(Rect::new(rect.right() - t, rect.y, t, rect.height), frame);
    }
}

fn reversed_ellipse(path: &Path) -> Path {
    // An ellipse path is symmetric, so mirroring it vertically reverses its winding.
    let Some(b) = path.bounds() else {
        return Path::new();
    };
    let cy = b.y + b.height / 2.0;
    path.transformed(&diagrove_geom::Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: -1.0,
        e: 0.0,
        f: 2.0 * cy,
    })
}

/// The darker shade Chromium paints one pair of sides of an inset or outset border.
/// The colour of one side of an inset or outset border, as measured in Chromium:
/// the shadowed side is the colour darkened by a third of full value, the lit side
/// lightened by as much; colours about as dark as #202020 or darker are lightened
/// once for the shadow and twice for the light instead.
fn shade(base: Rgba, explicit: bool, dark_side: bool) -> Rgba {
    if !explicit && base.r == base.g && base.g == base.b {
        // A border in the element's own grey text colour (the default rule, a table
        // drawn with `border`) came out in these two greys for black and for grey.
        let v = if dark_side { 0x9a } else { 0xee };
        return Rgba {
            r: v,
            g: v,
            b: v,
            a: base.a,
        };
    }
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(base.r) + 0.7152 * linear(base.g) + 0.0722 * linear(base.b);
    let too_dark = luminance <= 0.014_443_844_6;
    match (too_dark, dark_side) {
        (true, true) => lighter(base),
        (true, false) => lighter(lighter(base)),
        (false, true) => darker(base),
        (false, false) => lighter(base),
    }
}

/// Just under 256, so that a full channel maps to 255 when truncated.
const CHANNEL_SCALE: f64 = 255.999_98;

fn scaled(c: Rgba, multiplier: f64) -> Rgba {
    let ch = |v: u8| (f64::from(v) / 255.0 * multiplier * CHANNEL_SCALE) as u8;
    Rgba {
        r: ch(c.r),
        g: ch(c.g),
        b: ch(c.b),
        a: c.a,
    }
}

fn lighter(c: Rgba) -> Rgba {
    let v = f64::from(c.r.max(c.g).max(c.b)) / 255.0;
    if v == 0.0 {
        return Rgba {
            r: 0x54,
            g: 0x54,
            b: 0x54,
            a: c.a,
        };
    }
    scaled(c, (v + 0.33).min(1.0) / v)
}

fn darker(c: Rgba) -> Rgba {
    let v = f64::from(c.r.max(c.g).max(c.b)) / 255.0;
    if v == 0.0 {
        return c;
    }
    scaled(c, ((v - 0.33) / v).max(0.0))
}
