//! What a sync server needs from the replica (docs/specs/08-collaboration-and-server.md,
//! "Sync protocol contract"): reading an update's peers, the update check V1 to V7,
//! and the server's live copy of a document ([`LiveDoc`]).
//!
//! The check imports a client's update into a staging copy of the live state, reads
//! the update's operations in Loro's JSON change form (every operation, not only
//! those that win their last-writer-wins race), and judges them against the storage
//! layout of `schema.rs`. Old values (for the write-once rules) come from the live
//! state, which the update has not touched yet. Only an accepted update reaches the
//! live state.

use std::collections::{HashMap, HashSet};

use loro::{
    ContainerID, ContainerTrait, ContainerType, ExportMode, Index, JsonOpContent, LoroDoc,
    LoroValue, TreeID, TreeParentId, ValueOrContainer, VersionVector,
};

use crate::replica::{LoadError, Replica};
use crate::schema::{self, key, META, PAGES, PAGE_PREFIX, SCHEMA_VERSION, TREE_PREFIX};

/// Limits of the content rules V6 and V7 (08 "Limits", A14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Most UTF-8 bytes of one label (V6).
    pub label_bytes: usize,
    /// Most UTF-8 bytes of a style string, element id, property key or value, page
    /// name (V6).
    pub text_bytes: usize,
    /// Most elements in the document (V7).
    pub elements: usize,
    /// Most bytes of the encoded state: last snapshot plus log since (V7).
    pub state_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            label_bytes: 1 << 20,
            text_bytes: 64 << 10,
            elements: 50_000,
            state_bytes: 64 << 20,
        }
    }
}

/// Why an update was not accepted, in the order the contract checks (08 "Updates,
/// acks and nacks", steps 3 to 7).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// Step 3: not a Loro update (undecodable, or a snapshot).
    #[error("not an update: {0}")]
    NotAnUpdate(String),
    /// Step 4: a change is authored by another peer.
    #[error("a change is authored by peer {0}, not the connection's")]
    Peer(u64),
    /// Step 5: the update depends on changes the server does not have.
    #[error("the update depends on changes the server does not have")]
    Gap,
    /// Step 6: a content rule (V1 to V6) is broken; `rule` is `V1` to `V6`.
    #[error("{rule}: {message}")]
    Invalid { rule: &'static str, message: String },
    /// Step 7: the document would be too large (V7).
    #[error("V7: {0}")]
    TooLarge(String),
}

impl Refusal {
    fn rule(rule: &'static str, message: impl Into<String>) -> Self {
        Refusal::Invalid {
            rule,
            message: message.into(),
        }
    }
}

/// What can be read from an update without applying it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// The peers that authored the changes in it, ascending.
    pub peers: Vec<u64>,
    /// Number of changes.
    pub changes: u32,
}

/// Reads an update's authors. Refuses (step 3) bytes that are not a Loro update, and
/// snapshots of any kind.
pub fn read_update(bytes: &[u8]) -> Result<UpdateInfo, Refusal> {
    let meta = LoroDoc::decode_import_blob_meta(bytes, true)
        .map_err(|e| Refusal::NotAnUpdate(e.to_string()))?;
    match meta.mode {
        loro::EncodedBlobMode::Updates | loro::EncodedBlobMode::OutdatedRle => {}
        other => return Err(Refusal::NotAnUpdate(format!("a {other}, not an update"))),
    }
    let mut peers: Vec<u64> = meta.partial_end_vv.keys().copied().collect();
    peers.extend(meta.partial_start_vv.keys().copied());
    peers.sort_unstable();
    peers.dedup();
    Ok(UpdateInfo {
        peers,
        changes: meta.change_num,
    })
}

/// V6 and the element count of V7 on a plain document: what a whole-document save
/// must meet (08 "Whole-document saves alongside live sessions": a body that would
/// break V6 or V7 is refused). The encoded size is the caller's to check.
pub fn check_document(document: &diagrove_model::Document, limits: &Limits) -> Result<(), Refusal> {
    let text = |n: usize, what: &str| {
        if n > limits.text_bytes {
            Err(Refusal::rule(
                "V6",
                format!("{what} is {n} bytes, over {}", limits.text_bytes),
            ))
        } else {
            Ok(())
        }
    };
    let mut elements = 0usize;
    for page in &document.pages {
        text(page.name.len(), "a page name")?;
        for e in page.elements() {
            elements += 1;
            text(e.id.len(), "an element id")?;
            text(e.style.to_string().len(), "a style string")?;
            if e.label.len() > limits.label_bytes {
                return Err(Refusal::rule(
                    "V6",
                    format!(
                        "a label is {} bytes, over {}",
                        e.label.len(),
                        limits.label_bytes
                    ),
                ));
            }
            for (k, v) in &e.metadata {
                text(k.len(), "a property name")?;
                text(v.len(), "a property value")?;
            }
        }
    }
    if elements > limits.elements {
        return Err(Refusal::TooLarge(format!(
            "{elements} elements, over {}",
            limits.elements
        )));
    }
    Ok(())
}

