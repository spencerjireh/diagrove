// Path recording, corner rounding and arc conversion ported from jgraph/drawio
// src/main/webapp/mxgraph/src/util/mxAbstractCanvas2D.js, mxUtils.js (arcToCurves),
// mxgraph/src/shape/mxShape.js (addPoints) and js/grapheditor/Shapes.js
// (addCurvedPath, getQuadPolar) at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! A recorder with the drawing calls draw.io's shapes use, so that shape code can be
//! ported line by line. Each `fill`, `stroke` or `fill_and_stroke` ends the current
//! path and records one [`Part`].

use diagrove_geom::{Path, Point, Rect};
use diagrove_style::{Color, Style};

use crate::{FillColor, ImageBox, Part, Prim};

pub(crate) struct Canvas {
    parts: Vec<Part>,
    path: Path,
    dx: f64,
    dy: f64,
    last: Point,
    fill_color: Option<FillColor>,
    stroke_color: Option<Color>,
    /// `setStrokeColor(null)`: strokes paint nothing until a colour is set again.
    stroke_off: bool,
    dashed: Option<bool>,
    /// The whole-figure call the current path came from.
    prim: Option<Prim>,
    /// The cell is drawn through draw.io's rough canvas (the sketch style), which
    /// differs from the plain canvas in a few ways the painters can see: `arc_to`
    /// leaves the pen exactly on the arc's end, and a `translate` in the middle of
    /// a path does not move the path's later points.
    rough: bool,
}

/// One segment of a path given to [`Canvas::add_curved_path`]: a line to a point or
/// a quadratic curve through a control point.
#[derive(Clone, Copy)]
pub(crate) enum Seg {
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
}

impl Seg {
    fn end(self) -> Point {
        match self {
            Seg::Line(x, y) | Seg::Quad(_, _, x, y) => Point::new(x, y),
        }
    }
}

impl Canvas {
    pub(crate) fn new() -> Self {
        Canvas {
            parts: Vec::new(),
            path: Path::new(),
            dx: 0.0,
            dy: 0.0,
            last: Point::ZERO,
            fill_color: None,
            stroke_color: None,
            stroke_off: false,
            dashed: None,
            prim: None,
            rough: false,
        }
    }

    /// A canvas for a cell with this style. A sketched cell is drawn through
    /// draw.io's rough canvas, whose `arcTo` leaves the pen exactly on the arc's
    /// end; the plain canvas leaves it on the last curve's computed end, which can
    /// be one rounding step off and split the next quarter arc in two.
    pub(crate) fn for_style(style: &Style) -> Self {
        let mut c = Canvas::new();
        let on = style
            .get("sketch")
            .is_some_and(|v| v.trim().parse::<f64>().ok() != Some(0.0));
        c.rough = on && style.get("sketchStyle") != Some("comic");
        c
    }

    /// Whether the cell is drawn through the rough canvas.
    pub(crate) fn is_rough(&self) -> bool {
        self.rough
    }

    pub(crate) fn finish(self) -> Vec<Part> {
        self.parts
    }

    pub(crate) fn translate(&mut self, dx: f64, dy: f64) {
        self.dx += dx;
        self.dy += dy;
    }

    pub(crate) fn begin(&mut self) {
        self.path = Path::new();
        self.prim = None;
    }

    pub(crate) fn move_to(&mut self, x: f64, y: f64) {
        self.last = Point::new(x, y);
        self.path.move_to(x + self.dx, y + self.dy);
    }

    pub(crate) fn line_to(&mut self, x: f64, y: f64) {
        self.last = Point::new(x, y);
        self.path.line_to(x + self.dx, y + self.dy);
    }

