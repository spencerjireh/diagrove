//! `.drawio` import and export (docs/specs/04-drawio-compat.md).
//!
//! Reads an `mxfile` container (or a bare `mxGraphModel`) into the document model and
//! writes it back. Pages may be inline XML or compressed (base64 of raw deflate of
//! URL-encoded XML). Input is untrusted: DTDs are rejected by the XML parser and
//! decompression is capped.
//!
//! The round trip is lossless because import keeps the source text of everything it
//! reads in the model's passthrough bags (see [`fields`]) and export writes that text
//! back for whatever was not edited.

pub mod clipboard;
pub mod embed;
mod export;
mod fields;
mod raw;

use std::io::Read;

use base64::Engine;
use diagrove_geom::{Point, Rect};
use diagrove_model::{Document, ElementKind, Geometry};

pub use export::{export, export_with, ExportOptions, Layout, PageEncoding};
use fields::{Attrs, CellFields, CellText, DocFields, PageFields, Settings};
use raw::Node;

/// Upper bound on the decompressed size of one page.
const MAX_PAGE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("file is not valid UTF-8")]
    Encoding,
    #[error("XML error: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("unexpected root element <{0}>; expected <mxfile> or <mxGraphModel>")]
    UnexpectedRoot(String),
    #[error("page {page}: compressed content could not be decoded: {reason}")]
    Compressed { page: usize, reason: String },
    #[error("page {page}: decompressed content exceeds the size limit")]
    TooLarge { page: usize },
    #[error("page {page}: no <mxGraphModel> found")]
    MissingModel { page: usize },
    #[error("the XML could not be split into source tokens")]
    Tokens,
    #[error("the image holds no diagram")]
    NoDiagram,
    #[error("the diagram in the image could not be read: {0}")]
    Embedded(#[from] embed::EmbedError),
}

/// What the imported diagram was read from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// A `.drawio` file: `<mxfile>` or a bare `<mxGraphModel>`.
    #[default]
    Drawio,
    /// A PNG with the diagram in a text chunk (draw.io's editable PNG).
    Png,
    /// An SVG with the diagram in the `content` attribute of its root (draw.io's
    /// editable SVG).
    Svg,
}

/// Non-fatal observations made while importing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub page: usize,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Import {
    pub document: Document,
    pub warnings: Vec<Warning>,
    pub source: Source,
}

/// Imports a `.drawio` file, or a PNG or SVG image that holds a diagram
/// (docs/specs/04-drawio-compat.md, "Editable images").
pub fn import(bytes: &[u8]) -> Result<Import, ImportError> {
    if embed::is_png(bytes) {
        let xml = embed::png_diagram(bytes)?.ok_or(ImportError::NoDiagram)?;
        let mut import = import_file(&xml)?;
        import.source = Source::Png;
        return Ok(import);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::Encoding)?;
    import_str(text)
}

/// Checks that `text` is a well-formed document without a DTD and splits it into
/// the nodes before the root element, the root element and the nodes after it.
fn parse_document(text: &str) -> Result<(String, raw::Element, String), ImportError> {
    roxmltree::Document::parse(text)?;
    let mut nodes = raw::parse(text).map_err(|_| ImportError::Tokens)?;
    let at = nodes
        .iter()
        .position(|n| matches!(n, Node::Element(_)))
        .ok_or(ImportError::Tokens)?;
    let after = raw::to_string(&nodes[at + 1..]);
    nodes.truncate(at + 1);
    let Some(Node::Element(root)) = nodes.pop() else {
        return Err(ImportError::Tokens);
    };
    Ok((raw::to_string(&nodes), root, after))
}

/// Imports the text of a `.drawio` file or of an SVG that holds a diagram.
pub fn import_str(text: &str) -> Result<Import, ImportError> {
    let parsed = parse_document(text);
    if let Ok((_, root, _)) = &parsed {
        if root.local_name() != "svg" {
            return import_file(text);
        }
    }
    // Not a diagram file: an SVG, which may have a DTD declaration.
    if let Some(xml) = svg_diagram(text)? {
        let mut import = import_file(&xml)?;
        import.source = Source::Svg;
        return Ok(import);
    }
    match parsed {
        Ok(_) => Err(ImportError::NoDiagram),
        Err(e) => Err(e),
    }
}

