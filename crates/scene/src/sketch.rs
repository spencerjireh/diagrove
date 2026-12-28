// Ported from jgraph/drawio src/main/webapp/js/diagramly/Editor.js
// (RoughCanvas: getStyle, limitFill, addOp, rect, ellipse, roundrect, drawPath;
// Editor.createRoughCanvas: draw, fillSketch, _drawToContext; the mxShape.paint
// override) and src/main/webapp/js/grapheditor/Shapes.js (the
// mxShape.updateBoundingBox override for hand-drawn styles) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! The sketch style (`sketch=1`): how a cell's canvas calls become the strokes and
//! fills of the hand-drawn generator (docs/specs/05-rendering-and-text.md,
//! "Sketch"). The generator itself is `diagrove-rough`.

use diagrove_geom::{Affine, Path, PathEl, Point, Rect};
use diagrove_rough::{FillStyle, Op, OpSet, Options, Seg, SetKind};
use diagrove_routing::curve;
use diagrove_shapes::Prim;
use diagrove_style::{Color, Style};

use crate::paint::{LineCap, LineJoin};
use crate::{Item, Paint, Shadow, Stroke};

/// The largest width plus height a sketch fill is drawn for; larger shapes are
/// filled solid (`RoughCanvas.maxFillSize`).
const MAX_FILL_SIZE: f64 = 200_000.0;
/// The most lines a sketch fill has (`RoughCanvas.maxFillCount`).
const MAX_FILL_COUNT: f64 = 100_000.0;

/// True when the style asks for a hand-drawn look (`sketch` set and not `0`).
pub(crate) fn wanted(style: &Style) -> bool {
    style.get("sketch").is_some_and(|v| !is_zero(v))
}

/// True for `sketchStyle=comic`, the older look, which draws with unseeded random
/// numbers and is not reproduced.
pub(crate) fn comic(style: &Style) -> bool {
    style.get("sketchStyle") == Some("comic")
}

fn is_zero(value: &str) -> bool {
    number(value) == Some(0.0)
}

/// A style value as draw.io reads it: a number when it is written as one.
fn number(value: &str) -> Option<f64> {
    let v = value.trim();
    if v.to_ascii_lowercase().contains("0x") {
        return None;
    }
    v.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// A switch of the generator's options: on for any value but a zero.
fn truthy(style: &Style, key: &str) -> bool {
    style.get(key).is_some_and(|v| !v.is_empty() && !is_zero(v))
}

/// The seed draw.io gives the generator: a hash of the cell's id, starting from 1
/// (`RoughCanvas.getStyle`), over its UTF-16 code units in 32-bit arithmetic.
pub(crate) fn seed(id: &str) -> i32 {
    let mut seed: i32 = 1;
    for unit in id.encode_utf16() {
        seed = seed
            .wrapping_shl(5)
            .wrapping_sub(seed)
            .wrapping_add(i32::from(unit));
    }
    seed
}

/// What one canvas call draws.
pub(crate) enum Figure<'p> {
    /// `rect`, `ellipse` or `roundrect`.
    Prim(Prim),
    Path(&'p Path),
}

/// What a piece of a sketched figure is painted as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Filled with the fill.
    Fill,
    /// A pattern fill: stroked with the fill colour.
    Hatch,
    /// Stroked with the stroke.
    Outline,
}

/// The fill a canvas call paints with.
#[derive(Clone, Copy)]
pub(crate) struct FillPaint<'a> {
    pub color: Color,
    /// The cell's paint, when the fill is its gradient; the gradient is fitted to
    /// the painted fill.
    pub gradient: Option<&'a Paint>,
    /// The colour is one of the backgrounds draw.io fills solid: white as
    /// `#ffffff`, or the default fill.
    pub background: bool,
    /// Whether the call fills. A `rect` or `ellipse` call that only strokes while
    /// the canvas has a fill colour still has its fill generated upstream
    /// (`RoughCanvas.rect` asks for both, before the painter says which it
    /// wants), and `rc._drawToContext` then strokes a solid fill's outline.
    pub painted: bool,
}

