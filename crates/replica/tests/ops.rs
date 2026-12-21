//! What each operation does, including the cases the property tests cannot name:
//! exact results, refusals, change events and behaviour under concurrency.

mod common;

use common::{base, broken, fork, ids, same, PAGE};
use diagrove_geom::{Point, Rect};
use diagrove_model::{ElementKind, Geometry, Invalid};
use diagrove_replica::{
    Change, ElementInit, End, Fields, Flag, Op, OpError, Place, Replica, StyleValue,
};

fn p() -> String {
    PAGE.to_owned()
}

fn geo(r: &Replica, id: &str) -> Geometry {
    r.page(PAGE)
        .unwrap()
        .get(id)
        .unwrap()
        .geometry
        .clone()
        .unwrap()
}

fn shape(id: &str, parent: &str, place: Place) -> Op {
    Op::CreateElement {
        page: p(),
        id: Some(id.into()),
        parent: parent.into(),
        place,
        init: Box::new(ElementInit::shape(
            "rounded=0;",
            id,
            Rect::new(1.0, 2.0, 30.0, 40.0),
        )),
    }
}

/// Sends everything each replica produced to the other.
fn sync(a: &mut Replica, b: &mut Replica) {
    for u in a.take_updates() {
        b.import(&u).unwrap();
    }
    for u in b.take_updates() {
        a.import(&u).unwrap();
    }
    assert!(a.same_state(b));
    same(a.document(), b.document(), "after sync");
    same(a.document(), &a.rebuilt_document(), "a rebuilt");
    same(b.document(), &b.rebuilt_document(), "b rebuilt");
}

#[test]
fn base_document_is_in_tree_order_and_valid() {
    let r = base();
    let page = r.page(PAGE).unwrap();
    assert_eq!(
        ids(page),
        ["0", "1", "a", "b", "c", "g", "g1", "g2", "e1", "e1l", "e2"]
    );
    let tree: Vec<&str> = page.tree_order().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(tree, ids(page));
    assert!(broken(&r, false).is_empty());
    assert_eq!(r.schema_version(), diagrove_replica::SCHEMA_VERSION);
}

#[test]
fn create_places_elements_and_reports_the_change() {
    let mut r = base();
    let changes = r.apply(shape("x", "1", Place::Bottom)).unwrap();
    assert_eq!(
        changes,
        [Change::ElementAdded {
            page: p(),
            id: "x".into()
        }]
    );
    r.apply(shape("y", "1", Place::Above("a".into()))).unwrap();
    r.apply(shape("z", "1", Place::Below("g".into()))).unwrap();
    // On top of `g` means after its children, so the page stays in tree order.
    r.apply(shape("w", "1", Place::Above("g".into()))).unwrap();
    r.apply(shape("g3", "g", Place::Top)).unwrap();
    let page = r.page(PAGE).unwrap();
    assert_eq!(
        ids(page),
        ["0", "1", "x", "a", "y", "b", "c", "z", "g", "g1", "g2", "g3", "w", "e1", "e1l", "e2"]
    );
    let x = page.get("x").unwrap();
    assert_eq!(x.label, "x");
    assert_eq!(x.style.to_string(), "rounded=0;");
    assert_eq!(geo(&r, "x").rect(), Rect::new(1.0, 2.0, 30.0, 40.0));

    // A generated ID is unique and reported.
    let changes = r
        .apply(Op::CreateElement {
            page: p(),
            id: None,
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(ElementInit::edge("", Some("a"), None)),
        })
        .unwrap();
    let [Change::ElementAdded { id, .. }] = &changes[..] else {
        panic!("{changes:?}")
    };
    assert_eq!(
        r.page(PAGE).unwrap().get(id).unwrap().kind,
        ElementKind::Edge
    );
}

#[test]
fn create_refusals() {
    let mut r = base();
    let before = r.document().clone();
    assert_eq!(
        r.apply(shape("a", "1", Place::Top)),
        Err(OpError::ElementExists("a".into()))
    );
    assert_eq!(
        r.apply(shape("x", "nope", Place::Top)),
        Err(OpError::NoElement("nope".into()))
    );
    assert!(matches!(
        r.apply(shape("x", "0", Place::Top)),
        Err(OpError::BadParent { .. })
    ));
    assert!(matches!(
        r.apply(shape("x", "1", Place::Above("g1".into()))),
        Err(OpError::NotASibling { .. })
    ));
    let mut bad = ElementInit::shape("", "", Rect::new(f64::NAN, 0.0, 1.0, 1.0));
    assert!(matches!(
        r.apply(Op::CreateElement {
            page: p(),
            id: None,
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(bad.clone())
        }),
        Err(OpError::Invalid(_))
    ));
    bad.geometry = None;
    bad.source = Some("1".into());
    assert_eq!(
        r.apply(Op::CreateElement {
            page: p(),
            id: None,
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(bad)
        }),
        Err(OpError::BadTerminal("1".into()))
    );
    assert_eq!(
        r.apply(Op::Move {
            page: "other".into(),
            id: "a".into(),
            to: Point::new(0.0, 0.0)
        }),
        Err(OpError::NoPage("other".into()))
    );
    same(r.document(), &before, "refusals changed the document");
    assert!(r.take_updates().iter().all(Vec::is_empty) || r.same_state(&fork(&r, 9)));
}

