//! The batch of `POST /api/documents/{id}/ops` (09 "Batch"): reading the operations,
//! applying them to a replica of the live document as one undo step, and the refusal
//! codes. The document's task (`sync::actor`) stores and broadcasts the result.

use crate::error::ApiError;
use diagrove_layout::{Layout, LayoutError};
use diagrove_replica::{Change, Op, OpError, Replica};
use serde_json::{json, Value};
use std::collections::HashSet;

/// Most operations in one batch.
pub const MAX_OPS: usize = 500;
/// Most ids in an agent's presence selection (08 "Presence").
pub const SELECTION_IDS: usize = 1000;

/// Most UTF-8 bytes of a label (08 V6), checked before any work is done on it.
const LABEL_BYTES: usize = 1 << 20;
/// A `SetLabel` whose old and new text together are longer than this is written as
/// one splice of the part that differs. The smallest-edit search `SetLabel` runs
/// takes time quadratic in the difference, which one request must not be able to ask
/// of a megabyte.
const SMALL_LABEL: usize = 8 * 1024;

/// One operation of a batch.
#[derive(Clone, Debug)]
pub enum BatchOp {
    Op(Op),
    Layout(Layout),
}

/// The body of the route, checked for shape (400 `invalid` otherwise).
#[derive(Clone, Debug)]
pub struct Batch {
    pub ops: Vec<BatchOp>,
    pub if_state: Option<String>,
}

/// What a batch did to the replica it ran on.
#[derive(Debug, Default)]
pub struct Applied {
    /// `(operation index, id or page key)` of everything created.
    pub created: Vec<(usize, String)>,
    /// Element ids added or changed and still there.
    pub changed: Vec<String>,
    /// The page of the last element change and the changed ids on it.
    pub selection: Option<(String, Vec<String>)>,
}

impl Applied {
    pub fn json(&self, state: &str) -> Value {
        json!({
            "state": state,
            "created": self
                .created
                .iter()
                .map(|(op, id)| json!({"op": op, "id": id}))
                .collect::<Vec<_>>(),
            "changed": self.changed,
        })
    }
}

/// Reads `{"ops": [...], "if_state": "..."}`. Malformed input, an unknown operation
/// or field, an empty or over-long `ops` are 400 `invalid`.
pub fn parse(body: Value) -> Result<Batch, ApiError> {
    let Value::Object(mut map) = body else {
        return Err(ApiError::bad_request("the body must be a JSON object"));
    };
    let ops = map
        .remove("ops")
        .ok_or_else(|| ApiError::bad_request("ops is required"))?;
    let if_state = match map.remove("if_state") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(_) => return Err(ApiError::bad_request("if_state must be a string")),
    };
    if let Some(k) = map.keys().next() {
        return Err(ApiError::bad_request(format!("unknown field {k:?}")));
    }
    let Value::Array(list) = ops else {
        return Err(ApiError::bad_request("ops must be an array"));
    };
    if list.is_empty() || list.len() > MAX_OPS {
        return Err(ApiError::bad_request(format!(
            "ops must hold 1 to {MAX_OPS} operations"
        )));
    }
    let mut ops = Vec::with_capacity(list.len());
    for (i, v) in list.into_iter().enumerate() {
        let bad = |e: String| ApiError::bad_request(format!("operation {i}: {e}"));
        let layout = match &v {
            Value::Object(m) if m.len() == 1 => m.contains_key("Layout"),
            _ => false,
        };
        if layout {
            let Value::Object(mut m) = v else {
                unreachable!("checked above")
            };
            let l: Layout = serde_json::from_value(m.remove("Layout").unwrap_or_default())
                .map_err(|e| bad(e.to_string()))?;
            ops.push(BatchOp::Layout(l));
        } else {
            let op: Op = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
            ops.push(BatchOp::Op(op));
        }
    }
    Ok(Batch { ops, if_state })
}

/// 422 `invalid` for operation `op` with a refusal code.
fn refusal(op: usize, code: &'static str, message: String) -> ApiError {
    ApiError::invalid(message).with(json!({"op": op, "code": code}))
}

fn op_refusal(index: usize, e: &OpError) -> ApiError {
    let code = match e {
        OpError::NoPage(_) => "no_page",
        OpError::PageExists(_) => "page_exists",
        OpError::NoElement(_) => "no_element",
        OpError::ElementExists(_) => "element_exists",
        OpError::WrongKind { .. } => "wrong_kind",
        OpError::Cycle { .. } => "cycle",
        OpError::BadParent { .. } => "bad_parent",
        OpError::NotASibling { .. } => "not_a_sibling",
        OpError::BadTerminal(_) => "bad_terminal",
        OpError::Root => "root",
        OpError::IsLayer(_) => "is_layer",
        OpError::NotALayer(_) => "not_a_layer",
        OpError::LastLayer => "last_layer",
        OpError::LastPage => "last_page",
        OpError::Invalid(_) => "invalid_value",
        OpError::MixedParents => "mixed_parents",
        OpError::NothingToGroup => "nothing_to_group",
        OpError::SchemaTooNew { .. } | OpError::Storage(_) => {
            tracing::error!(error = %e, "applying a batch");
            return ApiError::internal();
        }
    };
    refusal(index, code, e.to_string())
}