/// An accepted update (the outcome of [`LiveDoc::check`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// False when the update brought nothing the live state did not have (a
    /// duplicate or a resend): such an update is neither logged nor broadcast.
    pub added: bool,
}

/// The server's authoritative copy of one document's CRDT state.
pub struct LiveDoc {
    doc: LoroDoc,
    /// `doc` plus the update being checked. Valid while its version equals `doc`'s
    /// (or `doc`'s plus the last accepted update); rebuilt otherwise.
    staging: Option<LoroDoc>,
    /// Containers of deleted nodes (label, style, props) by id: their path cannot be
    /// read from the state. Filled on demand.
    orphans: HashMap<ContainerID, (ContainerID, Role)>,
}

impl LiveDoc {
    /// Loads a snapshot at the current schema (migrate older ones first with
    /// [`crate::migrate`]).
    pub fn load(snapshot: &[u8]) -> Result<Self, LoadError> {
        let doc = LoroDoc::new();
        doc.set_record_timestamp(false);
        doc.import(snapshot)
            .map_err(|e| LoadError::Decode(e.to_string()))?;
        let live = Self::wrap(doc);
        match live.schema_version() {
            v if v > SCHEMA_VERSION => Err(LoadError::SchemaTooNew { found: v }),
            v if v < SCHEMA_VERSION => Err(LoadError::NeedsMigration { found: v }),
            _ => Ok(live),
        }
    }

    /// The live state of a document built from a plain document (a `.drawio`
    /// import), written under `peer`. Returns the state and the update that wrote it.
    pub fn from_document(
        document: &diagrove_model::Document,
        peer: u64,
    ) -> Result<(Self, Vec<u8>), crate::OpError> {
        let replica = Replica::from_document(document, peer)?;
        let bytes = replica
            .doc
            .export(ExportMode::all_updates())
            .map_err(|e| crate::OpError::Storage(e.to_string()))?;
        let doc = LoroDoc::new();
        doc.set_record_timestamp(false);
        doc.import(&bytes)?;
        Ok((Self::wrap(doc), bytes))
    }

    fn wrap(doc: LoroDoc) -> Self {
        LiveDoc {
            doc,
            staging: None,
            orphans: HashMap::new(),
        }
    }

    /// Imports updates the server stored itself (its log, at load). Not checked.
    pub fn import_trusted(&mut self, bytes: &[u8]) -> Result<(), LoadError> {
        self.doc
            .import(bytes)
            .map_err(|e| LoadError::Decode(e.to_string()))?;
        self.staging = None;
        Ok(())
    }

    /// `meta.schema` of the state (0 when absent).
    pub fn schema_version(&self) -> i64 {
        match self.doc.get_map(META).get(key::SCHEMA) {
            Some(ValueOrContainer::Value(LoroValue::I64(v))) => v,
            _ => 0,
        }
    }

    /// The version vector, encoded (`welcome.vv`).
    pub fn version(&self) -> Vec<u8> {
        self.doc.oplog_vv().encode()
    }

    /// Everything the state has that a replica at `version` lacks. `None` when
    /// `version` cannot be decoded or is older than the history trim point: such a
    /// client must be reset.
    pub fn updates_since(&self, version: &[u8]) -> Option<Vec<u8>> {
        let vv = VersionVector::decode(version).ok()?;
        if !self.covers(&vv) {
            return None;
        }
        self.doc.export(ExportMode::updates(&vv)).ok()
    }

    /// True when a replica at `vv` can be brought up to date with updates: it has
    /// everything below the history trim point.
    fn covers(&self, vv: &VersionVector) -> bool {
        let since = self.doc.shallow_since_vv().to_vv();
        since
            .iter()
            .all(|(peer, counter)| vv.get(peer).copied().unwrap_or(0) >= *counter)
    }

    /// The whole state with history.
    pub fn snapshot(&self) -> Vec<u8> {
        self.doc.export(ExportMode::Snapshot).unwrap_or_default()
    }

    /// The state without history older than now.
    pub fn shallow_snapshot(&self) -> Vec<u8> {
        self.doc
            .export(ExportMode::shallow_snapshot(&self.doc.oplog_frontiers()))
            .unwrap_or_default()
    }

    /// True when history was trimmed (the state is a shallow snapshot).
    pub fn is_trimmed(&self) -> bool {
        self.doc.is_shallow()
    }