/// The file XML held by an SVG document (`Editor.extractGraphModel`). `Ok(None)`
/// when `text` is not an SVG. The SVG may declare a document type, as draw.io's do,
/// but not one with an internal subset (which could define entities).
fn svg_diagram(text: &str) -> Result<Option<String>, ImportError> {
    if let Some(at) = text.find("<!DOCTYPE") {
        let decl = &text[at..];
        let end = decl.find('>').unwrap_or(decl.len());
        if decl[..end].contains('[') {
            return Ok(None);
        }
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let Ok(doc) = roxmltree::Document::parse_with_options(text, options) else {
        return Ok(None);
    };
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Ok(None);
    }
    let content = root.attribute("content").unwrap_or_default();
    embed::svg_content(content)
        .map(Some)
        .ok_or(ImportError::NoDiagram)
}

/// Imports the text of a `.drawio` file (no image forms).
fn import_file(text: &str) -> Result<Import, ImportError> {
    let (prolog, root, epilog) = parse_document(text)?;
    let mut doc = DocFields::default();
    let mut warnings = Vec::new();
    doc.source.set_nonempty("#prolog", prolog);
    doc.source.set_nonempty("#epilog", epilog);

    match root.local_name() {
        "mxfile" => {
            doc.attrs = attrs_except(&root, &[]);
            doc.source.set("#open", root.start_tag());
            doc.source.set_opt("#close", root.end_tag());
            let mut lead = String::new();
            for child in &root.children {
                match child {
                    Node::Element(diagram) if diagram.local_name() == "diagram" => {
                        let mut page = read_diagram(diagram, doc.pages.len(), &mut warnings)?;
                        page.source.set_nonempty("#lead", std::mem::take(&mut lead));
                        doc.pages.push(page);
                    }
                    other => raw::write_nodes(std::slice::from_ref(other), &mut lead),
                }
            }
            doc.source.set_nonempty("#tail", lead);
        }
        "mxGraphModel" => {
            doc.source.set("#bare", "1");
            let mut page = PageFields {
                name: default_page_name(0),
                ..PageFields::default()
            };
            read_model(&root, &mut page, 0, &mut warnings);
            doc.pages.push(page);
        }
        other => return Err(ImportError::UnexpectedRoot(other.to_owned())),
    }
    let mut document = doc.into_model();
    // Live blocks are read back from their file form (06, "File form").
    for page in &mut document.pages {
        if page.elements().iter().any(diagrove_mermaid::live::is_block) {
            diagrove_mermaid::live::from_file(page);
            export::forget_plain_generated(page);
        }
    }
    Ok(Import {
        document,
        warnings,
        source: Source::Drawio,
    })
}

fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

fn read_diagram(
    diagram: &raw::Element,
    index: usize,
    warnings: &mut Vec<Warning>,
) -> Result<PageFields, ImportError> {
    let mut page = PageFields {
        id: diagram.attr("id").unwrap_or_default(),
        name: diagram
            .attr("name")
            .unwrap_or_else(|| default_page_name(index)),
        ..PageFields::default()
    };
    page.source.set("#open", diagram.start_tag());
    page.source.set_opt("#close", diagram.end_tag());
    let kids = &diagram.children;

    let model_at = kids
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.local_name() == "mxGraphModel"));
    if let Some(at) = model_at {
        let Node::Element(model) = &kids[at] else {
            unreachable!("position matched an element");
        };
        page.source
            .set_nonempty("#model-pre", raw::to_string(&kids[..at]));
        page.source
            .set_nonempty("#model-post", raw::to_string(&kids[at + 1..]));
        read_model(model, &mut page, index, warnings);
        return Ok(page);
    }

    let text_at = kids
        .iter()
        .position(|n| matches!(n, Node::Text(t) if !is_blank(t)));
    let Some(at) = text_at else {
        // No model and no payload: an empty page.
        page.source.set("#empty", "1");
        page.source.set_nonempty("#model-pre", raw::to_string(kids));
        warnings.push(Warning {
            page: index,
            message: "page has no content".to_owned(),
        });
        return Ok(page);
    };
    let Node::Text(payload) = &kids[at] else {
        unreachable!("position matched a text node");
    };
    let trimmed = payload.trim();
    let start = payload.len() - payload.trim_start().len();
    let inner = decode_compressed(&raw::decode_text(trimmed), index)?;
    let (pre, model, post) = parse_document(&inner)?;
    if model.local_name() != "mxGraphModel" {
        return Err(ImportError::MissingModel { page: index });
    }
    page.source.set("#compressed", trimmed);
    page.source.set_nonempty(
        "#packed-pre",
        raw::to_string(&kids[..at]) + &payload[..start],
    );
    page.source.set_nonempty(
        "#packed-post",
        payload[start + trimmed.len()..].to_owned() + &raw::to_string(&kids[at + 1..]),
    );
    page.source.set_nonempty("#model-pre", pre);
    page.source.set_nonempty("#model-post", post);
    read_model(&model, &mut page, index, warnings);
    Ok(page)
}

