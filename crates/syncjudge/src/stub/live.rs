//! A document's sync storage in the stub: loading the live state, sealing
//! versions, whole-document writes, compaction, history trim, thinning and
//! the history routes (08 "Persistence", "Whole-document saves alongside live
//! sessions", "Version history").

use std::collections::BTreeSet;

use diagrove_authjudge::http::{Request, Response};
use diagrove_authjudge::time::{rfc3339, DAY};
use diagrove_replica::Replica;
use loro::{ExportMode, LoroDoc, VersionVector};
use serde_json::{json, Value};

use super::validate::{index_of, snapshot};
use super::{err, not_found, Author, Doc, Fault, Issued, LogRow, Out, State, Stub, Version};
use crate::proto;

const COMPACT_ROWS: usize = 1000;
const COMPACT_BYTES: usize = 8 * 1024 * 1024;
const TRIM_BYTES: usize = 8 * 1024 * 1024;

/// The plain document of a Loro state.
pub(crate) fn document_of(doc: &LoroDoc) -> Option<diagrove_model::Document> {
    Replica::load(&snapshot(doc), 1)
        .ok()
        .map(|r| r.document().clone())
}

impl Stub {
    /// Loads (or builds) the live state of a document (08 "Persistence",
    /// "Whole-document saves alongside live sessions").
    pub(crate) fn ensure_live(&self, st: &mut State, id: &str) -> bool {
        let Some(d) = st.docs.get(id) else {
            return false;
        };
        if d.live.is_some() {
            return true;
        }
        if d.snapshot.is_none() && d.log.is_empty() {
            // Build it once from the latest version's text.
            let peer = st.new_peer();
            let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
            let Ok(imp) = diagrove_compat_drawio::import(&d.latest().text) else {
                return false;
            };
            let Ok(r) = Replica::from_document(&imp.document, peer) else {
                return false;
            };
            d.peers.insert(
                peer,
                Issued {
                    user: Some(d.owner.clone()),
                    token: None,
                    how: "import",
                    retired: false,
                },
            );
            d.snapshot = Some(r.snapshot());
            d.snapshot_seq = 0;
        }
        let skip_log = self.has(Fault::SnapshotBeforeLog);
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        let live = LoroDoc::new();
        if let Some(s) = &d.snapshot {
            if live.import(s).is_err() {
                return false;
            }
        }
        if !skip_log {
            for row in &d.log {
                let _ = live.import(&row.bytes);
            }
        }
        if d.index.roles.is_empty() {
            d.index = index_of(&live);
        }
        d.log_seq = d
            .log
            .last()
            .map(|r| r.seq)
            .unwrap_or(d.snapshot_seq)
            .max(d.sealed_log_seq);
        d.live = Some(live);
        true
    }

    pub(crate) fn encoded_size(d: &Doc) -> usize {
        d.snapshot.as_ref().map_or(0, Vec::len) + d.log.iter().map(|r| r.bytes.len()).sum::<usize>()
    }

    /// Appends an accepted update: committed at once, or after a delay with
    /// `ack-before-commit`.
    pub(crate) fn append(&self, st: &mut State, id: &str, bytes: &[u8], author: Author) -> u64 {
        let now = st.now();
        let delayed = self.has(Fault::AckBeforeCommit);
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        d.log_seq += 1;
        let seq = d.log_seq;
        let row = LogRow {
            seq,
            bytes: bytes.to_vec(),
        };
        if delayed {
            d.uncommitted.push((std::time::Instant::now(), row));
        } else {
            d.log.push(row);
        }
        d.authorship.push((seq, author));
        if let Some(l) = &d.live {
            let _ = l.import(bytes);
        }
        if self.has(Fault::UnsealedRefJoins) {
            let text = d
                .live
                .as_ref()
                .and_then(document_of)
                .map(|doc| diagrove_compat_drawio::export(&doc));
            if let Some(t) = text {
                let held: Vec<String> = super::images::refs(t.as_bytes())
                    .into_iter()
                    .filter(|h| st.images.contains_key(h))
                    .collect();
                let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
                d.image_set.extend(held);
            }
        }
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        if d.first_unsealed.is_none() {
            d.first_unsealed = Some(now);
        }
        d.updated = now;
        let rows = d.log.len();
        let size = d.log.iter().map(|r| r.bytes.len()).sum::<usize>();
        if rows >= COMPACT_ROWS || size >= COMPACT_BYTES {
            self.compact(st, id, false);
        }
        seq
    }

