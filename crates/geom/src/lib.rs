//! Geometry primitives shared by every other crate: points, rectangles, affine
//! transforms and vector paths.

use std::ops::{Add, Mul, Sub};

/// Control-point distance for approximating a quarter circle with a cubic Bezier.
pub const KAPPA: f64 = 0.552_284_749_830_793_6;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    /// Rotates this point by `degrees` clockwise (screen coordinates) around `center`.
    pub fn rotate_around(self, degrees: f64, center: Point) -> Point {
        if degrees == 0.0 {
            return self;
        }
        let (sin, cos) = degrees.to_radians().sin_cos();
        let dx = self.x - center.x;
        let dy = self.y - center.y;
        // The turned offset is summed before the centre is added, as the reference
        // does (mxUtils.getRotatedPoint): for a quarter turn the stray 1e-17 of the
        // cosine then vanishes instead of pulling a whole coordinate just under it.
        Point::new(
            (dx * cos - dy * sin) + center.x,
            (dx * sin + dy * cos) + center.y,
        )
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, rhs: Point) -> Point {
        Point::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, rhs: Point) -> Point {
        Point::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, rhs: f64) -> Point {
        Point::new(self.x * rhs, self.y * rhs)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        let x = a.x.min(b.x);
        let y = a.y.min(b.y);
        Self::new(x, y, (a.x - b.x).abs(), (a.y - b.y).abs())
    }

    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn origin(&self) -> Point {
        Point::new(self.x, self.y)
    }

    /// Grows the rectangle by `amount` on every side.
    pub fn grow(&self, amount: f64) -> Rect {
        Rect::new(
            self.x - amount,
            self.y - amount,
            self.width + 2.0 * amount,
            self.height + 2.0 * amount,
        )
    }

    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Rect::new(x, y, r - x, b - y)
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }

    /// Bounding box of this rectangle after rotating it by `degrees` around its centre.
    pub fn rotated_bounds(&self, degrees: f64) -> Rect {
        self.rotated_bounds_around(degrees, self.center())
    }

    /// Bounding box of this rectangle after rotating it by `degrees` around `c`.
    pub fn rotated_bounds_around(&self, degrees: f64, c: Point) -> Rect {
        if degrees == 0.0 {
            return *self;
        }
        let corners = [
            Point::new(self.x, self.y),
            Point::new(self.right(), self.y),
            Point::new(self.right(), self.bottom()),
            Point::new(self.x, self.bottom()),
        ];
        let mut out: Option<Rect> = None;
        for p in corners {
            let q = p.rotate_around(degrees, c);
            let r = Rect::new(q.x, q.y, 0.0, 0.0);
            out = Some(out.map_or(r, |o| o.union(&r)));
        }
        out.unwrap_or(*self)
    }
}

