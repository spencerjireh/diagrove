//! The JSON form of operations (docs/specs/03-document-model.md, "JSON form").
//! The spec's examples are parsed here, so the documentation cannot drift from the
//! types.

use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, Geometry, PageSettings};
use diagrove_replica::{ElementInit, End, Flag, Op, Place, StyleValue};

const SPEC: &str = include_str!("../../../docs/specs/03-document-model.md");

/// One value of every operation, in the order of the spec.
fn examples() -> Vec<Op> {
    let page = || "p1".to_owned();
    vec![
        Op::CreateElement {
            page: page(),
            id: Some("a".into()),
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(ElementInit::shape(
                "rounded=1;whiteSpace=wrap;html=1;",
                "A",
                Rect::new(40.0, 40.0, 120.0, 60.0),
            )),
        },
        Op::CreateElement {
            page: page(),
            id: None,
            parent: "1".into(),
            place: Place::Above("a".into()),
            init: Box::new(ElementInit {
                kind: ElementKind::Edge,
                label: String::new(),
                style: "endArrow=classic;html=1;".into(),
                geometry: Some(Geometry {
                    relative: true,
                    target_point: Some(Point::new(300.0, 200.0)),
                    points: vec![Point::new(200.0, 70.0)],
                    ..Geometry::default()
                }),
                source: Some("a".into()),
                target: None,
                visible: true,
                connectable: true,
                collapsed: false,
                properties: vec![("owner".into(), "ops".into())],
                passthrough: Vec::new(),
            }),
        },
        Op::DeleteElements {
            page: page(),
            ids: vec!["a".into(), "b".into()],
            include_edges: false,
        },
        Op::Move {
            page: page(),
            id: "a".into(),
            to: Point::new(200.0, 80.0),
        },
        Op::Resize {
            page: page(),
            id: "a".into(),
            to: Rect::new(200.0, 80.0, 160.0, 90.0),
        },
        Op::Rotate {
            page: page(),
            id: "a".into(),
            degrees: 45.0,
        },
        Op::SetOffset {
            page: page(),
            id: "label1".into(),
            offset: Some(Point::new(0.0, -10.0)),
        },
        Op::SetStyle {
            page: page(),
            id: "a".into(),
            key: "fillColor".into(),
            value: StyleValue::Value("#dae8fc".into()),
        },
        Op::SetStyle {
            page: page(),
            id: "a".into(),
            key: "ellipse".into(),
            value: StyleValue::Token,
        },
        Op::SetStyle {
            page: page(),
            id: "a".into(),
            key: "rounded".into(),
            value: StyleValue::Unset,
        },
        Op::ReplaceStyle {
            page: page(),
            id: "a".into(),
            style: "rhombus;whiteSpace=wrap;html=1;".into(),
        },
        Op::SetLabel {
            page: page(),
            id: "a".into(),
            text: "Start".into(),
        },
        Op::SpliceLabel {
            page: page(),
            id: "a".into(),
            at: 0,
            delete: 5,
            insert: "Begin".into(),
        },
        Op::Reparent {
            page: page(),
            id: "a".into(),
            parent: "group1".into(),
            place: Place::Top,
            keep_position: true,
        },
        Op::Reorder {
            page: page(),
            id: "a".into(),
            place: Place::Below("b".into()),
        },
        Op::SetTerminal {
            page: page(),
            edge: "e1".into(),
            end: End::Target,
            terminal: Some("b".into()),
            point: None,
        },
        Op::SetTerminal {
            page: page(),
            edge: "e1".into(),
            end: End::Source,
            terminal: None,
            point: Some(Point::new(10.0, 20.0)),
        },
        Op::SetWaypoints {
            page: page(),
            edge: "e1".into(),
            points: vec![Point::new(100.0, 50.0), Point::new(100.0, 150.0)],
        },
        Op::Group {
            page: page(),
            ids: vec!["a".into(), "b".into()],
            group_id: Some("group1".into()),
            style: "group".into(),
        },
        Op::Ungroup {
            page: page(),
            id: "group1".into(),
        },
        Op::Detach {
            page: page(),
            id: "block1".into(),
        },
        Op::SetFlag {
            page: page(),
            id: "a".into(),
            flag: Flag::Visible,
            value: false,
        },
        Op::SetProperty {
            page: page(),
            id: "a".into(),
            key: "owner".into(),
            value: Some("team-a".into()),
        },
        Op::AddLayer {
            page: page(),
            id: Some("layer2".into()),
            name: "Notes".into(),
        },
        Op::RemoveLayer {
            page: page(),
            id: "layer2".into(),
        },
        Op::AddPage {
            key: Some("p2".into()),
            name: "Page-2".into(),
            index: 1,
        },
        Op::RemovePage { page: "p2".into() },
        Op::RenamePage {
            page: page(),
            name: "Overview".into(),
        },
        Op::MovePage {
            page: page(),
            index: 0,
        },
        Op::SetPageSettings {
            page: page(),
            settings: PageSettings {
                page_width: Some(850.0),
                page_height: Some(1100.0),
                background: Some("#ffffff".into()),
                grid: true,
                shadow: false,
                math: false,
            },
        },
    ]
}

