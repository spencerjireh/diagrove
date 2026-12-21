//! No string that comes from a file or a caller is trusted as a storage name: page
//! IDs, element IDs, layer IDs, names and property names can be any string (empty,
//! with `/` or NUL, very long, repeated across pages) and still come back exactly
//! through a snapshot, a shallow snapshot and updates.

use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_replica::{ElementInit, Op, Place, Replica};
use diagrove_style::Style;
use proptest::prelude::*;

/// Strings that are hostile to anything that builds names from them.
fn odd() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("/".to_owned()),
        Just("\0".to_owned()),
        Just("a/b\0c".to_owned()),
        Just("page:".to_owned()),
        Just("tree:00".to_owned()),
        Just("meta".to_owned()),
        Just("pages".to_owned()),
        Just("0".to_owned()),
        Just("1".to_owned()),
        Just("x".repeat(70_000)),
        any::<String>(),
        "[/\\x00:#@ a-c0-2]{0,6}",
    ]
}

fn element(id: String, parent: Option<String>, kind: ElementKind, label: String) -> Element {
    Element {
        id,
        parent,
        kind,
        label,
        style: Style::parse("rounded=1;html=1;"),
        geometry: (kind != ElementKind::Structural).then(|| Geometry {
            width: 10.0,
            height: 10.0,
            ..Geometry::default()
        }),
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

prop_compose! {
    fn page()(
        id in odd(),
        name in odd(),
        ids in prop::collection::vec(odd(), 2..7),
        labels in prop::collection::vec(odd(), 7),
        props in prop::collection::vec((odd(), odd()), 0..4),
        bag in prop::collection::vec((odd(), odd()), 0..3),
    ) -> Page {
        let mut page = Page::new(id, name);
        page.passthrough = bag.clone();
        // Element IDs are unique within a page (the model refuses a second one);
        // across pages they repeat freely.
        let mut unique: Vec<String> = Vec::new();
        for id in ids {
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        let root = unique[0].clone();
        page.root = Some(root.clone());
        page.push(element(root.clone(), None, ElementKind::Structural, String::new()));
        let layer = unique.get(1).cloned();
        if let Some(layer) = &layer {
            page.push(element(layer.clone(), Some(root), ElementKind::Structural, labels[0].clone()));
        }
        for (n, id) in unique.iter().enumerate().skip(2) {
            let mut e = element(id.clone(), layer.clone(), ElementKind::Shape, labels[n].clone());
            let mut seen: Vec<&str> = Vec::new();
            for (k, v) in &props {
                if !seen.contains(&k.as_str()) {
                    seen.push(k);
                    e.metadata.push((k.clone(), v.clone()));
                }
            }
            e.passthrough = bag.clone();
            page.push(e);
        }
        page
    }
}

fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(96);
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn any_string_is_a_usable_id(
        pages in prop::collection::vec(page(), 1..5),
        bag in prop::collection::vec((odd(), odd()), 0..3),
        new_key in odd(),
        new_id in odd(),
        new_name in odd(),
    ) {
        let document = Document { pages, passthrough: bag };
        let mut a = Replica::from_document(&document, 1).unwrap();
        prop_assert_eq!(a.document(), &document);
        prop_assert_eq!(&a.rebuilt_document(), &document);
        // Every page has its own key, and a page with a unique ID is found by it.
        let keys: Vec<String> = a.page_keys().map(str::to_owned).collect();
        let mut distinct = keys.clone();
        distinct.sort();
        distinct.dedup();
        prop_assert_eq!(distinct.len(), document.pages.len());
        for (key, page) in keys.iter().zip(&document.pages) {
            prop_assert_eq!(a.page(key), Some(page));
            prop_assert!(!key.is_empty());
            if !page.id.is_empty() && document.pages.iter().filter(|p| p.id == page.id).count() == 1 {
                prop_assert_eq!(key, &page.id);
            }
        }

        let full = Replica::load(&a.snapshot(), 2).unwrap();
        prop_assert_eq!(full.document(), &document);
        let shallow = Replica::load(&a.shallow_snapshot(), 3).unwrap();
        prop_assert_eq!(shallow.document(), &document);
        // Updates: everything since an empty replica, into an empty replica.
        let mut b = Replica::new(4);
        let all = a.updates_since(&b.version()).unwrap();
        b.import(&all).unwrap();
        prop_assert_eq!(b.document(), &document);
        prop_assert_eq!(&b.rebuilt_document(), &document);

        // The same for strings a caller passes to operations.
        a.take_updates();
        let added = a.apply(Op::AddPage { key: Some(new_key.clone()), name: new_name.clone(), index: 0 });
        prop_assert_eq!(added.is_ok(), !new_key.is_empty() && !keys.contains(&new_key));
        let target = if added.is_ok() { new_key.clone() } else { keys[0].clone() };
        let layer = a
            .page(&target)
            .unwrap()
            .elements()
            .iter()
            .find(|e| e.kind == ElementKind::Structural && e.parent.is_some())
            .map(|e| e.id.clone());
        if let Some(layer) = layer {
            let taken = a.page(&target).unwrap().contains(&new_id);
            let created = a.apply(Op::CreateElement {
                page: target.clone(),
                id: Some(new_id.clone()),
                parent: layer,
                place: Place::Top,
                init: Box::new(ElementInit::shape("", &new_name, diagrove_geom::Rect::new(0.0, 0.0, 5.0, 5.0))),
            });
            if !taken && !new_id.is_empty() {
                prop_assert!(created.is_ok(), "{:?}", created);
                prop_assert!(a.page(&target).unwrap().contains(&new_id));
            }
        }
        for u in a.take_updates() {
            b.import(&u).unwrap();
        }
        prop_assert_eq!(b.document(), a.document());
        prop_assert_eq!(&a.rebuilt_document(), a.document());
        let again = Replica::load(&a.snapshot(), 5).unwrap();
        prop_assert_eq!(again.document(), a.document());
        let again = Replica::load(&a.shallow_snapshot(), 6).unwrap();
        prop_assert_eq!(again.document(), a.document());
        // Undo and redo across the new page and element.
        while a.can_undo() {
            a.undo().unwrap();
        }
        prop_assert_eq!(a.document(), &document);
        while a.can_redo() {
            a.redo().unwrap();
        }
        prop_assert_eq!(a.document(), again.document());
    }
}
