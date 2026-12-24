//! M2 for sequence diagrams: the rules of 06 ("Roles", "Layout", sequence diagram) on
//! the written file. Each function is one area; the sentence it checks is in
//! `super::AREAS`.

use crate::drawn::{shows, shows_at_end, Drawn};
use crate::structure::{Item, Placement, Sequence};
use diagrove_geom::Rect;
use diagrove_model::ElementKind;

const EPS: f64 = 0.01;
/// "within 12 of each, for activation bars".
const NEAR: f64 = 12.0;

pub fn applicable(s: &Sequence) -> Vec<&'static str> {
    let mut out = vec!["s-file", "s-roles", "s-labels", "s-same"];
    if !s.participants.is_empty() {
        out.extend(["s-participants", "s-lifelines"]);
    }
    let messages = s.messages();
    if messages.len() > 1 {
        out.push("s-order");
    }
    if messages.iter().any(|m| m.from != m.to) {
        out.push("s-messages");
    }
    if messages.iter().any(|m| m.from == m.to) {
        out.push("s-self");
    }
    if !s.notes().is_empty() {
        out.push("s-notes");
    }
    if !s.blocks().is_empty() {
        out.push("s-frames");
    }
    if !s.boxes.is_empty() {
        out.push("s-boxes");
    }
    out
}

pub fn check(area: &str, s: &Sequence, d: &Drawn) -> Result<(), String> {
    match area {
        "s-file" => super::flow::file(
            d,
            &[
                "participant",
                "participant-end",
                "lifeline",
                "message",
                "note",
                "block",
                "box",
                "activation",
            ],
        ),
        "s-roles" => roles(s, d),
        "s-labels" => labels(s, d),
        "s-participants" => participants(s, d),
        "s-lifelines" => lifelines(s, d),
        "s-order" => order(s, d),
        "s-messages" => messages(s, d),
        "s-self" => to_self(s, d),
        "s-notes" => notes(s, d),
        "s-frames" => frames(s, d),
        "s-boxes" => boxes(s, d),
        other => Err(format!("no such area {other}")),
    }
}

fn show(r: Rect) -> String {
    format!("{:.0},{:.0} {:.0}x{:.0}", r.x, r.y, r.width, r.height)
}

fn within(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x - EPS
        && inner.y >= outer.y - EPS
        && inner.right() <= outer.right() + EPS
        && inner.bottom() <= outer.bottom() + EPS
}

fn roles(s: &Sequence, d: &Drawn) -> Result<(), String> {
    let mut wanted: Vec<String> = Vec::new();
    for p in &s.participants {
        wanted.push(format!("participant:{}", p.id));
        wanted.push(format!("participant-end:{}", p.id));
        wanted.push(format!("lifeline:{}", p.id));
    }
    let counted = [
        ("message", s.messages().len()),
        ("note", s.notes().len()),
        ("block", s.blocks().len()),
        ("box", s.boxes.len()),
        ("activation", s.activations()),
    ];
    for (kind, n) in counted {
        wanted.extend((0..n).map(|i| format!("{kind}:{i}")));
    }
    for role in &wanted {
        let e = d.one(role)?;
        let shape =
            role.starts_with("participant") || role.starts_with("note") || role.starts_with("box");
        if shape && e.kind != ElementKind::Shape {
            return Err(format!("{role} is not a shape"));
        }
    }
    for role in d.roles.keys() {
        if !role.starts_with("part:") && !wanted.contains(role) {
            return Err(format!("{role}: the structure has no such thing"));
        }
    }
    Ok(())
}

fn labels(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for p in &s.participants {
        for kind in ["participant", "participant-end"] {
            let role = format!("{kind}:{}", p.id);
            let e = d.one(&role)?;
            if !shows(e, &p.label) {
                return Err(format!("{role} shows {:?}, not {:?}", e.label, p.label));
            }
        }
    }
    for (i, m) in s.messages().iter().enumerate() {
        let role = format!("message:{i}");
        let e = d.one(&role)?;
        let cells: Vec<_> = d.page.children(&e.id).collect();
        // With autonumber "how the number is shown is not fixed": the text must
        // still close the label, or stand in a label cell of its own.
        let found = if s.autonumber {
            shows_at_end(e, &m.text) || cells.iter().any(|c| shows_at_end(c, &m.text))
        } else {
            shows(e, &m.text) || cells.iter().any(|c| shows(c, &m.text))
        };
        if !found {
            return Err(format!("{role} shows {:?}, not {:?}", e.label, m.text));
        }
    }
    for (i, n) in s.notes().iter().enumerate() {
        let role = format!("note:{i}");
        let e = d.one(&role)?;
        if !shows(e, &n.text) {
            return Err(format!("{role} shows {:?}, not {:?}", e.label, n.text));
        }
    }
    Ok(())
}