#[test]
fn delete_disconnects_or_removes_attached_edges() {
    // Default (draw.io's Delete key): the edge stays, its end becomes a free point
    // where its route met the deleted shape.
    let mut r = base();
    let changes = r
        .apply(Op::DeleteElements {
            page: p(),
            ids: vec!["b".into()],
            include_edges: false,
        })
        .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(page.get("b").is_none());
    let e1 = page.get("e1").unwrap();
    assert_eq!(
        (e1.source.as_deref(), e1.target.as_deref()),
        (Some("a"), None)
    );
    assert_eq!(geo(&r, "e1").target_point, Some(Point::new(200.0, 30.0)));
    let e2 = page.get("e2").unwrap();
    assert_eq!(
        (e2.source.as_deref(), e2.target.as_deref()),
        (None, Some("g1"))
    );
    assert_eq!(geo(&r, "e2").source_point, Some(Point::new(200.0, 30.0)));
    assert!(changes.contains(&Change::ElementRemoved {
        page: p(),
        id: "b".into()
    }));
    assert!(changes.contains(&Change::ElementChanged {
        page: p(),
        id: "e1".into(),
        fields: Fields::GEOMETRY | Fields::TERMINALS
    }));
    assert!(broken(&r, false).is_empty());
    r.undo().unwrap();
    same(r.document(), base().document(), "undo of delete");

    // With edges (draw.io's Ctrl+Delete): attached edges go, with their labels.
    let mut r = base();
    r.apply(Op::DeleteElements {
        page: p(),
        ids: vec!["b".into()],
        include_edges: true,
    })
    .unwrap();
    assert_eq!(
        ids(r.page(PAGE).unwrap()),
        ["0", "1", "a", "c", "g", "g1", "g2"]
    );

    // A container takes its children; an edge into a child is freed, with the
    // point in page coordinates (g is at 0,200; g1 at 10,10 inside it).
    let mut r = base();
    r.apply(Op::DeleteElements {
        page: p(),
        ids: vec!["g".into()],
        include_edges: false,
    })
    .unwrap();
    assert_eq!(
        ids(r.page(PAGE).unwrap()),
        ["0", "1", "a", "b", "c", "e1", "e1l", "e2"]
    );
    assert_eq!(geo(&r, "e2").target_point, Some(Point::new(70.0, 210.0)));

    // The root and layers are not deleted this way.
    for (id, err) in [("0", OpError::Root), ("1", OpError::IsLayer("1".into()))] {
        assert_eq!(
            r.apply(Op::DeleteElements {
                page: p(),
                ids: vec![id.into()],
                include_edges: false
            }),
            Err(err)
        );
    }
}

#[test]
fn geometry_operations() {
    let mut r = base();
    let changes = r
        .apply(Op::Move {
            page: p(),
            id: "a".into(),
            to: Point::new(5.0, 6.0),
        })
        .unwrap();
    assert_eq!(
        changes,
        [Change::ElementChanged {
            page: p(),
            id: "a".into(),
            fields: Fields::GEOMETRY
        }]
    );
    // The same move again is not a change and not an undo step.
    let depth = r.undo_depth();
    assert!(r
        .apply(Op::Move {
            page: p(),
            id: "a".into(),
            to: Point::new(5.0, 6.0)
        })
        .unwrap()
        .is_empty());
    assert_eq!(r.undo_depth(), depth);

    r.apply(Op::Resize {
        page: p(),
        id: "a".into(),
        to: Rect::new(5.0, 6.0, 300.0, 200.0),
    })
    .unwrap();
    assert_eq!(geo(&r, "a").rect(), Rect::new(5.0, 6.0, 300.0, 200.0));
    r.apply(Op::Rotate {
        page: p(),
        id: "a".into(),
        degrees: 45.0,
    })
    .unwrap();
    assert_eq!(
        r.page(PAGE).unwrap().get("a").unwrap().style.to_string(),
        "rounded=1;whiteSpace=wrap;html=1;rotation=45;"
    );
    r.apply(Op::SetOffset {
        page: p(),
        id: "e1l".into(),
        offset: Some(Point::new(0.0, -10.0)),
    })
    .unwrap();
    assert_eq!(geo(&r, "e1l").offset, Some(Point::new(0.0, -10.0)));
    assert!(geo(&r, "e1l").relative);

    assert!(matches!(
        r.apply(Op::Resize {
            page: p(),
            id: "e1".into(),
            to: Rect::default()
        }),
        Err(OpError::WrongKind { .. })
    ));
    assert!(matches!(
        r.apply(Op::Move {
            page: p(),
            id: "1".into(),
            to: Point::default()
        }),
        Err(OpError::WrongKind { .. })
    ));
    assert!(matches!(
        r.apply(Op::Resize {
            page: p(),
            id: "a".into(),
            to: Rect::new(0.0, 0.0, -1.0, 1.0)
        }),
        Err(OpError::Invalid(_))
    ));
}

#[test]
fn style_edits_keep_the_rest_of_the_string_exact() {
    let mut r = base();
    let style = |r: &Replica| r.page(PAGE).unwrap().get("a").unwrap().style.to_string();
    let set = |r: &mut Replica, key: &str, value: StyleValue| {
        r.apply(Op::SetStyle {
            page: p(),
            id: "a".into(),
            key: key.into(),
            value,
        })
    };
    set(&mut r, "whiteSpace", StyleValue::Value("nowrap".into())).unwrap();
    assert_eq!(style(&r), "rounded=1;whiteSpace=nowrap;html=1;");
    set(&mut r, "fillColor", StyleValue::Value("#ff0000".into())).unwrap();
    set(&mut r, "ellipse", StyleValue::Token).unwrap();
    // As in draw.io's mxUtils.setStyle: a key already there changes in place, a new
    // one goes at the end, in the order they were set.
    assert_eq!(
        style(&r),
        "rounded=1;whiteSpace=nowrap;html=1;fillColor=#ff0000;ellipse;"
    );
    set(&mut r, "rounded", StyleValue::Unset).unwrap();
    assert_eq!(
        style(&r),
        "whiteSpace=nowrap;html=1;fillColor=#ff0000;ellipse;"
    );
    // No change, no undo step.
    let depth = r.undo_depth();
    assert!(set(&mut r, "rounded", StyleValue::Unset)
        .unwrap()
        .is_empty());
    assert_eq!(r.undo_depth(), depth);
    for bad in ["", "a=b", "a;b"] {
        assert!(matches!(
            set(&mut r, bad, StyleValue::Token),
            Err(OpError::Invalid(_))
        ));
    }
    assert!(matches!(
        set(&mut r, "x", StyleValue::Value("1;2".into())),
        Err(OpError::Invalid(_))
    ));
    r.apply(Op::ReplaceStyle {
        page: p(),
        id: "a".into(),
        style: "shape=cloud;;x".into(),
    })
    .unwrap();
    assert_eq!(style(&r), "shape=cloud;;x");
    r.undo().unwrap();
    assert_eq!(
        style(&r),
        "whiteSpace=nowrap;html=1;fillColor=#ff0000;ellipse;"
    );

    // Two people changing different keys of one element both win.
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    set(&mut a, "fillColor", StyleValue::Value("#111111".into())).unwrap();
    set(&mut b, "strokeColor", StyleValue::Value("#222222".into())).unwrap();
    sync(&mut a, &mut b);
    assert_eq!(
        style(&a),
        "rounded=1;whiteSpace=wrap;html=1;fillColor=#111111;strokeColor=#222222;"
    );
}