pub(crate) fn default_page_name(index: usize) -> String {
    format!("Page-{}", index + 1)
}

pub(crate) fn decode_compressed(text: &str, page: usize) -> Result<String, ImportError> {
    let err = |reason: &str| ImportError::Compressed {
        page,
        reason: reason.to_owned(),
    };
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err(ImportError::MissingModel { page });
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|_| err("invalid base64"))?;
    let mut inflated = Vec::new();
    let mut decoder = flate2::read::DeflateDecoder::new(raw.as_slice()).take(MAX_PAGE_BYTES + 1);
    decoder
        .read_to_end(&mut inflated)
        .map_err(|_| err("invalid deflate stream"))?;
    if inflated.len() as u64 > MAX_PAGE_BYTES {
        return Err(ImportError::TooLarge { page });
    }
    let encoded = String::from_utf8(inflated).map_err(|_| err("not UTF-8"))?;
    percent_encoding::percent_decode_str(&encoded)
        .decode_utf8()
        .map(std::borrow::Cow::into_owned)
        .map_err(|_| err("invalid URL encoding"))
}

fn attrs_except(node: &raw::Element, known: &[&str]) -> Attrs {
    node.attrs()
        .iter()
        .filter(|a| !known.contains(&a.name.as_str()))
        .map(|a| (a.name.clone(), a.value()))
        .collect()
}