/// A 2D affine transform: `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn translate(dx: f64, dy: f64) -> Self {
        Affine {
            e: dx,
            f: dy,
            ..Self::IDENTITY
        }
    }

    pub fn scale(sx: f64, sy: f64) -> Self {
        Affine {
            a: sx,
            d: sy,
            ..Self::IDENTITY
        }
    }

    /// Clockwise rotation in screen coordinates around `center`.
    pub fn rotate_around(degrees: f64, center: Point) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Affine {
            a: cos,
            b: sin,
            c: -sin,
            d: cos,
            e: center.x - center.x * cos + center.y * sin,
            f: center.y - center.x * sin - center.y * cos,
        }
    }

    /// Returns the transform that applies `self` first and `next` second.
    pub fn then(&self, next: &Affine) -> Affine {
        Affine {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            e: next.a * self.e + next.c * self.f + next.e,
            f: next.b * self.e + next.d * self.f + next.f,
        }
    }

    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathEl {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

/// How far, in pixels, the pieces of a conic may be from it when it is cut up for
/// filling: the reference rasteriser's tolerance.
const RASTER_TOLERANCE: f64 = 0.25;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub els: Vec<PathEl>,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.els.is_empty()
    }

    pub fn move_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.els.push(PathEl::MoveTo(Point::new(x, y)));
        self
    }

    pub fn line_to(&mut self, x: f64, y: f64) -> &mut Self {
        self.els.push(PathEl::LineTo(Point::new(x, y)));
        self
    }

    pub fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) -> &mut Self {
        self.els
            .push(PathEl::QuadTo(Point::new(cx, cy), Point::new(x, y)));
        self
    }

    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) -> &mut Self {
        self.els.push(PathEl::CubicTo(c1, c2, p));
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.els.push(PathEl::Close);
        self
    }

    pub fn extend(&mut self, other: &Path) {
        self.els.extend_from_slice(&other.els);
    }

    pub fn rect(r: Rect) -> Path {
        let mut p = Path::new();
        p.move_to(r.x, r.y)
            .line_to(r.right(), r.y)
            .line_to(r.right(), r.bottom())
            .line_to(r.x, r.bottom())
            .close();
        p
    }

    /// Appends the conic section (rational quadratic) from the current point `from`
    /// through control point `c` to `p` with weight `w`, as quadratic curves.
    ///
    /// The reference browser's rasteriser draws circular and elliptical arcs as
    /// conics and turns each into `2^n` quadratics before painting, with the
    /// smallest `n` (at most 5) that keeps them within a quarter of a pixel of the
    /// arc; the same is done here so that arcs land on the same pixels. The error
    /// bound is from M. Floater, "High order approximation of conic sections by
    /// quadratic splines" (1993); the pieces come from halving the conic.
    pub fn conic_to(&mut self, from: Point, c: Point, p: Point, w: f64) -> &mut Self {
        self.conic_within(from, c, p, w, RASTER_TOLERANCE, 5)
    }

    fn conic_within(
        &mut self,
        from: Point,
        c: Point,
        p: Point,
        w: f64,
        tolerance: f64,
        max_halvings: u32,
    ) -> &mut Self {
        let a = w - 1.0;
        let k = a / (4.0 * (2.0 + a));
        let x = k * (from.x - 2.0 * c.x + p.x);
        let y = k * (from.y - 2.0 * c.y + p.y);
        let mut error = x.hypot(y);
        let mut halvings = 0;
        while halvings < max_halvings && error > tolerance {
            error *= 0.25;
            halvings += 1;
        }
        if !(w.is_finite() && error.is_finite()) {
            // Not a usable conic: keep the corner.
            self.line_to(c.x, c.y);
            self.line_to(p.x, p.y);
            return self;
        }
        self.conic_pieces(from, c, p, w, halvings);
        self
    }

    fn conic_pieces(&mut self, from: Point, c: Point, p: Point, w: f64, halvings: u32) {
        if halvings == 0 {
            self.quad_to(c.x, c.y, p.x, p.y);
            return;
        }
        // Halving a conic at its middle parameter.
        let scale = 1.0 / (1.0 + w);
        let wc = c * w;
        let mid = (from + wc * 2.0 + p) * (scale * 0.5);
        let half_w = (0.5 + w * 0.5).sqrt();
        // The new points lie within the box of the old ones; rounding must not
        // put them a hair outside it, or a rounded rectangle would outgrow its
        // rectangle.
        let within = |q: Point| {
            Point::new(
                q.x.clamp(from.x.min(c.x).min(p.x), from.x.max(c.x).max(p.x)),
                q.y.clamp(from.y.min(c.y).min(p.y), from.y.max(c.y).max(p.y)),
            )
        };
        let mid = within(mid);
        self.conic_pieces(from, within((from + wc) * scale), mid, half_w, halvings - 1);
        self.conic_pieces(mid, within((wc + p) * scale), p, half_w, halvings - 1);
    }

    /// Rectangle with circular corners of radius `radius`, clamped to half the sides.
    /// Drawn as SVG draws a `rect` element with `rx`: from the left end of the top
    /// side clockwise, each corner a quarter-circle conic.
    pub fn rounded_rect(r: Rect, radius: f64) -> Path {
        Path::rounded_rect_within(r, radius, RASTER_TOLERANCE, 5)
    }

    fn rounded_rect_within(r: Rect, radius: f64, tolerance: f64, halvings: u32) -> Path {
        let rad = radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
        if rad <= 0.0 {
            return Path::rect(r);
        }
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        let at = Point::new;
        let mut p = Path::new();
        p.move_to(x0 + rad, y0).line_to(x1 - rad, y0);
        p.conic_within(
            at(x1 - rad, y0),
            at(x1, y0),
            at(x1, y0 + rad),
            w,
            tolerance,
            halvings,
        );
        p.line_to(x1, y1 - rad);
        p.conic_within(
            at(x1, y1 - rad),
            at(x1, y1),
            at(x1 - rad, y1),
            w,
            tolerance,
            halvings,
        );
        p.line_to(x0 + rad, y1);
        p.conic_within(
            at(x0 + rad, y1),
            at(x0, y1),
            at(x0, y1 - rad),
            w,
            tolerance,
            halvings,
        );
        p.line_to(x0, y0 + rad);
        p.conic_within(
            at(x0, y0 + rad),
            at(x0, y0),
            at(x0 + rad, y0),
            w,
            tolerance,
            halvings,
        );
        p.close();
        p
    }

    /// An ellipse inscribed in `r`, drawn as SVG draws an `ellipse` element: from
    /// its rightmost point clockwise (down first), each quarter a conic. Where the
    /// outline starts decides where the dashes of a dashed ellipse fall.
    pub fn ellipse(r: Rect) -> Path {
        Path::ellipse_within(r, RASTER_TOLERANCE, 5)
    }

    fn ellipse_within(r: Rect, tolerance: f64, halvings: u32) -> Path {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let c = r.center();
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        let at = Point::new;
        let (right, bottom, left, top) = (at(x1, c.y), at(c.x, y1), at(x0, c.y), at(c.x, y0));
        let mut p = Path::new();
        p.move_to(right.x, right.y);
        p.conic_within(right, at(x1, y1), bottom, w, tolerance, halvings);
        p.conic_within(bottom, at(x0, y1), left, w, tolerance, halvings);
        p.conic_within(left, at(x0, y0), top, w, tolerance, halvings);
        p.conic_within(top, at(x1, y0), right, w, tolerance, halvings);
        p.close();
        p
    }

    /// Rectangle with circular corners as cubic arcs: the outline a wide stroke of
    /// [`Path::rounded_rect`] follows (see [`Path::stroke_outline`]).
    pub fn rounded_rect_arcs(r: Rect, radius: f64) -> Path {
        let rad = radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
        if rad <= 0.0 {
            return Path::rect(r);
        }
        let k = rad * (1.0 - KAPPA);
        let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
        let at = Point::new;
        let mut p = Path::new();
        p.move_to(x0 + rad, y0).line_to(x1 - rad, y0);
        p.cubic_to(at(x1 - k, y0), at(x1, y0 + k), at(x1, y0 + rad));
        p.line_to(x1, y1 - rad);
        p.cubic_to(at(x1, y1 - k), at(x1 - k, y1), at(x1 - rad, y1));
        p.line_to(x0 + rad, y1);
        p.cubic_to(at(x0 + k, y1), at(x0, y1 - k), at(x0, y1 - rad));
        p.line_to(x0, y0 + rad);
        p.cubic_to(at(x0, y0 + k), at(x0 + k, y0), at(x0 + rad, y0));
        p.close();
        p
    }

    /// An ellipse inscribed in `r` as four cubic arcs, from its leftmost point over
    /// the top: the outline a wide stroke of [`Path::ellipse`] follows (see
    /// [`Path::stroke_outline`]). Label painting uses it for list markers, which
    /// were measured against the reference browser with this form.
    pub fn ellipse_arcs(r: Rect) -> Path {
        let c = r.center();
        let (rx, ry) = (r.width / 2.0, r.height / 2.0);
        let (kx, ky) = (rx * KAPPA, ry * KAPPA);
        let at = Point::new;
        let mut p = Path::new();
        p.move_to(c.x - rx, c.y);
        p.cubic_to(
            at(c.x - rx, c.y - ky),
            at(c.x - kx, c.y - ry),
            at(c.x, c.y - ry),
        );
        p.cubic_to(
            at(c.x + kx, c.y - ry),
            at(c.x + rx, c.y - ky),
            at(c.x + rx, c.y),
        );
        p.cubic_to(
            at(c.x + rx, c.y + ky),
            at(c.x + kx, c.y + ry),
            at(c.x, c.y + ry),
        );
        p.cubic_to(
            at(c.x - kx, c.y + ry),
            at(c.x - rx, c.y + ky),
            at(c.x - rx, c.y),
        );
        p.close();
        p
    }

    /// The outline a wide stroke of this path follows, when that is not the path
    /// itself. The reference rasteriser cuts the arcs of an ellipse or a rounded
    /// rectangle into the coarse pieces of [`Path::conic_to`] to fill them and to
    /// draw them as hairlines, but strokes wider than a pixel along the arcs
    /// themselves. A path made by [`Path::ellipse`] or [`Path::rounded_rect`] is
    /// recognised by its elements and answered with its form in cubic arcs; any
    /// other path is its own stroke outline and gives `None`.
    pub fn stroke_outline(&self) -> Option<Path> {
        let b = self.bounds()?;
        let same = |other: &Path| {
            let near = |a: Point, b: Point| (a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9;
            self.els.len() == other.els.len()
                && self.els.iter().zip(&other.els).all(|pair| match pair {
                    (PathEl::MoveTo(a), PathEl::MoveTo(b))
                    | (PathEl::LineTo(a), PathEl::LineTo(b)) => near(*a, *b),
                    (PathEl::QuadTo(a1, a2), PathEl::QuadTo(b1, b2)) => {
                        near(*a1, *b1) && near(*a2, *b2)
                    }
                    (PathEl::Close, PathEl::Close) => true,
                    _ => false,
                })
        };
        if !self.els.iter().any(|el| matches!(el, PathEl::QuadTo(..))) {
            return None;
        }
        if same(&Path::ellipse(b)) {
            return Some(Path::ellipse_arcs(b));
        }
        if let Some(PathEl::MoveTo(start)) = self.els.first() {
            let radius = start.x - b.x;
            if radius > 0.0 && same(&Path::rounded_rect(b, radius)) {
                return Some(Path::rounded_rect_arcs(b, radius));
            }
        }
        None
    }

    pub fn polygon(points: &[Point], closed: bool) -> Path {
        let mut p = Path::new();
        for (i, pt) in points.iter().enumerate() {
            if i == 0 {
                p.move_to(pt.x, pt.y);
            } else {
                p.line_to(pt.x, pt.y);
            }
        }
        if closed && !points.is_empty() {
            p.close();
        }
        p
    }

    pub fn transformed(&self, t: &Affine) -> Path {
        let els = self
            .els
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(t.apply(p)),
                PathEl::LineTo(p) => PathEl::LineTo(t.apply(p)),
                PathEl::QuadTo(c, p) => PathEl::QuadTo(t.apply(c), t.apply(p)),
                PathEl::CubicTo(c1, c2, p) => PathEl::CubicTo(t.apply(c1), t.apply(c2), t.apply(p)),
                PathEl::Close => PathEl::Close,
            })
            .collect();
        Path { els }
    }

    /// Bounding box of all points including control points. Conservative for curves.
    pub fn bounds(&self) -> Option<Rect> {
        let mut out: Option<Rect> = None;
        let mut add = |p: Point| {
            let r = Rect::new(p.x, p.y, 0.0, 0.0);
            out = Some(out.map_or(r, |o| o.union(&r)));
        };
        for el in &self.els {
            match *el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => add(p),
                PathEl::QuadTo(c, p) => {
                    add(c);
                    add(p);
                }
                PathEl::CubicTo(c1, c2, p) => {
                    add(c1);
                    add(c2);
                    add(p);
                }
                PathEl::Close => {}
            }
        }
        out
    }
}