    pub(crate) fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64) {
        self.last = Point::new(x, y);
        self.path
            .quad_to(cx + self.dx, cy + self.dy, x + self.dx, y + self.dy);
    }

    pub(crate) fn curve_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.last = Point::new(x, y);
        let (dx, dy) = (self.dx, self.dy);
        self.path.cubic_to(
            Point::new(x1 + dx, y1 + dy),
            Point::new(x2 + dx, y2 + dy),
            Point::new(x + dx, y + dy),
        );
    }

    /// An elliptical arc from the current point, with SVG's arc parameters
    /// (mxAbstractCanvas2D.arcTo, which draws the curves of mxUtils.arcToCurves).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn arc_to(
        &mut self,
        rx: f64,
        ry: f64,
        angle: f64,
        large_arc: bool,
        sweep: bool,
        x: f64,
        y: f64,
    ) {
        let curves = arc_to_curves(
            self.last.x,
            self.last.y,
            rx,
            ry,
            angle,
            large_arc,
            sweep,
            x,
            y,
        );
        if curves.is_empty() {
            // Degenerate radii: upstream draws nothing and the pen stays; a line keeps
            // the outline closed.
            self.line_to(x, y);
            return;
        }
        for c in curves {
            self.curve_to(c[0], c[1], c[2], c[3], c[4], c[5]);
        }
        if self.rough {
            self.last = Point::new(x, y);
        }
    }

    pub(crate) fn close(&mut self) {
        self.path.close();
    }

    pub(crate) fn rect(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let r = Rect::new(x + self.dx, y + self.dy, w, h);
        self.path = Path::rect(r);
        self.prim = Some(Prim::Rect(r));
    }

    pub(crate) fn roundrect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let rect = Rect::new(x + self.dx, y + self.dy, w, h);
        self.path = Path::rounded_rect(rect, r);
        self.prim = Some(Prim::RoundRect(rect, r));
    }

    pub(crate) fn ellipse(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let r = Rect::new(x + self.dx, y + self.dy, w, h);
        self.path = Path::ellipse(r);
        self.prim = Some(Prim::Ellipse(r));
    }

    /// `setFillColor`: `None` restores the cell's own fill.
    pub(crate) fn set_fill_color(&mut self, color: Option<FillColor>) {
        self.fill_color = color;
    }

    /// `setStrokeColor` with a colour.
    pub(crate) fn set_stroke_color(&mut self, color: Option<Color>) {
        self.stroke_color = color;
        self.stroke_off = false;
    }

    /// `setStrokeColor(null)`.
    pub(crate) fn set_stroke_none(&mut self) {
        self.stroke_off = true;
    }

    /// `setStrokeColor(this.stroke)`.
    pub(crate) fn restore_stroke(&mut self) {
        self.stroke_color = None;
        self.stroke_off = false;
    }

    pub(crate) fn set_dashed(&mut self, dashed: bool) {
        self.dashed = Some(dashed);
    }

    fn push(&mut self, fill: bool, stroke: bool) {
        let path = std::mem::take(&mut self.path);
        let prim = self.prim.take();
        if path.is_empty() {
            return;
        }
        let stroke = stroke && !self.stroke_off;
        let fill = fill && self.fill_color != Some(FillColor::None);
        if !fill && !stroke {
            return;
        }
        self.parts.push(Part {
            path,
            fill,
            stroke,
            fill_color: self.fill_color.filter(|_| fill),
            stroke_color: self.stroke_color.filter(|_| stroke),
            dashed: self.dashed.filter(|_| stroke),
            image: None,
            prim,
            local: false,
        });
    }

    pub(crate) fn fill(&mut self) {
        self.push(true, false);
    }

    pub(crate) fn stroke(&mut self) {
        self.push(false, true);
    }

    pub(crate) fn fill_and_stroke(&mut self) {
        self.push(true, true);
    }

    /// `c.image`: the cell's image in the given box.
    pub(crate) fn image(&mut self, x: f64, y: f64, w: f64, h: f64, aspect: bool) {
        self.parts.push(Part {
            path: Path::new(),
            fill: false,
            stroke: false,
            fill_color: None,
            stroke_color: None,
            dashed: None,
            image: Some(ImageBox {
                rect: Rect::new(x + self.dx, y + self.dy, w, h),
                aspect,
            }),
            prim: None,
            local: false,
        });
    }

    /// mxShape.addPoints: a polyline through `pts`, with corners rounded by
    /// `arc_size` when `rounded`. Corners whose index is in `exclude` stay sharp.
    pub(crate) fn add_points(
        &mut self,
        pts: &[(f64, f64)],
        rounded: bool,
        arc_size: f64,
        close: bool,
        exclude: &[usize],
    ) {
        if pts.is_empty() {
            return;
        }
        let mut pts: Vec<Point> = pts.iter().map(|&(x, y)| Point::new(x, y)).collect();
        let pe = pts[pts.len() - 1];
        // A virtual waypoint in the middle between the start and the end.
        if close && rounded {
            let p0 = pts[0];
            pts.insert(
                0,
                Point::new(pe.x + (p0.x - pe.x) / 2.0, pe.y + (p0.y - pe.y) / 2.0),
            );
        }
        let n = pts.len();
        let mut pt = pts[0];
        let mut i = 1usize;
        self.move_to(pt.x, pt.y);
        let end = if close { n } else { n - 1 };
        while i < end {
            let mut tmp = pts[i % n];
            let mut dx = pt.x - tmp.x;
            let mut dy = pt.y - tmp.y;
            if rounded && (dx != 0.0 || dy != 0.0) && !exclude.contains(&(i - 1)) {
                let mut dist = (dx * dx + dy * dy).sqrt();
                let nx1 = dx * arc_size.min(dist / 2.0) / dist;
                let ny1 = dy * arc_size.min(dist / 2.0) / dist;
                self.line_to(tmp.x + nx1, tmp.y + ny1);

                let mut next = pts[(i + 1) % n];
                while i + 2 < n
                    && (next.x - tmp.x).round() == 0.0
                    && (next.y - tmp.y).round() == 0.0
                {
                    next = pts[(i + 2) % n];
                    i += 1;
                }
                dx = next.x - tmp.x;
                dy = next.y - tmp.y;
                dist = (dx * dx + dy * dy).sqrt().max(1.0);
                let nx2 = dx * arc_size.min(dist / 2.0) / dist;
                let ny2 = dy * arc_size.min(dist / 2.0) / dist;
                let (x2, y2) = (tmp.x + nx2, tmp.y + ny2);
                self.quad_to(tmp.x, tmp.y, x2, y2);
                tmp = Point::new(x2, y2);
            } else {
                self.line_to(tmp.x, tmp.y);
            }
            pt = tmp;
            i += 1;
        }
        if close {
            self.close();
        } else {
            self.line_to(pe.x, pe.y);
        }
    }

    /// Shapes.js addCurvedPath: a closed path from `(x0, y0)` through `segs`, with
    /// the corners between segments rounded when `rounded` and `arc_size > 0`.
    pub(crate) fn add_curved_path(
        &mut self,
        x0: f64,
        y0: f64,
        segs: &[Seg],
        rounded: bool,
        arc_size: f64,
    ) {
        if !rounded || arc_size.is_nan() || arc_size <= 0.0 {
            self.move_to(x0, y0);
            for s in segs {
                match *s {
                    Seg::Line(x, y) => self.line_to(x, y),
                    Seg::Quad(cx, cy, x, y) => self.quad_to(cx, cy, x, y),
                }
            }
            self.close();
            return;
        }

        struct Curve {
            p0: Point,
            p1: Point,
            c: Point,
            line: bool,
            corner: bool,
            t0: f64,
            t1: f64,
        }
        let polar = |q: &Curve, u: f64, v: f64| {
            let a = (1.0 - u) * (1.0 - v);
            let b = u * (1.0 - v) + v * (1.0 - u);
            Point::new(
                a * q.p0.x + b * q.c.x + u * v * q.p1.x,
                a * q.p0.y + b * q.c.y + u * v * q.p1.y,
            )
        };

        let mut segs = segs.to_vec();
        let Some(last) = segs.last().map(|s| s.end()) else {
            return;
        };
        if last.x != x0 || last.y != y0 {
            segs.push(Seg::Line(x0, y0));
        }
        let mut curves = Vec::with_capacity(segs.len());
        let mut p = Point::new(x0, y0);
        for s in &segs {
            let pe = s.end();
            let (line, c) = match *s {
                Seg::Line(..) => (true, Point::new((p.x + pe.x) / 2.0, (p.y + pe.y) / 2.0)),
                Seg::Quad(cx, cy, ..) => (false, Point::new(cx, cy)),
            };
            curves.push(Curve {
                p0: p,
                p1: pe,
                c,
                line,
                corner: false,
                t0: 0.0,
                t1: 0.0,
            });
            p = pe;
        }
        let n = curves.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let (dx0, dy0) = (
                curves[i].p1.x - curves[i].c.x,
                curves[i].p1.y - curves[i].c.y,
            );
            let (dx1, dy1) = (
                curves[j].c.x - curves[j].p0.x,
                curves[j].c.y - curves[j].p0.y,
            );
            let d0 = (dx0 * dx0 + dy0 * dy0).sqrt();
            let d1 = (dx1 * dx1 + dy1 * dy1).sqrt();
            if (dx0 * dy1 - dy0 * dx1).abs() > 1e-6 * d0 * d1 {
                curves[i].corner = true;
                curves[i].t1 = (arc_size / (2.0 * d0).max(1.0)).min(0.5);
                curves[j].t0 = (arc_size / (2.0 * d1).max(1.0)).min(0.5);
            }
        }
        let start = polar(&curves[0], curves[0].t0, curves[0].t0);
        self.move_to(start.x, start.y);
        for i in 0..n {
            let q0 = &curves[i];
            let t = 1.0 - q0.t1;
            let pe = polar(q0, t, t);
            if q0.line {
                self.line_to(pe.x, pe.y);
            } else {
                let pc = polar(q0, q0.t0, t);
                self.quad_to(pc.x, pc.y, pe.x, pe.y);
            }
            if q0.corner {
                let q1 = &curves[(i + 1) % n];
                let pn = polar(q1, q1.t0, q1.t0);
                let c0 = polar(q0, t, 1.0);
                let c1 = polar(q1, 0.0, q1.t0);
                self.curve_to(
                    pe.x + (c0.x - pe.x) * 4.0 / 3.0,
                    pe.y + (c0.y - pe.y) * 4.0 / 3.0,
                    pn.x + (c1.x - pn.x) * 4.0 / 3.0,
                    pn.y + (c1.y - pn.y) * 4.0 / 3.0,
                    pn.x,
                    pn.y,
                );
            }
        }
        self.close();
    }
}