fn layout_refusal(index: usize, e: &LayoutError) -> ApiError {
    let code = match e {
        LayoutError::NoPage(_) => "no_page",
        LayoutError::NoElement(_) => "no_element",
        LayoutError::WrongKind(_) => "wrong_kind",
        LayoutError::MixedParents => "mixed_parents",
        LayoutError::InvalidValue(_) => "invalid_value",
        LayoutError::NotAForest => "layout",
    };
    refusal(index, code, e.to_string())
}

/// 413 `too_large` for a label over its limit (08 "Limits").
fn label_fits(text: &str) -> Result<(), ApiError> {
    if text.len() > LABEL_BYTES {
        return Err(ApiError::too_large(format!(
            "a label of {} bytes is over the limit of {LABEL_BYTES}",
            text.len()
        )));
    }
    Ok(())
}

/// Checks the labels an operation carries, and turns a `SetLabel` on long text into
/// the splice that replaces what differs between the old label and the new one.
fn prepare(replica: &Replica, op: Op) -> Result<Op, ApiError> {
    match op {
        Op::CreateElement { ref init, .. } => {
            label_fits(&init.label)?;
            Ok(op)
        }
        Op::SpliceLabel { ref insert, .. } => {
            label_fits(insert)?;
            Ok(op)
        }
        Op::SetLabel { page, id, text } => {
            label_fits(&text)?;
            let old = replica
                .page(&page)
                .and_then(|p| p.get(&id))
                .map(|e| e.label.as_str());
            match old {
                Some(old) if old != text && old.len() + text.len() > SMALL_LABEL => {
                    let (a, b): (Vec<char>, Vec<char>) =
                        (old.chars().collect(), text.chars().collect());
                    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
                    let tail = a[head..]
                        .iter()
                        .rev()
                        .zip(b[head..].iter().rev())
                        .take_while(|(x, y)| x == y)
                        .count();
                    Ok(Op::SpliceLabel {
                        page,
                        id,
                        at: head,
                        delete: a.len() - head - tail,
                        insert: b[head..b.len() - tail].iter().collect(),
                    })
                }
                _ => Ok(Op::SetLabel { page, id, text }),
            }
        }
        op => Ok(op),
    }
}

/// The `page` field of an operation; `AddPage` has none.
fn page_field(op: &mut Op) -> Option<&mut String> {
    match op {
        Op::AddPage { .. } => None,
        Op::CreateElement { page, .. }
        | Op::DeleteElements { page, .. }
        | Op::Move { page, .. }
        | Op::Resize { page, .. }
        | Op::Rotate { page, .. }
        | Op::SetOffset { page, .. }
        | Op::SetStyle { page, .. }
        | Op::ReplaceStyle { page, .. }
        | Op::SetLabel { page, .. }
        | Op::SpliceLabel { page, .. }
        | Op::Reparent { page, .. }
        | Op::Reorder { page, .. }
        | Op::SetTerminal { page, .. }
        | Op::SetWaypoints { page, .. }
        | Op::Group { page, .. }
        | Op::Ungroup { page, .. }
        | Op::Detach { page, .. }
        | Op::SetFlag { page, .. }
        | Op::SetProperty { page, .. }
        | Op::AddLayer { page, .. }
        | Op::RemoveLayer { page, .. }
        | Op::RemovePage { page }
        | Op::RenamePage { page, .. }
        | Op::MovePage { page, .. }
        | Op::SetPageSettings { page, .. } => Some(page),
    }
}

/// The key of the page a path or a `page` field names: a key, or `@N` for the Nth
/// page counting from 1. `None` when there is no such page.
pub fn resolve_page<'a>(keys: &[&'a str], name: &str) -> Option<&'a str> {
    if let Some(&k) = keys.iter().find(|k| **k == name) {
        return Some(k);
    }
    let n: usize = name.strip_prefix('@')?.parse().ok()?;
    keys.get(n.checked_sub(1)?).copied()
}

/// What an operation creates, when it names it itself.
enum Creates {
    Nothing,
    Element(Option<String>),
    Page(Option<String>),
}

fn creates(op: &Op) -> Creates {
    match op {
        Op::CreateElement { id, .. } | Op::AddLayer { id, .. } => Creates::Element(id.clone()),
        Op::Group { group_id, .. } => Creates::Element(group_id.clone()),
        Op::AddPage { key, .. } => Creates::Page(key.clone()),
        _ => Creates::Nothing,
    }
}

/// Element changes in the order they happened, each id once per page.
#[derive(Default)]
struct Touched {
    order: Vec<(String, String)>,
    seen: HashSet<(String, String)>,
    last_page: Option<String>,
}

