//! Shared by the test files: a base document and a generator of operations.
#![allow(dead_code)]

use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, Invalid, Page, PageSettings};
use diagrove_replica::{ElementInit, End, Flag, Op, Place, Replica, StyleValue};
use proptest::prelude::*;

pub const PAGE: &str = "p";

/// One page: layer `1` with shapes `a`, `b`, `c`, container `g` holding `g1` and
/// `g2`, and edges `e1` (a to b, with a label child `e1l`) and `e2` (b to g1).
pub fn base() -> Replica {
    let mut r = Replica::new(1);
    let shape = |id: &str, parent: &str, x: f64, y: f64| Op::CreateElement {
        page: PAGE.into(),
        id: Some(id.into()),
        parent: parent.into(),
        place: Place::Top,
        init: Box::new(ElementInit::shape(
            "rounded=1;whiteSpace=wrap;html=1;",
            id,
            Rect::new(x, y, 120.0, 60.0),
        )),
    };
    let edge = |id: &str, s: &str, t: &str| Op::CreateElement {
        page: PAGE.into(),
        id: Some(id.into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::edge(
            "edgeStyle=orthogonalEdgeStyle;html=1;",
            Some(s),
            Some(t),
        )),
    };
    let mut label = ElementInit::shape("edgeLabel;html=1;", "label", Rect::default());
    label.geometry.as_mut().unwrap().relative = true;
    label.connectable = false;
    r.transact([
        Op::AddPage {
            key: Some(PAGE.into()),
            name: "Page-1".into(),
            index: 0,
        },
        shape("a", "1", 0.0, 0.0),
        shape("b", "1", 200.0, 0.0),
        shape("c", "1", 400.0, 0.0),
        shape("g", "1", 0.0, 200.0),
        shape("g1", "g", 10.0, 10.0),
        shape("g2", "g", 150.0, 10.0),
        edge("e1", "a", "b"),
        Op::CreateElement {
            page: PAGE.into(),
            id: Some("e1l".into()),
            parent: "e1".into(),
            place: Place::Top,
            init: Box::new(label),
        },
        edge("e2", "b", "g1"),
    ])
    .unwrap();
    r
}

/// A second replica of the same document.
pub fn fork(r: &Replica, peer: u64) -> Replica {
    Replica::load(&r.snapshot(), peer).unwrap()
}

pub fn ids(page: &Page) -> Vec<&str> {
    page.elements().iter().map(|e| e.id.as_str()).collect()
}

/// Structural problems that must never appear, even after concurrent edits.
/// Dangling terminals are allowed there (they read as free ends).
pub fn broken(r: &Replica, allow_dangling: bool) -> Vec<Invalid> {
    r.document()
        .pages
        .iter()
        .flat_map(Page::validate)
        .filter(|i| !(allow_dangling && matches!(i, Invalid::DanglingTerminal { .. })))
        .collect()
}

/// Raw material for one operation. It is turned into an [`Op`] against the state
/// of the replica it is applied to, so most operations name real elements while
/// some stay invalid on purpose.
#[derive(Clone, Debug)]
pub struct Seed {
    pub kind: u8,
    pub a: usize,
    pub b: usize,
    pub n: i32,
    pub m: i32,
    pub flag: bool,
    pub text: String,
}

pub fn seed() -> impl Strategy<Value = Seed> {
    (
        0u8..32,
        0usize..1000,
        0usize..1000,
        -500i32..500,
        -500i32..500,
        any::<bool>(),
        "[a-z<>&;= ]{0,6}",
    )
        .prop_map(|(kind, a, b, n, m, flag, text)| Seed {
            kind,
            a,
            b,
            n,
            m,
            flag,
            text,
        })
}

fn pick<'a>(items: &[&'a str], n: usize) -> &'a str {
    if items.is_empty() {
        "missing"
    } else {
        items[n % items.len()]
    }
}

