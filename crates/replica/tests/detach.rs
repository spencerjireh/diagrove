//! `Detach` (06-mermaid, "Detach"): a live block becomes ordinary elements.

mod common;

use common::{base, broken, fork, same, PAGE};
use diagrove_compat_drawio::export;
use diagrove_geom::Rect;
use diagrove_mermaid::live;
use diagrove_model::{Element, ElementKind};
use diagrove_replica::{Change, ElementInit, Op, OpError, Place, Replica};

const SOURCE: &str =
    "flowchart LR\n    subgraph s [Group]\n        a[One] --> b{Two}\n    end\n    b -->|go| c((Three))";

fn p() -> String {
    PAGE.to_owned()
}

fn block(id: &str, parent: &str, source: &str, rect: Rect) -> Op {
    let mut init = ElementInit::shape("fillColor=none;strokeColor=none;", source, rect);
    init.properties = vec![("mermaid".to_owned(), "block".to_owned())];
    Op::CreateElement {
        page: p(),
        id: Some(id.into()),
        parent: parent.into(),
        place: Place::Top,
        init: Box::new(init),
    }
}

/// The base document with a block `blk` that has an ordinary child and an edge.
fn with_block(source: &str) -> Replica {
    let mut r = base();
    r.transact([
        block("blk", "1", source, Rect::new(300.0, 300.0, 500.0, 200.0)),
        Op::CreateElement {
            page: p(),
            id: Some("mine".into()),
            parent: "blk".into(),
            place: Place::Top,
            init: Box::new(ElementInit::shape(
                "rounded=0;",
                "mine",
                Rect::new(1.0, 2.0, 30.0, 40.0),
            )),
        },
        Op::CreateElement {
            page: p(),
            id: Some("to-blk".into()),
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(ElementInit::edge("endArrow=block;", Some("a"), Some("blk"))),
        },
    ])
    .unwrap();
    r
}

fn detach(id: &str) -> Op {
    Op::Detach {
        page: p(),
        id: id.into(),
    }
}

fn plain(e: &Element) -> Element {
    let mut e = e.clone();
    e.passthrough.retain(|(k, _)| !k.starts_with('#'));
    e
}

/// `text` without the block's `mermaid` and `mermaid-source` attributes.
fn without_block_attributes(text: &str) -> String {
    let start = text.find(" mermaid=\"block\" mermaid-source=\"").unwrap();
    let value = start + " mermaid=\"block\" mermaid-source=\"".len();
    let end = value + text[value..].find('"').unwrap() + 1;
    format!("{}{}", &text[..start], &text[end..])
}

#[test]
fn detach_makes_the_generated_elements_real() {
    let mut r = with_block(SOURCE);
    let before = r.document().clone();
    let page = &before.pages[0];
    let expanded = live::expand(page);
    let file_before = export(&before);
    let scene_before = diagrove_scene::build(page, &diagrove_text::Fonts::bundled());

    let changes = r.apply(detach("blk")).unwrap();
    let after = r.page(PAGE).unwrap();
    assert!(broken(&r, false).is_empty(), "{:?}", broken(&r, false));

    // The block stays, emptied.
    let (old, new) = (page.get("blk").unwrap(), after.get("blk").unwrap());
    assert_eq!(new.label, "");
    assert!(new.metadata.is_empty());
    assert!(!live::is_block(new));
    assert_eq!(
        (&new.geometry, &new.style, &new.parent),
        (&old.geometry, &old.style, &old.parent)
    );
    assert_eq!(after.get("to-blk").unwrap().target.as_deref(), Some("blk"));

    // Every element of the expansion is there as the expansion gave it, in its order,
    // the generated ones before the block's own child.
    let ids = |p: &diagrove_model::Page| -> Vec<String> {
        p.elements().iter().map(|e| e.id.clone()).collect()
    };
    assert_eq!(ids(after), ids(&expanded.page));
    let mut generated = 0;
    for e in expanded.page.elements() {
        if expanded.owner.contains_key(&e.id) {
            generated += 1;
            assert_eq!(plain(after.get(&e.id).unwrap()), plain(e), "{}", e.id);
        }
    }
    assert_eq!(generated, 6);
    let children: Vec<&str> = after.children("blk").map(|e| e.id.as_str()).collect();
    assert_eq!(children.last(), Some(&"mine"));

    // The file differs from the block's file form only in the block's two
    // attributes, and the picture is the same.
    assert_eq!(export(r.document()), without_block_attributes(&file_before));
    let scene_after = diagrove_scene::build(after, &diagrove_text::Fonts::bundled());
    assert_eq!(scene_after.items.len(), scene_before.items.len());
    assert_eq!(scene_after.bounds, scene_before.bounds);

    // The changes name the new elements and the block.
    let added = changes
        .iter()
        .filter(|c| matches!(c, Change::ElementAdded { .. }))
        .count();
    assert_eq!(added, generated);
    assert!(changes
        .iter()
        .any(|c| matches!(c, Change::ElementChanged { id, .. } if id == "blk")));

    // One undo restores the block.
    r.undo().unwrap();
    same(r.document(), &before, "undo of detach");
    r.redo().unwrap();
    assert_eq!(ids(r.page(PAGE).unwrap()), ids(&expanded.page));
    same(r.document(), &r.rebuilt_document(), "rebuilt after redo");
}

