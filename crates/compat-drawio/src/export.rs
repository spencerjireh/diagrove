//! `.drawio` export.
//!
//! The model carries, next to the data the editor interprets, the source text each
//! piece was read from. Export writes that text back wherever the data still says
//! what the text says, and rewrites only what differs:
//!
//! - a cell is read again from its source text; if the result equals the cell in the
//!   model the text is written unchanged, otherwise the differing attributes and
//!   geometry are patched in the text's tree and everything else is kept;
//! - the same holds for the `<mxfile>`, `<diagram>` and `<mxGraphModel>` start tags;
//! - a cell, page or document without source text (made by the editor) is written
//!   from its fields alone, through the same patching code applied to an empty cell.

use std::io::Write;

use base64::Engine;
use diagrove_geom::Point;
use diagrove_model::{Document, ElementKind, Geometry, Page};

use crate::fields::{same_geometry, same_number, same_option, same_point, same_points, same_rect};
use crate::fields::{Attrs, CellFields, DocFields, PageFields};
use crate::raw::{self, Node, Reflow};
use crate::{default_page_name, is_wrapper_name, read_geometry, read_item_lenient, read_settings};
use crate::{CELL_KNOWN, MODEL_KNOWN};

/// How page content is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageEncoding {
    /// Each page as it was read; pages made by the editor are written plain.
    #[default]
    Keep,
    /// Every page as inline XML.
    Plain,
    /// Every page compressed (base64 of raw deflate of URL-encoded XML).
    Compressed,
}

/// Whitespace between elements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// As in the source. Content without source text is written without whitespace.
    #[default]
    Keep,
    /// One element per line, indented by two spaces.
    Pretty,
    /// No whitespace between elements.
    Compact,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportOptions {
    pub pages: PageEncoding,
    pub layout: Layout,
}

/// Writes the document as a `.drawio` file with the default options: every page in
/// the encoding it was read in and whitespace as in the source.
pub fn export(document: &Document) -> String {
    export_with(document, &ExportOptions::default())
}

pub fn export_with(document: &Document, options: &ExportOptions) -> String {
    // Live blocks are written in their file form (06, "File form").
    let with_blocks;
    let document = if document
        .pages
        .iter()
        .any(|p| p.elements().iter().any(diagrove_mermaid::live::is_block))
    {
        with_blocks = Document {
            pages: document
                .pages
                .iter()
                .map(|p| diagrove_mermaid::live::to_file(p).into_owned())
                .collect(),
            ..document.clone()
        };
        &with_blocks
    } else {
        document
    };
    let doc = DocFields::from_model(document);
    let src = &doc.source;

    // A bare <mxGraphModel> file has no container to hold an encoding or a page name,
    // so it stays bare only while its one page keeps the name the reader gave it.
    let bare =
        src.has("#bare") && doc.pages.len() == 1 && doc.pages[0].name == default_page_name(0);
    let body = if bare {
        model_xml(&doc.pages[0], &[])
    } else {
        let mut shell = shell(src.get("#open"), src.get("#close"), "mxfile");
        set_attr_list(&mut shell, |_| true, &doc.attrs);
        let outer_ns = namespaces(&shell);
        let mut body = String::new();
        for (i, page) in doc.pages.iter().enumerate() {
            body.push_str(&page_xml(page, i, &outer_ns, options));
        }
        body.push_str(src.text("#tail"));
        shell.wrap(&body)
    };
    let out = format!("{}{body}{}", src.text("#prolog"), src.text("#epilog"));
    reflow(out, options.layout)
}

fn reflow(xml: String, layout: Layout) -> String {
    let mode = match layout {
        Layout::Keep => return xml,
        Layout::Pretty => Reflow::Pretty,
        Layout::Compact => Reflow::Compact,
    };
    match raw::parse(&xml) {
        Ok(nodes) => raw::reflow(&nodes, mode),
        Err(_) => xml,
    }
}

