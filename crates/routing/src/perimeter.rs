// Ported from jgraph/drawio src/main/webapp/mxgraph/src/view/mxPerimeter.js
// at 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright (c) 2006-2015, JGraph Ltd and Gaudenz Alder,
// draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Perimeter functions: where a line from `next` towards a shape meets its outline.

use diagrove_geom::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Perimeter {
    Rectangle,
    Ellipse,
    Rhombus,
}

impl Perimeter {
    /// Maps a draw.io `perimeter` style value. Returns `None` for perimeters that are
    /// not implemented yet; callers fall back to [`Perimeter::Rectangle`] and report it.
    pub fn from_style(name: &str) -> Option<Perimeter> {
        match name {
            "rectanglePerimeter" => Some(Perimeter::Rectangle),
            "ellipsePerimeter" => Some(Perimeter::Ellipse),
            "rhombusPerimeter" => Some(Perimeter::Rhombus),
            _ => None,
        }
    }

    pub fn point(self, bounds: Rect, next: Point, orthogonal: bool) -> Point {
        match self {
            Perimeter::Rectangle => rectangle(bounds, next, orthogonal),
            Perimeter::Ellipse => ellipse(bounds, next, orthogonal),
            Perimeter::Rhombus => rhombus(bounds, next, orthogonal),
        }
    }
}

fn rectangle(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    use std::f64::consts::{FRAC_PI_2, PI};
    let c = bounds.center();
    let dx = next.x - c.x;
    let dy = next.y - c.y;
    let alpha = dy.atan2(dx);
    let beta = FRAC_PI_2 - alpha;
    let t = bounds.height.atan2(bounds.width);
    let mut p = Point::ZERO;

    if alpha < -PI + t || alpha > PI - t {
        // Left edge
        p.x = bounds.x;
        p.y = c.y - bounds.width * alpha.tan() / 2.0;
    } else if alpha < -t {
        // Top edge
        p.y = bounds.y;
        p.x = c.x - bounds.height * beta.tan() / 2.0;
    } else if alpha < t {
        // Right edge
        p.x = bounds.right();
        p.y = c.y + bounds.width * alpha.tan() / 2.0;
    } else {
        // Bottom edge
        p.y = bounds.bottom();
        p.x = c.x + bounds.height * beta.tan() / 2.0;
    }

    if orthogonal {
        if next.x >= bounds.x && next.x <= bounds.right() {
            p.x = next.x;
        } else if next.y >= bounds.y && next.y <= bounds.bottom() {
            p.y = next.y;
        }
        if next.x < bounds.x {
            p.x = bounds.x;
        } else if next.x > bounds.right() {
            p.x = bounds.right();
        }
        if next.y < bounds.y {
            p.y = bounds.y;
        } else if next.y > bounds.bottom() {
            p.y = bounds.bottom();
        }
    }
    p
}

fn ellipse(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    let (x, y) = (bounds.x, bounds.y);
    let a = bounds.width / 2.0;
    let b = bounds.height / 2.0;
    let (cx, cy) = (x + a, y + b);
    let (px, py) = (next.x, next.y);

    // Upstream truncates the deltas to integers (parseInt) before using them.
    let dx = (px - cx).trunc();
    let dy = (py - cy).trunc();

    if dx == 0.0 && dy != 0.0 {
        return Point::new(cx, cy + b * dy / dy.abs());
    } else if dx == 0.0 && dy == 0.0 {
        return Point::new(px, py);
    }

    if orthogonal {
        if py >= y && py <= y + bounds.height {
            let ty = py - cy;
            let mut tx = (a * a * (1.0 - (ty * ty) / (b * b))).sqrt();
            if tx.is_nan() {
                tx = 0.0;
            }
            if px <= x {
                tx = -tx;
            }
            return Point::new(cx + tx, py);
        }
        if px >= x && px <= x + bounds.width {
            let tx = px - cx;
            let mut ty = (b * b * (1.0 - (tx * tx) / (a * a))).sqrt();
            if ty.is_nan() {
                ty = 0.0;
            }
            if py <= y {
                ty = -ty;
            }
            return Point::new(px, cy + ty);
        }
    }

    let t = a * b / (b * b * dx * dx + a * a * dy * dy).sqrt();
    Point::new(cx + t * dx, cy + t * dy)
}

