//! Live Mermaid blocks through the editor's command seam (docs/specs/06-mermaid.md,
//! "Editor"; docs/specs/10-ui.md, "Mermaid blocks (M5-5)").

use diagrove_geom::{Point, Rect};
use diagrove_mermaid::live::{check, Natural};
use diagrove_model::{Element, ElementKind};
use diagrove_replica::Replica;
use diagrove_text::Fonts;

use crate::edit::Mods;
use crate::editor::{Command, Editor};
use crate::mermaid::{self, BLOCK_STYLE, DEFAULT_SOURCE};
use crate::view::PageView;

const FLOWCHART: &[u8] = include_bytes!("../../../corpus/unit/structure-flowchart.drawio");

/// A file with one layer and nothing in it.
const EMPTY: &str = "<mxfile><diagram id=\"p\" name=\"Page-1\"><mxGraphModel><root>\
    <mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>";

/// A file whose block has a source that is refused.
const REFUSED: &str = "<mxfile><diagram id=\"p\" name=\"Page-1\"><mxGraphModel><root>\
    <mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
    <object id=\"b\" label=\"flowchart TD\n    A --\" mermaid=\"block\">\
    <mxCell style=\"fillColor=none;strokeColor=none;\" vertex=\"1\" parent=\"1\">\
    <mxGeometry x=\"40\" y=\"40\" width=\"200\" height=\"120\" as=\"geometry\"/></mxCell></object>\
    </root></mxGraphModel></diagram></mxfile>";

fn opened(bytes: &[u8]) -> Editor {
    let mut editor = Editor::new();
    editor.set_canvas_size(800.0, 600.0);
    editor.apply(Command::Open {
        name: "test".into(),
        bytes: bytes.to_vec(),
    });
    assert!(editor.error().is_none(), "{:?}", editor.error());
    editor
}

/// An editor on an empty page with one new block; gives the block's ID.
fn with_block() -> (Editor, String) {
    let mut editor = opened(EMPTY.as_bytes());
    editor.apply(Command::InsertMermaid);
    let id = editor.selection()[0].clone();
    (editor, id)
}

fn element<'a>(editor: &'a Editor, id: &str) -> &'a Element {
    editor.page().unwrap().get(id).unwrap()
}

fn rect(editor: &Editor, id: &str) -> Rect {
    element(editor, id).geometry.as_ref().unwrap().rect()
}

fn natural(source: &str) -> Natural {
    check(source).unwrap()
}

/// Types `text` at the end of the open source, one keystroke after another.
fn type_at_end(editor: &mut Editor, text: &str, mut now_ms: f64) -> f64 {
    for c in text.chars() {
        let at = editor.source_panel().unwrap().source.chars().count();
        editor.apply(Command::SpliceSource {
            at,
            delete: 0,
            insert: c.to_string(),
            now_ms,
        });
        now_ms += 50.0;
    }
    now_ms
}

fn replace_source(editor: &mut Editor, text: &str, now_ms: f64) {
    let delete = editor.source_panel().unwrap().source.chars().count();
    editor.apply(Command::SpliceSource {
        at: 0,
        delete,
        insert: text.to_owned(),
        now_ms,
    });
}

/// The elements whose items the page's picture holds, the page's own left out.
fn generated(editor: &mut Editor) -> Vec<String> {
    let view = editor.view().unwrap();
    let page = editor.page().unwrap();
    let mut ids: Vec<String> = view
        .scene
        .items
        .iter()
        .map(|i| i.element.clone())
        .filter(|id| !page.contains(id))
        .collect();
    ids.dedup();
    ids
}

