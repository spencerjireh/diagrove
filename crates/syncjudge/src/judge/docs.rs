//! The `.drawio` texts the cases start from.

/// One page, a layer, two shapes and an edge between them.
pub fn base(tag: &str) -> Vec<u8> {
    format!(
        "<mxfile><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel><root>\
<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"a\" value=\"A {tag}\" style=\"rounded=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
<mxCell id=\"b\" value=\"B\" style=\"rounded=0;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"300\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e\" value=\"\" style=\"endArrow=classic;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram></mxfile>"
    )
    .into_bytes()
}

/// Two pages, each with a layer and a shape.
pub fn two_pages(tag: &str) -> Vec<u8> {
    format!(
        "<mxfile><diagram id=\"p1\" name=\"One\"><mxGraphModel><root>\
<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"a\" value=\"A {tag}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram><diagram id=\"p2\" name=\"Two\"><mxGraphModel><root>\
<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"c\" value=\"C\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram></mxfile>"
    )
    .into_bytes()
}

/// `base` with the first label changed and a third shape, written with
/// different spacing and attribute order (it does not round-trip byte for
/// byte through the exporter).
pub fn base_edited(tag: &str) -> Vec<u8> {
    format!(
        "<mxfile>\n  <diagram name=\"Page-1\" id=\"p1\">\n    <mxGraphModel>\n      <root>\n\
        <mxCell id=\"0\" />\n        <mxCell parent=\"0\" id=\"1\" />\n\
        <mxCell vertex=\"1\" id=\"a\" parent=\"1\" style=\"rounded=1;\" value=\"A saved {tag}\"><mxGeometry width=\"120\" height=\"60\" x=\"40\" y=\"40\" as=\"geometry\" /></mxCell>\n\
        <mxCell id=\"b\" value=\"B\" style=\"rounded=0;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"300\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\n\
        <mxCell id=\"e\" value=\"\" style=\"endArrow=classic;\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\n\
        <mxCell id=\"n\" value=\"N\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"200\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>\n\
      </root>\n    </mxGraphModel>\n  </diagram>\n</mxfile>\n"
    )
    .into_bytes()
}

/// A document with one label of `n` bytes.
pub fn with_label(n: usize) -> Vec<u8> {
    let label = "x".repeat(n);
    format!(
        "<mxfile><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel><root>\
<mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>\
<mxCell id=\"a\" value=\"{label}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"40\" y=\"40\" width=\"120\" height=\"60\" as=\"geometry\"/></mxCell>\
</root></mxGraphModel></diagram></mxfile>"
    )
    .into_bytes()
}

/// The plain document of a `.drawio` text.
pub fn import(text: &[u8]) -> Option<diagrove_model::Document> {
    diagrove_compat_drawio::import(text)
        .ok()
        .map(|i| i.document)
}

/// `shapes` shapes whose labels are `label` bytes of `fill` each (a big
/// document that keeps every label within V6).
pub fn big(shapes: usize, label: usize, fill: char) -> Vec<u8> {
    let text: String = std::iter::repeat_n(fill, label).collect();
    let mut out = String::from(
        "<mxfile><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>",
    );
    for i in 0..shapes {
        out.push_str(&format!(
            "<mxCell id=\"s{i}\" value=\"{text}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" y=\"40\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>",
            i * 100
        ));
    }
    out.push_str("</root></mxGraphModel></diagram></mxfile>");
    out.into_bytes()
}

/// Whether two documents are the same diagram: pages, settings, elements in
/// order with every field, but not passthrough. Passthrough (the source text
/// of cells as read, unknown attributes, the file's own formatting) is
/// write-once in storage (03, V4), so a save or restore whose body is
/// formatted differently cannot change it, while the diagram is the same.
pub fn same(a: &diagrove_model::Document, b: &diagrove_model::Document) -> bool {
    a == b || content(a) == content(b)
}

/// The diagram without passthrough, as comparable text.
pub fn content(d: &diagrove_model::Document) -> Vec<String> {
    let mut out = Vec::new();
    for p in &d.pages {
        out.push(format!(
            "page {:?} {:?} {:?} {:?}",
            p.id, p.name, p.settings, p.root
        ));
        for e in p.elements() {
            out.push(format!(
                "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {} {} {} {:?}",
                e.id,
                e.parent,
                e.kind,
                e.label,
                e.style.pairs().collect::<Vec<_>>(),
                e.geometry,
                e.source,
                e.target,
                e.visible,
                e.connectable,
                e.collapsed,
                e.metadata
            ));
        }
    }
    out
}

/// The first difference between two documents' content, for messages.
pub fn difference(a: &diagrove_model::Document, b: &diagrove_model::Document) -> String {
    let (x, y) = (content(a), content(b));
    for (i, (p, q)) in x.iter().zip(y.iter()).enumerate() {
        if p != q {
            return format!("line {i}: {p:.300} / {q:.300}");
        }
    }
    format!("{} lines / {} lines", x.len(), y.len())
}

/// `n` bytes that do not compress (labels that make history big).
pub fn noise(n: usize, seed: u64) -> String {
    let mut r = crate::rng::Rng::new(seed);
    let abc = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..n).map(|_| abc[r.below(abc.len())] as char).collect()
}
