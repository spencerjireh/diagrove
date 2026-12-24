//! Real-time sync (docs/specs/08-collaboration-and-server.md, "Sync protocol contract"):
//! the two WebSocket routes and their checks before the upgrade, one task per live
//! document ([`actor`]) that owns the document's CRDT state under a Postgres advisory
//! lock, and the hooks the HTTP routes use: sealing before reads, whole-document
//! saves as changes, and access changes reaching open sockets.

mod actor;
mod socket;

use crate::auth::{self, Principal, PublicAuth, Via};
use crate::error::{ApiError, ApiResult};
use crate::ratelimit::{self, Bucket};
use crate::AppState;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use diagrove_store::DocLocks;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::{mpsc, oneshot};

pub(crate) use actor::Msg;
pub use actor::{BatchRequest, LivePages, LiveRead, PutOutcome, PutRequest};

/// The WebSocket subprotocol.
pub const PROTOCOL: &str = "diagrove-sync.1";
/// Open sockets per document (08 "Limits").
pub const DOC_SOCKETS: usize = 50;
/// Open sockets per user or token across the instance.
pub const PRINCIPAL_SOCKETS: usize = 20;
/// `Retry-After` of a refusal for capacity, in seconds.
const BUSY_RETRY: u64 = 5;

/// Who is on a socket.
#[derive(Clone, Debug)]
pub(crate) enum Who {
    Person(Box<Principal>),
    /// A signed-out reader of a view link.
    Anonymous,
}

impl Who {
    pub(crate) fn principal(&self) -> Option<&Principal> {
        match self {
            Who::Person(p) => Some(p),
            Who::Anonymous => None,
        }
    }
}

/// What a socket was opened for.
#[derive(Clone, Debug)]
pub(crate) struct ConnInfo {
    pub doc_id: String,
    /// The view link of `GET /api/links/{link}/sync`.
    pub link: Option<String>,
    pub who: Who,
}

/// Which open sockets an access change may affect.
pub enum Scope<'a> {
    Doc(&'a str),
    All,
}

#[derive(Default)]
struct Counts {
    docs: HashMap<String, usize>,
    principals: HashMap<String, usize>,
}

/// The live documents of this process.
#[derive(Default)]
pub struct Hub {
    docs: Mutex<HashMap<String, mpsc::UnboundedSender<Msg>>>,
    counts: Mutex<Counts>,
    locks: tokio::sync::OnceCell<DocLocks>,
    closing: AtomicBool,
    next_sid: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A socket's place in the counts; given back when dropped.
pub(crate) struct Slot {
    state: AppState,
    doc: String,
    principal: Option<String>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut c = lock(&self.state.sync.counts);
        if let Some(n) = c.docs.get_mut(&self.doc) {
            *n -= 1;
            if *n == 0 {
                c.docs.remove(&self.doc);
            }
        }
        if let Some(p) = &self.principal {
            if let Some(n) = c.principals.get_mut(p) {
                *n -= 1;
                if *n == 0 {
                    c.principals.remove(p);
                }
            }
        }
    }
}

