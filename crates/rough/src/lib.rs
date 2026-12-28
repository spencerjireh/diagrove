// Ported from rough-stuff/rough (rough.js 4.6, src/generator.ts, renderer.ts,
// math.ts, fillers/*.ts, and its dependencies hachure-fill, path-data-parser and
// points-on-curve), in the build draw.io bundles as js/rough/rough.min.js at
// jgraph/drawio 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2019 Preet Shihn, MIT License:
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.
//
// Modified: translated to Rust and reduced to what draw.io's sketch style calls.

//! The hand-drawn ("sketch") stroke and fill generator
//! (docs/specs/05-rendering-and-text.md, "Sketch").
//!
//! A line-by-line port of the generator draw.io draws `sketch=1` cells with. The
//! drawing is seeded: the same seed, options and input give the same operations,
//! and the same ones the original gives, because every random number is drawn in
//! the original's order and every expression keeps the original's association.
//! Nothing here reads a clock or global state.
//!
//! Ported: `rectangle`, `ellipse`, `path` (draw.io draws everything through these
//! three), `line`, `linearPath` and `polygon`, with the hachure, zigzag,
//! cross-hatch, dashed and zigzag-line fills and the solid fill. Not ported:
//! `arc` and `curve`, which draw.io never calls, and the dots fill, which draw.io
//! switches off and which draws its numbers from the unseeded `Math.random`.

use std::f64::consts::PI;

/// One drawing operation; coordinates as the original's `data` arrays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Move([f64; 2]),
    /// A cubic curve: two control points and the end point.
    CurveTo([f64; 6]),
    LineTo([f64; 2]),
}

/// What a set of operations is painted as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetKind {
    /// The outline: stroked with the stroke.
    Path,
    /// The solid fill: filled with the fill.
    FillPath,
    /// The pattern fill: stroked with the fill colour, `fill_weight` wide.
    FillSketch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OpSet {
    pub kind: SetKind,
    pub ops: Vec<Op>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FillStyle {
    #[default]
    Hachure,
    Solid,
    Zigzag,
    CrossHatch,
    Dashed,
    ZigzagLine,
}

impl FillStyle {
    /// The fill of that name; any name the original has no filler for is the
    /// hachure.
    pub fn from_name(name: &str) -> FillStyle {
        match name {
            "solid" => FillStyle::Solid,
            "zigzag" => FillStyle::Zigzag,
            "cross-hatch" => FillStyle::CrossHatch,
            "dashed" => FillStyle::Dashed,
            "zigzag-line" => FillStyle::ZigzagLine,
            _ => FillStyle::Hachure,
        }
    }
}

/// The original's `ResolvedOptions`, without the colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub max_randomness_offset: f64,
    pub roughness: f64,
    pub bowing: f64,
    /// False for the original's `stroke: 'none'`: no outline set is made.
    pub stroke: bool,
    /// False for an empty or absent `fill`: no fill set is made.
    pub fill: bool,
    pub stroke_width: f64,
    pub curve_tightness: f64,
    pub curve_fitting: f64,
    pub curve_step_count: f64,
    pub fill_style: FillStyle,
    pub fill_weight: f64,
    pub hachure_angle: f64,
    pub hachure_gap: f64,
    pub dash_offset: f64,
    pub dash_gap: f64,
    pub zigzag_offset: f64,
    /// Zero means "unseeded" in the original (`Math.random`); here a fixed seed
    /// stands in, so the result is still the same on every run.
    pub seed: i32,
    pub disable_multi_stroke: bool,
    pub disable_multi_stroke_fill: bool,
    pub preserve_vertices: bool,
    pub fill_shape_roughness_gain: f64,
    pub simplification: Option<f64>,
}

impl Default for Options {
    /// The original's `defaultOptions`.
    fn default() -> Self {
        Options {
            max_randomness_offset: 2.0,
            roughness: 1.0,
            bowing: 1.0,
            stroke: true,
            fill: false,
            stroke_width: 1.0,
            curve_tightness: 0.0,
            curve_fitting: 0.95,
            curve_step_count: 9.0,
            fill_style: FillStyle::Hachure,
            fill_weight: -1.0,
            hachure_angle: -41.0,
            hachure_gap: -1.0,
            dash_offset: -1.0,
            dash_gap: -1.0,
            zigzag_offset: -1.0,
            seed: 0,
            disable_multi_stroke: false,
            disable_multi_stroke_fill: false,
            preserve_vertices: false,
            fill_shape_roughness_gain: 0.8,
            simplification: None,
        }
    }
}

/// One segment of a path given to [`path`]: the absolute `M`, `L`, `Q`, `C` and
/// `Z` of SVG path data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// The seed used where the original would call `Math.random`.
const UNSEEDED: i32 = 0x1234_5677;

/// Scan lines and dashes of one fill are capped, against inputs that would loop
/// for a very long time. draw.io's own limits (`limitFill`) are far below this.
const MAX_FILL_STEPS: usize = 4_000_000;

type Pt = [f64; 2];
type Line = [Pt; 2];

/// The original's `Random`.
#[derive(Clone, Debug)]
struct Random {
    seed: i32,
}

impl Random {
    fn new(seed: i32) -> Random {
        Random {
            seed: if seed == 0 { UNSEEDED } else { seed },
        }
    }

    fn next(&mut self) -> f64 {
        self.seed = 48271_i32.wrapping_mul(self.seed);
        f64::from(0x7fff_ffff & self.seed) / 2_147_483_648.0
    }
}