impl Touched {
    fn add(&mut self, page: &str, id: &str) {
        let key = (page.to_owned(), id.to_owned());
        if self.seen.insert(key.clone()) {
            self.order.push(key);
        }
        self.last_page = Some(page.to_owned());
    }

    fn record(&mut self, replica: &Replica, changes: &[Change]) {
        for c in changes {
            match c {
                Change::ElementAdded { page, id } | Change::ElementChanged { page, id, .. } => {
                    self.add(page, id);
                }
                Change::PageReloaded { page } => {
                    // "Treat every element as changed."
                    if let Some(p) = replica.page(page) {
                        let ids: Vec<String> = p.elements().iter().map(|e| e.id.clone()).collect();
                        for id in ids {
                            self.add(page, &id);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// Applies `ops` to `replica` in order as one undo step. The replica is a copy of
/// the live document under the request's peer: on a refusal the caller drops it and
/// nothing was applied.
pub fn run(replica: &mut Replica, ops: Vec<BatchOp>) -> Result<Applied, ApiError> {
    replica.begin_group();
    let result = run_grouped(replica, ops);
    replica.end_group();
    result
}

fn run_grouped(replica: &mut Replica, ops: Vec<BatchOp>) -> Result<Applied, ApiError> {
    let generated = format!("{}-", replica.peer());
    let mut reported: HashSet<String> = HashSet::new();
    let mut touched = Touched::default();
    let mut created = Vec::new();
    for (index, op) in ops.into_iter().enumerate() {
        let keys: Vec<String> = replica.page_keys().map(str::to_owned).collect();
        let keys_ref: Vec<&str> = keys.iter().map(String::as_str).collect();
        let no_page = |name: &str| refusal(index, "no_page", format!("no page {name:?}"));
        match op {
            BatchOp::Layout(mut l) => {
                l.page = resolve_page(&keys_ref, &l.page)
                    .ok_or_else(|| no_page(&l.page))?
                    .to_owned();
                // Planned against the document as it stands at this point of the batch.
                // By key, not by id: an imported page with an empty or repeated id has
                // a generated key that `plan` would not find.
                let page = replica.page(&l.page).ok_or_else(|| no_page(&l.page))?;
                let planned =
                    diagrove_layout::plan_page(page, &l).map_err(|e| layout_refusal(index, &e))?;
                for op in planned {
                    let changes = replica.apply(op).map_err(|e| match op_refusal(index, &e) {
                        // The plan's own operations failing is a layout that cannot run.
                        e if e.status.is_server_error() => e,
                        e => refusal(index, "layout", e.message),
                    })?;
                    touched.record(replica, &changes);
                }
            }
            BatchOp::Op(mut op) => {
                if let Some(page) = page_field(&mut op) {
                    *page = resolve_page(&keys_ref, page)
                        .ok_or_else(|| no_page(page))?
                        .to_owned();
                }
                let mut op = prepare(replica, op)?;
                let makes = creates(&op);
                let page = page_field(&mut op).map(|p| p.clone());
                let changes = replica.apply(op).map_err(|e| op_refusal(index, &e))?;
                match makes {
                    Creates::Nothing => {}
                    Creates::Element(Some(id)) => created.push((index, id)),
                    Creates::Element(None) => {
                        let added = changes.iter().find_map(|c| match c {
                            Change::ElementAdded { id, .. } => Some(id.clone()),
                            _ => None,
                        });
                        // A page rebuilt from storage reports no single addition: the
                        // new element is the one with an id this request's peer made.
                        let added = added.or_else(|| {
                            let p = replica.page(page.as_deref()?)?;
                            p.elements()
                                .iter()
                                .rev()
                                .map(|e| &e.id)
                                .find(|id| id.starts_with(&generated) && !reported.contains(*id))
                                .cloned()
                        });
                        if let Some(id) = added {
                            reported.insert(id.clone());
                            created.push((index, id));
                        }
                    }
                    Creates::Page(Some(key)) => created.push((index, key)),
                    Creates::Page(None) => {
                        let added = changes.iter().find_map(|c| match c {
                            Change::PageAdded { page } => Some(page.clone()),
                            _ => None,
                        });
                        if let Some(key) = added {
                            created.push((index, key));
                        }
                    }
                }
                touched.record(replica, &changes);
            }
        }
    }
    // Without what the batch removed again.
    let alive = |page: &str, id: &str| replica.page(page).is_some_and(|p| p.contains(id));
    let mut changed = Vec::new();
    let mut listed: HashSet<&str> = HashSet::new();
    for (page, id) in &touched.order {
        if alive(page, id) && listed.insert(id) {
            changed.push(id.clone());
        }
    }
    let selection = touched
        .last_page
        .filter(|p| replica.page(p).is_some())
        .map(|page| {
            let ids = touched
                .order
                .iter()
                .filter(|(p, id)| *p == page && alive(p, id))
                .map(|(_, id)| id.clone())
                .take(SELECTION_IDS)
                .collect();
            (page, ids)
        });
    Ok(Applied {
        created,
        changed,
        selection,
    })
}
