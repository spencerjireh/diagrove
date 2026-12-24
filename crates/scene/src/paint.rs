// Ported from jgraph/drawio src/main/webapp/mxgraph/src/shape/mxShape.js
// (paint, getShadowStyle, augmentShadowBoundingBox),
// src/main/webapp/mxgraph/src/util/mxSvgCanvas2D.js (getCurrentStrokeWidth,
// createDashPattern, createSvgGradient, updateStroke) and
// src/main/webapp/js/grapheditor/Graph.js (shadow constants)
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Paint attributes of display-list items beyond a flat fill and stroke: gradients,
//! shadows, line caps and joins (docs/specs/05-rendering-and-text.md, "Paint").

use diagrove_geom::{Affine, Path, PathEl, Point, Rect};
use diagrove_style::{Color, ColorValue, Style};

use crate::Stroke;

/// How the ends of an open stroke are drawn (`linecap`; draw.io's `flat` is butt).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// How the corners of a stroke are drawn (`linejoin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// The shape of a gradient in its unit square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GradientKind {
    /// From `from` to `to`, both in the unit square.
    Linear { from: Point, to: Point },
    /// From the centre of the unit square to the circle touching its sides.
    Radial,
}

/// A two-colour gradient fill. It replaces the item's plain fill colour, which
/// stays set to the start colour for code that only needs to know a fill exists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    /// Colour at the start, with the fill's opacity in its alpha.
    pub start: Color,
    /// Colour at the end, with the fill's opacity in its alpha.
    pub end: Color,
    /// Maps the unit square to page coordinates: the bounding box of the painted
    /// outline, then the shape's flips and rotation. The gradient turns with the
    /// shape, as an SVG `objectBoundingBox` gradient under a transform does.
    pub unit_to_page: Affine,
}

/// A drop shadow of a whole cell: the coverage of everything the cell paints
/// (not its label), moved, blurred and tinted, drawn underneath it. Consecutive
/// items of one element with the same shadow cast it together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub dx: f64,
    pub dy: f64,
    /// The blur length of CSS `drop-shadow`, which the reference browser uses as
    /// the standard deviation of the blur.
    pub blur: f64,
    /// Shadow colour with its opacity in the alpha.
    pub color: Color,
}

/// The extent of a cell's shadow, which draw.io adds to the cell's bounding box
/// whether or not anything is painted (mxShape.augmentShadowBoundingBox).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShadowExtent {
    pub dx: f64,
    pub dy: f64,
    pub blur: f64,
}

impl ShadowExtent {
    /// `bbox` grown by the shadow: twice the blur on every side, and the offset on
    /// the side the shadow falls to, rounded up to whole pixels.
    pub(crate) fn augment(&self, bbox: Rect) -> Rect {
        let mut b = bbox;
        if self.dx < 0.0 {
            b.x += self.dx;
            b.width -= self.dx;
        }
        if self.dy < 0.0 {
            b.y += self.dy;
            b.height -= self.dy;
        }
        let mut b = b.grow(self.blur.max(0.0) * 2.0);
        b.width += self.dx.max(0.0).ceil();
        b.height += self.dy.max(0.0).ceil();
        b
    }
}

/// The second colour and direction of a gradient fill, before it is fitted to an
/// outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GradientSpec {
    pub end: Color,
    pub kind: GradientKind,
}

/// Paint attributes of a cell, resolved from its style
/// (mxShape.apply, configureCanvas; mxSvgCanvas2D.updateFill, updateStroke).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paint {
    /// Fill colour with the fill's opacity in its alpha.
    pub fill: Option<Color>,
    pub gradient: Option<GradientSpec>,
    pub stroke: Option<Stroke>,
    pub shadow: Option<Shadow>,
    pub shadow_extent: Option<ShadowExtent>,
    /// `glass=1`.
    pub glass: bool,
    /// `opacity` times `fillOpacity`, in `0.0..=1.0`.
    pub fill_opacity: f64,
}

