//! The replica: a CRDT document plus the plain [`Document`] derived from it.
//!
//! The CRDT is the source of truth. The plain document is a function of the CRDT
//! state, kept current incrementally from the CRDT's own change events, which arrive
//! the same way for local operations, undo, redo and remote updates. Two replicas
//! with the same CRDT state therefore show the same document.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use diagrove_model::{Document, Element, Page};
use loro::event::{Diff, DiffEvent};
use loro::{
    ExportMode, Index, LoroDoc, LoroMap, LoroTree, LoroValue, Subscription, TreeExternalDiff,
    TreeID, TreeParentId, UndoManager, ValueOrContainer, VersionVector,
};

use crate::ops::{Change, Fields, Op, OpError, PageKey};
use crate::schema::{self, key, Record, META, PAGES, SCHEMA_VERSION};

/// Commits with an origin starting with this are not undo steps.
const SYSTEM_ORIGIN: &str = "sys:";

/// Above this many element reads in one batch the page is rebuilt in one pass.
const REBUILD_THRESHOLD: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error("not a document snapshot or update: {0}")]
    Decode(String),
    #[error("the document was written by a newer version (schema {found}, this build reads {SCHEMA_VERSION})")]
    SchemaTooNew { found: i64 },
    #[error("the document has schema {found} and must be migrated to {SCHEMA_VERSION} first")]
    NeedsMigration { found: i64 },
}

/// One step of the migration chain: rewrites storage from schema `from` to
/// `from + 1`. Steps must be deterministic and are run by one writer (the server,
/// when it opens a stored document), never by clients concurrently.
type Migration = (i64, fn(&LoroDoc) -> Result<(), loro::LoroError>);

/// The chain, oldest first. Empty while there is one schema version.
const MIGRATIONS: &[Migration] = &[];

/// Brings a stored snapshot up to [`SCHEMA_VERSION`] and returns the new snapshot.
/// A snapshot already at the current version is returned unchanged in content.
pub fn migrate(snapshot: &[u8], peer: u64) -> Result<Vec<u8>, LoadError> {
    migrate_with(snapshot, peer, MIGRATIONS, SCHEMA_VERSION)
}

fn migrate_with(
    snapshot: &[u8],
    peer: u64,
    chain: &[Migration],
    target: i64,
) -> Result<Vec<u8>, LoadError> {
    let decode = |e: loro::LoroError| LoadError::Decode(e.to_string());
    let doc = LoroDoc::new();
    doc.set_peer_id(peer).map_err(decode)?;
    doc.set_record_timestamp(false);
    doc.import(snapshot).map_err(decode)?;
    let meta = doc.get_map(META);
    loop {
        let found = match meta.get(key::SCHEMA) {
            Some(ValueOrContainer::Value(LoroValue::I64(v))) => v,
            _ => 0,
        };
        if found == target {
            break;
        }
        if found > target {
            return Err(LoadError::SchemaTooNew { found });
        }
        let Some((_, step)) = chain.iter().find(|(from, _)| *from == found) else {
            return Err(LoadError::NeedsMigration { found });
        };
        step(&doc).map_err(decode)?;
        meta.insert(key::SCHEMA, found + 1).map_err(decode)?;
        doc.set_next_commit_origin("sys:migrate");
        doc.commit();
    }
    doc.export(ExportMode::Snapshot)
        .map_err(|e| LoadError::Decode(e.to_string()))
}

/// The error of [`Replica::transact`]: operation number `applied` (from zero) was
/// refused. The ones before it stay applied, as one undo step.
#[derive(Debug, PartialEq, thiserror::Error)]
#[error("operation {applied} was refused: {error}")]
pub struct TransactError {
    pub applied: usize,
    pub error: OpError,
}

/// What a storage event touched. Pages are named by container ID
/// (`schema::container_id`) here; `Replica::refresh` turns that into the page key.
enum Dirty {
    Meta,
    Pages,
    Page(String),
    Tree(String, Vec<(TreeID, bool)>),
    Node(String, TreeID),
}

pub(crate) struct Node {
    pub node: TreeID,
    pub ord: String,
}

pub(crate) struct PageState {
    pub key: PageKey,
    pub ord: String,
    pub map: LoroMap,
    pub tree: LoroTree,
    /// Live tree node -> element ID.
    pub nodes: HashMap<TreeID, String>,
    /// Element ID -> tree node and order key.
    pub ids: HashMap<String, Node>,
    /// Two live nodes claim one ID (see `load_page`); such a page is rebuilt whole
    /// on every structural change.
    dups: bool,
}