    /// Commits rows delayed by `ack-before-commit` once they are old enough.
    pub(crate) fn commit_delayed(&self, st: &mut State) {
        for d in st.docs.values_mut() {
            while d
                .uncommitted
                .first()
                .is_some_and(|(t, _)| t.elapsed().as_millis() >= 1500)
            {
                let (_, row) = d.uncommitted.remove(0);
                d.log.push(row);
            }
        }
    }

    /// 08 "Persistence": a new full snapshot, and with `trim` the history trim
    /// when its conditions hold apart from the 10 minutes without sockets.
    pub(crate) fn compact(&self, st: &mut State, id: &str, trim: bool) {
        if !self.ensure_live(st, id) {
            return;
        }
        let drop_tail = self.has(Fault::CompactionDropsTail);
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        let Some(live) = &d.live else { return };
        if !d.log.is_empty() {
            let snap = if drop_tail && d.log.len() >= 2 {
                // The snapshot without the last row, which is deleted anyway.
                let partial = LoroDoc::new();
                if let Some(s) = &d.snapshot {
                    let _ = partial.import(s);
                }
                for row in &d.log[..d.log.len() - 1] {
                    let _ = partial.import(&row.bytes);
                }
                snapshot(&partial)
            } else {
                snapshot(live)
            };
            d.snapshot = Some(snap);
            d.snapshot_seq = d.log.last().map(|r| r.seq).unwrap_or(d.snapshot_seq);
            d.log.clear();
        }
        if trim {
            let full = d.snapshot.as_ref().map_or(0, Vec::len);
            let shallow = live
                .export(ExportMode::shallow_snapshot(&live.oplog_frontiers()))
                .unwrap_or_default();
            if full > TRIM_BYTES && full > 4 * shallow.len() {
                d.trimmed = Some(live.oplog_vv().encode());
                d.snapshot = Some(shallow);
            }
        }
    }

    pub(crate) fn storage(&self, st: &State, id: &str) -> Value {
        let d = &st.docs[id];
        let sockets = st.sockets.values().filter(|s| s.doc == id).count();
        json!({
            "log_seq": d.log_seq,
            "snapshot_seq": d.snapshot_seq,
            "log_rows": d.log.len(),
            "log_bytes": d.log.iter().map(|r| r.bytes.len()).sum::<usize>(),
            "snapshot_bytes": d.snapshot.as_ref().map_or(0, Vec::len),
            "trimmed": d.trimmed.is_some(),
            "sockets": sockets,
            "version": d.latest().n,
            "unsealed": d.unsealed(),
        })
    }

    /// Seals the live state into a new version if anything was accepted since
    /// the latest version (08 "What a version is").
    pub(crate) fn seal(&self, st: &mut State, id: &str, kind: &'static str) -> bool {
        let now = st.now();
        let Some(d) = st.docs.get_mut(id) else {
            return false;
        };
        if !d.unsealed() {
            return false;
        }
        let Some(live) = &d.live else {
            return false;
        };
        let Some(doc) = document_of(live) else {
            return false;
        };
        let text = diagrove_compat_drawio::export(&doc).into_bytes();
        let since = d.sealed_log_seq;
        let mut authors: BTreeSet<Author> = d
            .authorship
            .iter()
            .filter(|(s, _)| *s > since)
            .map(|(_, a)| a.clone())
            .collect();
        authors.retain(|a| a.user.is_some());
        let n = d.next_version;
        d.next_version += 1;
        d.versions.push(Version {
            n,
            kind,
            name: None,
            restored_from: None,
            created_at: now,
            text,
            authors: authors.into_iter().collect(),
            images: BTreeSet::new(),
        });
        d.sealed_log_seq = d.log_seq;
        d.first_unsealed = None;
        d.updated = now;
        let before = d.versions.len();
        cap_versions(d);
        let thinned = d.versions.len() < before;
        self.images_after_version(st, id, thinned);
        self.limit_check(st, id);
        true
    }