    /// A replica of the current state writing under `peer`, to read the plain
    /// document or to make a server write.
    pub fn replica(&self, peer: u64) -> Replica {
        Replica::wrap(self.doc.fork(), peer)
    }

    /// The current document as plain data.
    pub fn document(&self) -> diagrove_model::Document {
        self.replica(0).document().clone()
    }

    /// Number of elements on the pages that exist.
    pub fn element_count(&self) -> usize {
        count_elements(&self.doc)
    }

    /// The difference between the live state and `target`, as one change under `peer`
    /// (08 "Whole-document saves alongside live sessions"; restore). `None` when the
    /// state already reads as `target`. The live state is not changed: once the update
    /// is stored, apply it with [`LiveDoc::accept`].
    pub fn diff_to(
        &self,
        target: &diagrove_model::Document,
        peer: u64,
    ) -> Result<Option<Vec<u8>>, crate::OpError> {
        let mut replica = self.replica(peer);
        let before = self.doc.oplog_vv();
        if !replica.write_document_diff(target)? {
            return Ok(None);
        }
        replica
            .doc
            .export(ExportMode::updates(&before))
            .map(Some)
            .map_err(|e| crate::OpError::Storage(e.to_string()))
    }

    /// Imports an update [`LiveDoc::check`] accepted, or one [`LiveDoc::diff_to`] made.
    pub fn accept(&mut self, update: &[u8]) -> Result<(), LoadError> {
        self.doc
            .import(update)
            .map_err(|e| LoadError::Decode(e.to_string()))?;
        Ok(())
    }

    /// Checks a client's update, written under `author`, against the contract's
    /// steps 3 to 7. `state_bytes` is the encoded state before the update (last
    /// snapshot plus log since). Nothing reaches the live state; on success call
    /// [`LiveDoc::accept`] once the update is stored.
    pub fn check(
        &mut self,
        update: &[u8],
        author: u64,
        limits: &Limits,
        state_bytes: u64,
    ) -> Result<Checked, Refusal> {
        let info = read_update(update)?;
        if let Some(&other) = info.peers.iter().find(|&&p| p != author) {
            return Err(Refusal::Peer(other));
        }
        let before = self.doc.oplog_vv();
        let staging = match self.staging.take() {
            Some(s) if s.oplog_vv() == before => s,
            _ => {
                let s = self.doc.fork();
                s.set_record_timestamp(false);
                s
            }
        };
        let status = match staging.import(update) {
            Ok(status) => status,
            Err(e) => return Err(Refusal::NotAnUpdate(e.to_string())),
        };
        if status.pending.is_some() {
            return Err(Refusal::Gap);
        }
        let after = staging.oplog_vv();
        if after == before {
            self.staging = Some(staging);
            return Ok(Checked { added: false });
        }
        let verdict = Judge::new(&self.doc, &staging, &mut self.orphans, limits)
            .judge(&before, &after)
            .and_then(|()| {
                let total = state_bytes.saturating_add(update.len() as u64);
                if total > limits.state_bytes {
                    Err(Refusal::TooLarge(format!(
                        "the encoded state would be {total} bytes, over {}",
                        limits.state_bytes
                    )))
                } else {
                    Ok(())
                }
            });
        match verdict {
            Ok(()) => {
                self.staging = Some(staging);
                Ok(Checked { added: true })
            }
            Err(e) => Err(e),
        }
    }
}

fn count_elements(doc: &LoroDoc) -> usize {
    live_page_keys(doc)
        .iter()
        .map(|k| doc.get_tree(schema::tree_name(k)).get_nodes(false).len())
        .sum()
}

/// Page keys whose `pages` entry is `true`.
fn live_page_keys(doc: &LoroDoc) -> Vec<String> {
    let mut keys = Vec::new();
    doc.get_map(PAGES).for_each(|k, v| {
        if matches!(v, ValueOrContainer::Value(LoroValue::Bool(true))) {
            keys.extend(schema::key_from_stored(k));
        }
    });
    keys
}

/// Every page key in `pages`, present as `true` or `false`.
fn all_page_keys(doc: &LoroDoc) -> Vec<String> {
    let mut keys = Vec::new();
    doc.get_map(PAGES)
        .for_each(|k, _| keys.extend(schema::key_from_stored(k)));
    keys
}

/// What a container is in the layout.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Role {
    Meta,
    Pages,
    /// `page:<cid>`.
    Page(String),
    /// `tree:<cid>`.
    Tree(String),
    /// A node's record; the page's container id.
    Node(String, TreeID),
    /// A record's `label`, `style` or `props`; the page's container id.
    Label(String),
    Style(String, TreeID),
    Props(String),
}

