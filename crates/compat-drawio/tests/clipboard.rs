//! Clipboard XML: encoding cells as draw.io does and reading them back.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use base64::Engine;
use diagrove_compat_drawio::clipboard::{
    decode, encode, encode_uri, is_clipboard_xml, ClipboardError, ModelView, Paste,
};
use diagrove_compat_drawio::import_str;
use diagrove_geom::{Point, Rect};
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Helpers

/// What `encodeURIComponent` leaves alone.
const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn counter(prefix: &'static str) -> impl FnMut() -> String {
    let mut n = 0;
    move || {
        n += 1;
        format!("{prefix}{n}")
    }
}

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

fn empty_page() -> Page {
    let mut page = Page::new("p".to_owned(), "Page-1".to_owned());
    page.root = Some("0".to_owned());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    page
}

fn shape(id: &str, parent: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
    let mut e = element(id, Some(parent), ElementKind::Shape);
    e.label = format!("label of {id}");
    e.style = Style::parse("rounded=1;whiteSpace=wrap;html=1;");
    e.geometry = Some(Geometry {
        x,
        y,
        width: w,
        height: h,
        ..Geometry::default()
    });
    e
}

fn edge(id: &str, parent: &str, source: Option<&str>, target: Option<&str>) -> Element {
    let mut e = element(id, Some(parent), ElementKind::Edge);
    e.style = Style::parse("edgeStyle=orthogonalEdgeStyle;html=1;");
    e.geometry = Some(Geometry {
        relative: true,
        ..Geometry::default()
    });
    e.source = source.map(str::to_owned);
    e.target = target.map(str::to_owned);
    e
}

/// A page holding what was pasted, in the layer `1`.
fn page_of(paste: &Paste) -> Page {
    assert!(paste.layers.is_empty());
    let mut page = empty_page();
    for e in &paste.elements {
        let mut e = e.clone();
        e.parent.get_or_insert_with(|| "1".to_owned());
        assert!(page.push(e), "pasted IDs are unique");
    }
    page
}

fn top_ids(page: &Page) -> Vec<&str> {
    page.elements()
        .iter()
        .filter(|e| e.parent.as_deref() == Some("1"))
        .map(|e| e.id.as_str())
        .collect()
}

/// An element without the source text the importer keeps.
fn plain(e: &Element) -> Element {
    let mut e = e.clone();
    e.passthrough.retain(|(k, _)| !k.starts_with('#'));
    e
}

/// `id` and everything below it, parents first, siblings in document order.
fn below<'a>(page: &'a Page, id: &str, out: &mut Vec<&'a Element>) {
    out.push(page.get(id).unwrap());
    for child in page
        .elements()
        .iter()
        .filter(|e| e.parent.as_deref() == Some(id))
    {
        below(page, &child.id, out);
    }
}

fn compressed(xml: &str) -> String {
    use std::io::Write;
    let encoded = uri(xml);
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(encoded.as_bytes()).unwrap();
    base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap())
}

/// A small page: container `g` with children `g1`, `g2`; shapes `a`, `b`; edge
/// `e` from `a` to `g1` with a label child `el`; edge `f` from `a` to `b`.
fn sample() -> Page {
    let mut page = empty_page();
    page.push(shape("a", "1", 20.0, 30.0, 100.0, 40.0));
    page.push(shape("b", "1", 300.0, 30.0, 100.0, 40.0));
    page.push(shape("g", "1", 100.0, 200.0, 300.0, 150.0));
    page.push(shape("g1", "g", 10.0, 20.0, 80.0, 40.0));
    page.push(shape("g2", "g", 150.0, 20.0, 80.0, 40.0));
    let mut e = edge("e", "1", Some("a"), Some("g1"));
    e.geometry.as_mut().unwrap().points = vec![Point::new(70.0, 150.0)];
    page.push(e);
    let mut label = element("el", Some("e"), ElementKind::Shape);
    label.label = "yes".to_owned();
    label.style = Style::parse("edgeLabel;html=1;align=center;");
    label.connectable = false;
    label.geometry = Some(Geometry {
        x: -0.2,
        relative: true,
        offset: Some(Point::new(0.0, -8.0)),
        ..Geometry::default()
    });
    page.push(label);
    page.push(edge("f", "1", Some("a"), Some("b")));
    page
}

// ---------------------------------------------------------------------------
// The format