    /// The read-only states of 08 "Limits": a sealed text over 10 MB, or the
    /// owner over the byte quota.
    pub(crate) fn limit_check(&self, st: &mut State, id: &str) {
        let Some(d) = st.docs.get(id) else { return };
        let owner = d.owner.clone();
        let big = d.latest().text.len() > proto::MAX_SEALED;
        let (_, bytes) = super::usage(self, st, &owner);
        let over = bytes > self.setup.quota_bytes;
        let ro = if big {
            Some("too_large")
        } else if over {
            Some("quota_exceeded")
        } else {
            None
        };
        let ids: Vec<String> = st
            .docs
            .values()
            .filter(|d| d.owner == owner)
            .map(|d| d.id.clone())
            .collect();
        for other in ids {
            let dd = st.docs.get_mut(&other).unwrap_or_else(|| unreachable!());
            if other == id {
                dd.readonly = ro;
            } else if over && dd.readonly.is_none() {
                dd.readonly = Some("quota_exceeded");
            } else if !over && dd.readonly == Some("quota_exceeded") {
                dd.readonly = None;
            }
        }
    }

    /// A whole-document write (`PUT` or restore): the difference as one
    /// change under a fresh peer issued to the caller, logged and broadcast,
    /// then a version with `text`.
    pub(crate) fn save(
        &self,
        st: &mut State,
        id: &str,
        text: &[u8],
        caller: Author,
        kind: &'static str,
        restored_from: Option<u64>,
    ) -> Result<u64, Response> {
        let Ok(imp) = diagrove_compat_drawio::import(text) else {
            return Err(err(422, "invalid", "not a diagram"));
        };
        // V6 and V7 on the body first (cheap, and before any CRDT work).
        let count: usize = imp.document.pages.iter().map(|p| p.elements().len()).sum();
        let long = imp.document.pages.iter().any(|p| {
            p.name.len() > proto::MAX_TEXT_FIELD
                || p.elements()
                    .iter()
                    .any(|e| e.label.len() > proto::MAX_LABEL)
        });
        if count > proto::MAX_ELEMENTS + imp.document.pages.len() * 2 || long {
            return Err(err(413, "too_large", "V6 or V7"));
        }
        if !self.ensure_live(st, id) {
            return Err(err(500, "invalid", "cannot load"));
        }
        if self.has(Fault::RestoreRewrites) && kind == "restore" {
            if let Some(from) = restored_from {
                let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
                d.versions.retain(|v| v.n <= from);
                d.next_version = from + 1;
            }
        }
        let peer = st.new_peer();
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        d.peers.insert(
            peer,
            Issued {
                user: caller.user.clone(),
                token: caller.token.clone(),
                how: if kind == "restore" { "restore" } else { "save" },
                retired: false,
            },
        );
        let live = d.live.as_ref().unwrap_or_else(|| unreachable!());
        let update = match super::diff::write_difference(&snapshot(live), &imp.document, peer) {
            Ok(u) => u,
            Err(e) => {
                self.say(&format!("save: {e}"));
                return Err(err(422, "invalid", "cannot write the difference"));
            }
        };
        // V6 and V7 of the result.
        let staging = live.fork();
        let _ = staging.import(&update);
        if super::validate::element_count(&staging) > proto::MAX_ELEMENTS {
            return Err(err(413, "too_large", "V7"));
        }
        let added = crate::client::spans(&update).values().any(|(a, b)| b > a);
        if added {
            let seq = self.append(st, id, &update, caller.clone());
            if !(self.has(Fault::PutNotBroadcast) && kind == "save") {
                self.broadcast(st, id, None, seq, &update);
            }
        }
        let now = st.now();
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        // The containers the save created are the layout's from now on.
        if let Some(l) = &d.live {
            d.index = index_of(l);
        }
        let n = d.next_version;
        d.next_version += 1;
        let since = d.sealed_log_seq;
        let mut authors: BTreeSet<Author> = d
            .authorship
            .iter()
            .filter(|(s, _)| *s > since)
            .map(|(_, a)| a.clone())
            .collect();
        authors.insert(caller);
        let text = if kind == "restore" {
            d.live
                .as_ref()
                .and_then(document_of)
                .map(|doc| diagrove_compat_drawio::export(&doc).into_bytes())
                .unwrap_or_else(|| text.to_vec())
        } else {
            text.to_vec()
        };
        d.versions.push(Version {
            n,
            kind,
            name: None,
            restored_from,
            created_at: now,
            text,
            authors: authors.into_iter().collect(),
            images: BTreeSet::new(),
        });
        d.sealed_log_seq = d.log_seq;
        d.first_unsealed = None;
        d.updated = now;
        let before = d.versions.len();
        cap_versions(d);
        let thinned = d.versions.len() < before;
        self.images_after_version(st, id, thinned);
        self.limit_check(st, id);
        Ok(n)
    }