pub struct Replica {
    pub(crate) doc: LoroDoc,
    undo: UndoManager,
    queue: Arc<Mutex<Vec<Dirty>>>,
    updates: Arc<Mutex<Vec<Vec<u8>>>>,
    _subscriptions: [Subscription; 2],
    pub(crate) document: Document,
    /// Parallel to `document.pages`.
    pub(crate) pages: Vec<PageState>,
    groups: u32,
    pub(crate) counter: u64,
    pub(crate) peer: u64,
    schema_found: i64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn dirty_from(event: &DiffEvent, out: &mut Vec<Dirty>) {
    for c in &event.events {
        let Some((_, Index::Key(root))) = c.path.first() else {
            continue;
        };
        let root: &str = root;
        if root == META {
            out.push(Dirty::Meta);
        } else if root == PAGES {
            out.push(Dirty::Pages);
        } else if let Some(page) = root.strip_prefix(schema::PAGE_PREFIX) {
            out.push(Dirty::Page(page.to_owned()));
        } else if let Some(page) = root.strip_prefix(schema::TREE_PREFIX) {
            let page = page.to_owned();
            match (c.path.get(1), &c.diff) {
                (Some((_, Index::Node(node))), _) => out.push(Dirty::Node(page.clone(), *node)),
                (None, Diff::Tree(tree)) => out.push(Dirty::Tree(
                    page.clone(),
                    tree.diff
                        .iter()
                        .map(|item| {
                            (
                                item.target,
                                matches!(item.action, TreeExternalDiff::Delete { .. }),
                            )
                        })
                        .collect(),
                )),
                _ => {}
            }
        }
    }
}

/// Keys of the pages that exist: entries of the `pages` map with the value `true`.
fn live_pages(doc: &LoroDoc) -> Vec<String> {
    let mut keys = Vec::new();
    doc.get_map(PAGES).for_each(|k, v| {
        if matches!(v, ValueOrContainer::Value(LoroValue::Bool(true))) {
            keys.extend(schema::key_from_stored(k));
        }
    });
    keys.sort_unstable();
    keys
}

fn diff_fields(old: &Element, new: &Element) -> Fields {
    let mut f = Fields::default();
    if old.geometry != new.geometry {
        f |= Fields::GEOMETRY;
    }
    if old.style != new.style {
        f |= Fields::STYLE;
    }
    if old.label != new.label {
        f |= Fields::LABEL;
    }
    if old.parent != new.parent {
        f |= Fields::PARENT;
    }
    if old.source != new.source || old.target != new.target {
        f |= Fields::TERMINALS;
    }
    if old.metadata != new.metadata {
        f |= Fields::PROPERTIES;
    }
    if (old.visible, old.connectable, old.collapsed)
        != (new.visible, new.connectable, new.collapsed)
    {
        f |= Fields::FLAGS;
    }
    if old.passthrough != new.passthrough {
        f |= Fields::PASSTHROUGH;
    }
    f
}

/// Reads the page-level fields of a page map into `page`.
fn read_page_fields(map: &LoroMap, page: &mut Page) -> String {
    let value = map.get_value();
    let get = |k: &str| match &value {
        LoroValue::Map(m) => m.get(k),
        _ => None,
    };
    page.id = schema::text(get(key::ID)).unwrap_or_default();
    page.name = schema::text(get(key::NAME)).unwrap_or_default();
    page.root = schema::text(get(key::ROOT));
    page.settings = schema::decode_settings(&value);
    page.passthrough = schema::passthrough(get(key::PASSTHROUGH));
    schema::text(get(key::ORD)).unwrap_or_default()
}

/// Builds a page from storage in one pass.
///
/// IDs are unique within a page. If two live nodes carry the same ID (two replicas
/// created it concurrently), the node with the smaller tree ID keeps it and the
/// others read as `<id>#<counter>@<peer>`; a record without an ID reads as
/// `#<counter>@<peer>`. The rule depends only on the state, so replicas agree.
pub(crate) fn load_page(doc: &LoroDoc, key: &str) -> (PageState, Page) {
    let map = doc.get_map(schema::page_name(key));
    let tree = doc.get_tree(schema::tree_name(key));
    let mut page = Page::new(String::new(), String::new());
    let ord = read_page_fields(&map, &mut page);

    struct Raw {
        node: TreeID,
        parent: Option<TreeID>,
        record: Record,
    }
    fn walk(v: &LoroValue, parent: Option<TreeID>, out: &mut Vec<Raw>) {
        let LoroValue::List(list) = v else { return };
        for item in list.iter() {
            let LoroValue::Map(m) = item else { continue };
            let Some(node) = m
                .get("id")
                .and_then(|v| schema::text(Some(v)))
                .and_then(|s| TreeID::try_from(s.as_str()).ok())
            else {
                continue;
            };
            let record = schema::decode(m.get("meta").unwrap_or(&LoroValue::Null));
            out.push(Raw {
                node,
                parent,
                record,
            });
            if let Some(children) = m.get("children") {
                walk(children, Some(node), out);
            }
        }
    }
    let mut raws = Vec::new();
    walk(&tree.get_value_with_meta(), None, &mut raws);

    // Hand out IDs: smallest tree ID first.
    let mut by_tree_id: Vec<usize> = (0..raws.len()).collect();
    by_tree_id.sort_by_key(|&i| raws[i].node);
    let mut nodes: HashMap<TreeID, String> = HashMap::with_capacity(raws.len());
    let mut taken: HashSet<String> = HashSet::with_capacity(raws.len());
    let mut dups = false;
    for i in by_tree_id {
        let raw = &raws[i];
        let wanted = raw.record.raw_id.clone().filter(|id| !taken.contains(id));
        let id = match wanted {
            Some(id) => id,
            None => {
                dups = true;
                let base = raw.record.raw_id.clone().unwrap_or_default();
                let mut id = format!("{base}#{}@{}", raw.node.counter, raw.node.peer);
                while taken.contains(&id) {
                    id.push('#');
                }
                id
            }
        };
        taken.insert(id.clone());
        nodes.insert(raw.node, id);
    }

    let mut elements: Vec<(String, Element)> = Vec::with_capacity(raws.len());
    let mut ids = HashMap::with_capacity(raws.len());
    for raw in raws {
        let Raw {
            node,
            parent,
            record,
        } = raw;
        let mut element = record.element;
        element.id = nodes[&node].clone();
        if element.parent.is_none() {
            element.parent = parent.and_then(|p| nodes.get(&p).cloned());
        }
        ids.insert(
            element.id.clone(),
            Node {
                node,
                ord: record.ord.clone(),
            },
        );
        elements.push((record.ord, element));
    }
    elements.sort_by(|a, b| (&a.0, &a.1.id).cmp(&(&b.0, &b.1.id)));
    page.replace_elements(elements.into_iter().map(|(_, e)| e).collect());
    (
        PageState {
            key: key.to_owned(),
            ord,
            map,
            tree,
            nodes,
            ids,
            dups,
        },
        page,
    )
}

impl PageState {
    pub(crate) fn alive(&self, node: TreeID) -> bool {
        !self.tree.is_node_deleted(&node).unwrap_or(true)
    }

