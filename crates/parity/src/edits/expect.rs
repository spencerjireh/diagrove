//! Builds the expected file of an edit case from what real draw.io did
//! (docs/specs/12-evals.md, "Edited-document round trip").
//!
//! draw.io rewrites a whole file when it saves: attribute order, number
//! spelling, defaults, the form of every page. Its saved file can therefore
//! not be compared with an editor's output directly. Instead the driver
//! (`scripts/reference/edit-driver.js`) saves the source twice, once unedited
//! (the baseline) and once after the edit, and the difference between those
//! two files, both written by the same program, is the edit as draw.io
//! performed it. [`expected`] applies that difference to the source file:
//!
//! - an attribute whose value differs between baseline and result takes the
//!   result's value in the source, or is removed where the result has none;
//! - a geometry child (`mxPoint`, `Array`, `mxRectangle`) that differs is
//!   replaced whole;
//! - a cell only the result has is added as draw.io wrote it; a cell only the
//!   baseline has is removed;
//! - when cells were added, removed, reordered or moved to another parent, the
//!   cells take the result's order. draw.io writes cells in tree order, so
//!   this needs a source that is in tree order too, and is refused otherwise;
//! - pages are added, removed, renamed and reordered the same way, and the
//!   six page settings follow the same attribute rule.
//!
//! Everything else in the source stays as it was written, which is the
//! judge's statement of "nothing outside the edit may change".

use std::collections::BTreeMap;

use crate::roundtrip::xml::{parse_bytes, Element, Name, Node, PageForm, Tree};

use super::write::to_xml;

/// Attributes of `mxfile` draw.io rewrites on every save. They are not part of
/// any edit and are never compared.
pub const FILE_STAMPS: &[&str] = &["modified", "etag", "agent", "host", "version"];

/// The page settings an operation can change, as `mxGraphModel` attributes.
const PAGE_SETTINGS: &[&str] = &[
    "pageWidth",
    "pageHeight",
    "background",
    "grid",
    "shadow",
    "math",
];

pub(crate) fn name(local: &str) -> Name {
    Name {
        namespace: None,
        local: local.to_owned(),
    }
}

pub(crate) fn attribute<'a>(e: &'a Element, local: &str) -> Option<&'a str> {
    e.attributes.get(&name(local)).map(String::as_str)
}

pub(crate) fn is(e: &Element, local: &str) -> bool {
    e.name.namespace.is_none() && e.name.local == local
}

/// A direct child of `root`: an `mxCell`, or a wrapper holding one.
pub(crate) fn is_cell(node: &Node) -> bool {
    matches!(node, Node::Element(e) if is(e, "mxCell") || is(e, "UserObject") || is(e, "object"))
}

pub(crate) fn is_wrapper(e: &Element) -> bool {
    is(e, "UserObject") || is(e, "object")
}

pub(crate) fn child<'a>(e: &'a Element, local: &str) -> Option<&'a Element> {
    e.children.iter().find_map(|n| match n {
        Node::Element(c) if is(c, local) => Some(c),
        _ => None,
    })
}

pub(crate) fn child_mut<'a>(e: &'a mut Element, local: &str) -> Option<&'a mut Element> {
    e.children.iter_mut().find_map(|n| match n {
        Node::Element(c) if is(c, local) => Some(c),
        _ => None,
    })
}

/// The `mxfile` element of a file.
pub(crate) fn file(tree: &Tree) -> Result<&Element, String> {
    tree.nodes
        .iter()
        .find_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        })
        .filter(|e| is(e, "mxfile"))
        .ok_or_else(|| "the file's root element is not mxfile".to_owned())
}

pub(crate) fn file_mut(tree: &mut Tree) -> Result<&mut Element, String> {
    tree.nodes
        .iter_mut()
        .find_map(|n| match n {
            Node::Element(e) => Some(e),
            _ => None,
        })
        .filter(|e| is(e, "mxfile"))
        .ok_or_else(|| "the file's root element is not mxfile".to_owned())
}

pub(crate) fn is_page(node: &Node) -> bool {
    matches!(node, Node::Element(e) if is(e, "diagram"))
}

/// The `root` element of a page, when the page holds a graph model.
pub(crate) fn cells_of(page: &Element) -> Option<&Element> {
    child(child(page, "mxGraphModel")?, "root")
}

pub(crate) fn cells_of_mut(page: &mut Element) -> Option<&mut Element> {
    child_mut(child_mut(page, "mxGraphModel")?, "root")
}

fn id_of(node: &Node) -> Option<&str> {
    match node {
        Node::Element(e) => attribute(e, "id"),
        _ => None,
    }
}