/// The element for a stored start tag and end tag, or a new one.
fn shell(open: Option<&str>, close: Option<&str>, name: &str) -> raw::Element {
    match open.map(raw::parse_tag) {
        Some(Ok(mut el)) => {
            el.set_end_tag(close);
            el
        }
        _ => raw::Element::new(name),
    }
}

/// Namespace declarations on an element, as attributes.
fn namespaces(el: &raw::Element) -> Attrs {
    el.attrs()
        .iter()
        .filter(|a| a.name == "xmlns" || a.name.starts_with("xmlns:"))
        .map(|a| (a.name.clone(), a.value()))
        .collect()
}

/// Makes the attributes of `el` selected by `managed` equal `desired`: removes the
/// ones not listed, updates changed values and appends new ones. Names that cannot be
/// written, that are not managed, or that repeat are skipped.
fn set_attr_list(el: &mut raw::Element, managed: impl Fn(&str) -> bool, desired: &Attrs) {
    let stale: Vec<String> = el
        .attrs()
        .iter()
        .filter(|a| managed(&a.name) && !desired.iter().any(|(k, _)| *k == a.name))
        .map(|a| a.name.clone())
        .collect();
    for name in stale {
        el.remove_attr(&name);
    }
    let mut done: Vec<&str> = Vec::new();
    for (name, value) in desired {
        if managed(name) && raw::is_name(name) && !done.contains(&name.as_str()) {
            el.set_attr(name, value);
            done.push(name);
        }
    }
}

fn set_opt(el: &mut raw::Element, name: &str, value: Option<&str>) {
    match value {
        Some(v) => el.set_attr(name, v),
        None => el.remove_attr(name),
    }
}

fn number(v: f64) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_owned()
    }
}

fn page_xml(page: &PageFields, index: usize, outer_ns: &Attrs, options: &ExportOptions) -> String {
    let src = &page.source;
    let mut diagram = shell(src.get("#open"), src.get("#close"), "diagram");
    let fresh = !src.has("#open");
    if diagram.attr("id").unwrap_or_default() != page.id {
        diagram.set_attr("id", &page.id);
    }
    if fresh
        || diagram
            .attr("name")
            .unwrap_or_else(|| default_page_name(index))
            != page.name
    {
        diagram.set_attr("name", &page.name);
    }

    let was_compressed = src.has("#compressed");
    let compressed = match options.pages {
        PageEncoding::Keep => was_compressed,
        PageEncoding::Plain => false,
        PageEncoding::Compressed => true,
    };
    let untouched_empty = src.has("#empty")
        && page.cells.is_empty()
        && page.attrs.is_empty()
        && page.settings.is_default();

    let content = if untouched_empty {
        src.text("#model-pre").to_owned()
    } else if compressed {
        // The inner document stands alone: it needs the namespace declarations the
        // container gave an inline model, and can hold no text outside its root.
        let (ns, pre, post) = if was_compressed {
            (
                Attrs::new(),
                src.text("#model-pre").to_owned(),
                src.text("#model-post").to_owned(),
            )
        } else {
            let mut ns = outer_ns.clone();
            ns.extend(namespaces(&diagram));
            (
                ns,
                only_misc(src.text("#model-pre")),
                only_misc(src.text("#model-post")),
            )
        };
        let inner = reflow(
            format!("{pre}{}{post}", model_xml(page, &ns)),
            options.layout,
        );
        // Deflate output depends on the implementation, so a payload that still
        // decodes to this content is written as it was.
        let payload = src.text("#compressed");
        let unchanged = crate::decode_compressed(&raw::decode_text(payload), index)
            .is_ok_and(|original| original == inner);
        format!(
            "{}{}{}",
            src.text("#packed-pre"),
            if unchanged {
                payload.to_owned()
            } else {
                compress(&inner)
            },
            src.text("#packed-post")
        )
    } else if was_compressed {
        // An XML declaration cannot appear inside the container.
        format!(
            "{}{}{}{}{}",
            src.text("#packed-pre"),
            only_misc(src.text("#model-pre")),
            model_xml(page, &[]),
            only_misc(src.text("#model-post")),
            src.text("#packed-post")
        )
    } else {
        format!(
            "{}{}{}",
            src.text("#model-pre"),
            model_xml(page, &[]),
            src.text("#model-post")
        )
    };
    format!("{}{}", src.text("#lead"), diagram.wrap(&content))
}