/// Builds the operation for `seed` on `r`. `tag` keeps generated IDs distinct
/// between replicas.
pub fn resolve(seed: &Seed, r: &Replica, tag: &str, counter: &mut usize) -> Op {
    let keys: Vec<&str> = r.page_keys().collect();
    let page_key = pick(&keys, seed.a / 7).to_owned();
    let empty = Page::default();
    let page = r.page(&page_key).unwrap_or(&empty);
    let all = ids(page);
    let of = |kind: ElementKind| -> Vec<&str> {
        page.elements()
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.id.as_str())
            .collect()
    };
    let shapes = of(ElementKind::Shape);
    let edges = of(ElementKind::Edge);
    let layers: Vec<&str> = page.layers().iter().map(|e| e.id.as_str()).collect();
    let any = pick(&all, seed.a).to_owned();
    let shape = pick(&shapes, seed.a).to_owned();
    let other = pick(&shapes, seed.b).to_owned();
    let edge = pick(&edges, seed.a).to_owned();
    let layer = pick(&layers, seed.b).to_owned();
    let container = if seed.flag {
        layer.clone()
    } else {
        other.clone()
    };
    let place = match seed.b % 4 {
        0 => Place::Top,
        1 => Place::Bottom,
        2 => Place::Above(other.clone()),
        _ => Place::Below(other.clone()),
    };
    let point = Point::new(f64::from(seed.n), f64::from(seed.m) / 4.0);
    *counter += 1;
    let new_id = format!("{tag}{counter}");
    let p = page_key.clone();
    // Live Mermaid blocks (06): some new shapes are blocks, and `Detach` names one
    // when the page has any.
    let blocks: Vec<&str> = page
        .elements()
        .iter()
        .filter(|e| {
            e.kind == ElementKind::Shape
                && e.metadata
                    .iter()
                    .any(|(k, v)| k == "mermaid" && v == "block")
        })
        .map(|e| e.id.as_str())
        .collect();
    let block = if blocks.is_empty() {
        shape.clone()
    } else {
        pick(&blocks, seed.a).to_owned()
    };
    match seed.kind {
        0..=2 if seed.b % 5 == 0 => {
            let source = [
                "flowchart TD\n    A[Start] --> B[End]",
                "sequenceDiagram\n    Alice->>Bob: hi",
                "flowchart LR\n    subgraph s\n    a --> b\n    end\n    b --> c",
                "not a diagram",
            ][seed.a % 4];
            let mut init = ElementInit::shape(
                "fillColor=none;strokeColor=none;",
                source,
                Rect::new(point.x, point.y, 160.0, 120.0),
            );
            init.properties = vec![("mermaid".to_owned(), "block".to_owned())];
            Op::CreateElement {
                page: p,
                id: Some(new_id),
                parent: container,
                place,
                init: Box::new(init),
            }
        }
        0..=2 => Op::CreateElement {
            page: p,
            id: Some(new_id),
            parent: container,
            place,
            init: Box::new(ElementInit::shape(
                "rounded=0;html=1;",
                &seed.text,
                Rect::new(point.x, point.y, 80.0, 40.0),
            )),
        },
        3 => Op::CreateElement {
            page: p,
            id: if seed.flag { Some(new_id) } else { None },
            parent: layer,
            place: Place::Top,
            init: Box::new(ElementInit::edge(
                "endArrow=block;",
                Some(&shape),
                Some(&other),
            )),
        },
        4 => Op::DeleteElements {
            page: p,
            ids: vec![any],
            include_edges: seed.flag,
        },
        5 => Op::DeleteElements {
            page: p,
            ids: vec![shape, other],
            include_edges: seed.flag,
        },
        6..=9 => Op::Move {
            page: p,
            id: any,
            to: point,
        },
        10 => Op::Resize {
            page: p,
            id: shape,
            to: Rect::new(point.x, point.y, f64::from(seed.n.abs()), 30.0),
        },
        11 => Op::Rotate {
            page: p,
            id: shape,
            degrees: f64::from(seed.n),
        },
        12 | 13 => Op::SetStyle {
            page: p,
            id: any,
            key: ["fillColor", "rounded", "ellipse", "html"][seed.b % 4].into(),
            value: match seed.n.rem_euclid(3) {
                0 => StyleValue::Value(format!("#{:06x}", seed.m.unsigned_abs())),
                1 => StyleValue::Token,
                _ => StyleValue::Unset,
            },
        },
        14 => Op::ReplaceStyle {
            page: p,
            id: any,
            style: if seed.flag {
                "ellipse;fillColor=#ffffff;".into()
            } else {
                String::new()
            },
        },
        15 => Op::SetLabel {
            page: p,
            id: any,
            text: seed.text.clone(),
        },
        16 | 17 => Op::SpliceLabel {
            page: p,
            id: any.clone(),
            at: seed.b % 4,
            delete: usize::from(seed.flag),
            insert: seed.text.clone(),
        },
        18 | 19 => Op::Reparent {
            page: p,
            id: any,
            parent: container,
            place,
            keep_position: seed.n % 2 == 0,
        },
        20 | 21 => Op::Reorder {
            page: p,
            id: any,
            place,
        },
        22 => Op::SetTerminal {
            page: p,
            edge,
            end: if seed.flag { End::Source } else { End::Target },
            terminal: (seed.n % 3 != 0).then_some(other),
            point: (seed.m % 2 == 0).then_some(point),
        },
        23 => Op::SetWaypoints {
            page: p,
            edge,
            points: (0..seed.b % 3)
                .map(|i| Point::new(point.x + i as f64, point.y))
                .collect(),
        },
        24 => Op::Group {
            page: p,
            ids: if seed.flag {
                vec![shape, other]
            } else {
                vec![shape]
            },
            group_id: Some(new_id),
            style: "group".into(),
        },
        25 if seed.b % 2 == 1 => Op::Detach { page: p, id: block },
        25 => Op::Ungroup { page: p, id: shape },
        26 => Op::SetFlag {
            page: p,
            id: any,
            flag: [Flag::Visible, Flag::Connectable, Flag::Collapsed][seed.b % 3],
            value: seed.flag,
        },
        27 => Op::SetProperty {
            page: p,
            id: any,
            key: ["link", "tooltip", "owner"][seed.b % 3].into(),
            value: seed.flag.then(|| seed.text.clone()),
        },
        28 => {
            if seed.flag {
                Op::AddLayer {
                    page: p,
                    id: Some(new_id),
                    name: seed.text.clone(),
                }
            } else {
                Op::RemoveLayer { page: p, id: layer }
            }
        }
        29 => match seed.b % 4 {
            0 => Op::AddPage {
                key: Some(new_id),
                name: seed.text.clone(),
                index: seed.a % 3,
            },
            1 => Op::RemovePage { page: p },
            2 => Op::RenamePage {
                page: p,
                name: seed.text.clone(),
            },
            _ => Op::MovePage {
                page: p,
                index: seed.a % 3,
            },
        },
        30 => Op::SetPageSettings {
            page: p,
            settings: PageSettings {
                page_width: seed.flag.then_some(f64::from(seed.n.abs())),
                page_height: None,
                background: (seed.m % 2 == 0).then(|| "#ffffff".to_owned()),
                grid: seed.b % 2 == 0,
                shadow: false,
                math: seed.b % 3 == 0,
            },
        },
        _ => Op::SetOffset {
            page: p,
            id: any,
            offset: seed.flag.then_some(point),
        },
    }
}

