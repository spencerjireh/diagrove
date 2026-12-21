//! Writing a whole plain document into a live replica as the difference from what it
//! holds (08 "Whole-document saves alongside live sessions", "Restore"): pages are
//! matched by key, elements by page key and id. An element whose kind or passthrough
//! differs is deleted and created again, since both are written once (V4).

use std::collections::{HashMap, HashSet};

use diagrove_model::{order, Document, Element, Page, Passthrough};
use loro::{LoroMap, LoroTree, LoroValue, TreeID, TreeParentId, UpdateOptions, ValueOrContainer};

use crate::apply::{increasing, map_of, page_keys, placements, text_of, Placement};
use crate::ops::OpError;
use crate::replica::{load_page, Replica};
use crate::schema::{self, key, META, PAGES};

fn raw<'a>(m: &'a LoroValue, k: &str) -> Option<&'a LoroValue> {
    match m {
        LoroValue::Map(m) => m.get(k),
        _ => None,
    }
}

fn set_value(
    m: &LoroMap,
    k: &str,
    old: Option<&LoroValue>,
    new: Option<LoroValue>,
) -> Result<(), OpError> {
    match new {
        Some(v) if old != Some(&v) => m.insert(k, v)?,
        None if old.is_some() => m.delete(k)?,
        _ => {}
    }
    Ok(())
}

fn passthrough_or_none(pt: &Passthrough) -> Option<LoroValue> {
    (!pt.is_empty()).then(|| schema::passthrough_value(pt))
}

/// Order keys for a sequence whose items may already have keys: the keys that
/// already increase stay, the others are spread between them.
fn ords(current: &[Option<&str>]) -> Result<Vec<String>, OpError> {
    let usable: Vec<Option<&str>> = current
        .iter()
        .map(|k| k.filter(|k| order::is_valid(k)))
        .collect();
    let kept = increasing(&usable);
    let mut out: Vec<String> = usable
        .iter()
        .map(|k| k.unwrap_or_default().to_owned())
        .collect();
    let mut i = 0;
    while i < usable.len() {
        if kept.contains(&i) {
            i += 1;
            continue;
        }
        let start = i;
        while i < usable.len() && !kept.contains(&i) {
            i += 1;
        }
        let lo = start.checked_sub(1).and_then(|j| usable[j]);
        let hi = usable.get(i).copied().flatten();
        let keys = order::spread(lo, hi, i - start)
            .ok_or_else(|| OpError::Storage("no room for order keys".into()))?;
        for (slot, k) in out[start..i].iter_mut().zip(keys) {
            *slot = k;
        }
    }
    Ok(out)
}

impl Replica {
    /// Page keys for `target`: a page's ID when it has a unique one; otherwise the key
    /// of a page here with the same ID, taken in order, so that saving a file whose
    /// pages have no ID does not replace its pages; otherwise a new key.
    fn diff_page_keys(&self, target: &Document) -> Vec<String> {
        let generated = page_keys(target, self.peer);
        let named: HashSet<&str> = target
            .pages
            .iter()
            .zip(&generated)
            .filter(|(p, k)| p.id == **k)
            .map(|(p, _)| p.id.as_str())
            .collect();
        let mut free: Vec<(&str, &str)> = self
            .pages
            .iter()
            .zip(&self.document.pages)
            .filter(|(s, _)| !named.contains(s.key.as_str()))
            .map(|(s, p)| (s.key.as_str(), p.id.as_str()))
            .collect();
        target
            .pages
            .iter()
            .zip(generated)
            .map(|(page, key)| {
                if page.id == key {
                    return key;
                }
                match free.iter().position(|(_, id)| *id == page.id) {
                    Some(i) => free.remove(i).0.to_owned(),
                    None => key,
                }
            })
            .collect()
    }

    /// Makes the replica read as `target` with the fewest writes this layout allows,
    /// as one commit that is not an undo step. Returns false when nothing needed
    /// writing.
    pub fn write_document_diff(&mut self, target: &Document) -> Result<bool, OpError> {
        let before = self.doc.oplog_vv();
        let result = self.write_diff(target);
        self.doc.set_next_commit_origin("sys:diff");
        self.doc.commit();
        self.refresh();
        result?;
        Ok(self.doc.oplog_vv() != before)
    }