/// Keys of a passthrough list that honest operations rewrite: comments that move to
/// the next element when one is deleted (`#lead`, `#root-tail`) and the wrapper a
/// property adds (`#wrapper`). Everything else in a passthrough is write-once.
const REWRITTEN_PASSTHROUGH: [&str; 3] = ["#lead", "#root-tail", "#wrapper"];

fn fixed_passthrough(v: Option<&LoroValue>) -> Vec<(String, String)> {
    schema::passthrough(v)
        .into_iter()
        .filter(|(k, _)| !REWRITTEN_PASSTHROUGH.contains(&k.as_str()))
        .collect()
}

struct Judge<'a> {
    live: &'a LoroDoc,
    staging: &'a LoroDoc,
    orphans: &'a mut HashMap<ContainerID, (ContainerID, Role)>,
    limits: &'a Limits,
    /// Container id -> page key, for every key in `pages` before or after.
    pages: HashMap<String, String>,
    /// Container ids of pages that exist (`true`) after the update.
    live_after: HashSet<String>,
    /// Containers created in this update by a map insert: child -> role.
    created: HashMap<ContainerID, Role>,
    roles: HashMap<ContainerID, Option<Role>>,
    /// First value this update wrote to a write-once key.
    written: HashMap<(ContainerID, String), Option<LoroValue>>,
    tree_names: Option<Vec<String>>,
    labels: HashSet<ContainerID>,
    styled: HashSet<(String, TreeID)>,
    tree_changed: bool,
}

impl<'a> Judge<'a> {
    fn new(
        live: &'a LoroDoc,
        staging: &'a LoroDoc,
        orphans: &'a mut HashMap<ContainerID, (ContainerID, Role)>,
        limits: &'a Limits,
    ) -> Self {
        let mut pages = HashMap::new();
        for k in all_page_keys(live)
            .into_iter()
            .chain(all_page_keys(staging))
        {
            pages.insert(schema::container_id(&k), k);
        }
        // Pages whose key an undo removed from `pages` keep their containers, and
        // concurrent edits to them stay honest.
        if let LoroValue::Map(roots) = live.get_value() {
            for name in roots.keys() {
                if let Some(cid) = name
                    .strip_prefix(PAGE_PREFIX)
                    .or_else(|| name.strip_prefix(TREE_PREFIX))
                {
                    pages.entry(cid.to_owned()).or_default();
                }
            }
        }
        let live_after = live_page_keys(staging)
            .iter()
            .map(|k| schema::container_id(k))
            .collect();
        Judge {
            live,
            staging,
            orphans,
            limits,
            pages,
            live_after,
            created: HashMap::new(),
            roles: HashMap::new(),
            written: HashMap::new(),
            tree_names: None,
            labels: HashSet::new(),
            styled: HashSet::new(),
            tree_changed: false,
        }
    }

    fn judge(mut self, before: &VersionVector, after: &VersionVector) -> Result<(), Refusal> {
        let json = self
            .staging
            .export_json_updates_without_peer_compression(before, after)
            .map_err(|e| Refusal::NotAnUpdate(e.to_string()))?;
        for change in &json.changes {
            for op in &change.ops {
                let role = self.role(&op.container)?;
                self.op(&op.container, role, &op.content)?;
            }
        }
        self.sizes()?;
        if self.tree_changed {
            let n = count_elements(self.staging);
            if n > self.limits.elements {
                return Err(Refusal::TooLarge(format!(
                    "{n} elements, over {}",
                    self.limits.elements
                )));
            }
        }
        Ok(())
    }

    fn known_page(&self, cid: &str) -> Result<(), Refusal> {
        if self.pages.contains_key(cid) {
            Ok(())
        } else {
            Err(Refusal::rule(
                "V1",
                format!("no page in `pages` has the container id {cid:?}"),
            ))
        }
    }

    fn role(&mut self, id: &ContainerID) -> Result<Role, Refusal> {
        if let Some(r) = self.roles.get(id) {
            return r.clone().ok_or_else(|| {
                Refusal::rule("V1", format!("container {id} is not in the layout"))
            });
        }
        let role = self.find_role(id)?;
        self.roles.insert(id.clone(), role.clone());
        role.ok_or_else(|| Refusal::rule("V1", format!("container {id} is not in the layout")))
    }

