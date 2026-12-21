//! Performance of the editable model on a 5,000-element diagram
//! (docs/specs/03-document-model.md, "Measured"). Run with
//! `cargo run --release -p diagrove-replica --example perf`.

use std::fmt::Write as _;
use std::time::Instant;

use diagrove_geom::Point;
use diagrove_replica::{Op, Replica, StyleValue};

const VERTICES: usize = 3000;
const EDGES: usize = 2000;
const OPS: usize = 10_000;

fn diagram() -> String {
    let mut xml = String::from(
        "<mxfile><diagram id=\"p\" name=\"Page-1\"><mxGraphModel dx=\"800\" dy=\"600\" grid=\"1\" \
         gridSize=\"10\"><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>",
    );
    for i in 0..VERTICES {
        let (x, y) = ((i % 60) * 160, (i / 60) * 100);
        write!(
            xml,
            "<mxCell id=\"v{i}\" value=\"Step {i}\" style=\"rounded=1;whiteSpace=wrap;html=1;\
             fillColor=#dae8fc;strokeColor=#6c8ebf;\" vertex=\"1\" parent=\"1\"><mxGeometry \
             x=\"{x}\" y=\"{y}\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>"
        )
        .unwrap();
    }
    for i in 0..EDGES {
        let (s, t) = (i % VERTICES, (i * 7 + 1) % VERTICES);
        write!(
            xml,
            "<mxCell id=\"e{i}\" style=\"edgeStyle=orthogonalEdgeStyle;rounded=0;html=1;\" \
             edge=\"1\" parent=\"1\" source=\"v{s}\" target=\"v{t}\"><mxGeometry relative=\"1\" \
             as=\"geometry\"/></mxCell>"
        )
        .unwrap();
    }
    xml.push_str("</root></mxGraphModel></diagram></mxfile>");
    xml
}

fn op(i: usize) -> Op {
    let page = "p".to_owned();
    let id = format!("v{}", (i * 31) % VERTICES);
    match i % 10 {
        // A drag: most operations in an editing session are moves.
        0..=6 => Op::Move {
            page,
            id,
            to: Point::new((i % 977) as f64, (i % 613) as f64),
        },
        7 | 8 => Op::SetStyle {
            page,
            id,
            key: "fillColor".into(),
            value: StyleValue::Value(format!("#{:06x}", i * 37 % 0xff_ffff)),
        },
        _ => Op::SetLabel {
            page,
            id,
            text: format!("Step {i} edited"),
        },
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let xml = diagram();
    let t = Instant::now();
    let document = diagrove_compat_drawio::import(xml.as_bytes())
        .unwrap()
        .document;
    let elements = document.pages[0].elements().len();
    println!(
        "source file: {} bytes, {elements} elements, parsed in {:.1} ms",
        xml.len(),
        ms(t)
    );

    let t = Instant::now();
    let mut a = Replica::from_document(&document, 1).unwrap();
    println!("build replica from document: {:.1} ms", ms(t));
    a.take_updates();

    let snapshot = a.snapshot();
    let shallow = a.shallow_snapshot();
    println!(
        "snapshot: {} bytes; shallow snapshot: {} bytes",
        snapshot.len(),
        shallow.len()
    );
    let t = Instant::now();
    let mut b = Replica::load(&snapshot, 2).unwrap();
    println!(
        "load snapshot (storage and plain document): {:.1} ms",
        ms(t)
    );
    let t = Instant::now();
    let _ = Replica::load(&shallow, 3).unwrap();
    println!("load shallow snapshot: {:.1} ms", ms(t));

    let t = Instant::now();
    let mut changes = 0;
    for i in 0..OPS {
        changes += a.apply(op(i)).unwrap().len();
    }
    let applied = ms(t);
    println!(
        "apply {OPS} operations, one undo step each: {applied:.1} ms ({:.1} us each), {changes} change events",
        applied * 1000.0 / OPS as f64
    );
    let updates = a.take_updates();
    let bytes: usize = updates.iter().map(Vec::len).sum();
    println!(
        "{} updates, {bytes} bytes ({} bytes each)",
        updates.len(),
        bytes / updates.len().max(1)
    );

    let t = Instant::now();
    for u in &updates {
        b.import(u).unwrap();
    }
    println!(
        "import {} updates one by one on a second replica: {:.1} ms",
        updates.len(),
        ms(t)
    );
    assert_eq!(a.document(), b.document());

    let after = a.snapshot();
    println!(
        "snapshot after the operations: {} bytes; shallow: {} bytes",
        after.len(),
        a.shallow_snapshot().len()
    );
    let t = Instant::now();
    let _ = Replica::load(&after, 4).unwrap();
    println!("load that snapshot: {:.1} ms", ms(t));

    let t = Instant::now();
    let mut undone = 0;
    while undone < 1000 && a.can_undo() {
        a.undo().unwrap();
        undone += 1;
    }
    println!("undo {undone} steps: {:.1} ms", ms(t));

    let t = Instant::now();
    let written = diagrove_compat_drawio::export(a.document());
    println!("export: {} bytes in {:.1} ms", written.len(), ms(t));
}