    /// Where an element with this order key and ID belongs in `page`.
    fn position(&self, page: &Page, ord: &str, id: &str) -> usize {
        page.elements().partition_point(|e| {
            let other = self.ids.get(&e.id).map_or("", |n| n.ord.as_str());
            (other, e.id.as_str()) < (ord, id)
        })
    }
}

impl Replica {
    /// An empty replica: no pages. Fill it with [`Replica::import`] or `AddPage`.
    pub fn new(peer: u64) -> Self {
        Self::wrap(LoroDoc::new(), peer)
    }

    /// A replica holding a copy of `document`. Importing is not an undo step.
    pub fn from_document(document: &Document, peer: u64) -> Result<Self, OpError> {
        let doc = LoroDoc::new();
        doc.set_peer_id(peer)?;
        crate::apply::write_document(&doc, document, peer)?;
        doc.set_next_commit_origin("sys:init");
        doc.commit();
        Ok(Self::wrap(doc, peer))
    }

    /// Loads a snapshot made by [`Replica::snapshot`].
    pub fn load(snapshot: &[u8], peer: u64) -> Result<Self, LoadError> {
        let doc = LoroDoc::new();
        doc.import(snapshot)
            .map_err(|e| LoadError::Decode(e.to_string()))?;
        let replica = Self::wrap(doc, peer);
        match replica.schema_found {
            v if v > SCHEMA_VERSION => Err(LoadError::SchemaTooNew { found: v }),
            v if v < SCHEMA_VERSION && v != 0 => Err(LoadError::NeedsMigration { found: v }),
            _ => Ok(replica),
        }
    }

    pub(crate) fn wrap(doc: LoroDoc, peer: u64) -> Self {
        // A peer ID is refused only while a transaction is open; there is none.
        let _ = doc.set_peer_id(peer);
        doc.set_record_timestamp(false);
        let queue: Arc<Mutex<Vec<Dirty>>> = Arc::default();
        let q = queue.clone();
        let events = doc.subscribe_root(Arc::new(move |e| dirty_from(&e, &mut lock(&q))));
        let updates: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let u = updates.clone();
        let local = doc.subscribe_local_update(Box::new(move |bytes| {
            lock(&u).push(bytes.clone());
            true
        }));
        let mut undo = UndoManager::new(&doc);
        undo.set_merge_interval(0);
        undo.set_max_undo_steps(1000);
        undo.add_exclude_origin_prefix(SYSTEM_ORIGIN);
        let mut replica = Replica {
            doc,
            undo,
            queue,
            updates,
            _subscriptions: [events, local],
            document: Document::default(),
            pages: Vec::new(),
            groups: 0,
            counter: 0,
            peer,
            schema_found: 0,
        };
        replica.rebuild();
        replica
    }