#[test]
fn the_format_is_a_bare_model_with_new_ids_under_layer_1() {
    let page = sample();
    let xml = encode(&page, &["g", "a"], &ModelView);
    assert_eq!(
        xml,
        concat!(
            "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>",
            "<mxCell id=\"2\" value=\"label of a\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"1\">",
            "<mxGeometry x=\"20\" y=\"30\" width=\"100\" height=\"40\" as=\"geometry\"/></mxCell>",
            "<mxCell id=\"3\" value=\"label of g\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"1\">",
            "<mxGeometry x=\"100\" y=\"200\" width=\"300\" height=\"150\" as=\"geometry\"/></mxCell>",
            "<mxCell id=\"4\" value=\"label of g1\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"3\">",
            "<mxGeometry x=\"10\" y=\"20\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>",
            "<mxCell id=\"5\" value=\"label of g2\" style=\"rounded=1;whiteSpace=wrap;html=1;\" vertex=\"1\" parent=\"3\">",
            "<mxGeometry x=\"150\" y=\"20\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>",
            "</root></mxGraphModel>"
        )
    );
    // The selection order does not matter, and a selected descendant of a
    // selected cell is not copied twice.
    assert_eq!(encode(&page, &["a", "g1", "g", "g"], &ModelView), xml);
    // The root, layers and unknown IDs are ignored.
    assert_eq!(
        encode(&page, &["0", "1", "a", "g", "nope"], &ModelView),
        xml
    );
    assert_eq!(
        encode(&page, &[], &ModelView),
        "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel>"
    );
}

#[test]
fn a_child_copied_without_its_parent_gets_its_page_position() {
    let page = sample();
    let paste = decode(&encode(&page, &["g2"], &ModelView), counter("n")).unwrap();
    let g = paste.elements[0].geometry.as_ref().unwrap();
    assert_eq!((g.x, g.y, g.width, g.height), (250.0, 220.0, 80.0, 40.0));
    assert_eq!(paste.elements[0].parent, None);
}

#[test]
fn edges_keep_terminals_that_are_copied_and_get_a_point_for_the_others() {
    let page = sample();
    // `e` goes from a (not copied) to g1 (copied, inside g).
    let paste = decode(&encode(&page, &["g", "e"], &ModelView), counter("n")).unwrap();
    let ids: Vec<&str> = paste.elements.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["n1", "n2", "n3", "n4", "n5"]);
    let e = &paste.elements[3];
    assert_eq!(e.kind, ElementKind::Edge);
    assert_eq!(e.source, None);
    assert_eq!(e.target.as_deref(), Some("n2"));
    let g = e.geometry.as_ref().unwrap();
    // The centre of `a`, where the model view takes the edge to end.
    assert_eq!(g.source_point, Some(Point::new(70.0, 50.0)));
    assert_eq!(g.target_point, None);
    assert_eq!(g.points, [Point::new(70.0, 150.0)]);
    // The label stays a relative child of the edge.
    let label = &paste.elements[4];
    assert_eq!(label.parent.as_deref(), Some("n4"));
    let lg = label.geometry.as_ref().unwrap();
    assert!(lg.relative);
    assert_eq!((lg.x, lg.offset), (-0.2, Some(Point::new(0.0, -8.0))));
    assert!(!label.connectable);
}

#[test]
fn an_edge_inside_a_container_is_made_absolute_with_its_points() {
    let mut page = sample();
    let mut inner = edge("i", "g", Some("g1"), None);
    {
        let g = inner.geometry.as_mut().unwrap();
        g.target_point = Some(Point::new(200.0, 100.0));
        g.points = vec![Point::new(50.0, 100.0)];
    }
    page.push(inner);
    let paste = decode(&encode(&page, &["i"], &ModelView), counter("n")).unwrap();
    let g = paste.elements[0].geometry.as_ref().unwrap();
    // g is at (100, 200); g1 at (10, 20) in it, 80 x 40.
    assert_eq!(g.source_point, Some(Point::new(150.0, 240.0)));
    assert_eq!(g.target_point, Some(Point::new(300.0, 300.0)));
    assert_eq!(g.points, [Point::new(150.0, 300.0)]);
    assert!(g.relative, "an edge's geometry stays relative");
}

#[test]
fn an_edge_label_copied_alone_becomes_an_absolute_shape() {
    let page = sample();
    let paste = decode(&encode(&page, &["el"], &ModelView), counter("n")).unwrap();
    let label = &paste.elements[0];
    let g = label.geometry.as_ref().unwrap();
    assert!(!g.relative);
    assert_eq!(g.offset, None);
    // On the straight line from the centre of a (70, 50) to the centre of g1
    // (150, 240), 40% along, plus the offset.
    assert!(
        (g.x - 102.0).abs() < 1e-9 && (g.y - 118.0).abs() < 1e-9,
        "{g:?}"
    );
    assert_eq!(label.label, "yes");
}

