//! The reference stub's update check: 08 "Updates, acks and nacks" (order of
//! checks 3 to 7) and "Validation" (V1 to V7), written from 08 and the storage
//! layout of 03 for the stub only. It reads every operation of an update in
//! Loro's JSON change form, not only those that win.

use std::collections::HashMap;

use loro::{
    ContainerID, ContainerTrait, ContainerType, ExportMode, JsonListOp, JsonMapOp,
    JsonMovableListOp, JsonOpContent, JsonTextOp, JsonTreeOp, LoroDoc, LoroValue, TreeID,
    TreeParentId, ValueOrContainer, VersionVector,
};

use crate::proto::{MAX_ELEMENTS, MAX_LABEL, MAX_TEXT_FIELD};

/// Which guards are on; a seeded fault switches one off.
#[derive(Clone, Copy, Debug)]
pub struct Checks {
    pub containers: bool,
    pub types: bool,
    pub schema: bool,
    pub passthrough: bool,
    pub layers: bool,
    /// Every operation, not only those that win their race.
    pub all_ops: bool,
    pub peer: bool,
    pub gap: bool,
}

impl Default for Checks {
    fn default() -> Self {
        Checks {
            containers: true,
            types: true,
            schema: true,
            passthrough: true,
            layers: true,
            all_ops: true,
            peer: true,
            gap: true,
        }
    }
}

/// What a non-root container is, in schema 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Node,
    Label,
    Style,
    Props,
    Props0,
}

/// The roles of every container accepted so far, per document.
#[derive(Clone, Debug, Default)]
pub struct Index {
    pub roles: HashMap<ContainerID, Role>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Check 3: not a Loro update.
    NotAnUpdate(String),
    /// Check 4: a change by another peer.
    Peer(u64),
    /// Check 5: would be left pending.
    Gap,
    /// Check 6: V1 to V6.
    Invalid(String),
    /// Check 7: V7.
    TooLarge(String),
}

pub struct Accepted {
    pub staging: LoroDoc,
    pub index: Index,
    /// Whether the update added anything the state did not have.
    pub added: bool,
}

enum RootKind {
    Meta,
    Pages,
    Page(String),
    Tree(String),
}

fn root_kind(id: &ContainerID) -> Option<RootKind> {
    match id {
        ContainerID::Root {
            name,
            container_type,
        } => {
            let n = name.as_str();
            match (n, container_type) {
                ("meta", ContainerType::Map) => Some(RootKind::Meta),
                ("pages", ContainerType::Map) => Some(RootKind::Pages),
                (_, ContainerType::Map) if n.starts_with("page:") => {
                    Some(RootKind::Page(n["page:".len()..].to_owned()))
                }
                (_, ContainerType::Tree) if n.starts_with("tree:") => {
                    Some(RootKind::Tree(n["tree:".len()..].to_owned()))
                }
                _ => None,
            }
        }
        ContainerID::Normal { .. } => None,
    }
}