    /// The current document. This is what the scene builder and the exporter read.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Keys of the pages, in page order (parallel to `document().pages`).
    pub fn page_keys(&self) -> impl Iterator<Item = &str> {
        self.pages.iter().map(|p| p.key.as_str())
    }

    /// The page with this key.
    pub fn page(&self, key: &str) -> Option<&Page> {
        let i = self.pages.iter().position(|p| p.key == key)?;
        self.document.pages.get(i)
    }

    pub fn peer(&self) -> u64 {
        self.peer
    }

    /// The schema version stored in the document (0 if it has none yet).
    pub fn schema_version(&self) -> i64 {
        self.schema_found
    }

    /// Applies one operation as one undo step. A refused operation changes nothing.
    pub fn apply(&mut self, op: Op) -> Result<Vec<Change>, OpError> {
        if self.schema_found > SCHEMA_VERSION {
            return Err(OpError::SchemaTooNew {
                found: self.schema_found,
            });
        }
        let result = self.run(op);
        // Commit even after an error: validation comes before any write, so a
        // refusal wrote nothing, and a storage error must not leave an open
        // transaction behind.
        self.doc.commit();
        let changes = self.refresh();
        result.map(|()| changes)
    }

    /// Applies operations in order as one undo step. Stops at the first refusal;
    /// the operations before it stay applied (undo reverts them).
    pub fn transact(
        &mut self,
        ops: impl IntoIterator<Item = Op>,
    ) -> Result<Vec<Change>, TransactError> {
        self.begin_group();
        let mut changes = Vec::new();
        let mut result = Ok(());
        for (applied, op) in ops.into_iter().enumerate() {
            match self.apply(op) {
                Ok(c) => changes.extend(c),
                Err(error) => {
                    result = Err(TransactError { applied, error });
                    break;
                }
            }
        }
        self.end_group();
        result.map(|()| changes)
    }

    /// Starts an undo group: every operation until the matching [`Replica::end_group`]
    /// is undone together (one drag is one step). Groups nest.
    pub fn begin_group(&mut self) {
        if self.groups == 0 {
            // Fails only when a group is already open, which the counter rules out.
            let _ = self.undo.group_start();
        }
        self.groups += 1;
    }

    pub fn end_group(&mut self) {
        match self.groups {
            0 => {}
            1 => {
                self.undo.group_end();
                self.groups = 0;
            }
            _ => self.groups -= 1,
        }
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    /// Number of undo steps available.
    pub fn undo_depth(&self) -> usize {
        self.undo.undo_count()
    }

    /// Number of redo steps available.
    pub fn redo_depth(&self) -> usize {
        self.undo.redo_count()
    }

    /// Reverts this replica's latest undo step. Operations from other replicas are
    /// never reverted: where someone else has since overwritten a value, theirs
    /// stays. Returns the changes; empty when there was nothing to undo.
    pub fn undo(&mut self) -> Result<Vec<Change>, OpError> {
        self.close_groups();
        self.undo.undo()?;
        Ok(self.refresh())
    }

    pub fn redo(&mut self) -> Result<Vec<Change>, OpError> {
        self.close_groups();
        self.undo.redo()?;
        Ok(self.refresh())
    }

    fn close_groups(&mut self) {
        if self.groups > 0 {
            self.undo.group_end();
            self.groups = 0;
        }
    }

    /// The whole document with its history, for storage or a new replica.
    pub fn snapshot(&self) -> Vec<u8> {
        self.doc.export(ExportMode::Snapshot).unwrap_or_default()
    }

    /// The current state without history older than now: smaller, still mergeable
    /// with replicas that have seen everything in it.
    pub fn shallow_snapshot(&self) -> Vec<u8> {
        self.doc
            .export(ExportMode::shallow_snapshot(&self.doc.oplog_frontiers()))
            .unwrap_or_default()
    }

    /// An opaque marker of what this replica has seen.
    pub fn version(&self) -> Vec<u8> {
        self.doc.oplog_vv().encode()
    }

    /// Everything this replica has that a replica at `version` lacks.
    pub fn updates_since(&self, version: &[u8]) -> Result<Vec<u8>, LoadError> {
        let vv = VersionVector::decode(version).map_err(|e| LoadError::Decode(e.to_string()))?;
        self.doc
            .export(ExportMode::updates(&vv))
            .map_err(|e| LoadError::Decode(e.to_string()))
    }

    /// The updates produced by local operations, undo and redo since the last call,
    /// one per commit, in order. Send them to other replicas; they may arrive in any
    /// order and more than once.
    pub fn take_updates(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut lock(&self.updates))
    }

