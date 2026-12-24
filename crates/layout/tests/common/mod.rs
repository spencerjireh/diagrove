//! Shared by the test files: building a document and reading shapes back.
#![allow(dead_code)]

use diagrove_geom::{Point, Rect};
use diagrove_layout::{plan, Algorithm, Direction, Layout, Spacing};
use diagrove_model::{Document, Element};
use diagrove_replica::{ElementInit, Op, Place, Replica};

pub const PAGE: &str = "p";

/// A replica with one page `p` (root `0`, layer `1`).
pub fn empty() -> Replica {
    let mut r = Replica::new(1);
    r.apply(Op::AddPage {
        key: Some(PAGE.into()),
        name: "Page".into(),
        index: 0,
    })
    .unwrap();
    r
}

pub fn shape(r: &mut Replica, id: &str, parent: &str, rect: (f64, f64, f64, f64)) {
    r.apply(Op::CreateElement {
        page: PAGE.into(),
        id: Some(id.into()),
        parent: parent.into(),
        place: Place::Top,
        init: Box::new(ElementInit::shape(
            "rounded=1;whiteSpace=wrap;html=1;",
            id,
            Rect::new(rect.0, rect.1, rect.2, rect.3),
        )),
    })
    .unwrap();
}

/// An edge under layer `1` with one waypoint.
pub fn edge(r: &mut Replica, id: &str, source: &str, target: &str) {
    let mut init = ElementInit::edge("html=1;", Some(source), Some(target));
    init.geometry.as_mut().unwrap().points = vec![Point::new(7.0, 9.0)];
    r.apply(Op::CreateElement {
        page: PAGE.into(),
        id: Some(id.into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(init),
    })
    .unwrap();
}

pub fn request(algorithm: Algorithm) -> Layout {
    Layout {
        page: PAGE.into(),
        ids: None,
        algorithm,
        direction: Direction::Down,
        spacing: Spacing::default(),
    }
}

pub fn ids(list: &[&str]) -> Option<Vec<String>> {
    Some(list.iter().map(|s| (*s).to_owned()).collect())
}

/// Plans the layout and applies it; every operation must be accepted.
pub fn run(r: &mut Replica, request: &Layout) -> Vec<Op> {
    let ops = plan(r.document(), request).expect("the layout runs");
    r.transact(ops.clone())
        .expect("the operations are accepted");
    ops
}

pub fn element<'a>(doc: &'a Document, id: &str) -> &'a Element {
    doc.pages[0].get(id).unwrap_or_else(|| panic!("no {id}"))
}

/// x, y, width, height of a shape.
pub fn rect(doc: &Document, id: &str) -> (f64, f64, f64, f64) {
    let g = element(doc, id).geometry.as_ref().expect("a geometry");
    (g.x, g.y, g.width, g.height)
}

pub fn at(doc: &Document, id: &str) -> (f64, f64) {
    let r = rect(doc, id);
    (r.0, r.1)
}