/// The view translate of draw.io's export for a page whose cells have the bounding
/// box `graph_bounds` when drawn without one (js/export.js: `scaleAndTranslate(s,
/// floor(border - floor(b.x)), ...)` with no border). The export draws the page
/// once untranslated to measure it and again with this translate. The generator's
/// hatch fills round to whole units in turned coordinates, so for the cells whose
/// generator input depends on the translate ([`Sketch::set_local`]) the ends of
/// the hatch lines do too.
pub(crate) fn view_shift(graph_bounds: Option<Rect>) -> (f64, f64) {
    match graph_bounds {
        Some(b) if b.x.is_finite() && b.y.is_finite() => (-b.x.floor(), -b.y.floor()),
        _ => (0.0, 0.0),
    }
}

/// The sketch options of one cell.
pub(crate) struct Sketch {
    options: Options,
    /// `fillStyle`, or `None` for `auto`.
    fill_style: Option<FillStyle>,
    /// Width and height of the cell's bounds, which limit the fill.
    size: (f64, f64),
    /// Caps and joins are round unless the style names them.
    cap: LineCap,
    join: LineJoin,
    /// Union of the boxes of what was painted, as the reference measures them:
    /// each piece's own box taken through the cell's transform.
    painted: Option<Rect>,
    /// What is added to the coordinates handed to the generator and taken off its
    /// output again (see [`Sketch::set_local`]).
    shift: (f64, f64),
}

impl Sketch {
    /// The options for the cell `id` with the (resolved) `style`, painted in
    /// bounds of `size`. `None` when the cell is not drawn rough.
    pub(crate) fn new(id: &str, style: &Style, size: (f64, f64)) -> Option<Sketch> {
        if !wanted(style) || comic(style) {
            return None;
        }
        let defaults = Options::default();
        let num = |key: &str, default: f64| style.get(key).and_then(number).unwrap_or(default);
        // `auto` and anything that is not a number is the default.
        let hachure_gap = num("hachureGap", -1.0);
        let fill_style = match style.get("fillStyle") {
            // The dots fill is switched off upstream.
            None | Some("auto" | "dots") => None,
            Some(name) => Some(FillStyle::from_name(name)),
        };
        let options = Options {
            seed: seed(id),
            preserve_vertices: true,
            stroke_width: num("strokeWidth", 1.0),
            bowing: num("bowing", defaults.bowing),
            hachure_angle: num("hachureAngle", defaults.hachure_angle),
            curve_fitting: num("curveFitting", defaults.curve_fitting),
            roughness: num("jiggle", defaults.roughness),
            simplification: style.get("simplification").and_then(number),
            disable_multi_stroke: truthy(style, "disableMultiStroke"),
            disable_multi_stroke_fill: truthy(style, "disableMultiStrokeFill"),
            hachure_gap,
            dash_gap: num("dashGap", hachure_gap),
            dash_offset: num("dashOffset", hachure_gap),
            zigzag_offset: num("zigzagOffset", hachure_gap),
            fill_weight: num("fillWeight", -1.0),
            ..defaults
        };
        let cap = match style.get("linecap").map(str::trim) {
            None | Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            Some(_) => LineCap::Butt,
        };
        let join = match style.get("linejoin").map(str::trim) {
            None | Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            Some(_) => LineJoin::Miter,
        };
        Some(Sketch {
            options,
            fill_style,
            size,
            cap,
            join,
            painted: None,
            shift: (0.0, 0.0),
        })
    }

    /// Says where the calls that follow were painted. draw.io's rough canvas hands
    /// the generator the coordinates a painter passes, less the view translate
    /// (`RoughCanvas.addOp`). A painter that draws at page positions thereby gives
    /// diagram coordinates. A painter that first moves the canvas to the cell's
    /// corner (`c.translate(x, y)`, as `mxActor` and `mxCylinder` do) passes
    /// coordinates from that corner, so the generator sees those less the view
    /// translate: `origin` is the corner and `view` the translate
    /// ([`view_shift`]). `None` is a painter of the first kind.
    pub(crate) fn set_local(&mut self, local: Option<(Point, (f64, f64))>) {
        self.shift = match local {
            Some((origin, view)) => (-(origin.x + view.0), -(origin.y + view.1)),
            None => (0.0, 0.0),
        };
    }