fn ids(nodes: &[Node], item: fn(&Node) -> bool) -> Vec<&str> {
    nodes
        .iter()
        .filter(|n| item(n))
        .map(|n| id_of(n).unwrap_or(""))
        .collect()
}

fn unique(ids: &[&str], what: &str) -> Result<(), String> {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    match sorted.windows(2).find(|w| w[0] == w[1]) {
        Some(w) => Err(format!("{what}: id {:?} occurs twice", w[0])),
        None => Ok(()),
    }
}

/// Applies to `s` every attribute that differs between `b` and `e`, except
/// those in `skip`.
fn patch_attributes(s: &mut Element, b: &Element, e: &Element, skip: &[&str]) {
    let mut names: Vec<&Name> = b.attributes.keys().chain(e.attributes.keys()).collect();
    names.sort();
    names.dedup();
    for n in names {
        if n.namespace.is_none() && skip.contains(&n.local.as_str()) {
            continue;
        }
        let (before, after) = (b.attributes.get(n), e.attributes.get(n));
        if before == after {
            continue;
        }
        match after {
            Some(value) => {
                s.attributes.insert(n.clone(), value.clone());
            }
            None => {
                s.attributes.remove(n);
            }
        }
    }
}

fn role(node: &Node) -> Option<(&str, &str)> {
    match node {
        Node::Element(e) => Some((e.name.local.as_str(), attribute(e, "as").unwrap_or(""))),
        _ => None,
    }
}

/// Applies the change of a cell's geometry. `s`, `b` and `e` are `mxCell`s.
fn patch_geometry(s: &mut Element, b: &Element, e: &Element) {
    let (before, after) = (child(b, "mxGeometry"), child(e, "mxGeometry"));
    if before == after {
        return;
    }
    let Some(after) = after else {
        s.children
            .retain(|n| !matches!(n, Node::Element(c) if is(c, "mxGeometry")));
        return;
    };
    let (Some(before), Some(target)) = (before, child_mut(s, "mxGeometry")) else {
        s.children
            .retain(|n| !matches!(n, Node::Element(c) if is(c, "mxGeometry")));
        s.children.insert(0, Node::Element(after.clone()));
        return;
    };
    patch_attributes(target, before, after, &[]);
    let mut roles: Vec<(&str, &str)> = before
        .children
        .iter()
        .chain(&after.children)
        .filter_map(role)
        .collect();
    roles.sort_unstable();
    roles.dedup();
    for r in roles {
        let find = |g: &Element| g.children.iter().find(|n| role(n) == Some(r)).cloned();
        let (old, new) = (find(before), find(after));
        if old == new {
            continue;
        }
        let at = target.children.iter().position(|n| role(n) == Some(r));
        match (at, new) {
            (Some(i), Some(node)) => target.children[i] = node,
            (Some(i), None) => {
                target.children.remove(i);
            }
            (None, Some(node)) => target.children.push(node),
            (None, None) => {}
        }
    }
}

/// Applies to the source cell `s` what changed between `b` and `e`.
fn patch_cell(s: &Element, b: &Element, e: &Element, id: &str) -> Result<Element, String> {
    let inner = |x: &Element| -> Result<Element, String> {
        if is_wrapper(x) {
            child(x, "mxCell")
                .cloned()
                .ok_or_else(|| format!("cell {id:?}: a wrapper without an mxCell"))
        } else {
            Ok(x.clone())
        }
    };
    let mut out = s.clone();
    match (is_wrapper(b), is_wrapper(e)) {
        (false, false) | (true, true) => {
            if is_wrapper(s) != is_wrapper(b) {
                return Err(format!(
                    "cell {id:?}: draw.io does not read the wrapper as the source has it"
                ));
            }
            if is_wrapper(b) {
                patch_attributes(&mut out, b, e, &[]);
                let (bi, ei) = (inner(b)?, inner(e)?);
                let si = child_mut(&mut out, "mxCell")
                    .ok_or_else(|| format!("cell {id:?}: a wrapper without an mxCell"))?;
                patch_attributes(si, &bi, &ei, &[]);
                patch_geometry(si, &bi, &ei);
            } else {
                patch_attributes(&mut out, b, e, &[]);
                patch_geometry(&mut out, b, e);
            }
        }
        (false, true) => {
            // The edit wrapped the cell: the label and the id move to the
            // wrapper draw.io created, everything else stays on the mxCell.
            if is_wrapper(s) {
                return Err(format!("cell {id:?}: wrapped in the source only"));
            }
            let mut cell = s.clone();
            cell.attributes.remove(&name("id"));
            cell.attributes.remove(&name("value"));
            let ei = inner(e)?;
            patch_attributes(&mut cell, b, &ei, &["id", "value"]);
            patch_geometry(&mut cell, b, &ei);
            out = Element {
                name: e.name.clone(),
                attributes: e.attributes.clone(),
                children: vec![Node::Element(cell)],
                form: None,
            };
        }
        (true, false) => {
            return Err(format!(
                "cell {id:?}: the edit removed a wrapper, which is not handled"
            ))
        }
    }
    Ok(out)
}

