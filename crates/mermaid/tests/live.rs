//! Live blocks (06, "Contract (M5, second round)"): expansion, the file form and its
//! round trips, determinism, and that no source or geometry makes any of it fail.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use diagrove_compat_drawio::{
    export, export_with, import_str, ExportOptions, Layout, PageEncoding,
};
use diagrove_mermaid::{live, ErrorKind};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use diagrove_text::Fonts;
use proptest::prelude::*;

const FLOW: &str = "flowchart TD\n    A[Start] --> B[End]";
const NESTED: &str = "flowchart LR\n    subgraph outer [Outer]\n        subgraph inner\n            a --> b\n        end\n        b --> c\n    end\n    c -->|out| d((D))\n    d --> outer";
const SEQUENCE: &str = "sequenceDiagram\n    autonumber\n    actor A as Alice\n    participant B\n    A->>+B: hello\n    Note over A,B: a note\n    loop again\n        B-->>-A: bye\n    end";

fn element(id: &str, parent: Option<&str>, kind: ElementKind) -> Element {
    Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

fn shape(id: &str, parent: &str, rect: (f64, f64, f64, f64)) -> Element {
    Element {
        geometry: Some(Geometry {
            x: rect.0,
            y: rect.1,
            width: rect.2,
            height: rect.3,
            ..Geometry::default()
        }),
        ..element(id, Some(parent), ElementKind::Shape)
    }
}

fn block(id: &str, parent: &str, source: &str, rect: (f64, f64, f64, f64)) -> Element {
    Element {
        label: source.to_owned(),
        style: Style::parse("fillColor=none;strokeColor=none;"),
        metadata: vec![("mermaid".to_owned(), "block".to_owned())],
        ..shape(id, parent, rect)
    }
}

fn page(elements: Vec<Element>) -> Page {
    let mut page = Page::new("p".into(), "Page-1".into());
    page.root = Some("0".into());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    for e in elements {
        assert!(page.push(e));
    }
    page
}

fn role(e: &Element) -> Option<&str> {
    e.metadata
        .iter()
        .find(|(k, _)| k == "mermaid")
        .map(|(_, v)| v.as_str())
}

/// The elements the first round gives for `source`, without the root and the layer,
/// in the order of the diagram's tree: each element directly followed by what is
/// under it, siblings in the first round's order.
fn natural(source: &str) -> Vec<Element> {
    let page = diagrove_mermaid::render(source, &Fonts::bundled())
        .unwrap()
        .page;
    fn visit(page: &Page, parent: &str, out: &mut Vec<Element>) {
        for e in page.children(parent) {
            if e.kind != ElementKind::Structural {
                out.push(e.clone());
            }
            visit(page, &e.id, out);
        }
    }
    let mut out = Vec::new();
    visit(&page, page.root.as_deref().unwrap(), &mut out);
    out
}

/// The page position of the corner each element's own coordinates start from.
fn origin(page: &Page, e: &Element) -> (f64, f64) {
    let (mut x, mut y) = (0.0, 0.0);
    let mut cur = e.parent.as_deref().and_then(|p| page.get(p));
    while let Some(p) = cur {
        if let (ElementKind::Shape, Some(g)) = (p.kind, &p.geometry) {
            x += g.x;
            y += g.y;
        }
        cur = p.parent.as_deref().and_then(|p| page.get(p));
    }
    (x, y)
}

/// The box of an element in page coordinates: a shape's rectangle, an edge's points.
fn bounds(page: &Page, e: &Element) -> Option<(f64, f64, f64, f64)> {
    let g = e.geometry.as_ref()?;
    let (ox, oy) = origin(page, e);
    let points: Vec<(f64, f64)> = match e.kind {
        ElementKind::Shape => vec![
            (ox + g.x, oy + g.y),
            (ox + g.x + g.width, oy + g.y + g.height),
        ],
        ElementKind::Edge => g
            .source_point
            .iter()
            .chain(&g.points)
            .chain(&g.target_point)
            .map(|p| (ox + p.x, oy + p.y))
            .collect(),
        ElementKind::Structural => Vec::new(),
    };
    points.into_iter().fold(None, |b, (x, y)| {
        Some(match b {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        })
    })
}

fn union(page: &Page, elements: &[&Element]) -> (f64, f64, f64, f64) {
    elements
        .iter()
        .filter_map(|e| bounds(page, e))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .unwrap()
}

fn generated<'a>(x: &'a live::Expanded<'_>, block: &str) -> Vec<&'a Element> {
    x.page
        .elements()
        .iter()
        .filter(|e| x.owner.get(&e.id).is_some_and(|b| b == block))
        .collect()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * (1.0 + a.abs().max(b.abs()))
}

/// Elements without the source text a file keeps (`#` keys), for comparing documents.
fn plain(page: &Page) -> Vec<Element> {
    page.elements()
        .iter()
        .map(|e| {
            let mut e = e.clone();
            e.passthrough.retain(|(k, _)| !k.starts_with('#'));
            e
        })
        .collect()
}

fn document(page: Page) -> Document {
    Document {
        pages: vec![page],
        ..Document::default()
    }
}

#[test]
fn a_page_without_blocks_is_returned_as_it_is() {
    let p = page(vec![shape("a", "1", (0.0, 0.0, 10.0, 10.0))]);
    let x = live::expand(&p);
    assert!(matches!(x.page, Cow::Borrowed(_)));
    assert!(x.owner.is_empty());
    assert!(matches!(live::to_file(&p), Cow::Borrowed(_)));
    // The property on an edge or with another value makes no block.
    let mut e = element("e", Some("1"), ElementKind::Edge);
    e.metadata = vec![("mermaid".into(), "block".into())];
    let mut n = shape("n", "1", (0.0, 0.0, 10.0, 10.0));
    n.metadata = vec![("mermaid".into(), "node:a".into())];
    let p = page(vec![e, n]);
    assert!(matches!(live::expand(&p).page, Cow::Borrowed(_)));
}

#[test]
fn at_its_natural_size_a_block_holds_the_natural_diagram() {
    for source in [FLOW, NESTED, SEQUENCE] {
        let size = live::check(source).unwrap();
        let nat = natural(source);
        let nat_page = diagrove_mermaid::render(source, &Fonts::bundled())
            .unwrap()
            .page;
        let all: Vec<&Element> = nat.iter().collect();
        let nb = union(&nat_page, &all);
        assert!(close(size.width, nb.2 - nb.0) && close(size.height, nb.3 - nb.1));

        let p = page(vec![block(
            "blk",
            "1",
            source,
            (100.0, 50.0, size.width, size.height),
        )]);
        let x = live::expand(&p);
        let gen = generated(&x, "blk");
        assert_eq!(gen.len(), nat.len());
        for (g, n) in gen.iter().zip(&nat) {
            // Same element, moved so that the natural box starts at the block.
            assert_eq!((g.kind, &g.label, &g.style), (n.kind, &n.label, &n.style));
            assert_eq!(role(g), role(n));
            assert_eq!((g.visible, g.connectable), (n.visible, n.connectable));
            let (a, b) = (bounds(&x.page, g), bounds(&nat_page, n));
            match (a, b) {
                (Some(a), Some(b)) => {
                    assert!(close(a.0, b.0 - nb.0 + 100.0), "{source}: {} x", g.id);
                    assert!(close(a.1, b.1 - nb.1 + 50.0), "{source}: {} y", g.id);
                    assert!(close(a.2 - a.0, b.2 - b.0) && close(a.3 - a.1, b.3 - b.1));
                }
                (None, None) => {}
                other => panic!("{other:?}"),
            }
        }
    }
}

#[test]
fn a_block_scales_its_diagram_to_fit_and_centres_it() {
    for source in [FLOW, NESTED, SEQUENCE] {
        let n = live::check(source).unwrap();
        for (w, h) in [
            (n.width * 2.0, n.height * 2.0),
            (n.width * 3.0, n.height),
            (n.width / 2.0, n.height * 5.0),
            (37.0, 911.0),
        ] {
            let s = (w / n.width).min(h / n.height);
            let p = page(vec![block("blk", "1", source, (10.0, 20.0, w, h))]);
            let x = live::expand(&p);
            let gen = generated(&x, "blk");
            let b = union(&x.page, &gen);
            // The scaled natural box, centred in the block's box.
            assert!(close(b.2 - b.0, n.width * s), "{source} {w}x{h}");
            assert!(close(b.3 - b.1, n.height * s));
            assert!(close(b.0 - 10.0, (w - n.width * s) / 2.0));
            assert!(close(b.1 - 20.0, (h - n.height * s) / 2.0));
            let nat = natural(source);
            for (g, nat) in gen.iter().zip(&nat) {
                let default = if g.kind == ElementKind::Edge {
                    11.0
                } else {
                    12.0
                };
                let size = nat.style.f64("fontSize").unwrap_or(default);
                let shown = g.style.f64("fontSize").unwrap_or(default);
                assert!(close(shown, size * s));
                // Nothing else of the style changes.
                let mut a = g.style.clone();
                let mut b = nat.style.clone();
                a.remove("fontSize");
                b.remove("fontSize");
                assert_eq!(a, b);
                let (gg, ng) = (g.geometry.as_ref().unwrap(), nat.geometry.as_ref().unwrap());
                assert!(close(gg.width, ng.width * s) && close(gg.height, ng.height * s));
                assert_eq!(gg.points.len(), ng.points.len());
                if let (Some(a), Some(b)) = (gg.offset, ng.offset) {
                    assert!(close(a.x, b.x * s) && close(a.y, b.y * s));
                }
            }
        }
    }
}

#[test]
fn a_box_that_is_not_positive_gives_scale_1() {
    let n = live::check(FLOW).unwrap();
    for (w, h) in [(0.0, 0.0), (-5.0, 100.0), (100.0, 0.0), (f64::NAN, 10.0)] {
        let p = page(vec![block("blk", "1", FLOW, (0.0, 0.0, w, h))]);
        let x = live::expand(&p);
        let gen = generated(&x, "blk");
        let b = union(&x.page, &gen);
        assert!(
            close(b.2 - b.0, n.width) && close(b.3 - b.1, n.height),
            "{w}x{h}"
        );
        for g in &gen {
            assert_eq!(g.style.f64("fontSize").map(f64::fract), Some(0.0));
        }
    }
    // A block without geometry too.
    let mut b = block("blk", "1", FLOW, (0.0, 0.0, 0.0, 0.0));
    b.geometry = None;
    let p = page(vec![b]);
    assert_eq!(
        generated(&live::expand(&p), "blk").len(),
        natural(FLOW).len()
    );
}

#[test]
fn the_tree_follows_the_natural_diagram_under_the_block() {
    let size = live::check(NESTED).unwrap();
    let mut child = shape("mine", "blk", (5.0, 5.0, 20.0, 20.0));
    child.label = "ordinary".into();
    let p = page(vec![
        shape("before", "1", (0.0, 0.0, 10.0, 10.0)),
        block("blk", "1", NESTED, (0.0, 0.0, size.width, size.height)),
        child,
        shape("after", "1", (0.0, 0.0, 10.0, 10.0)),
    ]);
    let x = live::expand(&p);
    let ids: Vec<&str> = x.page.elements().iter().map(|e| e.id.as_str()).collect();
    let at = |id: &str| ids.iter().position(|i| *i == id).unwrap();
    let gen = generated(&x, "blk");
    // Generated children directly after the block, before its ordinary children.
    assert_eq!(at(&gen[0].id), at("blk") + 1);
    assert_eq!(at("mine"), at("blk") + 1 + gen.len());
    assert_eq!(at("after"), at("mine") + 1);
    // In the natural diagram's order, with the natural parents.
    let nat = natural(NESTED);
    let name: HashMap<&str, &str> = nat
        .iter()
        .zip(&gen)
        .map(|(n, g)| (n.id.as_str(), g.id.as_str()))
        .collect();
    for (n, g) in nat.iter().zip(&gen) {
        let parent = n.parent.as_deref().unwrap();
        let expected = name.get(parent).copied().unwrap_or("blk");
        assert_eq!(g.parent.as_deref(), Some(expected), "{}", g.id);
        assert_eq!(g.source.as_deref(), n.source.as_deref().map(|s| name[s]));
        assert_eq!(g.target.as_deref(), n.target.as_deref().map(|s| name[s]));
    }
    let roles: HashSet<&str> = gen.iter().filter_map(|g| role(g)).collect();
    for r in [
        "subgraph:outer",
        "subgraph:inner",
        "node:a",
        "node:d",
        "edge:0",
        "edge:3",
    ] {
        assert!(roles.contains(r), "{r}");
    }
    // The inner subgraph's node is under the inner container, which is under the outer.
    let by_role = |r: &str| *gen.iter().find(|g| role(g) == Some(r)).unwrap();
    assert_eq!(
        by_role("node:a").parent,
        Some(by_role("subgraph:inner").id.clone())
    );
    assert_eq!(
        by_role("subgraph:inner").parent,
        Some(by_role("subgraph:outer").id.clone())
    );
    assert_eq!(by_role("subgraph:outer").parent.as_deref(), Some("blk"));
    // Every generated element carries a role; the block keeps its source.
    assert!(gen.iter().all(|g| role(g).is_some()));
    assert_eq!(x.page.get("blk").unwrap().label, NESTED);
    assert!(x.page.validate().is_empty(), "{:?}", x.page.validate());
}

#[test]
fn a_child_that_stands_before_its_block_still_comes_after_the_generated_ones() {
    let p = page(vec![
        shape("early", "blk", (0.0, 0.0, 5.0, 5.0)),
        block("blk", "1", FLOW, (0.0, 0.0, 100.0, 100.0)),
    ]);
    let x = live::expand(&p);
    let children: Vec<&str> = x.page.children("blk").map(|e| e.id.as_str()).collect();
    assert_eq!(children.last(), Some(&"early"));
    assert_eq!(children.len(), natural(FLOW).len() + 1);
}

#[test]
fn ids_are_unique_and_the_same_for_the_same_page() {
    // An element that already has the ID a generated one would take, and two blocks
    // whose names could run into each other.
    let p = page(vec![
        shape("a-node-0", "1", (0.0, 0.0, 10.0, 10.0)),
        block("a", "1", FLOW, (0.0, 0.0, 100.0, 100.0)),
        block("a-node", "1", FLOW, (0.0, 0.0, 100.0, 100.0)),
        block("b", "a", NESTED, (0.0, 0.0, 100.0, 100.0)),
        block("c", "1", "nonsense", (0.0, 0.0, 100.0, 100.0)),
    ]);
    let x = live::expand(&p);
    let ids: Vec<&str> = x.page.elements().iter().map(|e| e.id.as_str()).collect();
    let set: HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(set.len(), ids.len());
    assert_eq!(x.owner.len(), ids.len() - p.elements().len());
    assert!(x.page.validate().is_empty(), "{:?}", x.page.validate());
    let again = live::expand(&p);
    assert_eq!(*x.page, *again.page);
    assert_eq!(x.owner, again.owner);
    // A block under a block: each has its own diagram.
    assert_eq!(generated(&x, "b").len(), natural(NESTED).len());
    assert!(generated(&x, "b").iter().all(|g| {
        let mut cur = g.parent.as_deref();
        while let Some(p) = cur {
            if p == "b" {
                return true;
            }
            cur = x.page.get(p).and_then(|e| e.parent.as_deref());
        }
        false
    }));
}

#[test]
fn a_refused_source_gives_one_error_element() {
    let long = format!("flowchart TD\n{}", "    a --> b\n".repeat(9_000));
    assert!(long.len() > live::MAX_SOURCE);
    let multibyte = format!("flowchart XX\n{}", "\u{e9}\u{4e16}".repeat(3_000));
    let cases: Vec<(&str, String)> = vec![
        ("parse", "flowchart TD\n    a -->\n".to_owned()),
        ("unsupported", "pie title Pets\n    \"Dogs\" : 3".to_owned()),
        ("parse", String::new()),
        ("long", long),
        ("parse", multibyte),
    ];
    for (kind, source) in cases {
        let p = page(vec![
            block("blk", "1", &source, (30.0, 40.0, 300.0, 200.0)),
            shape("child", "blk", (0.0, 0.0, 5.0, 5.0)),
        ]);
        let x = live::expand(&p);
        let gen = generated(&x, "blk");
        assert_eq!(gen.len(), 1, "{kind}");
        let e = gen[0];
        assert_eq!(role(e), Some("error"));
        assert_eq!(e.kind, ElementKind::Shape);
        assert_eq!(e.parent.as_deref(), Some("blk"));
        let g = e.geometry.as_ref().unwrap();
        assert_eq!((g.x, g.y, g.width, g.height), (0.0, 0.0, 300.0, 200.0));
        assert!(!e.style.flag("html", false));
        let error = live::check(&source).unwrap_err();
        let shown: String = source.chars().take(2_000).collect();
        assert_eq!(
            e.label,
            format!("line {}: {}\n{shown}", error.line, error.message)
        );
        if kind == "long" {
            assert_eq!(error.kind, ErrorKind::Unsupported);
            assert_eq!((error.line, error.message.as_str()), (1, "source too long"));
            assert_eq!(
                e.label.chars().count(),
                "line 1: source too long\n".len() + 2_000
            );
        } else {
            let first = diagrove_mermaid::render(&source, &Fonts::bundled()).unwrap_err();
            assert_eq!(error, first);
        }
        // Before the block's own children.
        let children: Vec<&str> = x.page.children("blk").map(|c| c.id.as_str()).collect();
        assert_eq!(children, [e.id.as_str(), "child"]);
    }
    // Exactly the limit is not too long.
    let mut at_limit = String::from("flowchart TD\n    a --> b\n");
    while at_limit.len() < live::MAX_SOURCE {
        at_limit.push_str("%% pad\n");
    }
    at_limit.truncate(live::MAX_SOURCE);
    assert_eq!(at_limit.len(), live::MAX_SOURCE);
    assert!(live::check(&at_limit).is_ok());
    at_limit.push(' ');
    assert_eq!(
        live::check(&at_limit).unwrap_err().message,
        "source too long"
    );
}

#[test]
fn a_source_that_multiplies_past_the_element_limit_is_refused() {
    let ids = |p: &str| {
        (0..230)
            .map(|i| format!("{p}{i}"))
            .collect::<Vec<_>>()
            .join(" & ")
    };
    let source = format!("flowchart TD\n    {} --> {}\n", ids("a"), ids("b"));
    assert!(source.len() < 5_000);
    let error = live::check(&source).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    assert_eq!(error.message, "diagram too large");
}

#[test]
fn hidden_and_collapsed_blocks_expand_as_any_other() {
    let mut hidden = block("h", "1", FLOW, (0.0, 0.0, 100.0, 100.0));
    hidden.visible = false;
    let mut folded = shape("folded", "1", (0.0, 0.0, 200.0, 200.0));
    folded.collapsed = true;
    let p = page(vec![
        hidden,
        folded,
        block("in", "folded", FLOW, (0.0, 0.0, 100.0, 100.0)),
    ]);
    let x = live::expand(&p);
    assert_eq!(generated(&x, "h").len(), 3);
    assert_eq!(generated(&x, "in").len(), 3);
}

#[test]
fn the_file_form_moves_the_source_to_an_attribute_and_reads_back() {
    let mut b = block("blk", "1", NESTED, (10.0, 10.0, 400.0, 300.0));
    b.metadata.insert(0, ("owner".into(), "me".into()));
    b.metadata.push(("tooltip".into(), "t".into()));
    let mut edge = element("e", Some("1"), ElementKind::Edge);
    edge.source = Some("other".into());
    edge.target = Some("blk".into());
    edge.geometry = Some(Geometry {
        relative: true,
        ..Geometry::default()
    });
    let p = page(vec![
        shape("other", "1", (500.0, 0.0, 50.0, 50.0)),
        b,
        shape("mine", "blk", (0.0, 0.0, 10.0, 10.0)),
        block("inner", "blk", FLOW, (0.0, 0.0, 50.0, 50.0)),
        block("bad", "1", "nope", (0.0, 400.0, 50.0, 50.0)),
        edge,
    ]);
    let file = live::to_file(&p).into_owned();
    let expanded = live::expand(&p);
    assert_eq!(file.elements().len(), expanded.page.elements().len());
    let blk = file.get("blk").unwrap();
    assert_eq!(blk.label, "");
    let keys: Vec<&str> = blk.metadata.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["owner", "mermaid", "mermaid-source", "tooltip"]);
    assert_eq!(blk.metadata[2].1, NESTED);
    for (f, x) in file.elements().iter().zip(expanded.page.elements()) {
        if !live::is_block(x) {
            assert_eq!(f, x);
        }
    }

    let mut back = file.clone();
    live::from_file(&mut back);
    assert_eq!(back, p);

    // Through the writer and the reader, with every option.
    let d = document(p.clone());
    let text = export(&d);
    assert!(text.contains("mermaid=\"block\" mermaid-source=\"flowchart LR"));
    let read = import_str(&text).unwrap().document;
    assert_eq!(plain(&read.pages[0]), plain(&p));
    assert_eq!(export(&read), text);
    for pages in [
        PageEncoding::Keep,
        PageEncoding::Plain,
        PageEncoding::Compressed,
    ] {
        for layout in [Layout::Keep, Layout::Pretty, Layout::Compact] {
            let options = ExportOptions { pages, layout };
            let written = export_with(&d, &options);
            let read = import_str(&written).unwrap().document;
            assert_eq!(plain(&read.pages[0]), plain(&p), "{pages:?} {layout:?}");
            // A file Diagrove wrote is written back as it was, by the default
            // options and by the options that wrote it.
            assert_eq!(export(&read), written, "{pages:?} {layout:?}: default");
            assert_eq!(
                export_with(&read, &options),
                written,
                "{pages:?} {layout:?}"
            );
        }
    }
}