#[test]
fn insert_adds_a_block_at_its_natural_size_in_the_middle_selected_with_its_panel() {
    let mut editor = opened(FLOWCHART);
    let before = editor.page().unwrap().elements().len();
    let centre = editor.visible_area().center();
    editor.apply(Command::InsertMermaid);
    assert_eq!(editor.page().unwrap().elements().len(), before + 1);
    let [id] = editor.selection() else {
        panic!("one element selected")
    };
    let id = id.clone();
    let block = element(&editor, &id);
    assert!(mermaid::is_block(block));
    assert_eq!(block.kind, ElementKind::Shape);
    assert_eq!(block.label, "flowchart TD\n    A[Start] --> B[End]");
    assert_eq!(block.style.to_string(), BLOCK_STYLE);
    let n = natural(DEFAULT_SOURCE);
    assert!(n.width > 0.0 && n.height > 0.0);
    let r = rect(&editor, &id);
    assert_eq!((r.width, r.height), (n.width, n.height));
    assert!((r.center().x - centre.x).abs() <= 0.5 && (r.center().y - centre.y).abs() <= 0.5);
    let panel = editor.source_panel().unwrap();
    assert_eq!(
        (panel.id, panel.source, panel.error),
        (id.as_str(), DEFAULT_SOURCE, None)
    );
    assert_eq!(panel.kind, "Flowchart");
    // The picture shows the diagram.
    assert!(generated(&mut editor).len() >= 3);
    // One undo takes it away again, and the panel with it.
    editor.apply(Command::Undo);
    assert_eq!(editor.page().unwrap().elements().len(), before);
    assert!(editor.source_panel().is_none() && editor.selection().is_empty());
}

#[test]
fn a_block_is_hit_as_one_shape_and_its_generated_shapes_never() {
    let (mut editor, id) = with_block();
    editor.apply(Command::SelectNone);
    let r = rect(&editor, &id);
    let view = editor.view().unwrap();
    // Every point of a grid over the box hits the block and nothing else.
    for i in 0..=10 {
        for j in 0..=10 {
            let p = Point::new(
                r.x + r.width * f64::from(i) / 10.0,
                r.y + r.height * f64::from(j) / 10.0,
            );
            let inside = (1..10).contains(&i) && (1..10).contains(&j);
            match view.hit.hit(p, 0.0) {
                Some(hit) => assert_eq!(hit, id),
                None => assert!(!inside, "nothing hit at {p:?}"),
            }
        }
    }
    drop(view);
    let centre = r.center();
    editor.apply(Command::PointerDown {
        point: centre,
        mods: Mods::default(),
    });
    editor.apply(Command::PointerUp {
        point: centre,
        mods: Mods::default(),
    });
    assert_eq!(editor.selection(), std::slice::from_ref(&id));
    // A rubber band and select-all take the block and none of its shapes.
    editor.apply(Command::SelectNone);
    editor.apply(Command::Marquee {
        rect: r.grow(10.0),
        mode: crate::editor::SelectMode::Replace,
    });
    assert_eq!(editor.selection(), std::slice::from_ref(&id));
    editor.apply(Command::SelectAll);
    assert_eq!(editor.selection(), [id]);
}

#[test]
fn dragging_a_block_moves_its_diagram_with_it() {
    let (mut editor, id) = with_block();
    let r = rect(&editor, &id);
    let from = r.center();
    let to = Point::new(from.x + 100.0, from.y + 50.0);
    // Alt: no snapping, so the distance is the pointer's.
    let mods = Mods {
        alt: true,
        ..Mods::default()
    };
    editor.apply(Command::PointerDown { point: from, mods });
    editor.apply(Command::PointerMove {
        point: Point::new(from.x + 30.0, from.y + 20.0),
        mods,
    });
    editor.apply(Command::PointerMove { point: to, mods });
    // The preview draws the block's diagram, not only its empty box.
    let (preview, _) = editor.overlay().expect("a preview while dragging");
    assert!(preview.scene.items.len() >= 3);
    editor.apply(Command::PointerUp { point: to, mods });
    let moved = rect(&editor, &id);
    assert_eq!(
        (moved.x - r.x, moved.y - r.y, moved.width, moved.height),
        (100.0, 50.0, r.width, r.height)
    );
    // The view was brought up to date, not left with the old diagram.
    let fresh = PageView::build(editor.page().unwrap(), &Fonts::bundled());
    let view = editor.view().unwrap();
    assert_eq!(view.scene.items, fresh.scene.items);
    assert_eq!(view.hit.hit(moved.center(), 0.0), Some(id.as_str()));
    assert_eq!(view.hit.hit(Point::new(r.x + 2.0, r.y + 2.0), 0.0), None);
}