#[test]
fn unknown_attributes_and_children_survive_copy_and_paste() {
    let file = "<mxfile><diagram id=\"d\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<object label=\"with &lt;b&gt;data&lt;/b&gt;\" owner=\"a &amp; b\" id=\"u\"><mxCell style=\"rounded=1;html=1;\" vertex=\"1\" parent=\"1\" custom=\"kept\">\
<mxGeometry x=\"10\" y=\"20\" width=\"120\" height=\"60\" as=\"geometry\"><mxRectangle x=\"1\" y=\"2\" width=\"3\" height=\"4\" as=\"alternateBounds\"/></mxGeometry></mxCell></object>\
<mxCell id=\"c\" value=\"\" style=\"swimlane;\" vertex=\"1\" collapsed=\"1\" connectable=\"0\" parent=\"1\"><mxGeometry x=\"200\" y=\"20\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram></mxfile>";
    let page = &import_str(file).unwrap().document.pages[0];
    let xml = encode(page, &["u", "c"], &ModelView);
    assert!(
        xml.contains(
            "<object label=\"with &lt;b&gt;data&lt;/b&gt;\" owner=\"a &amp; b\" id=\"2\">"
        ),
        "{xml}"
    );
    assert!(xml.contains("custom=\"kept\""), "{xml}");
    assert!(
        xml.contains(
            "<mxRectangle x=\"1\" y=\"2\" width=\"3\" height=\"4\" as=\"alternateBounds\"/>"
        ),
        "{xml}"
    );

    let paste = decode(&xml, counter("n")).unwrap();
    let u = &paste.elements[0];
    assert_eq!(u.label, "with <b>data</b>");
    assert_eq!(u.metadata, [("owner".to_owned(), "a & b".to_owned())]);
    assert!(u
        .passthrough
        .contains(&("custom".to_owned(), "kept".to_owned())));
    let c = &paste.elements[1];
    assert!(c.collapsed && !c.connectable);

    // Pasted into a page and written to a file, the unknown child is still there
    // under the new ID.
    let mut document = import_str(file).unwrap().document;
    for e in &paste.elements {
        let mut e = e.clone();
        e.parent = Some("1".to_owned());
        document.pages[0].push(e);
    }
    let out = diagrove_compat_drawio::export(&document);
    assert!(out.contains("owner=\"a &amp; b\" id=\"n1\""), "{out}");
    assert_eq!(out.matches("alternateBounds").count(), 2, "{out}");
}

// ---------------------------------------------------------------------------
// The forms accepted on paste

const CLIP: &str = "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"2\" value=\"100% &lt;b&gt;A&lt;/b&gt; é\" style=\"rounded=0;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell><mxCell id=\"3\" style=\"endArrow=classic;html=1;\" edge=\"1\" parent=\"1\" source=\"2\" target=\"99\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"300\" y=\"70\" as=\"targetPoint\"/></mxGeometry></mxCell></root></mxGraphModel>";

fn uri(xml: &str) -> String {
    percent_encoding::utf8_percent_encode(xml, URI_COMPONENT).to_string()
}

#[test]
fn every_accepted_form_gives_the_same_cells() {
    let want = decode(CLIP, counter("n")).unwrap();
    assert_eq!(want.elements.len(), 2);
    assert_eq!(want.elements[0].label, "100% <b>A</b> é");
    // The terminal outside the pasted set is dropped; the free point stays.
    assert_eq!(want.elements[1].source.as_deref(), Some("n1"));
    assert_eq!(want.elements[1].target, None);
    assert_eq!(
        want.elements[1].geometry.as_ref().unwrap().target_point,
        Some(Point::new(300.0, 70.0))
    );

    let forms = [
        ("url-encoded", uri(CLIP)),
        (
            "url-encoded with junk after it",
            format!("{}\u{0}garbage", uri(CLIP)),
        ),
        (
            "url-encoded with text after it",
            format!("{} trailing text", uri(CLIP)),
        ),
        ("surrounded by whitespace", format!("\n\t {CLIP} \r\n")),
        ("with control characters", format!("\u{1}{CLIP}\u{8}")),
        (
            "a file",
            format!(
                "<mxfile host=\"x\"><diagram id=\"d\" name=\"Page-1\">{CLIP}</diagram></mxfile>"
            ),
        ),
        (
            "a file with a compressed page",
            format!(
                "<mxfile><diagram id=\"d\" name=\"Page-1\">{}</diagram></mxfile>",
                compressed(CLIP)
            ),
        ),
        (
            "a diagram",
            format!("<diagram name=\"Page-1\">{}</diagram>", compressed(CLIP)),
        ),
        ("a compressed page", compressed(CLIP)),
        (
            "a url-encoded file",
            uri(&format!(
                "<mxfile><diagram id=\"d\">{CLIP}</diagram></mxfile>"
            )),
        ),
    ];
    for (name, text) in forms {
        let got = decode(&text, counter("n")).unwrap_or_else(|e| panic!("{name}: {e}"));
        let strip = |p: &Paste| p.elements.iter().map(plain).collect::<Vec<_>>();
        assert_eq!(strip(&got), strip(&want), "{name}");
        assert!(is_clipboard_xml(&text), "{name}");
    }
}