/// Keeps the comments and processing instructions of a fragment; drops text and the
/// XML declaration.
fn only_misc(fragment: &str) -> String {
    let Ok(nodes) = raw::parse(fragment) else {
        return String::new();
    };
    let kept: Vec<Node> = nodes
        .into_iter()
        .filter(|n| match n {
            Node::Misc(m) => {
                !(m.starts_with("<?xml") && m[5..].starts_with([' ', '\t', '\n', '\r', '?']))
            }
            _ => false,
        })
        .collect();
    raw::to_string(&kept)
}

/// Characters `encodeURIComponent` leaves alone, which is what draw.io applies before
/// deflating.
pub(crate) const URI_COMPONENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn compress(xml: &str) -> String {
    let encoded = percent_encoding::utf8_percent_encode(xml, URI_COMPONENT).to_string();
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing to a Vec cannot fail.
    let _ = enc.write_all(encoded.as_bytes());
    let bytes = enc.finish().unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn model_xml(page: &PageFields, extra_ns: &[(String, String)]) -> String {
    let src = &page.source;
    let fresh = !src.has("#model-open");
    let mut model = shell(
        src.get("#model-open"),
        src.get("#model-close"),
        "mxGraphModel",
    );

    let have = read_settings(&model);
    let want = &page.settings;
    if have.grid != want.grid {
        model.set_attr("grid", flag(want.grid));
    }
    if !same_option(have.page_width, want.page_width) {
        set_opt(
            &mut model,
            "pageWidth",
            want.page_width.map(number).as_deref(),
        );
    }
    if !same_option(have.page_height, want.page_height) {
        set_opt(
            &mut model,
            "pageHeight",
            want.page_height.map(number).as_deref(),
        );
    }
    if have.background != want.background {
        set_opt(&mut model, "background", want.background.as_deref());
    }
    if have.math != want.math {
        model.set_attr("math", flag(want.math));
    }
    if have.shadow != want.shadow {
        model.set_attr("shadow", flag(want.shadow));
    }
    set_attr_list(&mut model, |n| !MODEL_KNOWN.contains(&n), &page.attrs);
    for (name, value) in extra_ns {
        if !model.has_attr(name) {
            model.set_attr(name, value);
        }
    }

    let mut body = src.text("#root-pre").to_owned();
    if fresh || src.has("#root-open") || !page.cells.is_empty() {
        let root = shell(src.get("#root-open"), src.get("#root-close"), "root");
        let mut cells = String::new();
        for cell in &page.cells {
            cells.push_str(&cell.text.lead);
            cells.push_str(&cell_xml(cell));
        }
        cells.push_str(src.text("#root-tail"));
        body.push_str(&root.wrap(&cells));
    } else {
        body.push_str(src.text("#root-tail"));
    }
    body.push_str(src.text("#model-tail"));
    model.wrap(&body)
}

/// The cells of a page as they are written inside `<root>`.
fn cells_text(page: &Page) -> String {
    let mut out = String::new();
    for e in page.elements() {
        let cell = CellFields::from_model(e);
        out.push_str(&cell.text.lead);
        out.push_str(&cell_xml(&cell));
    }
    out
}

/// A block read from a file keeps the source text of its generated cells
/// (`live::RETAINED`) so that the file is written back as it was. When that text is
/// what the writer gives without it, as in a file written with the default layout, it
/// is dropped: the document then holds nothing of the generated cells.
pub(crate) fn forget_plain_generated(page: &mut Page) {
    use diagrove_mermaid::live;
    let retains = |e: &diagrove_model::Element| {
        live::is_block(e) && e.passthrough.iter().any(|(k, _)| k == live::RETAINED)
    };
    if !page.elements().iter().any(retains) {
        return;
    }
    let mut plain = page.clone();
    let ids: Vec<String> = page
        .elements()
        .iter()
        .filter(|e| retains(e))
        .map(|e| e.id.clone())
        .collect();
    for id in &ids {
        if let Some(e) = plain.get_mut(id) {
            e.passthrough.retain(|(k, _)| k != live::RETAINED);
        }
    }
    if cells_text(&live::to_file(page)) == cells_text(&live::to_file(&plain)) {
        *page = plain;
    }
}

fn flag(on: bool) -> &'static str {
    if on {
        "1"
    } else {
        "0"
    }
}

