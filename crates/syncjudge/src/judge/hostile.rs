//! Raw Loro updates no honest replica would write (C7): a copy of a client's
//! state under its own peer, written directly through Loro.

use loro::{
    ExportMode, LoroDoc, LoroMap, LoroTree, LoroValue, TreeID, ValueOrContainer, VersionVector,
};

use crate::client::Client;
use crate::stub::validate::cid_of;

pub struct Forge {
    pub doc: LoroDoc,
    before: VersionVector,
    pub cid: String,
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

impl Forge {
    /// From a snapshot, writing as `peer`.
    pub fn from_snapshot(snapshot: &[u8], peer: u64) -> Option<Forge> {
        let doc = LoroDoc::new();
        doc.import(snapshot).ok()?;
        doc.set_peer_id(peer).ok()?;
        let before = doc.oplog_vv();
        let mut cid = None;
        doc.get_map("pages").for_each(|k, v| {
            if cid.is_none() && matches!(v, ValueOrContainer::Value(LoroValue::Bool(true))) {
                cid = unhex(k).map(|b| cid_of(&b));
            }
        });
        Some(Forge {
            doc,
            before,
            cid: cid?,
        })
    }

    /// From a client's replica, as the client's peer (or `peer`).
    pub fn of(c: &Client, peer: Option<u64>) -> Option<Forge> {
        let r = c.replica.as_ref()?;
        Forge::from_snapshot(&r.snapshot(), peer.or(c.peer()).unwrap_or(0x0bad_cafe))
    }

    pub fn tree(&self) -> LoroTree {
        self.doc.get_tree(format!("tree:{}", self.cid).as_str())
    }

    pub fn page(&self) -> LoroMap {
        self.doc.get_map(format!("page:{}", self.cid).as_str())
    }

    pub fn meta(&self, t: TreeID) -> LoroMap {
        self.tree()
            .get_meta(t)
            .unwrap_or_else(|_| self.doc.get_map("unreachable"))
    }

    fn k(&self, t: TreeID) -> Option<i64> {
        match self.meta(t).get("k")? {
            ValueOrContainer::Value(LoroValue::I64(k)) => Some(k),
            _ => None,
        }
    }

    pub fn root(&self) -> Option<TreeID> {
        let root_id = match self.page().get("root")? {
            ValueOrContainer::Value(LoroValue::String(s)) => s.to_string(),
            _ => return None,
        };
        self.tree().roots().into_iter().find(|t| {
            matches!(self.meta(*t).get("id"), Some(ValueOrContainer::Value(LoroValue::String(s))) if s.as_str() == root_id)
        })
    }

    pub fn layer(&self) -> Option<TreeID> {
        let root = self.root()?;
        self.tree()
            .children(root)?
            .into_iter()
            .find(|t| self.k(*t) == Some(0))
    }

    /// A shape (k 1) anywhere on the page.
    pub fn shape(&self) -> Option<TreeID> {
        self.tree()
            .nodes()
            .into_iter()
            .find(|t| self.k(*t) == Some(1) && !self.tree().is_node_deleted(t).unwrap_or(true))
    }

    /// A child container of a node's data.
    pub fn child_map(&self, t: TreeID, key: &str) -> Option<LoroMap> {
        match self.meta(t).get(key)? {
            ValueOrContainer::Container(c) => c.into_map().ok(),
            _ => None,
        }
    }

    pub fn label(&self, t: TreeID) -> Option<loro::LoroText> {
        match self.meta(t).get("label")? {
            ValueOrContainer::Container(c) => c.into_text().ok(),
            _ => None,
        }
    }

    /// A new node under `parent` with an id, `k` and `ord` (and nothing else
    /// a schema would require).
    pub fn new_node(&self, parent: Option<TreeID>, id: &str, k: i64) -> Option<TreeID> {
        let t = self.tree().create(parent).ok()?;
        let m = self.meta(t);
        m.insert("id", id).ok()?;
        m.insert("k", k).ok()?;
        m.insert("ord", "zz").ok()?;
        Some(t)
    }

    pub fn finish(self) -> Vec<u8> {
        self.doc.commit();
        self.doc
            .export(ExportMode::updates(&self.before))
            .unwrap_or_default()
    }
}

/// A list value of numbers.
pub fn nums(xs: &[f64]) -> LoroValue {
    LoroValue::List(
        xs.iter()
            .map(|x| LoroValue::Double(*x))
            .collect::<Vec<_>>()
            .into(),
    )
}