#[test]
fn several_layers_are_pasted_as_layers() {
    let xml = "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"L\" value=\"Second\" parent=\"0\" visible=\"0\"/>\
<mxCell id=\"a\" value=\"A\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"10\" y=\"10\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>\
<mxCell id=\"b\" value=\"B\" vertex=\"1\" parent=\"L\"><mxGeometry x=\"50\" y=\"10\" width=\"10\" height=\"10\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e\" edge=\"1\" parent=\"L\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell></root></mxGraphModel>";
    let mut paste = decode(xml, counter("n")).unwrap();
    assert_eq!(paste.layers.len(), 2);
    assert_eq!(paste.layers[1].label, "Second");
    assert!(!paste.layers[1].visible);
    assert!(paste
        .layers
        .iter()
        .all(|l| l.parent.is_none() && l.kind == ElementKind::Structural));
    let parents: Vec<_> = paste
        .elements
        .iter()
        .map(|e| e.parent.clone().unwrap())
        .collect();
    assert_eq!(
        parents,
        [
            paste.layers[0].id.clone(),
            paste.layers[1].id.clone(),
            paste.layers[1].id.clone()
        ]
    );
    let e = &paste.elements[2];
    assert_eq!(
        (e.source.as_deref(), e.target.as_deref()),
        (
            Some(paste.elements[0].id.as_str()),
            Some(paste.elements[1].id.as_str())
        )
    );
    assert_eq!(paste.top_level().count(), 3);
    assert_eq!(paste.bounds(), Some(Rect::new(10.0, 10.0, 50.0, 10.0)));
    paste.translate(5.0, 7.0);
    assert_eq!(paste.bounds(), Some(Rect::new(15.0, 17.0, 50.0, 10.0)));
}

#[test]
fn cells_that_are_not_below_the_root_are_left_out() {
    let xml = "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"a\" vertex=\"1\" parent=\"1\"/><mxCell id=\"x\" vertex=\"1\" parent=\"gone\"/>\
<mxCell id=\"c1\" vertex=\"1\" parent=\"c2\"/><mxCell id=\"c2\" vertex=\"1\" parent=\"c1\"/>\
<mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"x\" target=\"a\"/></root></mxGraphModel>";
    let paste = decode(xml, counter("n")).unwrap();
    assert_eq!(paste.elements.len(), 2);
    assert_eq!(paste.dropped, 3);
    assert_eq!(paste.elements[1].source, None);
    assert_eq!(paste.elements[1].target.as_deref(), Some("n1"));
}

/// Found by the fuzz target: a cell that is neither a vertex nor an edge (here
/// because of a flag spelling draw.io does not write) is still a cell, and is
/// copied like any other; only the root and the layers are not.
#[test]
fn a_cell_without_a_kind_is_copied() {
    let xml = "<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"c2\" value=\"odd\" vertex=\"X\" parent=\"1\"><mxGeometry x=\"1\" y=\"2\" width=\"3\" height=\"4\" as=\"geometry\"/></mxCell>\
<mxCell id=\"c3\" vertex=\"1\" parent=\"c2\"/>\
<mxCell id=\"c4\" edge=\"1\" parent=\"1\" source=\"c2\" target=\"c3\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell></root></mxGraphModel>";
    let paste = decode(xml, counter("n")).unwrap();
    assert_eq!(paste.elements.len(), 3);
    let page = page_of(&paste);
    let again = decode(&encode(&page, &top_ids(&page), &ModelView), counter("m")).unwrap();
    assert_eq!(again.elements.len(), 3);
    assert_eq!(again.elements[0].kind, ElementKind::Structural);
    assert_eq!(again.elements[0].label, "odd");
    assert_eq!(again.elements[1].parent.as_deref(), Some("m1"));
    assert_eq!(
        (
            again.elements[2].source.as_deref(),
            again.elements[2].target.as_deref()
        ),
        (Some("m1"), Some("m2"))
    );
}