    /// Sends an accepted update to every socket on the document but `from`.
    pub(crate) fn broadcast(
        &self,
        st: &State,
        id: &str,
        from: Option<u64>,
        seq: u64,
        bytes: &[u8],
    ) {
        let frame = proto::server_update(seq, bytes);
        for (sid, s) in &st.sockets {
            if s.doc != id || !s.welcomed {
                continue;
            }
            if Some(*sid) == from && !self.has(Fault::EchoToSender) {
                continue;
            }
            let _ = s.tx.send(Out::Binary(frame.clone()));
        }
    }

    /// The hourly thinning (08 "Retention").
    pub(crate) fn thin(&self, st: &mut State, id: &str, now: i64) {
        let drop_named = self.has(Fault::ThinningDropsNamed);
        let Some(d) = st.docs.get_mut(id) else { return };
        let latest = d.latest().n;
        let n = d.versions.len();
        let mut keep = vec![false; n];
        let mut bucket_seen: BTreeSet<(u8, i64)> = BTreeSet::new();
        for i in (0..n).rev() {
            let v = &d.versions[i];
            let life = v.n == latest
                || v.kind == "create"
                || v.kind == "restore"
                || (v.name.is_some() && !drop_named);
            let age = now - v.created_at;
            let bucket = if age < DAY {
                None
            } else if age < 7 * DAY {
                Some((1, v.created_at / 3600))
            } else if age < 90 * DAY {
                Some((2, v.created_at / DAY))
            } else {
                Some((3, v.created_at / (7 * DAY)))
            };
            keep[i] = life
                || match bucket {
                    None => true,
                    Some(b) => bucket_seen.insert(b),
                };
            if drop_named && v.name.is_some() && v.n != latest {
                keep[i] = false;
            }
        }
        let mut carried: Vec<Author> = Vec::new();
        let mut out = Vec::new();
        for (v, k) in std::mem::take(&mut d.versions).into_iter().zip(keep) {
            if k {
                let mut v = v;
                for a in carried.drain(..) {
                    if !v.authors.contains(&a) {
                        v.authors.push(a);
                    }
                }
                out.push(v);
            } else {
                carried.extend(v.authors);
            }
        }
        d.versions = out;
        self.images_after_thinning(d);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn versions_route(
        &self,
        st: &mut State,
        r: &Request,
        _now: i64,
        id: &str,
        rest: &[&str],
        editor: bool,
        edit_token: bool,
        caller: Author,
    ) -> Response {
        if !editor {
            return err(403, "forbidden", "editors only");
        }
        let m = r.method.as_str();
        let writes = !matches!(m, "GET" | "HEAD");
        if writes && !edit_token {
            return err(403, "forbidden", "edit tokens only");
        }
        match (m, rest) {
            ("GET", []) => {
                if !self.has(Fault::NoSealOnRead) {
                    self.seal(st, id, "auto");
                }
                let before = r.param("before").and_then(|b| b.parse::<u64>().ok());
                let limit = r
                    .param("limit")
                    .and_then(|l| l.parse::<usize>().ok())
                    .unwrap_or(50)
                    .clamp(1, 200);
                let d = &st.docs[id];
                let list: Vec<Value> = d
                    .versions
                    .iter()
                    .rev()
                    .filter(|v| before.is_none_or(|b| v.n < b))
                    .take(limit)
                    .map(|v| version_json(st, v))
                    .collect();
                Response::json(200, &Value::Array(list))
            }
            ("GET", [n]) => {
                let Some(n) = n.parse::<u64>().ok() else {
                    return not_found();
                };
                match st.docs[id].versions.iter().find(|v| v.n == n) {
                    Some(v) => Response::new(200)
                        .with("Content-Type", "application/xml")
                        .with("ETag", &format!("\"{n}\""))
                        .body(v.text.clone()),
                    None => not_found(),
                }
            }
            ("POST", []) => {
                let name = r.json().and_then(|v| {
                    v.get("name")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_owned())
                });
                let Some(name) = name.filter(|n| !n.is_empty() && n.chars().count() <= 200) else {
                    return err(422, "invalid", "name");
                };
                let sealed = self.seal(st, id, "auto");
                let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
                if let Some(v) = d.versions.last_mut() {
                    v.name = Some(name);
                }
                let v = version_json(st, st.docs[id].latest());
                Response::json(if sealed { 201 } else { 200 }, &v)
            }
            ("PATCH", [n]) => {
                let Some(n) = n.parse::<u64>().ok() else {
                    return not_found();
                };
                let body = r.json().unwrap_or(Value::Null);
                let name = match body.get("name") {
                    Some(Value::String(s)) => Some(s.trim().to_owned()),
                    Some(Value::Null) => None,
                    _ => return err(422, "invalid", "name"),
                };
                let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
                let Some(v) = d.versions.iter_mut().find(|v| v.n == n) else {
                    return not_found();
                };
                v.name = name;
                let d = &st.docs[id];
                let v = d
                    .versions
                    .iter()
                    .find(|v| v.n == n)
                    .unwrap_or_else(|| unreachable!());
                Response::json(200, &version_json(st, v))
            }
            ("POST", [n, "restore"]) => {
                let Some(n) = n.parse::<u64>().ok() else {
                    return not_found();
                };
                let Some(text) = st.docs[id]
                    .versions
                    .iter()
                    .find(|v| v.n == n)
                    .map(|v| v.text.clone())
                else {
                    return not_found();
                };
                self.seal(st, id, "auto");
                match self.save(st, id, &text, caller.clone(), "restore", Some(n)) {
                    Ok(v) => {
                        let uid = caller.user.clone().unwrap_or_default();
                        self.audit_restore(st, &uid, id, n, v);
                        Response::json(201, &json!({"version": v}))
                    }
                    Err(e) => e,
                }
            }
            _ => not_found(),
        }
    }