/// Intersection of the infinite-precision segments `(p0, p1)` and `(p2, p3)`, if they cross.
pub fn segment_intersection(p0: Point, p1: Point, p2: Point, p3: Point) -> Option<Point> {
    let denom = (p3.y - p2.y) * (p1.x - p0.x) - (p3.x - p2.x) * (p1.y - p0.y);
    if denom == 0.0 {
        return None;
    }
    let ua = ((p3.x - p2.x) * (p0.y - p2.y) - (p3.y - p2.y) * (p0.x - p2.x)) / denom;
    let ub = ((p1.x - p0.x) * (p0.y - p2.y) - (p1.y - p0.y) * (p0.x - p2.x)) / denom;
    if (0.0..=1.0).contains(&ua) && (0.0..=1.0).contains(&ub) {
        Some(Point::new(
            p0.x + ua * (p1.x - p0.x),
            p0.y + ua * (p1.y - p0.y),
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotate_quarter_turn_is_clockwise_on_screen() {
        let p = Point::new(1.0, 0.0).rotate_around(90.0, Point::ZERO);
        assert!((p.x - 0.0).abs() < 1e-9 && (p.y - 1.0).abs() < 1e-9);
        let q = Affine::rotate_around(90.0, Point::ZERO).apply(Point::new(1.0, 0.0));
        assert!((q.x - p.x).abs() < 1e-9 && (q.y - p.y).abs() < 1e-9);
    }

    #[test]
    fn affine_then_applies_in_order() {
        let t = Affine::translate(10.0, 0.0).then(&Affine::scale(2.0, 2.0));
        assert_eq!(t.apply(Point::new(1.0, 1.0)), Point::new(22.0, 2.0));
    }

    #[test]
    fn stroke_outline_recognises_ellipses_and_rounded_rectangles() {
        let r = Rect::new(10.5, 20.5, 12.0, 12.0);
        assert_eq!(
            Path::ellipse(r).stroke_outline(),
            Some(Path::ellipse_arcs(r))
        );
        let rect = Rect::new(0.0, 0.0, 20.0, 12.0);
        let rr = Path::rounded_rect(rect, 3.0);
        assert_eq!(
            rr.stroke_outline(),
            Some(Path::rounded_rect_arcs(rect, 3.0))
        );
        assert_eq!(Path::rounded_rect_arcs(rect, 3.0).bounds(), rr.bounds());
        assert_eq!(Path::rect(r).stroke_outline(), None);
        let mut other = Path::ellipse(r);
        other.line_to(0.0, 0.0);
        assert_eq!(other.stroke_outline(), None);
        let large = Rect::new(0.0, 0.0, 120.0, 80.0);
        assert_eq!(
            Path::ellipse(large).stroke_outline(),
            Some(Path::ellipse_arcs(large))
        );
    }

    #[test]
    fn rounded_rect_bounds_match_rect() {
        let r = Rect::new(5.0, 6.0, 40.0, 20.0);
        assert_eq!(Path::rounded_rect(r, 4.0).bounds(), Some(r));
        assert_eq!(Path::ellipse(r).bounds(), Some(r));
    }

    #[test]
    fn segments_intersect() {
        let p = segment_intersection(
            Point::new(0.0, 0.0),
            Point::new(2.0, 2.0),
            Point::new(0.0, 2.0),
            Point::new(2.0, 0.0),
        );
        assert_eq!(p, Some(Point::new(1.0, 1.0)));
    }
}