/// Where the line from `from` to `to` crosses the rhombus side `(a, b)`
/// (mxUtils.intersection). Upstream returns null when the segments do not cross;
/// callers fall back to the centre, which only happens for degenerate bounds.
fn side_hit(from: Point, to: Point, a: Point, b: Point) -> Option<Point> {
    diagrove_geom::segment_intersection(from, to, a, b)
}

fn rhombus(bounds: Rect, next: Point, orthogonal: bool) -> Point {
    let (x, y, w, h) = (bounds.x, bounds.y, bounds.width, bounds.height);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (px, py) = (next.x, next.y);

    if cx == px {
        return if cy > py {
            Point::new(cx, y)
        } else {
            Point::new(cx, y + h)
        };
    } else if cy == py {
        return if cx > px {
            Point::new(x, cy)
        } else {
            Point::new(x + w, cy)
        };
    }

    let (mut tx, mut ty) = (cx, cy);
    if orthogonal {
        if px >= x && px <= x + w {
            tx = px;
        } else if py >= y && py <= y + h {
            ty = py;
        }
    }

    let (from, to) = (Point::new(px, py), Point::new(tx, ty));
    let (top, bottom) = (Point::new(cx, y), Point::new(cx, y + h));
    let (left, right) = (Point::new(x, cy), Point::new(x + w, cy));
    let hit = if px < cx {
        if py < cy {
            side_hit(from, to, top, left)
        } else {
            side_hit(from, to, bottom, left)
        }
    } else if py < cy {
        side_hit(from, to, top, right)
    } else {
        side_hit(from, to, bottom, right)
    };
    hit.unwrap_or(Point::new(cx, cy))
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Rect = Rect::new(0.0, 0.0, 100.0, 50.0);

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
    }

    #[test]
    fn rectangle_sides() {
        assert!(close(
            rectangle(B, Point::new(200.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        assert!(close(
            rectangle(B, Point::new(-50.0, 25.0), false),
            Point::new(0.0, 25.0)
        ));
        assert!(close(
            rectangle(B, Point::new(50.0, -80.0), false),
            Point::new(50.0, 0.0)
        ));
        assert!(close(
            rectangle(B, Point::new(50.0, 300.0), false),
            Point::new(50.0, 50.0)
        ));
        // Diagonal towards the corner hits the corner.
        assert!(close(
            rectangle(B, Point::new(150.0, 75.0), false),
            Point::new(100.0, 50.0)
        ));
    }

    #[test]
    fn ellipse_axes_and_diagonal() {
        assert!(close(
            ellipse(B, Point::new(300.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        assert!(close(
            ellipse(B, Point::new(50.0, -10.0), false),
            Point::new(50.0, 0.0)
        ));
        let p = ellipse(B, Point::new(150.0, 75.0), false);
        let (nx, ny) = ((p.x - 50.0) / 50.0, (p.y - 25.0) / 25.0);
        assert!((nx * nx + ny * ny - 1.0).abs() < 1e-9);
    }

    #[test]
    fn rhombus_vertices_and_edge() {
        assert!(close(
            rhombus(B, Point::new(50.0, -20.0), false),
            Point::new(50.0, 0.0)
        ));
        assert!(close(
            rhombus(B, Point::new(500.0, 25.0), false),
            Point::new(100.0, 25.0)
        ));
        let p = rhombus(B, Point::new(150.0, 75.0), false);
        assert!(close(p, Point::new(75.0, 37.5)));
    }
}