/// The name of an operation's variant, from its JSON form.
fn variant(op: &Op) -> String {
    let value = serde_json::to_value(op).unwrap();
    value.as_object().unwrap().keys().next().unwrap().clone()
}

/// The `json` code blocks of the spec's "JSON form" section.
fn spec_blocks() -> Vec<String> {
    let start = SPEC.find("### JSON form").expect("the section exists");
    let section = &SPEC[start..];
    let end = section[4..].find("\n## ").map_or(section.len(), |i| i + 4);
    let mut blocks = Vec::new();
    let mut rest = &section[..end];
    while let Some(i) = rest.find("```json\n") {
        let body = &rest[i + 8..];
        let j = body.find("```").expect("closed block");
        blocks.push(body[..j].to_owned());
        rest = &body[j + 3..];
    }
    blocks
}

#[test]
fn every_operation_round_trips_through_json() {
    for op in examples() {
        let text = serde_json::to_string(&op).unwrap();
        let back: Op = serde_json::from_str(&text).unwrap();
        assert_eq!(back, op, "{text}");
    }
}

#[test]
fn the_spec_shows_every_operation_exactly_as_serialised() {
    let blocks = spec_blocks();
    let mut seen = std::collections::BTreeSet::new();
    let mut from_spec = Vec::new();
    for block in &blocks {
        // A block is one operation or an array of them.
        let value: serde_json::Value = serde_json::from_str(block).expect(block);
        let ops: Vec<Op> = if value.is_array() {
            serde_json::from_value(value).expect(block)
        } else {
            vec![serde_json::from_value(value).expect(block)]
        };
        for op in ops {
            seen.insert(variant(&op));
            from_spec.push(op);
        }
    }
    let all: std::collections::BTreeSet<String> = examples().iter().map(variant).collect();
    assert_eq!(all.len(), 26, "the example list covers every operation");
    assert_eq!(seen, all, "the spec has an example of every operation");
    // The full examples in the spec are the serialised form of the list above.
    for op in examples() {
        assert!(from_spec.contains(&op), "not in the spec: {op:?}");
    }
}

#[test]
fn optional_fields_have_the_documented_defaults() {
    let short: Op = serde_json::from_str(
        r#"{"CreateElement": {"page": "p1", "parent": "1", "init": {"kind": "Shape"}}}"#,
    )
    .unwrap();
    let Op::CreateElement {
        id, place, init, ..
    } = short
    else {
        panic!()
    };
    assert_eq!(id, None);
    assert_eq!(place, Place::Top);
    assert!(init.visible && init.connectable && !init.collapsed);
    assert_eq!(init.geometry, None);
    assert!(init.label.is_empty() && init.style.is_empty());

    let geometry: Geometry = serde_json::from_str(r#"{"x": 1, "width": 2.5}"#).unwrap();
    assert_eq!(
        geometry,
        Geometry {
            x: 1.0,
            width: 2.5,
            ..Geometry::default()
        }
    );
}

#[test]
fn unknown_fields_and_operations_are_refused() {
    for bad in [
        r#"{"Move": {"page": "p", "id": "a", "to": {"x": 0, "y": 0}, "extra": 1}}"#,
        r#"{"Move": {"page": "p", "id": "a", "to": {"x": 0, "y": 0, "z": 0}}}"#,
        r#"{"Move": {"page": "p", "id": "a"}}"#,
        r#"{"Teleport": {"page": "p"}}"#,
        r#"{"CreateElement": {"page": "p", "parent": "1", "init": {"kind": "Shape", "colour": 1}}}"#,
        r#"{"SetStyle": {"page": "p", "id": "a", "key": "k", "value": "token"}}"#,
    ] {
        assert!(serde_json::from_str::<Op>(bad).is_err(), "{bad}");
    }
}

/// Prints the examples; `cargo test -p diagrove-replica --features serde --test json
/// -- --ignored --nocapture print` regenerates the spec text.
#[test]
#[ignore]
fn print_examples() {
    for op in examples() {
        println!("{}", serde_json::to_string(&op).unwrap());
    }
}
