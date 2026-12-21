//! One sync socket (08 "Frames", "Handshake", "Close codes", "Limits"): reads and
//! checks frames, waits for `hello`, joins the document's task, forwards update frames
//! to it within the rate limits, answers `ping`, and writes what the task sends.

use super::{ConnInfo, Msg, Slot};
use crate::AppState;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

/// Largest message the WebSocket layer reads; larger frames over the contract's
/// limits are read and then refused with 4413.
pub(crate) const READ_LIMIT: usize = 16 << 20;
/// A client's binary frame (`limits.update_bytes`).
pub const UPDATE_BYTES: usize = 4 << 20;
/// A text frame.
pub const TEXT_BYTES: usize = 64 << 10;
const HELLO_WAIT: Duration = Duration::from_secs(10);
const SILENCE: Duration = Duration::from_secs(45);
const PING_EVERY: Duration = Duration::from_secs(20);
/// A frame may wait this long for the rate limit; longer closes 4429.
const RATE_WAIT: Duration = Duration::from_secs(10);
/// Bytes waiting to be written to one socket before it is closed as too slow.
const QUEUE_BYTES: usize = 64 << 20;

/// Something to write to the socket.
pub(crate) enum Out {
    Text(String),
    Binary(Vec<u8>),
    Close(u16, &'static str),
}

/// The writing end of a socket, shared with the document's task.
#[derive(Clone)]
pub(crate) struct Outbox {
    tx: mpsc::UnboundedSender<Out>,
    queued: Arc<AtomicUsize>,
}

impl Outbox {
    fn push(&self, out: Out, n: usize) -> bool {
        if self.queued.fetch_add(n, Ordering::SeqCst) + n > QUEUE_BYTES {
            self.close(4503, "busy");
            return false;
        }
        self.tx.send(out).is_ok()
    }

    pub(crate) fn json(&self, v: &Value) -> bool {
        let s = v.to_string();
        let n = s.len();
        self.push(Out::Text(s), n)
    }

    pub(crate) fn binary(&self, b: Vec<u8>) -> bool {
        let n = b.len();
        self.push(Out::Binary(b), n)
    }

    pub(crate) fn close(&self, code: u16, reason: &'static str) {
        let _ = self.tx.send(Out::Close(code, reason));
    }
}

/// What the client said in `hello`.
#[derive(Clone, Debug)]
pub(crate) struct Hello {
    pub vv: Option<Vec<u8>>,
    pub peer: Option<u64>,
}

/// Why a frame closes the socket: the close code and its name.
type Close = (u16, &'static str);
const INVALID: Close = (4400, "invalid");
const TOO_LARGE: Close = (4413, "too_large");

fn parse_hello(v: &Value) -> Result<Hello, Close> {
    let o = v.as_object().ok_or(INVALID)?;
    if o.get("type").and_then(Value::as_str) != Some("hello") {
        return Err(INVALID);
    }
    match o.get("protocol") {
        Some(p) if p.as_u64() == Some(1) => {}
        Some(p) if p.is_number() => return Err((4426, "protocol")),
        _ => return Err(INVALID),
    }
    let vv = match o.get("vv") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(STANDARD.decode(s).map_err(|_| INVALID)?),
        Some(_) => return Err(INVALID),
    };
    let peer = match o.get("peer") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.parse::<u64>().map_err(|_| INVALID)?),
        Some(_) => return Err(INVALID),
    };
    if vv.is_some() != peer.is_some() {
        return Err(INVALID);
    }
    match o.get("client") {
        None | Some(Value::Null) => {}
        Some(Value::String(s)) if s.chars().count() <= 100 => {}
        Some(_) => return Err(INVALID),
    }
    Ok(Hello { vv, peer })
}

/// Longest string in a presence field (08 "Presence").
const PRESENCE_STRING: usize = 1024;
/// Most ids in a presence selection.
const SELECTION_IDS: usize = 1000;

fn short_string(v: &Value) -> Option<Value> {
    let s = v.as_str()?;
    (s.len() <= PRESENCE_STRING).then(|| Value::String(s.to_owned()))
}

fn finite(v: &Value) -> Option<Value> {
    let n = v.as_f64()?;
    n.is_finite().then(|| v.clone())
}

/// An object with `page` and the given finite numbers; other members are dropped.
fn placed(v: &Value, numbers: &[&str]) -> Option<Value> {
    let o = v.as_object()?;
    let mut out = serde_json::Map::new();
    out.insert("page".into(), short_string(o.get("page")?)?);
    for k in numbers {
        out.insert((*k).into(), finite(o.get(*k)?)?);
    }
    Some(Value::Object(out))
}