    fn find_role(&mut self, id: &ContainerID) -> Result<Option<Role>, Refusal> {
        let ty = id.container_type();
        match id {
            ContainerID::Root { name, .. } => {
                let name: &str = name;
                let role = if name == META {
                    Role::Meta
                } else if name == PAGES {
                    Role::Pages
                } else if let Some(cid) = name.strip_prefix(PAGE_PREFIX) {
                    self.known_page(cid)?;
                    Role::Page(cid.to_owned())
                } else if let Some(cid) = name.strip_prefix(TREE_PREFIX) {
                    self.known_page(cid)?;
                    if ty != ContainerType::Tree {
                        return Ok(None);
                    }
                    return Ok(Some(Role::Tree(cid.to_owned())));
                } else {
                    return Ok(None);
                };
                Ok((ty == ContainerType::Map).then_some(role))
            }
            ContainerID::Normal { peer, counter, .. } => {
                if let Some(r) = self.created.get(id) {
                    return Ok(Some(r.clone()));
                }
                if ty == ContainerType::Map {
                    let node = TreeID::new(*peer, *counter);
                    for cid in self.trees() {
                        let tree = self.staging.get_tree(format!("{TREE_PREFIX}{cid}"));
                        if tree.contains(node) {
                            return Ok(Some(Role::Node(cid, node)));
                        }
                    }
                }
                if let Some(path) = self.staging.get_path_to_container(id) {
                    return Ok(self.role_from_path(&path));
                }
                if !self.orphans.contains_key(id) {
                    self.scan_orphans();
                }
                Ok(self.orphans.get(id).map(|(_, r)| r.clone()))
            }
        }
    }

    /// Container ids of every page tree in the state, including pages whose key
    /// an undo removed from `pages`.
    fn trees(&mut self) -> Vec<String> {
        if self.tree_names.is_none() {
            let mut names: Vec<String> = self.pages.keys().cloned().collect();
            if let LoroValue::Map(roots) = self.staging.get_value() {
                for name in roots.keys() {
                    if let Some(cid) = name.strip_prefix(TREE_PREFIX) {
                        if !names.iter().any(|n| n == cid) {
                            names.push(cid.to_owned());
                        }
                    }
                }
            }
            self.tree_names = Some(names);
        }
        self.tree_names.clone().unwrap_or_default()
    }

    fn role_from_path(&self, path: &[(ContainerID, Index)]) -> Option<Role> {
        let [(tree, _), (_, Index::Node(node)), (child, Index::Key(k))] = path else {
            return None;
        };
        let ContainerID::Root { name, .. } = tree else {
            return None;
        };
        let cid = name.strip_prefix(TREE_PREFIX)?.to_owned();
        child_role(&cid, *node, k, child.container_type())
    }

    /// Records the label, style and props containers of every deleted node.
    fn scan_orphans(&mut self) {
        for cid in self.trees() {
            let cid = &cid;
            let tree = self.staging.get_tree(format!("{TREE_PREFIX}{cid}"));
            for node in tree.get_nodes(true) {
                // Deleted, or under a deleted node.
                if node.parent != TreeParentId::Deleted
                    && !tree.is_node_deleted(&node.id).unwrap_or(false)
                {
                    continue;
                }
                let Ok(meta) = tree.get_meta(node.id) else {
                    continue;
                };
                for k in [key::LABEL, key::STYLE, key::PROPS] {
                    if let Some(ValueOrContainer::Container(c)) = meta.get(k) {
                        let child = c.id();
                        if let Some(role) = child_role(cid, node.id, k, child.container_type()) {
                            self.orphans.insert(child, (meta.id(), role));
                        }
                    }
                }
            }
        }
    }

    /// True when the container held anything before the update: a page map with its
    /// fields, or a node's record.
    fn existed(&self, container: &ContainerID) -> bool {
        match container {
            ContainerID::Root { .. } => !self.live.get_map(container.clone()).is_empty(),
            ContainerID::Normal { .. } => self.live.has_container(container),
        }
    }

    fn live_value(&self, container: &ContainerID, k: &str) -> Option<LoroValue> {
        if !self.live.has_container(container) {
            return None;
        }
        match self.live.get_map(container.clone()).get(k) {
            Some(ValueOrContainer::Value(v)) => Some(v),
            Some(ValueOrContainer::Container(c)) => Some(LoroValue::Container(c.id())),
            None => None,
        }
    }

    /// V4: a write-once key keeps its first value. `new` is `None` for a delete.
    fn write_once(
        &mut self,
        container: &ContainerID,
        k: &str,
        new: Option<&LoroValue>,
        same: impl Fn(Option<&LoroValue>, Option<&LoroValue>) -> bool,
        what: &str,
    ) -> Result<(), Refusal> {
        let slot = (container.clone(), k.to_owned());
        let old = match self.written.get(&slot) {
            Some(v) => v.clone(),
            // A passthrough is part of the record from its creation: on a record that
            // existed before the update, an absent one is an empty one.
            None if k == key::PASSTHROUGH && self.existed(container) => Some(
                self.live_value(container, k)
                    .unwrap_or_else(|| LoroValue::from(Vec::<LoroValue>::new())),
            ),
            None => self.live_value(container, k),
        };
        if let Some(old) = &old {
            if !same(Some(old), new) {
                return Err(Refusal::rule(
                    "V4",
                    format!("{what} is written once and cannot be changed or removed"),
                ));
            }
        }
        if old.is_none() {
            self.written.insert(slot, new.cloned());
        }
        Ok(())
    }