    /// The stroke width the canvas has for the calls that follow.
    pub(crate) fn set_stroke_width(&mut self, width: f64) {
        self.options.stroke_width = width;
    }

    /// The box of everything drawn so far, without stroke widths
    /// (`mxShape.getSvgBoundingBox` before it adds the stroke).
    pub(crate) fn painted(&self) -> Option<Rect> {
        self.painted
            .filter(|b| b.width > 0.0 && b.height > 0.0 && b.width.is_finite())
    }

    /// `RoughCanvas.limitFill`.
    fn limit_fill(&self, o: &mut Options) {
        let (w, h) = self.size;
        if o.fill_style == FillStyle::Solid || !(w.is_finite() && h.is_finite()) {
            return;
        }
        if w + h > MAX_FILL_SIZE {
            o.fill_style = FillStyle::Solid;
            return;
        }
        let mut gap = o.hachure_gap;
        if gap < 0.0 {
            gap = 4.0 * o.stroke_width;
        }
        if gap >= 0.0 {
            let mut g = gap.max(0.1);
            let lines = if o.fill_style == FillStyle::CrossHatch {
                2.0
            } else {
                1.0
            };
            let min_gap = lines * (w + h) / MAX_FILL_COUNT;
            if g < min_gap {
                g = min_gap;
                o.hachure_gap = g;
            }
            match o.fill_style {
                FillStyle::Dashed => {
                    let offset = if o.dash_offset < 0.0 {
                        gap
                    } else {
                        o.dash_offset
                    };
                    let dash_gap = if o.dash_gap < 0.0 { gap } else { o.dash_gap };
                    let dash = (w * h) / (g * MAX_FILL_COUNT);
                    if offset + dash_gap < dash {
                        let f = if offset + dash_gap > 0.0 {
                            dash / (offset + dash_gap)
                        } else {
                            0.0
                        };
                        o.dash_offset = if f > 0.0 { offset * f } else { dash / 2.0 };
                        o.dash_gap = if f > 0.0 { dash_gap * f } else { dash / 2.0 };
                    }
                }
                FillStyle::ZigzagLine => {
                    let zigzag = if o.zigzag_offset < 0.0 {
                        gap
                    } else {
                        o.zigzag_offset
                    };
                    let min_zigzag = ((g * g + 8.0 * w * h / MAX_FILL_COUNT).sqrt() - g) / 2.0;
                    if zigzag < min_zigzag {
                        o.zigzag_offset = min_zigzag;
                    }
                }
                _ => {}
            }
        }
    }