/// `Math.round`: halves go up.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// Options with their random sequence. The original keeps the sequence on the
/// options object, and copies of the object share it; here the copies are
/// temporary changes to `o`.
struct Ctx {
    o: Options,
    rng: Option<Random>,
}

impl Ctx {
    fn new(o: &Options) -> Ctx {
        Ctx {
            o: o.clone(),
            rng: None,
        }
    }

    /// `random(ops)`.
    fn random(&mut self) -> f64 {
        let seed = self.o.seed;
        self.rng.get_or_insert_with(|| Random::new(seed)).next()
    }

    /// `_offset(min, max, ops, roughnessGain)`.
    fn offset(&mut self, min: f64, max: f64, gain: f64) -> f64 {
        self.o.roughness * gain * (self.random() * (max - min) + min)
    }

    /// `_offsetOpt(x, ops, roughnessGain)`.
    fn offset_opt(&mut self, x: f64, gain: f64) -> f64 {
        self.offset(-x, x, gain)
    }

    /// `_line`.
    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, mv: bool, overlay: bool) -> Vec<Op> {
        let length_sq = (x1 - x2) * (x1 - x2) + (y1 - y2) * (y1 - y2);
        let length = length_sq.sqrt();
        let gain = if length < 200.0 {
            1.0
        } else if length > 500.0 {
            0.4
        } else {
            -0.0016668 * length + 1.233334
        };
        let mut offset = self.o.max_randomness_offset;
        if offset * offset * 100.0 > length_sq {
            offset = length / 10.0;
        }
        let half_offset = offset / 2.0;
        let diverge = 0.2 + 0.2 * self.random();
        let mut mid_x = self.o.bowing * self.o.max_randomness_offset * (y2 - y1) / 200.0;
        let mut mid_y = self.o.bowing * self.o.max_randomness_offset * (x1 - x2) / 200.0;
        mid_x = self.offset_opt(mid_x, gain);
        mid_y = self.offset_opt(mid_y, gain);
        let preserve = self.o.preserve_vertices;
        let mut ops = Vec::with_capacity(2);
        let spread = if overlay { half_offset } else { offset };
        if mv {
            let a = if preserve {
                0.0
            } else {
                self.offset_opt(spread, gain)
            };
            let b = if preserve {
                0.0
            } else {
                self.offset_opt(spread, gain)
            };
            ops.push(Op::Move([x1 + a, y1 + b]));
        }
        let c0 = mid_x + x1 + (x2 - x1) * diverge + self.offset_opt(spread, gain);
        let c1 = mid_y + y1 + (y2 - y1) * diverge + self.offset_opt(spread, gain);
        let c2 = mid_x + x1 + 2.0 * (x2 - x1) * diverge + self.offset_opt(spread, gain);
        let c3 = mid_y + y1 + 2.0 * (y2 - y1) * diverge + self.offset_opt(spread, gain);
        let e0 = x2
            + if preserve {
                0.0
            } else {
                self.offset_opt(spread, gain)
            };
        let e1 = y2
            + if preserve {
                0.0
            } else {
                self.offset_opt(spread, gain)
            };
        ops.push(Op::CurveTo([c0, c1, c2, c3, e0, e1]));
        ops
    }

    /// `_doubleLine`: the line drawn twice unless multi-stroke is off.
    fn double_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, filling: bool) -> Vec<Op> {
        let single = if filling {
            self.o.disable_multi_stroke_fill
        } else {
            self.o.disable_multi_stroke
        };
        let mut ops = self.line(x1, y1, x2, y2, true, false);
        if !single {
            ops.extend(self.line(x1, y1, x2, y2, true, true));
        }
        ops
    }

    /// `linearPath`.
    fn linear_path(&mut self, points: &[Pt], close: bool) -> OpSet {
        let n = points.len();
        let mut ops = Vec::new();
        if n > 2 {
            for i in 0..n - 1 {
                ops.extend(self.double_line(
                    points[i][0],
                    points[i][1],
                    points[i + 1][0],
                    points[i + 1][1],
                    false,
                ));
            }
            if close {
                ops.extend(self.double_line(
                    points[n - 1][0],
                    points[n - 1][1],
                    points[0][0],
                    points[0][1],
                    false,
                ));
            }
        } else if n == 2 {
            ops = self.double_line(
                points[0][0],
                points[0][1],
                points[1][0],
                points[1][1],
                false,
            );
        }
        OpSet {
            kind: SetKind::Path,
            ops,
        }
    }

    /// `_curve` without a close point.
    fn curve(&mut self, points: &[Pt]) -> Vec<Op> {
        let len = points.len();
        let mut ops = Vec::new();
        if len > 3 {
            let s = 1.0 - self.o.curve_tightness;
            ops.push(Op::Move(points[1]));
            let mut i = 1;
            while i + 2 < len {
                let p = points[i];
                let b1 = [
                    p[0] + (s * points[i + 1][0] - s * points[i - 1][0]) / 6.0,
                    p[1] + (s * points[i + 1][1] - s * points[i - 1][1]) / 6.0,
                ];
                let b2 = [
                    points[i + 1][0] + (s * points[i][0] - s * points[i + 2][0]) / 6.0,
                    points[i + 1][1] + (s * points[i][1] - s * points[i + 2][1]) / 6.0,
                ];
                let b3 = points[i + 1];
                ops.push(Op::CurveTo([b1[0], b1[1], b2[0], b2[1], b3[0], b3[1]]));
                i += 1;
            }
        } else if len == 3 {
            ops.push(Op::Move(points[1]));
            ops.push(Op::CurveTo([
                points[1][0],
                points[1][1],
                points[2][0],
                points[2][1],
                points[2][0],
                points[2][1],
            ]));
        } else if len == 2 {
            ops = self.line(
                points[0][0],
                points[0][1],
                points[1][0],
                points[1][1],
                true,
                true,
            );
        }
        ops
    }

    /// `generateEllipseParams`: the step and the two radii.
    fn ellipse_params(&mut self, width: f64, height: f64) -> (f64, f64, f64) {
        let psq = (PI
            * 2.0
            * (((width / 2.0) * (width / 2.0) + (height / 2.0) * (height / 2.0)) / 2.0).sqrt())
        .sqrt();
        let step_count = self
            .o
            .curve_step_count
            .max(self.o.curve_step_count / 200.0_f64.sqrt() * psq)
            .ceil();
        let increment = PI * 2.0 / step_count;
        let mut rx = (width / 2.0).abs();
        let mut ry = (height / 2.0).abs();
        let fit = 1.0 - self.o.curve_fitting;
        rx += self.offset_opt(rx * fit, 1.0);
        ry += self.offset_opt(ry * fit, 1.0);
        (increment, rx, ry)
    }

    /// `_computeEllipsePoints`: all points of the curve and the core points.
    #[allow(clippy::too_many_arguments)]
    fn ellipse_points(
        &mut self,
        increment: f64,
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
        offset: f64,
        overlap: f64,
    ) -> (Vec<Pt>, Vec<Pt>) {
        let mut core = Vec::new();
        let mut all = Vec::new();
        if !(increment > 0.0 && increment.is_finite()) {
            return (all, core);
        }
        if self.o.roughness == 0.0 {
            let increment = increment / 4.0;
            all.push([cx + rx * (-increment).cos(), cy + ry * (-increment).sin()]);
            let mut angle = 0.0;
            while angle <= PI * 2.0 {
                let p = [cx + rx * angle.cos(), cy + ry * angle.sin()];
                core.push(p);
                all.push(p);
                angle += increment;
            }
            all.push([cx + rx * 0.0_f64.cos(), cy + ry * 0.0_f64.sin()]);
            all.push([cx + rx * increment.cos(), cy + ry * increment.sin()]);
        } else {
            let rad_offset = self.offset_opt(0.5, 1.0) - PI / 2.0;
            let x = self.offset_opt(offset, 1.0) + cx + 0.9 * rx * (rad_offset - increment).cos();
            let y = self.offset_opt(offset, 1.0) + cy + 0.9 * ry * (rad_offset - increment).sin();
            all.push([x, y]);
            let end_angle = PI * 2.0 + rad_offset - 0.01;
            let mut angle = rad_offset;
            while angle < end_angle {
                let x = self.offset_opt(offset, 1.0) + cx + rx * angle.cos();
                let y = self.offset_opt(offset, 1.0) + cy + ry * angle.sin();
                core.push([x, y]);
                all.push([x, y]);
                angle += increment;
            }
            let a = rad_offset + PI * 2.0 + overlap * 0.5;
            let x = self.offset_opt(offset, 1.0) + cx + rx * a.cos();
            let y = self.offset_opt(offset, 1.0) + cy + ry * a.sin();
            all.push([x, y]);
            let a = rad_offset + overlap;
            let x = self.offset_opt(offset, 1.0) + cx + 0.98 * rx * a.cos();
            let y = self.offset_opt(offset, 1.0) + cy + 0.98 * ry * a.sin();
            all.push([x, y]);
            let a = rad_offset + overlap * 0.5;
            let x = self.offset_opt(offset, 1.0) + cx + 0.9 * rx * a.cos();
            let y = self.offset_opt(offset, 1.0) + cy + 0.9 * ry * a.sin();
            all.push([x, y]);
        }
        (all, core)
    }

    /// `ellipseWithParams`: the outline operations and the estimated points.
    fn ellipse_with_params(
        &mut self,
        cx: f64,
        cy: f64,
        params: (f64, f64, f64),
    ) -> (Vec<Op>, Vec<Pt>) {
        let (increment, rx, ry) = params;
        let inner = self.offset(0.4, 1.0, 1.0);
        let overlap = increment * self.offset(0.1, inner, 1.0);
        let (ap1, cp1) = self.ellipse_points(increment, cx, cy, rx, ry, 1.0, overlap);
        let mut ops = self.curve(&ap1);
        if !self.o.disable_multi_stroke && self.o.roughness != 0.0 {
            let (ap2, _) = self.ellipse_points(increment, cx, cy, rx, ry, 1.5, 0.0);
            ops.extend(self.curve(&ap2));
        }
        (ops, cp1)
    }

    /// `_bezierTo`.
    #[allow(clippy::too_many_arguments)]
    fn bezier_to(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        x: f64,
        y: f64,
        current: Pt,
    ) -> Vec<Op> {
        let base = if self.o.max_randomness_offset == 0.0 {
            1.0
        } else {
            self.o.max_randomness_offset
        };
        let ros = [base, base + 0.3];
        let iterations = if self.o.disable_multi_stroke { 1 } else { 2 };
        let preserve = self.o.preserve_vertices;
        let mut ops = Vec::with_capacity(4);
        for (i, &r) in ros.iter().enumerate().take(iterations) {
            if i == 0 {
                ops.push(Op::Move(current));
            } else {
                let a = if preserve {
                    0.0
                } else {
                    self.offset_opt(ros[0], 1.0)
                };
                let b = if preserve {
                    0.0
                } else {
                    self.offset_opt(ros[0], 1.0)
                };
                ops.push(Op::Move([current[0] + a, current[1] + b]));
            }
            let f = if preserve {
                [x, y]
            } else {
                let fx = x + self.offset_opt(r, 1.0);
                let fy = y + self.offset_opt(r, 1.0);
                [fx, fy]
            };
            let c0 = x1 + self.offset_opt(r, 1.0);
            let c1 = y1 + self.offset_opt(r, 1.0);
            let c2 = x2 + self.offset_opt(r, 1.0);
            let c3 = y2 + self.offset_opt(r, 1.0);
            ops.push(Op::CurveTo([c0, c1, c2, c3, f[0], f[1]]));
        }
        ops
    }

    /// `svgPath`: the outline of normalised path data.
    fn svg_path(&mut self, segs: &[Norm]) -> Vec<Op> {
        let mut ops = Vec::new();
        let mut first = [0.0, 0.0];
        let mut current = [0.0, 0.0];
        for seg in segs {
            match *seg {
                Norm::Move(x, y) => {
                    current = [x, y];
                    first = [x, y];
                }
                Norm::Line(x, y) => {
                    ops.extend(self.double_line(current[0], current[1], x, y, false));
                    current = [x, y];
                }
                Norm::Cubic(x1, y1, x2, y2, x, y) => {
                    ops.extend(self.bezier_to(x1, y1, x2, y2, x, y, current));
                    current = [x, y];
                }
                Norm::Close => {
                    ops.extend(self.double_line(current[0], current[1], first[0], first[1], false));
                    current = first;
                }
            }
        }
        ops
    }

    /// `solidFillPolygon`.
    fn solid_fill_polygon(&mut self, polygons: &[Vec<Pt>]) -> OpSet {
        let mut ops = Vec::new();
        for points in polygons {
            let offset = self.o.max_randomness_offset;
            if points.len() > 2 {
                let x = points[0][0] + self.offset_opt(offset, 1.0);
                let y = points[0][1] + self.offset_opt(offset, 1.0);
                ops.push(Op::Move([x, y]));
                for p in &points[1..] {
                    let x = p[0] + self.offset_opt(offset, 1.0);
                    let y = p[1] + self.offset_opt(offset, 1.0);
                    ops.push(Op::LineTo([x, y]));
                }
            }
        }
        OpSet {
            kind: SetKind::FillPath,
            ops,
        }
    }

    /// The scan lines of the hachure over `polygons` (`polygonHachureLines` of the
    /// fillers, with the gap rounded and the random step).
    fn hachure_lines(&mut self, polygons: &mut [Vec<Pt>]) -> Vec<Line> {
        let angle = self.o.hachure_angle + 90.0;
        let mut gap = self.o.hachure_gap;
        if gap < 0.0 {
            gap = self.o.stroke_width * 4.0;
        }
        gap = js_round(gap.max(0.1));
        let mut skip_offset = 1.0;
        if self.o.roughness >= 1.0 && self.random() > 0.7 {
            skip_offset = gap;
        }
        if skip_offset == 0.0 || skip_offset.is_nan() {
            skip_offset = 1.0;
        }
        polygon_hachure_lines(polygons, gap, angle, skip_offset)
    }

    fn render_lines(&mut self, lines: &[Line]) -> Vec<Op> {
        let mut ops = Vec::new();
        for l in lines {
            ops.extend(self.double_line(l[0][0], l[0][1], l[1][0], l[1][1], true));
        }
        ops
    }

    /// `patternFillPolygons`: the fill of the options' style over `polygons`.
    fn pattern_fill(&mut self, polygons: &mut [Vec<Pt>]) -> OpSet {
        let ops = match self.o.fill_style {
            FillStyle::Zigzag => {
                let mut gap = self.o.hachure_gap;
                if gap < 0.0 {
                    gap = self.o.stroke_width * 4.0;
                }
                gap = gap.max(0.1);
                let saved = self.o.hachure_gap;
                self.o.hachure_gap = gap;
                let lines = self.hachure_lines(polygons);
                self.o.hachure_gap = saved;
                let zigzag_angle = PI / 180.0 * self.o.hachure_angle;
                let dgx = 0.5 * gap * zigzag_angle.cos();
                let dgy = 0.5 * gap * zigzag_angle.sin();
                let mut zigzag = Vec::with_capacity(lines.len() * 2);
                for [p1, p2] in lines {
                    if line_length(&[p1, p2]) != 0.0 {
                        zigzag.push([[p1[0] - dgx, p1[1] + dgy], p2]);
                        zigzag.push([[p1[0] + dgx, p1[1] - dgy], p2]);
                    }
                }
                self.render_lines(&zigzag)
            }
            FillStyle::CrossHatch => {
                let lines = self.hachure_lines(polygons);
                let mut ops = self.render_lines(&lines);
                let saved = self.o.hachure_angle;
                self.o.hachure_angle = saved + 90.0;
                let lines = self.hachure_lines(polygons);
                ops.extend(self.render_lines(&lines));
                self.o.hachure_angle = saved;
                ops
            }
            FillStyle::Dashed => {
                let lines = self.hachure_lines(polygons);
                self.dashed_lines(&lines)
            }
            FillStyle::ZigzagLine => {
                let gap = if self.o.hachure_gap < 0.0 {
                    self.o.stroke_width * 4.0
                } else {
                    self.o.hachure_gap
                };
                let zo = if self.o.zigzag_offset < 0.0 {
                    gap
                } else {
                    self.o.zigzag_offset
                };
                let saved = self.o.hachure_gap;
                self.o.hachure_gap = gap + zo;
                let lines = self.hachure_lines(polygons);
                let ops = self.zigzag_lines(&lines, zo);
                self.o.hachure_gap = saved;
                ops
            }
            FillStyle::Hachure | FillStyle::Solid => {
                let lines = self.hachure_lines(polygons);
                self.render_lines(&lines)
            }
        };
        OpSet {
            kind: SetKind::FillSketch,
            ops,
        }
    }

    /// `DashedFiller.dashedLine`.
    fn dashed_lines(&mut self, lines: &[Line]) -> Vec<Op> {
        let fallback = if self.o.hachure_gap < 0.0 {
            self.o.stroke_width * 4.0
        } else {
            self.o.hachure_gap
        };
        let offset = if self.o.dash_offset < 0.0 {
            fallback
        } else {
            self.o.dash_offset
        };
        let gap = if self.o.dash_gap < 0.0 {
            fallback
        } else {
            self.o.dash_gap
        };
        let mut ops = Vec::new();
        let mut steps = 0usize;
        for line in lines {
            let length = line_length(line);
            let count = (length / (offset + gap)).floor();
            let start_offset = (length + gap - count * (offset + gap)) / 2.0;
            let (mut p1, mut p2) = (line[0], line[1]);
            if p1[0] > p2[0] {
                p1 = line[1];
                p2 = line[0];
            }
            let alpha = ((p2[1] - p1[1]) / (p2[0] - p1[0])).atan();
            let mut i = 0.0;
            while i < count {
                steps += 1;
                if steps > MAX_FILL_STEPS {
                    return ops;
                }
                let lstart = i * (offset + gap);
                let lend = lstart + offset;
                let start = [
                    p1[0] + lstart * alpha.cos() + start_offset * alpha.cos(),
                    p1[1] + lstart * alpha.sin() + start_offset * alpha.sin(),
                ];
                let end = [
                    p1[0] + lend * alpha.cos() + start_offset * alpha.cos(),
                    p1[1] + lend * alpha.sin() + start_offset * alpha.sin(),
                ];
                ops.extend(self.double_line(start[0], start[1], end[0], end[1], true));
                i += 1.0;
            }
        }
        ops
    }

    /// `ZigZagLineFiller.zigzagLines`.
    fn zigzag_lines(&mut self, lines: &[Line], zo: f64) -> Vec<Op> {
        let mut ops = Vec::new();
        let mut steps = 0usize;
        for line in lines {
            let length = line_length(line);
            let count = js_round(length / (2.0 * zo));
            let (mut p1, mut p2) = (line[0], line[1]);
            if p1[0] > p2[0] {
                p1 = line[1];
                p2 = line[0];
            }
            let alpha = ((p2[1] - p1[1]) / (p2[0] - p1[0])).atan();
            let mut i = 0.0;
            while i < count {
                steps += 1;
                if steps > MAX_FILL_STEPS {
                    return ops;
                }
                let lstart = i * 2.0 * zo;
                let lend = (i + 1.0) * 2.0 * zo;
                let dz = (2.0 * (zo * zo)).sqrt();
                let start = [p1[0] + lstart * alpha.cos(), p1[1] + lstart * alpha.sin()];
                let end = [p1[0] + lend * alpha.cos(), p1[1] + lend * alpha.sin()];
                let middle = [
                    start[0] + dz * (alpha + PI / 4.0).cos(),
                    start[1] + dz * (alpha + PI / 4.0).sin(),
                ];
                ops.extend(self.double_line(start[0], start[1], middle[0], middle[1], true));
                ops.extend(self.double_line(middle[0], middle[1], end[0], end[1], true));
                i += 1.0;
            }
        }
        ops
    }
}