#[test]
fn the_source_attribute_stands_after_mermaid_also_in_a_cell_that_was_read() {
    // A block as another writer left it: the source in the label, other properties
    // around `mermaid`.
    let text = "<mxfile><diagram id=\"p\" name=\"Page-1\"><mxGraphModel><root><mxCell id=\"0\"/>\
        <mxCell id=\"1\" parent=\"0\"/><object label=\"flowchart TD&#xa;    A --&gt; B\" owner=\"me\" \
        mermaid=\"block\" note=\"n\" id=\"blk\"><mxCell style=\"fillColor=none;\" vertex=\"1\" \
        parent=\"1\"><mxGeometry width=\"200\" height=\"200\" as=\"geometry\"/></mxCell></object>\
        </root></mxGraphModel></diagram></mxfile>";
    let read = import_str(text).unwrap().document;
    let keys = |d: &Document| -> Vec<String> {
        let blk = d.pages[0].get("blk").unwrap();
        blk.metadata.iter().map(|(k, _)| k.clone()).collect()
    };
    assert_eq!(keys(&read), ["owner", "mermaid", "note"]);
    let written = export(&read);
    assert!(
        written.contains("owner=\"me\" mermaid=\"block\" mermaid-source=\"flowchart TD&#xa;    A --&gt; B\" note=\"n\""),
        "{written}"
    );
    let again = import_str(&written).unwrap().document;
    assert_eq!(keys(&again), ["owner", "mermaid", "note"]);
    assert_eq!(
        again.pages[0].get("blk").unwrap().label,
        "flowchart TD\n    A --> B"
    );
    assert_eq!(export(&again), written);
}