/// mxUtils.arcToCurves: the cubic curves of an SVG elliptical arc from `(x0, y0)`.
/// Each entry is `[x1, y1, x2, y2, x, y]`. Empty when a radius is zero or a value is
/// not finite.
#[allow(clippy::too_many_arguments)]
fn arc_to_curves(
    x0: f64,
    y0: f64,
    r1: f64,
    r2: f64,
    angle: f64,
    large_arc: bool,
    sweep: bool,
    x: f64,
    y: f64,
) -> Vec<[f64; 6]> {
    let x = x - x0;
    let y = y - y0;
    if r1 == 0.0 || r2 == 0.0 || ![x0, y0, r1, r2, angle, x, y].iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    let fs = if sweep { 1.0 } else { 0.0 };
    let psai = angle;
    let mut r1 = r1.abs();
    let mut r2 = r2.abs();
    let ctx = -x / 2.0;
    let cty = -y / 2.0;
    let cpsi = (psai * std::f64::consts::PI / 180.0).cos();
    let spsi = (psai * std::f64::consts::PI / 180.0).sin();
    let rxd = cpsi * ctx + spsi * cty;
    let ryd = -spsi * ctx + cpsi * cty;
    let rxdd = rxd * rxd;
    let rydd = ryd * ryd;
    let r1x = r1 * r1;
    let r2y = r2 * r2;
    let lamda = rxdd / r1x + rydd / r2y;
    let sds = if lamda > 1.0 {
        r1 *= lamda.sqrt();
        r2 *= lamda.sqrt();
        0.0
    } else {
        let seif = if large_arc == sweep { -1.0 } else { 1.0 };
        seif * ((r1x * r2y - r1x * rydd - r2y * rxdd) / (r1x * rydd + r2y * rxdd)).sqrt()
    };
    let sds = if sds.is_finite() { sds } else { 0.0 };
    let txd = sds * r1 * ryd / r2;
    let tyd = -sds * r2 * rxd / r1;
    let tx = cpsi * txd - spsi * tyd + x / 2.0;
    let ty = spsi * txd + cpsi * tyd + y / 2.0;
    let mut rad = ((ryd - tyd) / r2).atan2((rxd - txd) / r1) - 0.0_f64.atan2(1.0);
    let s1 = if rad >= 0.0 {
        rad
    } else {
        2.0 * std::f64::consts::PI + rad
    };
    rad = ((-ryd - tyd) / r2).atan2((-rxd - txd) / r1) - ((ryd - tyd) / r2).atan2((rxd - txd) / r1);
    let mut dr = if rad >= 0.0 {
        rad
    } else {
        2.0 * std::f64::consts::PI + rad
    };
    if fs == 0.0 && dr > 0.0 {
        dr -= 2.0 * std::f64::consts::PI;
    } else if fs != 0.0 && dr < 0.0 {
        dr += 2.0 * std::f64::consts::PI;
    }
    let sse = dr * 2.0 / std::f64::consts::PI;
    let seg = (if sse < 0.0 { -sse } else { sse }).ceil();
    if !(seg.is_finite() && seg >= 1.0) {
        return Vec::new();
    }
    let segr = dr / seg;
    let t = 8.0 / 3.0 * (segr / 4.0).sin() * (segr / 4.0).sin() / (segr / 2.0).sin();
    let cpsir1 = cpsi * r1;
    let cpsir2 = cpsi * r2;
    let spsir1 = spsi * r1;
    let spsir2 = spsi * r2;
    let mut mc = s1.cos();
    let mut ms = s1.sin();
    let mut x2 = -t * (cpsir1 * ms + spsir2 * mc);
    let mut y2 = -t * (spsir1 * ms - cpsir2 * mc);
    let mut result = Vec::with_capacity(seg as usize);
    let mut s1 = s1;
    for _ in 0..(seg as usize) {
        s1 += segr;
        mc = s1.cos();
        ms = s1.sin();
        let x3 = cpsir1 * mc - spsir2 * ms + tx;
        let y3 = spsir1 * mc + cpsir2 * ms + ty;
        let dx = -t * (cpsir1 * ms + spsir2 * mc);
        let dy = -t * (spsir1 * ms - cpsir2 * mc);
        result.push([
            x2 + x0,
            y2 + y0,
            x3 - dx + x0,
            y3 - dy + y0,
            x3 + x0,
            y3 + y0,
        ]);
        x2 = x3 + dx;
        y2 = y3 + dy;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use diagrove_geom::{PathEl, KAPPA};

    #[test]
    fn quarter_arc_is_one_cubic_with_the_circle_constant() {
        // A quarter circle of radius 10 from (0, 10) to (10, 0), clockwise.
        let c = arc_to_curves(0.0, 10.0, 10.0, 10.0, 0.0, false, true, 10.0, 0.0);
        assert_eq!(c.len(), 1);
        let k = 10.0 * KAPPA;
        let want = [0.0, 10.0 - k, 10.0 - k, 0.0, 10.0, 0.0];
        for (a, b) in c[0].iter().zip(want) {
            assert!((a - b).abs() < 1e-9, "{a} {b}");
        }
    }

    #[test]
    fn degenerate_arcs_do_not_panic() {
        assert!(arc_to_curves(0.0, 0.0, 0.0, 5.0, 0.0, false, true, 5.0, 5.0).is_empty());
        assert!(arc_to_curves(0.0, 0.0, f64::NAN, 5.0, 0.0, false, true, 5.0, 5.0).is_empty());
        let _ = arc_to_curves(0.0, 0.0, 5.0, 5.0, 0.0, false, true, 0.0, 0.0);
        let _ = arc_to_curves(0.0, 0.0, 1e-300, 1e300, 0.0, true, true, 1e300, 0.0);
    }

    #[test]
    fn the_rough_canvas_leaves_the_pen_on_the_arc_end() {
        // Two quarter arcs of a wide ellipse. On the plain canvas the pen is left
        // on the first curve's computed end and the second arc can come out as
        // two curves; on the rough canvas each arc is one curve.
        let arcs = |style: &str| {
            let mut c = Canvas::for_style(&Style::parse(style));
            c.translate(190.0, 150.0);
            c.begin();
            c.move_to(0.0, 15.0);
            c.arc_to(50.0, 15.0, 0.0, false, true, 50.0, 0.0);
            c.arc_to(50.0, 15.0, 0.0, false, true, 100.0, 15.0);
            c.stroke();
            let parts = c.finish();
            parts[0]
                .path
                .els
                .iter()
                .filter(|el| matches!(el, PathEl::CubicTo(..)))
                .count()
        };
        assert_eq!(arcs("sketch=1;"), 2);
        assert!(arcs("sketch=0;") >= 2);
        assert!(arcs("sketch=1;sketchStyle=comic;") >= 2);
        assert!(Canvas::for_style(&Style::parse("sketch=1;")).is_rough());
        assert!(!Canvas::for_style(&Style::parse("")).is_rough());
    }

    #[test]
    fn rounded_points_cut_each_corner() {
        let mut c = Canvas::new();
        c.begin();
        c.add_points(
            &[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)],
            true,
            10.0,
            true,
            &[],
        );
        c.fill_and_stroke();
        let parts = c.finish();
        let quads = parts[0]
            .path
            .els
            .iter()
            .filter(|e| matches!(e, PathEl::QuadTo(..)))
            .count();
        assert_eq!(quads, 4);
        // Starts in the middle of the closing side.
        assert_eq!(parts[0].path.els[0], PathEl::MoveTo(Point::new(0.0, 25.0)));
    }

    #[test]
    fn stroke_none_and_fill_none_drop_parts() {
        let mut c = Canvas::new();
        c.set_stroke_none();
        c.rect(0.0, 0.0, 10.0, 10.0);
        c.stroke();
        c.set_fill_color(Some(FillColor::None));
        c.rect(0.0, 0.0, 10.0, 10.0);
        c.fill();
        assert!(c.finish().is_empty());
    }
}