fn line_length(line: &Line) -> f64 {
    let (p1, p2) = (line[0], line[1]);
    ((p1[0] - p2[0]) * (p1[0] - p2[0]) + (p1[1] - p2[1]) * (p1[1] - p2[1])).sqrt()
}

/// `rotatePoints` about the origin.
fn rotate_points(points: &mut [Pt], degrees: f64) {
    let angle = (PI / 180.0) * degrees;
    let (cos, sin) = (angle.cos(), angle.sin());
    for p in points {
        let (x, y) = (p[0], p[1]);
        p[0] = x * cos - y * sin;
        p[1] = x * sin + y * cos;
    }
}

/// hachure-fill's `polygonHachureLines`. The polygons are turned and turned back
/// in place, as in the original, so a second fill sees what the first left.
fn polygon_hachure_lines(
    polygons: &mut [Vec<Pt>],
    gap: f64,
    angle: f64,
    step_offset: f64,
) -> Vec<Line> {
    let gap = gap.max(0.1);
    if angle != 0.0 {
        for polygon in polygons.iter_mut() {
            rotate_points(polygon, angle);
        }
    }
    let mut lines = straight_hachure_lines(polygons, gap, step_offset);
    if angle != 0.0 {
        for polygon in polygons.iter_mut() {
            rotate_points(polygon, -angle);
        }
        for line in &mut lines {
            rotate_points(line, -angle);
        }
    }
    lines
}

