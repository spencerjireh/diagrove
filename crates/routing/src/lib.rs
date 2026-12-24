//! Edge routing (docs/specs/05-rendering-and-text.md).
//!
//! [`route`] computes the absolute points of an edge the way draw.io's view does:
//! fixed connection points first, then the edge style (orthogonal, segment, elbow,
//! entity relation, loop, isometric), then floating ends on the terminals'
//! perimeters. [`polyline::line_path`] turns the points into the painted line,
//! optionally with rounded corners; [`curve`] paints curved edges, [`jumps`] line
//! jumps, [`arrow`] the edges drawn as outlines, and [`along`] places labels.

pub mod along;
pub mod arrow;
pub mod curve;
pub mod edge_style;
pub mod jumps;
pub mod marker;
pub mod perimeter;
pub mod polyline;
mod view;

use diagrove_geom::{Point, Rect};
pub use edge_style::EdgeStyle;
pub use perimeter::Perimeter;
pub use view::{connection_point, perimeter_point, route};

/// Direction masks used by port constraints (mxConstants.DIRECTION_MASK_*).
pub mod mask {
    pub const NONE: u32 = 0;
    pub const WEST: u32 = 1;
    pub const NORTH: u32 = 2;
    pub const SOUTH: u32 = 4;
    pub const EAST: u32 = 8;
    pub const ALL: u32 = 15;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    pub fn from_style(name: &str) -> Option<Direction> {
        match name {
            "north" => Some(Direction::North),
            "east" => Some(Direction::East),
            "south" => Some(Direction::South),
            "west" => Some(Direction::West),
            _ => None,
        }
    }
}

/// Parses a `portConstraint` style value into the sides it names, as a combination
/// of [`mask`] bits. Upstream tests for the substrings, so `northsouth` names two.
pub fn port_constraint_mask(value: &str) -> u32 {
    let mut m = mask::NONE;
    if value.contains("north") {
        m |= mask::NORTH;
    }
    if value.contains("west") {
        m |= mask::WEST;
    }
    if value.contains("south") {
        m |= mask::SOUTH;
    }
    if value.contains("east") {
        m |= mask::EAST;
    }
    m
}

/// A fixed connection point on a terminal (`exitX`/`exitY`, `entryX`/`entryY`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedPoint {
    /// Position as fractions of the terminal's width and height.
    pub x: f64,
    pub y: f64,
    /// Absolute offset added after the relative position.
    pub dx: f64,
    pub dy: f64,
    /// Project the point onto the terminal's perimeter.
    pub on_perimeter: bool,
}

/// The shape an edge end is connected to, as far as routing reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terminal {
    /// Unrotated bounds of the connected shape.
    pub bounds: Rect,
    /// Rotation of the shape in degrees.
    pub rotation: f64,
    /// `None` for `perimeter=none`: floating ends then use the centre.
    pub perimeter: Option<Perimeter>,
    /// The shape's own `perimeterSpacing`.
    pub spacing: f64,
    pub flip_h: bool,
    pub flip_v: bool,
    /// The shape's `direction` style, when present.
    pub direction: Option<Direction>,
    /// `anchorPointDirection` (default on): fixed points turn with `direction`.
    pub anchor_point_direction: bool,
    /// Sides named by the shape's `portConstraint`, see [`port_constraint_mask`].
    pub port_constraint: Option<u32>,
    /// `portConstraintRotation=1`: the constraint turns with the shape.
    pub port_constraint_rotation: bool,
    /// `routingCenterX` / `routingCenterY` as fractions of the size.
    pub routing_center: Point,
    /// The shape's `x` when its geometry is relative (entity relation style).
    pub relative_x: Option<f64>,
    /// `perimeter=centerPerimeter`: every end is the centre.
    pub center_perimeter: bool,
    /// Where a floating end sits when there is no perimeter, instead of the centre
    /// of the bounds: the middle of the route when the terminal is itself an edge.
    pub anchor: Option<Point>,
}

impl Terminal {
    pub fn new(bounds: Rect) -> Self {
        Self {
            bounds,
            rotation: 0.0,
            perimeter: Some(Perimeter::Rectangle),
            spacing: 0.0,
            flip_h: false,
            flip_v: false,
            direction: None,
            anchor_point_direction: true,
            port_constraint: None,
            port_constraint_rotation: false,
            routing_center: Point::ZERO,
            relative_x: None,
            center_perimeter: false,
            anchor: None,
        }
    }

    /// The stand-in upstream's edge styles use for an end that is already known:
    /// an empty state at that point.
    pub(crate) fn at(p: Point) -> Self {
        Self {
            perimeter: None,
            ..Self::new(Rect::new(p.x, p.y, 0.0, 0.0))
        }
    }

    pub(crate) fn routing_center_x(&self) -> f64 {
        self.bounds.center().x + self.routing_center.x * self.bounds.width
    }