    /// The generator's sets for one canvas call (`RoughCanvas.getStyle` and
    /// `drawPath`): `fill` is the fill it paints with, `stroked` whether it strokes.
    fn sets(&self, figure: &Figure, fill: Option<&FillPaint>, stroked: bool) -> Vec<OpSet> {
        let mut o = self.options.clone();
        o.stroke = stroked;
        o.fill = fill.is_some();
        if let Some(fill) = fill {
            o.fill_style = match self.fill_style {
                Some(fill_style) => fill_style,
                None if fill.gradient.is_some() || fill.background => FillStyle::Solid,
                None => FillStyle::Hachure,
            };
            self.limit_fill(&mut o);
        }
        let (sx, sy) = self.shift;
        match figure {
            Figure::Prim(Prim::Rect(r)) => {
                diagrove_rough::rectangle(r.x + sx, r.y + sy, r.width, r.height, &o)
            }
            Figure::Prim(Prim::Ellipse(r)) => diagrove_rough::ellipse(
                r.x + sx + r.width / 2.0,
                r.y + sy + r.height / 2.0,
                r.width,
                r.height,
                &o,
            ),
            Figure::Prim(Prim::RoundRect(r, radius)) => {
                // `RoughCanvas.roundrect`: lines and quadratic corners.
                let (x, y, w, h, d) = (r.x + sx, r.y + sy, r.width, r.height, *radius);
                let segs = [
                    Seg::Move(x + d, y),
                    Seg::Line(x + w - d, y),
                    Seg::Quad(x + w, y, x + w, y + d),
                    Seg::Line(x + w, y + h - d),
                    Seg::Quad(x + w, y + h, x + w - d, y + h),
                    Seg::Line(x + d, y + h),
                    Seg::Quad(x, y + h, x, y + h - d),
                    Seg::Line(x, y + d),
                    Seg::Quad(x, y, x + d, y),
                ];
                diagrove_rough::path(&rounded(&segs), &o)
            }
            Figure::Path(path) => {
                let segs: Vec<Seg> = path
                    .els
                    .iter()
                    .map(|el| match *el {
                        PathEl::MoveTo(p) => Seg::Move(p.x + sx, p.y + sy),
                        PathEl::LineTo(p) => Seg::Line(p.x + sx, p.y + sy),
                        PathEl::QuadTo(c, p) => Seg::Quad(c.x + sx, c.y + sy, p.x + sx, p.y + sy),
                        PathEl::CubicTo(a, b, p) => {
                            Seg::Cubic(a.x + sx, a.y + sy, b.x + sx, b.y + sy, p.x + sx, p.y + sy)
                        }
                        PathEl::Close => Seg::Close,
                    })
                    .collect();
                diagrove_rough::path(&rounded(&segs), &o)
            }
        }
    }

    /// Draws one canvas call rough and appends its items: `figure` in the cell's
    /// own coordinates, taken to the page by `transform` and then moved by
    /// `offset` (the half-pixel shift, which the painted box leaves out).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        items: &mut Vec<Item>,
        element: &str,
        figure: &Figure,
        fill: Option<&FillPaint>,
        stroke: Option<&Stroke>,
        transform: &Affine,
        offset: f64,
        shadow: Option<Shadow>,
    ) {
        let shifted = transform.then(&Affine::translate(offset, offset));
        for set in self.sets(figure, fill, stroke.is_some()) {
            let role = match set.kind {
                SetKind::Path => Role::Outline,
                SetKind::FillPath => Role::Fill,
                SetKind::FillSketch => Role::Hatch,
            };
            let path = path_of(&set.ops, self.shift);
            if path.is_empty() {
                continue;
            }
            let (item_fill, gradient, item_stroke) = match (role, fill, stroke) {
                (Role::Fill, Some(fill), Some(stroke)) if !fill.painted => (
                    None,
                    None,
                    Some(Stroke {
                        cap: self.cap,
                        join: self.join,
                        ..stroke.clone()
                    }),
                ),
                (Role::Fill | Role::Hatch, Some(fill), _) if !fill.painted => continue,
                (Role::Fill, Some(fill), _) => match fill.gradient {
                    Some(paint) => {
                        let (color, gradient) = paint.fill_of(&path, &shifted);
                        (color, gradient, None)
                    }
                    None => (Some(fill.color), None, None),
                },
                (Role::Hatch, Some(fill), _) => {
                    // `fillSketch`: the fill colour and alpha, undashed, as wide
                    // as `fillWeight` or half the stroke width.
                    let weight = if self.options.fill_weight < 0.0 {
                        self.options.stroke_width / 2.0
                    } else {
                        self.options.fill_weight
                    };
                    let stroke = Stroke {
                        color: fill.color,
                        width: ((weight * 100.0).round() / 100.0).max(0.1),
                        dash: Vec::new(),
                        cap: self.cap,
                        join: self.join,
                        miter_limit: stroke.map_or(10.0, |s| s.miter_limit),
                        hairline_factor: stroke.map_or(1.0, |s| s.hairline_factor),
                    };
                    (None, None, Some(stroke))
                }
                (Role::Outline, _, Some(stroke)) => (
                    None,
                    None,
                    Some(Stroke {
                        cap: self.cap,
                        join: self.join,
                        ..stroke.clone()
                    }),
                ),
                _ => continue,
            };
            if let Some(b) = curve::svg_bounds(&path) {
                let b = transformed_box(b, transform);
                self.painted = Some(self.painted.map_or(b, |p| p.union(&b)));
            }
            items.push(Item {
                path: path.transformed(&shifted),
                fill: item_fill,
                stroke: item_stroke,
                element: element.to_owned(),
                gradient,
                stroke_path: None,
                shadow,
            });
        }
    }
}