    fn op(
        &mut self,
        container: &ContainerID,
        role: Role,
        content: &JsonOpContent,
    ) -> Result<(), Refusal> {
        use loro::{JsonMapOp, JsonTextOp, JsonTreeOp};
        match (&role, content) {
            (Role::Tree(cid), JsonOpContent::Tree(t)) => {
                self.tree_changed = true;
                if !self.live_after.contains(cid) {
                    return Ok(());
                }
                match t {
                    JsonTreeOp::Delete { target } => self.not_root(cid, *target),
                    JsonTreeOp::Create { target, parent, .. }
                    | JsonTreeOp::Move { target, parent, .. } => {
                        if matches!(t, JsonTreeOp::Move { .. }) {
                            self.not_root(cid, *target)?;
                        }
                        self.placement(cid, *target, *parent)
                    }
                }
            }
            (Role::Label(_), JsonOpContent::Text(t)) => match t {
                JsonTextOp::Insert { .. } | JsonTextOp::Delete { .. } => {
                    self.labels.insert(container.clone());
                    Ok(())
                }
                _ => Err(Refusal::rule("V1", "a label is plain text, without marks")),
            },
            (_, JsonOpContent::Map(m)) => {
                let (k, v) = match m {
                    JsonMapOp::Insert { key, value } => (key.as_str(), Some(value)),
                    JsonMapOp::Delete { key } => (key.as_str(), None),
                };
                self.map_op(container, &role, k, v)
            }
            _ => Err(Refusal::rule(
                "V1",
                format!("{container} does not take this kind of operation"),
            )),
        }
    }

    fn map_op(
        &mut self,
        container: &ContainerID,
        role: &Role,
        k: &str,
        v: Option<&LoroValue>,
    ) -> Result<(), Refusal> {
        let v2 = |m: String| Refusal::rule("V2", m);
        match role {
            Role::Meta => match k {
                key::SCHEMA => Err(Refusal::rule(
                    "V3",
                    "meta.schema is written by the server only",
                )),
                key::PASSTHROUGH => {
                    Err(Refusal::rule("V4", "meta.pt is never written by a client"))
                }
                key::COUNT_PAGES => {
                    check_type(v, Ty::Bool).map_err(|m| v2(format!("meta.{k}: {m}")))
                }
                _ => Err(v2(format!("meta has no key {k:?}"))),
            },
            Role::Pages => {
                if schema::key_from_stored(k).is_none() {
                    return Err(v2(format!("{k:?} is not a stored page key")));
                }
                check_type(v, Ty::Bool).map_err(|m| v2(format!("pages entry: {m}")))
            }
            Role::Page(cid) => {
                let ty = match k {
                    key::ID | key::NAME | key::ORD | key::ROOT | key::BACKGROUND => Ty::Str,
                    key::PAGE_WIDTH | key::PAGE_HEIGHT => Ty::Num,
                    key::GRID | key::SHADOW | key::MATH => Ty::Bool,
                    key::PASSTHROUGH => Ty::Passthrough,
                    _ => return Err(v2(format!("a page has no key {k:?}"))),
                };
                check_type(v, ty).map_err(|m| v2(format!("page {k}: {m}")))?;
                if k == key::NAME {
                    self.text_size(v, "a page name")?;
                }
                if self.live_after.contains(cid) {
                    match k {
                        key::ROOT => {
                            self.write_once(container, k, v, |a, b| a == b, "a page's root")?
                        }
                        key::PASSTHROUGH => self.write_once(
                            container,
                            k,
                            v,
                            |a, b| fixed_passthrough(a) == fixed_passthrough(b),
                            "a page's passthrough",
                        )?,
                        _ => {}
                    }
                }
                Ok(())
            }
            Role::Node(cid, node) => self.node_op(container, cid, *node, k, v),
            Role::Style(cid, node) => {
                if k.is_empty() || k.contains([';', '=']) {
                    return Err(v2(format!("{k:?} is not a usable style key")));
                }
                self.styled.insert((cid.clone(), *node));
                let Some(v) = v else { return Ok(()) };
                let ok = |v: &LoroValue| match v {
                    LoroValue::String(s) => !s.contains(';'),
                    LoroValue::Bool(true) | LoroValue::Null => true,
                    _ => false,
                };
                let good = match v {
                    LoroValue::List(l) => {
                        l.len() == 3
                            && ok(&l[0])
                            && matches!(l[1], LoroValue::String(_))
                            && matches!(l[2], LoroValue::Bool(_))
                    }
                    other => ok(other),
                };
                if good {
                    Ok(())
                } else {
                    Err(v2(format!("style {k:?}: not a style value")))
                }
            }
            Role::Props(_) => {
                if k.is_empty() {
                    return Err(v2("a property needs a name".into()));
                }
                self.size(k.len(), "a property name")?;
                check_type(v, Ty::Str).map_err(|m| v2(format!("property {k:?}: {m}")))?;
                self.text_size(v, "a property value")
            }
            Role::Tree(_) | Role::Label(_) => Err(Refusal::rule(
                "V1",
                format!("{container} does not take map operations"),
            )),
        }
    }