fn cell_xml(cell: &CellFields) -> String {
    let parsed = cell.text.raw.as_deref().and_then(|text| {
        let mut nodes = raw::parse(text).ok()?;
        match (nodes.pop(), nodes.is_empty()) {
            (Some(Node::Element(el)), true) => Some(el),
            _ => None,
        }
    });
    let item = match (parsed, &cell.text.raw) {
        (Some(el), Some(text)) => {
            if read_item_lenient(&el).as_ref() == Some(cell) && el_has_id(&el) {
                return text.clone();
            }
            el
        }
        _ => raw::Element::new("mxCell"),
    };
    let mut out = String::new();
    patch(item, cell).write(&mut out);
    out
}

fn el_has_id(item: &raw::Element) -> bool {
    item.has_attr("id") || item.child("mxCell").is_some_and(|c| c.has_attr("id"))
}

fn first_cell(wrapper: &mut raw::Element) -> Option<&mut raw::Element> {
    wrapper.children.iter_mut().find_map(|n| match n {
        Node::Element(e) if e.local_name() == "mxCell" => Some(e),
        _ => None,
    })
}

/// Changes `item` (an `<mxCell>`, or a wrapper holding one) until it reads as `want`.
/// Attributes, children and text the cell data does not cover are left alone.
fn patch(mut item: raw::Element, want: &CellFields) -> raw::Element {
    // A wrapper is needed for custom properties even if none was asked for.
    let want_wrapper = want
        .wrapper
        .clone()
        .filter(|n| is_wrapper_name(n))
        .or_else(|| (!want.metadata.is_empty()).then(|| "object".to_owned()));
    let has_wrapper = item.local_name() != "mxCell" && item.child("mxCell").is_some();
    match (has_wrapper, &want_wrapper) {
        (true, None) => {
            // Unwrap: the cell takes over the ID and label below.
            let at = item
                .children
                .iter()
                .position(|n| matches!(n, Node::Element(e) if e.local_name() == "mxCell"));
            if let Some(Node::Element(cell)) = at.map(|i| item.children.remove(i)) {
                item = cell;
            }
        }
        (false, Some(name)) => {
            if item.local_name() != "mxCell" {
                item = raw::Element::new("mxCell");
            }
            // The wrapper carries the ID and label.
            item.remove_attr("id");
            item.remove_attr("value");
            let mut wrapper = raw::Element::new(name);
            wrapper.children.push(Node::Element(item));
            item = wrapper;
        }
        (true, Some(name)) => {
            if item.local_name() != name {
                let prefix = item.name.rsplit_once(':').map(|(p, _)| p.to_owned());
                item.rename(&prefix.map_or_else(|| name.clone(), |p| format!("{p}:{name}")));
            }
        }
        (false, None) => {
            if item.local_name() != "mxCell" {
                item = raw::Element::new("mxCell");
            }
        }
    }

    let have = read_item_lenient(&item).unwrap_or_else(CellFields::blank);
    let wrapped = want_wrapper.is_some();
    if wrapped {
        // Label before ID, as draw.io writes wrappers.
        if have.label != want.label {
            item.set_attr("label", &want.label);
        }
        if have.metadata != want.metadata {
            set_attr_list(&mut item, |n| n != "id" && n != "label", &want.metadata);
            // A live block's source stands directly after its `mermaid` attribute
            // (06, "File form"), also when the cell had other attributes before.
            item.move_attr_after(diagrove_mermaid::live::SOURCE, diagrove_mermaid::ROLE);
        }
        if have.id != want.id || !el_has_id(&item) {
            item.set_attr("id", &want.id);
        }
    }
    let Some(cell) = (if wrapped {
        first_cell(&mut item)
    } else {
        Some(&mut item)
    }) else {
        return item;
    };

    if !wrapped {
        if have.id != want.id || !cell.has_attr("id") {
            cell.set_attr("id", &want.id);
        }
        if have.label != want.label {
            cell.set_attr("value", &want.label);
        }
    }
    if have.style != want.style {
        if want.style.is_empty() {
            cell.remove_attr("style");
        } else {
            cell.set_attr("style", &want.style);
        }
    }
    if have.kind != want.kind {
        match want.kind {
            ElementKind::Shape => {
                cell.remove_attr("edge");
                cell.set_attr("vertex", "1");
            }
            ElementKind::Edge => {
                cell.remove_attr("vertex");
                cell.set_attr("edge", "1");
            }
            ElementKind::Structural => {
                cell.remove_attr("vertex");
                cell.remove_attr("edge");
            }
        }
    }
    if have.connectable != want.connectable {
        set_opt(cell, "connectable", (!want.connectable).then_some("0"));
    }
    if have.visible != want.visible {
        set_opt(cell, "visible", (!want.visible).then_some("0"));
    }
    if have.collapsed != want.collapsed {
        set_opt(cell, "collapsed", want.collapsed.then_some("1"));
    }
    if have.parent != want.parent {
        set_opt(cell, "parent", want.parent.as_deref());
    }
    if have.source != want.source {
        set_opt(cell, "source", want.source.as_deref());
    }
    if have.target != want.target {
        set_opt(cell, "target", want.target.as_deref());
    }
    if have.attrs != want.attrs {
        set_attr_list(cell, |n| !CELL_KNOWN.contains(&n), &want.attrs);
    }
    if !same_geometry(have.geometry.as_ref(), want.geometry.as_ref()) {
        patch_geometry(cell, want.geometry.as_ref());
    }
    item
}