    /// Merges an update or snapshot from another replica. An update whose
    /// predecessors have not arrived yet is held back and applied when they do.
    pub fn import(&mut self, bytes: &[u8]) -> Result<Vec<Change>, LoadError> {
        self.doc
            .import(bytes)
            .map_err(|e| LoadError::Decode(e.to_string()))?;
        Ok(self.refresh())
    }

    /// True when the CRDT states are equal (both replicas have applied the same set
    /// of operations).
    pub fn same_state(&self, other: &Replica) -> bool {
        self.doc.oplog_vv() == other.doc.oplog_vv()
    }

    /// Rebuilds the plain document from storage. The result always equals what the
    /// incremental path maintains; tests check that.
    pub fn rebuilt_document(&self) -> Document {
        let mut scratch = Document::default();
        let mut pages = Vec::new();
        self.read_all(&mut scratch, &mut pages);
        scratch
    }

    fn read_all(&self, document: &mut Document, states: &mut Vec<PageState>) -> i64 {
        let meta = self.doc.get_map(META).get_value();
        let get = |k: &str| match &meta {
            LoroValue::Map(m) => m.get(k),
            _ => None,
        };
        document.passthrough = schema::passthrough(get(key::PASSTHROUGH));
        let schema_found = match get(key::SCHEMA) {
            Some(LoroValue::I64(v)) => *v,
            _ => 0,
        };
        let mut loaded: Vec<(PageState, Page)> = live_pages(&self.doc)
            .iter()
            .map(|k| load_page(&self.doc, k))
            .collect();
        loaded.sort_by(|a, b| (&a.0.ord, &a.0.key).cmp(&(&b.0.ord, &b.0.key)));
        document.pages.clear();
        states.clear();
        for (state, page) in loaded {
            states.push(state);
            document.pages.push(page);
        }
        if counted(get(key::COUNT_PAGES)) {
            count_pages(&mut document.passthrough, document.pages.len());
        }
        schema_found
    }

    fn rebuild(&mut self) {
        let mut document = Document::default();
        let mut pages = Vec::new();
        self.schema_found = self.read_all(&mut document, &mut pages);
        self.document = document;
        self.pages = pages;
        lock(&self.queue).clear();
    }

    pub(crate) fn page_index(&self, key: &str) -> Result<usize, OpError> {
        self.pages
            .iter()
            .position(|p| p.key == key)
            .ok_or_else(|| OpError::NoPage(key.to_owned()))
    }

