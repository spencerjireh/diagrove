//! The reference stub's sequence diagram layout: participants in a row, one line per
//! message, frames around blocks. Written for this crate only, to keep the rules of 06
//! ("Layout", sequence diagram).

use super::fault::Faulty;
use super::page::{line, shape, Out};
use crate::structure::{Head, Item, MessageLine, ParticipantKind, Placement, Sequence};
use diagrove_geom::{Point, Rect};
use diagrove_model::Element;
use diagrove_text::{Fonts, TextStyle};
use std::collections::HashMap;

const BOX_H: f64 = 40.0;

struct Lay<'a> {
    s: &'a Sequence,
    fonts: &'a Fonts,
    fault: Faulty,
    centre: Vec<f64>,
    index: HashMap<&'a str, usize>,
    y: f64,
    messages: usize,
    notes: usize,
    blocks: usize,
    activations: usize,
    /// Activations that are open, per participant: the index and where it starts.
    active: HashMap<usize, Vec<(usize, f64)>>,
    last_message_y: f64,
    frames: Vec<Element>,
    bars: Vec<(usize, Element)>,
    lines: Vec<Element>,
    boxes: Vec<Element>,
    parts: Vec<Element>,
}

fn measure(fonts: &Fonts, text: &str) -> (f64, f64) {
    let style = TextStyle {
        size: 12.0,
        bold: false,
        italic: false,
    };
    let l = fonts.layout(text, &style, None);
    (l.width, l.height)
}

fn union(a: Option<Rect>, b: Rect) -> Option<Rect> {
    Some(match a {
        Some(a) => a.union(&b),
        None => b,
    })
}

pub fn layout(s: &Sequence, fonts: &Fonts, fault: Faulty, out: &mut Out) {
    let n = s.participants.len();
    let widths: Vec<f64> = s
        .participants
        .iter()
        .map(|p| (measure(fonts, &p.label).0 + 30.0).max(100.0))
        .collect();
    let mut left = vec![0.0; n];
    let mut x = 0.0;
    for k in 0..n {
        let i = if fault.on("participants-reversed") {
            n - 1 - k
        } else {
            k
        };
        left[i] = x;
        x += if fault.on("participants-overlap") {
            20.0
        } else {
            widths[i] + 60.0
        };
    }
    let top = |i: usize| {
        if fault.on("tops-stepped") {
            i as f64 * 10.0
        } else {
            0.0
        }
    };
    let centre: Vec<f64> = (0..n).map(|i| left[i] + widths[i] / 2.0).collect();
    let mut lay = Lay {
        s,
        fonts,
        fault,
        centre,
        index: s
            .participants
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect(),
        y: BOX_H + n as f64 * 10.0 + 30.0,
        messages: 0,
        notes: 0,
        blocks: 0,
        activations: 0,
        active: HashMap::new(),
        last_message_y: 0.0,
        frames: Vec::new(),
        bars: Vec::new(),
        lines: Vec::new(),
        boxes: Vec::new(),
        parts: Vec::new(),
    };
    lay.items(&s.items, 0);
    let bottom = lay.y + 30.0;
    // Activations that nothing ends run to the bottom.
    let open: Vec<(usize, Vec<(usize, f64)>)> = lay.active.drain().collect();
    for (who, stack) in open {
        for (index, from) in stack {
            lay.bar(who, index, from, bottom - 10.0);
        }
    }

    for (b, bx) in s.boxes.iter().enumerate() {
        let members: Vec<usize> = bx
            .participants
            .iter()
            .filter_map(|p| lay.index.get(p.as_str()).copied())
            .collect();
        if members.is_empty() {
            continue;
        }
        let x0 = members.iter().map(|&i| left[i]).fold(f64::MAX, f64::min) - 10.0;
        let mut x1 = members
            .iter()
            .map(|&i| left[i] + widths[i])
            .fold(f64::MIN, f64::max)
            + 10.0;
        if fault.on("box-misses-last") {
            x1 = members.iter().map(|&i| left[i]).fold(f64::MIN, f64::max) + 5.0;
        }
        let mut style = String::from("rounded=0;verticalAlign=top;");
        match &bx.color {
            Some(c) if c.starts_with('#') => style += &format!("fillColor={c};"),
            _ => style += "fillColor=none;",
        }
        out.push(shape(
            &format!("box-{b}"),
            None,
            &format!("box:{b}"),
            bx.label.as_deref().unwrap_or(""),
            &style,
            Rect::new(x0, -30.0, x1 - x0, bottom + BOX_H + 40.0),
        ));
    }
    for e in lay.frames.drain(..) {
        out.push(e);
    }
    for (i, p) in s.participants.iter().enumerate() {
        let x = if fault.on("lifeline-off-centre") {
            left[i]
        } else {
            lay.centre[i]
        };
        let to = if fault.on("lifeline-short") {
            bottom - 40.0
        } else {
            bottom
        };
        out.push(line(
            &format!("lifeline-{i}"),
            &format!("lifeline:{}", p.id),
            "",
            "endArrow=none;dashed=1;",
            &[Point::new(x, top(i) + BOX_H), Point::new(x, to)],
        ));
    }
    lay.bars.sort_by_key(|(index, _)| *index);
    for (_, e) in lay.bars.drain(..) {
        out.push(e);
    }
    for e in lay.lines.drain(..) {
        out.push(e);
    }
    for e in lay.boxes.drain(..) {
        out.push(e);
    }
    for e in lay.parts.drain(..) {
        out.push(e);
    }
    for (i, p) in s.participants.iter().enumerate() {
        let style = match p.kind {
            ParticipantKind::Participant => "rounded=0;",
            ParticipantKind::Actor => "shape=umlActor;verticalLabelPosition=bottom;",
        };
        let label = if fault.on("participant-label-is-id") {
            &p.id
        } else {
            &p.label
        };
        out.push(shape(
            &format!("participant-{i}"),
            None,
            &format!("participant:{}", p.id),
            label,
            style,
            Rect::new(left[i], top(i), widths[i], BOX_H),
        ));
        if !fault.on("end-box-missing") {
            out.push(shape(
                &format!("participant-end-{i}"),
                None,
                &format!("participant-end:{}", p.id),
                label,
                style,
                Rect::new(left[i], bottom, widths[i], BOX_H),
            ));
        }
    }
}