#[test]
fn translate_and_bounds_follow_the_top_level_cells() {
    let page = sample();
    let mut paste = decode(
        &encode(&page, &["a", "g", "e", "f"], &ModelView),
        counter("n"),
    )
    .unwrap();
    // a (20,30,100,40), g (100,200,300,150), waypoint of e (70,150).
    assert_eq!(paste.bounds(), Some(Rect::new(20.0, 30.0, 380.0, 320.0)));
    let inner_before: Vec<_> = paste
        .elements
        .iter()
        .filter(|e| e.parent.is_some())
        .cloned()
        .collect();
    paste.translate(10.0, -30.0);
    assert_eq!(paste.bounds(), Some(Rect::new(30.0, 0.0, 380.0, 320.0)));
    let inner_after: Vec<_> = paste
        .elements
        .iter()
        .filter(|e| e.parent.is_some())
        .cloned()
        .collect();
    assert_eq!(
        inner_before, inner_after,
        "children move with their parents"
    );
    paste.translate(f64::NAN, 0.0);
    assert_eq!(paste.bounds(), Some(Rect::new(30.0, 0.0, 380.0, 320.0)));

    // A rotated shape counts with its rotated box; an empty paste has none.
    let mut page = empty_page();
    let mut r = shape("r", "1", 0.0, 0.0, 100.0, 20.0);
    r.style = Style::parse("rotation=90;");
    page.push(r);
    let paste = decode(&encode(&page, &["r"], &ModelView), counter("n")).unwrap();
    let b = paste.bounds().unwrap();
    assert!(
        (b.x - 40.0).abs() < 1e-9 && (b.y + 40.0).abs() < 1e-9,
        "{b:?}"
    );
    assert!(
        (b.width - 20.0).abs() < 1e-9 && (b.height - 100.0).abs() < 1e-9,
        "{b:?}"
    );
    assert_eq!(
        decode(&encode(&empty_page(), &[], &ModelView), counter("n"))
            .unwrap()
            .bounds(),
        None
    );
}

// ---------------------------------------------------------------------------
// Hardening

#[test]
fn hostile_and_foreign_text_is_refused() {
    let dtd = "<!DOCTYPE mxGraphModel [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">]><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\" value=\"&b;\"/></root></mxGraphModel>";
    assert!(matches!(
        decode(dtd, counter("n")),
        Err(ClipboardError::Import(_))
    ));
    assert!(matches!(
        decode(&uri(dtd), counter("n")),
        Err(ClipboardError::Import(_))
    ));
    let external = "<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><mxGraphModel><root><mxCell id=\"0\" value=\"&e;\"/></root></mxGraphModel>";
    assert!(decode(external, counter("n")).is_err());

    for text in [
        "",
        "   ",
        "hello world",
        "https://example.com/a%20b",
        "%3CmxGraphModel%3E%ZZ",
        "%3CmxGraphModel%3E%E9%3E",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        "<mxGraphModel><root>",
        "<html><body>text</body></html>",
        "{\"isProtected\": true}",
        "AAAA",
    ] {
        assert!(decode(text, counter("n")).is_err(), "{text:?}");
        assert!(!is_clipboard_xml(text), "{text:?}");
    }

    let two = "<mxfile><diagram id=\"a\"><mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel></diagram><diagram id=\"b\"><mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel></diagram></mxfile>";
    assert!(matches!(
        decode(two, counter("n")),
        Err(ClipboardError::Pages(2))
    ));

    // A model without cells is accepted and empty.
    assert!(decode("<mxGraphModel/>", counter("n")).unwrap().is_empty());
}

#[test]
fn oversized_text_is_refused_before_parsing() {
    let big = "x".repeat(64 * 1024 * 1024 + 1);
    assert!(matches!(
        decode(&big, counter("n")),
        Err(ClipboardError::TooLarge)
    ));

    // A small payload that inflates past the cap.
    use std::io::Write;
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let chunk = vec![b'a'; 1024 * 1024];
    for _ in 0..65 {
        enc.write_all(&chunk).unwrap();
    }
    let bomb = base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap());
    assert!(bomb.len() < 200_000);
    assert!(matches!(
        decode(&bomb, counter("n")),
        Err(ClipboardError::TooLarge)
    ));
    let in_file = format!("<mxfile><diagram>{bomb}</diagram></mxfile>");
    assert!(decode(&in_file, counter("n")).is_err());
}

// ---------------------------------------------------------------------------
// Corpus