    /// Brings the plain document up to date with storage and reports what changed.
    pub(crate) fn refresh(&mut self) -> Vec<Change> {
        let dirty = std::mem::take(&mut *lock(&self.queue));
        let mut changes = Vec::new();
        if dirty.is_empty() {
            return changes;
        }
        let mut meta = false;
        let mut pages = false;
        let mut page_fields: Vec<String> = Vec::new();
        // Per page: nodes to delete and nodes to read, in event order.
        let mut work: Vec<(String, Vec<(TreeID, bool)>)> = Vec::new();
        let push = |work: &mut Vec<(String, Vec<(TreeID, bool)>)>, page: String, item| match work
            .iter_mut()
            .find(|(k, _)| *k == page)
        {
            Some((_, items)) => items.push(item),
            None => work.push((page, vec![item])),
        };
        // Container ID -> page key. A short key is spelled out in the ID; a long
        // one is found among the pages in storage.
        let mut long_keys: Option<Vec<String>> = None;
        let mut key_of = |id: &str| -> Option<String> {
            if let Some(key) = schema::key_from_container_id(id) {
                return Some(key);
            }
            long_keys
                .get_or_insert_with(|| live_pages(&self.doc))
                .iter()
                .find(|k| schema::container_id(k) == id)
                .cloned()
        };
        for d in dirty {
            match d {
                Dirty::Meta => meta = true,
                Dirty::Pages => pages = true,
                Dirty::Page(id) => {
                    if let Some(k) = key_of(&id).filter(|k| !page_fields.contains(k)) {
                        page_fields.push(k);
                    }
                }
                Dirty::Tree(id, items) => {
                    if let Some(k) = key_of(&id) {
                        for item in items {
                            push(&mut work, k.clone(), item);
                        }
                    }
                }
                Dirty::Node(id, node) => {
                    if let Some(k) = key_of(&id) {
                        push(&mut work, k, (node, false));
                    }
                }
            }
        }

        if meta {
            let value = self.doc.get_map(META).get_value();
            let get = |k: &str| match &value {
                LoroValue::Map(m) => m.get(k),
                _ => None,
            };
            if let Some(LoroValue::I64(v)) = get(key::SCHEMA) {
                self.schema_found = *v;
            }
            let mut pt = schema::passthrough(get(key::PASSTHROUGH));
            if counted(get(key::COUNT_PAGES)) {
                count_pages(&mut pt, self.document.pages.len());
            }
            if pt != self.document.passthrough {
                self.document.passthrough = pt;
                changes.push(Change::DocumentChanged);
            }
        }

        let mut rebuilt: HashSet<String> = HashSet::new();
        if pages {
            self.sync_pages(&mut changes, &mut rebuilt);
            let n = self.document.pages.len();
            let flag = self.doc.get_map(META).get(key::COUNT_PAGES);
            if matches!(flag, Some(ValueOrContainer::Value(LoroValue::Bool(true))))
                && count_pages(&mut self.document.passthrough, n)
                && !changes.contains(&Change::DocumentChanged)
            {
                changes.push(Change::DocumentChanged);
            }
        }
        let mut reorder = false;
        for k in page_fields {
            if rebuilt.contains(&k) {
                continue;
            }
            let Some(i) = self.pages.iter().position(|p| p.key == k) else {
                continue;
            };
            let mut fresh = Page::new(String::new(), String::new());
            let ord = read_page_fields(&self.pages[i].map, &mut fresh);
            let page = &mut self.document.pages[i];
            if (
                &page.id,
                &page.name,
                &page.root,
                &page.settings,
                &page.passthrough,
            ) != (
                &fresh.id,
                &fresh.name,
                &fresh.root,
                &fresh.settings,
                &fresh.passthrough,
            ) {
                page.id = fresh.id;
                page.name = fresh.name;
                page.root = fresh.root;
                page.settings = fresh.settings;
                page.passthrough = fresh.passthrough;
                changes.push(Change::PageChanged { page: k.clone() });
            }
            if ord != self.pages[i].ord {
                self.pages[i].ord = ord;
                reorder = true;
            }
        }
        if reorder && self.sort_pages() {
            changes.push(Change::PagesReordered);
        }

        for (k, items) in work {
            if rebuilt.contains(&k) {
                continue;
            }
            if let Some(i) = self.pages.iter().position(|p| p.key == k) {
                self.refresh_nodes(i, &items, &mut changes);
            }
        }
        changes
    }

    /// Sorts pages by order key. Returns true when the order changed.
    fn sort_pages(&mut self) -> bool {
        let mut order: Vec<usize> = (0..self.pages.len()).collect();
        order.sort_by(|&a, &b| {
            (&self.pages[a].ord, &self.pages[a].key).cmp(&(&self.pages[b].ord, &self.pages[b].key))
        });
        if order.iter().enumerate().all(|(i, &j)| i == j) {
            return false;
        }
        let mut states: Vec<Option<PageState>> = self.pages.drain(..).map(Some).collect();
        let mut pages: Vec<Option<Page>> = self.document.pages.drain(..).map(Some).collect();
        for j in order {
            self.pages.extend(states[j].take());
            self.document.pages.extend(pages[j].take());
        }
        true
    }

    /// Makes the page list match storage: adds pages that appeared and drops pages
    /// that were removed.
    fn sync_pages(&mut self, changes: &mut Vec<Change>, rebuilt: &mut HashSet<String>) {
        let stored = live_pages(&self.doc);
        let before: Vec<String> = self.pages.iter().map(|p| p.key.clone()).collect();
        let mut i = 0;
        while i < self.pages.len() {
            if stored.contains(&self.pages[i].key) {
                i += 1;
            } else {
                let gone = self.pages.remove(i);
                self.document.pages.remove(i);
                rebuilt.insert(gone.key.clone());
                changes.push(Change::PageRemoved { page: gone.key });
            }
        }
        for k in stored {
            if before.contains(&k) {
                continue;
            }
            let (state, page) = load_page(&self.doc, &k);
            self.pages.push(state);
            self.document.pages.push(page);
            changes.push(Change::PageAdded { page: k.clone() });
            rebuilt.insert(k);
        }
        let kept = |pages: &[PageState]| -> Vec<String> {
            pages
                .iter()
                .map(|p| p.key.clone())
                .filter(|k| before.contains(k))
                .collect()
        };
        let old_order = kept(&self.pages);
        self.sort_pages();
        if kept(&self.pages) != old_order {
            changes.push(Change::PagesReordered);
        }
    }