fn is_named(node: &Node, local_name: &str, role: Option<&str>) -> bool {
    matches!(node, Node::Element(e)
        if e.local_name() == local_name
            && role.is_none_or(|r| e.attr("as").as_deref() == Some(r)))
}

fn point(p: Point, role: Option<&str>) -> Node {
    let mut el = raw::Element::new("mxPoint");
    // draw.io leaves out coordinates that are zero.
    if !same_number(p.x, 0.0) {
        el.set_attr("x", &number(p.x));
    }
    if !same_number(p.y, 0.0) {
        el.set_attr("y", &number(p.y));
    }
    if let Some(role) = role {
        el.set_attr("as", role);
    }
    Node::Element(el)
}

fn patch_geometry(cell: &mut raw::Element, want: Option<&Geometry>) {
    let Some(want) = want else {
        cell.children.retain(|n| !is_named(n, "mxGeometry", None));
        return;
    };
    // draw.io writes the children of a new geometry in one order; the children
    // added to a geometry that is there go after the ones it has.
    let fresh = cell.child("mxGeometry").is_none();
    if fresh {
        cell.children
            .push(Node::Element(raw::Element::new("mxGeometry")));
    }
    let Some(geo) = cell.children.iter_mut().find_map(|n| match n {
        Node::Element(e) if e.local_name() == "mxGeometry" => Some(e),
        _ => None,
    }) else {
        return;
    };
    let have = read_geometry(geo);
    for (name, have, want) in [
        ("x", have.x, want.x),
        ("y", have.y, want.y),
        ("width", have.width, want.width),
        ("height", have.height, want.height),
    ] {
        if !same_number(have, want) {
            geo.set_attr(name, &number(want));
        }
    }
    if have.relative != want.relative {
        set_opt(geo, "relative", want.relative.then_some("1"));
    }
    if !geo.has_attr("as") {
        geo.set_attr("as", "geometry");
    }
    if !same_rect(have.alternate_bounds, want.alternate_bounds) {
        put_child(
            geo,
            fresh,
            GeoChild::AlternateBounds,
            want.alternate_bounds.map(|r| {
                let mut el = raw::Element::new("mxRectangle");
                for (name, v) in [
                    ("x", r.x),
                    ("y", r.y),
                    ("width", r.width),
                    ("height", r.height),
                ] {
                    // draw.io leaves out values that are zero.
                    if !same_number(v, 0.0) {
                        el.set_attr(name, &number(v));
                    }
                }
                el.set_attr("as", "alternateBounds");
                Node::Element(el)
            }),
        );
    }
    if !same_points(&have.points, &want.points) {
        put_child(
            geo,
            fresh,
            GeoChild::Points,
            (!want.points.is_empty()).then(|| {
                let mut array = raw::Element::new("Array");
                array.set_attr("as", "points");
                array.children = want.points.iter().map(|p| point(*p, None)).collect();
                Node::Element(array)
            }),
        );
    }
    for (child, have, want) in [
        (GeoChild::SourcePoint, have.source_point, want.source_point),
        (GeoChild::TargetPoint, have.target_point, want.target_point),
        (GeoChild::Offset, have.offset, want.offset),
    ] {
        if !same_point(have, want) {
            put_child(
                geo,
                fresh,
                child,
                want.map(|p| point(p, Some(child.role()))),
            );
        }
    }
}