/// An item of a rebuilt child list: one the source has (by position among
/// the source's children), possibly changed, or a new one.
enum Item {
    Kept(usize, Node),
    New(Node),
}

/// Rebuilds a child list in a new item order. Children that are not items
/// (comments, unknown elements) stay behind the item they followed in the
/// source, or behind the nearest earlier item that is still there.
fn resequence(source: &[Node], item: fn(&Node) -> bool, order: Vec<Item>) -> Vec<Node> {
    let kept: Vec<usize> = order
        .iter()
        .filter_map(|i| match i {
            Item::Kept(at, _) => Some(*at),
            Item::New(_) => None,
        })
        .collect();
    let mut leading = Vec::new();
    let mut trailing: BTreeMap<usize, Vec<Node>> = BTreeMap::new();
    let mut anchor = None;
    for (i, node) in source.iter().enumerate() {
        if item(node) {
            if kept.contains(&i) {
                anchor = Some(i);
            }
        } else {
            match anchor {
                Some(a) => trailing.entry(a).or_default().push(node.clone()),
                None => leading.push(node.clone()),
            }
        }
    }
    let mut out = leading;
    for i in order {
        match i {
            Item::Kept(at, node) => {
                out.push(node);
                out.extend(trailing.remove(&at).unwrap_or_default());
            }
            Item::New(node) => out.push(node),
        }
    }
    out
}

fn merge_cells(s: &mut Element, b: &Element, e: &Element, page: &str) -> Result<(), String> {
    let original = s.children.clone();
    let s_ids: Vec<String> = ids(&original, is_cell)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let b_ids = ids(&b.children, is_cell);
    let e_ids = ids(&e.children, is_cell);
    unique(&b_ids, page)?;
    unique(&e_ids, page)?;
    let find = |root: &Element, id: &str| -> Option<Element> {
        root.children.iter().find_map(|n| match n {
            Node::Element(c) if is_cell(n) && attribute(c, "id") == Some(id) => Some(c.clone()),
            _ => None,
        })
    };
    let source_at = |id: &str| -> Result<usize, String> {
        let mut found = original
            .iter()
            .enumerate()
            .filter(|(_, n)| is_cell(n) && id_of(n) == Some(id))
            .map(|(i, _)| i);
        match (found.next(), found.next()) {
            (Some(i), None) => Ok(i),
            (None, _) => Err(format!("{page}: the source has no cell {id:?}")),
            (Some(_), Some(_)) => Err(format!("{page}: the source has cell {id:?} twice")),
        }
    };
    let patched = |id: &str| -> Result<Option<(usize, Element)>, String> {
        let (Some(before), Some(after)) = (find(b, id), find(e, id)) else {
            return Ok(None);
        };
        if before == after {
            return Ok(None);
        }
        let at = source_at(id)?;
        let Node::Element(cell) = &original[at] else {
            return Ok(None);
        };
        Ok(Some((at, patch_cell(cell, &before, &after, id)?)))
    };

    if b_ids == e_ids {
        for id in &e_ids {
            if let Some((at, cell)) = patched(id)? {
                s.children[at] = Node::Element(cell);
            }
        }
        return Ok(());
    }
    // Cells were added, removed or reordered. draw.io's order is tree order;
    // it says where things go only for a source that was in that order.
    if s_ids.iter().map(String::as_str).collect::<Vec<_>>() != b_ids {
        return Err(format!(
            "{page}: the edit changes the order of cells and the source is not in tree \
             order, so draw.io's result does not say where its cells go"
        ));
    }
    let mut order = Vec::new();
    for id in &e_ids {
        if b_ids.contains(id) {
            let at = source_at(id)?;
            let node = match patched(id)? {
                Some((_, cell)) => Node::Element(cell),
                None => original[at].clone(),
            };
            order.push(Item::Kept(at, node));
        } else if let Some(cell) = find(e, id) {
            order.push(Item::New(Node::Element(cell)));
        }
    }
    s.children = resequence(&original, is_cell, order);
    Ok(())
}