fn corpus_files() -> Vec<std::path::PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut files = Vec::new();
    for tier in ["unit", "feature", "real"] {
        let Ok(entries) = std::fs::read_dir(root.join(tier)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "drawio") {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(files.len() > 100, "the corpus is present");
    files
}

/// Copying everything on a page and pasting it gives the same cells: equal data
/// under the ID mapping, and the pasted cells copy to the same clipboard text.
#[test]
fn whole_pages_of_the_corpus_survive_copy_and_paste() {
    let (mut pages, mut cells) = (0, 0);
    for path in corpus_files() {
        let text = std::fs::read_to_string(&path).unwrap();
        let Ok(import) = import_str(&text) else {
            continue;
        };
        for page in &import.document.pages {
            let layers: Vec<&str> = page.layers().iter().map(|l| l.id.as_str()).collect();
            let tops: Vec<&str> = page
                .tree_order()
                .into_iter()
                .filter(|e| e.parent.as_deref().is_some_and(|p| layers.contains(&p)))
                .map(|e| e.id.as_str())
                .collect();
            let mut expected = Vec::new();
            for id in &tops {
                below(page, id, &mut expected);
            }
            let xml = encode(page, &tops, &ModelView);
            let paste =
                decode(&xml, counter("n")).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(paste.elements.len(), expected.len(), "{}", path.display());
            assert_eq!(paste.dropped, 0);

            let map: HashMap<&str, &str> = expected
                .iter()
                .zip(&paste.elements)
                .map(|(a, b)| (a.id.as_str(), b.id.as_str()))
                .collect();
            for (source, pasted) in expected.iter().zip(&paste.elements) {
                let mut want = plain(source);
                want.id = pasted.id.clone();
                want.parent = source
                    .parent
                    .as_deref()
                    .and_then(|p| map.get(p))
                    .map(|p| (*p).to_owned());
                // A terminal that is not a copied cell (a layer, or missing) is dropped.
                want.source = source
                    .source
                    .as_deref()
                    .and_then(|t| map.get(t))
                    .map(|t| (*t).to_owned());
                want.target = source
                    .target
                    .as_deref()
                    .and_then(|t| map.get(t))
                    .map(|t| (*t).to_owned());
                let mut got = plain(pasted);
                if source.source.is_some() && want.source.is_none()
                    || source.target.is_some() && want.target.is_none()
                {
                    // The edge got a free point for the lost end.
                    got.geometry = want.geometry.clone();
                }
                assert_eq!(got, want, "{}", path.display());
            }
            // Copying what was pasted gives the same text again.
            let again = page_of(&paste);
            assert_eq!(
                encode(&again, &top_ids(&again), &ModelView),
                xml,
                "{}",
                path.display()
            );
            assert_eq!(encode_uri(&again, &top_ids(&again), &ModelView), uri(&xml));
            pages += 1;
            cells += expected.len();
        }
    }
    assert!(pages > 150, "{pages} pages");
    println!("{cells} cells on {pages} pages copied and pasted");
}

// ---------------------------------------------------------------------------
// Properties

#[derive(Clone, Debug)]
struct Spec {
    /// Per shape: parent choice, relative?, x, y.
    shapes: Vec<(usize, bool, i32, i32)>,
    /// Per edge: parent choice, source choice, target choice, waypoints.
    edges: Vec<(usize, usize, usize, u8)>,
    /// Label children of edges: edge choice.
    labels: Vec<usize>,
    picks: Vec<usize>,
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        prop::collection::vec(
            (
                0usize..50,
                prop::bool::weighted(0.15),
                -300i32..300,
                -300i32..300,
            ),
            1..12,
        ),
        prop::collection::vec((0usize..50, 0usize..50, 0usize..50, 0u8..3), 0..8),
        prop::collection::vec(0usize..50, 0..4),
        prop::collection::vec(0usize..200, 0..10),
    )
        .prop_map(|(shapes, edges, labels, picks)| Spec {
            shapes,
            edges,
            labels,
            picks,
        })
}

/// Builds the page of a spec. Shapes nest in earlier shapes; containers are
/// never relative, so the origin of a parent is the sum of its ancestors'
/// positions.
fn build(spec: &Spec) -> (Page, Vec<String>) {
    let mut page = empty_page();
    let mut shapes: Vec<String> = Vec::new();
    let mut containers: Vec<String> = Vec::new();
    for (i, (parent, relative, x, y)) in spec.shapes.iter().enumerate() {
        let id = format!("s{i}");
        let parent = if containers.is_empty() || parent % 3 == 0 {
            "1".to_owned()
        } else {
            containers[parent % containers.len()].clone()
        };
        let mut e = shape(&id, &parent, f64::from(*x), f64::from(*y), 80.0, 40.0);
        if *relative && parent != "1" {
            let g = e.geometry.as_mut().unwrap();
            g.relative = true;
            g.x = 0.5;
            g.y = 1.0;
            g.offset = Some(Point::new(f64::from(*x % 7), 3.0));
        } else {
            containers.push(id.clone());
        }
        e.metadata = vec![("n".to_owned(), i.to_string())];
        page.push(e);
        shapes.push(id);
    }
    let mut edges = Vec::new();
    for (i, (parent, s, t, n)) in spec.edges.iter().enumerate() {
        let id = format!("e{i}");
        let parent = if parent % 2 == 0 {
            "1".to_owned()
        } else {
            containers[parent % containers.len().max(1)].clone()
        };
        let pick = |n: usize| (n % 4 != 0).then(|| shapes[n % shapes.len()].clone());
        let (s, t) = (pick(*s), pick(*t));
        let mut e = edge(&id, &parent, s.as_deref(), t.as_deref());
        let g = e.geometry.as_mut().unwrap();
        if s.is_none() {
            g.source_point = Some(Point::new(5.0, 6.0));
        }
        if t.is_none() && i % 2 == 0 {
            g.target_point = Some(Point::new(50.0, 60.0));
        }
        g.points = (0..*n)
            .map(|k| Point::new(f64::from(k) * 10.0, 20.0))
            .collect();
        page.push(e);
        edges.push(id);
    }
    let mut all = shapes;
    for (i, edge_pick) in spec.labels.iter().enumerate() {
        if edges.is_empty() {
            break;
        }
        let id = format!("l{i}");
        let mut e = element(
            &id,
            Some(&edges[edge_pick % edges.len()]),
            ElementKind::Shape,
        );
        e.label = "label".to_owned();
        e.style = Style::parse("edgeLabel;html=1;");
        e.geometry = Some(Geometry {
            relative: true,
            x: 0.25,
            ..Geometry::default()
        });
        page.push(e);
        all.push(id);
    }
    all.extend(edges);
    (page, all)
}