    pub(crate) fn routing_center_y(&self) -> f64 {
        self.bounds.center().y + self.routing_center.y * self.bounds.height
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
// Kept `Copy`: ends are passed around by value throughout the routers.
#[allow(clippy::large_enum_variant)]
pub enum End {
    Terminal(Terminal),
    /// An unconnected end at an absolute position.
    Point(Point),
}

/// The edge's own routing-related style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// `edgeStyle`, unless `noEdgeStyle=1`.
    pub style: Option<EdgeStyle>,
    /// `loopStyle`; draw.io's default is the loop style.
    pub loop_style: Option<EdgeStyle>,
    /// `orthogonal`, when the style sets it.
    pub orthogonal: Option<bool>,
    /// `orthogonalLoop=1`.
    pub orthogonal_loop: bool,
    /// Source and target are the same shape.
    pub is_loop: bool,
    /// `exitX`/`exitY` and friends.
    pub exit: Option<FixedPoint>,
    /// `entryX`/`entryY` and friends.
    pub entry: Option<FixedPoint>,
    /// `perimeterSpacing` of the edge.
    pub perimeter_spacing: f64,
    pub source_perimeter_spacing: f64,
    pub target_perimeter_spacing: f64,
    /// `fixedPointSpacing=1`: the spacing also applies at fixed points.
    pub fixed_point_spacing: bool,
    /// Resolved jetty sizes, see [`edge_style::jetty_size`].
    pub source_jetty: f64,
    pub target_jetty: f64,
    /// `sourcePortConstraint` / `targetPortConstraint`, see [`port_constraint_mask`].
    pub source_port_constraint: Option<u32>,
    pub target_port_constraint: Option<u32>,
    /// `segment`: length of the first segment of entity relations and loops.
    pub segment: Option<f64>,
    /// `elbow=vertical`.
    pub elbow_vertical: bool,
    /// `direction` of the edge: the side a loop leaves on.
    pub loop_direction: Direction,
    /// `innerLoopWaypoints=1`.
    pub inner_loop_waypoints: bool,
    /// Grid size of the page, the default loop segment.
    pub grid_size: f64,
}

impl Default for Edge {
    fn default() -> Self {
        Self {
            style: None,
            loop_style: Some(EdgeStyle::Loop),
            orthogonal: None,
            orthogonal_loop: false,
            is_loop: false,
            exit: None,
            entry: None,
            perimeter_spacing: 0.0,
            source_perimeter_spacing: 0.0,
            target_perimeter_spacing: 0.0,
            fixed_point_spacing: false,
            source_jetty: edge_style::ORTH_BUFFER,
            target_jetty: edge_style::ORTH_BUFFER,
            source_port_constraint: None,
            target_port_constraint: None,
            segment: None,
            elbow_vertical: false,
            loop_direction: Direction::West,
            inner_loop_waypoints: false,
            grid_size: 10.0,
        }
    }
}

/// Computes the absolute points of an edge without an edge style: start, waypoints,
/// end.
pub fn route_straight(source: &End, target: &End, waypoints: &[Point]) -> Vec<Point> {
    route(&Edge::default(), source, target, waypoints)
}

/// JavaScript's `Math.round`: halves round towards positive infinity.
pub(crate) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(x: f64, y: f64) -> Terminal {
        Terminal::new(Rect::new(x, y, 100.0, 50.0))
    }

    #[test]
    fn floating_ends_meet_perimeters() {
        let pts = route_straight(
            &End::Terminal(term(0.0, 0.0)),
            &End::Terminal(term(300.0, 0.0)),
            &[],
        );
        assert!(pts[0].distance(Point::new(100.0, 25.0)) < 1e-9);
        assert!(pts[1].distance(Point::new(300.0, 25.0)) < 1e-9);
    }

    #[test]
    fn waypoints_steer_the_ends() {
        let pts = route_straight(
            &End::Terminal(term(0.0, 0.0)),
            &End::Terminal(term(300.0, 0.0)),
            &[Point::new(50.0, 200.0)],
        );
        assert!(pts[0].distance(Point::new(50.0, 50.0)) < 1e-9);
        assert_eq!(pts.len(), 3);
    }

    #[test]
    fn fixed_point_is_used_as_is() {
        let edge = Edge {
            exit: Some(FixedPoint {
                x: 1.0,
                y: 0.0,
                dx: 0.0,
                dy: 0.0,
                on_perimeter: false,
            }),
            ..Edge::default()
        };
        let pts = route(
            &edge,
            &End::Terminal(term(0.0, 0.0)),
            &End::Point(Point::new(500.0, 500.0)),
            &[],
        );
        assert_eq!(pts, vec![Point::new(100.0, 0.0), Point::new(500.0, 500.0)]);
    }

    #[test]
    fn rotated_terminal_rotates_the_perimeter() {
        let mut t = term(0.0, 0.0);
        t.rotation = 90.0;
        // After a quarter turn the shape is 50 wide and 100 tall around (50, 25).
        let pts = route_straight(&End::Terminal(t), &End::Point(Point::new(500.0, 25.0)), &[]);
        assert!((pts[0].x - 75.0).abs() < 1e-9 && (pts[0].y - 25.0).abs() < 1e-9);
    }

    #[test]
    fn port_constraint_masks() {
        assert_eq!(port_constraint_mask("north"), mask::NORTH);
        assert_eq!(port_constraint_mask("eastwest"), mask::EAST | mask::WEST);
        assert_eq!(port_constraint_mask("none"), mask::NONE);
    }
}