fn merge_page(s: &mut Element, b: &Element, e: &Element) -> Result<(), String> {
    let page = format!("page {:?}", attribute(e, "id").unwrap_or(""));
    patch_attributes(s, b, e, &["id"]);
    let (Some(bm), Some(em)) = (child(b, "mxGraphModel"), child(e, "mxGraphModel")) else {
        return if b.children == e.children {
            Ok(())
        } else {
            Err(format!("{page}: draw.io wrote no graph model"))
        };
    };
    if bm == em {
        return Ok(());
    }
    let Some(sm) = child_mut(s, "mxGraphModel") else {
        return Err(format!(
            "{page}: changed by the edit, and the source page has no graph model"
        ));
    };
    let ignore: Vec<&str> = bm
        .attributes
        .keys()
        .chain(em.attributes.keys())
        .filter(|n| n.namespace.is_none() && !PAGE_SETTINGS.contains(&n.local.as_str()))
        .map(|n| n.local.as_str())
        .collect();
    patch_attributes(sm, bm, em, &ignore);
    match (child(bm, "root"), child(em, "root"), child_mut(sm, "root")) {
        (Some(br), Some(er), Some(sr)) => merge_cells(sr, br, er, &page),
        (Some(br), Some(er), None) if br == er => Ok(()),
        _ => Err(format!("{page}: a graph model without a root")),
    }
}