fn participants(s: &Sequence, d: &Drawn) -> Result<(), String> {
    let rects: Vec<Rect> = s
        .participants
        .iter()
        .map(|p| d.rect(&format!("participant:{}", p.id)))
        .collect::<Result<_, _>>()?;
    for i in 1..rects.len() {
        let (a, b) = (rects[i - 1], rects[i]);
        let (pa, pb) = (&s.participants[i - 1].id, &s.participants[i].id);
        if b.x < a.right() - EPS {
            return Err(format!(
                "participant:{pb} ({}) is not to the right of participant:{pa} ({})",
                show(b),
                show(a)
            ));
        }
        if (a.y - b.y).abs() > 0.5 {
            return Err(format!(
                "the tops of participant:{pa} ({:.1}) and participant:{pb} ({:.1}) differ",
                a.y, b.y
            ));
        }
    }
    Ok(())
}

/// Where a participant's lifeline is across the page.
fn lifeline_x(d: &Drawn, id: &str) -> Result<f64, String> {
    Ok(d.rect(&format!("lifeline:{id}"))?.center().x)
}

fn lifelines(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for p in &s.participants {
        let role = format!("lifeline:{}", p.id);
        let line = d.rect(&role)?;
        let head = d.rect(&format!("participant:{}", p.id))?;
        let foot = d.rect(&format!("participant-end:{}", p.id))?;
        if line.width > NEAR {
            return Err(format!("{role} is {:.1} wide: not vertical", line.width));
        }
        if (line.center().x - head.center().x).abs() > 1.0 {
            return Err(format!(
                "{role} is at {:.1}; its box is centred at {:.1}",
                line.center().x,
                head.center().x
            ));
        }
        if line.y > head.bottom() + 1.0 || line.bottom() < foot.y - 1.0 {
            return Err(format!(
                "{role} runs from {:.1} to {:.1}; its box ends at {:.1} and its participant-end begins at {:.1}",
                line.y,
                line.bottom(),
                head.bottom(),
                foot.y
            ));
        }
    }
    Ok(())
}

fn order(s: &Sequence, d: &Drawn) -> Result<(), String> {
    let mut before: Option<f64> = None;
    for i in 0..s.messages().len() {
        let top = d.rect(&format!("message:{i}"))?.y;
        if let Some(b) = before {
            if top <= b + EPS {
                return Err(format!(
                    "message:{i} is at {top:.1}; message:{} before it is at {b:.1}",
                    i - 1
                ));
            }
        }
        before = Some(top);
    }
    Ok(())
}

fn messages(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for (i, m) in s.messages().iter().enumerate() {
        if m.from == m.to {
            continue;
        }
        let role = format!("message:{i}");
        let r = d.rect(&role)?;
        if r.height > 0.5 {
            return Err(format!(
                "{role} is not horizontal: it spans {:.1} in height",
                r.height
            ));
        }
        let (a, b) = (lifeline_x(d, &m.from)?, lifeline_x(d, &m.to)?);
        let (lo, hi) = (a.min(b), a.max(b));
        if (r.x - lo).abs() > NEAR || (r.right() - hi).abs() > NEAR {
            return Err(format!(
                "{role} runs from {:.1} to {:.1}; the lifelines of {} and {} are at {a:.1} and {b:.1}",
                r.x,
                r.right(),
                m.from,
                m.to
            ));
        }
    }
    Ok(())
}

fn to_self(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for (i, m) in s.messages().iter().enumerate() {
        if m.from != m.to {
            continue;
        }
        let role = format!("message:{i}");
        let r = d.rect(&role)?;
        let x = lifeline_x(d, &m.from)?;
        if r.x < x - NEAR || r.right() <= x {
            return Err(format!(
                "{role} spans {:.1} to {:.1}; the lifeline of {} is at {x:.1}",
                r.x,
                r.right(),
                m.from
            ));
        }
    }
    Ok(())
}