fn node_map(t: &TreeID) -> ContainerID {
    ContainerID::Normal {
        peer: t.peer,
        counter: t.counter,
        container_type: ContainerType::Map,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// The `<cid>` of a page key (03 "Storage layout").
pub fn cid_of(key: &[u8]) -> String {
    if key.len() <= 512 {
        format!("k{}", hex(key))
    } else {
        use sha2::{Digest, Sha256};
        format!("h{}", hex(&Sha256::digest(key)))
    }
}

/// Whether `cid` names a page present in `pages` (as `true` or `false`).
fn page_listed(doc: &LoroDoc, cid: &str) -> bool {
    let pages = doc.get_map("pages");
    let mut found = false;
    pages.for_each(|k, _| {
        if let Some(bytes) = unhex(k) {
            if cid_of(&bytes) == cid {
                found = true;
            }
        }
    });
    found
}

fn finite(v: &LoroValue) -> bool {
    match v {
        LoroValue::Double(d) => d.is_finite(),
        LoroValue::I64(_) => true,
        _ => false,
    }
}

fn num(v: &LoroValue) -> Option<f64> {
    match v {
        LoroValue::Double(d) if d.is_finite() => Some(*d),
        LoroValue::I64(i) => Some(*i as f64),
        _ => None,
    }
}

fn numbers(v: &LoroValue, n: Option<usize>) -> Option<Vec<f64>> {
    let LoroValue::List(l) = v else {
        return None;
    };
    if let Some(n) = n {
        if l.len() != n {
            return None;
        }
    }
    l.iter().map(num).collect()
}

fn is_str(v: &LoroValue) -> bool {
    matches!(v, LoroValue::String(_))
}

fn strings(v: &LoroValue) -> bool {
    matches!(v, LoroValue::List(l) if l.iter().all(is_str))
}

fn str_len(v: &LoroValue) -> usize {
    match v {
        LoroValue::String(s) => s.len(),
        _ => 0,
    }
}

/// V2 for one key of a node's data map. `Err` names the rule.
fn node_value(key: &str, v: &LoroValue) -> Result<(), String> {
    let ok = match key {
        "id" | "ord" | "style0" | "src" | "tgt" | "praw" => is_str(v),
        "k" => matches!(v, LoroValue::I64(0..=2)),
        "geo" | "rel" | "vis" | "conn" | "coll" => matches!(v, LoroValue::Bool(_)),
        "pos" | "off" | "sp" | "tp" => numbers(v, Some(2)).is_some(),
        "size" => numbers(v, Some(2)).is_some_and(|n| n.iter().all(|x| *x >= 0.0)),
        "alt" => numbers(v, Some(4)).is_some_and(|n| n[2] >= 0.0 && n[3] >= 0.0),
        "pts" => numbers(v, None).is_some_and(|n| n.len() % 2 == 0),
        "pt" => strings(v),
        "label" | "style" | "props" | "props0" => false,
        _ => return Err(format!("V2: `{key}` is not a key of a node's data")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "V2: node `{key}` has the wrong type or shape: {v:?}"
        ))
    }
}

/// The container a node key may hold (V1).
fn node_container(key: &str) -> Option<(ContainerType, Role)> {
    match key {
        "label" => Some((ContainerType::Text, Role::Label)),
        "style" => Some((ContainerType::Map, Role::Style)),
        "props" => Some((ContainerType::Map, Role::Props)),
        "props0" => Some((ContainerType::List, Role::Props0)),
        _ => None,
    }
}

fn page_value(key: &str, v: &LoroValue) -> Result<(), String> {
    let ok = match key {
        "id" | "name" | "ord" | "root" => is_str(v),
        "pw" | "ph" => finite(v) || matches!(v, LoroValue::Null),
        "bg" => is_str(v) || matches!(v, LoroValue::Null),
        "grid" | "shadow" | "math" => matches!(v, LoroValue::Bool(_)),
        "pt" => strings(v),
        _ => return Err(format!("V2: `{key}` is not a key of a page map")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("V2: page `{key}` has the wrong type: {v:?}"))
    }
}

fn style_entry(key: &str, v: &LoroValue) -> Result<(), String> {
    if key.contains(';') || key.contains('=') {
        return Err(format!("V2: style key {key:?} cannot be printed"));
    }
    let plain = |v: &LoroValue| match v {
        LoroValue::String(s) => !s.contains(';'),
        LoroValue::Bool(true) | LoroValue::Null => true,
        _ => false,
    };
    let ok = match v {
        LoroValue::List(l) => {
            l.len() == 3 && plain(&l[0]) && is_str(&l[1]) && matches!(l[2], LoroValue::Bool(_))
        }
        other => plain(other),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("V2: style entry {key:?} is not printable: {v:?}"))
    }
}

/// The value stored at `key` of map `c` in `doc`, if any.
fn map_value(doc: &LoroDoc, c: &ContainerID, key: &str) -> Option<LoroValue> {
    let m = doc.get_container(c.clone())?.into_map().ok()?;
    match m.get(key)? {
        ValueOrContainer::Value(v) => Some(v),
        ValueOrContainer::Container(c) => Some(LoroValue::Container(c.id())),
    }
}