/// The expected file: `source` with the difference between draw.io's
/// `baseline` and `edited` saves applied to it.
pub fn expected(source: &[u8], baseline: &[u8], edited: &[u8]) -> Result<Vec<u8>, String> {
    let mut tree = parse_bytes(source).map_err(|e| format!("the source is {e}"))?;
    let b_tree = parse_bytes(baseline).map_err(|e| format!("draw.io's baseline is {e}"))?;
    let e_tree = parse_bytes(edited).map_err(|e| format!("draw.io's result is {e}"))?;
    let (b, e) = (file(&b_tree)?, file(&e_tree)?);
    let s = file_mut(&mut tree)?;

    let s_pages: Vec<usize> = (0..s.children.len())
        .filter(|&i| is_page(&s.children[i]))
        .collect();
    let b_ids = ids(&b.children, is_page);
    let e_ids = ids(&e.children, is_page);
    unique(&b_ids, "pages")?;
    unique(&e_ids, "pages")?;
    if s_pages.len() != b_ids.len() {
        return Err(format!(
            "the source has {} page(s) and draw.io reads {}",
            s_pages.len(),
            b_ids.len()
        ));
    }
    for (&at, id) in s_pages.iter().zip(&b_ids) {
        let own = id_of(&s.children[at]);
        if own.is_some_and(|own| own != *id) {
            return Err(format!("draw.io reads page {own:?} as {id:?}"));
        }
    }
    let page = |root: &Element, id: &str| -> Option<Element> {
        root.children.iter().find_map(|n| match n {
            Node::Element(p) if is_page(n) && attribute(p, "id") == Some(id) => Some(p.clone()),
            _ => None,
        })
    };
    // A page the edit creates is stored the way the file stores its pages.
    let all_compressed = !s_pages.is_empty()
        && s_pages.iter().all(
            |&i| matches!(&s.children[i], Node::Element(p) if p.form == Some(PageForm::Compressed)),
        );

    let mut order = Vec::new();
    for id in &e_ids {
        let Some(after) = page(e, id) else { continue };
        match b_ids.iter().position(|b_id| b_id == id) {
            Some(n) => {
                let at = s_pages[n];
                let Node::Element(mut own) = s.children[at].clone() else {
                    continue;
                };
                let before = page(b, id).ok_or("a baseline page went missing")?;
                if before != after {
                    merge_page(&mut own, &before, &after)?;
                }
                order.push(Item::Kept(at, Node::Element(own)));
            }
            None => {
                let mut new = after;
                if new.form == Some(PageForm::Plain) && all_compressed {
                    new.form = Some(PageForm::Compressed);
                }
                order.push(Item::New(Node::Element(new)));
            }
        }
    }
    if b_ids == e_ids {
        for item in order {
            if let Item::Kept(at, node) = item {
                s.children[at] = node;
            }
        }
    } else {
        s.children = resequence(&s.children, is_page, order);
    }
    // The page count draw.io keeps on the file follows, where the source has it.
    if s.attributes.contains_key(&name("pages")) {
        patch_attributes(s, b, e, &{
            let mut skip: Vec<&str> = FILE_STAMPS.to_vec();
            skip.extend(
                b.attributes
                    .keys()
                    .chain(e.attributes.keys())
                    .filter(|n| n.local != "pages")
                    .map(|n| n.local.as_str()),
            );
            skip
        });
    }
    Ok(to_xml(&tree).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roundtrip::xml::compare;

    fn file(cells: &str) -> String {
        format!(
            r#"<mxfile host="x"><diagram id="p" name="P"><mxGraphModel grid="1"><root><mxCell id="0"/><mxCell id="1" parent="0"/>{cells}</root></mxGraphModel></diagram></mxfile>"#
        )
    }

    fn expect(source: &str, baseline: &str, edited: &str) -> String {
        String::from_utf8(
            expected(source.as_bytes(), baseline.as_bytes(), edited.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    fn same(a: &str, b: &str) {
        let c = compare(a.as_bytes(), b.as_bytes()).unwrap();
        assert!(c.equal(), "{:?}\n{a}\n{b}", c.differences);
    }

    const A: &str = r#"<mxCell id="a" value="A" style="x=1" vertex="1" connectable="1" parent="1" keep="k"><mxGeometry x="10.0" y="0" width="80" height="40" as="geometry" g="1"/></mxCell>"#;
    const A_READ: &str = r#"<mxCell id="a" value="A" style="x=1" vertex="1" parent="1" keep="k"><mxGeometry x="10" width="80" height="40" as="geometry"/></mxCell>"#;

    #[test]
    fn an_attribute_change_lands_on_the_source_as_written() {
        let moved = A_READ.replace(r#"x="10""#, r#"x="30" y="5""#);
        same(
            &expect(&file(A), &file(A_READ), &file(&moved)),
            &file(&A.replace(r#"x="10.0" y="0""#, r#"x="30" y="5""#)),
        );
        // No change in draw.io: the source comes back as it was.
        same(&expect(&file(A), &file(A_READ), &file(A_READ)), &file(A));
    }

    #[test]
    fn geometry_children_are_replaced_and_removed() {
        let with = A_READ.replace(
            r#"as="geometry"/>"#,
            r#"as="geometry"><mxPoint x="1" y="2" as="offset"/></mxGeometry>"#,
        );
        let got = expect(&file(A), &file(A_READ), &file(&with));
        assert!(
            got.contains(r#"g="1""#) && got.contains(r#"as="offset""#),
            "{got}"
        );
        let back = expect(&got, &file(&with), &file(A_READ));
        same(&back, &file(A));
    }

    #[test]
    fn a_new_wrapper_takes_label_and_id() {
        let wrapped = r#"<UserObject label="A" k="v" id="a"><mxCell style="x=1" vertex="1" parent="1" keep="k"><mxGeometry x="10" width="80" height="40" as="geometry"/></mxCell></UserObject>"#;
        let got = expect(&file(A), &file(A_READ), &file(wrapped));
        same(
            &got,
            &file(
                r#"<UserObject label="A" k="v" id="a"><mxCell style="x=1" vertex="1" connectable="1" parent="1" keep="k"><mxGeometry x="10.0" y="0" width="80" height="40" as="geometry" g="1"/></mxCell></UserObject>"#,
            ),
        );
    }

    #[test]
    fn added_removed_and_reordered_cells_follow_draw_io_and_comments_stay() {
        let b = r#"<mxCell id="b" vertex="1" parent="1"/>"#;
        let c = r#"<mxCell id="c" vertex="1" parent="1"/>"#;
        let source = file(&format!("{A}<!-- after a -->{b}<!-- after b -->"));
        let baseline = file(&format!("{A_READ}{b}"));
        let got = expect(&source, &baseline, &file(&format!("{b}{c}{A_READ}")));
        same(
            &got,
            &file(&format!("{b}<!-- after b -->{c}{A}<!-- after a -->")),
        );
        let got = expect(&source, &baseline, &file(A_READ));
        same(&got, &file(&format!("{A}<!-- after a --><!-- after b -->")));
        // A source that is not in the order draw.io reads cannot take a new order.
        let shuffled = file(&format!("{b}{A}"));
        let err = expected(
            shuffled.as_bytes(),
            baseline.as_bytes(),
            file(A_READ).as_bytes(),
        );
        assert!(err.unwrap_err().contains("tree order"));
    }

    #[test]
    fn pages_are_added_renamed_and_removed() {
        let one = file(A);
        let read = file(A_READ);
        let two = read.replace(
            "</mxfile>",
            r#"<diagram id="q" name="New"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/></root></mxGraphModel></diagram></mxfile>"#,
        ).replace(r#"name="P""#, r#"name="Renamed""#);
        let got = expect(&one, &read, &two);
        assert!(
            got.contains(r#"name="Renamed""#) && got.contains(r#"id="q""#),
            "{got}"
        );
        assert!(got.contains(r#"keep="k""#));
        let back = expect(&got, &two, &read);
        same(&back, &one);
    }
}