    fn audit_restore(&self, st: &mut State, user: &str, id: &str, from: u64, version: u64) {
        let seq = st.audit.len() as u64 + 1;
        let now = st.now();
        st.audit.push(json!({
            "seq": seq, "time": rfc3339(now), "actor": {"kind": "user", "id": user},
            "ip": "127.0.0.1", "action": "version_restored", "target": id,
            "detail": {"from": from, "version": version},
        }));
    }

    /// The catch-up after `welcome`: an update since `vv`, or a snapshot.
    pub(crate) fn catch_up(d: &Doc, vv: Option<&VersionVector>) -> Vec<u8> {
        let Some(live) = &d.live else {
            return Vec::new();
        };
        match vv {
            Some(v) => live.export(ExportMode::updates(v)).unwrap_or_default(),
            None => snapshot(live),
        }
    }
}

pub(crate) fn version_json(st: &State, v: &Version) -> Value {
    let authors: Vec<Value> = v
        .authors
        .iter()
        .map(|a| {
            let user = a
                .user
                .as_ref()
                .and_then(|u| st.users.get(u))
                .map(|u| json!({"id": u.id, "name": u.name}));
            let token = a
                .token
                .as_ref()
                .and_then(|t| st.tokens.iter().find(|k| &k.id == t))
                .map(|k| json!({"id": k.id, "name": k.name}));
            json!({"user": user, "token": token, "agent": a.token.is_some()})
        })
        .collect();
    json!({"version": v.n, "kind": v.kind, "name": v.name, "restored_from": v.restored_from,
        "created_at": rfc3339(v.created_at), "size": v.text.len(), "authors": authors})
}

/// `DIAGROVE_HISTORY_VERSIONS` (default 100): when reached, the oldest
/// versions that thinning would not keep for life go first; their authors
/// move to the next version kept (08 "Retention").
fn cap_versions(d: &mut super::Doc) {
    const CAP: usize = 100;
    while d.versions.len() > CAP {
        let latest = d.latest().n;
        let Some(i) = d.versions.iter().position(|v| {
            v.n != latest && v.kind != "create" && v.kind != "restore" && v.name.is_none()
        }) else {
            return;
        };
        let gone = d.versions.remove(i);
        if let Some(next) = d.versions.get_mut(i) {
            for a in gone.authors {
                if !next.authors.contains(&a) {
                    next.authors.push(a);
                }
            }
        }
    }
}