#[test]
fn labels_merge_concurrent_typing() {
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    let label = |r: &Replica| r.page(PAGE).unwrap().get("e1l").unwrap().label.clone();
    a.apply(Op::SpliceLabel {
        page: p(),
        id: "e1l".into(),
        at: 0,
        delete: 0,
        insert: "my ".into(),
    })
    .unwrap();
    b.apply(Op::SpliceLabel {
        page: p(),
        id: "e1l".into(),
        at: 5,
        delete: 0,
        insert: "s".into(),
    })
    .unwrap();
    sync(&mut a, &mut b);
    assert_eq!(label(&a), "my labels");
    // Undo takes back my typing and leaves theirs.
    a.undo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!(label(&a), "labels");

    // SetLabel is stored as a minimal edit, so it merges too.
    a.apply(Op::SetLabel {
        page: p(),
        id: "e1l".into(),
        text: "labels!".into(),
    })
    .unwrap();
    b.apply(Op::SetLabel {
        page: p(),
        id: "e1l".into(),
        text: "<b>labels".into(),
    })
    .unwrap();
    sync(&mut a, &mut b);
    assert_eq!(label(&a), "<b>labels!");
    // Indices are characters, not bytes.
    a.apply(Op::SetLabel {
        page: p(),
        id: "a".into(),
        text: "héllo wörld".into(),
    })
    .unwrap();
    a.apply(Op::SpliceLabel {
        page: p(),
        id: "a".into(),
        at: 6,
        delete: 5,
        insert: "🌍".into(),
    })
    .unwrap();
    assert_eq!(a.page(PAGE).unwrap().get("a").unwrap().label, "héllo 🌍");
    assert!(matches!(
        a.apply(Op::SpliceLabel {
            page: p(),
            id: "a".into(),
            at: 7,
            delete: 1,
            insert: String::new()
        }),
        Err(OpError::Invalid(_))
    ));
}