/// The node of `tree` whose element id is the page's `root`.
fn root_node(doc: &LoroDoc, cid: &str) -> Option<TreeID> {
    let root_id = map_value(
        doc,
        &ContainerID::new_root(&format!("page:{cid}"), ContainerType::Map),
        "root",
    )?;
    let LoroValue::String(root_id) = root_id else {
        return None;
    };
    let tree = doc.get_tree(format!("tree:{cid}").as_str());
    tree.roots().into_iter().find(|t| {
        map_value(doc, &node_map(t), "id")
            .is_some_and(|v| matches!(&v, LoroValue::String(s) if s.as_str() == root_id.as_str()))
    })
}

fn node_k(doc: &LoroDoc, t: &TreeID) -> Option<i64> {
    match map_value(doc, &node_map(t), "k")? {
        LoroValue::I64(k) => Some(k),
        _ => None,
    }
}

/// Every alive element across the document's trees.
pub fn element_count(doc: &LoroDoc) -> usize {
    let mut n = 0;
    if let LoroValue::Map(m) = doc.get_value() {
        for k in m.keys() {
            if k.starts_with("tree:") {
                n += doc.get_tree(k.as_str()).nodes().len();
            }
        }
    }
    n
}

/// Checks a client update against the document's state `pre` (08 checks 3
/// to 7). `peer` is the socket's peer; `encoded` the size of the stored state
/// before it (snapshot plus log).
pub fn check(
    pre: &LoroDoc,
    index: &Index,
    update: &[u8],
    peer: u64,
    encoded: usize,
    checks: Checks,
) -> Result<Accepted, Verdict> {
    // 3: a Loro update, not a snapshot.
    let meta = LoroDoc::decode_import_blob_meta(update, true)
        .map_err(|e| Verdict::NotAnUpdate(format!("not a Loro update: {e}")))?;
    if !matches!(
        meta.mode,
        loro::EncodedBlobMode::Updates | loro::EncodedBlobMode::OutdatedRle
    ) {
        return Err(Verdict::NotAnUpdate(format!(
            "a {:?}, not an update",
            meta.mode
        )));
    }
    // 4: every change by the socket's peer.
    if checks.peer {
        for (p, end) in meta.partial_end_vv.iter() {
            let start = meta.partial_start_vv.get(p).copied().unwrap_or(0);
            if *end > start && *p != peer {
                return Err(Verdict::Peer(*p));
            }
        }
    }
    // 5: pending.
    let staging = pre.fork();
    let before = pre.oplog_vv();
    let status = staging
        .import(update)
        .map_err(|e| Verdict::NotAnUpdate(format!("does not import: {e}")))?;
    if status.pending.is_some() && checks.gap {
        return Err(Verdict::Gap);
    }
    let after = staging.oplog_vv();
    let added = after != before;
    let mut index = index.clone();
    if !added {
        return Ok(Accepted {
            staging,
            index,
            added,
        });
    }
    // 6: content, operation by operation.
    content(pre, &staging, &before, &after, &mut index, checks)?;
    // 7: size of the result.
    if element_count(&staging) > MAX_ELEMENTS {
        return Err(Verdict::TooLarge(format!(
            "V7: more than {MAX_ELEMENTS} elements"
        )));
    }
    if encoded + update.len() > 64 * 1024 * 1024 {
        return Err(Verdict::TooLarge("V7: encoded state over 64 MiB".into()));
    }
    Ok(Accepted {
        staging,
        index,
        added,
    })
}