#[test]
fn resizing_a_block_keeps_its_aspect_unless_shift_is_held() {
    for shift in [false, true] {
        let (mut editor, id) = with_block();
        let r = rect(&editor, &id);
        let corner = Point::new(r.right(), r.bottom());
        let mods = Mods {
            shift,
            alt: true,
            ..Mods::default()
        };
        editor.apply(Command::PointerDown {
            point: corner,
            mods,
        });
        let to = Point::new(corner.x + 120.0, corner.y + 10.0);
        editor.apply(Command::PointerMove {
            point: Point::new(corner.x + 60.0, corner.y + 5.0),
            mods,
        });
        editor.apply(Command::PointerMove { point: to, mods });
        editor.apply(Command::PointerUp { point: to, mods });
        let after = rect(&editor, &id);
        assert!(after.width > r.width, "resized");
        // Lengths are rounded to hundredths as they are dragged.
        let kept = (after.width / after.height - r.width / r.height).abs() < 1e-3;
        assert_eq!(kept, !shift, "shift {shift}: {r:?} to {after:?}");
    }
}

#[test]
fn double_click_opens_the_panel_and_deselecting_deleting_or_escape_closes_it() {
    let (mut editor, id) = with_block();
    let centre = rect(&editor, &id).center();
    editor.apply(Command::CloseSource);
    assert!(editor.source_panel().is_none());
    assert_eq!(
        editor.selection(),
        std::slice::from_ref(&id),
        "closing keeps the selection"
    );
    editor.apply(Command::SelectNone);
    editor.apply(Command::DoubleClickAt { point: centre });
    assert_eq!(editor.source_panel().unwrap().id, id);
    assert_eq!(editor.selection(), std::slice::from_ref(&id));
    // Deselected.
    editor.apply(Command::SelectNone);
    assert!(editor.source_panel().is_none());
    // Deleted.
    editor.apply(Command::DoubleClickAt { point: centre });
    assert!(editor.source_panel().is_some());
    editor.apply(Command::Delete {
        include_edges: false,
    });
    assert!(editor.source_panel().is_none());
    assert!(editor.page().unwrap().get(&id).is_none());
    // A double click on something else opens nothing.
    let mut editor = opened(FLOWCHART);
    let shape = editor
        .page()
        .unwrap()
        .elements()
        .iter()
        .find(|e| e.kind == ElementKind::Shape)
        .unwrap()
        .id
        .clone();
    let point = editor
        .view()
        .unwrap()
        .hit
        .bounds_of(&shape)
        .unwrap()
        .center();
    editor.apply(Command::DoubleClickAt { point });
    assert!(editor.source_panel().is_none());
}

#[test]
fn typing_is_one_splice_a_keystroke_and_a_burst_is_one_undo_step() {
    let (mut editor, id) = with_block();
    let now = type_at_end(&mut editor, "\n    B --> C", 1000.0);
    assert_eq!(
        element(&editor, &id).label,
        format!("{DEFAULT_SOURCE}\n    B --> C")
    );
    // After a pause the next keystrokes are a step of their own.
    type_at_end(&mut editor, "\n    C --> D", now + 5000.0);
    let both = format!("{DEFAULT_SOURCE}\n    B --> C\n    C --> D");
    assert_eq!(element(&editor, &id).label, both);
    editor.apply(Command::Undo);
    assert_eq!(
        element(&editor, &id).label,
        format!("{DEFAULT_SOURCE}\n    B --> C")
    );
    assert!(
        editor.source_panel().is_some(),
        "undo of typing keeps the panel"
    );
    editor.apply(Command::Undo);
    assert_eq!(element(&editor, &id).label, DEFAULT_SOURCE);
    editor.apply(Command::Redo);
    editor.apply(Command::Redo);
    assert_eq!(element(&editor, &id).label, both);
    // A range outside the source changes nothing.
    editor.apply(Command::SpliceSource {
        at: 10_000,
        delete: 1,
        insert: "x".into(),
        now_ms: 20_000.0,
    });
    assert_eq!(element(&editor, &id).label, both);
    assert!(editor.error().is_none());
}