#[test]
fn detach_reaches_other_replicas() {
    let mut a = with_block(SOURCE);
    let mut b = fork(&a, 2);
    a.take_updates();
    a.apply(detach("blk")).unwrap();
    for u in a.take_updates() {
        b.import(&u).unwrap();
    }
    assert!(a.same_state(&b));
    same(a.document(), b.document(), "after sync");
    same(b.document(), &b.rebuilt_document(), "b rebuilt");
    // The file a replica writes reads back as the document.
    let text = export(a.document());
    let read = diagrove_compat_drawio::import_str(&text).unwrap().document;
    assert_eq!(export(&read), text);
    assert_eq!(
        read.pages[0].elements().len(),
        a.page(PAGE).unwrap().elements().len()
    );
}

#[test]
fn detach_is_refused_for_what_is_no_block_or_has_a_refused_source() {
    let mut r = with_block("flowchart TD\n    a -->\n");
    let before = r.document().clone();
    let depth = r.undo_depth();
    assert_eq!(
        r.apply(detach("blk")),
        Err(OpError::Invalid("the block's source is refused"))
    );
    for id in ["a", "e1", "1", "0", "mine"] {
        assert_eq!(
            r.apply(detach(id)),
            Err(OpError::Invalid("the element is not a live Mermaid block")),
            "{id}"
        );
    }
    assert_eq!(
        r.apply(detach("nope")),
        Err(OpError::NoElement("nope".into()))
    );
    assert_eq!(
        r.apply(Op::Detach {
            page: "nope".into(),
            id: "blk".into()
        }),
        Err(OpError::NoPage("nope".into()))
    );
    same(r.document(), &before, "refusals change nothing");
    assert_eq!(r.undo_depth(), depth);

    // Too long a source is refused too; a detached block is no block any more.
    let long = format!("flowchart TD\n{}", "    a --> b\n".repeat(9_000));
    let mut r = with_block(&long);
    assert_eq!(
        r.apply(detach("blk")),
        Err(OpError::Invalid("the block's source is refused"))
    );
    let mut r = with_block(SOURCE);
    r.apply(detach("blk")).unwrap();
    assert_eq!(
        r.apply(detach("blk")),
        Err(OpError::Invalid("the element is not a live Mermaid block"))
    );
}

#[test]
fn detach_works_for_a_sequence_diagram_a_scaled_block_and_a_block_in_a_container() {
    for source in [
        "sequenceDiagram\n    autonumber\n    actor A\n    A->>+B: hello\n    Note over A,B: n\n    loop l\n    B-->>-A: bye\n    end",
        SOURCE,
    ] {
        let mut r = base();
        r.apply(block("blk", "g", source, Rect::new(5.0, 5.0, 90.0, 333.0)))
            .unwrap();
        let before = r.document().clone();
        let expanded = live::expand(&before.pages[0]);
        let file_before = export(&before);
        r.apply(detach("blk")).unwrap();
        assert!(broken(&r, false).is_empty(), "{:?}", broken(&r, false));
        let after = r.page(PAGE).unwrap();
        for e in expanded.page.elements() {
            if expanded.owner.contains_key(&e.id) {
                assert_eq!(plain(after.get(&e.id).unwrap()), plain(e), "{}", e.id);
            }
        }
        assert_eq!(after.get("blk").unwrap().kind, ElementKind::Shape);
        assert_eq!(export(r.document()), without_block_attributes(&file_before));
        r.undo().unwrap();
        same(r.document(), &before, "undo of detach");
    }
}

#[test]
fn a_detached_block_with_nested_subgraphs_keeps_the_order_of_its_file_form() {
    let source = "flowchart TD\n    subgraph one\n        a --> b\n        subgraph deep\n            c\n        end\n    end\n    subgraph two\n        d --> e\n    end\n    f --> a\n    b --> d\n    c --> two";
    let mut r = with_block(source);
    let before = r.document().clone();
    let expanded = live::expand(&before.pages[0]);
    let file_before = export(&before);
    r.apply(detach("blk")).unwrap();
    let ids = |p: &diagrove_model::Page| -> Vec<String> {
        p.elements().iter().map(|e| e.id.clone()).collect()
    };
    assert_eq!(ids(r.page(PAGE).unwrap()), ids(&expanded.page));
    assert_eq!(export(r.document()), without_block_attributes(&file_before));
    same(r.document(), &r.rebuilt_document(), "rebuilt");
    r.undo().unwrap();
    same(r.document(), &before, "undo of detach");
}

#[test]
fn a_block_read_from_a_file_detaches_to_the_same_file_without_its_two_attributes() {
    // Written pretty, so the block keeps its generated cells' text.
    let r = with_block(SOURCE);
    let options = diagrove_compat_drawio::ExportOptions {
        pages: diagrove_compat_drawio::PageEncoding::Keep,
        layout: diagrove_compat_drawio::Layout::Pretty,
    };
    let pretty = diagrove_compat_drawio::export_with(r.document(), &options);
    let read = diagrove_compat_drawio::import_str(&pretty)
        .unwrap()
        .document;
    let mut r = Replica::from_document(&read, 7).unwrap();
    let key = r.page_keys().next().unwrap().to_owned();
    r.apply(Op::Detach {
        page: key,
        id: "blk".into(),
    })
    .unwrap();
    assert_eq!(export(r.document()), without_block_attributes(&pretty));
}
