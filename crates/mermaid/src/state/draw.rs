//! The state diagram as a page (06, "Roles (third round)" and "Layout (third round)"):
//! every state a shape, a composite a container that holds its states, every
//! transition connected to its ends, placed by the compound layered layout the
//! flowchart uses.
//!
//! Notes. The layout knows ranks, not sides, so a note is not a node of its own: a
//! state with notes is placed as one wider box that has room for them beside the
//! state, and a composite with notes stands in an undrawn cluster whose padding is
//! that room. With ranks running down, the notes stand level with their state; with
//! ranks running sideways they stand above its top, so that a transition arriving
//! from the side does not run through them.

use std::collections::HashMap;

use diagrove_geom::{Point, Rect};
use diagrove_graphlayout::compound::{self, Cluster, End, Graph, Options};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::{Fonts, TextStyle};

use super::parse::MAX_DEPTH;
use crate::flowchart::draw::apply_styles;
use crate::structure::{Direction, Error, State, StateKind, StateNotePlacement};
use crate::ROLE;

const FONT_SIZE: f64 = 14.0;
const SMALL_FONT_SIZE: f64 = 12.0;
const ROOT: &str = "0";
const LAYER: &str = "1";
const MARGIN: f64 = 20.0;
/// Between a note and its state, and between two notes of one state.
const NOTE_GAP: f64 = 20.0;
const NOTE_STACK_GAP: f64 = 8.0;
/// A fork or join bar: its length at least, and its thickness.
const BAR_LENGTH: f64 = 70.0;
const BAR_THICKNESS: f64 = 10.0;

fn up(v: f64) -> f64 {
    // Whole and even, so that centres are whole too.
    (v / 2.0).ceil() * 2.0
}

fn element(id: String, parent: &str, kind: ElementKind, role: String) -> Element {
    Element {
        id,
        parent: Some(parent.to_owned()),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: vec![(ROLE.to_owned(), role)],
        passthrough: Vec::new(),
    }
}

/// The composite each state is in: the first state with the id its `parent` names,
/// when that is a composite, without cycles.
fn parents(d: &State, at: &HashMap<&str, usize>) -> Vec<Option<usize>> {
    let n = d.states.len();
    let mut parent: Vec<Option<usize>> = d
        .states
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let p = *at.get(s.parent.as_deref()?)?;
            (p != i && d.states[p].kind == StateKind::Composite).then_some(p)
        })
        .collect();
    // A state that reaches itself going up loses its parent.
    let mut seen = vec![0u8; n];
    for start in 0..n {
        if seen[start] != 0 {
            continue;
        }
        let mut path = vec![start];
        seen[start] = 1;
        loop {
            let last = path[path.len() - 1];
            match parent[last] {
                Some(p) if seen[p] == 0 => {
                    seen[p] = 1;
                    path.push(p);
                }
                Some(p) if seen[p] == 1 => {
                    parent[last] = None;
                    break;
                }
                _ => break,
            }
        }
        for s in path {
            seen[s] = 2;
        }
    }
    parent
}

/// Where the line from the centre of `r` towards `to` leaves `r`.
fn leave(r: Rect, to: Point) -> Point {
    let c = centre(r);
    let (dx, dy) = (to.x - c.x, to.y - c.y);
    let mut t: f64 = 1.0;
    if dx.abs() > 1e-9 {
        t = t.min(r.width / 2.0 / dx.abs());
    }
    if dy.abs() > 1e-9 {
        t = t.min(r.height / 2.0 / dy.abs());
    }
    Point {
        x: c.x + dx * t,
        y: c.y + dy * t,
    }
}

fn centre(r: Rect) -> Point {
    Point {
        x: r.x + r.width / 2.0,
        y: r.y + r.height / 2.0,
    }
}