#[test]
fn generated_elements_stand_in_the_order_of_their_tree() {
    let source = "flowchart TD\n    subgraph one\n        a --> b\n        subgraph deep\n            c\n        end\n    end\n    subgraph two\n        d --> e\n    end\n    f --> a\n    b --> d";
    let p = page(vec![block("blk", "1", source, (0.0, 0.0, 300.0, 300.0))]);
    let x = live::expand(&p);
    // Every element directly after its parent's earlier subtrees: walking the tree
    // from the root gives the document order.
    fn visit<'a>(page: &'a Page, parent: &'a str, out: &mut Vec<&'a str>) {
        for e in page.children(parent) {
            out.push(&e.id);
            visit(page, &e.id, out);
        }
    }
    let mut walked = vec!["0"];
    visit(&x.page, "0", &mut walked);
    let ids: Vec<&str> = x.page.elements().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(walked, ids);
    assert!(generated(&x, "blk").len() >= 12);
}

#[test]
fn a_file_written_with_the_default_layout_leaves_nothing_of_the_generated_cells() {
    let p = page(vec![block("blk", "1", FLOW, (0.0, 0.0, 200.0, 100.0))]);
    let read = import_str(&export(&document(p.clone()))).unwrap().document;
    let blk = read.pages[0].get("blk").unwrap();
    assert!(blk.passthrough.iter().all(|(k, _)| k != live::RETAINED));
    // A pretty file's layout is kept with the block.
    let options = ExportOptions {
        pages: PageEncoding::Keep,
        layout: Layout::Pretty,
    };
    let read = import_str(&export_with(&document(p), &options))
        .unwrap()
        .document;
    let blk = read.pages[0].get("blk").unwrap();
    assert!(blk.passthrough.iter().any(|(k, _)| k == live::RETAINED));
}