#[test]
fn an_own_edit_resizes_the_block_to_the_new_natural_size_at_its_scale() {
    let (mut editor, id) = with_block();
    let n0 = natural(DEFAULT_SOURCE);
    // Shown at twice its natural size.
    let start = rect(&editor, &id);
    let doubled = Rect::new(start.x, start.y, n0.width * 2.0, n0.height * 2.0);
    let key = editor.current_page_key().unwrap();
    assert!(editor.run(vec![diagrove_replica::Op::Resize {
        page: key,
        id: id.clone(),
        to: doubled,
    }]));
    let wider = format!("{DEFAULT_SOURCE}\n    A --> Another[Another node]");
    let n1 = natural(&wider);
    assert_ne!(n0, n1);
    replace_source(&mut editor, &wider, 1000.0);
    let after = rect(&editor, &id);
    assert_eq!((after.x, after.y), (start.x, start.y), "the corner stays");
    assert!((after.width - n1.width * 2.0).abs() < 1e-9, "{after:?}");
    assert!((after.height - n1.height * 2.0).abs() < 1e-9, "{after:?}");
    // The same undo step takes back the keystroke and the size.
    editor.apply(Command::Undo);
    assert_eq!(element(&editor, &id).label, DEFAULT_SOURCE);
    assert_eq!(rect(&editor, &id), doubled);
    // An edit that leaves the natural size alone resizes nothing.
    replace_source(&mut editor, &format!("{DEFAULT_SOURCE}\n"), 9000.0);
    assert_eq!(rect(&editor, &id), doubled);
}

#[test]
fn a_refused_source_keeps_the_last_good_diagram_and_reports_the_first_error() {
    let (mut editor, id) = with_block();
    let good = editor.view().unwrap().scene.items.clone();
    let before = rect(&editor, &id);
    type_at_end(&mut editor, "\n    A --", 1000.0);
    let source = element(&editor, &id).label.clone();
    let refusal = check(&source).unwrap_err();
    let shown = format!("line {}: {}", refusal.line, refusal.message);
    assert_eq!(editor.source_panel().unwrap().error, Some(shown.as_str()));
    assert_eq!(editor.block_error(&id), Some(shown.as_str()));
    assert_eq!(
        editor.stale_blocks(),
        std::slice::from_ref(&id),
        "the block is marked"
    );
    assert_eq!(
        rect(&editor, &id),
        before,
        "a refused source resizes nothing"
    );
    // The picture is the last good diagram, in the block's box.
    assert_eq!(editor.view().unwrap().scene.items, good);
    // What a file gets is the expansion of the current source: the error element.
    let file = editor.export().unwrap();
    assert!(file.contains("mermaid=\"error\""), "{file}");
    assert!(!editor.can_detach());
    editor.apply(Command::Detach);
    assert!(
        mermaid::is_block(element(&editor, &id)),
        "detach is refused"
    );
    // Moving the block keeps the last good diagram, moved.
    let key = editor.current_page_key().unwrap();
    assert!(editor.run(vec![diagrove_replica::Op::Move {
        page: key,
        id: id.clone(),
        to: Point::new(before.x + 40.0, before.y),
    }]));
    let moved = editor.view().unwrap().scene.items.clone();
    assert_eq!(moved.len(), good.len());
    assert_ne!(moved, good);
    // A source that is accepted again clears the error and the mark.
    replace_source(&mut editor, DEFAULT_SOURCE, 9000.0);
    assert!(editor.source_panel().unwrap().error.is_none());
    assert!(editor.stale_blocks().is_empty());
    assert!(editor.can_detach());
}