    fn reload_page(&mut self, i: usize, changes: &mut Vec<Change>) {
        let key = self.pages[i].key.clone();
        let (state, page) = load_page(&self.doc, &key);
        self.pages[i] = state;
        self.document.pages[i] = page;
        changes.push(Change::PageReloaded { page: key });
    }

    /// Applies tree and record changes of one page. `items` are tree nodes with a
    /// flag: true for "deleted", false for "read this node again".
    fn refresh_nodes(&mut self, i: usize, items: &[(TreeID, bool)], changes: &mut Vec<Change>) {
        let whole = self.pages[i].dups
            || items.len() > REBUILD_THRESHOLD
            || !refresh_nodes_in(
                &mut self.pages[i],
                &mut self.document.pages[i],
                items,
                changes,
            );
        if whole {
            self.reload_page(i, changes);
        }
    }
}

/// The incremental path. Returns false when the page must be rebuilt whole instead
/// (an ID claimed twice, a record without an ID, an unknown parent).
fn refresh_nodes_in(
    state: &mut PageState,
    page: &mut Page,
    items: &[(TreeID, bool)],
    changes: &mut Vec<Change>,
) -> bool {
    let key = state.key.clone();

    let mut read: Vec<TreeID> = Vec::new();
    // Elements taken out in this batch. Merging concurrent tree operations makes
    // the storage report "deleted, then created again" for nodes that end up where
    // they were; those are reported as changed (or not at all), not as removed and
    // added.
    let mut removed: HashMap<String, (Element, String)> = HashMap::new();
    for &(node, deleted) in items {
        if !deleted {
            // A node that comes back to life brings its subtree, but only the top
            // is announced: read every descendant not known yet.
            let mut stack = vec![node];
            let mut top = true;
            while let Some(n) = stack.pop() {
                if (top || !state.nodes.contains_key(&n)) && !read.contains(&n) {
                    read.push(n);
                }
                top = false;
                stack.extend(state.tree.children(n).unwrap_or_default());
            }
            continue;
        }
        // The event names the top of a deleted subtree only.
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            if let Some(id) = state.nodes.remove(&n) {
                let ord = state.ids.remove(&id).map(|n| n.ord).unwrap_or_default();
                if let Some(element) = page.remove(&id) {
                    removed.insert(id, (element, ord));
                }
            }
            stack.extend(state.tree.children(n).unwrap_or_default());
        }
    }

    // Register new nodes first, so a child read before its parent finds it.
    let mut records: Vec<(TreeID, Record)> = Vec::with_capacity(read.len());
    let mut claimed: HashSet<String> = HashSet::new();
    for &node in &read {
        if !state.alive(node) {
            continue;
        }
        let Ok(meta) = state.tree.get_meta(node) else {
            continue;
        };
        let record = schema::decode(&meta.get_deep_value());
        if !state.nodes.contains_key(&node) {
            match &record.raw_id {
                Some(id) if !state.ids.contains_key(id) && claimed.insert(id.clone()) => {
                    state.nodes.insert(node, id.clone());
                }
                // A second node claims an ID, or a record has none.
                _ => return false,
            }
        }
        records.push((node, record));
    }
    // A node that is gone without a delete event for it (deleted and touched
    // in one batch) is handled like a delete.
    // The same goes for whatever sits below such a node: a subtree moved under
    // a parent that another replica deleted is not walked by any event. Tree
    // deletions are rare next to property edits, so the whole page is checked
    // when one is in the batch.
    let sweep = items.iter().any(|&(_, deleted)| deleted) || read.iter().any(|&n| !state.alive(n));
    if sweep {
        let dead: Vec<TreeID> = state
            .nodes
            .keys()
            .copied()
            .filter(|&n| !state.alive(n))
            .collect();
        for node in dead {
            if let Some(id) = state.nodes.remove(&node) {
                let ord = state.ids.remove(&id).map(|n| n.ord).unwrap_or_default();
                if let Some(element) = page.remove(&id) {
                    removed.insert(id, (element, ord));
                }
            }
        }
    }