fn num(node: &raw::Element, name: &str) -> Option<f64> {
    node.attr(name)
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

fn is(node: &raw::Element, name: &str, value: &str) -> bool {
    node.attr(name).as_deref() == Some(value)
}

/// `<mxGraphModel>` attributes read into [`Settings`].
pub(crate) const MODEL_KNOWN: &[&str] = &[
    "pageWidth",
    "pageHeight",
    "background",
    "grid",
    "shadow",
    "math",
];

pub(crate) fn read_settings(model: &raw::Element) -> Settings {
    Settings {
        page_width: num(model, "pageWidth"),
        page_height: num(model, "pageHeight"),
        background: model.attr("background"),
        grid: is(model, "grid", "1"),
        shadow: is(model, "shadow", "1"),
        math: is(model, "math", "1"),
    }
}

fn read_model(
    model: &raw::Element,
    page: &mut PageFields,
    page_index: usize,
    warnings: &mut Vec<Warning>,
) {
    page.settings = read_settings(model);
    page.attrs = attrs_except(model, MODEL_KNOWN);
    page.source.set("#model-open", model.start_tag());
    page.source.set_opt("#model-close", model.end_tag());

    let kids = &model.children;
    let root_at = kids
        .iter()
        .position(|n| matches!(n, Node::Element(e) if e.local_name() == "root"));
    let Some(root_at) = root_at else {
        page.source.set_nonempty("#root-pre", raw::to_string(kids));
        warnings.push(Warning {
            page: page_index,
            message: "model has no <root>".to_owned(),
        });
        return;
    };
    let Node::Element(root) = &kids[root_at] else {
        unreachable!("position matched an element");
    };
    page.source
        .set_nonempty("#root-pre", raw::to_string(&kids[..root_at]));
    page.source
        .set_nonempty("#model-tail", raw::to_string(&kids[root_at + 1..]));
    page.source.set("#root-open", root.start_tag());
    page.source.set_opt("#root-close", root.end_tag());

    // Text of everything since the last cell that was kept: whitespace, comments,
    // and elements that do not become cells. It travels with the next cell.
    let mut lead = String::new();
    let mut seen = std::collections::HashSet::new();
    for child in &root.children {
        let Node::Element(node) = child else {
            raw::write_nodes(std::slice::from_ref(child), &mut lead);
            continue;
        };
        let warning = match node.local_name() {
            "mxCell" | "UserObject" | "object" => match read_item(node) {
                Some(mut cell) => {
                    if page.root.is_none() && cell.parent.is_none() {
                        page.root = Some(cell.id.clone());
                    }
                    if !seen.insert(cell.id.clone()) {
                        warnings.push(Warning {
                            page: page_index,
                            message: format!("duplicate cell id {:?} ignored", cell.id),
                        });
                        node.write(&mut lead);
                        continue;
                    }
                    let mut text = String::new();
                    node.write(&mut text);
                    cell.text = CellText {
                        lead: std::mem::take(&mut lead),
                        raw: Some(text),
                    };
                    page.cells.push(cell);
                    continue;
                }
                None => "cell without id ignored".to_owned(),
            },
            other => format!("skipped unknown element <{other}>"),
        };
        warnings.push(Warning {
            page: page_index,
            message: warning,
        });
        node.write(&mut lead);
    }
    page.source.set_nonempty("#root-tail", lead);
}

/// `<mxCell>` attributes read into [`CellFields`].
pub(crate) const CELL_KNOWN: &[&str] = &[
    "id",
    "parent",
    "value",
    "style",
    "vertex",
    "edge",
    "source",
    "target",
    "visible",
    "connectable",
    "collapsed",
];

pub(crate) fn is_wrapper_name(name: &str) -> bool {
    matches!(name, "UserObject" | "object")
}

/// Reads a child of `<root>` as a cell: an `<mxCell>`, or a `UserObject` / `object`
/// wrapper with an `<mxCell>` child. `None` when it has no ID or is neither.
pub(crate) fn read_item(item: &raw::Element) -> Option<CellFields> {
    let (cell, wrapper) = if item.local_name() == "mxCell" {
        (item, None)
    } else if is_wrapper_name(item.local_name()) {
        (item.child("mxCell")?, Some(item))
    } else {
        return None;
    };
    let id = wrapper
        .and_then(|w| w.attr("id"))
        .or_else(|| cell.attr("id"))?;
    Some(read_cell(cell, wrapper, id))
}

/// As [`read_item`], with an empty ID when there is none.
pub(crate) fn read_item_lenient(item: &raw::Element) -> Option<CellFields> {
    let (cell, wrapper) = if item.local_name() == "mxCell" {
        (item, None)
    } else {
        (item.child("mxCell")?, Some(item))
    };
    let id = wrapper
        .and_then(|w| w.attr("id"))
        .or_else(|| cell.attr("id"))
        .unwrap_or_default();
    Some(read_cell(cell, wrapper, id))
}

fn read_cell(cell: &raw::Element, wrapper: Option<&raw::Element>, id: String) -> CellFields {
    let mut label = cell.attr("value").unwrap_or_default();
    let mut metadata = Vec::new();
    if let Some(w) = wrapper {
        for attr in w.attrs() {
            match attr.name.as_str() {
                "id" => {}
                "label" => label = attr.value(),
                name => metadata.push((name.to_owned(), attr.value())),
            }
        }
    }

    let kind = if is(cell, "edge", "1") {
        ElementKind::Edge
    } else if is(cell, "vertex", "1") {
        ElementKind::Shape
    } else {
        ElementKind::Structural
    };

    CellFields {
        id,
        parent: cell.attr("parent"),
        kind,
        label,
        style: cell.attr("style").unwrap_or_default(),
        geometry: cell.child("mxGeometry").map(read_geometry),
        source: cell.attr("source"),
        target: cell.attr("target"),
        visible: !is(cell, "visible", "0"),
        connectable: !is(cell, "connectable", "0"),
        collapsed: is(cell, "collapsed", "1"),
        metadata,
        attrs: attrs_except(cell, CELL_KNOWN),
        wrapper: wrapper.map(|w| w.local_name().to_owned()),
        text: CellText::default(),
    }
}

fn read_point(node: &raw::Element) -> Point {
    Point::new(num(node, "x").unwrap_or(0.0), num(node, "y").unwrap_or(0.0))
}

pub(crate) fn read_geometry(node: &raw::Element) -> Geometry {
    let mut g = Geometry {
        x: num(node, "x").unwrap_or(0.0),
        y: num(node, "y").unwrap_or(0.0),
        width: num(node, "width").unwrap_or(0.0),
        height: num(node, "height").unwrap_or(0.0),
        relative: is(node, "relative", "1"),
        ..Geometry::default()
    };
    for child in node.elements() {
        match (child.local_name(), child.attr("as").as_deref()) {
            ("mxPoint", Some("sourcePoint")) => g.source_point = Some(read_point(child)),
            ("mxPoint", Some("targetPoint")) => g.target_point = Some(read_point(child)),
            ("mxPoint", Some("offset")) => g.offset = Some(read_point(child)),
            ("mxRectangle", Some("alternateBounds")) => {
                g.alternate_bounds = Some(Rect::new(
                    num(child, "x").unwrap_or(0.0),
                    num(child, "y").unwrap_or(0.0),
                    num(child, "width").unwrap_or(0.0),
                    num(child, "height").unwrap_or(0.0),
                ));
            }
            ("Array", Some("points")) => {
                g.points = child
                    .elements()
                    .filter(|e| e.local_name() == "mxPoint")
                    .map(read_point)
                    .collect();
            }
            _ => {}
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const MODEL: &str = r#"<mxGraphModel grid="1" pageWidth="850" pageHeight="1100" dx="5"><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" style="rounded=1;html=1;" vertex="1" parent="1"><mxGeometry x="10" y="20" width="120" height="60" as="geometry"/></mxCell><UserObject label="B" link="https://example.com" id="b"><mxCell style="ellipse;" vertex="1" parent="1"><mxGeometry x="200" y="20" width="80" height="80" as="geometry"/></mxCell></UserObject><mxCell id="e" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"><Array as="points"><mxPoint x="150" y="5"/></Array><mxPoint x="1" y="2" as="sourcePoint"/></mxGeometry></mxCell></root></mxGraphModel>"#;

    fn check(doc: &Document) {
        assert_eq!(doc.pages.len(), 1);
        let page = &doc.pages[0];
        assert_eq!(page.root.as_deref(), Some("0"));
        assert_eq!(page.layers().len(), 1);
        assert_eq!(page.elements().len(), 5);
        let a = page.get("a").unwrap();
        assert_eq!(a.kind, ElementKind::Shape);
        assert_eq!(a.label, "A");
        assert_eq!(a.style.to_string(), "rounded=1;html=1;");
        assert_eq!(a.geometry.as_ref().unwrap().width, 120.0);
        let b = page.get("b").unwrap();
        assert_eq!(b.label, "B");
        assert_eq!(
            b.metadata,
            vec![("link".to_owned(), "https://example.com".to_owned())]
        );
        let e = page.get("e").unwrap();
        assert_eq!(e.kind, ElementKind::Edge);
        let g = e.geometry.as_ref().unwrap();
        assert!(g.relative);
        assert_eq!(g.points, vec![Point::new(150.0, 5.0)]);
        assert_eq!(g.source_point, Some(Point::new(1.0, 2.0)));
        assert_eq!(page.settings.page_width, Some(850.0));
        assert!(page
            .passthrough
            .contains(&("dx".to_owned(), "5".to_owned())));
    }

    #[test]
    fn reads_inline_page() {
        let file =
            format!(r#"<mxfile host="x"><diagram id="p" name="First">{MODEL}</diagram></mxfile>"#);
        let import = import_str(&file).unwrap();
        assert_eq!(import.document.pages[0].name, "First");
        assert!(import.warnings.is_empty());
        check(&import.document);
    }

    #[test]
    fn reads_bare_model() {
        check(&import_str(MODEL).unwrap().document);
    }

    #[test]
    fn reads_compressed_page() {
        let encoded: String =
            percent_encoding::utf8_percent_encode(MODEL, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        let mut enc =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(encoded.as_bytes()).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap());
        let file = format!(r#"<mxfile><diagram id="p" name="Z">{b64}</diagram></mxfile>"#);
        check(&import_str(&file).unwrap().document);
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            import_str("<html/>"),
            Err(ImportError::UnexpectedRoot(_))
        ));
        // An SVG without a diagram in it.
        assert!(matches!(import_str("<svg/>"), Err(ImportError::NoDiagram)));
        assert!(import_str("<mxfile><diagram>!!!</diagram></mxfile>").is_err());
        assert!(import(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn duplicate_ids_are_reported() {
        let file = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="0"/></root></mxGraphModel>"#;
        let import = import_str(file).unwrap();
        assert_eq!(import.document.pages[0].elements().len(), 1);
        assert_eq!(import.warnings.len(), 1);
    }

    #[test]
    fn a_renamed_bare_model_gains_a_container_for_its_name() {
        let file = r#"<mxGraphModel dx="5"><root><mxCell id="0"/><mxCell id="1" parent="0"/></root></mxGraphModel>"#;
        let mut document = import_str(file).unwrap().document;
        // Untouched, it is written as it was read.
        assert_eq!(export(&document), file);
        document.pages[0].name = "Plan".to_owned();
        let out = export(&document);
        assert!(out.starts_with("<mxfile>"), "{out}");
        let again = import_str(&out).unwrap().document;
        assert_eq!(again.pages[0].name, "Plan");
        assert_eq!(
            again.pages[0].elements().len(),
            document.pages[0].elements().len()
        );
        // And the wrapped form is stable.
        assert_eq!(export(&again), out);
    }
}