/// The middle of a line through `points`, by length.
fn middle(points: &[Point]) -> Point {
    let length = |a: Point, b: Point| ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let total: f64 = points.windows(2).map(|w| length(w[0], w[1])).sum();
    let mut left = total / 2.0;
    for w in points.windows(2) {
        let l = length(w[0], w[1]);
        if l >= left && l > 0.0 {
            let t = left / l;
            return Point {
                x: w[0].x + (w[1].x - w[0].x) * t,
                y: w[0].y + (w[1].y - w[0].y) * t,
            };
        }
        left -= l;
    }
    points.first().copied().unwrap_or(Point { x: 0.0, y: 0.0 })
}

/// A box of the layout on the page: whole numbers, edge by edge, so that what did
/// not overlap before does not after.
fn on_page(r: Rect) -> Rect {
    let (x, y) = ((r.x + MARGIN).round(), (r.y + MARGIN).round());
    Rect::new(
        x,
        y,
        (r.x + r.width + MARGIN).round() - x,
        (r.y + r.height + MARGIN).round() - y,
    )
}

/// The notes on one side of a state: which, and the room they take stacked.
#[derive(Clone, Default)]
struct Side {
    notes: Vec<usize>,
    width: f64,
    height: f64,
}

impl Side {
    fn add(&mut self, note: usize, (w, h): (f64, f64)) {
        if !self.notes.is_empty() {
            self.height += NOTE_STACK_GAP;
        }
        self.notes.push(note);
        self.width = self.width.max(w);
        self.height += h;
    }
}

/// How a state with descriptions is divided: the height of its title, and the size
/// of the whole.
struct Described {
    title: f64,
}