    for (node, record) in records {
        let id = state.nodes[&node].clone();
        let mut element = record.element;
        element.id.clone_from(&id);
        if element.parent.is_none() {
            element.parent = match state.tree.parent(node) {
                Some(TreeParentId::Node(p)) => match state.nodes.get(&p) {
                    Some(pid) => Some(pid.clone()),
                    None => return false,
                },
                _ => None,
            };
        }
        match state.ids.get(&id).map(|n| n.ord.clone()) {
            Some(old_ord) => {
                let Some(old) = page.get(&id) else { continue };
                let mut fields = diff_fields(old, &element);
                if old_ord == record.ord {
                    if let Some(slot) = page.get_mut(&id) {
                        *slot = element;
                    }
                } else {
                    fields |= Fields::ORDER;
                    page.remove(&id);
                    state.ids.remove(&id);
                    let at = state.position(page, &record.ord, &id);
                    page.insert(at, element);
                    state.ids.insert(
                        id.clone(),
                        Node {
                            node,
                            ord: record.ord,
                        },
                    );
                }
                if !fields.is_empty() {
                    changes.push(Change::ElementChanged {
                        page: key.clone(),
                        id,
                        fields,
                    });
                }
            }
            None => {
                let at = state.position(page, &record.ord, &id);
                page.insert(at, element);
                state.ids.insert(
                    id.clone(),
                    Node {
                        node,
                        ord: record.ord,
                    },
                );
                match removed.remove(&id) {
                    Some((old, old_ord)) => {
                        let mut fields = page
                            .get(&id)
                            .map_or(Fields::default(), |new| diff_fields(&old, new));
                        if old_ord != state.ids[&id].ord {
                            fields |= Fields::ORDER;
                        }
                        if !fields.is_empty() {
                            changes.push(Change::ElementChanged {
                                page: key.clone(),
                                id,
                                fields,
                            });
                        }
                    }
                    None => changes.push(Change::ElementAdded {
                        page: key.clone(),
                        id,
                    }),
                }
            }
        }
    }
    let mut gone: Vec<String> = removed.into_keys().collect();
    gone.sort_unstable();
    changes.extend(gone.into_iter().map(|id| Change::ElementRemoved {
        page: key.clone(),
        id,
    }));
    true
}

fn counted(v: Option<&LoroValue>) -> bool {
    matches!(v, Some(LoroValue::Bool(true)))
}

/// draw.io's file states how many pages it has. The number is not stored: it is
/// derived from the pages there are, so concurrent page edits cannot leave it wrong.
/// Returns whether it changed.
fn count_pages(passthrough: &mut [(String, String)], pages: usize) -> bool {
    let n = pages.to_string();
    let mut changed = false;
    for (k, v) in passthrough.iter_mut() {
        if k == "pages" && *v != n {
            *v = n.clone();
            changed = true;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_chain_runs_in_order_and_stamps_the_version() {
        fn first(doc: &LoroDoc) -> Result<(), loro::LoroError> {
            doc.get_map(META).insert("trail", "a")
        }
        fn second(doc: &LoroDoc) -> Result<(), loro::LoroError> {
            let meta = doc.get_map(META);
            let before = match meta.get("trail") {
                Some(ValueOrContainer::Value(LoroValue::String(s))) => s.to_string(),
                _ => String::new(),
            };
            meta.insert("trail", format!("{before}b"))
        }
        let old = LoroDoc::new();
        old.get_map(META).insert(key::SCHEMA, 5).unwrap();
        old.commit();
        let snapshot = old.export(ExportMode::Snapshot).unwrap();
        let chain: &[Migration] = &[(6, second), (5, first)];

        let migrated = migrate_with(&snapshot, 1, chain, 7).unwrap();
        let doc = LoroDoc::new();
        doc.import(&migrated).unwrap();
        let value = doc.get_map(META).get_deep_value();
        let LoroValue::Map(m) = value else { panic!() };
        assert_eq!(m.get(key::SCHEMA), Some(&LoroValue::I64(7)));
        assert_eq!(schema::text(m.get("trail")).as_deref(), Some("ab"));

        // No step for the version found: refused, not guessed.
        assert!(matches!(
            migrate_with(&snapshot, 1, &chain[..1], 7),
            Err(LoadError::NeedsMigration { found: 5 })
        ));
        // Written by a newer build.
        assert!(matches!(
            migrate_with(&snapshot, 1, chain, 4),
            Err(LoadError::SchemaTooNew { found: 5 })
        ));
        // Already current: nothing to do.
        assert!(migrate_with(&snapshot, 1, &[], 5).is_ok());
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let doc = LoroDoc::new();
        doc.get_map(META)
            .insert(key::SCHEMA, SCHEMA_VERSION + 1)
            .unwrap();
        doc.commit();
        let snapshot = doc.export(ExportMode::Snapshot).unwrap();
        assert!(matches!(
            Replica::load(&snapshot, 1),
            Err(LoadError::SchemaTooNew { .. })
        ));
        // The same arriving as an update while editing: operations stop.
        let mut r = Replica::new(2);
        r.import(&snapshot).unwrap();
        let refused = r.apply(Op::AddPage {
            key: None,
            name: "x".into(),
            index: 0,
        });
        assert!(matches!(refused, Err(OpError::SchemaTooNew { .. })));
        assert!(Replica::load(b"not a snapshot", 1).is_err());
    }
}
