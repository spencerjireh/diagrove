//! The comparison at the centre of the edit judge: an editor's output against
//! the expected file, with every difference placed inside or outside the edit.
//!
//! The edit's *footprint* is where the expected file differs from the source
//! under the round-trip equivalence: attribute by attribute, and element by
//! element for what the edit adds or removes. A difference between the output
//! and the expected file inside the footprint means the edit was not made as
//! draw.io makes it; one outside means the editor changed something the edit
//! does not touch.

use std::collections::{BTreeMap, BTreeSet};

use crate::roundtrip::xml::{
    compare_trees, decimal, key, known_attributes, parse_bytes, shorten, Class, Difference,
    Element, Kind, Node, Tree, VOCABULARY,
};
use crate::roundtrip::Check;

use super::expect::{
    attribute, cells_of, cells_of_mut, child, child_mut, file, file_mut, is, is_cell, is_page,
    is_wrapper, name, FILE_STAMPS,
};

/// A path as the comparison reports it, without the page numbers it adds when
/// two page lists line up.
pub(crate) fn canonical(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(at) = rest.find(" (page ") {
        let after = &rest[at + 7..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && after[digits..].starts_with(')') {
            out.push_str(&rest[..at]);
            rest = &after[digits + 1..];
        } else {
            out.push_str(&rest[..at + 7]);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Where an edit changes its file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Footprint {
    /// Attributes whose value changes or which appear or disappear.
    attributes: BTreeSet<String>,
    /// Elements added or removed: the parent's path and the element's key.
    elements: BTreeSet<(String, String)>,
    /// Parents under which elements are added, removed or reordered.
    parents: BTreeSet<String>,
    /// Elements the edit adds; everything below them belongs to the edit.
    added: Vec<String>,
    /// Pages whose storage form changes.
    forms: BTreeSet<String>,
}

fn named(detail: &str) -> Option<&str> {
    detail
        .strip_prefix("added: ")
        .or_else(|| detail.strip_prefix("missing: "))
}

impl Footprint {
    pub fn of(differences: &[Difference]) -> Self {
        let mut f = Footprint::default();
        for d in differences {
            let path = canonical(&d.path);
            match d.kind {
                Kind::AttributeMissing | Kind::AttributeAdded | Kind::AttributeValue => {
                    f.attributes.insert(path);
                }
                Kind::ElementMissing | Kind::ElementAdded => {
                    if let Some(key) = named(&d.detail) {
                        if d.kind == Kind::ElementAdded {
                            f.added.push(format!("{path}/{key}"));
                        }
                        f.elements.insert((path.clone(), key.to_owned()));
                    }
                    f.parents.insert(path);
                }
                Kind::Order => {
                    f.parents.insert(path);
                }
                Kind::PageForm => {
                    f.forms.insert(path);
                }
                Kind::Text | Kind::Comment | Kind::Instruction | Kind::Unparseable => {}
            }
        }
        f
    }

    pub fn is_empty(&self) -> bool {
        self.attributes.is_empty()
            && self.elements.is_empty()
            && self.parents.is_empty()
            && self.forms.is_empty()
    }

    /// The number of places the edit changes.
    pub fn len(&self) -> usize {
        self.attributes.len() + self.elements.len() + self.forms.len()
    }

    fn under_added(&self, path: &str) -> bool {
        self.added.iter().any(|a| {
            path.strip_prefix(a.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    /// Whether an attribute (by its path) is one the edit changes.
    pub(crate) fn has_attribute(&self, path: &str) -> bool {
        self.attributes.contains(path) || self.under_added(path)
    }

    /// Whether `path` is at or below an element the edit adds or removes.
    pub(crate) fn within_changed_element(&self, path: &str) -> bool {
        self.elements.iter().any(|(p, k)| {
            path.strip_prefix(&format!("{p}/{k}"))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    /// Whether anything at or below `path` is changed by the edit.
    pub(crate) fn touches(&self, path: &str) -> bool {
        let below = |p: &str| {
            p.strip_prefix(path)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        self.under_added(path)
            || self.attributes.iter().any(|p| below(p))
            || self.parents.iter().any(|p| below(p))
            || self.forms.iter().any(|p| below(p))
            || self
                .elements
                .iter()
                .any(|(p, k)| below(&format!("{p}/{k}")))
    }

    /// Whether a difference between output and expected file lies in the edit.
    pub fn covers(&self, d: &Difference) -> bool {
        let path = canonical(&d.path);
        if self.under_added(&path) {
            return true;
        }
        match d.kind {
            Kind::AttributeMissing | Kind::AttributeAdded | Kind::AttributeValue => {
                self.attributes.contains(&path)
            }
            // An element the output lacks belongs to the edit only if the edit
            // is what adds or removes it. An element the output has too many
            // of belongs to the edit wherever the edit adds or removes
            // elements: it is then the edit made wrongly.
            Kind::ElementMissing => {
                named(&d.detail).is_some_and(|key| self.elements.contains(&(path, key.to_owned())))
            }
            Kind::ElementAdded => {
                self.parents.contains(&path)
                    || named(&d.detail)
                        .is_some_and(|key| self.elements.contains(&(path, key.to_owned())))
            }
            Kind::Order => self.parents.contains(&path),
            Kind::PageForm => self.forms.contains(&path),
            Kind::Text | Kind::Comment | Kind::Instruction | Kind::Unparseable => false,
        }
    }
}

/// Calls `f` with the path and the element, for every element, parents first.
/// Paths are built as the comparison builds them.
pub(crate) fn visit(nodes: &mut [Node], path: &str, f: &mut dyn FnMut(&str, &mut Element)) {
    for node in nodes {
        let here = match node {
            Node::Element(_) => format!("{path}/{}", shorten(&key(node))),
            _ => continue,
        };
        if let Node::Element(e) = node {
            f(&here, e);
            visit(&mut e.children, &here, f);
        }
    }
}

fn strip_stamps(tree: &mut Tree) {
    if let Ok(root) = file_mut(tree) {
        for stamp in FILE_STAMPS {
            root.attributes.remove(&name(stamp));
        }
    }
}

fn page_ids(tree: &Tree) -> Vec<String> {
    file(tree).map_or_else(
        |_| Vec::new(),
        |root| {
            root.children
                .iter()
                .filter(|n| is_page(n))
                .map(|n| match n {
                    Node::Element(e) => attribute(e, "id").unwrap_or("").to_owned(),
                    _ => String::new(),
                })
                .collect()
        },
    )
}

fn page<'a>(tree: &'a Tree, id: &str) -> Option<&'a Element> {
    file(tree).ok()?.children.iter().find_map(|n| match n {
        Node::Element(e) if is_page(n) && attribute(e, "id") == Some(id) => Some(e),
        _ => None,
    })
}

fn page_mut<'a>(tree: &'a mut Tree, id: &str) -> Option<&'a mut Element> {
    file_mut(tree)
        .ok()?
        .children
        .iter_mut()
        .find_map(|n| match n {
            Node::Element(e) if is(e, "diagram") && attribute(e, "id") == Some(id) => Some(e),
            _ => None,
        })
}

fn cell_ids(page: Option<&Element>) -> Vec<String> {
    page.and_then(cells_of).map_or_else(Vec::new, |root| {
        root.children
            .iter()
            .filter(|n| is_cell(n))
            .map(|n| match n {
                Node::Element(e) => attribute(e, "id").unwrap_or("").to_owned(),
                _ => String::new(),
            })
            .collect()
    })
}

/// Ids of created pages and cells are the editor's to choose when the script
/// leaves them open. The output's new ids are renamed to the expected file's,
/// in document order, in `id`, `parent`, `source` and `target`.
fn rename_generated(output: &mut Tree, expected: &Tree, source: &Tree) {
    let old_pages = page_ids(source);
    let fresh = |ids: Vec<String>, old: &[String]| -> Vec<String> {
        ids.into_iter().filter(|i| !old.contains(i)).collect()
    };
    let new_x = fresh(page_ids(expected), &old_pages);
    let new_o = fresh(page_ids(output), &old_pages);
    if new_x.len() == new_o.len() {
        for (from, to) in new_o.iter().zip(&new_x) {
            if let Some(p) = page_mut(output, from) {
                p.attributes.insert(name("id"), to.clone());
            }
        }
    }
    for id in page_ids(expected) {
        let old_cells = cell_ids(page(source, &id));
        let new_x = fresh(cell_ids(page(expected, &id)), &old_cells);
        let new_o = fresh(cell_ids(page(output, &id)), &old_cells);
        if new_x.len() != new_o.len() || new_x == new_o {
            continue;
        }
        let map: BTreeMap<&str, &str> = new_o
            .iter()
            .map(String::as_str)
            .zip(new_x.iter().map(String::as_str))
            .collect();
        let Some(root) = page_mut(output, &id).and_then(cells_of_mut) else {
            continue;
        };
        let rename = |e: &mut Element, attributes: &[&str]| {
            for a in attributes {
                if let Some(v) = e.attributes.get_mut(&name(a)) {
                    if let Some(to) = map.get(v.as_str()) {
                        *v = (*to).to_owned();
                    }
                }
            }
        };
        for node in &mut root.children {
            let Node::Element(cell) = node else { continue };
            rename(cell, &["id", "parent", "source", "target"]);
            if let Some(inner) = child_mut(cell, "mxCell") {
                rename(inner, &["parent", "source", "target"]);
            }
        }
    }
}

/// A wrapper the edit creates may be `UserObject` or `object`: draw.io itself
/// creates either, depending on which of its dialogs made the edit. The
/// output's wrapper takes the expected file's element name.
fn align_created_wrappers(output: &mut Tree, expected: &Tree, source: &Tree) {
    for id in page_ids(expected) {
        let Some(x_root) = page(expected, &id).and_then(cells_of) else {
            continue;
        };
        let wrapped_in_source: Vec<String> =
            page(source, &id)
                .and_then(cells_of)
                .map_or_else(Vec::new, |root| {
                    root.children
                        .iter()
                        .filter_map(|n| match n {
                            Node::Element(e) if is_wrapper(e) => {
                                attribute(e, "id").map(str::to_owned)
                            }
                            _ => None,
                        })
                        .collect()
                });
        let created: Vec<(String, String)> = x_root
            .children
            .iter()
            .filter_map(|n| match n {
                Node::Element(e) if is_wrapper(e) => {
                    let cell = attribute(e, "id")?.to_owned();
                    (!wrapped_in_source.contains(&cell)).then(|| (cell, e.name.local.clone()))
                }
                _ => None,
            })
            .collect();
        let Some(o_root) = page_mut(output, &id).and_then(cells_of_mut) else {
            continue;
        };
        for node in &mut o_root.children {
            let Node::Element(e) = node else { continue };
            if !is_wrapper(e) {
                continue;
            }
            let own = attribute(e, "id").map(str::to_owned);
            if let Some((_, wrapper)) = created.iter().find(|(c, _)| Some(c) == own.as_ref()) {
                e.name.local.clone_from(wrapper);
            }
        }
    }
}

/// A page the edit creates has no source to be faithful to. Its view settings
/// (grid, page size and the rest of `mxGraphModel`'s attributes) are the
/// editor's defaults, and whether it is stored compressed is the editor's
/// choice; neither is compared.
fn align_created_pages(output: &mut Tree, expected: &Tree, source: &Tree) {
    let old = page_ids(source);
    for id in page_ids(expected) {
        if old.contains(&id) {
            continue;
        }
        let (Some(x), Some(o)) = (page(expected, &id).cloned(), page_mut(output, &id)) else {
            continue;
        };
        if o.form.is_some() && x.form.is_some() && child(o, "mxGraphModel").is_some() {
            o.form = x.form;
        }
        if let (Some(xm), Some(om)) = (child(&x, "mxGraphModel"), child_mut(o, "mxGraphModel")) {
            om.attributes.clone_from(&xm.attributes);
        }
    }
}

/// `style` with every number that is within `limit` of the number at the same
/// key of `wanted` written as `wanted` writes it, and how many were.
fn near_style(style: &str, wanted: &str, limit: f64) -> (String, usize) {
    let reference: BTreeMap<&str, &str> = wanted
        .split(';')
        .filter_map(|item| item.split_once('='))
        .collect();
    let mut count = 0;
    let items: Vec<String> = style
        .split(';')
        .map(|item| {
            let Some((k, v)) = item.split_once('=') else {
                return item.to_owned();
            };
            match (
                decimal(v),
                reference.get(k).and_then(|w| decimal(w).map(|n| (n, *w))),
            ) {
                (Some(x), Some((y, spelled))) if v != spelled && (x - y).abs() <= limit => {
                    count += 1;
                    format!("{k}={spelled}")
                }
                _ => item.to_owned(),
            }
        })
        .collect();
    (items.join(";"), count)
}

fn clean_style(style: &str) -> String {
    style
        .split(';')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(";")
}

/// How far a coordinate the edit writes may be from draw.io's. Two programs
/// that compute the same point (where an edge meets a shape, say) differ in the
/// last digits of a 64-bit float; this is far above that and far below anything
/// a render shows. Provisional until the owner sets it from a baseline (D20).
pub const COORDINATE_TOLERANCE: f64 = 1e-6;

/// The tolerances of one judge, applied only where the edit writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// How far a coordinate (`x`, `y`, `width`, `height` of a geometry,
    /// rectangle or point) may be from the expected one.
    pub coordinate: f64,
    /// How far a number in a style value the edit writes (`rotation=30.5`,
    /// `exitX=0.25`) may be from the expected one; `None` compares style
    /// values as text.
    pub style_number: Option<f64>,
}

/// The edit judge's tolerances (docs/specs/12-evals.md, E6).
pub const EDIT_TOLERANCE: Tolerance = Tolerance {
    coordinate: COORDINATE_TOLERANCE,
    style_number: None,
};

fn is_coordinate(element: &str, attribute: &str) -> bool {
    matches!(element, "mxGeometry" | "mxRectangle" | "mxPoint")
        && matches!(attribute, "x" | "y" | "width" | "height")
}

/// Where the edit changes an attribute, two spellings of the same state are
/// equal: a default written out or left out, a style with or without empty
/// segments, and a coordinate (or, where the tolerance says so, a number in a
/// style) within the tolerance of the expected
/// one. Both files are brought to one spelling at those attributes only.
/// `reference` holds the expected file's values by path when the output
/// is normalised. Returns how many attributes were respelled.
fn normalise_edited(
    tree: &mut Tree,
    footprint: &Footprint,
    reference: Option<&BTreeMap<String, String>>,
    values: &mut BTreeMap<String, String>,
    tolerance: &Tolerance,
) -> usize {
    let mut count = 0;
    visit(&mut tree.nodes, "", &mut |path, e| {
        if e.name.namespace.is_some() || !VOCABULARY.contains(&e.name.local.as_str()) {
            return;
        }
        let element = e.name.local.clone();
        let names: Vec<_> = e
            .attributes
            .keys()
            .filter(|n| n.namespace.is_none())
            .cloned()
            .collect();
        for n in names {
            let at = format!("{path}/@{}", n.local);
            if !footprint.has_attribute(&at) {
                continue;
            }
            let Some(value) = e.attributes.get_mut(&n) else {
                continue;
            };
            if element == "mxCell" && n.local == "style" {
                let cleaned = clean_style(value);
                if cleaned != *value {
                    *value = cleaned;
                    count += 1;
                }
                if let Some(limit) = tolerance.style_number {
                    if let Some(wanted) = reference.and_then(|r| r.get(&at)) {
                        let (near, respelled) = near_style(value, wanted, limit);
                        if respelled > 0 {
                            *value = near;
                            count += respelled;
                        }
                    }
                }
                values.insert(at, value.clone());
                if value.is_empty() {
                    e.attributes.remove(&n);
                    count += 1;
                }
                continue;
            }
            if is_coordinate(&element, &n.local) {
                if let Some(number) = decimal(value) {
                    match reference.and_then(|r| r.get(&at)).and_then(|w| decimal(w)) {
                        Some(wanted)
                            if number != wanted
                                && (number - wanted).abs() <= tolerance.coordinate =>
                        {
                            *value = format!("{wanted}");
                            count += 1;
                        }
                        _ => {}
                    }
                    values.insert(at.clone(), value.clone());
                }
            }
            let default = match (element.as_str(), n.local.as_str()) {
                ("mxCell", "visible" | "connectable") => value == "1",
                ("mxCell", "collapsed") => value == "0",
                ("mxCell", "value" | "style") | ("UserObject" | "object", "label") => {
                    value.is_empty()
                }
                ("mxGeometry", "relative") => value == "0",
                (el, a) if is_coordinate(el, a) => decimal(value) == Some(0.0),
                _ => false,
            };
            if default {
                e.attributes.remove(&n);
                count += 1;
            }
        }
    });
    count
}

/// A difference and whether it lies inside the edit's footprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub inside: bool,
    pub difference: Difference,
}

/// The result of judging one output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// The edited places equal the expected ones.
    pub edit: Check,
    /// Nothing outside the edit changed.
    pub outside: Check,
    pub differences: Vec<Placed>,
    /// Places the edit changes in the source.
    pub footprint: usize,
    pub respelled_numbers: usize,
    /// Attributes of the output respelled under the tolerances for edited
    /// attributes (defaults and style separators).
    pub respelled_edits: usize,
}

impl Verdict {
    pub fn count(&self, inside: bool, class: Class) -> usize {
        self.differences
            .iter()
            .filter(|p| p.inside == inside && p.difference.class == class)
            .count()
    }
}

fn describe(differences: &[&Difference]) -> String {
    let core = differences
        .iter()
        .filter(|d| d.class == Class::Core)
        .count();
    let first = differences[0];
    format!(
        "{core} core and {} passthrough difference(s); first: {} at {}: {}",
        differences.len() - core,
        first.kind.label(),
        if first.path.is_empty() {
            "the document"
        } else {
            &first.path
        },
        first.detail
    )
}

/// The source, the expected file and the footprint of a case, parsed once.
#[derive(Clone, Debug)]
pub struct Material {
    pub source: Tree,
    pub expected: Tree,
    pub footprint: Footprint,
}

impl Material {
    pub fn new(source: &[u8], expected: &[u8]) -> Result<Self, String> {
        let mut source = parse_bytes(source).map_err(|e| format!("the source is {e}"))?;
        let mut expected =
            parse_bytes(expected).map_err(|e| format!("the expected file is {e}"))?;
        strip_stamps(&mut source);
        strip_stamps(&mut expected);
        let footprint = Footprint::of(&compare_trees(&source, &expected).differences);
        Ok(Self {
            source,
            expected,
            footprint,
        })
    }
}

/// Judges an editor's output for one case. `generated_ids` says the script
/// left ids of created pages or cells to the editor.
pub fn judge(material: &Material, output: &[u8], generated_ids: bool) -> Verdict {
    judge_with(material, output, generated_ids, &EDIT_TOLERANCE)
}

/// [`judge`] with other tolerances.
pub fn judge_with(
    material: &Material,
    output: &[u8],
    generated_ids: bool,
    tolerance: &Tolerance,
) -> Verdict {
    let footprint = &material.footprint;
    let mut verdict = Verdict {
        edit: Check::Pass,
        outside: Check::Pass,
        differences: Vec::new(),
        footprint: footprint.len(),
        respelled_numbers: 0,
        respelled_edits: 0,
    };
    let mut out = match parse_bytes(output) {
        Ok(tree) => tree,
        Err(e) => {
            let reason = format!("the output is {e}");
            verdict.edit = Check::Fail(reason.clone());
            verdict.outside = Check::Fail(reason.clone());
            verdict.differences.push(Placed {
                inside: false,
                difference: Difference {
                    class: Class::Core,
                    kind: Kind::Unparseable,
                    path: String::new(),
                    detail: reason,
                },
            });
            return verdict;
        }
    };
    strip_stamps(&mut out);
    if generated_ids {
        rename_generated(&mut out, &material.expected, &material.source);
    }
    align_created_wrappers(&mut out, &material.expected, &material.source);
    align_created_pages(&mut out, &material.expected, &material.source);
    let mut expected = material.expected.clone();
    let mut values = BTreeMap::new();
    normalise_edited(&mut expected, footprint, None, &mut values, tolerance);
    verdict.respelled_edits = normalise_edited(
        &mut out,
        footprint,
        Some(&values),
        &mut BTreeMap::new(),
        tolerance,
    );

    let comparison = compare_trees(&expected, &out);
    verdict.respelled_numbers = comparison.respelled_numbers;
    verdict.differences = comparison
        .differences
        .into_iter()
        .map(|difference| Placed {
            inside: footprint.covers(&difference),
            difference,
        })
        .collect();
    let side = |inside: bool| -> Vec<&Difference> {
        verdict
            .differences
            .iter()
            .filter(|p| p.inside == inside)
            .map(|p| &p.difference)
            .collect()
    };
    let (inside, outside) = (side(true), side(false));
    if !inside.is_empty() {
        verdict.edit = Check::Fail(describe(&inside));
    }
    if !outside.is_empty() {
        verdict.outside = Check::Fail(describe(&outside));
    }
    verdict
}

/// Whether an attribute is one the format does not define on its element.
pub(crate) fn is_passthrough_attribute(e: &Element, local: &str) -> bool {
    e.name.namespace.is_none()
        && VOCABULARY.contains(&e.name.local.as_str())
        && !is_wrapper(e)
        && !known_attributes(&e.name.local).contains(&local)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(cells: &str) -> String {
        format!(
            r#"<mxfile host="x" modified="then"><diagram id="p" name="P"><mxGraphModel grid="1"><root><mxCell id="0"/><mxCell id="1" parent="0"/>{cells}</root></mxGraphModel></diagram></mxfile>"#
        )
    }

    const A: &str = r#"<mxCell id="a" value="A" style="x=1" vertex="1" parent="1" keep="k"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell>"#;
    const B: &str = r#"<mxCell id="b" value="B" vertex="1" parent="1" keep="k"><mxGeometry x="200" y="20" width="80" height="40" as="geometry"/></mxCell>"#;

    fn verdict(source: &str, expected: &str, output: &str, generated: bool) -> Verdict {
        let m = Material::new(source.as_bytes(), expected.as_bytes()).unwrap();
        judge(&m, output.as_bytes(), generated)
    }

    #[test]
    fn the_expected_file_passes_and_the_source_fails_the_edit_only() {
        let source = file(&format!("{A}{B}"));
        let expected = file(&format!("{}{B}", A.replace(r#"x="10""#, r#"x="30""#)));
        let v = verdict(&source, &expected, &expected, false);
        assert_eq!((&v.edit, &v.outside), (&Check::Pass, &Check::Pass));
        assert_eq!(v.footprint, 1);
        let v = verdict(&source, &expected, &source, false);
        assert!(v.edit.failed() && !v.outside.failed());
        // The stamps draw.io rewrites on save are not compared.
        let stamped = expected
            .replace("then", "now")
            .replace("host=\"x\"", "host=\"y\" etag=\"e\"");
        assert!(!verdict(&source, &expected, &stamped, false).edit.failed());
    }

    #[test]
    fn a_change_elsewhere_is_outside_the_edit() {
        let source = file(&format!("{A}{B}"));
        let expected = file(&format!("{}{B}", A.replace(r#"x="10""#, r#"x="30""#)));
        let lossy = expected.replacen(r#" keep="k""#, "", 2);
        let v = verdict(&source, &expected, &lossy, false);
        assert!(!v.edit.failed() && v.outside.failed());
        assert_eq!(v.count(false, Class::Passthrough), 2);
        let wrong = file(&format!("{A}{}", B.replace(r#"x="200""#, r#"x="220""#)));
        let v = verdict(&source, &expected, &wrong, false);
        assert!(v.edit.failed() && v.outside.failed());
        assert_eq!(v.count(false, Class::Core), 1);
    }

    #[test]
    fn defaults_and_style_separators_are_free_where_the_edit_writes_them() {
        let source = file(&format!("{A}{B}"));
        let expected = file(&format!(
            "{}{B}",
            A.replace(r#"x="10" y="20""#, r#"y="20""#)
                .replace("x=1", "x=1;y=2;")
        ));
        let spelled = expected
            .replace(r#"<mxGeometry y="20""#, r#"<mxGeometry x="0" y="20""#)
            .replace("x=1;y=2;", "x=1;y=2");
        let v = verdict(&source, &expected, &spelled, false);
        assert_eq!((&v.edit, &v.outside), (&Check::Pass, &Check::Pass));
        assert_eq!(v.respelled_edits, 1);
        // The same respelling on a cell the edit does not touch is a change.
        let elsewhere = expected.replace(r#"value="B" vertex"#, r#"value="B" style="" vertex"#);
        assert!(verdict(&source, &expected, &elsewhere, false)
            .outside
            .failed());
        // A coordinate the edit writes may differ in the last digits, not more.
        let third = |x: &str| {
            expected.replace(
                r#"<mxGeometry y="20""#,
                &format!(r#"<mxGeometry x="{x}" y="20""#),
            )
        };
        let v = verdict(
            &source,
            &third("113.33333333333326"),
            &third("113.33333333333333"),
            false,
        );
        assert_eq!((&v.edit, v.respelled_edits), (&Check::Pass, 2));
        assert!(
            verdict(&source, &third("113.3333"), &third("113.3334"), false)
                .edit
                .failed()
        );
        // And a different key order is not a spelling.
        let reordered = expected.replace("x=1;y=2;", "y=2;x=1;");
        assert!(verdict(&source, &expected, &reordered, false).edit.failed());
    }

    #[test]
    fn generated_ids_are_matched_only_when_the_script_leaves_them_open() {
        let source = file(A);
        let new = |id: &str| {
            format!(
                r#"<mxCell id="{id}" value="N" vertex="1" parent="1"/><mxCell id="{id}e" edge="1" parent="1" source="a" target="{id}"/>"#
            )
        };
        let expected = file(&format!("{A}{}", new("n")));
        let output = file(&format!("{A}{}", new("zz-7"))).replace(r#"id="zz-7e""#, r#"id="other""#);
        let v = verdict(&source, &expected, &output, true);
        assert_eq!((&v.edit, &v.outside), (&Check::Pass, &Check::Pass));
        let v = verdict(&source, &expected, &output, false);
        assert!(
            v.edit.failed() && !v.outside.failed(),
            "{:?}",
            v.differences
        );
    }

    #[test]
    fn a_created_wrapper_may_be_either_element() {
        let source = file(A);
        let wrapped = |tag: &str| {
            file(&format!(
                r#"<{tag} label="A" k="v" id="a"><mxCell style="x=1" vertex="1" parent="1" keep="k"><mxGeometry x="10" y="20" width="80" height="40" as="geometry"/></mxCell></{tag}>"#
            ))
        };
        let v = verdict(&source, &wrapped("UserObject"), &wrapped("object"), false);
        assert_eq!((&v.edit, &v.outside), (&Check::Pass, &Check::Pass));
        // An existing wrapper may not change its element.
        let v = verdict(
            &wrapped("UserObject"),
            &wrapped("UserObject"),
            &wrapped("object"),
            false,
        );
        assert!(v.outside.failed());
    }

    #[test]
    fn output_that_is_not_xml_fails_both_checks() {
        let v = verdict(&file(A), &file(A), "<mxfile", false);
        assert!(v.edit.failed() && v.outside.failed());
    }

    #[test]
    fn page_numbers_are_not_part_of_a_path() {
        assert_eq!(
            canonical("/mxfile/diagram[id=p] (page 2)/mxGraphModel"),
            "/mxfile/diagram[id=p]/mxGraphModel"
        );
        assert_eq!(canonical("/a (page x)/b"), "/a (page x)/b");
    }
}