/// The sum of the positions of the shapes above `id`, `id` included.
fn origin(page: &Page, id: &str) -> Point {
    let mut at = Point::ZERO;
    let mut cur = page.get(id);
    while let Some(e) = cur {
        if e.kind == ElementKind::Shape {
            let g = e.geometry.as_ref().unwrap();
            assert!(!g.relative);
            at.x += g.x;
            at.y += g.y;
        }
        cur = e.parent.as_deref().and_then(|p| page.get(p));
    }
    at
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn any_selection_survives_copy_and_paste(spec in spec()) {
        let (page, all) = build(&spec);
        prop_assert!(page.validate().is_empty());
        let chosen: Vec<&str> = spec.picks.iter().map(|n| all[n % all.len()].as_str()).collect();
        let set: HashSet<&str> = chosen.iter().copied().collect();
        let tops: Vec<&str> = page
            .tree_order()
            .into_iter()
            .map(|e| e.id.as_str())
            .filter(|id| set.contains(id) && !page.ancestors(id).any(|a| set.contains(a.id.as_str())))
            .collect();
        let mut expected = Vec::new();
        for id in &tops {
            below(&page, id, &mut expected);
        }

        let xml = encode(&page, &chosen, &ModelView);
        let paste = decode(&xml, counter("n")).unwrap();
        prop_assert!(paste.layers.is_empty());
        prop_assert_eq!(paste.dropped, 0);
        prop_assert_eq!(paste.elements.len(), expected.len());
        let fresh: HashSet<&str> = paste.elements.iter().map(|e| e.id.as_str()).collect();
        prop_assert_eq!(fresh.len(), expected.len(), "new IDs are distinct");

        let map: HashMap<&str, &str> = expected
            .iter()
            .zip(&paste.elements)
            .map(|(a, b)| (a.id.as_str(), b.id.as_str()))
            .collect();
        for (source, pasted) in expected.iter().zip(&paste.elements) {
            let top = tops.contains(&source.id.as_str());
            // Everything except ID, parent, terminals and geometry is untouched.
            let mut want = (*source).clone();
            want.id = pasted.id.clone();
            want.parent = if top { None } else { Some(map[source.parent.as_deref().unwrap()].to_owned()) };
            want.source = source.source.as_deref().and_then(|t| map.get(t)).map(|t| (*t).to_owned());
            want.target = source.target.as_deref().and_then(|t| map.get(t)).map(|t| (*t).to_owned());
            let (sg, pg) = (source.geometry.as_ref().unwrap(), pasted.geometry.as_ref().unwrap());
            want.geometry = pasted.geometry.clone();
            prop_assert_eq!(&plain(pasted), &want);

            if !top {
                prop_assert_eq!(pg, sg, "geometry inside a copied parent is unchanged");
                continue;
            }
            let o = origin(&page, source.parent.as_deref().unwrap());
            let moved = |p: Point| Point::new(p.x + o.x, p.y + o.y);
            prop_assert_eq!((pg.width, pg.height), (sg.width, sg.height));
            let points: Vec<Point> = sg.points.iter().copied().map(moved).collect();
            prop_assert_eq!(&pg.points, &points);
            if source.kind == ElementKind::Edge {
                prop_assert!(pg.relative);
                for (had, kept, before, after) in [
                    (&source.source, &want.source, sg.source_point, pg.source_point),
                    (&source.target, &want.target, sg.target_point, pg.target_point),
                ] {
                    if had.is_some() && kept.is_none() {
                        // The end is where the terminal was: inside its box.
                        let t = page.get(had.as_deref().unwrap()).unwrap();
                        let p = after.expect("a free point replaces the lost terminal");
                        let tg = t.geometry.as_ref().unwrap();
                        if !tg.relative {
                            let at = origin(&page, &t.id);
                            prop_assert!(p.x >= at.x - 1.0 && p.x <= at.x + tg.width + 1.0, "{:?} {:?}", p, at);
                            prop_assert!(p.y >= at.y - 1.0 && p.y <= at.y + tg.height + 1.0);
                        }
                    } else {
                        prop_assert_eq!(after, before.map(moved));
                    }
                }
            } else if sg.relative {
                // Copied without its parent: absolute now.
                prop_assert!(!pg.relative);
                prop_assert_eq!(pg.offset, None);
            } else {
                prop_assert_eq!((pg.x, pg.y), (sg.x + o.x, sg.y + o.y));
            }
        }

        // The other forms carry the same cells, and what was pasted copies to
        // the same text.
        let again = decode(&encode_uri(&page, &chosen, &ModelView), counter("n")).unwrap();
        prop_assert_eq!(&again, &paste);
        let in_file = format!("<mxfile><diagram id=\"x\" name=\"y\">{}</diagram></mxfile>", compressed(&xml));
        let from_file = decode(&in_file, counter("n")).unwrap();
        let strip = |p: &Paste| p.elements.iter().map(plain).collect::<Vec<_>>();
        prop_assert_eq!(strip(&from_file), strip(&paste));
        let pasted_page = page_of(&paste);
        prop_assert!(pasted_page.validate().is_empty(), "{:?}", pasted_page.validate());
        prop_assert_eq!(encode(&pasted_page, &top_ids(&pasted_page), &ModelView), xml);
    }

    /// Translating moves the bounding box by exactly that much.
    #[test]
    fn translate_moves_the_bounds(spec in spec(), dx in -500i32..500, dy in -500i32..500) {
        let (page, all) = build(&spec);
        let chosen: Vec<&str> = all.iter().map(String::as_str).collect();
        let mut paste = decode(&encode(&page, &chosen, &ModelView), counter("n")).unwrap();
        let before = paste.bounds();
        paste.translate(f64::from(dx), f64::from(dy));
        let after = paste.bounds();
        match (before, after) {
            (Some(a), Some(b)) => {
                prop_assert!((b.x - a.x - f64::from(dx)).abs() < 1e-6 && (b.y - a.y - f64::from(dy)).abs() < 1e-6);
                prop_assert!((b.width - a.width).abs() < 1e-6 && (b.height - a.height).abs() < 1e-6);
            }
            (None, None) => {}
            other => prop_assert!(false, "{:?}", other),
        }
    }

    /// Arbitrary text never panics, and whatever is accepted is consistent.
    #[test]
    fn arbitrary_text_is_handled(text in prop_oneof![
        ".{0,200}",
        "[%<>a-zA-Z0-9=\" /]{0,200}",
        "(%3C|<)mxGraphModel(%3E|>)[%<>a-zA-Z0-9=\" /]{0,120}",
    ]) {
        if let Ok(paste) = decode(&text, counter("n")) {
            let ids: HashSet<&str> = paste.layers.iter().chain(&paste.elements).map(|e| e.id.as_str()).collect();
            prop_assert_eq!(ids.len(), paste.layers.len() + paste.elements.len());
            for e in &paste.elements {
                for r in [&e.parent, &e.source, &e.target].into_iter().flatten() {
                    prop_assert!(ids.contains(r.as_str()));
                }
            }
        }
    }

    /// Clipboard text with damage: cut short, or with a byte changed.
    /// Regression: `cut = 1069, at = 1693, byte = b'0', encoded = true` on six
    /// shapes made a cell's parent `0`, so the paste held two layers.
    #[test]
    fn damaged_clipboard_text_is_handled(spec in spec(), cut in 0usize..4000, at in 0usize..4000, byte in any::<u8>(), encoded in any::<bool>()) {
        let (page, all) = build(&spec);
        let chosen: Vec<&str> = all.iter().map(String::as_str).collect();
        let text = if encoded { encode_uri(&page, &chosen, &ModelView) } else { encode(&page, &chosen, &ModelView) };
        let mut bytes = text.into_bytes();
        let n = bytes.len();
        bytes[at % n] = byte;
        bytes.truncate(1 + cut % n.max(1) + n / 2);
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if let Ok(paste) = decode(&text, counter("n")) {
            // A damaged parent can turn a cell into a second layer; a parent may
            // then be a pasted layer (`Paste::elements` documents this).
            let ids: HashSet<&str> = paste
                .elements
                .iter()
                .chain(&paste.layers)
                .map(|e| e.id.as_str())
                .collect();
            for e in &paste.elements {
                for r in [&e.parent, &e.source, &e.target].into_iter().flatten() {
                    prop_assert!(ids.contains(r.as_str()));
                }
            }
        }
    }
}