/// The path data as the reference writes it for the generator: every coordinate
/// with two decimals (`RoughCanvas.addOp`, `mxAbstractCanvas2D.format`).
fn rounded(segs: &[Seg]) -> Vec<Seg> {
    segs.iter()
        .map(|seg| match *seg {
            Seg::Move(x, y) => Seg::Move(two(x), two(y)),
            Seg::Line(x, y) => Seg::Line(two(x), two(y)),
            Seg::Quad(a, b, x, y) => Seg::Quad(two(a), two(b), two(x), two(y)),
            Seg::Cubic(a, b, c, d, x, y) => {
                Seg::Cubic(two(a), two(b), two(c), two(d), two(x), two(y))
            }
            Seg::Close => Seg::Close,
        })
        .collect()
}

/// A number with two decimals, as `toFixed(2)` leaves it.
fn two(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The generator's operations as a path, with two decimals as the reference's
/// canvas writes them.
fn path_of(ops: &[Op], shift: (f64, f64)) -> Path {
    let x_of = |v: f64| two(two(v) - shift.0);
    let y_of = |v: f64| two(two(v) - shift.1);
    let mut path = Path::new();
    for op in ops {
        match *op {
            Op::Move([x, y]) => {
                path.move_to(x_of(x), y_of(y));
            }
            Op::LineTo([x, y]) => {
                path.line_to(x_of(x), y_of(y));
            }
            Op::CurveTo([a, b, c, d, x, y]) => {
                path.cubic_to(
                    Point::new(x_of(a), y_of(b)),
                    Point::new(x_of(c), y_of(d)),
                    Point::new(x_of(x), y_of(y)),
                );
            }
        }
    }
    path
}

/// The box around `b` taken through `t`: how the reference browser adds a child
/// with a transform to its group's box.
fn transformed_box(b: Rect, t: &Affine) -> Rect {
    let corners = [
        t.apply(Point::new(b.x, b.y)),
        t.apply(Point::new(b.right(), b.y)),
        t.apply(Point::new(b.right(), b.bottom())),
        t.apply(Point::new(b.x, b.bottom())),
    ];
    let (mut x0, mut y0, mut x1, mut y1) = (corners[0].x, corners[0].y, corners[0].x, corners[0].y);
    for c in &corners[1..] {
        x0 = x0.min(c.x);
        y0 = y0.min(c.y);
        x1 = x1.max(c.x);
        y1 = y1.max(c.y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// The box of `path` when it is a whole ellipse as `Path::ellipse` builds it (the
/// canvas's `ellipse` call), which the generator draws from its measures.
pub(crate) fn ellipse_of(path: &Path) -> Option<Rect> {
    let (first, rest) = path.els.split_first()?;
    let (last, quads) = rest.split_last()?;
    if !matches!(first, PathEl::MoveTo(_)) || *last != PathEl::Close || quads.is_empty() {
        return None;
    }
    let PathEl::MoveTo(start) = *first else {
        return None;
    };
    let (mut x0, mut y0, mut x1, mut y1) = (start.x, start.y, start.x, start.y);
    for el in quads {
        let PathEl::QuadTo(_, p) = *el else {
            return None;
        };
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let rect = Rect::new(x0, y0, x1 - x0, y1 - y0);
    let same = |a: Point, b: Point| (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6;
    let again = Path::ellipse(rect);
    let matches = again.els.len() == path.els.len()
        && again.els.iter().zip(&path.els).all(|(a, b)| match (a, b) {
            (PathEl::MoveTo(a), PathEl::MoveTo(b)) => same(*a, *b),
            (PathEl::QuadTo(a1, a2), PathEl::QuadTo(b1, b2)) => same(*a1, *b1) && same(*a2, *b2),
            (PathEl::Close, PathEl::Close) => true,
            _ => false,
        });
    matches.then_some(rect)
}

/// True when a fill written as `value` (the style's own text; `None` for the
/// default fill) is one draw.io fills solid under `fillStyle=auto`: white written
/// as `#ffffff` in either case, which is also what the default fill is. Other
/// spellings of white are hatched, because draw.io compares the text.
pub(crate) fn background_fill(value: Option<&str>) -> bool {
    let Some(mut v) = value.map(str::trim) else {
        return true;
    };
    if let Some(inner) = v
        .strip_prefix("light-dark(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        v = inner.split(',').next().unwrap_or("").trim();
    }
    v == "default" || v.eq_ignore_ascii_case("#ffffff")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_is_the_hash_of_the_id() {
        // ((1 << 5) - 1 + 'a') = 128, then (128 << 5) - 128 + 'b' = 4066.
        assert_eq!(seed(""), 1);
        assert_eq!(seed("a"), 128);
        assert_eq!(seed("ab"), 4066);
        // Wraps in 32 bits like the original's `<< 0`.
        assert_eq!(seed("kQxYq3-V3T0aBcDeFgHi-12"), {
            let mut s: i64 = 1;
            for b in "kQxYq3-V3T0aBcDeFgHi-12".bytes() {
                s = ((s << 5) - s + i64::from(b)) as i32 as i64;
            }
            s as i32
        });
    }

    #[test]
    fn only_a_zero_switches_sketch_off() {
        assert!(wanted(&Style::parse("sketch=1;")));
        assert!(wanted(&Style::parse("sketch=2;")));
        assert!(wanted(&Style::parse("sketch=yes;")));
        assert!(!wanted(&Style::parse("sketch=0;")));
        assert!(!wanted(&Style::parse("sketch=0.0;")));
        assert!(!wanted(&Style::parse("rounded=1;")));
        assert!(Sketch::new(
            "a",
            &Style::parse("sketch=1;sketchStyle=comic;"),
            (1.0, 1.0),
        )
        .is_none());
    }

    #[test]
    fn the_view_translate_floors_the_page_origin() {
        assert_eq!(view_shift(None), (0.0, 0.0));
        assert_eq!(
            view_shift(Some(Rect::new(38.9, -2.5, 10.0, 10.0))),
            (-38.0, 3.0)
        );
        assert_eq!(
            view_shift(Some(Rect::new(f64::NAN, 0.0, 1.0, 1.0))),
            (0.0, 0.0)
        );
    }

    #[test]
    fn a_corner_painter_gets_coordinates_from_the_corner_less_the_translate() {
        let mut s = Sketch::new("a", &Style::parse("sketch=1;"), (10.0, 10.0)).unwrap();
        assert_eq!(s.shift, (0.0, 0.0));
        s.set_local(Some((Point::new(43.0, 47.0), (-38.0, -40.0))));
        assert_eq!(s.shift, (-5.0, -7.0));
        s.set_local(None);
        assert_eq!(s.shift, (0.0, 0.0));
    }

    #[test]
    fn backgrounds_are_compared_as_text() {
        assert!(background_fill(None));
        assert!(background_fill(Some("default")));
        assert!(background_fill(Some("#FFFFFF")));
        assert!(background_fill(Some("light-dark(#ffffff, #121212)")));
        assert!(!background_fill(Some("#fff")));
        assert!(!background_fill(Some("white")));
        assert!(!background_fill(Some("#dae8fc")));
    }

    #[test]
    fn huge_fills_are_limited() {
        let s = Sketch::new(
            "a",
            &Style::parse("sketch=1;hachureGap=0.2;"),
            (150_000.0, 100_000.0),
        )
        .unwrap();
        let mut o = s.options.clone();
        s.limit_fill(&mut o);
        assert_eq!(o.fill_style, FillStyle::Solid);
        let s = Sketch::new(
            "a",
            &Style::parse("sketch=1;hachureGap=0.2;"),
            (60_000.0, 40_000.0),
        )
        .unwrap();
        let mut o = s.options.clone();
        s.limit_fill(&mut o);
        assert_eq!(o.hachure_gap, 1.0);
    }
}