/// The width a stroke is drawn with: the style value rounded to two decimals, and
/// at least 0.1 (mxSvgCanvas2D.getCurrentStrokeWidth with the editor's
/// `minSvgStrokeWidth`). A `strokeWidth=0` line is therefore a faint hairline.
pub(crate) fn stroke_width(style: &Style) -> f64 {
    let raw = style.f64_or("strokeWidth", 1.0);
    ((raw * 100.0).round() / 100.0).max(0.1)
}

/// The length the reference rasteriser measures for a unit vector turned by
/// `rotation` degrees: its longer component plus half its shorter one, a cheap
/// overestimate of the true length 1. A stroke is drawn as a hairline when its
/// width times this is at most one pixel.
pub(crate) fn hairline_factor(rotation: f64) -> f64 {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (a, b) = (sin.abs(), cos.abs());
    // Whole quarter turns are exact; their sine or cosine is not quite zero.
    let (long, short) = if a > b { (a, b) } else { (b, a) };
    if short < 1e-9 || !long.is_finite() {
        1.0
    } else {
        long + short / 2.0
    }
}

impl Paint {
    pub(crate) fn resolve(
        style: &Style,
        default_fill: Option<Color>,
        default_stroke: Option<Color>,
    ) -> Paint {
        let percent = |key: &str| (style.f64_or(key, 100.0) / 100.0).clamp(0.0, 1.0);
        let opacity = percent("opacity");
        let fill_opacity = opacity * percent("fillOpacity");
        let stroke_opacity = opacity * percent("strokeOpacity");

        let fill = style
            .color("fillColor")
            .map_or(default_fill, |c| c.resolve_fill(default_fill))
            .map(|c| c.with_opacity(fill_opacity));
        let stroke_color = style
            .color("strokeColor")
            .map_or(default_stroke, |c| c.resolve_stroke(default_stroke))
            .map(|c| c.with_opacity(stroke_opacity));

        // A gradient needs a fill colour to start from.
        let gradient = match (fill, style.color("gradientColor")) {
            (Some(_), Some(ColorValue::Color(end))) => Some(end),
            // Not a colour: an invalid stop colour is black.
            (Some(_), Some(ColorValue::Unknown)) => Some(Color::BLACK),
            _ => None,
        }
        .map(|end| {
            let at = |x: f64, y: f64| Point::new(x, y);
            let kind = match style.get("gradientDirection").map(str::trim) {
                Some("radial") => GradientKind::Radial,
                Some("north") => GradientKind::Linear {
                    from: at(0.0, 1.0),
                    to: at(0.0, 0.0),
                },
                Some("east") => GradientKind::Linear {
                    from: at(0.0, 0.0),
                    to: at(1.0, 0.0),
                },
                Some("west") => GradientKind::Linear {
                    from: at(1.0, 0.0),
                    to: at(0.0, 0.0),
                },
                _ => GradientKind::Linear {
                    from: at(0.0, 0.0),
                    to: at(0.0, 1.0),
                },
            };
            GradientSpec {
                end: end.with_opacity(fill_opacity),
                kind,
            }
        });

        // Dash lengths scale with the stroke width as written, not as drawn, and
        // are rounded to two decimals (mxSvgCanvas2D.createDashPattern).
        let dash = if style.flag("dashed", false) {
            let factor = if style.flag("fixDash", false) {
                1.0
            } else {
                style.f64_or("strokeWidth", 1.0)
            };
            let pattern: Vec<f64> = style
                .get("dashPattern")
                .unwrap_or("3 3")
                .split(' ')
                .filter_map(|v| v.trim().parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .map(|v| (v * factor * 100.0).round() / 100.0)
                .collect();
            // SVG draws a solid line for a pattern with a negative value or
            // without a positive one.
            if pattern.iter().any(|v| *v < 0.0) || pattern.iter().all(|v| *v <= 0.0) {
                Vec::new()
            } else {
                pattern
            }
        } else {
            Vec::new()
        };

        let cap = match style.get("linecap").map(str::trim) {
            Some("round") => LineCap::Round,
            Some("square") => LineCap::Square,
            _ => LineCap::Butt,
        };
        let join = match style.get("linejoin").map(str::trim) {
            Some("round") => LineJoin::Round,
            Some("bevel") => LineJoin::Bevel,
            _ => LineJoin::Miter,
        };
        // SVG ignores a miter limit below one.
        let miter_limit = style
            .f64("miterlimit")
            .filter(|v| *v >= 1.0)
            .unwrap_or(10.0);

        let (shadow, shadow_extent) = if style.flag("shadow", false) {
            let extent = ShadowExtent {
                dx: style.f64_or("shadowOffsetX", 2.0),
                dy: style.f64_or("shadowOffsetY", 3.0),
                blur: style.f64_or("shadowBlur", 2.0),
            };
            let alpha = (style.f64_or("shadowOpacity", 25.0) / 100.0).clamp(0.0, 1.0);
            let color = match style.color("shadowColor") {
                None | Some(ColorValue::Default) => Some(Color::BLACK),
                Some(ColorValue::Color(c)) => Some(c),
                // The filter is not a valid one and casts nothing.
                Some(ColorValue::None | ColorValue::Unknown) => None,
            };
            let shadow = color.filter(|_| extent.blur >= 0.0).map(|c| Shadow {
                dx: extent.dx,
                dy: extent.dy,
                blur: extent.blur,
                color: c.with_opacity(alpha),
            });
            (shadow, Some(extent))
        } else {
            (None, None)
        };

        Paint {
            fill,
            gradient,
            stroke: stroke_color.map(|color| Stroke {
                color,
                width: stroke_width(style),
                dash,
                cap,
                join,
                miter_limit,
                hairline_factor: 1.0,
            }),
            shadow,
            shadow_extent,
            glass: style.flag("glass", false),
            fill_opacity,
        }
    }

    /// The fill of an outline painted with this paint: its colour and, for a
    /// gradient fill, the gradient fitted to the outline's bounding box. `outline`
    /// is in the cell's own coordinates and `transform` takes it to the page.
    /// An outline without area has no bounding box to fit a gradient to and is
    /// not filled, as in SVG.
    pub(crate) fn fill_of(
        &self,
        outline: &Path,
        transform: &Affine,
    ) -> (Option<Color>, Option<Gradient>) {
        let (Some(fill), Some(spec)) = (self.fill, self.gradient) else {
            return (self.fill, None);
        };
        match unit_to_page(outline, transform) {
            Some(unit_to_page) => (
                Some(fill),
                Some(Gradient {
                    kind: spec.kind,
                    start: fill,
                    end: spec.end,
                    unit_to_page,
                }),
            ),
            None => (None, None),
        }
    }

    /// The fill of the `glass=1` highlight over `outline`: white, fading from 90%
    /// to 10% opacity from the top of the outline to its bottom
    /// (mxShape.paintGlassEffect).
    pub(crate) fn glass_fill(&self, outline: &Path, transform: &Affine) -> Option<Gradient> {
        let unit_to_page = unit_to_page(outline, transform)?;
        Some(Gradient {
            kind: GradientKind::Linear {
                from: Point::new(0.0, 0.0),
                to: Point::new(0.0, 1.0),
            },
            start: Color::WHITE.with_opacity(0.9 * self.fill_opacity),
            end: Color::WHITE.with_opacity(0.1 * self.fill_opacity),
            unit_to_page,
        })
    }
}

/// The map from the unit square to the bounding box of `outline`, then through
/// `transform`. `None` when the box has no area.
fn unit_to_page(outline: &Path, transform: &Affine) -> Option<Affine> {
    let b = tight_bounds(outline)?;
    if !(b.width > 0.0 && b.height > 0.0 && b.width.is_finite() && b.height.is_finite()) {
        return None;
    }
    Some(
        Affine::scale(b.width, b.height)
            .then(&Affine::translate(b.x, b.y))
            .then(transform),
    )
}

/// The bounding box of the outline itself: curves are measured at their extremes,
/// not at their control points. This is the box an SVG `objectBoundingBox`
/// gradient is fitted to.
pub(crate) fn tight_bounds(path: &Path) -> Option<Rect> {
    let mut lo = Point::new(f64::INFINITY, f64::INFINITY);
    let mut hi = Point::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut add = |p: Point| {
        lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
    };
    let mut last = Point::ZERO;
    let mut start = Point::ZERO;
    for el in &path.els {
        match *el {
            PathEl::MoveTo(p) => {
                add(p);
                last = p;
                start = p;
            }
            PathEl::LineTo(p) => {
                add(p);
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                add(p);
                for axis in 0..2 {
                    let (a, b, d) = (coord(last, axis), coord(c, axis), coord(p, axis));
                    let denom = a - 2.0 * b + d;
                    let t = (a - b) / denom;
                    if denom != 0.0 && t > 0.0 && t < 1.0 {
                        let u = 1.0 - t;
                        add(Point::new(
                            u * u * last.x + 2.0 * u * t * c.x + t * t * p.x,
                            u * u * last.y + 2.0 * u * t * c.y + t * t * p.y,
                        ));
                    }
                }
                last = p;
            }
            PathEl::CubicTo(c1, c2, p) => {
                add(p);
                for axis in 0..2 {
                    let (p0, p1, p2, p3) = (
                        coord(last, axis),
                        coord(c1, axis),
                        coord(c2, axis),
                        coord(p, axis),
                    );
                    // Derivative: a t^2 + b t + c.
                    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
                    let b = 2.0 * (p0 - 2.0 * p1 + p2);
                    let c = p1 - p0;
                    let mut roots = [f64::NAN; 2];
                    if a.abs() < 1e-12 {
                        if b != 0.0 {
                            roots[0] = -c / b;
                        }
                    } else {
                        let disc = b * b - 4.0 * a * c;
                        if disc >= 0.0 {
                            let root = disc.sqrt();
                            roots = [(-b + root) / (2.0 * a), (-b - root) / (2.0 * a)];
                        }
                    }
                    for t in roots {
                        if t > 0.0 && t < 1.0 {
                            let u = 1.0 - t;
                            let (b0, b1, b2, b3) =
                                (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                            add(Point::new(
                                b0 * last.x + b1 * c1.x + b2 * c2.x + b3 * p.x,
                                b0 * last.y + b1 * c1.y + b2 * c2.y + b3 * p.y,
                            ));
                        }
                    }
                }
                last = p;
            }
            PathEl::Close => last = start,
        }
    }
    (lo.x <= hi.x && lo.y <= hi.y).then(|| Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y))
}

fn coord(p: Point, axis: usize) -> f64 {
    if axis == 0 {
        p.x
    } else {
        p.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolve(style: &str) -> Paint {
        Paint::resolve(&Style::parse(style), Some(Color::WHITE), Some(Color::BLACK))
    }

    #[test]
    fn stroke_width_is_rounded_and_never_below_a_tenth() {
        let width = |s: &str| resolve(s).stroke.unwrap().width;
        assert_eq!(width(""), 1.0);
        assert_eq!(width("strokeWidth=0;"), 0.1);
        assert_eq!(width("strokeWidth=-3;"), 0.1);
        assert_eq!(width("strokeWidth=0.3;"), 0.3);
        assert_eq!(width("strokeWidth=2.456;"), 2.46);
        assert_eq!(width("strokeWidth=abc;"), 1.0);
    }

    #[test]
    fn dashes_scale_with_the_written_stroke_width() {
        let dash = |s: &str| resolve(s).stroke.unwrap().dash;
        assert_eq!(dash("dashed=1;"), vec![3.0, 3.0]);
        assert_eq!(dash("dashed=1;strokeWidth=0.5;"), vec![1.5, 1.5]);
        assert_eq!(dash("dashed=1;strokeWidth=3;"), vec![9.0, 9.0]);
        assert_eq!(dash("dashed=1;strokeWidth=3;fixDash=1;"), vec![3.0, 3.0]);
        assert_eq!(
            dash("dashed=1;strokeWidth=2;dashPattern=1 2;"),
            vec![2.0, 4.0]
        );
        assert_eq!(dash("dashed=1;dashPattern=1 x 4;"), vec![1.0, 4.0]);
        // No positive length, or a negative one: a solid line.
        assert!(dash("dashed=1;strokeWidth=0;").is_empty());
        assert!(dash("dashed=1;dashPattern=0 0;").is_empty());
        assert!(dash("dashed=1;dashPattern=4 -2;").is_empty());
        assert!(dash("dashPattern=1 2;").is_empty());
    }

    #[test]
    fn colours_that_are_not_colours() {
        let p = resolve("fillColor=bogus;strokeColor=bogus;");
        assert_eq!(p.fill, Some(Color::BLACK));
        assert!(p.stroke.is_none());
        let p = resolve("fillColor=default;strokeColor=default;");
        assert_eq!(p.fill, Some(Color::WHITE));
        assert_eq!(p.stroke.unwrap().color, Color::BLACK);
        let p = resolve("fillColor=none;strokeColor=none;");
        assert!(p.fill.is_none() && p.stroke.is_none());
    }

    #[test]
    fn opacity_multiplies_into_fill_and_stroke() {
        let p = resolve("opacity=50;fillOpacity=50;strokeOpacity=20;gradientColor=#000000;");
        assert_eq!(p.fill.unwrap().a, 64);
        assert_eq!(p.stroke.unwrap().color.a, 26);
        assert_eq!(p.gradient.unwrap().end.a, 64);
        assert_eq!(p.fill_opacity, 0.25);
    }

    #[test]
    fn gradient_directions() {
        let kind = |s: &str| resolve(s).gradient.map(|g| g.kind);
        let line = |x0: f64, y0: f64, x1: f64, y1: f64| {
            Some(GradientKind::Linear {
                from: Point::new(x0, y0),
                to: Point::new(x1, y1),
            })
        };
        assert_eq!(kind("gradientColor=#ff0000;"), line(0.0, 0.0, 0.0, 1.0));
        assert_eq!(
            kind("gradientColor=#ff0000;gradientDirection=north;"),
            line(0.0, 1.0, 0.0, 0.0)
        );
        assert_eq!(
            kind("gradientColor=#ff0000;gradientDirection=east;"),
            line(0.0, 0.0, 1.0, 0.0)
        );
        assert_eq!(
            kind("gradientColor=#ff0000;gradientDirection=west;"),
            line(1.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            kind("gradientColor=#ff0000;gradientDirection=radial;"),
            Some(GradientKind::Radial)
        );
        assert_eq!(kind("gradientColor=none;"), None);
        assert_eq!(kind("fillColor=none;gradientColor=#ff0000;"), None);
        assert_eq!(kind(""), None);
    }

    #[test]
    fn gradient_is_fitted_to_the_outline_and_turns_with_it() {
        let p = resolve("fillColor=#ffffff;gradientColor=#000000;");
        let outline = Path::rect(Rect::new(10.0, 20.0, 100.0, 50.0));
        let (fill, gradient) = p.fill_of(&outline, &Affine::IDENTITY);
        assert_eq!(fill, Some(Color::WHITE));
        let m = gradient.unwrap().unit_to_page;
        assert_eq!(m.apply(Point::new(0.0, 0.0)), Point::new(10.0, 20.0));
        assert_eq!(m.apply(Point::new(1.0, 1.0)), Point::new(110.0, 70.0));

        let turn = Affine::rotate_around(90.0, Point::new(60.0, 45.0));
        let m = p.fill_of(&outline, &turn).1.unwrap().unit_to_page;
        let top_left = m.apply(Point::new(0.0, 0.0));
        assert!((top_left.x - 85.0).abs() < 1e-9 && (top_left.y + 5.0).abs() < 1e-9);

        // A line has no box to fit the gradient to: nothing is filled.
        let mut line = Path::new();
        line.move_to(0.0, 5.0).line_to(40.0, 5.0);
        assert_eq!(p.fill_of(&line, &Affine::IDENTITY), (None, None));
    }

    #[test]
    fn shadow_defaults_and_bounds() {
        let p = resolve("shadow=1;");
        let s = p.shadow.unwrap();
        assert_eq!((s.dx, s.dy, s.blur), (2.0, 3.0, 2.0));
        assert_eq!(s.color, Color::BLACK.with_opacity(0.25));
        let b = p
            .shadow_extent
            .unwrap()
            .augment(Rect::new(40.0, 40.0, 120.0, 60.0));
        assert_eq!(b, Rect::new(36.0, 36.0, 130.0, 71.0));

        let p = resolve(
            "shadow=1;shadowOffsetX=-5;shadowOffsetY=0;shadowBlur=0;shadowColor=#ff0000;shadowOpacity=50;",
        );
        let s = p.shadow.unwrap();
        assert_eq!(s.color, Color::rgb(255, 0, 0).with_opacity(0.5));
        let b = p
            .shadow_extent
            .unwrap()
            .augment(Rect::new(40.0, 40.0, 120.0, 60.0));
        assert_eq!(b, Rect::new(35.0, 40.0, 125.0, 60.0));

        assert!(resolve("shadow=0;").shadow.is_none());
        assert!(resolve("").shadow_extent.is_none());
    }

    #[test]
    fn hairline_factor_grows_with_the_turn() {
        assert_eq!(hairline_factor(0.0), 1.0);
        assert_eq!(hairline_factor(90.0), 1.0);
        assert_eq!(hairline_factor(-180.0), 1.0);
        assert!((hairline_factor(30.0) - 1.116_025).abs() < 1e-6);
        assert!((hairline_factor(45.0) - 1.060_660).abs() < 1e-6);
        assert_eq!(hairline_factor(f64::NAN), 1.0);
    }

    #[test]
    fn caps_joins_and_miter_limit() {
        let s = resolve("linecap=round;linejoin=bevel;miterlimit=4;")
            .stroke
            .unwrap();
        assert_eq!(
            (s.cap, s.join, s.miter_limit),
            (LineCap::Round, LineJoin::Bevel, 4.0)
        );
        let s = resolve("linecap=flat;linejoin=miter;miterlimit=0.5;")
            .stroke
            .unwrap();
        assert_eq!(
            (s.cap, s.join, s.miter_limit),
            (LineCap::Butt, LineJoin::Miter, 10.0)
        );
    }

    #[test]
    fn tight_bounds_measure_the_curve_not_its_control_points() {
        // A quadratic from (0, 0) to (10, 0) through control (5, 10) peaks at y = 5.
        let mut p = Path::new();
        p.move_to(0.0, 0.0).quad_to(5.0, 10.0, 10.0, 0.0);
        assert_eq!(tight_bounds(&p), Some(Rect::new(0.0, 0.0, 10.0, 5.0)));
        let e = tight_bounds(&Path::ellipse(Rect::new(10.0, 20.0, 80.0, 40.0))).unwrap();
        assert!((e.x - 10.0).abs() < 1e-9 && (e.width - 80.0).abs() < 1e-9);
        assert!((e.y - 20.0).abs() < 1e-9 && (e.height - 40.0).abs() < 1e-9);
        assert_eq!(tight_bounds(&Path::new()), None);
    }
}