/// The children of `<mxGeometry>` the model holds, in the order draw.io writes them
/// for a new geometry.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum GeoChild {
    AlternateBounds,
    Points,
    SourcePoint,
    TargetPoint,
    Offset,
}

impl GeoChild {
    const ALL: [GeoChild; 5] = [
        GeoChild::AlternateBounds,
        GeoChild::Points,
        GeoChild::SourcePoint,
        GeoChild::TargetPoint,
        GeoChild::Offset,
    ];

    fn role(self) -> &'static str {
        match self {
            GeoChild::AlternateBounds => "alternateBounds",
            GeoChild::Points => "points",
            GeoChild::SourcePoint => "sourcePoint",
            GeoChild::TargetPoint => "targetPoint",
            GeoChild::Offset => "offset",
        }
    }

    fn element(self) -> &'static str {
        match self {
            GeoChild::AlternateBounds => "mxRectangle",
            GeoChild::Points => "Array",
            _ => "mxPoint",
        }
    }

    fn of(node: &Node) -> Option<GeoChild> {
        GeoChild::ALL
            .into_iter()
            .find(|c| is_named(node, c.element(), Some(c.role())))
    }
}

/// Replaces the child `which` of a geometry with `node`, or removes it for `None`.
/// A child that is there is replaced where it stands; a new one goes at the end,
/// or, in a `fresh` geometry, before the first child that draw.io writes after it.
fn put_child(geo: &mut raw::Element, fresh: bool, which: GeoChild, node: Option<Node>) {
    let at = geo
        .children
        .iter()
        .position(|n| GeoChild::of(n) == Some(which));
    geo.children.retain(|n| GeoChild::of(n) != Some(which));
    let Some(node) = node else { return };
    let at = at.unwrap_or_else(|| {
        geo.children
            .iter()
            .position(|n| fresh && GeoChild::of(n).is_some_and(|c| c > which))
            .unwrap_or(geo.children.len())
    });
    geo.children.insert(at.min(geo.children.len()), node);
}