    fn write_diff(&mut self, target: &Document) -> Result<(), OpError> {
        let doc = &self.doc;
        // The document: passthrough and whether it counts its pages, as
        // `write_document` writes them.
        let meta = doc.get_map(META);
        let meta_value = meta.get_value();
        set_value(
            &meta,
            key::PASSTHROUGH,
            raw(&meta_value, key::PASSTHROUGH),
            passthrough_or_none(&target.passthrough),
        )?;
        let n = target.pages.len().to_string();
        let counted = target
            .passthrough
            .iter()
            .any(|(k, v)| k == "pages" && *v == n);
        set_value(
            &meta,
            key::COUNT_PAGES,
            raw(&meta_value, key::COUNT_PAGES),
            counted.then_some(LoroValue::Bool(true)),
        )?;

        // Pages: by key. Removed pages keep their key; a target page whose key
        // was removed comes back with its old content rewritten.
        let keys = self.diff_page_keys(target);
        let pages = doc.get_map(PAGES);
        let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();
        for state in &self.pages {
            if !wanted.contains(state.key.as_str()) {
                pages.insert(&schema::stored_key(&state.key), false)?;
            }
        }
        let mut current_ords: Vec<Option<String>> = Vec::with_capacity(keys.len());
        let mut loaded = Vec::with_capacity(keys.len());
        for k in &keys {
            let stored = schema::stored_key(k);
            let exists = matches!(
                pages.get(&stored),
                Some(ValueOrContainer::Value(LoroValue::Bool(true)))
            );
            if !exists {
                pages.insert(&stored, true)?;
            }
            let (state, page) = load_page(doc, k);
            current_ords.push(exists.then(|| state.ord.clone()));
            loaded.push((state, page));
        }
        let refs: Vec<Option<&str>> = current_ords.iter().map(|o| o.as_deref()).collect();
        let new_ords = ords(&refs)?;
        for (((state, page), want), ord) in loaded.iter().zip(&target.pages).zip(&new_ords) {
            let map = &state.map;
            let value = map.get_value();
            let s = |v: &str| Some(LoroValue::from(v));
            set_value(map, key::ID, raw(&value, key::ID), s(&want.id))?;
            set_value(map, key::NAME, raw(&value, key::NAME), s(&want.name))?;
            set_value(map, key::ORD, raw(&value, key::ORD), s(ord))?;
            set_value(
                map,
                key::ROOT,
                raw(&value, key::ROOT),
                want.root.as_deref().and_then(s),
            )?;
            set_value(
                map,
                key::PASSTHROUGH,
                raw(&value, key::PASSTHROUGH),
                passthrough_or_none(&want.passthrough),
            )?;
            if page.settings != want.settings {
                schema::encode_settings(map, Some(&page.settings), &want.settings)?;
            }
            write_page(&state.tree, &state.ids, page, want)?;
        }
        Ok(())
    }
}

/// Rewrites one page's tree so that it reads as `want`.
fn write_page(
    tree: &LoroTree,
    ids: &HashMap<String, crate::replica::Node>,
    have: &Page,
    want: &Page,
) -> Result<(), OpError> {
    let elements = want.elements();
    // Which target elements keep their node.
    let reused: Vec<Option<TreeID>> = elements
        .iter()
        .map(|e| {
            let old = have.get(&e.id)?;
            let node = ids.get(&e.id)?;
            (old.kind == e.kind && old.passthrough == e.passthrough).then_some(node.node)
        })
        .collect();
    let current: Vec<Option<&str>> = elements
        .iter()
        .zip(&reused)
        .map(|(e, n)| n.and(ids.get(&e.id).map(|n| n.ord.as_str())))
        .collect();
    let new_ords = ords(&current)?;

    let mut nodes: Vec<Option<TreeID>> = vec![None; elements.len()];
    let keep: HashSet<TreeID> = reused.iter().flatten().copied().collect();
    for (i, place) in placements(want) {
        let e = &elements[i];
        let parent = match &place {
            Placement::Under(p) => TreeParentId::Node(nodes[*p].expect("parents come first")),
            Placement::Top(_) => TreeParentId::Root,
        };
        let praw = match &place {
            Placement::Top(r) => r.as_deref(),
            Placement::Under(_) => None,
        };
        match reused[i] {
            None => {
                let node = tree.create(parent)?;
                schema::encode(&tree.get_meta(node)?, e, &new_ords[i], praw)?;
                nodes[i] = Some(node);
            }
            Some(node) => {
                if tree.parent(node) != Some(parent) {
                    tree.mov(node, parent)?;
                }
                let m = tree.get_meta(node)?;
                let value = m.get_value();
                set_value(
                    &m,
                    key::PARENT_RAW,
                    raw(&value, key::PARENT_RAW),
                    praw.map(LoroValue::from),
                )?;
                set_value(
                    &m,
                    key::ORD,
                    raw(&value, key::ORD),
                    Some(LoroValue::from(new_ords[i].as_str())),
                )?;
                let old = have.get(&e.id).expect("reused elements exist");
                write_record(&m, &value, old, e)?;
                nodes[i] = Some(node);
            }
        }
    }
    // Nodes no target element kept: delete the top of each removed subtree.
    let all: HashSet<TreeID> = ids.values().map(|n| n.node).collect();
    for (id, node) in ids {
        if keep.contains(&node.node) || !have.contains(id) {
            continue;
        }
        if tree.is_node_deleted(&node.node).unwrap_or(true) {
            continue;
        }
        let parent_removed = match tree.parent(node.node) {
            Some(TreeParentId::Node(p)) => !keep.contains(&p) && all.contains(&p),
            _ => false,
        };
        if !parent_removed {
            tree.delete(node.node)?;
        }
    }
    Ok(())
}