/// The presence fields of a `presence` frame, checked (08 "Presence"): absent fields
/// are left out, null clears, unknown members are ignored. `None` closes 4400.
fn presence_fields(o: &serde_json::Map<String, Value>) -> Option<serde_json::Map<String, Value>> {
    let mut fields = serde_json::Map::new();
    for (k, v) in o {
        let checked = match (k.as_str(), v) {
            ("type", _) => continue,
            ("cursor" | "selection" | "viewport" | "following", Value::Null) => Value::Null,
            ("cursor", v) => placed(v, &["x", "y"])?,
            ("viewport", v) => placed(v, &["x", "y", "width", "height"])?,
            ("selection", v) => {
                let mut sel = placed(v, &[])?;
                let ids = v.get("ids")?.as_array()?;
                if ids.len() > SELECTION_IDS {
                    return None;
                }
                let ids: Option<Vec<Value>> = ids.iter().map(short_string).collect();
                sel["ids"] = Value::Array(ids?);
                sel
            }
            ("following", v) => short_string(v)?,
            _ => continue,
        };
        fields.insert(k.clone(), checked);
    }
    Some(fields)
}

/// A token bucket.
struct Rate {
    tokens: f64,
    cap: f64,
    per_second: f64,
    at: Instant,
}

impl Rate {
    fn new(per_second: f64, cap: f64) -> Self {
        Rate {
            tokens: cap,
            cap,
            per_second,
            at: Instant::now(),
        }
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + dt * self.per_second).min(self.cap);
        self.at = now;
    }

    /// How long until `n` tokens are there.
    fn wait(&mut self, n: f64) -> Duration {
        self.refill();
        if self.tokens >= n {
            Duration::ZERO
        } else {
            Duration::from_secs_f64((n - self.tokens) / self.per_second)
        }
    }

    fn take(&mut self, n: f64) {
        self.refill();
        self.tokens -= n;
    }
}