#[test]
fn a_document_opened_with_a_refused_source_draws_the_error_element() {
    let mut editor = opened(REFUSED.as_bytes());
    assert!(mermaid::is_block(element(&editor, "b")));
    let made = generated(&mut editor);
    assert_eq!(made.len(), 1, "one error element: {made:?}");
    assert!(editor.stale_blocks().is_empty(), "no last good diagram");
    assert!(editor
        .block_error("b")
        .is_some_and(|e| e.starts_with("line ")));
    assert!(!editor.can_detach());
    let centre = rect(&editor, "b").center();
    editor.apply(Command::DoubleClickAt { point: centre });
    assert!(editor.source_panel().unwrap().error.is_some());
    assert_eq!(editor.source_panel().unwrap().kind, "Flowchart");
}

#[test]
fn detach_makes_the_shapes_real_keeps_the_selection_and_one_undo_restores() {
    let (mut editor, id) = with_block();
    let shown = generated(&mut editor);
    let picture = editor.view().unwrap().scene.items.len();
    let elements = editor.page().unwrap().elements().len();
    assert!(editor.can_detach());
    editor.apply(Command::Detach);
    let block = element(&editor, &id);
    assert!(!mermaid::is_block(block) && block.label.is_empty());
    assert_eq!(
        editor.selection(),
        std::slice::from_ref(&id),
        "the former block stays selected"
    );
    assert!(editor.source_panel().is_none());
    let page = editor.page().unwrap();
    assert_eq!(page.elements().len(), elements + shown.len());
    assert!(shown.iter().all(|g| page.contains(g)), "{shown:?}");
    assert!(generated(&mut editor).is_empty());
    assert_eq!(editor.view().unwrap().scene.items.len(), picture);
    assert!(!editor.can_detach());
    // The shapes can now be picked.
    let child = page_child(&editor, &id);
    let point = editor
        .view()
        .unwrap()
        .hit
        .bounds_of(&child)
        .unwrap()
        .center();
    assert_ne!(
        editor.view().unwrap().hit.hit(point, 0.0),
        Some(id.as_str())
    );
    // One undo gives the block back.
    editor.apply(Command::Undo);
    let block = element(&editor, &id);
    assert!(mermaid::is_block(block));
    assert_eq!(block.label, DEFAULT_SOURCE);
    assert_eq!(editor.page().unwrap().elements().len(), elements);
    assert_eq!(generated(&mut editor), shown);
}

fn page_child(editor: &Editor, parent: &str) -> String {
    editor
        .page()
        .unwrap()
        .children(parent)
        .find(|c| c.kind == ElementKind::Shape)
        .unwrap()
        .id
        .clone()
}

#[test]
fn detach_applies_to_every_selected_block_as_one_step() {
    let (mut editor, first) = with_block();
    editor.apply(Command::SelectNone);
    editor.apply(Command::InsertMermaid);
    let second = editor.selection()[0].clone();
    editor.apply(Command::SelectElements(vec![first.clone(), second.clone()]));
    editor.apply(Command::Detach);
    assert!(editor.source_panel().is_none());
    assert!(!mermaid::is_block(element(&editor, &first)));
    assert!(!mermaid::is_block(element(&editor, &second)));
    assert_eq!(editor.selection(), [first.clone(), second.clone()]);
    editor.apply(Command::Undo);
    assert!(mermaid::is_block(element(&editor, &first)));
    assert!(mermaid::is_block(element(&editor, &second)));
}