struct ScanEdge {
    ymin: f64,
    ymax: f64,
    x: f64,
    islope: f64,
}

/// hachure-fill's `straightHachureLines`: a scan-line fill with horizontal lines.
fn straight_hachure_lines(polygons: &[Vec<Pt>], gap: f64, step_offset: f64) -> Vec<Line> {
    use std::cmp::Ordering;

    let mut lines = Vec::new();
    let gap = gap.max(0.1);
    let mut edges: Vec<ScanEdge> = Vec::new();
    for polygon in polygons {
        let mut vertices = polygon.clone();
        if let (Some(first), Some(last)) = (vertices.first().copied(), vertices.last().copied()) {
            if first != last {
                vertices.push(first);
            }
        }
        if vertices.len() <= 2 {
            continue;
        }
        if vertices
            .iter()
            .any(|p| !p[0].is_finite() || !p[1].is_finite())
        {
            return lines;
        }
        for pair in vertices.windows(2) {
            let (p1, p2) = (pair[0], pair[1]);
            if p1[1] != p2[1] {
                let ymin = p1[1].min(p2[1]);
                edges.push(ScanEdge {
                    ymin,
                    ymax: p1[1].max(p2[1]),
                    x: if ymin == p1[1] { p1[0] } else { p2[0] },
                    islope: (p2[0] - p1[0]) / (p2[1] - p1[1]),
                });
            }
        }
    }
    edges.sort_by(|a, b| {
        if a.ymin < b.ymin {
            Ordering::Less
        } else if a.ymin > b.ymin {
            Ordering::Greater
        } else if a.x < b.x {
            Ordering::Less
        } else if a.x > b.x {
            Ordering::Greater
        } else if a.ymax == b.ymax {
            Ordering::Equal
        } else if a.ymax < b.ymax {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    });
    if edges.is_empty() || step_offset.is_nan() || step_offset <= 0.0 {
        return lines;
    }
    let mut pending = edges.into_iter().peekable();
    let mut active: Vec<ScanEdge> = Vec::new();
    let mut y = pending.peek().map_or(0.0, |e| e.ymin);
    let mut iteration = 0.0_f64;
    let mut steps = 0usize;
    while !active.is_empty() || pending.peek().is_some() {
        steps += 1;
        if steps > MAX_FILL_STEPS {
            break;
        }
        while let Some(edge) = pending.next_if(|e| e.ymin <= y) {
            active.push(edge);
        }
        active.retain(|e| e.ymax > y);
        active.sort_by(|a, b| {
            if a.x == b.x {
                Ordering::Equal
            } else if a.x < b.x {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        });
        if (step_offset != 1.0 || iteration % gap == 0.0) && active.len() > 1 {
            let mut i = 0;
            while i + 1 < active.len() {
                lines.push([[js_round(active[i].x), y], [js_round(active[i + 1].x), y]]);
                i += 2;
            }
        }
        y += step_offset;
        for e in &mut active {
            e.x += step_offset * e.islope;
        }
        iteration += 1.0;
    }
    lines
}

/// Path data after the original's `absolutize` and `normalize`: only moves, lines,
/// cubic curves and closes.
#[derive(Clone, Copy)]
enum Norm {
    Move(f64, f64),
    Line(f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

/// path-data-parser's `normalize` for the segments draw.io writes. A path that
/// does not start with a move starts at the origin, as the parser has it.
fn normalize(segs: &[Seg]) -> Vec<Norm> {
    let mut out = Vec::with_capacity(segs.len() + 1);
    let (mut cx, mut cy) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    if !matches!(segs.first(), Some(Seg::Move(..)) | None) {
        out.push(Norm::Move(0.0, 0.0));
    }
    for seg in segs {
        match *seg {
            Seg::Move(x, y) => {
                out.push(Norm::Move(x, y));
                (cx, cy) = (x, y);
                (sx, sy) = (x, y);
            }
            Seg::Line(x, y) => {
                out.push(Norm::Line(x, y));
                (cx, cy) = (x, y);
            }
            Seg::Cubic(x1, y1, x2, y2, x, y) => {
                out.push(Norm::Cubic(x1, y1, x2, y2, x, y));
                (cx, cy) = (x, y);
            }
            Seg::Quad(x1, y1, x, y) => {
                let cx1 = cx + 2.0 * (x1 - cx) / 3.0;
                let cy1 = cy + 2.0 * (y1 - cy) / 3.0;
                let cx2 = x + 2.0 * (x1 - x) / 3.0;
                let cy2 = y + 2.0 * (y1 - y) / 3.0;
                out.push(Norm::Cubic(cx1, cy1, cx2, cy2, x, y));
                (cx, cy) = (x, y);
            }
            Seg::Close => {
                out.push(Norm::Close);
                (cx, cy) = (sx, sy);
            }
        }
    }
    out
}

fn lerp(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance_sq(a: Pt, b: Pt) -> f64 {
    (a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])
}

/// points-on-curve's `flatness` of the cubic at `points[offset..offset + 4]`.
fn flatness(points: &[Pt], offset: usize) -> f64 {
    let (p1, p2, p3, p4) = (
        points[offset],
        points[offset + 1],
        points[offset + 2],
        points[offset + 3],
    );
    let mut ux = 3.0 * p2[0] - 2.0 * p1[0] - p4[0];
    ux *= ux;
    let mut uy = 3.0 * p2[1] - 2.0 * p1[1] - p4[1];
    uy *= uy;
    let mut vx = 3.0 * p3[0] - 2.0 * p4[0] - p1[0];
    vx *= vx;
    let mut vy = 3.0 * p3[1] - 2.0 * p4[1] - p1[1];
    vy *= vy;
    if ux < vx {
        ux = vx;
    }
    if uy < vy {
        uy = vy;
    }
    ux + uy
}

/// points-on-curve's `getPointsOnBezierCurveWithSplitting`.
fn bezier_points(points: &[Pt], offset: usize, tolerance: f64, out: &mut Vec<Pt>, depth: u32) {
    // A curve that is not finite never gets flat; the depth stops it.
    if flatness(points, offset) < tolerance || depth > 48 {
        let p0 = points[offset];
        match out.last() {
            Some(&last) => {
                if distance_sq(last, p0).sqrt() > 1.0 {
                    out.push(p0);
                }
            }
            None => out.push(p0),
        }
        out.push(points[offset + 3]);
    } else {
        let t = 0.5;
        let (p1, p2, p3, p4) = (
            points[offset],
            points[offset + 1],
            points[offset + 2],
            points[offset + 3],
        );
        let q1 = lerp(p1, p2, t);
        let q2 = lerp(p2, p3, t);
        let q3 = lerp(p3, p4, t);
        let r1 = lerp(q1, q2, t);
        let r2 = lerp(q2, q3, t);
        let red = lerp(r1, r2, t);
        bezier_points(&[p1, q1, r1, red], 0, tolerance, out, depth + 1);
        bezier_points(&[red, r2, q3, p4], 0, tolerance, out, depth + 1);
    }
}

/// points-on-curve's `pointsOnBezierCurves` without the simplification.
fn points_on_bezier_curves(points: &[Pt], tolerance: f64) -> Vec<Pt> {
    let mut out = Vec::new();
    let segments = (points.len() - 1) / 3;
    for i in 0..segments {
        bezier_points(points, i * 3, tolerance, &mut out, 0);
    }
    out
}

fn distance_to_segment_sq(p: Pt, v: Pt, w: Pt) -> f64 {
    let l2 = distance_sq(v, w);
    if l2 == 0.0 {
        return distance_sq(p, v);
    }
    let mut t = ((p[0] - v[0]) * (w[0] - v[0]) + (p[1] - v[1]) * (w[1] - v[1])) / l2;
    t = 0.0_f64.max(1.0_f64.min(t));
    distance_sq(p, lerp(v, w, t))
}

/// points-on-curve's `simplifyPoints` (Ramer-Douglas-Peucker).
fn simplify_points(points: &[Pt], start: usize, end: usize, epsilon: f64, out: &mut Vec<Pt>) {
    let s = points[start];
    let e = points[end - 1];
    let mut max_dist_sq = 0.0;
    let mut max_ndx = 1;
    for (i, p) in points.iter().enumerate().take(end - 1).skip(start + 1) {
        let d = distance_to_segment_sq(*p, s, e);
        if d > max_dist_sq {
            max_dist_sq = d;
            max_ndx = i;
        }
    }
    if max_dist_sq.sqrt() > epsilon {
        simplify_points(points, start, max_ndx + 1, epsilon, out);
        simplify_points(points, max_ndx, end, epsilon, out);
    } else {
        if out.is_empty() {
            out.push(s);
        }
        out.push(e);
    }
}

/// `pointsOnPath`: the polygons of a path, curves flattened with tolerance 1, each
/// simplified by `distance` when that is not zero.
fn points_on_path(segs: &[Norm], distance: f64) -> Vec<Vec<Pt>> {
    fn append_curve(pending: &mut Vec<Pt>, current: &mut Vec<Pt>) {
        if pending.len() >= 4 {
            current.extend(points_on_bezier_curves(pending, 1.0));
        }
        pending.clear();
    }
    fn append_points(pending: &mut Vec<Pt>, current: &mut Vec<Pt>, sets: &mut Vec<Vec<Pt>>) {
        append_curve(pending, current);
        if !current.is_empty() {
            sets.push(std::mem::take(current));
        }
    }

    let mut sets: Vec<Vec<Pt>> = Vec::new();
    let mut current: Vec<Pt> = Vec::new();
    let mut start = [0.0, 0.0];
    let mut pending: Vec<Pt> = Vec::new();
    for seg in segs {
        match *seg {
            Norm::Move(x, y) => {
                append_points(&mut pending, &mut current, &mut sets);
                start = [x, y];
                current.push(start);
            }
            Norm::Line(x, y) => {
                append_curve(&mut pending, &mut current);
                current.push([x, y]);
            }
            Norm::Cubic(x1, y1, x2, y2, x, y) => {
                if pending.is_empty() {
                    let last = current.last().copied().unwrap_or(start);
                    pending.push(last);
                }
                pending.push([x1, y1]);
                pending.push([x2, y2]);
                pending.push([x, y]);
            }
            Norm::Close => {
                append_curve(&mut pending, &mut current);
                current.push(start);
            }
        }
    }
    append_points(&mut pending, &mut current, &mut sets);
    if distance == 0.0 || distance.is_nan() {
        return sets;
    }
    let mut out = Vec::new();
    for set in &sets {
        let mut simplified = Vec::new();
        simplify_points(set, 0, set.len(), distance, &mut simplified);
        if !simplified.is_empty() {
            out.push(simplified);
        }
    }
    out
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

/// `generator.line`.
pub fn line(x1: f64, y1: f64, x2: f64, y2: f64, options: &Options) -> Vec<OpSet> {
    if !finite(&[x1, y1, x2, y2]) {
        return Vec::new();
    }
    let mut c = Ctx::new(options);
    vec![OpSet {
        kind: SetKind::Path,
        ops: c.double_line(x1, y1, x2, y2, false),
    }]
}

/// `generator.linearPath`.
pub fn linear_path(points: &[[f64; 2]], options: &Options) -> Vec<OpSet> {
    if !points.iter().all(|p| finite(p)) {
        return Vec::new();
    }
    let mut c = Ctx::new(options);
    vec![c.linear_path(points, false)]
}

/// `generator.polygon`.
pub fn polygon(points: &[[f64; 2]], options: &Options) -> Vec<OpSet> {
    if !points.iter().all(|p| finite(p)) {
        return Vec::new();
    }
    let mut c = Ctx::new(options);
    let mut sets = Vec::new();
    let outline = c.linear_path(points, true);
    if options.fill {
        let mut polygons = vec![points.to_vec()];
        if options.fill_style == FillStyle::Solid {
            sets.push(c.solid_fill_polygon(&polygons));
        } else {
            sets.push(c.pattern_fill(&mut polygons));
        }
    }
    if options.stroke {
        sets.push(outline);
    }
    sets
}

/// `generator.rectangle`: the fill, when the options have one, then the outline.
pub fn rectangle(x: f64, y: f64, width: f64, height: f64, options: &Options) -> Vec<OpSet> {
    if !finite(&[x, y, width, height]) {
        return Vec::new();
    }
    polygon(
        &[
            [x, y],
            [x + width, y],
            [x + width, y + height],
            [x, y + height],
        ],
        options,
    )
}

/// `generator.ellipse` about the centre `(x, y)`: the fill, when the options have
/// one, then the outline.
pub fn ellipse(x: f64, y: f64, width: f64, height: f64, options: &Options) -> Vec<OpSet> {
    if !finite(&[x, y, width, height]) {
        return Vec::new();
    }
    let mut c = Ctx::new(options);
    let mut sets = Vec::new();
    let params = c.ellipse_params(width, height);
    let (outline, estimated) = c.ellipse_with_params(x, y, params);
    if options.fill {
        if options.fill_style == FillStyle::Solid {
            let (ops, _) = c.ellipse_with_params(x, y, params);
            sets.push(OpSet {
                kind: SetKind::FillPath,
                ops,
            });
        } else {
            sets.push(c.pattern_fill(&mut [estimated]));
        }
    }
    if options.stroke {
        sets.push(OpSet {
            kind: SetKind::Path,
            ops: outline,
        });
    }
    sets
}

/// `generator.path` for path data given as segments: the fill, when the options
/// have one, then the outline.
pub fn path(segs: &[Seg], options: &Options) -> Vec<OpSet> {
    let mut sets = Vec::new();
    if segs.is_empty() {
        return sets;
    }
    let all_finite = segs.iter().all(|s| match *s {
        Seg::Move(x, y) | Seg::Line(x, y) => finite(&[x, y]),
        Seg::Quad(a, b, x, y) => finite(&[a, b, x, y]),
        Seg::Cubic(a, b, c, d, x, y) => finite(&[a, b, c, d, x, y]),
        Seg::Close => true,
    });
    if !all_finite {
        return sets;
    }
    let mut c = Ctx::new(options);
    let simplified = options.simplification.is_some_and(|s| s != 0.0 && s < 1.0);
    let distance = if simplified {
        4.0 - 4.0 * options.simplification.unwrap_or(1.0)
    } else {
        (1.0 + options.roughness) / 2.0
    };
    let norm = normalize(segs);
    let mut polygons = points_on_path(&norm, distance);
    let shape = c.svg_path(&norm);
    if options.fill {
        if options.fill_style == FillStyle::Solid {
            if polygons.len() == 1 {
                let saved = (c.o.disable_multi_stroke, c.o.roughness);
                c.o.disable_multi_stroke = true;
                c.o.roughness = if saved.1 != 0.0 {
                    saved.1 + c.o.fill_shape_roughness_gain
                } else {
                    0.0
                };
                let ops = c.svg_path(&norm);
                (c.o.disable_multi_stroke, c.o.roughness) = saved;
                // `_mergedShape`: one outline, every move but the first dropped.
                let merged = ops
                    .into_iter()
                    .enumerate()
                    .filter(|(i, op)| *i == 0 || !matches!(op, Op::Move(_)))
                    .map(|(_, op)| op)
                    .collect();
                sets.push(OpSet {
                    kind: SetKind::FillPath,
                    ops: merged,
                });
            } else {
                sets.push(c.solid_fill_polygon(&polygons));
            }
        } else {
            sets.push(c.pattern_fill(&mut polygons));
        }
    }
    if options.stroke {
        if simplified {
            for set in &polygons {
                sets.push(c.linear_path(set, false));
            }
        } else {
            sets.push(OpSet {
                kind: SetKind::Path,
                ops: shape,
            });
        }
    }
    sets
}

#[cfg(test)]
mod tests;