#[test]
fn reading_drops_what_another_editor_did_to_the_generated_shapes() {
    let p = page(vec![
        shape("other", "1", (500.0, 0.0, 50.0, 50.0)),
        block("blk", "1", NESTED, (10.0, 10.0, 400.0, 300.0)),
        shape("mine", "blk", (0.0, 0.0, 10.0, 10.0)),
    ]);
    let mut file = live::to_file(&p).into_owned();
    let gen: Vec<String> = generated(&live::expand(&p), "blk")
        .iter()
        .map(|e| e.id.clone())
        .collect();
    // Another editor moves a generated shape, puts a new shape under it, connects
    // edges to generated shapes from outside and from the block's own child, and
    // adds an edge between two generated shapes at the top of the page.
    let node = gen
        .iter()
        .find(|id| role(file.get(id).unwrap()) == Some("node:a"))
        .unwrap()
        .clone();
    file.get_mut(&node).unwrap().geometry.as_mut().unwrap().x += 33.0;
    file.push(shape("below", &node, (1.0, 1.0, 2.0, 2.0)));
    let mut outside = element("outside", Some("1"), ElementKind::Edge);
    outside.source = Some("other".into());
    outside.target = Some(node.clone());
    file.push(outside);
    let mut inside = element("inside", Some("blk"), ElementKind::Edge);
    inside.source = Some("mine".into());
    inside.target = Some("below".into());
    file.push(inside);
    let mut both = element("both", Some("1"), ElementKind::Edge);
    both.source = Some(gen[0].clone());
    both.target = Some(node.clone());
    file.push(both);
    // A foreign role is a generated element too, with everything below it.
    let mut odd = shape("odd", "blk", (0.0, 0.0, 1.0, 1.0));
    odd.metadata = vec![("mermaid".into(), "whatever".into())];
    file.push(odd);
    file.push(shape("under-odd", "odd", (0.0, 0.0, 1.0, 1.0)));

    live::from_file(&mut file);
    let ids: Vec<&str> = file.elements().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(
        ids,
        ["0", "1", "other", "blk", "mine", "outside", "inside", "both"]
    );
    assert_eq!(file.get("blk").unwrap().label, NESTED);
    let ends = |id: &str| {
        let e = file.get(id).unwrap();
        (e.source.clone().unwrap(), e.target.clone().unwrap())
    };
    assert_eq!(ends("outside"), ("other".to_owned(), "blk".to_owned()));
    assert_eq!(ends("inside"), ("mine".to_owned(), "blk".to_owned()));
    assert_eq!(ends("both"), ("blk".to_owned(), "blk".to_owned()));
    assert!(file.validate().is_empty(), "{:?}", file.validate());
}