pub(super) fn layout(d: &State, fonts: &Fonts) -> Result<Page, Error> {
    let text = TextStyle {
        size: FONT_SIZE,
        bold: false,
        italic: false,
    };
    let small = TextStyle {
        size: SMALL_FONT_SIZE,
        bold: false,
        italic: false,
    };
    let n = d.states.len();
    let sideways = matches!(d.direction, Direction::LR | Direction::RL);

    // Who is who. The first of two with one id counts.
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (i, s) in d.states.iter().enumerate() {
        at.entry(s.id.as_str()).or_insert(i);
    }
    let parent = parents(d, &at);
    let mut depth = vec![0usize; n];
    for (i, slot) in depth.iter_mut().enumerate() {
        let (mut deep, mut a) = (0, i);
        while let Some(p) = parent[a] {
            deep += 1;
            a = p;
            if deep > MAX_DEPTH {
                return Err(Error::unsupported(
                    1,
                    format!("composite states nested more than {MAX_DEPTH} deep are not supported"),
                ));
            }
        }
        *slot = deep;
    }
    // A composite with states in it is a cluster; every other state is a node.
    let mut holds = vec![false; n];
    for p in parent.iter().flatten() {
        holds[*p] = true;
    }

    // The notes, by state and side.
    let mut note_size: Vec<(f64, f64)> = Vec::with_capacity(d.notes.len());
    let mut left: Vec<Side> = vec![Side::default(); n];
    let mut right: Vec<Side> = vec![Side::default(); n];
    for (k, note) in d.notes.iter().enumerate() {
        let l = fonts.layout(&note.text, &small, None);
        let size = (up(l.width + 28.0), up((l.height + 16.0).max(30.0)));
        note_size.push(size);
        if let Some(&s) = at.get(note.state.as_str()) {
            match note.placement {
                StateNotePlacement::Left => left[s].add(k, size),
                StateNotePlacement::Right => right[s].add(k, size),
            }
        }
    }
    let noted = |s: usize| !left[s].notes.is_empty() || !right[s].notes.is_empty();

    // The clusters: one for each composite that holds states, then the undrawn ones
    // around those that have notes.
    let mut cluster_of: Vec<Option<usize>> = vec![None; n];
    let mut count = 0;
    for s in 0..n {
        if holds[s] {
            cluster_of[s] = Some(count);
            count += 1;
        }
    }
    let mut around: Vec<Option<usize>> = vec![None; n];
    for s in 0..n {
        if holds[s] && noted(s) {
            around[s] = Some(count);
            count += 1;
        }
    }
    let mut clusters = vec![
        Cluster {
            parent: None,
            direction: None,
            padding: 20.0,
            title: (0.0, 0.0),
        };
        count
    ];
    // For a composite with descriptions: where they start under its top, and their
    // height.
    let mut cluster_text: Vec<Option<(f64, f64)>> = vec![None; n];
    for s in 0..n {
        let Some(c) = cluster_of[s] else { continue };
        let outer = parent[s].and_then(|p| cluster_of[p]);
        let label = &d.states[s].label;
        if !label.trim().is_empty() {
            let l = fonts.layout(label, &text, None);
            clusters[c].title = (up(l.width + 24.0), up(l.height + 8.0));
        }
        // Its descriptions stand under the label, in the room of the title.
        if !d.states[s].descriptions.is_empty() {
            let lines = d.states[s].descriptions.join("\n");
            let below = fonts.layout(&lines, &small, None);
            let (wide, head) = clusters[c].title;
            let tall = up(below.height + 10.0);
            clusters[c].title = (wide.max(up(below.width + 24.0)), head + tall);
            cluster_text[s] = Some((head, tall));
        }
        clusters[c].parent = outer;
        if let Some(w) = around[s] {
            clusters[c].parent = Some(w);
            clusters[w].parent = outer;
            let wide = left[s].width.max(right[s].width) + NOTE_GAP;
            let tall = left[s].height.max(right[s].height);
            clusters[w].padding = if sideways {
                wide.max(tall + NOTE_GAP)
            } else {
                wide.max(up(tall / 2.0))
            } + 2.0;
        }
    }

    // The nodes: every other state, with the room its notes take.
    let mut own: Vec<(f64, f64)> = vec![(0.0, 0.0); n];
    let mut described: Vec<Option<Described>> = (0..n).map(|_| None).collect();
    let mut node_of: Vec<Option<usize>> = vec![None; n];
    let mut nodes: Vec<compound::Node> = Vec::new();
    for (s, state) in d.states.iter().enumerate() {
        if holds[s] {
            continue;
        }
        let label = fonts.layout(&state.label, &text, None);
        let (w, h) = match state.kind {
            StateKind::Start => (20.0, 20.0),
            StateKind::End => (22.0, 22.0),
            StateKind::Choice => (up(label.width).max(40.0), 40.0),
            StateKind::Fork | StateKind::Join => {
                if sideways {
                    (BAR_THICKNESS, BAR_LENGTH)
                } else {
                    (up(label.width).max(BAR_LENGTH), BAR_THICKNESS)
                }
            }
            StateKind::State | StateKind::Composite => {
                if state.descriptions.is_empty() {
                    (up(label.width + 32.0), up((label.height + 20.0).max(38.0)))
                } else {
                    let lines = state.descriptions.join("\n");
                    let below = fonts.layout(&lines, &small, None);
                    let title = up(label.height + 12.0);
                    described[s] = Some(Described { title });
                    (
                        up(label.width.max(below.width) + 32.0),
                        title + up(below.height + 14.0),
                    )
                }
            }
        };
        own[s] = (w, h);
        let (mut width, mut height) = (w, h);
        if noted(s) {
            let wide = left[s].width.max(right[s].width) + NOTE_GAP;
            let tall = left[s].height.max(right[s].height);
            width = w + 2.0 * wide + 2.0;
            height = if sideways {
                h + 2.0 * (tall + NOTE_GAP) + 2.0
            } else {
                h.max(tall)
            };
        }
        node_of[s] = Some(nodes.len());
        nodes.push(compound::Node {
            width,
            height,
            cluster: parent[s].and_then(|p| cluster_of[p]),
        });
    }

    // The transitions that can be placed, with their index in the structure.
    let end = |id: &str| -> Option<(usize, End)> {
        let s = *at.get(id)?;
        Some((
            s,
            match (cluster_of[s], node_of[s]) {
                (Some(c), _) => End::Cluster(c),
                (None, Some(v)) => End::Node(v),
                (None, None) => return None,
            },
        ))
    };
    let mut placed: Vec<(usize, usize, usize)> = Vec::new();
    let mut edges: Vec<compound::Edge> = Vec::new();
    for (i, t) in d.transitions.iter().enumerate() {
        let (Some((a, source)), Some((b, target))) = (end(&t.from), end(&t.to)) else {
            continue;
        };
        let label = t
            .label
            .as_deref()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                let l = fonts.layout(l, &small, None);
                (up(l.width + 8.0), up(l.height + 4.0))
            });
        placed.push((i, a, b));
        edges.push(compound::Edge {
            source,
            target,
            min_len: 1,
            label,
        });
    }
    let graph = Graph {
        direction: match d.direction {
            Direction::TB => diagrove_graphlayout::Direction::Down,
            Direction::BT => diagrove_graphlayout::Direction::Up,
            Direction::LR => diagrove_graphlayout::Direction::Right,
            Direction::RL => diagrove_graphlayout::Direction::Left,
        },
        options: Options::default(),
        nodes,
        clusters,
        edges,
    };
    let place = compound::layout(&graph);

    // Where every state and note is on the page.
    let rect: Vec<Rect> = (0..n)
        .map(|s| match (cluster_of[s], node_of[s]) {
            (Some(c), _) => on_page(place.clusters[c]),
            (None, Some(v)) => {
                let room = on_page(place.nodes[v]);
                let (w, h) = own[s];
                Rect::new(
                    room.x + ((room.width - w) / 2.0).floor(),
                    room.y + ((room.height - h) / 2.0).floor(),
                    w,
                    h,
                )
            }
            (None, None) => Rect::new(0.0, 0.0, 0.0, 0.0),
        })
        .collect();
    // The room a state with notes was placed in: a transition enters and leaves it
    // where the layout took it to, and runs from there to the state clear of the notes.
    let room: Vec<Option<Rect>> = (0..n)
        .map(|s| match node_of[s] {
            Some(v) if noted(s) => Some(on_page(place.nodes[v])),
            _ => None,
        })
        .collect();
    let door = |s: usize, toward: Point| -> Option<Point> {
        let (room, c) = (room[s]?, centre(rect[s]));
        if sideways {
            if toward.x >= room.x + room.width {
                Some(Point {
                    x: room.x + room.width,
                    y: c.y,
                })
            } else if toward.x <= room.x {
                Some(Point { x: room.x, y: c.y })
            } else {
                None
            }
        } else if room.height <= rect[s].height {
            None
        } else if toward.y >= room.y + room.height {
            Some(Point {
                x: c.x,
                y: room.y + room.height,
            })
        } else if toward.y <= room.y {
            Some(Point { x: c.x, y: room.y })
        } else {
            None
        }
    };
    let mut note_rect: Vec<Option<Rect>> = vec![None; d.notes.len()];
    for s in 0..n {
        let r = rect[s];
        for (side, is_left) in [(&left[s], true), (&right[s], false)] {
            let mut y = if sideways {
                r.y - NOTE_GAP - side.height
            } else {
                r.y + ((r.height - side.height) / 2.0).floor()
            };
            for &k in &side.notes {
                let (w, h) = note_size[k];
                let x = if is_left {
                    r.x - NOTE_GAP - w
                } else {
                    r.x + r.width + NOTE_GAP
                };
                note_rect[k] = Some(Rect::new(x, y, w, h));
                y += h + NOTE_STACK_GAP;
            }
        }
    }

    // ---- the page -------------------------------------------------------------------

    let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
    page.root = Some(ROOT.to_owned());
    page.push(Element {
        parent: None,
        metadata: Vec::new(),
        ..element(ROOT.to_owned(), "", ElementKind::Structural, String::new())
    });
    page.push(Element {
        metadata: Vec::new(),
        ..element(
            LAYER.to_owned(),
            ROOT,
            ElementKind::Structural,
            String::new(),
        )
    });
    let state_id = |s: usize| format!("state-{s}");
    let within = |r: Rect, p: Option<usize>| -> (String, Geometry) {
        let (id, origin) = match p {
            Some(p) => (state_id(p), (rect[p].x, rect[p].y)),
            None => (LAYER.to_owned(), (0.0, 0.0)),
        };
        (
            id,
            Geometry {
                x: r.x - origin.0,
                y: r.y - origin.1,
                width: r.width,
                height: r.height,
                ..Geometry::default()
            },
        )
    };

    // The states, the outer ones first so that a container precedes what it holds.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&s| (depth[s], s));
    for s in order {
        let state = &d.states[s];
        let (parent_id, geometry) = within(rect[s], parent[s]);
        let mut e = element(
            state_id(s),
            &parent_id,
            ElementKind::Shape,
            format!("state:{}", state.id),
        );
        e.label = state.label.clone();
        let colours = format!(
            "fillColor=#ECECFF;strokeColor=#9370DB;fontColor=#333333;fontSize={FONT_SIZE};"
        );
        let dark = "fillColor=#333333;strokeColor=#333333;";
        let mut style = Style::parse(&match state.kind {
            StateKind::Start => format!("ellipse;html=0;aspect=fixed;{dark}"),
            StateKind::End => format!("ellipse;shape=endState;html=0;aspect=fixed;{dark}"),
            StateKind::Choice => format!("rhombus;html=0;noLabel=1;{colours}"),
            StateKind::Fork | StateKind::Join => format!("rounded=0;html=0;noLabel=1;{dark}"),
            StateKind::State | StateKind::Composite if holds[s] => format!(
                "rounded=1;absoluteArcSize=1;arcSize=12;html=0;container=1;collapsible=0;\
                 recursiveResize=0;verticalAlign=top;fillColor=#ffffff;strokeColor=#9370DB;\
                 fontColor=#333333;fontSize={FONT_SIZE};"
            ),
            StateKind::State | StateKind::Composite if described[s].is_some() => {
                format!("rounded=1;absoluteArcSize=1;arcSize=12;html=0;verticalAlign=top;spacingTop=2;{colours}")
            }
            StateKind::State | StateKind::Composite => format!("rounded=1;html=0;{colours}"),
        });
        if matches!(
            state.kind,
            StateKind::State | StateKind::Composite | StateKind::Choice
        ) {
            apply_styles(&mut style, &state.style, false);
        }
        e.style = style;
        e.geometry = Some(geometry);
        page.push(e);

        // The descriptions: a line under the label, and the lines below it.
        let parts = match (&described[s], cluster_text[s]) {
            (Some(Described { title }), _) => Some((*title, own[s].0, own[s].1 - *title)),
            (None, Some((head, tall))) => Some((head, rect[s].width, tall)),
            (None, None) => None,
        };
        if let Some((title, w, tall)) = parts {
            let stroke = page
                .get(&state_id(s))
                .and_then(|e| e.style.get("strokeColor"))
                .unwrap_or("#9370DB")
                .to_owned();
            let font = page
                .get(&state_id(s))
                .and_then(|e| e.style.get("fontColor"))
                .unwrap_or("#333333")
                .to_owned();
            let mut line = element(
                format!("state-{s}-line"),
                &state_id(s),
                ElementKind::Shape,
                format!("part:state:{}", state.id),
            );
            line.connectable = false;
            line.style = Style::parse(&format!(
                "line;html=0;strokeWidth=1;strokeColor={stroke};fillColor=none;"
            ));
            line.geometry = Some(Geometry {
                x: 0.0,
                y: title - 4.0,
                width: w,
                height: 8.0,
                ..Geometry::default()
            });
            page.push(line);
            let mut below = element(
                format!("state-{s}-text"),
                &state_id(s),
                ElementKind::Shape,
                format!("part:state:{}", state.id),
            );
            below.connectable = false;
            below.label = state.descriptions.join("\n");
            below.style = Style::parse(&format!(
                "text;html=0;align=center;verticalAlign=middle;strokeColor=none;fillColor=none;\
                 fontColor={font};fontSize={SMALL_FONT_SIZE};"
            ));
            below.geometry = Some(Geometry {
                x: 0.0,
                y: title,
                width: w,
                height: tall,
                ..Geometry::default()
            });
            page.push(below);
        }
    }

    // The notes, each in the composite its state is in.
    for (k, note) in d.notes.iter().enumerate() {
        let (Some(r), Some(&s)) = (note_rect[k], at.get(note.state.as_str())) else {
            continue;
        };
        let (parent_id, geometry) = within(r, parent[s]);
        let mut e = element(
            format!("note-{k}"),
            &parent_id,
            ElementKind::Shape,
            format!("note:{k}"),
        );
        e.label = note.text.clone();
        e.style = Style::parse(&format!(
            "shape=note;size=10;html=0;fillColor=#fff5ad;strokeColor=#aaaa33;fontColor=#333333;\
             fontSize={SMALL_FONT_SIZE};"
        ));
        e.geometry = Some(geometry);
        page.push(e);
    }

    for (k, &(i, a, b)) in placed.iter().enumerate() {
        let t = &d.transitions[i];
        let route = &place.edges[k];
        let mut points: Vec<Point> = route
            .points
            .iter()
            .map(|p| Point {
                x: (p.x + MARGIN).round(),
                y: (p.y + MARGIN).round(),
            })
            .collect();
        if a != b {
            let first = points.first().copied().unwrap_or(centre(rect[b]));
            if let Some(p) = door(a, first).filter(|p| *p != first) {
                points.insert(0, p);
            }
            let last = points.last().copied().unwrap_or(centre(rect[a]));
            if let Some(p) = door(b, last).filter(|p| *p != last) {
                points.push(p);
            }
        }
        let mut e = element(
            format!("transition-{i}"),
            LAYER,
            ElementKind::Edge,
            format!("transition:{i}"),
        );
        e.source = Some(state_id(a));
        e.target = Some(state_id(b));
        e.style = Style::parse(&format!(
            "html=0;rounded=1;endArrow=classic;startArrow=none;endFill=1;strokeWidth=1;\
             strokeColor=#333333;fontColor=#333333;fontSize={SMALL_FONT_SIZE};\
             labelBackgroundColor=#e8e8e8;"
        ));
        let mut geometry = Geometry {
            relative: true,
            ..Geometry::default()
        };
        if let (Some(label), Some(room)) = (t.label.as_deref(), route.label) {
            e.label = label.to_owned();
            // The label sits at the middle of the line; the offset takes it from
            // there to its room.
            let (ra, rb) = (rect[a], rect[b]);
            let mut line = Vec::with_capacity(points.len() + 2);
            line.push(leave(ra, points.first().copied().unwrap_or(centre(rb))));
            line.extend(points.iter().copied());
            line.push(leave(rb, points.last().copied().unwrap_or(centre(ra))));
            let mid = middle(&line);
            geometry.offset = Some(Point {
                x: (room.x + MARGIN - mid.x).round(),
                y: (room.y + MARGIN - mid.y).round(),
            });
        } else if let Some(label) = t.label.as_deref() {
            e.label = label.to_owned();
        }
        geometry.points = points;
        e.geometry = Some(geometry);
        page.push(e);
    }

    // The line from each note to its state.
    for (k, note) in d.notes.iter().enumerate() {
        let (Some(_), Some(&s)) = (note_rect[k], at.get(note.state.as_str())) else {
            continue;
        };
        let mut e = element(
            format!("note-{k}-link"),
            LAYER,
            ElementKind::Edge,
            format!("part:note:{k}"),
        );
        e.source = Some(format!("note-{k}"));
        e.target = Some(state_id(s));
        e.style = Style::parse(
            "html=0;endArrow=none;startArrow=none;dashed=1;strokeWidth=1;strokeColor=#aaaa33;",
        );
        e.geometry = Some(Geometry {
            relative: true,
            ..Geometry::default()
        });
        page.push(e);
    }
    Ok(page)
}