    fn node_op(
        &mut self,
        container: &ContainerID,
        cid: &str,
        node: TreeID,
        k: &str,
        v: Option<&LoroValue>,
    ) -> Result<(), Refusal> {
        let v2 = |m: String| Refusal::rule("V2", m);
        let child = match k {
            key::LABEL => Some(ContainerType::Text),
            key::STYLE | key::PROPS => Some(ContainerType::Map),
            _ => None,
        };
        if let Some(ty) = child {
            // Created with the record and never replaced or removed.
            let Some(LoroValue::Container(c)) = v else {
                return Err(v2(format!("{k} must be a {ty:?} container")));
            };
            if c.container_type() != ty {
                return Err(v2(format!("{k} must be a {ty:?} container")));
            }
            self.write_once(container, k, v, |a, b| a == b, "a record's containers")?;
            let role = child_role(cid, node, k, ty).expect("a child key");
            self.created.insert(c.clone(), role);
            return Ok(());
        }
        let ty = match k {
            key::ID | key::ORD | key::PARENT_RAW | key::STYLE_BASE | key::SOURCE | key::TARGET => {
                Ty::Str
            }
            key::KIND => Ty::Kind,
            key::GEO | key::RELATIVE | key::VISIBLE | key::CONNECTABLE | key::COLLAPSED => Ty::Bool,
            key::POS | key::OFFSET | key::SOURCE_POINT | key::TARGET_POINT => Ty::Pair,
            key::SIZE => Ty::Size,
            key::POINTS => Ty::Points,
            key::ALTERNATE => Ty::Rect,
            key::PROPS_ORDER => Ty::Strings,
            key::PASSTHROUGH => Ty::Passthrough,
            _ => return Err(v2(format!("an element record has no key {k:?}"))),
        };
        check_type(v, ty).map_err(|m| v2(format!("{k}: {m}")))?;
        match k {
            key::ID => self.text_size(v, "an element id")?,
            key::STYLE_BASE => {
                self.styled.insert((cid.to_owned(), node));
            }
            _ => {}
        }
        if self.live_after.contains(cid) {
            match k {
                key::ID => self.write_once(container, k, v, |a, b| a == b, "an element's id")?,
                key::KIND => {
                    self.write_once(container, k, v, |a, b| a == b, "an element's kind")?
                }
                key::PASSTHROUGH => self.write_once(
                    container,
                    k,
                    v,
                    |a, b| fixed_passthrough(a) == fixed_passthrough(b),
                    "an element's passthrough",
                )?,
                _ => {}
            }
        }
        Ok(())
    }

    /// The page's root nodes in `doc`: nodes at the top of the tree whose id the
    /// page map's `root` names.
    fn roots(doc: &LoroDoc, cid: &str) -> Vec<TreeID> {
        let map = doc.get_map(format!("{PAGE_PREFIX}{cid}"));
        let Some(ValueOrContainer::Value(LoroValue::String(root))) = map.get(key::ROOT) else {
            return Vec::new();
        };
        let tree = doc.get_tree(format!("{TREE_PREFIX}{cid}"));
        tree.roots()
            .into_iter()
            .filter(|n| node_text(&tree, *n, key::ID).as_deref() == Some(root.as_str()))
            .collect()
    }

    fn not_root(&self, cid: &str, target: TreeID) -> Result<(), Refusal> {
        if Self::roots(self.live, cid).contains(&target) {
            Err(Refusal::rule(
                "V5",
                "a page's root is never moved or deleted",
            ))
        } else {
            Ok(())
        }
    }

    /// V5 for a node the update creates or moves under `parent`.
    fn placement(&self, cid: &str, target: TreeID, parent: Option<TreeID>) -> Result<(), Refusal> {
        let tree = self.staging.get_tree(format!("{TREE_PREFIX}{cid}"));
        let roots = Self::roots(self.staging, cid);
        let layer = matches!(
            node_value(&tree, target, key::KIND),
            Some(LoroValue::I64(0))
        );
        match parent {
            None => {
                if roots.contains(&target) || node_text(&tree, target, key::PARENT_RAW).is_some() {
                    Ok(())
                } else {
                    Err(Refusal::rule(
                        "V5",
                        "only the root and elements with an unknown parent sit at the top of a page",
                    ))
                }
            }
            Some(p) if roots.contains(&p) => {
                if layer {
                    Ok(())
                } else {
                    Err(Refusal::rule("V5", "only layers go under a page's root"))
                }
            }
            Some(_) => {
                if layer {
                    Err(Refusal::rule("V5", "a layer goes under a page's root"))
                } else {
                    Ok(())
                }
            }
        }
    }