#[test]
fn a_block_without_the_source_attribute_is_read_as_it_is() {
    let mut role_child = shape("kept", "blk", (0.0, 0.0, 1.0, 1.0));
    role_child.metadata = vec![("mermaid".into(), "node:x".into())];
    let p = page(vec![
        block("blk", "1", FLOW, (0.0, 0.0, 10.0, 10.0)),
        role_child,
    ]);
    let mut q = p.clone();
    live::from_file(&mut q);
    assert_eq!(q, p);
    // And a `mermaid-source` on something that is no block means nothing.
    let mut s = shape("s", "1", (0.0, 0.0, 1.0, 1.0));
    s.metadata = vec![("mermaid-source".into(), FLOW.into())];
    let p = page(vec![s]);
    let mut q = p.clone();
    live::from_file(&mut q);
    assert_eq!(q, p);
}

#[test]
fn check_reports_the_natural_size_or_the_error() {
    let n = live::check(FLOW).unwrap();
    assert!(n.width > 0.0 && n.height > 0.0);
    let e = live::check("flowchart TD\n  a -->").unwrap_err();
    assert_eq!(e.kind, ErrorKind::Parse);
    assert_eq!(e.line, 2);
}

fn source_strategy() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        Just("flowchart TD\n".to_owned()),
        Just("graph LR\n".to_owned()),
        Just("sequenceDiagram\n".to_owned()),
        Just("subgraph s\n".to_owned()),
        Just("end\n".to_owned()),
        Just(" --> ".to_owned()),
        Just(" & ".to_owned()),
        Just("->>".to_owned()),
        Just(": text\n".to_owned()),
        Just("loop x\n".to_owned()),
        Just("Note over A,B: n\n".to_owned()),
        Just("\n".to_owned()),
        "[a-cA-C]{1,2}",
        "[\\[\\](){}|<>\"'#;:%&=\\-\\.xo~\u{e9}\u{4e16} \n\t]{1,4}",
        any::<String>().prop_map(|s| s.chars().take(6).collect()),
    ];
    proptest::collection::vec(piece, 0..40).prop_map(|v| v.concat())
}