/// The content rules over the changes between `before` and `after`.
pub fn content(
    pre: &LoroDoc,
    staging: &LoroDoc,
    before: &VersionVector,
    after: &VersionVector,
    index: &mut Index,
    checks: Checks,
) -> Result<(), Verdict> {
    let json = staging
        .export_json_updates_without_peer_compression(before, after)
        .map_err(|e| Verdict::Invalid(format!("cannot read the changes: {e}")))?;
    let inv = |s: String| Err(Verdict::Invalid(s));
    // Values written earlier in this update to write-once keys.
    let mut written: HashMap<(ContainerID, String), LoroValue> = HashMap::new();
    let mut moved: Vec<(String, TreeID)> = Vec::new();
    let mut texts: Vec<ContainerID> = Vec::new();
    for change in &json.changes {
        for op in &change.ops {
            let c = &op.container;
            let rk = root_kind(c);
            let role = index.roles.get(c).copied();
            if rk.is_none() && role.is_none() && checks.containers {
                if let ContainerID::Root { name, .. } = c {
                    return inv(format!("V1: a write to the root container {name:?}"));
                }
                return inv(format!("V1: a write to {c}, which schema 1 does not have"));
            }
            if let Some(RootKind::Page(cid) | RootKind::Tree(cid)) = &rk {
                if checks.containers && !page_listed(staging, cid) {
                    return inv(format!("V1: {c} names no page in `pages`"));
                }
            }
            // Whether this map write won its race; with `all_ops` off only
            // winners are judged (the `winning-ops-only` fault).
            let won = |key: &str, v: &LoroValue| {
                checks.all_ops || map_value(staging, c, key).as_ref() == Some(v)
            };
            match (&op.content, &rk, role) {
                (JsonOpContent::Map(m), Some(RootKind::Meta), _) => {
                    let key = match m {
                        JsonMapOp::Insert { key, .. } | JsonMapOp::Delete { key } => key,
                    };
                    match key.as_str() {
                        "schema" if checks.schema => {
                            return inv("V3: meta.schema is written only by the server".into())
                        }
                        "pt" if checks.passthrough => {
                            return inv("V4: meta.pt is never written by a client".into())
                        }
                        "schema" | "pt" => {}
                        "countPages" => {
                            if let JsonMapOp::Insert { value, .. } = m {
                                if checks.types
                                    && won(key, value)
                                    && !matches!(
                                        value,
                                        LoroValue::Bool(_)
                                            | LoroValue::String(_)
                                            | LoroValue::I64(_)
                                            | LoroValue::Double(_)
                                            | LoroValue::Null
                                    )
                                {
                                    return inv(format!("V2: meta.countPages {value:?}"));
                                }
                            }
                        }
                        other if checks.types => {
                            return inv(format!("V2: `{other}` is not a key of meta"))
                        }
                        _ => {}
                    }
                }
                (JsonOpContent::Map(m), Some(RootKind::Pages), _) => match m {
                    JsonMapOp::Insert { key, value } => {
                        if checks.types && won(key, value) {
                            if !matches!(value, LoroValue::Bool(_)) {
                                return inv(format!("V2: pages[{key:?}] must be a boolean"));
                            }
                            if unhex(key).is_none() {
                                return inv(format!("V2: pages key {key:?} is not hexadecimal"));
                            }
                        }
                    }
                    JsonMapOp::Delete { key } => {
                        if checks.types {
                            return inv(format!(
                                "V2: pages[{key:?}] deleted; removing a page is writing false"
                            ));
                        }
                    }
                },
                (JsonOpContent::Map(m), Some(RootKind::Page(_)), _) => {
                    let (key, value) = match m {
                        JsonMapOp::Insert { key, value } => (key, Some(value)),
                        JsonMapOp::Delete { key } => (key, None),
                    };
                    if matches!(key.as_str(), "pt" | "root") && checks.passthrough {
                        write_once(pre, c, key, value, &mut written)?;
                    }
                    if let Some(v) = value {
                        if checks.types && won(key, v) {
                            page_value(key, v).or_else(inv)?;
                        }
                        if key == "name" && str_len(v) > MAX_TEXT_FIELD {
                            return inv("V6: a page name over 64 KiB".into());
                        }
                    }
                }
                (JsonOpContent::Tree(t), Some(RootKind::Tree(cid)), _) => match t {
                    JsonTreeOp::Create { target, .. } => {
                        index.roles.insert(node_map(target), Role::Node);
                        moved.push((cid.clone(), *target));
                    }
                    JsonTreeOp::Move { target, .. } => {
                        if checks.layers && root_node(pre, cid) == Some(*target) {
                            return inv("V5: the page's root node was moved".into());
                        }
                        moved.push((cid.clone(), *target));
                    }
                    JsonTreeOp::Delete { target } => {
                        if checks.layers && root_node(pre, cid) == Some(*target) {
                            return inv("V5: the page's root node was deleted".into());
                        }
                    }
                },
                (JsonOpContent::Map(m), None, Some(Role::Node)) => {
                    let (key, value) = match m {
                        JsonMapOp::Insert { key, value } => (key, Some(value)),
                        JsonMapOp::Delete { key } => (key, None),
                    };
                    if matches!(key.as_str(), "id" | "k" | "pt") && checks.passthrough {
                        write_once(pre, c, key, value, &mut written)?;
                    }
                    match value {
                        Some(LoroValue::Container(child)) => match node_container(key) {
                            Some((kind, r)) if child.container_type() == kind => {
                                index.roles.insert(child.clone(), r);
                                if r == Role::Label {
                                    texts.push(child.clone());
                                }
                            }
                            _ if checks.containers => {
                                return inv(format!(
                                    "V1: node `{key}` holds a {:?} container",
                                    child.container_type()
                                ))
                            }
                            _ => {
                                index.roles.insert(child.clone(), Role::Props);
                            }
                        },
                        Some(v) => {
                            if checks.types && won(key, v) {
                                node_value(key, v).or_else(inv)?;
                            }
                            if matches!(key.as_str(), "id" | "style0")
                                && str_len(v) > MAX_TEXT_FIELD
                            {
                                return inv(format!("V6: `{key}` over 64 KiB"));
                            }
                        }
                        None => {
                            if checks.types
                                && !matches!(
                                    key.as_str(),
                                    "id" | "k"
                                        | "ord"
                                        | "label"
                                        | "style0"
                                        | "style"
                                        | "geo"
                                        | "pos"
                                        | "size"
                                        | "rel"
                                        | "off"
                                        | "sp"
                                        | "tp"
                                        | "pts"
                                        | "alt"
                                        | "src"
                                        | "tgt"
                                        | "vis"
                                        | "conn"
                                        | "coll"
                                        | "props"
                                        | "props0"
                                        | "pt"
                                        | "praw"
                                )
                            {
                                return inv(format!("V2: `{key}` is not a key of a node's data"));
                            }
                        }
                    }
                }
                (JsonOpContent::Map(m), None, Some(Role::Style)) => {
                    if let JsonMapOp::Insert { key, value } = m {
                        if checks.types && won(key, value) {
                            style_entry(key, value).or_else(inv)?;
                        }
                        let n = match value {
                            LoroValue::List(l) => l.first().map(str_len).unwrap_or(0),
                            v => str_len(v),
                        };
                        if n > MAX_TEXT_FIELD {
                            return inv("V6: a style value over 64 KiB".into());
                        }
                    } else if let JsonMapOp::Delete { key } = m {
                        if checks.types && (key.contains(';') || key.contains('=')) {
                            return inv(format!("V2: style key {key:?} cannot be printed"));
                        }
                    }
                }
                (JsonOpContent::Map(m), None, Some(Role::Props)) => {
                    if let JsonMapOp::Insert { key, value } = m {
                        if checks.types && won(key, value) && !is_str(value) {
                            return inv(format!("V2: property {key:?} is not a string"));
                        }
                        if key.len() > MAX_TEXT_FIELD || str_len(value) > MAX_TEXT_FIELD {
                            return inv("V6: a property key or value over 64 KiB".into());
                        }
                    }
                }
                (JsonOpContent::Text(t), None, Some(Role::Label)) => {
                    if let JsonTextOp::Mark { .. } = t {
                        if checks.types {
                            return inv("V2: rich-text marks in a label".into());
                        }
                    }
                    texts.push(c.clone());
                }
                (JsonOpContent::List(l), None, Some(Role::Props0)) => {
                    if let JsonListOp::Insert { value, .. } = l {
                        if checks.types && !value.iter().all(is_str) {
                            return inv("V2: props0 holds a value that is not a string".into());
                        }
                        if let Some(child) = value.iter().find_map(|v| match v {
                            LoroValue::Container(c) => Some(c.clone()),
                            _ => None,
                        }) {
                            if checks.containers {
                                return inv(format!("V1: props0 holds the container {child}"));
                            }
                        }
                    }
                }
                (JsonOpContent::MovableList(JsonMovableListOp::Insert { .. }), ..)
                | (JsonOpContent::MovableList(_), ..) => {
                    if checks.containers {
                        return inv(format!("V1: a movable list {c} is not in the layout"));
                    }
                }
                (content, _, _) => {
                    if checks.containers {
                        return inv(format!(
                            "V1: {} on {c}, which holds no such container kind",
                            kind_name(content)
                        ));
                    }
                }
            }
        }
    }
    if checks.layers {
        for (cid, t) in &moved {
            tree_shape(staging, cid, t)?;
        }
    }
    for t in texts {
        if let Some(text) = staging
            .get_container(t.clone())
            .and_then(|c| c.into_text().ok())
        {
            if text.len_utf8() > MAX_LABEL {
                return inv("V6: a label over 1 MiB".into());
            }
        }
    }
    Ok(())
}