#[test]
fn a_read_only_document_opens_the_panel_and_changes_nothing() {
    let (mut editor, id) = with_block();
    editor.apply(Command::SelectNone);
    editor.apply(Command::SetReadOnly(true));
    let before = editor.export().unwrap();
    let centre = rect(&editor, &id).center();
    editor.apply(Command::DoubleClickAt { point: centre });
    assert_eq!(editor.source_panel().unwrap().id, id);
    editor.apply(Command::SpliceSource {
        at: 0,
        delete: 0,
        insert: "x".into(),
        now_ms: 0.0,
    });
    assert!(!editor.can_detach());
    editor.apply(Command::Detach);
    editor.apply(Command::InsertMermaid);
    assert_eq!(editor.export().unwrap(), before);
    assert!(editor.source_panel().is_some());
}

/// Two editors on one document, as two people on a server document.
fn pair() -> (Editor, Editor, String) {
    let (first, id) = with_block();
    let document = diagrove_compat_drawio::import(first.export().unwrap().as_bytes())
        .unwrap()
        .document;
    let snapshot = Replica::from_document(&document, 1).unwrap().snapshot();
    let mut editors = [Editor::new(), Editor::new()];
    for (peer, editor) in editors.iter_mut().enumerate() {
        editor.set_canvas_size(800.0, 600.0);
        editor
            .load_live("shared".into(), &snapshot, peer as u64 + 2)
            .unwrap();
        let centre = rect(editor, &id).center();
        editor.apply(Command::DoubleClickAt { point: centre });
        assert!(editor.source_panel().is_some());
    }
    let [a, b] = editors;
    (a, b, id)
}

fn exchange(a: &mut Editor, b: &mut Editor) {
    for update in a.take_local_updates() {
        b.import_remote(&update).unwrap();
    }
    for update in b.take_local_updates() {
        a.import_remote(&update).unwrap();
    }
}

#[test]
fn two_people_typing_in_one_source_merge_and_a_remote_edit_resizes_nothing() {
    let (mut a, mut b, id) = pair();
    // Both type before hearing of the other: one at the end, one in the middle.
    type_at_end(&mut a, "\n    B --> C[Third]", 1000.0);
    let at = "flowchart TD\n    A[Start".chars().count();
    b.apply(Command::SpliceSource {
        at,
        delete: 0,
        insert: "ing".into(),
        now_ms: 1000.0,
    });
    exchange(&mut a, &mut b);
    let merged = "flowchart TD\n    A[Starting] --> B[End]\n    B --> C[Third]";
    assert_eq!(element(&a, &id).label, merged);
    assert_eq!(element(&b, &id).label, merged);
    assert_eq!(a.source_panel().unwrap().source, merged);
    // Each resized for its own edit only; the sizes then agree because the
    // geometry is one value in the document, whoever wrote it last.
    assert_eq!(rect(&a, &id), rect(&b, &id));
    // A remote edit alone resizes nothing on the receiving side.
    let before = rect(&b, &id);
    let grown = format!("{merged}\n    C --> D[A fourth and longer node]");
    assert_ne!(natural(merged), natural(&grown));
    let key = a.current_page_key().unwrap();
    assert!(a.run(vec![diagrove_replica::Op::SetLabel {
        page: key,
        id: id.clone(),
        text: grown.clone(),
    }]));
    for update in a.take_local_updates() {
        b.import_remote(&update).unwrap();
    }
    assert_eq!(element(&b, &id).label, grown);
    assert_eq!(rect(&b, &id), before);
    assert!(
        b.take_local_updates().is_empty(),
        "the receiver wrote nothing"
    );
    // Undo on one side takes back that person's typing only.
    b.apply(Command::Undo);
    exchange(&mut a, &mut b);
    assert!(!element(&a, &id).label.contains("Starting"));
    assert!(element(&a, &id).label.contains("C[Third]"));
    assert_eq!(element(&a, &id).label, element(&b, &id).label);
}