/// One line per page and element: compact enough to read in a failure message.
pub fn lines(doc: &diagrove_model::Document) -> Vec<String> {
    let mut out = vec![format!("doc pt={:?}", doc.passthrough)];
    for p in &doc.pages {
        out.push(format!(
            "page {} name={:?} root={:?} {:?} pt={:?}",
            p.id, p.name, p.root, p.settings, p.passthrough
        ));
        for e in p.elements() {
            out.push(format!(
                "  {}/{} ^{:?} {:?} label={:?} style={:?} geo={:?} {:?}->{:?} v{}c{}x{} props={:?} pt={:?}",
                p.id,
                e.id,
                e.parent,
                e.kind,
                e.label,
                e.style.to_string(),
                e.geometry
                    .as_ref()
                    .map(|g| (g.x, g.y, g.width, g.height, g.relative, g.offset, g.source_point, g.target_point, g.points.len())),
                e.source,
                e.target,
                u8::from(e.visible),
                u8::from(e.connectable),
                u8::from(e.collapsed),
                e.metadata,
                e.passthrough
            ));
        }
    }
    out
}

/// `None` when the documents are equal, otherwise the lines that differ.
pub fn diff(a: &diagrove_model::Document, b: &diagrove_model::Document) -> Option<String> {
    if a == b {
        return None;
    }
    let (la, lb) = (lines(a), lines(b));
    let mut out = String::from("documents differ:\n");
    let n = la.len().max(lb.len());
    for i in 0..n {
        let (x, y) = (la.get(i), lb.get(i));
        if x != y {
            out += &format!("- {}\n+ {}\n", x.map_or("", |s| s), y.map_or("", |s| s));
        }
    }
    Some(out)
}

/// Panics with the differing lines when the documents are not equal.
#[track_caller]
pub fn same(a: &diagrove_model::Document, b: &diagrove_model::Document, context: &str) {
    if let Some(d) = diff(a, b) {
        panic!("{context}\n{d}");
    }
}