/// Writes the fields of a kept element that differ from `new` (kind, id and
/// passthrough are equal by construction).
fn write_record(
    m: &LoroMap,
    value: &LoroValue,
    old: &Element,
    new: &Element,
) -> Result<(), OpError> {
    let get = |k: &str| raw(value, k);
    let s = |v: &Option<String>| v.as_deref().map(LoroValue::from);
    if old.label != new.label {
        text_of(m)?
            .update(&new.label, UpdateOptions::default())
            .map_err(|e| OpError::Storage(format!("{e:?}")))?;
    }
    if old.style != new.style {
        let style = new.style.to_string();
        set_value(
            m,
            key::STYLE_BASE,
            get(key::STYLE_BASE),
            (!style.is_empty()).then(|| LoroValue::from(style)),
        )?;
        let overrides = map_of(m, key::STYLE)?;
        if !overrides.is_empty() {
            overrides.clear()?;
        }
    }
    set_value(m, key::SOURCE, get(key::SOURCE), s(&new.source))?;
    set_value(m, key::TARGET, get(key::TARGET), s(&new.target))?;
    let flag = |b: bool, when: bool| (b == when).then_some(LoroValue::Bool(when));
    set_value(m, key::VISIBLE, get(key::VISIBLE), flag(new.visible, false))?;
    set_value(
        m,
        key::CONNECTABLE,
        get(key::CONNECTABLE),
        flag(new.connectable, false),
    )?;
    set_value(
        m,
        key::COLLAPSED,
        get(key::COLLAPSED),
        flag(new.collapsed, true),
    )?;
    if old.metadata != new.metadata {
        let props = map_of(m, key::PROPS)?;
        let have = props.get_value();
        let wanted: HashSet<&str> = new.metadata.iter().map(|(k, _)| k.as_str()).collect();
        if let LoroValue::Map(h) = &have {
            for k in h.keys() {
                if !wanted.contains(k.as_str()) {
                    props.delete(k)?;
                }
            }
        }
        for (k, v) in &new.metadata {
            set_value(&props, k, raw(&have, k), Some(LoroValue::from(v.as_str())))?;
        }
        let order: Vec<LoroValue> = new
            .metadata
            .iter()
            .map(|(k, _)| LoroValue::from(k.as_str()))
            .collect();
        set_value(
            m,
            key::PROPS_ORDER,
            get(key::PROPS_ORDER),
            (!order.is_empty()).then(|| LoroValue::from(order)),
        )?;
    }
    if old.geometry != new.geometry {
        match &new.geometry {
            None => set_value(m, key::GEO, get(key::GEO), None)?,
            Some(g) => {
                set_value(m, key::GEO, get(key::GEO), Some(LoroValue::Bool(true)))?;
                let pair = |x: f64, y: f64| {
                    (x != 0.0 || y != 0.0).then(|| schema::pair(diagrove_geom::Point::new(x, y)))
                };
                set_value(m, key::POS, get(key::POS), pair(g.x, g.y))?;
                set_value(m, key::SIZE, get(key::SIZE), pair(g.width, g.height))?;
                set_value(
                    m,
                    key::RELATIVE,
                    get(key::RELATIVE),
                    g.relative.then_some(LoroValue::Bool(true)),
                )?;
                let point = |p: Option<diagrove_geom::Point>| p.map(schema::pair);
                set_value(m, key::OFFSET, get(key::OFFSET), point(g.offset))?;
                set_value(
                    m,
                    key::SOURCE_POINT,
                    get(key::SOURCE_POINT),
                    point(g.source_point),
                )?;
                set_value(
                    m,
                    key::TARGET_POINT,
                    get(key::TARGET_POINT),
                    point(g.target_point),
                )?;
                set_value(
                    m,
                    key::POINTS,
                    get(key::POINTS),
                    (!g.points.is_empty()).then(|| schema::points_value(&g.points)),
                )?;
                set_value(
                    m,
                    key::ALTERNATE,
                    get(key::ALTERNATE),
                    g.alternate_bounds.map(schema::rect_value),
                )?;
            }
        }
    }
    Ok(())
}