#[test]
fn a_remote_refused_source_shows_the_last_good_diagram_here_too() {
    let (mut a, mut b, id) = pair();
    let good = b.view().unwrap().scene.items.clone();
    type_at_end(&mut a, "\n    A --", 1000.0);
    exchange(&mut a, &mut b);
    assert_eq!(b.stale_blocks(), std::slice::from_ref(&id));
    assert!(b.source_panel().unwrap().error.is_some());
    assert_eq!(b.view().unwrap().scene.items, good);
    // The other person's panel closes when the block is deleted there.
    a.apply(Command::Delete {
        include_edges: false,
    });
    exchange(&mut a, &mut b);
    assert!(b.source_panel().is_none());
    assert!(b.page().unwrap().get(&id).is_none());
}

#[test]
fn a_page_without_blocks_is_drawn_as_before() {
    let mut editor = opened(FLOWCHART);
    assert!(generated(&mut editor).is_empty());
    assert!(editor.stale_blocks().is_empty());
    assert!(!editor.can_detach());
    editor.apply(Command::SelectAll);
    assert!(editor.selected_blocks().is_empty());
    editor.apply(Command::OpenSource);
    assert!(editor.source_panel().is_none());
}

#[test]
fn an_edge_to_a_block_is_routed_to_its_box_and_follows_both_ends() {
    let mut editor = opened(FLOWCHART);
    editor.apply(Command::InsertMermaid);
    let block = editor.selection()[0].clone();
    let page = editor.page().unwrap();
    let other = page
        .elements()
        .iter()
        .find(|e| e.kind == ElementKind::Shape && e.id != block && e.geometry.is_some())
        .unwrap()
        .id
        .clone();
    let layer = element(&editor, &block).parent.clone().unwrap();
    let key = editor.current_page_key().unwrap();
    assert!(editor.run(vec![diagrove_replica::Op::CreateElement {
        page: key.clone(),
        id: Some("to-block".into()),
        parent: layer,
        place: diagrove_replica::Place::Top,
        init: Box::new(diagrove_replica::ElementInit::edge(
            "endArrow=classic;",
            Some(&other),
            Some(&block),
        )),
    }]));
    let fonts = Fonts::bundled();
    let same_as_a_full_build = |editor: &mut Editor, what: &str| {
        let fresh = PageView::build(editor.page().unwrap(), &fonts);
        let view = editor.view().unwrap();
        assert_eq!(view.scene.items, fresh.scene.items, "{what}");
    };
    same_as_a_full_build(&mut editor, "after connecting");
    let line = |editor: &mut Editor| {
        editor
            .view()
            .unwrap()
            .hit
            .outline("to-block")
            .unwrap()
            .line
            .clone()
    };
    let before = line(&mut editor);
    assert!(!before.is_empty(), "the edge is drawn");
    // Its end is on the block's box, not on a shape inside it.
    let r = rect(&editor, &block);
    let end = *before.last().unwrap().last().unwrap();
    // The line stops where the arrowhead begins, a little short of the box.
    assert!(
        r.grow(6.0).contains(end) && !r.grow(-6.0).contains(end),
        "{end:?} not on {r:?}"
    );
    // Moving the other end updates the edge in place, with the block as context.
    let g = rect(&editor, &other);
    assert!(editor.run(vec![diagrove_replica::Op::Move {
        page: key.clone(),
        id: other,
        to: Point::new(g.x + 30.0, g.y - 20.0),
    }]));
    same_as_a_full_build(&mut editor, "after moving the other end");
    // Moving the block takes its diagram and the edge's end along.
    assert!(editor.run(vec![diagrove_replica::Op::Move {
        page: key,
        id: block.clone(),
        to: Point::new(r.x + 50.0, r.y + 40.0),
    }]));
    same_as_a_full_build(&mut editor, "after moving the block");
    assert_ne!(line(&mut editor), before);
}