#[test]
fn reparent_keeps_position_and_refuses_cycles() {
    let mut r = base();
    // b is at (200, 0) on the page; g is at (0, 200).
    r.apply(Op::Reparent {
        page: p(),
        id: "b".into(),
        parent: "g".into(),
        place: Place::Bottom,
        keep_position: true,
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert_eq!(page.get("b").unwrap().parent.as_deref(), Some("g"));
    assert_eq!(geo(&r, "b").rect(), Rect::new(200.0, -200.0, 120.0, 60.0));
    // e2 joins b and g1, now both in g: draw.io keeps an edge in the nearest common
    // ancestor of its ends, so it moves into g, after g's children.
    assert_eq!(
        ids(page),
        ["0", "1", "a", "c", "g", "b", "g1", "g2", "e2", "e1", "e1l"]
    );
    assert_eq!(page.get("e2").unwrap().parent.as_deref(), Some("g"));
    // A container moves with its subtree as one block.
    r.apply(Op::Reparent {
        page: p(),
        id: "g".into(),
        parent: "a".into(),
        place: Place::Top,
        keep_position: false,
    })
    .unwrap();
    assert_eq!(
        ids(r.page(PAGE).unwrap()),
        ["0", "1", "a", "g", "b", "g1", "g2", "e2", "e1", "e1l", "c"]
    );
    // e1 joins a and b, and b is now inside a, so e1 moves into a.
    assert_eq!(
        r.page(PAGE).unwrap().get("e1").unwrap().parent.as_deref(),
        Some("a")
    );
    // Adding b to g grew g to cover its children (draw.io's extendParent): b's
    // right edge is at 320, g2's bottom at 70.
    assert_eq!(geo(&r, "g").rect(), Rect::new(0.0, 200.0, 320.0, 70.0));
    let tree: Vec<String> = r
        .page(PAGE)
        .unwrap()
        .tree_order()
        .iter()
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(tree, ids(r.page(PAGE).unwrap()));

    for (id, parent) in [("a", "a"), ("a", "g1"), ("a", "b")] {
        assert_eq!(
            r.apply(Op::Reparent {
                page: p(),
                id: id.into(),
                parent: parent.into(),
                place: Place::Top,
                keep_position: false
            }),
            Err(OpError::Cycle {
                id: id.into(),
                parent: parent.into()
            })
        );
    }
    for (id, parent) in [("a", "0"), ("1", "a")] {
        assert!(matches!(
            r.apply(Op::Reparent {
                page: p(),
                id: id.into(),
                parent: parent.into(),
                place: Place::Top,
                keep_position: false
            }),
            Err(OpError::BadParent { .. })
        ));
    }
    assert_eq!(
        r.apply(Op::Reparent {
            page: p(),
            id: "0".into(),
            parent: "a".into(),
            place: Place::Top,
            keep_position: false
        }),
        Err(OpError::Root)
    );
}

#[test]
fn concurrent_reparents_never_make_a_cycle() {
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    let mv = |id: &str, parent: &str| Op::Reparent {
        page: p(),
        id: id.into(),
        parent: parent.into(),
        place: Place::Top,
        keep_position: false,
    };
    a.apply(mv("a", "b")).unwrap();
    b.apply(mv("b", "a")).unwrap();
    sync(&mut a, &mut b);
    assert!(broken(&a, false).is_empty(), "{:?}", broken(&a, false));
    let page = a.page(PAGE).unwrap();
    let (pa, pb) = (
        page.get("a").unwrap().parent.clone().unwrap(),
        page.get("b").unwrap().parent.clone().unwrap(),
    );
    // One of the two moves took effect, the other was dropped.
    assert!(
        (pa == "b" && pb == "1") || (pa == "1" && pb == "a"),
        "a under {pa}, b under {pb}"
    );

    // The same element moved to two places ends in one, not two.
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    a.apply(mv("c", "g")).unwrap();
    b.apply(mv("c", "a")).unwrap();
    sync(&mut a, &mut b);
    assert_eq!(
        ids(a.page(PAGE).unwrap())
            .iter()
            .filter(|i| **i == "c")
            .count(),
        1
    );
    assert!(broken(&a, false).is_empty());
}

#[test]
fn reorder_changes_z_order_among_siblings() {
    let mut r = base();
    let order = |r: &Replica| -> Vec<String> {
        r.page(PAGE)
            .unwrap()
            .children("1")
            .map(|e| e.id.clone())
            .collect()
    };
    assert_eq!(order(&r), ["a", "b", "c", "g", "e1", "e2"]);
    let changes = r
        .apply(Op::Reorder {
            page: p(),
            id: "a".into(),
            place: Place::Top,
        })
        .unwrap();
    assert_eq!(
        changes,
        [Change::ElementChanged {
            page: p(),
            id: "a".into(),
            fields: Fields::ORDER
        }]
    );
    assert_eq!(order(&r), ["b", "c", "g", "e1", "e2", "a"]);
    r.apply(Op::Reorder {
        page: p(),
        id: "g".into(),
        place: Place::Bottom,
    })
    .unwrap();
    assert_eq!(order(&r), ["g", "b", "c", "e1", "e2", "a"]);
    r.apply(Op::Reorder {
        page: p(),
        id: "a".into(),
        place: Place::Above("g".into()),
    })
    .unwrap();
    r.apply(Op::Reorder {
        page: p(),
        id: "e1".into(),
        place: Place::Below("b".into()),
    })
    .unwrap();
    assert_eq!(order(&r), ["g", "a", "e1", "b", "c", "e2"]);
    // Children travel with their parent; the page stays in tree order.
    assert_eq!(
        ids(r.page(PAGE).unwrap()),
        ["0", "1", "g", "g1", "g2", "a", "e1", "e1l", "b", "c", "e2"]
    );
    assert!(matches!(
        r.apply(Op::Reorder {
            page: p(),
            id: "a".into(),
            place: Place::Above("a".into())
        }),
        Err(OpError::NotASibling { .. })
    ));
    assert_eq!(
        r.apply(Op::Reorder {
            page: p(),
            id: "0".into(),
            place: Place::Top
        }),
        Err(OpError::Root)
    );
}

#[test]
fn terminals_and_waypoints() {
    let mut r = base();
    let changes = r
        .apply(Op::SetTerminal {
            page: p(),
            edge: "e1".into(),
            end: End::Target,
            terminal: Some("c".into()),
            point: None,
        })
        .unwrap();
    assert_eq!(
        changes,
        [Change::ElementChanged {
            page: p(),
            id: "e1".into(),
            fields: Fields::TERMINALS
        }]
    );
    r.apply(Op::SetTerminal {
        page: p(),
        edge: "e1".into(),
        end: End::Source,
        terminal: None,
        point: Some(Point::new(7.0, 8.0)),
    })
    .unwrap();
    let e1 = r.page(PAGE).unwrap().get("e1").unwrap();
    assert_eq!(
        (e1.source.as_deref(), e1.target.as_deref()),
        (None, Some("c"))
    );
    assert_eq!(geo(&r, "e1").source_point, Some(Point::new(7.0, 8.0)));
    r.apply(Op::SetWaypoints {
        page: p(),
        edge: "e1".into(),
        points: vec![Point::new(1.0, 2.0), Point::new(3.0, 4.0)],
    })
    .unwrap();
    assert_eq!(
        geo(&r, "e1").points,
        [Point::new(1.0, 2.0), Point::new(3.0, 4.0)]
    );
    r.apply(Op::SetWaypoints {
        page: p(),
        edge: "e1".into(),
        points: vec![],
    })
    .unwrap();
    assert!(geo(&r, "e1").points.is_empty());

    for bad in ["1", "e1", "e1l", "0"] {
        assert_eq!(
            r.apply(Op::SetTerminal {
                page: p(),
                edge: "e1".into(),
                end: End::Source,
                terminal: Some(bad.into()),
                point: None
            }),
            Err(OpError::BadTerminal(bad.into()))
        );
    }
    assert_eq!(
        r.apply(Op::SetTerminal {
            page: p(),
            edge: "e1".into(),
            end: End::Source,
            terminal: Some("gone".into()),
            point: None
        }),
        Err(OpError::NoElement("gone".into()))
    );
    assert!(matches!(
        r.apply(Op::SetWaypoints {
            page: p(),
            edge: "a".into(),
            points: vec![]
        }),
        Err(OpError::WrongKind { .. })
    ));
}

#[test]
fn a_terminal_deleted_concurrently_reads_as_a_free_end() {
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    a.apply(Op::DeleteElements {
        page: p(),
        ids: vec!["c".into()],
        include_edges: false,
    })
    .unwrap();
    b.apply(Op::SetTerminal {
        page: p(),
        edge: "e1".into(),
        end: End::Target,
        terminal: Some("c".into()),
        point: None,
    })
    .unwrap();
    sync(&mut a, &mut b);
    let page = a.page(PAGE).unwrap();
    let e1 = page.get("e1").unwrap();
    // The reference is kept, and reported, but resolves to nothing.
    assert_eq!(e1.target.as_deref(), Some("c"));
    assert!(page.terminal(e1, false).is_none());
    assert_eq!(
        broken(&a, false),
        [Invalid::DanglingTerminal {
            edge: "e1".into(),
            source: false,
            terminal: "c".into()
        }]
    );
    // If the delete is undone the edge is connected again.
    a.undo().unwrap();
    sync(&mut a, &mut b);
    assert!(broken(&a, false).is_empty());
    assert!(a
        .page(PAGE)
        .unwrap()
        .terminal(a.page(PAGE).unwrap().get("e1").unwrap(), false)
        .is_some());
}

#[test]
fn group_and_ungroup() {
    let mut r = base();
    let before = r.document().clone();
    // b (200,0) and c (400,0), both 120 x 60.
    let changes = r
        .apply(Op::Group {
            page: p(),
            ids: vec!["c".into(), "b".into()],
            group_id: Some("grp".into()),
            style: "group".into(),
        })
        .unwrap();
    assert!(changes.contains(&Change::ElementAdded {
        page: p(),
        id: "grp".into()
    }));
    let page = r.page(PAGE).unwrap();
    let grp = page.get("grp").unwrap();
    assert_eq!(grp.style.to_string(), "group");
    assert!(!grp.connectable);
    assert_eq!(geo(&r, "grp").rect(), Rect::new(200.0, 0.0, 320.0, 60.0));
    assert_eq!(geo(&r, "b").rect(), Rect::new(0.0, 0.0, 120.0, 60.0));
    assert_eq!(geo(&r, "c").rect(), Rect::new(200.0, 0.0, 120.0, 60.0));
    // The group is on top of its parent; members keep their order inside it.
    assert_eq!(
        ids(page),
        ["0", "1", "a", "g", "g1", "g2", "e1", "e1l", "e2", "grp", "b", "c"]
    );
    assert!(broken(&r, false).is_empty());
    // Edges stay connected to the members.
    assert_eq!(page.get("e1").unwrap().target.as_deref(), Some("b"));

    r.apply(Op::Ungroup {
        page: p(),
        id: "grp".into(),
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(page.get("grp").is_none());
    assert_eq!(geo(&r, "b").rect(), Rect::new(200.0, 0.0, 120.0, 60.0));
    assert_eq!(geo(&r, "c").rect(), Rect::new(400.0, 0.0, 120.0, 60.0));
    assert_eq!(
        ids(page),
        ["0", "1", "a", "g", "g1", "g2", "e1", "e1l", "e2", "b", "c"]
    );
    r.undo().unwrap();
    r.undo().unwrap();
    same(r.document(), &before, "undo of ungroup and group");

    assert_eq!(
        r.apply(Op::Group {
            page: p(),
            ids: vec!["a".into(), "g1".into()],
            group_id: None,
            style: "group".into()
        }),
        Err(OpError::MixedParents)
    );
    assert_eq!(
        r.apply(Op::Group {
            page: p(),
            ids: vec!["e1".into()],
            group_id: None,
            style: "group".into()
        }),
        Err(OpError::NothingToGroup)
    );
    assert!(matches!(
        r.apply(Op::Ungroup {
            page: p(),
            id: "a".into()
        }),
        Err(OpError::Invalid(_))
    ));
    // draw.io removes only a group that draws nothing. g is a filled shape, so it
    // stays, with the edge attached to it; its children come out onto the layer.
    r.apply(Op::CreateElement {
        page: p(),
        id: Some("eg".into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::edge("", Some("a"), Some("g"))),
    })
    .unwrap();
    r.apply(Op::Ungroup {
        page: p(),
        id: "g".into(),
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(page.get("eg").is_some() && page.get("g").is_some());
    assert_eq!(page.children("g").count(), 0);
    assert_eq!(page.get("g1").unwrap().parent.as_deref(), Some("1"));
    assert_eq!(geo(&r, "g1").rect(), Rect::new(10.0, 210.0, 120.0, 60.0));
    assert!(broken(&r, false).is_empty());

    // A group that draws nothing goes, and an edge attached to it goes with it.
    r.apply(Op::Group {
        page: p(),
        ids: vec!["g1".into(), "g2".into()],
        group_id: Some("grp2".into()),
        style: "group".into(),
    })
    .unwrap();
    r.apply(Op::CreateElement {
        page: p(),
        id: Some("eg2".into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::edge("", Some("a"), Some("grp2"))),
    })
    .unwrap();
    r.apply(Op::Ungroup {
        page: p(),
        id: "grp2".into(),
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(page.get("eg2").is_none() && page.get("grp2").is_none());
    assert_eq!(geo(&r, "g1").rect(), Rect::new(10.0, 210.0, 120.0, 60.0));
    assert!(broken(&r, false).is_empty());
}

#[test]
fn flags_and_custom_properties() {
    let mut r = base();
    let changes = r
        .apply(Op::SetFlag {
            page: p(),
            id: "a".into(),
            flag: Flag::Visible,
            value: false,
        })
        .unwrap();
    assert_eq!(
        changes,
        [Change::ElementChanged {
            page: p(),
            id: "a".into(),
            fields: Fields::FLAGS
        }]
    );
    r.apply(Op::SetFlag {
        page: p(),
        id: "g".into(),
        flag: Flag::Collapsed,
        value: true,
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(!page.get("a").unwrap().visible && page.get("g").unwrap().collapsed);
    assert!(!page.is_effectively_visible(page.get("a").unwrap()));

    let set = |r: &mut Replica, k: &str, v: Option<&str>| {
        r.apply(Op::SetProperty {
            page: p(),
            id: "a".into(),
            key: k.into(),
            value: v.map(str::to_owned),
        })
    };
    set(&mut r, "tooltip", Some("hello")).unwrap();
    set(&mut r, "link", Some("https://example.com")).unwrap();
    let props = |r: &Replica| r.page(PAGE).unwrap().get("a").unwrap().metadata.clone();
    assert_eq!(
        props(&r),
        [
            ("link".to_owned(), "https://example.com".to_owned()),
            ("tooltip".to_owned(), "hello".to_owned())
        ]
    );
    set(&mut r, "link", None).unwrap();
    assert_eq!(props(&r).len(), 1);
    for bad in ["", "id", "label"] {
        assert!(matches!(
            set(&mut r, bad, Some("x")),
            Err(OpError::Invalid(_))
        ));
    }
}

#[test]
fn layers() {
    let mut r = base();
    r.apply(Op::AddLayer {
        page: p(),
        id: Some("L2".into()),
        name: "Notes".into(),
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    let names: Vec<(&str, &str)> = page
        .layers()
        .iter()
        .map(|l| (l.id.as_str(), l.label.as_str()))
        .collect();
    assert_eq!(names, [("1", ""), ("L2", "Notes")]);
    r.apply(shape("n", "L2", Place::Top)).unwrap();
    r.apply(Op::CreateElement {
        page: p(),
        id: Some("en".into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::edge("", Some("a"), Some("n"))),
    })
    .unwrap();
    // Rename, reorder and hide use the general operations.
    r.apply(Op::SetLabel {
        page: p(),
        id: "L2".into(),
        text: "Annotations".into(),
    })
    .unwrap();
    r.apply(Op::Reorder {
        page: p(),
        id: "L2".into(),
        place: Place::Bottom,
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert_eq!(page.layers()[0].label, "Annotations");
    assert_eq!(&ids(page)[..4], ["0", "L2", "n", "1"]);
    // Elements move between layers.
    r.apply(Op::Reparent {
        page: p(),
        id: "c".into(),
        parent: "L2".into(),
        place: Place::Top,
        keep_position: true,
    })
    .unwrap();
    // Removing a layer removes its contents and frees edges from other layers.
    r.apply(Op::RemoveLayer {
        page: p(),
        id: "L2".into(),
    })
    .unwrap();
    let page = r.page(PAGE).unwrap();
    assert!(page.get("n").is_none() && page.get("c").is_none());
    assert_eq!(page.get("en").unwrap().target, None);
    assert!(broken(&r, false).is_empty());
    assert_eq!(
        r.apply(Op::RemoveLayer {
            page: p(),
            id: "1".into()
        }),
        Err(OpError::LastLayer)
    );
    assert_eq!(
        r.apply(Op::RemoveLayer {
            page: p(),
            id: "a".into()
        }),
        Err(OpError::NotALayer("a".into()))
    );
}

#[test]
fn pages() {
    let mut r = base();
    let add = |r: &mut Replica, key: &str, index: usize| {
        r.apply(Op::AddPage {
            key: Some(key.into()),
            name: format!("Page {key}"),
            index,
        })
    };
    assert_eq!(
        add(&mut r, "q", 9).unwrap(),
        [Change::PageAdded { page: "q".into() }]
    );
    add(&mut r, "front", 0).unwrap();
    add(&mut r, "mid", 1).unwrap();
    assert_eq!(
        r.page_keys().collect::<Vec<_>>(),
        ["front", "mid", "p", "q"]
    );
    let q = r.page("q").unwrap();
    assert_eq!(
        (q.id.as_str(), q.name.as_str(), q.root.as_deref()),
        ("q", "Page q", Some("0"))
    );
    assert_eq!(ids(q), ["0", "1"]);
    assert!(broken(&r, false).is_empty());
    assert_eq!(add(&mut r, "q", 0), Err(OpError::PageExists("q".into())));

    assert_eq!(
        r.apply(Op::MovePage {
            page: "q".into(),
            index: 0
        })
        .unwrap(),
        [Change::PagesReordered]
    );
    r.apply(Op::MovePage {
        page: "front".into(),
        index: 9,
    })
    .unwrap();
    assert_eq!(
        r.page_keys().collect::<Vec<_>>(),
        ["q", "mid", "p", "front"]
    );
    assert_eq!(
        r.apply(Op::RenamePage {
            page: "q".into(),
            name: "Renamed".into()
        })
        .unwrap(),
        [Change::PageChanged { page: "q".into() }]
    );
    let mut settings = r.page("q").unwrap().settings.clone();
    settings.page_width = Some(850.0);
    settings.grid = true;
    settings.background = Some("#fafafa".into());
    r.apply(Op::SetPageSettings {
        page: "q".into(),
        settings: settings.clone(),
    })
    .unwrap();
    assert_eq!(r.page("q").unwrap().settings, settings);
    assert_eq!(r.page("q").unwrap().name, "Renamed");

    // Each page has its own IDs.
    r.apply(Op::CreateElement {
        page: "q".into(),
        id: Some("a".into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::shape("", "on q", Rect::default())),
    })
    .unwrap();
    assert_eq!(r.page("q").unwrap().get("a").unwrap().label, "on q");
    assert_eq!(r.page(PAGE).unwrap().get("a").unwrap().label, "a");

    let before = r.document().clone();
    assert_eq!(
        r.apply(Op::RemovePage { page: "q".into() }).unwrap(),
        [Change::PageRemoved { page: "q".into() }]
    );
    assert!(r.page("q").is_none());
    // A removed page keeps its key.
    assert_eq!(add(&mut r, "q", 0), Err(OpError::PageExists("q".into())));
    r.undo().unwrap();
    same(r.document(), &before, "undo of page removal");

    for k in ["mid", "p", "front"] {
        r.apply(Op::RemovePage { page: k.into() }).unwrap();
    }
    assert_eq!(
        r.apply(Op::RemovePage { page: "q".into() }),
        Err(OpError::LastPage)
    );
}

#[test]
fn an_edit_on_a_page_removed_concurrently_is_kept_with_the_page() {
    let mut a = base();
    a.apply(Op::AddPage {
        key: Some("q".into()),
        name: "Q".into(),
        index: 1,
    })
    .unwrap();
    let mut b = fork(&a, 2);
    a.take_updates();
    a.apply(Op::RemovePage { page: "q".into() }).unwrap();
    b.apply(Op::CreateElement {
        page: "q".into(),
        id: Some("late".into()),
        parent: "1".into(),
        place: Place::Top,
        init: Box::new(ElementInit::shape("", "late", Rect::default())),
    })
    .unwrap();
    sync(&mut a, &mut b);
    assert!(a.page("q").is_none());
    // Undoing the removal brings the page back with the other person's element.
    a.undo().unwrap();
    sync(&mut a, &mut b);
    assert!(a.page("q").unwrap().get("late").is_some());
}

#[test]
fn undo_is_per_replica_and_survives_remote_edits() {
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    let mv = |id: &str, x: f64| Op::Move {
        page: p(),
        id: id.into(),
        to: Point::new(x, 0.0),
    };
    a.apply(mv("a", 11.0)).unwrap();
    b.apply(mv("b", 22.0)).unwrap();
    b.apply(Op::Resize {
        page: p(),
        id: "a".into(),
        to: Rect::new(0.0, 0.0, 500.0, 500.0),
    })
    .unwrap();
    sync(&mut a, &mut b);
    // b resized `a` concurrently with a's move: position and size are separate
    // registers, so the position is decided between the two writers and the size
    // is b's.
    assert_eq!((geo(&a, "a").width, geo(&a, "a").height), (500.0, 500.0));

    // b's undo stack holds only b's operations.
    assert_eq!(a.undo_depth(), base().undo_depth() + 1);
    a.undo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!(geo(&a, "b").x, 22.0, "a's undo must not revert b's move");
    assert_eq!(
        geo(&a, "a").width,
        500.0,
        "a's undo must not revert b's resize"
    );
    a.redo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!(geo(&b, "b").x, 22.0);

    // When someone else has overwritten the very value I set, my undo leaves
    // theirs. That step has nothing left to undo, so the same call goes on to my
    // previous step, which still has an effect.
    let mut a = base();
    let mut b = fork(&a, 2);
    a.take_updates();
    a.apply(mv("a", 77.0)).unwrap();
    a.apply(mv("c", 1.0)).unwrap();
    sync(&mut a, &mut b);
    b.apply(mv("c", 2.0)).unwrap();
    sync(&mut a, &mut b);
    a.undo().unwrap();
    sync(&mut a, &mut b);
    assert_eq!(geo(&a, "c").x, 2.0);
    assert_eq!(geo(&a, "a").x, 0.0);
}

#[test]
fn a_drag_is_one_undo_step() {
    let mut r = base();
    let depth = r.undo_depth();
    r.begin_group();
    for i in 1..=30 {
        r.apply(Op::Move {
            page: p(),
            id: "a".into(),
            to: Point::new(f64::from(i), f64::from(i) * 2.0),
        })
        .unwrap();
    }
    r.end_group();
    assert_eq!(r.undo_depth(), depth + 1);
    assert_eq!(geo(&r, "a").x, 30.0);
    r.undo().unwrap();
    assert_eq!((geo(&r, "a").x, geo(&r, "a").y), (0.0, 0.0));
    r.redo().unwrap();
    assert_eq!((geo(&r, "a").x, geo(&r, "a").y), (30.0, 60.0));

    // transact groups too, and reports which operation was refused.
    let err = r
        .transact([
            Op::Move {
                page: p(),
                id: "b".into(),
                to: Point::new(9.0, 9.0),
            },
            Op::Move {
                page: p(),
                id: "nope".into(),
                to: Point::new(0.0, 0.0),
            },
        ])
        .unwrap_err();
    assert_eq!(
        (err.applied, &err.error),
        (1, &OpError::NoElement("nope".into()))
    );
    assert_eq!(geo(&r, "b").x, 9.0);
    r.undo().unwrap();
    assert_eq!(geo(&r, "b").x, 200.0);
}

#[test]
fn updates_and_snapshots() {
    let mut a = base();
    let version = a.version();
    a.apply(shape("x", "1", Place::Top)).unwrap();
    a.apply(Op::Move {
        page: p(),
        id: "x".into(),
        to: Point::new(3.0, 3.0),
    })
    .unwrap();
    // A replica that was at `version` catches up from one blob.
    let mut b = Replica::new(2);
    let empty_version = b.version();
    b.import(&a.updates_since(&empty_version).unwrap()).unwrap();
    same(a.document(), b.document(), "full catch-up");
    let mut c = Replica::load(&base().snapshot(), 3).unwrap();
    let changes = c.import(&a.updates_since(&version).unwrap()).unwrap();
    assert_eq!(
        changes,
        [Change::ElementAdded {
            page: p(),
            id: "x".into()
        }]
    );
    same(a.document(), c.document(), "incremental catch-up");
    assert!(a.updates_since(b"garbage").is_err());
    assert!(c.import(b"garbage").is_err());
    same(a.document(), c.document(), "garbage changed nothing");

    // Both snapshot forms load to the same document; the shallow one is smaller
    // once there is history.
    for i in 0..200 {
        a.apply(Op::Move {
            page: p(),
            id: "x".into(),
            to: Point::new(f64::from(i), 0.0),
        })
        .unwrap();
    }
    let (full, shallow) = (a.snapshot(), a.shallow_snapshot());
    assert!(
        shallow.len() < full.len(),
        "{} vs {}",
        shallow.len(),
        full.len()
    );
    same(
        Replica::load(&full, 4).unwrap().document(),
        a.document(),
        "full",
    );
    same(
        Replica::load(&shallow, 5).unwrap().document(),
        a.document(),
        "shallow",
    );
    // A loaded replica has no undo history of its own.
    assert!(!Replica::load(&full, 6).unwrap().can_undo());
}

#[test]
fn ids_claimed_twice_are_resolved_the_same_way_everywhere() {
    let mut a = base();
    let mut b = fork(&a, 2);
    let mut c = fork(&a, 3);
    a.take_updates();
    a.apply(shape("dup", "1", Place::Top)).unwrap();
    b.apply(shape("dup", "g", Place::Top)).unwrap();
    b.apply(shape("child", "dup", Place::Top)).unwrap();
    let (ua, ub) = (a.take_updates(), b.take_updates());
    for u in &ub {
        a.import(u).unwrap();
    }
    for u in &ua {
        b.import(u).unwrap();
    }
    // A third replica receives them in the other order.
    for u in ub.iter().rev().chain(&ua) {
        c.import(u).unwrap();
    }
    same(a.document(), b.document(), "a vs b");
    same(a.document(), c.document(), "a vs c");
    same(a.document(), &a.rebuilt_document(), "rebuilt");
    let page = a.page(PAGE).unwrap();
    let dups: Vec<&str> = ids(page)
        .into_iter()
        .filter(|i| i.starts_with("dup"))
        .collect();
    assert_eq!(dups.len(), 2, "{dups:?}");
    assert!(dups.contains(&"dup"));
    assert!(broken(&a, false).is_empty());
    // Deleting the holder hands the ID to the other one, on every replica.
    a.apply(Op::DeleteElements {
        page: p(),
        ids: vec!["dup".into()],
        include_edges: false,
    })
    .unwrap();
    sync(&mut a, &mut b);
    let page = a.page(PAGE).unwrap();
    assert_eq!(
        ids(page)
            .into_iter()
            .filter(|i| i.starts_with("dup"))
            .count(),
        1
    );
    assert!(page.get("dup").is_some());
    assert!(broken(&a, false).is_empty());
}

#[test]
fn import_keeps_documents_that_break_the_rules() {
    // Dangling parent, a parent cycle, a child listed before its parent, a
    // dangling terminal, two parentless cells: all read back exactly.
    let xml = r#"<mxfile><diagram id="d" name="D"><mxGraphModel><root>
        <mxCell id="0"/><mxCell id="1" parent="0"/>
        <mxCell id="kid" value="k" vertex="1" parent="box"><mxGeometry x="1" y="2" width="3" height="4" as="geometry"/></mxCell>
        <mxCell id="box" vertex="1" parent="1"><mxGeometry width="50" height="50" as="geometry"/></mxCell>
        <mxCell id="lost" vertex="1" parent="nowhere"/>
        <mxCell id="x" vertex="1" parent="y"/><mxCell id="y" vertex="1" parent="x"/>
        <mxCell id="stray"/>
        <mxCell id="e" edge="1" parent="1" source="ghost" target="box"><mxGeometry relative="1" as="geometry"/></mxCell>
        </root></mxGraphModel></diagram>
        <diagram id="d" name="Same id"><mxGraphModel><root><mxCell id="0"/></root></mxGraphModel></diagram>
        <diagram name="No id"><mxGraphModel><root><mxCell id="0"/></root></mxGraphModel></diagram></mxfile>"#;
    let original = diagrove_compat_drawio::import_str(xml).unwrap().document;
    let mut r = Replica::from_document(&original, 7).unwrap();
    same(r.document(), &original, "import");
    same(
        Replica::load(&r.snapshot(), 8).unwrap().document(),
        &original,
        "snapshot",
    );
    assert!(!r.can_undo(), "importing is not an undo step");
    // Page keys are unique even though two pages share an ID and one has none.
    let keys: Vec<&str> = r.page_keys().collect();
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0], "d");
    assert!(keys[1] != keys[0] && keys[2] != keys[1] && !keys[2].is_empty());
    assert_eq!(r.document().pages[1].id, "d");
    assert_eq!(r.document().pages[2].id, "");

    // Editing a rule-breaking document works; repairing a parent clears the mark.
    r.apply(Op::Reparent {
        page: "d".into(),
        id: "lost".into(),
        parent: "box".into(),
        place: Place::Top,
        keep_position: false,
    })
    .unwrap();
    assert_eq!(
        r.page("d").unwrap().get("lost").unwrap().parent.as_deref(),
        Some("box")
    );
    r.apply(Op::Reparent {
        page: "d".into(),
        id: "x".into(),
        parent: "1".into(),
        place: Place::Top,
        keep_position: false,
    })
    .unwrap();
    let problems: Vec<Invalid> = r.page("d").unwrap().validate();
    assert!(
        !problems
            .iter()
            .any(|i| matches!(i, Invalid::Cycle { .. } | Invalid::MissingParent { .. })),
        "{problems:?}"
    );
    same(r.document(), &r.rebuilt_document(), "after repairs");
    r.undo().unwrap();
    r.undo().unwrap();
    same(r.document(), &original, "undo of repairs");
}