fn notes(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for (i, n) in s.notes().iter().enumerate() {
        let role = format!("note:{i}");
        let r = d.rect(&role)?;
        let xs: Vec<f64> = n
            .participants
            .iter()
            .map(|p| lifeline_x(d, p))
            .collect::<Result<_, _>>()?;
        let lo = xs.iter().copied().fold(f64::MAX, f64::min);
        let hi = xs.iter().copied().fold(f64::MIN, f64::max);
        let ok = match n.placement {
            Placement::Over => r.x <= lo + EPS && r.right() >= hi - EPS,
            Placement::Left => r.right() <= lo + 0.5,
            Placement::Right => r.x >= hi - 0.5,
        };
        if !ok {
            return Err(format!(
                "{role} ({}) is {:?} {}, whose lifelines are at {lo:.1} to {hi:.1}",
                show(r),
                n.placement,
                n.participants.join(",")
            ));
        }
    }
    // "Notes take their place in the vertical order with the messages."
    //
    // Reading: in document order, a note begins below the message before it and
    // the message after it begins below the note; two notes in a row do not go back
    // up.
    let (mut message, mut note) = (0, 0);
    let mut before: Option<(String, f64, bool)> = None;
    let mut failure = None;
    crate::structure::walk(&s.items, &mut |item| {
        let (role, is_note) = match item {
            Item::Message(_) => {
                message += 1;
                (format!("message:{}", message - 1), false)
            }
            Item::Note(_) => {
                note += 1;
                (format!("note:{}", note - 1), true)
            }
            _ => return,
        };
        if failure.is_some() {
            return;
        }
        let top = match d.rect(&role) {
            Ok(r) => r.y,
            Err(e) => {
                failure = Some(e);
                return;
            }
        };
        if let Some((prev, y, prev_note)) = &before {
            let wrong = if is_note && *prev_note {
                top < *y - EPS
            } else {
                top <= *y + EPS
            };
            if wrong && (is_note || *prev_note) {
                failure = Some(format!(
                    "{role} is at {top:.1}; {prev} before it is at {y:.1}"
                ));
            }
        }
        before = Some((role, top, is_note));
    });
    match failure {
        Some(f) => Err(f),
        None => Ok(()),
    }
}

/// The roles of the messages, notes and blocks directly or deeper inside each block,
/// by block index.
fn inside_blocks(s: &Sequence) -> Vec<Vec<String>> {
    fn go(items: &[Item], n: &mut [usize; 3], open: &mut Vec<usize>, out: &mut Vec<Vec<String>>) {
        for item in items {
            let role = match item {
                Item::Message(_) => {
                    n[0] += 1;
                    Some(format!("message:{}", n[0] - 1))
                }
                Item::Note(_) => {
                    n[1] += 1;
                    Some(format!("note:{}", n[1] - 1))
                }
                Item::Block(_) => {
                    n[2] += 1;
                    Some(format!("block:{}", n[2] - 1))
                }
                _ => None,
            };
            if let Some(role) = &role {
                for &b in open.iter() {
                    out[b].push(role.clone());
                }
            }
            if let Item::Block(b) = item {
                let index = n[2] - 1;
                out.push(Vec::new());
                open.push(index);
                for section in &b.sections {
                    go(&section.items, n, open, out);
                }
                open.pop();
            }
        }
    }
    let mut out = Vec::new();
    go(&s.items, &mut [0; 3], &mut Vec::new(), &mut out);
    out
}

fn frames(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for (b, inside) in inside_blocks(s).iter().enumerate() {
        let role = format!("block:{b}");
        let frame = d.rect(&role)?;
        for inner in inside {
            let r = d.rect(inner)?;
            if !within(r, frame) {
                return Err(format!(
                    "{role} ({}) does not contain {inner} ({})",
                    show(frame),
                    show(r)
                ));
            }
        }
    }
    Ok(())
}

fn boxes(s: &Sequence, d: &Drawn) -> Result<(), String> {
    for (b, bx) in s.boxes.iter().enumerate() {
        let role = format!("box:{b}");
        let frame = d.rect(&role)?;
        for p in &bx.participants {
            let r = d.rect(&format!("participant:{p}"))?;
            if !within(r, frame) {
                return Err(format!(
                    "{role} ({}) does not contain participant:{p} ({})",
                    show(frame),
                    show(r)
                ));
            }
        }
    }
    Ok(())
}