fn number() -> impl Strategy<Value = f64> {
    prop_oneof![
        -1000.0f64..1000.0,
        Just(0.0),
        Just(-0.0),
        Just(1e-300),
        Just(1e300),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(f64::MAX),
        Just(f64::MIN_POSITIVE),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// No source and no box makes expansion fail; what it gives is a valid page with
    /// unique IDs, the same every time, and the file form reads back as the page.
    #[test]
    fn expansion_never_fails(
        sources in proptest::collection::vec(source_strategy(), 1..4),
        boxes in proptest::collection::vec((number(), number(), number(), number()), 4),
        nest in any::<bool>(),
        no_geometry in any::<bool>(),
    ) {
        let mut elements = vec![shape("x", "1", (0.0, 0.0, 10.0, 10.0))];
        for (i, source) in sources.iter().enumerate() {
            let parent = if nest && i > 0 { "b0".to_owned() } else { "1".to_owned() };
            let mut b = block(&format!("b{i}"), &parent, source, boxes[i]);
            if no_geometry && i == 0 {
                b.geometry = None;
            }
            elements.push(b);
        }
        let p = page(elements);
        let x = live::expand(&p);
        let ids: HashSet<&str> = x.page.elements().iter().map(|e| e.id.as_str()).collect();
        prop_assert_eq!(ids.len(), x.page.elements().len());
        prop_assert!(x.page.validate().is_empty(), "{:?}", x.page.validate());
        for (i, source) in sources.iter().enumerate() {
            let gen = generated(&x, &format!("b{i}"));
            match live::check(source) {
                Ok(_) => prop_assert!(gen.iter().all(|g| role(g) != Some("error"))),
                Err(_) => {
                    prop_assert_eq!(gen.len(), 1);
                    prop_assert_eq!(role(gen[0]), Some("error"));
                }
            }
            prop_assert!(gen.iter().all(|g| role(g).is_some()));
        }
        let again = live::expand(&p);
        prop_assert!(*x.page == *again.page || boxes.iter().any(|b| b.0.is_nan() || b.1.is_nan() || b.2.is_nan() || b.3.is_nan()));
        let mut back = live::to_file(&p).into_owned();
        live::from_file(&mut back);
        prop_assert!(back == p || boxes.iter().any(|b| b.0.is_nan() || b.1.is_nan() || b.2.is_nan() || b.3.is_nan()));
    }

    /// A document with blocks survives the writer and the reader, and the file it
    /// gives is written back byte for byte.
    #[test]
    fn files_round_trip(
        sources in proptest::collection::vec(source_strategy(), 1..3),
        w in 1.0f64..900.0,
        h in 1.0f64..900.0,
        pretty in any::<bool>(),
        compressed in any::<bool>(),
    ) {
        let mut elements = Vec::new();
        for (i, source) in sources.iter().enumerate() {
            // What XML cannot hold is not what this is about.
            let source: String = source
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .filter(|c| !matches!(*c as u32, 0xFFFE | 0xFFFF))
                .collect();
            elements.push(block(&format!("b{i}"), "1", &source, (i as f64 * 10.0, 0.0, w, h)));
            elements.push(shape(&format!("c{i}"), &format!("b{i}"), (1.0, 2.0, 3.0, 4.0)));
        }
        let p = page(elements);
        let options = ExportOptions {
            pages: if compressed { PageEncoding::Compressed } else { PageEncoding::Keep },
            layout: if pretty { Layout::Pretty } else { Layout::Keep },
        };
        let text = export_with(&document(p.clone()), &options);
        let read = import_str(&text).unwrap().document;
        prop_assert_eq!(plain(&read.pages[0]), plain(&p));
        prop_assert_eq!(export(&read), text.clone());
        prop_assert_eq!(export_with(&read, &options), text);
    }
}