impl Lay<'_> {
    fn who(&self, id: &str) -> usize {
        self.index.get(id).copied().unwrap_or(0)
    }

    fn bar(&mut self, who: usize, index: usize, from: f64, to: f64) {
        if self.fault.on("activation-missing") {
            return;
        }
        let x = self.centre.get(who).copied().unwrap_or(0.0);
        self.bars.push((
            index,
            shape(
                &format!("activation-{index}"),
                None,
                &format!("activation:{index}"),
                "",
                "rounded=0;fillColor=#f4f4f4;",
                Rect::new(x - 5.0, from, 10.0, (to - from).max(10.0)),
            ),
        ));
    }

    fn begin(&mut self, who: usize) {
        let index = self.activations;
        self.activations += 1;
        self.active.entry(who).or_default().push((index, self.y));
    }

    fn end(&mut self, who: usize) {
        if let Some((index, from)) = self.active.get_mut(&who).and_then(Vec::pop) {
            self.bar(who, index, from, self.y);
        }
    }

    /// Places the items; returns the box of what they drew.
    fn items(&mut self, items: &[Item], depth: usize) -> Option<Rect> {
        let mut extent: Option<Rect> = None;
        let mut after_message = false;
        let mut section_messages = 0;
        for item in items {
            match item {
                Item::Message(m) => {
                    let (a, b) = (self.who(&m.from), self.who(&m.to));
                    if !(after_message && self.fault.on("messages-same-height")) {
                        self.y += 40.0;
                    }
                    after_message = true;
                    let y = self.y;
                    self.last_message_y = y;
                    let (xa, mut xb) = (self.centre[a], self.centre[b]);
                    let points = if a == b {
                        let out = if self.fault.on("self-message-left") {
                            xa - 40.0
                        } else {
                            xa + 40.0
                        };
                        self.y += 20.0;
                        vec![
                            Point::new(xa, y),
                            Point::new(out, y),
                            Point::new(out, y + 20.0),
                            Point::new(xa, y + 20.0),
                        ]
                    } else {
                        if self.fault.on("message-to-neighbour") {
                            let towards = if a < b { b - 1 } else { b + 1 };
                            xb = if towards == a {
                                (xa + xb) / 2.0
                            } else {
                                self.centre[towards]
                            };
                        }
                        let slant = if self.fault.on("message-slanted") {
                            15.0
                        } else {
                            0.0
                        };
                        vec![Point::new(xa, y), Point::new(xb, y + slant)]
                    };
                    let mut style = String::from("rounded=0;");
                    style += match m.head {
                        Head::None => "endArrow=none;",
                        Head::Arrow => "endArrow=block;",
                        Head::Cross => "endArrow=cross;",
                        Head::Open => "endArrow=open;",
                        Head::Both => "endArrow=block;startArrow=block;",
                    };
                    if m.line == MessageLine::Dotted {
                        style += "dashed=1;";
                    }
                    let index = if self.fault.on("message-index-by-section") {
                        section_messages
                    } else {
                        self.messages
                    };
                    section_messages += 1;
                    let text = if self.fault.on("message-label-missing") {
                        String::new()
                    } else if self.s.autonumber {
                        format!("{}. {}", self.messages + 1, m.text)
                    } else {
                        m.text.clone()
                    };
                    self.messages += 1;
                    let x0 = points.iter().map(|p| p.x).fold(f64::MAX, f64::min);
                    let x1 = points.iter().map(|p| p.x).fold(f64::MIN, f64::max);
                    extent = union(extent, Rect::new(x0, y, x1 - x0, self.y - y));
                    self.lines.push(line(
                        &format!("message-{}", self.messages - 1),
                        &format!("message:{index}"),
                        &text,
                        &style,
                        &points,
                    ));
                    if m.activate {
                        self.begin(b);
                    }
                    if m.deactivate {
                        self.end(a);
                    }
                }
                Item::Note(note) => {
                    let (tw, th) = measure(self.fonts, &note.text);
                    let (mut w, h) = (tw + 20.0, th + 14.0);
                    let xs: Vec<f64> = note
                        .participants
                        .iter()
                        .map(|p| self.centre[self.who(p)])
                        .collect();
                    let first = xs.first().copied().unwrap_or(0.0);
                    let x = match note.placement {
                        Placement::Right => first + 10.0,
                        Placement::Left if self.fault.on("note-wrong-side") => first + 10.0,
                        Placement::Left => first - 10.0 - w,
                        Placement::Over if xs.len() > 1 && self.fault.on("note-over-narrow") => {
                            w = 60.0;
                            first - 30.0
                        }
                        Placement::Over => {
                            let lo = xs.iter().copied().fold(f64::MAX, f64::min);
                            let hi = xs.iter().copied().fold(f64::MIN, f64::max);
                            w = w.max(hi - lo + 40.0);
                            (lo + hi) / 2.0 - w / 2.0
                        }
                    };
                    let y = if self.fault.on("note-at-top") {
                        BOX_H + 5.0
                    } else {
                        self.y += 15.0;
                        let y = self.y;
                        self.y += h;
                        y
                    };
                    after_message = false;
                    let r = Rect::new(x, y, w, h);
                    extent = union(extent, r);
                    self.boxes.push(shape(
                        &format!("note-{}", self.notes),
                        None,
                        &format!("note:{}", self.notes),
                        &note.text,
                        "shape=note;size=8;fillColor=#fff5ad;",
                        r,
                    ));
                    self.notes += 1;
                }
                Item::Activate(p) => {
                    let who = self.who(p);
                    self.begin(who);
                }
                Item::Deactivate(p) => {
                    let who = self.who(p);
                    self.end(who);
                }
                Item::Block(b) => {
                    let index = self.blocks;
                    self.blocks += 1;
                    self.y += 15.0;
                    let top = self.y;
                    self.y += 25.0;
                    let mut inner: Option<Rect> = None;
                    let mut dividers = Vec::new();
                    let mut last_inside = None;
                    for (k, section) in b.sections.iter().enumerate() {
                        if k > 0 {
                            self.y += 10.0;
                            dividers.push(self.y);
                            self.y += 20.0;
                        }
                        let before = self.messages;
                        if let Some(r) = self.items(&section.items, depth + 1) {
                            inner = union(inner, r);
                        }
                        if self.messages > before {
                            last_inside = Some(self.last_message_y);
                        }
                    }
                    self.y += 15.0;
                    let mut bottom = self.y;
                    if let (true, Some(y)) = (self.fault.on("frame-misses-last"), last_inside) {
                        bottom = y - 5.0;
                    }
                    let (lo, hi) = match inner {
                        Some(r) => (r.x, r.right()),
                        None => (
                            self.centre.iter().copied().fold(f64::MAX, f64::min),
                            self.centre.iter().copied().fold(f64::MIN, f64::max),
                        ),
                    };
                    let (lo, hi) = if lo > hi { (0.0, 100.0) } else { (lo, hi) };
                    let frame = Rect::new(lo - 15.0, top, hi - lo + 30.0, bottom - top);
                    let drawn = if depth > 0 && self.fault.on("nested-frame-wider") {
                        Rect::new(frame.x - 80.0, frame.y, frame.width + 160.0, frame.height)
                    } else {
                        frame
                    };
                    extent = union(extent, frame);
                    self.frames.push(shape(
                        &format!("block-{index}"),
                        None,
                        &format!("block:{index}"),
                        "",
                        "rounded=0;fillColor=none;",
                        drawn,
                    ));
                    let kind = serde_json::to_value(b.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    let title = match b.sections.first() {
                        Some(s) if !s.label.is_empty() => format!("{kind} [{}]", s.label),
                        _ => kind,
                    };
                    self.parts.push(shape(
                        &format!("block-{index}-label"),
                        None,
                        &format!("part:block:{index}"),
                        &title,
                        "text;align=left;verticalAlign=top;",
                        Rect::new(frame.x + 4.0, top + 2.0, 60.0, 18.0),
                    ));
                    for (k, y) in dividers.into_iter().enumerate() {
                        self.parts.push(line(
                            &format!("block-{index}-divider-{k}"),
                            &format!("part:block:{index}"),
                            b.sections.get(k + 1).map_or("", |s| s.label.as_str()),
                            "endArrow=none;dashed=1;",
                            &[Point::new(frame.x, y), Point::new(frame.right(), y)],
                        ));
                    }
                }
            }
        }
        extent
    }
}