async fn write_loop(
    mut sink: futures_util::stream::SplitSink<WebSocket, Message>,
    mut rx: mpsc::UnboundedReceiver<Out>,
    queued: Arc<AtomicUsize>,
    done: watch::Sender<bool>,
) {
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    loop {
        tokio::select! {
            out = rx.recv() => {
                let msg = match out {
                    None => break,
                    Some(Out::Close(code, reason)) => {
                        let _ = sink
                            .send(Message::Close(Some(CloseFrame {
                                code,
                                reason: reason.into(),
                            })))
                            .await;
                        break;
                    }
                    Some(Out::Text(s)) => {
                        queued.fetch_sub(s.len(), Ordering::SeqCst);
                        Message::Text(s.into())
                    }
                    Some(Out::Binary(b)) => {
                        queued.fetch_sub(b.len(), Ordering::SeqCst);
                        Message::Binary(b.into())
                    }
                };
                if sink.send(msg).await.is_err() {
                    break;
                }
            }
            _ = ping.tick() => {
                if sink.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }
    let _ = done.send(true);
    let _ = sink.close().await;
}

/// Serves one upgraded socket until it closes.
pub(crate) async fn serve(state: AppState, info: ConnInfo, ws: WebSocket, slot: Slot) {
    let (sink, mut stream) = ws.split();
    let (tx, rx) = mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let (done_tx, mut done) = watch::channel(false);
    let writer = tokio::spawn(write_loop(sink, rx, queued.clone(), done_tx));
    let out = Outbox { tx, queued };
    let sid = state.sync.next_sid();
    let doc_id = info.doc_id.clone();

    // Handshake: `hello` within 10 s.
    let hello = loop {
        let next = tokio::select! {
            _ = done.changed() => return finish(writer, out, slot).await,
            r = tokio::time::timeout(HELLO_WAIT, stream.next()) => r,
        };
        match next {
            Err(_) => {
                out.close(4408, "timeout");
                return finish(writer, out, slot).await;
            }
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => {
                return finish(writer, out, slot).await
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            Ok(Some(Ok(Message::Binary(_)))) => {
                out.close(INVALID.0, INVALID.1);
                return finish(writer, out, slot).await;
            }
            Ok(Some(Ok(Message::Text(t)))) => {
                if t.len() > TEXT_BYTES {
                    out.close(TOO_LARGE.0, TOO_LARGE.1);
                    return finish(writer, out, slot).await;
                }
                let parsed = serde_json::from_str::<Value>(&t)
                    .map_err(|_| INVALID)
                    .and_then(|v| parse_hello(&v));
                match parsed {
                    Ok(h) => break h,
                    Err((code, name)) => {
                        out.close(code, name);
                        return finish(writer, out, slot).await;
                    }
                }
            }
        }
    };

    // Join the document's task; it sends `welcome` and the catch-up.
    let mut joined = None;
    for _ in 0..4 {
        let tx = state.sync.sender(&state, &doc_id);
        let (reply, answer) = oneshot::channel();
        let msg = Msg::Join {
            sid,
            info: info.clone(),
            hello: hello.clone(),
            out: out.clone(),
            reply,
        };
        if tx.send(msg).is_err() {
            continue;
        }
        match answer.await {
            Ok(Ok(())) => {
                joined = Some(tx);
                break;
            }
            Ok(Err((code, name))) => {
                out.close(code, name);
                return finish(writer, out, slot).await;
            }
            Err(_) => continue,
        }
    }
    let Some(task) = joined else {
        out.close(4503, "busy");
        return finish(writer, out, slot).await;
    };

    let mut expect: u32 = 1;
    let mut frames = Rate::new(30.0, 120.0);
    let mut bytes = Rate::new(2.0 * 1024.0 * 1024.0, 8.0 * 1024.0 * 1024.0);
    let mut presence = Rate::new(20.0, 40.0);
    // While the server holds back reading for the rate, frames queue on the socket. A
    // queued frame has been waiting since the hold began, not since it is read, so
    // the 10 s of 08 "Limits" count from there. The hold ends when the next frame is
    // not already waiting to be read.
    let mut held_since: Option<Instant> = None;
    loop {
        let next = match futures_util::FutureExt::now_or_never(stream.next()) {
            Some(r) => Ok(r),
            None => {
                held_since = None;
                tokio::select! {
                    _ = done.changed() => break,
                    r = tokio::time::timeout(SILENCE, stream.next()) => r,
                }
            }
        };
        let msg = match next {
            Err(_) => {
                out.close(4408, "timeout");
                break;
            }
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => break,
            Ok(Some(Ok(m))) => m,
        };
        match msg {
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Text(t) => {
                if t.len() > TEXT_BYTES {
                    out.close(TOO_LARGE.0, TOO_LARGE.1);
                    break;
                }
                let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&t) else {
                    out.close(INVALID.0, INVALID.1);
                    break;
                };
                match o.get("type").and_then(Value::as_str) {
                    Some("ping") => match o.get("id") {
                        Some(id) if id.is_number() => {
                            out.json(&json!({"type": "pong", "id": id}));
                        }
                        _ => {
                            out.close(INVALID.0, INVALID.1);
                            break;
                        }
                    },
                    // Presence: checked, then over 20 a second dropped silently (08
                    // "Presence", "Limits").
                    Some("presence") => {
                        let Some(fields) = presence_fields(&o) else {
                            out.close(INVALID.0, INVALID.1);
                            break;
                        };
                        if presence.wait(1.0).is_zero() {
                            presence.take(1.0);
                            if task.send(Msg::Presence { sid, fields }).is_err() {
                                out.close(4503, "busy");
                                break;
                            }
                        }
                    }
                    _ => {
                        out.close(INVALID.0, INVALID.1);
                        break;
                    }
                }
            }
            Message::Binary(b) => {
                if b.len() > UPDATE_BYTES {
                    out.close(TOO_LARGE.0, TOO_LARGE.1);
                    break;
                }
                if b.len() < 5 || b[0] != 0x01 {
                    out.close(INVALID.0, INVALID.1);
                    break;
                }
                let seq = u32::from_be_bytes([b[1], b[2], b[3], b[4]]);
                if seq != expect {
                    out.close(INVALID.0, INVALID.1);
                    break;
                }
                expect = expect.wrapping_add(1);
                // Backpressure: stop reading until the frame fits the rate.
                let n = b.len() as f64;
                let wait = frames.wait(1.0).max(bytes.wait(n));
                if !wait.is_zero() {
                    let since = *held_since.get_or_insert_with(Instant::now);
                    if since.elapsed() + wait > RATE_WAIT {
                        out.close(4429, "rate_limited");
                        break;
                    }
                    tokio::time::sleep(wait).await;
                }
                frames.take(1.0);
                bytes.take(n);
                if task
                    .send(Msg::Update {
                        sid,
                        seq,
                        bytes: b[5..].to_vec(),
                    })
                    .is_err()
                {
                    out.close(4503, "busy");
                    break;
                }
            }
            Message::Close(_) => break,
        }
    }
    let _ = task.send(Msg::Leave { sid });
    finish(writer, out, slot).await
}

async fn finish(writer: tokio::task::JoinHandle<()>, out: Outbox, slot: Slot) {
    drop(out);
    let _ = tokio::time::timeout(Duration::from_secs(5), writer).await;
    drop(slot);
}