fn kind_name(c: &JsonOpContent) -> &'static str {
    match c {
        JsonOpContent::List(_) => "a list operation",
        JsonOpContent::MovableList(_) => "a movable list operation",
        JsonOpContent::Map(_) => "a map operation",
        JsonOpContent::Text(_) => "a text operation",
        JsonOpContent::Tree(_) => "a tree operation",
        JsonOpContent::Future(_) => "an unknown operation",
    }
}

/// V4: a write-once key keeps its first value.
fn write_once(
    pre: &LoroDoc,
    c: &ContainerID,
    key: &str,
    value: Option<&LoroValue>,
    written: &mut HashMap<(ContainerID, String), LoroValue>,
) -> Result<(), Verdict> {
    let slot = (c.clone(), key.to_owned());
    let old = written
        .get(&slot)
        .cloned()
        .or_else(|| map_value(pre, c, key));
    match (old, value) {
        (Some(_), None) => Err(Verdict::Invalid(format!("V4: write-once `{key}` deleted"))),
        (Some(o), Some(v)) if o != *v => Err(Verdict::Invalid(format!(
            "V4: write-once `{key}` set to a different value"
        ))),
        (_, Some(v)) => {
            written.insert(slot, v.clone());
            Ok(())
        }
        (None, None) => Ok(()),
    }
}

