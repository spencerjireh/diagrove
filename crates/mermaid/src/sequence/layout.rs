//! The sequence diagram's layout: the structure to one page of plain draw.io shapes
//! and edges (06, "Layout: Sequence diagram").
//!
//! Lifelines are placed left to right, far enough apart for what runs between them;
//! then the items are placed top to bottom in document order. Everything is a direct
//! child of the one layer, in page coordinates, and nothing is connected: a message
//! is an edge between two fixed points, so it stays where the layout put it.

use std::collections::HashMap;

use diagrove_geom::Point;
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::{Color, Style};
use diagrove_text::{Fonts, TextStyle};

use super::parse::MAX_DEPTH;
use crate::structure::{
    Block, BlockKind, Error, Item, Message, MessageHead, MessageLine, Note, NotePlacement,
    ParticipantKind, Sequence,
};
use crate::ROLE;

const ROOT: &str = "0";
const LAYER: &str = "1";

const FONT_SIZE: f64 = 12.0;
/// Space kept around the whole diagram.
const MARGIN: f64 = 20.0;

const BOX_MIN_WIDTH: f64 = 100.0;
const BOX_MIN_HEIGHT: f64 = 40.0;
const BOX_PAD_X: f64 = 16.0;
const BOX_PAD_Y: f64 = 12.0;
const ACTOR_WIDTH: f64 = 30.0;
const ACTOR_HEIGHT: f64 = 60.0;
/// Free space between neighbouring participants.
const PARTICIPANT_GAP: f64 = 40.0;
/// Padding of a `box` around its participants.
const GROUP_PAD: f64 = 10.0;

const MESSAGE_PAD: f64 = 16.0;
/// From a message's label to its line, and from the line to what follows.
const LABEL_GAP: f64 = 4.0;
const ROW_GAP: f64 = 14.0;
const SELF_WIDTH: f64 = 36.0;
const SELF_HEIGHT: f64 = 20.0;
const SELF_LABEL_GAP: f64 = 6.0;

const ACTIVATION_WIDTH: f64 = 10.0;
const ACTIVATION_MIN_HEIGHT: f64 = 10.0;
/// How far the bar of a nested activation is moved right, by depth. Kept small: a
/// message ends within 12 of its lifeline.
const ACTIVATION_SHIFT: [f64; 3] = [0.0, 5.0, 7.0];

const NOTE_PAD_X: f64 = 10.0;
const NOTE_PAD_Y: f64 = 6.0;
/// From a lifeline to a note beside it: clear of any activation bar.
const NOTE_GAP: f64 = 14.0;
/// How far a note over participants reaches past their lifelines.
const NOTE_OVER: f64 = 20.0;

const FRAME_PAD: f64 = 14.0;
const FRAME_TAB_HEIGHT: f64 = 20.0;
const NUMBER_SIZE: f64 = 16.0;

const PARTICIPANT_STYLE: &str = "rounded=0;fillColor=#ECECFF;strokeColor=#9370DB;fontSize=12;";
/// An actor is a box without a border that holds the name, with the figure drawn
/// above the name as a part: a label outside its shape is not needed.
const ACTOR_STYLE: &str =
    "rounded=0;fillColor=none;strokeColor=none;verticalAlign=bottom;fontSize=12;";
const FIGURE_STYLE: &str = "shape=umlActor;fillColor=#ECECFF;strokeColor=#9370DB;";
const LIFELINE_STYLE: &str = "endArrow=none;strokeColor=#999999;";
const ACTIVATION_STYLE: &str = "rounded=0;fillColor=#F4F4F4;strokeColor=#666666;";
const NOTE_STYLE: &str = "rounded=0;fillColor=#FFF5AD;strokeColor=#AAAA33;fontSize=12;";
const DIVIDER_STYLE: &str = "endArrow=none;dashed=1;strokeColor=#9370DB;";
const SECTION_LABEL_STYLE: &str =
    "text;align=left;verticalAlign=middle;fillColor=none;strokeColor=none;fontSize=12;";
const NUMBER_STYLE: &str =
    "ellipse;fillColor=#333333;strokeColor=none;fontColor=#FFFFFF;fontSize=10;";

/// A horizontal extent.
type Span = Option<(f64, f64)>;