impl Hub {
    pub(crate) fn next_sid(&self) -> u64 {
        self.next_sid.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub(crate) async fn locks(&self, state: &AppState) -> diagrove_store::Result<&DocLocks> {
        self.locks
            .get_or_try_init(|| state.store.lock_connection())
            .await
    }

    /// The document's task, started if it is not running.
    pub(crate) fn sender(&self, state: &AppState, id: &str) -> mpsc::UnboundedSender<Msg> {
        let mut m = lock(&self.docs);
        if let Some(tx) = m.get(id) {
            if !tx.is_closed() {
                return tx.clone();
            }
        }
        let (tx, rx) = mpsc::unbounded_channel();
        m.insert(id.to_owned(), tx.clone());
        tokio::spawn(actor::run(state.clone(), id.to_owned(), rx, tx.clone()));
        tx
    }

    fn running(&self, id: &str) -> Option<mpsc::UnboundedSender<Msg>> {
        lock(&self.docs).get(id).filter(|t| !t.is_closed()).cloned()
    }

    /// Forgets a document's task if `tx` is still the registered one.
    pub(crate) fn remove(&self, id: &str, tx: &mpsc::UnboundedSender<Msg>) {
        let mut m = lock(&self.docs);
        if m.get(id).is_some_and(|t| t.same_channel(tx)) {
            m.remove(id);
        }
    }

    /// Sends a request to the document's task and waits for the answer, starting the
    /// task when needed. A task that stops before answering drops the request; it is
    /// sent again to a new task.
    pub(crate) async fn call<T>(
        &self,
        state: &AppState,
        id: &str,
        make: impl Fn(oneshot::Sender<T>) -> Msg,
    ) -> Option<T> {
        for _ in 0..4 {
            let tx = self.sender(state, id);
            let (reply, answer) = oneshot::channel();
            if tx.send(make(reply)).is_err() {
                continue;
            }
            if let Ok(v) = answer.await {
                return Some(v);
            }
        }
        None
    }

    fn reserve(&self, state: &AppState, doc: &str, principal: Option<String>) -> Option<Slot> {
        if self.closing.load(Ordering::SeqCst) {
            return None;
        }
        let mut c = lock(&self.counts);
        if c.docs.get(doc).copied().unwrap_or(0) >= DOC_SOCKETS {
            return None;
        }
        if let Some(p) = &principal {
            if c.principals.get(p).copied().unwrap_or(0) >= PRINCIPAL_SOCKETS {
                return None;
            }
            *c.principals.entry(p.clone()).or_default() += 1;
        }
        *c.docs.entry(doc.to_owned()).or_default() += 1;
        Some(Slot {
            state: state.clone(),
            doc: doc.to_owned(),
            principal,
        })
    }
}

pub(crate) fn fail(f: actor::Fail) -> ApiError {
    match f {
        actor::Fail::NotFound => ApiError::not_found(),
        actor::Fail::Busy => ApiError::busy(BUSY_RETRY),
        actor::Fail::Internal => ApiError::internal(),
        actor::Fail::Invalid(m) => ApiError::invalid(m),
        actor::Fail::TooLarge(m) => ApiError::too_large(m),
    }
}

/// Seals the live state into a new version if any update was accepted since the
/// latest version (08 "Whole-document saves alongside live sessions"). Called by
/// every route that returns content or a `version`.
pub async fn seal(state: &AppState, id: &str) -> ApiResult<()> {
    if state.sync.running(id).is_none() && !stored_unsealed(state, id).await? {
        return Ok(());
    }
    match state
        .sync
        .call(state, id, |reply| Msg::Seal { reply })
        .await
    {
        Some(Ok(())) => Ok(()),
        Some(Err(f)) => Err(fail(f)),
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// True when the database holds updates newer than the latest version (a process
/// stopped before sealing them).
async fn stored_unsealed(state: &AppState, id: &str) -> ApiResult<bool> {
    let Some(last) = state.store.last_log_seq(id).await? else {
        return Ok(false);
    };
    let Some(mark) = state.store.latest_version(id).await? else {
        return Ok(false);
    };
    Ok(last > mark.log_seq.unwrap_or(0))
}

/// `PUT /api/documents/{id}` as a change to the live state.
pub async fn put(state: &AppState, id: &str, req: PutRequest) -> ApiResult<PutOutcome> {
    match state
        .sync
        .call(state, id, |reply| Msg::Put {
            req: Box::new(req.clone()),
            reply,
        })
        .await
    {
        Some(Ok(o)) => Ok(o),
        Some(Err(f)) => Err(fail(f)),
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// The live document and its `<state>`, without sealing (09 "Live state").
pub async fn read(state: &AppState, id: &str) -> ApiResult<LiveRead> {
    match state
        .sync
        .call(state, id, |reply| Msg::Read { reply })
        .await
    {
        Some(Ok(r)) => Ok(r),
        Some(Err(f)) => Err(fail(f)),
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// An agent batch on the live document (09 "Batch"); the answer is the route's body.
pub async fn batch(state: &AppState, id: &str, req: BatchRequest) -> ApiResult<Value> {
    match state
        .sync
        .call(state, id, |reply| Msg::Batch {
            req: Box::new(req.clone()),
            reply,
        })
        .await
    {
        Some(r) => r,
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// Restores version `from` as a change to the live state (08 "Restore"); returns the
/// new version.
pub async fn restore(
    state: &AppState,
    id: &str,
    from: i64,
    principal: &crate::auth::Principal,
) -> ApiResult<i64> {
    match state
        .sync
        .call(state, id, |reply| Msg::Restore {
            from,
            principal: Box::new(principal.clone()),
            reply,
        })
        .await
    {
        Some(Ok(v)) => Ok(v),
        Some(Err(f)) => Err(fail(f)),
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// Re-checks access on open sockets after a change (08 "Roles during a session").
/// Returns once every affected socket was told.
pub async fn changed(state: &AppState, scope: Scope<'_>) {
    let targets: Vec<(String, mpsc::UnboundedSender<Msg>)> = {
        let m = lock(&state.sync.docs);
        match scope {
            Scope::Doc(id) => m
                .get(id)
                .map(|t| (id.to_owned(), t.clone()))
                .into_iter()
                .collect(),
            Scope::All => m.iter().map(|(k, t)| (k.clone(), t.clone())).collect(),
        }
    };
    let waits = targets.into_iter().filter_map(|(_, tx)| {
        let (reply, answer) = oneshot::channel();
        tx.send(Msg::Recheck { reply }).ok().map(|()| answer)
    });
    futures_util::future::join_all(waits).await;
}

/// `GET /api/test/documents/{id}/storage` and `POST .../compact`.
pub async fn storage(state: &AppState, id: &str, compact: bool) -> ApiResult<Value> {
    if state.store.document(id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    if !compact && state.sync.running(id).is_none() {
        // Without a task the database says it all.
        let s = state.store.sync_storage(id).await?;
        let mark = state
            .store
            .latest_version(id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        let unsealed = s.log_seq > mark.log_seq.unwrap_or(0);
        return Ok(actor::storage_json(&s, 0, mark.version, unsealed));
    }
    if compact && !state.store.has_doc_state(id).await? && state.sync.running(id).is_none() {
        return Box::pin(storage(state, id, false)).await;
    }
    let r = state
        .sync
        .call(state, id, |reply| {
            if compact {
                Msg::Compact { reply }
            } else {
                Msg::Storage { reply }
            }
        })
        .await;
    match r {
        Some(Ok(v)) => Ok(v),
        Some(Err(f)) => Err(fail(f)),
        None => Err(ApiError::busy(BUSY_RETRY)),
    }
}

/// Server shutdown (08 "Several server instances"): stop taking sockets, seal every
/// document with unsealed updates, close sockets with 1001 and release the locks.
pub async fn shutdown(state: &AppState) {
    state.sync.closing.store(true, Ordering::SeqCst);
    let targets: Vec<mpsc::UnboundedSender<Msg>> =
        lock(&state.sync.docs).values().cloned().collect();
    let waits = targets.into_iter().filter_map(|tx| {
        let (reply, answer) = oneshot::channel();
        tx.send(Msg::Shutdown { reply }).ok().map(|()| answer)
    });
    futures_util::future::join_all(waits).await;
}

fn offers_protocol(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|p| p.trim() == PROTOCOL)
}

/// `GET /api/documents/{id}/sync`.
pub async fn doc_sync(
    State(state): State<AppState>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    match upgrade(state, id, None, req).await {
        Ok(r) => r,
        Err(e) => e.into_response(),
    }
}

/// `GET /api/links/{link}/sync`.
pub async fn link_sync(
    State(state): State<AppState>,
    Path(link): Path<String>,
    req: Request,
) -> Response {
    match upgrade(state, String::new(), Some(link), req).await {
        Ok(r) => r,
        Err(e) => e.into_response(),
    }
}

/// The checks before the upgrade, in the contract's order (08 "Route and
/// authentication"), then the upgrade.
async fn upgrade(
    state: AppState,
    doc_id: String,
    link: Option<String>,
    req: Request,
) -> ApiResult<Response> {
    let (mut parts, _) = req.into_parts();
    // 1. A WebSocket upgrade offering the protocol.
    let ws = WebSocketUpgrade::from_request_parts(&mut parts, &state)
        .await
        .map_err(|_| ApiError::bad_request("not a WebSocket upgrade"))?;
    if !offers_protocol(&parts.headers) {
        return Err(ApiError::bad_request(format!(
            "the subprotocol {PROTOCOL} is required"
        )));
    }
    // 2. Authentication. The link route ignores tokens (fourth amendment).
    let principal = match &link {
        None => Some(
            auth::resolve(&parts, &state)
                .await?
                .ok_or_else(ApiError::unauthenticated)?,
        ),
        Some(_) => {
            let PublicAuth(p, _) = PublicAuth::from_request_parts(&mut parts, &state).await?;
            p
        }
    };
    // 3. Origin, which replaces the CSRF header on a socket.
    let origin = parts
        .headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    let by_session = principal
        .as_ref()
        .is_some_and(|p| matches!(p.via, Via::Session { .. }));
    match origin {
        Some(o) if o != state.config.public_origin => return Err(ApiError::csrf()),
        None if by_session => return Err(ApiError::csrf()),
        _ => {}
    }
    // 4. Access.
    let doc_id = match &link {
        None => {
            let p = principal.as_ref().expect("the document route has one");
            crate::documents::access(&state, p, &doc_id).await?.doc.id
        }
        Some(l) => {
            let (_, doc) = crate::documents::live_view_link(&state, l, principal.is_some()).await?;
            doc.id
        }
    };
    let ip = auth::client_ip(&parts, &state);
    // 5. Rate of new sockets.
    let key = match &principal {
        Some(p) => p.user.id.clone(),
        None => ratelimit::ip_key(ip),
    };
    state
        .limiter
        .check(
            Bucket::Sync,
            &key,
            state.config.rates.sync,
            state.clock.now(),
        )
        .await
        .map_err(ApiError::rate_limited)?;
    // 6. Capacity.
    let counted = principal.as_ref().map(|p| match p.token_id() {
        Some(t) => format!("token:{t}"),
        None => format!("user:{}", p.user.id),
    });
    let slot = state
        .sync
        .reserve(&state, &doc_id, counted)
        .ok_or_else(|| ApiError::busy(BUSY_RETRY))?;
    let info = ConnInfo {
        doc_id,
        link,
        who: match principal {
            Some(p) => Who::Person(Box::new(p)),
            None => Who::Anonymous,
        },
    };
    Ok(ws
        .protocols([PROTOCOL])
        .max_message_size(socket::READ_LIMIT)
        .max_frame_size(socket::READ_LIMIT)
        .on_upgrade(move |ws| socket::serve(state, info, ws, slot)))
}