/// V5 for one node the update created or moved, read in the result.
fn tree_shape(staging: &LoroDoc, cid: &str, t: &TreeID) -> Result<(), Verdict> {
    let tree = staging.get_tree(format!("tree:{cid}").as_str());
    let Some(parent) = tree.parent(*t) else {
        return Ok(());
    };
    let root = root_node(staging, cid);
    let k = node_k(staging, t);
    match parent {
        TreeParentId::Deleted | TreeParentId::Unexist => Ok(()),
        TreeParentId::Root => {
            if Some(*t) == root {
                return Ok(());
            }
            if map_value(staging, &node_map(t), "praw").is_some() {
                return Ok(());
            }
            Err(Verdict::Invalid(
                "V5: a node at the top of the tree that is not the root and carries no `praw`"
                    .into(),
            ))
        }
        TreeParentId::Node(p) => {
            let under_root = Some(p) == root;
            if under_root && k != Some(0) {
                return Err(Verdict::Invalid(
                    "V5: a node directly under the root that is not a layer (k 0)".into(),
                ));
            }
            if k == Some(0) && !under_root {
                return Err(Verdict::Invalid(
                    "V5: a layer (k 0) that is not directly under the root".into(),
                ));
            }
            Ok(())
        }
    }
}

/// The roles of every container in a state built by the server itself, read
/// from its whole history.
pub fn index_of(doc: &LoroDoc) -> Index {
    let mut index = Index::default();
    let empty = VersionVector::default();
    if let Ok(json) = doc.export_json_updates_without_peer_compression(&empty, &doc.oplog_vv()) {
        for change in &json.changes {
            for op in &change.ops {
                match &op.content {
                    JsonOpContent::Tree(JsonTreeOp::Create { target, .. }) => {
                        index.roles.insert(node_map(target), Role::Node);
                    }
                    JsonOpContent::Map(JsonMapOp::Insert {
                        key,
                        value: LoroValue::Container(child),
                    }) if index.roles.get(&op.container) == Some(&Role::Node) => {
                        if let Some((_, r)) = node_container(key) {
                            index.roles.insert(child.clone(), r);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    index
}

/// A Loro snapshot of `doc`.
pub fn snapshot(doc: &LoroDoc) -> Vec<u8> {
    doc.export(ExportMode::Snapshot).unwrap_or_default()
}