fn join(a: Span, lo: f64, hi: f64) -> Span {
    Some(match a {
        Some((l, h)) => (l.min(lo), h.max(hi)),
        None => (lo, hi),
    })
}

struct Measure<'a> {
    fonts: &'a Fonts,
    seen: HashMap<String, (f64, f64)>,
}

impl Measure<'_> {
    /// The width and height of `text` at the label size, in whole units; nothing for
    /// an empty text.
    fn size(&mut self, text: &str) -> (f64, f64) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        if let Some(&size) = self.seen.get(text) {
            return size;
        }
        let style = TextStyle {
            size: FONT_SIZE,
            bold: false,
            italic: false,
        };
        let layout = self.fonts.layout(text, &style, None);
        let size = (layout.width.ceil(), layout.height.ceil());
        self.seen.insert(text.to_owned(), size);
        size
    }
}

fn element(id: String, role: String, kind: ElementKind, label: &str, style: &str) -> Element {
    Element {
        id,
        parent: Some(LAYER.to_owned()),
        kind,
        label: label.to_owned(),
        style: Style::parse(style),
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

fn shape(id: String, role: String, label: &str, style: &str, rect: [f64; 4]) -> Element {
    let mut e = element(id, role, ElementKind::Shape, label, style);
    e.geometry = Some(Geometry {
        x: rect[0],
        y: rect[1],
        width: rect[2],
        height: rect[3],
        ..Geometry::default()
    });
    e
}

fn edge(id: String, role: String, label: &str, style: &str, route: &[Point]) -> Element {
    let mut e = element(id, role, ElementKind::Edge, label, style);
    let last = route.len().saturating_sub(1);
    e.geometry = Some(Geometry {
        relative: true,
        source_point: route.first().copied(),
        target_point: route.last().copied(),
        points: route.get(1..last).unwrap_or_default().to_vec(),
        ..Geometry::default()
    });
    e
}

fn structural(id: &str, parent: Option<&str>) -> Element {
    let mut e = element(
        id.to_owned(),
        String::new(),
        ElementKind::Structural,
        "",
        "",
    );
    e.parent = parent.map(str::to_owned);
    e.metadata.clear();
    e
}

/// A colour as draw.io style entries: `key=#rrggbb;` and, when it is translucent,
/// the opacity.
fn fill(color: Option<&str>, fallback: &str) -> String {
    let Some(color) = color.map(str::trim).filter(|c| !c.is_empty()) else {
        return format!("fillColor={fallback};");
    };
    if color.eq_ignore_ascii_case("transparent") {
        return "fillColor=none;".to_owned();
    }
    match Color::parse(color) {
        Some(c) if c.a == 0 => "fillColor=none;".to_owned(),
        Some(c) => {
            let mut s = format!("fillColor=#{:02X}{:02X}{:02X};", c.r, c.g, c.b);
            if c.a < 255 {
                let percent = (f64::from(c.a) / 255.0 * 100.0).round();
                s.push_str(&format!("fillOpacity={percent};"));
            }
            s
        }
        None => format!("fillColor={fallback};"),
    }
}

struct Lane {
    /// The lifeline's x.
    x: f64,
    /// Half the width its header needs.
    half: f64,
    actor: bool,
    /// The activations that are open, outermost first: their index and where they
    /// start.
    open: Vec<(usize, f64)>,
}

impl Lane {
    /// The centre of the innermost open activation bar.
    fn bar(&self) -> Option<f64> {
        let depth = self.open.len().checked_sub(1)?;
        Some(self.x + ACTIVATION_SHIFT[depth.min(ACTIVATION_SHIFT.len() - 1)])
    }

    /// Where a message leaves or reaches this lifeline on the given side.
    fn port(&self, right: bool) -> f64 {
        match self.bar() {
            Some(c) if right => c + ACTIVATION_WIDTH / 2.0,
            Some(c) => c - ACTIVATION_WIDTH / 2.0,
            None => self.x,
        }
    }
}

struct Placer<'a> {
    diagram: &'a Sequence,
    measure: Measure<'a>,
    index: HashMap<&'a str, usize>,
    lanes: Vec<Lane>,
    /// The next free y.
    y: f64,
    /// Where an `activate` or `deactivate` statement takes effect: the last message
    /// or note.
    anchor: f64,
    messages: usize,
    notes: usize,
    blocks: usize,
    /// The frames of blocks, drawn over the lifelines so that their tabs read.
    frames: Vec<Element>,
    /// The `rect` blocks, drawn behind the lifelines.
    backs: Vec<Element>,
    activations: Vec<Option<Element>>,
    rows: Vec<Element>,
}

/// The structure as one page of shapes and edges, each with its role.
pub fn layout(diagram: &Sequence, fonts: &Fonts) -> Result<Page, Error> {
    let mut index = HashMap::with_capacity(diagram.participants.len());
    for (i, p) in diagram.participants.iter().enumerate() {
        index.entry(p.id.as_str()).or_insert(i);
    }
    let placer = Placer {
        diagram,
        measure: Measure {
            fonts,
            seen: HashMap::new(),
        },
        index,
        lanes: Vec::new(),
        y: 0.0,
        anchor: 0.0,
        messages: 0,
        notes: 0,
        blocks: 0,
        frames: Vec::new(),
        backs: Vec::new(),
        activations: Vec::new(),
        rows: Vec::new(),
    };
    for id in diagram.boxes.iter().flat_map(|b| &b.participants) {
        if !placer.index.contains_key(id.as_str()) {
            return Err(Error::parse(
                1,
                format!("participant {id:?} is not among the participants"),
            ));
        }
    }
    placer.check(&diagram.items, 0)?;
    let elements = placer.place();

    let mut page = Page::new("mermaid".to_owned(), "Page-1".to_owned());
    page.root = Some(ROOT.to_owned());
    page.push(structural(ROOT, None));
    page.push(structural(LAYER, Some(ROOT)));
    for e in elements {
        page.push(e);
    }
    Ok(page)
}

impl<'a> Placer<'a> {
    /// Every participant an item names is declared, and blocks are not nested beyond
    /// what the recursion here allows.
    fn check(&self, items: &[Item], depth: usize) -> Result<(), Error> {
        let known = |id: &String| {
            if self.index.contains_key(id.as_str()) {
                Ok(())
            } else {
                Err(Error::parse(
                    1,
                    format!("participant {id:?} is not among the participants"),
                ))
            }
        };
        for item in items {
            match item {
                Item::Message(m) => {
                    known(&m.from)?;
                    known(&m.to)?;
                }
                Item::Note(n) => {
                    if n.participants.is_empty() {
                        return Err(Error::parse(1, "a note names no participant"));
                    }
                    n.participants.iter().try_for_each(known)?;
                }
                Item::Activate(id) | Item::Deactivate(id) => known(id)?,
                Item::Block(b) => {
                    if depth >= MAX_DEPTH {
                        return Err(Error::unsupported(
                            1,
                            format!("blocks nested more than {MAX_DEPTH} deep are not supported"),
                        ));
                    }
                    for s in &b.sections {
                        self.check(&s.items, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn lane(&self, id: &str) -> usize {
        self.index[id]
    }

    /// The lanes a note names, leftmost first.
    fn note_lanes(&self, note: &Note) -> (usize, usize) {
        let lanes = note.participants.iter().map(|p| self.lane(p));
        let lo = lanes.clone().min().unwrap_or(0);
        (lo, lanes.max().unwrap_or(0))
    }

    fn note_size(&mut self, note: &Note) -> (f64, f64) {
        let (w, h) = self.measure.size(&note.text);
        (w + 2.0 * NOTE_PAD_X, h.max(FONT_SIZE) + 2.0 * NOTE_PAD_Y)
    }

    fn place(mut self) -> Vec<Element> {
        let diagram = self.diagram;
        let n = diagram.participants.len();

        // Headers: every box is as tall as the tallest, so the row reads as one.
        let labels: Vec<(f64, f64)> = diagram
            .participants
            .iter()
            .map(|p| self.measure.size(&p.label))
            .collect();
        let box_height = diagram
            .participants
            .iter()
            .zip(&labels)
            .filter(|(p, _)| p.kind == ParticipantKind::Participant)
            .map(|(_, l)| l.1 + 2.0 * BOX_PAD_Y)
            .fold(BOX_MIN_HEIGHT, f64::max);
        let actor_height = diagram
            .participants
            .iter()
            .zip(&labels)
            .filter(|(p, _)| p.kind == ParticipantKind::Actor)
            .map(|(_, l)| ACTOR_HEIGHT + LABEL_GAP + l.1.max(FONT_SIZE))
            .fold(0.0, f64::max);
        let header_height = box_height.max(actor_height);
        let widths: Vec<f64> = diagram
            .participants
            .iter()
            .zip(&labels)
            .map(|(p, l)| match p.kind {
                ParticipantKind::Participant => (l.0 + 2.0 * BOX_PAD_X).max(BOX_MIN_WIDTH),
                // An even width keeps the sides on whole units around the lifeline.
                ParticipantKind::Actor => ((l.0 + 4.0) / 2.0).ceil().max(ACTOR_WIDTH / 2.0) * 2.0,
            })
            .collect();

        // The box each participant is in, and each box's first and last lane.
        let mut group: Vec<Option<usize>> = vec![None; n];
        let mut group_lanes: Vec<Option<(usize, usize)>> = vec![None; diagram.boxes.len()];
        for (b, bx) in diagram.boxes.iter().enumerate() {
            for id in &bx.participants {
                let i = self.lane(id);
                group[i].get_or_insert(b);
                group_lanes[b] = Some(match group_lanes[b] {
                    Some((lo, hi)) => (lo.min(i), hi.max(i)),
                    None => (i, i),
                });
            }
        }
        let group_labels: Vec<(f64, f64)> = diagram
            .boxes
            .iter()
            .map(|b| self.measure.size(b.label.as_deref().unwrap_or("")))
            .collect();

        // Half the room each header needs: its box, or the label of a box that holds
        // it alone.
        let mut half: Vec<f64> = widths.iter().map(|w| (w / 2.0).ceil()).collect();
        for (b, lanes) in group_lanes.iter().enumerate() {
            if let Some((lo, hi)) = *lanes {
                if lo == hi {
                    half[lo] = half[lo].max((group_labels[b].0 / 2.0).ceil());
                }
            }
        }

        // How far each lifeline must be from one to its left: (the other, distance).
        let mut needs: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
        for j in 1..n {
            let mut d = half[j - 1] + half[j] + PARTICIPANT_GAP;
            if group[j - 1] != group[j] {
                d += GROUP_PAD
                    * f64::from(u8::from(group[j - 1].is_some()) + u8::from(group[j].is_some()));
            }
            needs[j].push((j - 1, d));
        }
        for (b, lanes) in group_lanes.iter().enumerate() {
            if let Some((lo, hi)) = *lanes {
                if lo < hi {
                    let d = group_labels[b].0 + 2.0 * GROUP_PAD - half[lo] - half[hi];
                    needs[hi].push((lo, d));
                }
            }
        }
        self.spacing(&diagram.items, &mut needs);

        let mut x = 0.0_f64;
        for j in 0..n {
            for &(i, d) in &needs[j] {
                x = x.max(self.lanes[i].x + d.ceil());
            }
            self.lanes.push(Lane {
                x,
                half: half[j],
                actor: diagram.participants[j].kind == ParticipantKind::Actor,
                open: Vec::new(),
            });
        }

        // Rows.
        let top = 0.0;
        self.y = top + header_height + ROW_GAP;
        self.anchor = self.y;
        let mut extent = None;
        self.items(&diagram.items, &mut extent);
        let bottom = self.y + ROW_GAP / 2.0;
        // Activations that nothing closed run to the end.
        for i in 0..n {
            while let Some((index, start)) = self.lanes[i].open.pop() {
                self.activation(i, index, start, bottom - ROW_GAP / 2.0);
            }
        }

        // Boxes around participants, behind everything.
        let mut out = Vec::new();
        for (b, bx) in diagram.boxes.iter().enumerate() {
            let label_height = group_labels[b].1;
            let band = if label_height > 0.0 {
                label_height + LABEL_GAP
            } else {
                0.0
            };
            let (left, right) = match group_lanes[b] {
                Some((lo, hi)) => {
                    let members = (lo..=hi).filter(|&i| group[i] == Some(b));
                    let mut left = f64::INFINITY;
                    let mut right = f64::NEG_INFINITY;
                    for i in members {
                        left = left.min(self.lanes[i].x - self.lanes[i].half);
                        right = right.max(self.lanes[i].x + self.lanes[i].half);
                    }
                    (left - GROUP_PAD, right + GROUP_PAD)
                }
                // A box without participants has nothing to stand around.
                None => (0.0, group_labels[b].0 + 2.0 * GROUP_PAD),
            };
            let style = format!(
                "rounded=0;{}strokeColor=#999999;verticalAlign=top;fontSize=12;",
                fill(bx.color.as_deref(), "none")
            );
            out.push(shape(
                format!("box-{b}"),
                format!("box:{b}"),
                bx.label.as_deref().unwrap_or(""),
                &style,
                [
                    left,
                    top - GROUP_PAD - band,
                    right - left,
                    bottom + header_height - top + 2.0 * GROUP_PAD + band,
                ],
            ));
        }
        out.append(&mut self.backs);
        for (i, p) in diagram.participants.iter().enumerate() {
            let lane = &self.lanes[i];
            let from = top + if lane.actor { actor_height } else { box_height };
            out.push(edge(
                format!("lifeline-{i}"),
                format!("lifeline:{}", p.id),
                "",
                LIFELINE_STYLE,
                &[Point::new(lane.x, from), Point::new(lane.x, bottom)],
            ));
        }
        out.extend(self.activations.drain(..).flatten());
        out.append(&mut self.frames);
        out.append(&mut self.rows);
        for (prefix, role, y) in [
            ("participant", "participant", top),
            ("participant-end", "participant-end", bottom),
        ] {
            for (i, p) in diagram.participants.iter().enumerate() {
                let lane = &self.lanes[i];
                let (style, height) = if lane.actor {
                    (ACTOR_STYLE, actor_height)
                } else {
                    (PARTICIPANT_STYLE, box_height)
                };
                out.push(shape(
                    format!("{prefix}-{i}"),
                    format!("{role}:{}", p.id),
                    &p.label,
                    style,
                    [lane.x - widths[i] / 2.0, y, widths[i], height],
                ));
                if lane.actor {
                    out.push(shape(
                        format!("{prefix}-{i}-figure"),
                        format!("part:{role}:{}", p.id),
                        "",
                        FIGURE_STYLE,
                        [lane.x - ACTOR_WIDTH / 2.0, y, ACTOR_WIDTH, ACTOR_HEIGHT],
                    ));
                }
            }
        }
        settle(&mut out);
        out
    }

    /// What the items ask of the distances between lifelines.
    fn spacing(&mut self, items: &[Item], needs: &mut [Vec<(usize, f64)>]) {
        let n = needs.len();
        for item in items {
            match item {
                Item::Message(m) => {
                    let (a, b) = (self.lane(&m.from), self.lane(&m.to));
                    let width = self.measure.size(&m.text).0;
                    if a == b {
                        if a + 1 < n {
                            let d = ACTIVATION_SHIFT[2]
                                + ACTIVATION_WIDTH / 2.0
                                + SELF_WIDTH
                                + SELF_LABEL_GAP
                                + width
                                + MESSAGE_PAD;
                            needs[a + 1].push((a, d));
                        }
                    } else {
                        let d = width + 2.0 * MESSAGE_PAD + ACTIVATION_WIDTH;
                        needs[a.max(b)].push((a.min(b), d));
                    }
                }
                Item::Note(note) => {
                    let width = self.note_size(note).0;
                    let (lo, hi) = self.note_lanes(note);
                    match note.placement {
                        NotePlacement::Right if lo + 1 < n => {
                            needs[lo + 1].push((lo, width + 2.0 * NOTE_GAP));
                        }
                        NotePlacement::Left if lo > 0 => {
                            needs[lo].push((lo - 1, width + 2.0 * NOTE_GAP));
                        }
                        NotePlacement::Over if lo == hi => {
                            let d = width / 2.0 + NOTE_GAP;
                            if lo > 0 {
                                needs[lo].push((lo - 1, d));
                            }
                            if lo + 1 < n {
                                needs[lo + 1].push((lo, d));
                            }
                        }
                        NotePlacement::Over => {
                            needs[hi].push((lo, width - 2.0 * NOTE_OVER));
                        }
                        _ => {}
                    }
                }
                Item::Activate(_) | Item::Deactivate(_) => {}
                Item::Block(b) => {
                    for s in &b.sections {
                        self.spacing(&s.items, needs);
                    }
                }
            }
        }
    }

    fn items(&mut self, items: &'a [Item], extent: &mut Span) {
        for item in items {
            match item {
                Item::Message(m) => self.message(m, extent),
                Item::Note(n) => self.note(n, extent),
                Item::Activate(id) => {
                    let i = self.lane(id);
                    self.activate(i, self.anchor);
                }
                Item::Deactivate(id) => {
                    let i = self.lane(id);
                    self.deactivate(i, self.anchor);
                }
                Item::Block(b) => self.block(b, extent),
            }
        }
    }

    fn activate(&mut self, lane: usize, y: f64) {
        self.lanes[lane].open.push((self.activations.len(), y));
        self.activations.push(None);
    }

    fn deactivate(&mut self, lane: usize, y: f64) {
        // Deactivating a participant that is not active is refused by the parser; a
        // structure built otherwise has nothing to close here.
        if let Some((index, start)) = self.lanes[lane].open.pop() {
            self.activation(lane, index, start, y);
        }
    }

    /// Draws the bar of an activation that has just been taken off its lane.
    fn activation(&mut self, lane: usize, index: usize, start: f64, end: f64) {
        let depth = self.lanes[lane].open.len();
        let centre = self.lanes[lane].x + ACTIVATION_SHIFT[depth.min(ACTIVATION_SHIFT.len() - 1)];
        let height = (end - start).max(ACTIVATION_MIN_HEIGHT);
        self.y = self.y.max(start + height + LABEL_GAP);
        self.activations[index] = Some(shape(
            format!("activation-{index}"),
            format!("activation:{index}"),
            "",
            ACTIVATION_STYLE,
            [
                centre - ACTIVATION_WIDTH / 2.0,
                start,
                ACTIVATION_WIDTH,
                height,
            ],
        ));
    }

    fn message(&mut self, m: &Message, extent: &mut Span) {
        let index = self.messages;
        self.messages += 1;
        let (a, b) = (self.lane(&m.from), self.lane(&m.to));
        let (width, height) = self.measure.size(&m.text);
        let mut style = String::from(match m.head {
            MessageHead::None => "endArrow=none;",
            MessageHead::Arrow => "endArrow=block;endFill=1;",
            MessageHead::Cross => "endArrow=cross;endSize=8;",
            MessageHead::Open => "endArrow=open;endSize=8;",
            MessageHead::Both => "startArrow=block;startFill=1;endArrow=block;endFill=1;",
        });
        if m.line == MessageLine::Dotted {
            style.push_str("dashed=1;");
        }
        style.push_str("rounded=0;strokeColor=#333333;fontSize=12;labelBackgroundColor=none;");

        let route;
        let mut offset = None;
        let mut number_at = None;
        let start;
        if a == b {
            // A loop on the right of the lifeline, its label beside it.
            let spill = ((height - SELF_HEIGHT) / 2.0).max(0.0);
            let y1 = self.y + spill;
            let y2 = y1 + SELF_HEIGHT;
            start = Point::new(self.lanes[a].port(true), y1);
            if m.activate {
                self.activate(a, y2);
            }
            let end = self.lanes[a].port(true);
            let out = start.x.max(end) + SELF_WIDTH;
            route = vec![
                start,
                Point::new(out, y1),
                Point::new(out, y2),
                Point::new(end, y2),
            ];
            style.push_str("align=left;verticalAlign=middle;");
            if width > 0.0 {
                // The label's anchor is the middle of the route, which lies on the
                // loop's outer side unless the two ends differ.
                let above = ((start.x - end) / 2.0).clamp(-SELF_HEIGHT / 2.0, SELF_HEIGHT / 2.0);
                offset = Some(Point::new(SELF_LABEL_GAP, -above));
            }
            *extent = join(
                *extent,
                self.lanes[a].x,
                out + if width > 0.0 {
                    SELF_LABEL_GAP + width
                } else {
                    0.0
                },
            );
            self.y = y2 + spill + ROW_GAP;
            self.anchor = y2;
        } else {
            let y = self.y
                + if height > 0.0 {
                    height + LABEL_GAP
                } else {
                    0.0
                };
            let right = b > a;
            let mut from = self.lanes[a].port(right);
            if self.diagram.autonumber && m.head == MessageHead::Both {
                // The number sits on the lifeline; the line starts at its rim, so
                // that the head at the start shows.
                let reach = (from - self.lanes[a].x).abs().max(NUMBER_SIZE / 2.0);
                from = self.lanes[a].x + if right { reach } else { -reach };
                number_at = Some(Point::new(self.lanes[a].x, y));
            }
            start = Point::new(from, y);
            if m.activate {
                self.activate(b, y);
            }
            let end = Point::new(self.lanes[b].port(!right), y);
            route = vec![start, end];
            style.push_str("verticalAlign=bottom;");
            *extent = join(
                *extent,
                self.lanes[a].x.min(self.lanes[b].x),
                self.lanes[a].x.max(self.lanes[b].x),
            );
            self.y = y + ROW_GAP;
            self.anchor = y;
        }
        if m.deactivate {
            self.deactivate(a, self.anchor);
        }
        let mut e = edge(
            format!("message-{index}"),
            format!("message:{index}"),
            &m.text,
            &style,
            &route,
        );
        if let (Some(g), Some(offset)) = (e.geometry.as_mut(), offset) {
            g.offset = Some(offset);
        }
        self.rows.push(e);
        if self.diagram.autonumber {
            let centre = number_at.unwrap_or(start);
            self.rows.push(shape(
                format!("message-{index}-number"),
                format!("part:message:{index}"),
                &(index + 1).to_string(),
                NUMBER_STYLE,
                [
                    centre.x - NUMBER_SIZE / 2.0,
                    centre.y - NUMBER_SIZE / 2.0,
                    NUMBER_SIZE,
                    NUMBER_SIZE,
                ],
            ));
        }
    }

    fn note(&mut self, note: &Note, extent: &mut Span) {
        let index = self.notes;
        self.notes += 1;
        let (width, height) = self.note_size(note);
        let (lo, hi) = self.note_lanes(note);
        let (x_lo, x_hi) = (self.lanes[lo].x, self.lanes[hi].x);
        let (left, width) = match note.placement {
            NotePlacement::Left => (x_lo - NOTE_GAP - width, width),
            NotePlacement::Right => (x_lo + NOTE_GAP, width),
            NotePlacement::Over => {
                let width = width.max(x_hi - x_lo + 2.0 * NOTE_OVER);
                ((x_lo + x_hi) / 2.0 - width / 2.0, width)
            }
        };
        let top = self.y;
        self.rows.push(shape(
            format!("note-{index}"),
            format!("note:{index}"),
            &note.text,
            NOTE_STYLE,
            [left, top, width, height],
        ));
        *extent = join(*extent, left, left + width);
        self.y = top + height + ROW_GAP;
        self.anchor = top + height;
    }

    /// Where a block's frame is drawn: a `rect` behind the lifelines, the others over
    /// them.
    fn layer(&mut self, plain: bool) -> &mut Vec<Element> {
        if plain {
            &mut self.backs
        } else {
            &mut self.frames
        }
    }

    fn block(&mut self, block: &'a Block, extent: &mut Span) {
        let index = self.blocks;
        self.blocks += 1;
        let role = format!("block:{index}");
        let part = format!("part:{role}");
        let plain = block.kind == BlockKind::Rect;
        let kind = match block.kind {
            BlockKind::Loop => "loop",
            BlockKind::Alt => "alt",
            BlockKind::Opt => "opt",
            BlockKind::Par => "par",
            BlockKind::Critical => "critical",
            BlockKind::Break => "break",
            BlockKind::Rect => "",
        };
        let tab = if plain {
            0.0
        } else {
            self.measure.size(kind).0 + 28.0
        };

        let top = self.y;
        let mark = self.layer(plain).len();
        let mut inner = None;
        // The dividers and labels are placed once the frame's sides are known.
        let mut labels: Vec<(usize, f64, String, f64)> = Vec::new();
        let mut dividers: Vec<(usize, f64)> = Vec::new();
        let mut min_width = tab + FRAME_PAD;
        for (s, section) in block.sections.iter().enumerate() {
            let label = if section.label.is_empty() || plain {
                String::new()
            } else {
                format!("[{}]", section.label)
            };
            let (label_width, label_height) = self.measure.size(&label);
            let band = label_height.max(FRAME_TAB_HEIGHT);
            if s == 0 {
                if plain {
                    self.y = top + FRAME_PAD / 2.0;
                } else {
                    if !label.is_empty() {
                        labels.push((s, top, label, band));
                        min_width = min_width.max(tab + 6.0 + label_width + FRAME_PAD);
                    }
                    self.y = top + band + LABEL_GAP;
                }
            } else {
                let y = self.y - ROW_GAP / 2.0;
                dividers.push((s, y));
                if label.is_empty() {
                    self.y = y + ROW_GAP / 2.0;
                } else {
                    labels.push((s, y, label, band));
                    min_width = min_width.max(6.0 + label_width + FRAME_PAD);
                    self.y = y + band + LABEL_GAP;
                }
            }
            let before = self.y;
            self.items(&section.items, &mut inner);
            if self.y == before {
                // An empty section still shows.
                self.y += ROW_GAP;
            }
        }
        let bottom = self.y - ROW_GAP / 2.0;
        self.y = bottom + ROW_GAP;

        // Around what is inside; around every lifeline when nothing is.
        let (lo, hi) = inner.unwrap_or_else(|| match (self.lanes.first(), self.lanes.last()) {
            (Some(first), Some(last)) => (first.x, last.x),
            _ => (0.0, 0.0),
        });
        let left = lo - FRAME_PAD;
        let right = (hi + FRAME_PAD).max(left + min_width);
        *extent = join(*extent, left, right);

        let rect = [left, top, right - left, bottom - top];
        let frame = if plain {
            let colour = block.sections.first().map(|s| s.label.as_str());
            let style = format!("rounded=0;{}strokeColor=none;", fill(colour, "#EEEEEE"));
            shape(format!("block-{index}"), role, "", &style, rect)
        } else {
            let style = format!(
                "shape=umlFrame;width={tab};height={FRAME_TAB_HEIGHT};fillColor=#ECECFF;\
                 strokeColor=#9370DB;fontSize=12;"
            );
            shape(format!("block-{index}"), role, kind, &style, rect)
        };
        let mut parts = vec![frame];
        for (s, y) in dividers {
            parts.push(edge(
                format!("block-{index}-divider-{s}"),
                part.clone(),
                "",
                DIVIDER_STYLE,
                &[Point::new(left, y), Point::new(right, y)],
            ));
        }
        for (s, y, label, band) in labels {
            let x = left + if s == 0 { tab + 6.0 } else { 6.0 };
            let width = self.measure.size(&label).0;
            parts.push(shape(
                format!("block-{index}-label-{s}"),
                part.clone(),
                &label,
                SECTION_LABEL_STYLE,
                [x, y, width, band],
            ));
        }
        // The frame goes before the blocks nested in it, which were placed first.
        self.layer(plain).splice(mark..mark, parts);
    }
}

/// Moves everything so that the diagram starts at the margin.
fn settle(elements: &mut [Element]) {
    let mut left = f64::INFINITY;
    let mut top = f64::INFINITY;
    let mut see = |x: f64, y: f64| {
        left = left.min(x);
        top = top.min(y);
    };
    for e in elements.iter() {
        let Some(g) = &e.geometry else { continue };
        match e.kind {
            ElementKind::Shape => see(g.x, g.y),
            _ => {
                for p in g
                    .source_point
                    .iter()
                    .chain(&g.target_point)
                    .chain(&g.points)
                {
                    see(p.x, p.y);
                }
            }
        }
    }
    if !left.is_finite() || !top.is_finite() {
        return;
    }
    let (dx, dy) = (MARGIN - left.floor(), MARGIN - top.floor());
    for e in elements.iter_mut() {
        let Some(g) = &mut e.geometry else { continue };
        match e.kind {
            ElementKind::Shape => {
                g.x += dx;
                g.y += dy;
            }
            _ => {
                for p in g
                    .source_point
                    .iter_mut()
                    .chain(&mut g.target_point)
                    .chain(&mut g.points)
                {
                    p.x += dx;
                    p.y += dy;
                }
            }
        }
    }
}