    fn size(&self, n: usize, what: &str) -> Result<(), Refusal> {
        if n > self.limits.text_bytes {
            Err(Refusal::rule(
                "V6",
                format!("{what} is {n} bytes, over {}", self.limits.text_bytes),
            ))
        } else {
            Ok(())
        }
    }

    fn text_size(&self, v: Option<&LoroValue>, what: &str) -> Result<(), Refusal> {
        match v {
            Some(LoroValue::String(s)) => self.size(s.len(), what),
            _ => Ok(()),
        }
    }

    /// V6 on the labels and styles the update touched, as they read after it.
    fn sizes(&self) -> Result<(), Refusal> {
        for id in &self.labels {
            let n = self.staging.get_text(id.clone()).len_utf8();
            if n > self.limits.label_bytes {
                return Err(Refusal::rule(
                    "V6",
                    format!("a label is {n} bytes, over {}", self.limits.label_bytes),
                ));
            }
        }
        for (cid, node) in &self.styled {
            let tree = self.staging.get_tree(format!("{TREE_PREFIX}{cid}"));
            let Ok(meta) = tree.get_meta(*node) else {
                continue;
            };
            let value = meta.get_deep_value();
            let LoroValue::Map(m) = &value else { continue };
            let style = schema::style(m.get(key::STYLE_BASE), m.get(key::STYLE)).to_string();
            self.size(style.len(), "a style string")?;
        }
        Ok(())
    }
}

fn child_role(cid: &str, node: TreeID, k: &str, ty: ContainerType) -> Option<Role> {
    match (k, ty) {
        (key::LABEL, ContainerType::Text) => Some(Role::Label(cid.to_owned())),
        (key::STYLE, ContainerType::Map) => Some(Role::Style(cid.to_owned(), node)),
        (key::PROPS, ContainerType::Map) => Some(Role::Props(cid.to_owned())),
        _ => None,
    }
}

fn node_value(tree: &loro::LoroTree, node: TreeID, k: &str) -> Option<LoroValue> {
    match tree.get_meta(node).ok()?.get(k)? {
        ValueOrContainer::Value(v) => Some(v),
        ValueOrContainer::Container(_) => None,
    }
}

fn node_text(tree: &loro::LoroTree, node: TreeID, k: &str) -> Option<String> {
    match node_value(tree, node, k)? {
        LoroValue::String(s) => Some(s.to_string()),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Ty {
    Str,
    Num,
    Bool,
    Kind,
    Pair,
    Size,
    Points,
    Rect,
    Strings,
    Passthrough,
}

fn finite(v: &LoroValue) -> Option<f64> {
    match v {
        LoroValue::Double(d) if d.is_finite() => Some(*d),
        LoroValue::I64(i) => Some(*i as f64),
        _ => None,
    }
}

fn numbers(v: &LoroValue) -> Option<Vec<f64>> {
    match v {
        LoroValue::List(l) => l.iter().map(finite).collect(),
        _ => None,
    }
}

/// V2: the value has the layout's type. A delete (`None`) is always well typed.
/// Sizes may be negative: imported files carry them and honest clients write them back.
fn check_type(v: Option<&LoroValue>, ty: Ty) -> Result<(), String> {
    let Some(v) = v else { return Ok(()) };
    let ok = match ty {
        Ty::Str => matches!(v, LoroValue::String(_)),
        Ty::Num => finite(v).is_some(),
        Ty::Bool => matches!(v, LoroValue::Bool(_)),
        Ty::Kind => matches!(v, LoroValue::I64(0..=2)),
        Ty::Pair => numbers(v).is_some_and(|n| n.len() == 2),
        Ty::Size => numbers(v).is_some_and(|n| n.len() == 2),
        Ty::Points => numbers(v).is_some_and(|n| n.len() % 2 == 0),
        Ty::Rect => numbers(v).is_some_and(|n| n.len() == 4),
        Ty::Strings => match v {
            LoroValue::List(l) => l.iter().all(|x| matches!(x, LoroValue::String(_))),
            _ => false,
        },
        Ty::Passthrough => match v {
            LoroValue::List(l) => {
                l.len() % 2 == 0 && l.iter().all(|x| matches!(x, LoroValue::String(_)))
            }
            _ => false,
        },
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{v:?} has the wrong type"))
    }
}
