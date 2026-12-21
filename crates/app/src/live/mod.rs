//! The editor's sync client (TRACKER M3-24): real-time co-editing of a server
//! document over the sync WebSocket of docs/specs/08-collaboration-and-server.md
//! ("Sync protocol contract", "Presence", "Version history"), with the behaviour
//! of docs/specs/10-ui.md ("Co-editing").
//!
//! [`Live`] has no network of its own, like [`crate::account::Account`]. It asks
//! the host to open, write to and close one WebSocket at a time
//! ([`Live::take_socket_ops`]) and to send HTTP requests ([`Live::take_requests`]);
//! the host hands back what arrives, tagged with the socket's serial so that
//! events of an old socket are ignored. Time is passed in (`now`, milliseconds on
//! a monotonic clock), so the tests drive every timer. It reads and writes the
//! editor's replica: local updates from [`Editor::take_local_updates`], remote ones
//! into [`Editor::import_remote`], the server's snapshot into
//! [`Editor::load_live`].

pub mod protocol;
pub mod ui;

use std::collections::{HashMap, VecDeque};

use crate::account::api::{segment, Method, Problem, Request, Response, Role};
use crate::editor::Editor;
use protocol::{close, Participant, ServerBinary, ServerMessage, Version};

/// What is being edited live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Document(String),
    /// A view link: read-only, anonymous unless signed in.
    Link(String),
}

impl Target {
    pub fn sync_path(&self) -> String {
        match self {
            Target::Document(id) => format!("/api/documents/{}/sync", segment(id)),
            Target::Link(link) => format!("/api/links/{}/sync", segment(link)),
        }
    }

    /// Where the reason for a refused upgrade is read (08, "Route and
    /// authentication").
    fn reason_path(&self) -> String {
        match self {
            Target::Document(id) => format!("/api/documents/{}/meta", segment(id)),
            Target::Link(link) => format!("/api/links/{}/document", segment(link)),
        }
    }

    fn document_id(&self) -> Option<&str> {
        match self {
            Target::Document(id) => Some(id),
            Target::Link(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No live document.
    Off,
    /// Asking whether the server has the sync route.
    Probing,
    /// A server without sync: the document saves with `PUT` as before.
    Http,
    /// A socket is opening, or waiting for `welcome` and the catch-up.
    Connecting,
    /// Welcomed and caught up: updates stream both ways.
    Open,
    /// Between sockets, reconnecting at `retry_at` (or waiting for the reason a
    /// socket was refused).
    Waiting,
    /// Ended by a close that does not reconnect; read-only.
    Stopped,
}

/// What the host does with the WebSocket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SocketOp {
    /// Open a socket to this same-origin path with the `diagrove-sync.1`
    /// subprotocol. Any socket still open is closed first.
    Open {
        serial: u64,
        path: String,
    },
    Text {
        serial: u64,
        text: String,
    },
    Binary {
        serial: u64,
        bytes: Vec<u8>,
    },
    Close {
        serial: u64,
        code: u16,
    },
}

/// How the connection looks to the person, for the status bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Saved,
    Saving(usize),
    /// Disconnected and reconnecting; `read_only` once the grace has ended.
    Reconnecting {
        unsaved: usize,
        read_only: bool,
    },
    /// Reloading after a reset.
    Reloading,
    Stopped,
}

/// A client update frame awaiting its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Frame {
    seq: u32,
    /// Local edits this frame carries, for the count of unsaved changes.
    edits: usize,
    /// Sent in answer to a `nack`.
    resend: bool,
}

#[derive(Clone, Debug)]
enum Pending {
    Probe,
    Reason,
    List { append: bool },
    Name,
    Rename,
    Restore { from: u64 },
}

/// The version history window's state.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub open: bool,
    pub versions: Vec<Version>,
    pub loading: bool,
    /// The last page was full: older versions may exist.
    pub more: bool,
    /// The "Name current version" field.
    pub name: String,
    /// A version being renamed and the text field.
    pub rename: Option<(u64, String)>,
    /// A restore waiting for confirmation.
    pub confirm_restore: Option<u64>,
}

/// What the editor sends as its presence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalPresence {
    pub page: Option<String>,
    /// Page coordinates of the pointer over the canvas.
    pub cursor: Option<(f64, f64)>,
    pub selection: Vec<String>,
    /// The visible area: x, y, width, height in page units.
    pub viewport: Option<[f64; 4]>,
}

/// Default grace period when the server's `limits` do not say (A11).
const GRACE_MS: f64 = 10_000.0;
/// Send `ping` after this long with nothing received.
const PING_MS: f64 = 20_000.0;
/// Treat the socket as lost after this long with nothing received.
const LOST_MS: f64 = 45_000.0;
/// Presence is sent at most this often.
const PRESENCE_MS: f64 = 100.0;
/// Reconnect delays in seconds; the last repeats.
const BACKOFF_S: [f64; 7] = [0.0, 1.0, 2.0, 4.0, 8.0, 16.0, 30.0];
/// Least delay after 4429, 4503, 429 or 503.
const SLOW_MS: f64 = 5_000.0;

pub struct Live {
    target: Option<Target>,
    phase: Phase,
    /// For a server without sync: whether the role lets the person edit.
    http_can_edit: bool,
    serial: u64,
    socket_open: bool,
    /// `welcome` arrived on this socket and its catch-up is still to come.
    awaiting_sync: bool,
    /// The editor holds a replica from the server (not the `.drawio` copy).
    has_replica: bool,
    peer: Option<u64>,
    /// `welcome.vv`, until the catch-up is imported.
    welcome_vv: Option<Vec<u8>>,
    pub role: Role,
    writable: bool,
    readonly_reason: Option<String>,
    next_seq: u32,
    inflight: VecDeque<Frame>,
    /// Local edits not in any frame on the open socket: made while disconnected,
    /// or in frames of a socket that was lost. Sent as one frame after `welcome`.
    unsent: usize,
    attempt: usize,
    retry_at: Option<f64>,
    grace_ms: f64,
    grace_until: Option<f64>,
    /// A `reject` arrived: its message, until the reset is reported.
    rejected: Option<String>,
    resetting: bool,
    /// Edits discarded by a reset, for its notice.
    reset_lost: usize,
    last_received: f64,
    ping_sent: bool,
    ping_id: u64,
    save_waiting: bool,
    /// Why live editing stopped.
    pub stopped: Option<String>,
    pub participants: Vec<Participant>,
    pub me: Option<Participant>,
    pub following: Option<String>,
    /// The followed viewport last shown, so it is applied only when it moves.
    pub(crate) followed_shown: Option<protocol::Area>,
    wanted: LocalPresence,
    sent: LocalPresence,
    sent_following: Option<String>,
    presence_at: f64,
    rng: u64,
    epoch: u64,
    outbox: Vec<(u64, Request)>,
    pending: HashMap<u64, (u64, Pending)>,
    next_http: u64,
    sockets: Vec<SocketOp>,
    /// `X-Diagrove-CSRF` for history changes, from `GET /api/me`.
    pub csrf: Option<String>,
    pub history: History,
    /// A notice for the shell to show: text and whether it is an error.
    pub notice: Option<(String, bool)>,
    /// The session ended: the shell opens the sign-in window.
    pub sign_in: bool,
}

impl Default for Live {
    fn default() -> Self {
        Self::new()
    }
}

impl Live {
    pub fn new() -> Self {
        Self::with_seed((crate::now_ms() as u64) ^ 0x9e37_79b9_7f4a_7c15)
    }

    /// A client whose reconnect delays vary by this seed (tests fix it).
    pub fn with_seed(seed: u64) -> Self {
        Self {
            target: None,
            phase: Phase::Off,
            http_can_edit: false,
            serial: 0,
            socket_open: false,
            awaiting_sync: false,
            has_replica: false,
            peer: None,
            welcome_vv: None,
            role: Role::Viewer,
            writable: false,
            readonly_reason: None,
            next_seq: 1,
            inflight: VecDeque::new(),
            unsent: 0,
            attempt: 0,
            retry_at: None,
            grace_ms: GRACE_MS,
            grace_until: None,
            rejected: None,
            resetting: false,
            reset_lost: 0,
            last_received: 0.0,
            ping_sent: false,
            ping_id: 0,
            save_waiting: false,
            stopped: None,
            participants: Vec::new(),
            me: None,
            following: None,
            followed_shown: None,
            wanted: LocalPresence::default(),
            sent: LocalPresence::default(),
            sent_following: None,
            presence_at: f64::NEG_INFINITY,
            rng: seed | 1,
            epoch: 0,
            outbox: Vec::new(),
            pending: HashMap::new(),
            next_http: 1,
            sockets: Vec::new(),
            csrf: None,
            history: History::default(),
            notice: None,
            sign_in: false,
        }
    }

    // ---- the host's side ---------------------------------------------------

    pub fn take_socket_ops(&mut self) -> Vec<SocketOp> {
        std::mem::take(&mut self.sockets)
    }

    pub fn take_requests(&mut self) -> Vec<(u64, Request)> {
        std::mem::take(&mut self.outbox)
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn target(&self) -> Option<&Target> {
        self.target.as_ref()
    }

    /// True while the document is edited over the socket (not off, not a server
    /// without sync).
    pub fn is_live(&self) -> bool {
        !matches!(self.phase, Phase::Off | Phase::Http)
    }

    /// True while it is not yet known whether the document is live.
    pub fn busy(&self) -> bool {
        self.phase == Phase::Probing
            || (self.is_live() && !self.has_replica && self.stopped.is_none())
    }

    /// Local edits the server has not acknowledged.
    pub fn unsaved(&self) -> usize {
        self.unsent + self.inflight.iter().map(|f| f.edits).sum::<usize>()
    }

    /// The peer the editor writes under.
    pub fn peer(&self) -> Option<u64> {
        self.peer
    }

    /// Whether the editor must be read-only now; `None` when live editing does
    /// not decide (no live document).
    pub fn read_only(&self, now: f64) -> Option<bool> {
        Some(match self.phase {
            Phase::Off => return None,
            Phase::Http => !self.http_can_edit,
            Phase::Stopped | Phase::Probing => true,
            Phase::Connecting | Phase::Open | Phase::Waiting => {
                !self.has_replica
                    || self.resetting
                    || !self.writable
                    || (self.phase != Phase::Open && self.grace_until.is_some_and(|g| now >= g))
            }
        })
    }

    pub fn status(&self, now: f64) -> Option<Status> {
        Some(match self.phase {
            Phase::Off | Phase::Http => return None,
            Phase::Stopped => Status::Stopped,
            Phase::Probing => Status::Connecting,
            _ if self.resetting => Status::Reloading,
            _ if !self.has_replica => Status::Connecting,
            Phase::Open if self.unsaved() == 0 => Status::Saved,
            Phase::Open => Status::Saving(self.unsaved()),
            Phase::Connecting | Phase::Waiting => Status::Reconnecting {
                unsaved: self.unsaved(),
                read_only: self.read_only(now) == Some(true),
            },
        })
    }

    /// The words the status bar shows for the connection, and whether they are a
    /// warning; `None` when there is no live document.
    pub fn status_text(&self, now: f64) -> Option<(String, bool)> {
        Some(match self.status(now)? {
            Status::Connecting => ("Connecting".to_owned(), false),
            Status::Saved => ("Saved".to_owned(), false),
            Status::Saving(_) => ("Saving".to_owned(), false),
            Status::Reconnecting { unsaved, read_only } => {
                let mut text = "Reconnecting".to_owned();
                if unsaved > 0 {
                    text.push_str(&format!(". {}", changes(unsaved)));
                }
                if read_only {
                    text.push_str(" (read-only until reconnected)");
                }
                (text, true)
            }
            Status::Reloading => ("Reloading from the server".to_owned(), true),
            Status::Stopped => ("Not connected".to_owned(), true),
        })
    }

    /// Starts live editing of a document the editor has just opened from its
    /// `.drawio` text: first asks whether the server has the sync route.
    /// `can_edit` is the role from opening, used if it has not.
    pub fn start(&mut self, target: Target, can_edit: bool) {
        self.stop();
        let path = target.sync_path();
        self.target = Some(target);
        self.http_can_edit = can_edit;
        self.phase = Phase::Probing;
        self.send(Pending::Probe, Request::new(Method::Get, path));
    }

    /// Ends live editing (another document was opened).
    pub fn stop(&mut self) {
        if self.socket_open || self.phase == Phase::Connecting {
            self.sockets.push(SocketOp::Close {
                serial: self.serial,
                code: close::NORMAL,
            });
        }
        let seed = self.rng;
        let serial = self.serial;
        let epoch = self.epoch + 1;
        let csrf = self.csrf.take();
        let sockets = std::mem::take(&mut self.sockets);
        *self = Self::with_seed(seed);
        self.serial = serial;
        self.epoch = epoch;
        self.csrf = csrf;
        self.sockets = sockets;
    }

    /// Ctrl+S. Returns false when the document is not live (the caller saves
    /// with `PUT` or a download).
    pub fn save(&mut self) -> bool {
        match self.phase {
            Phase::Off | Phase::Http => false,
            Phase::Stopped => {
                let why = self
                    .stopped
                    .clone()
                    .unwrap_or_else(|| "Live editing has stopped.".into());
                self.notice = Some((why, true));
                true
            }
            Phase::Open if self.unsaved() == 0 && !self.resetting => {
                self.notice = Some(("Saved.".into(), false));
                true
            }
            Phase::Open => {
                self.save_waiting = true;
                true
            }
            Phase::Probing => {
                self.notice = Some(("Connecting to the server.".into(), false));
                true
            }
            Phase::Connecting | Phase::Waiting => {
                self.save_waiting = true;
                self.notice = Some((
                    "Not connected. Your changes will be saved when the connection returns.".into(),
                    false,
                ));
                true
            }
        }
    }

    /// Timers and outgoing updates; call once per frame and after input.
    pub fn tick(&mut self, editor: &mut Editor, now: f64) {
        if !self.is_live() {
            if self.phase == Phase::Http {
                // Nothing sends them; keep the replica's buffer from growing.
                editor.take_local_updates();
            }
            return;
        }
        self.drain(editor);
        if self.phase == Phase::Waiting && self.retry_at.is_some_and(|t| now >= t) {
            self.connect(now);
        }
        if self.socket_open {
            let quiet = now - self.last_received;
            if quiet >= LOST_MS {
                self.sockets.push(SocketOp::Close {
                    serial: self.serial,
                    code: close::TIMEOUT,
                });
                self.lost(now, 0.0);
            } else if quiet >= PING_MS && !self.ping_sent {
                self.ping_sent = true;
                self.ping_id += 1;
                let text = protocol::ping(self.ping_id);
                self.text(text);
            }
        }
        self.send_presence(now);
    }

    /// Local updates: sent at once when open, counted while not.
    fn drain(&mut self, editor: &mut Editor) {
        let updates = editor.take_local_updates();
        if updates.is_empty() {
            return;
        }
        if !self.has_replica || self.resetting {
            // Made on a replica that is about to be replaced; the editor was
            // read-only, so these are none of the person's edits.
            return;
        }
        if self.phase == Phase::Open && self.writable {
            for update in updates {
                self.send_update(&update, 1, false);
            }
        } else {
            self.unsent += updates.len();
        }
    }

    fn send_update(&mut self, update: &[u8], edits: usize, resend: bool) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.inflight.push_back(Frame { seq, edits, resend });
        self.sockets.push(SocketOp::Binary {
            serial: self.serial,
            bytes: protocol::update_frame(seq, update),
        });
    }

    fn text(&mut self, text: String) {
        self.sockets.push(SocketOp::Text {
            serial: self.serial,
            text,
        });
    }

    fn connect(&mut self, now: f64) {
        let Some(target) = &self.target else { return };
        let path = target.sync_path();
        self.serial += 1;
        self.socket_open = false;
        self.awaiting_sync = false;
        self.next_seq = 1;
        self.retry_at = None;
        self.ping_sent = false;
        self.last_received = now;
        self.phase = Phase::Connecting;
        self.sockets.push(SocketOp::Open {
            serial: self.serial,
            path,
        });
    }

    /// The host's socket opened: say hello.
    pub fn socket_opened(&mut self, editor: &Editor, serial: u64, now: f64) {
        if serial != self.serial || self.phase != Phase::Connecting {
            return;
        }
        self.socket_open = true;
        self.last_received = now;
        let fresh = !self.has_replica || self.resetting;
        let vv = if fresh {
            None
        } else {
            editor.replica_version()
        };
        let peer = if fresh || vv.is_none() {
            None
        } else {
            self.peer
        };
        let vv = if peer.is_none() { None } else { vv };
        let client = format!("diagrove-editor/{}", env!("CARGO_PKG_VERSION"));
        self.text(protocol::hello(vv.as_deref(), peer, &client));
    }

    pub fn socket_text(&mut self, editor: &mut Editor, serial: u64, text: &str, now: f64) {
        if serial != self.serial || !self.socket_open {
            return;
        }
        self.last_received = now;
        self.ping_sent = false;
        let Some(message) = protocol::read_server_text(text) else {
            return;
        };
        match message {
            ServerMessage::Welcome {
                protocol,
                schema,
                peer,
                role,
                readonly,
                readonly_reason,
                vv,
                me,
                participants,
                limits,
                ..
            } => self.welcome(
                editor,
                protocol,
                schema,
                peer,
                &role,
                readonly,
                readonly_reason,
                &vv,
                me,
                participants,
                limits,
                now,
            ),
            ServerMessage::Ack { seq, .. } => self.answered(seq),
            ServerMessage::Nack { seq, vv, .. } => self.nacked(editor, seq, &vv),
            ServerMessage::Reject { code, message, .. } => {
                // The refused frame stays counted: its edits are discarded too.
                let words = if message.trim().is_empty() {
                    code
                } else {
                    message.trim().to_owned()
                };
                self.rejected = Some(words);
                // Read-only at once: the close 4409 follows.
                self.resetting = true;
            }
            ServerMessage::Role {
                role,
                readonly,
                readonly_reason,
            } => self.role_changed(&role, readonly, readonly_reason),
            ServerMessage::Pong { .. } | ServerMessage::Unknown => {}
            ServerMessage::Presence { session, presence } => {
                if let Some(p) = self.participants.iter_mut().find(|p| p.session == session) {
                    p.presence = presence;
                }
            }
            ServerMessage::Join { participant } => {
                let mine = self
                    .me
                    .as_ref()
                    .is_some_and(|m| m.session == participant.session);
                if !mine {
                    self.participants
                        .retain(|p| p.session != participant.session);
                    self.participants.push(participant);
                }
            }
            ServerMessage::Leave { session } => {
                self.participants.retain(|p| p.session != session);
                if self.following.as_deref() == Some(session.as_str()) {
                    self.following = None;
                    self.followed_shown = None;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn welcome(
        &mut self,
        editor: &mut Editor,
        protocol_number: u32,
        schema: i64,
        peer: Option<String>,
        role: &str,
        readonly: bool,
        readonly_reason: Option<String>,
        vv: &str,
        me: Option<Participant>,
        participants: Vec<Participant>,
        limits: Option<protocol::Limits>,
        _now: f64,
    ) {
        if protocol_number != protocol::PROTOCOL || schema != protocol::SCHEMA {
            self.halt(
                editor,
                "This document needs a newer version of the editor. Reload the page.",
            );
            return;
        }
        let peer = peer.and_then(|p| p.trim().parse::<u64>().ok());
        let keeping = self.has_replica && !self.resetting;
        if keeping && peer.is_some() && peer != self.peer {
            // 08 closes 4409 for a refused peer; a new one here means the same:
            // start again from the server's state.
            self.sockets.push(SocketOp::Close {
                serial: self.serial,
                code: close::NORMAL,
            });
            self.reset(editor);
            return;
        }
        self.peer = peer;
        self.role = Role::parse(role);
        self.writable = !readonly && peer.is_some();
        self.readonly_reason = readonly_reason;
        if let Some(reason) = self.readonly_reason.as_deref() {
            if matches!(reason, "quota_exceeded" | "too_large") {
                self.notice = Some((readonly_words(reason), true));
            }
        }
        self.welcome_vv = protocol::decode_b64(vv);
        self.awaiting_sync = true;
        self.participants = participants;
        if let Some(me) = &me {
            self.participants.retain(|p| p.session != me.session);
        }
        self.me = me;
        self.sent = LocalPresence::default();
        self.sent_following = None;
        if let Some(grace) = limits.and_then(|l| l.grace_seconds) {
            if grace.is_finite() && grace >= 0.0 {
                self.grace_ms = grace * 1000.0;
            }
        }
    }

    pub fn socket_binary(&mut self, editor: &mut Editor, serial: u64, frame: &[u8], now: f64) {
        if serial != self.serial || !self.socket_open {
            return;
        }
        self.last_received = now;
        self.ping_sent = false;
        match protocol::read_server_binary(frame) {
            Some(ServerBinary::Sync(bytes)) if self.awaiting_sync => self.caught_up(editor, bytes),
            Some(ServerBinary::Update { bytes, .. }) if self.phase == Phase::Open => {
                if let Err(e) = editor.import_remote(bytes) {
                    self.notice = Some((
                        format!("An update from the server could not be read: {e}"),
                        true,
                    ));
                }
            }
            _ => {}
        }
    }

    /// The catch-up after `welcome`.
    fn caught_up(&mut self, editor: &mut Editor, bytes: &[u8]) {
        self.awaiting_sync = false;
        if !self.has_replica || self.resetting {
            // A fresh replica from the server's snapshot.
            let peer = self.peer.unwrap_or_else(|| self.anonymous_peer());
            let name = editor.document_name().unwrap_or("Untitled").to_owned();
            if let Err(e) = editor.load_live(name, bytes, peer) {
                self.halt(
                    editor,
                    &format!(
                        "The document could not be loaded from the server ({e}). Reload the page."
                    ),
                );
                return;
            }
            editor.take_local_updates();
            self.has_replica = true;
            self.unsent = 0;
            if self.resetting {
                self.resetting = false;
                self.report_reset();
            }
        } else {
            if let Err(e) = editor.import_remote(bytes) {
                self.notice = Some((
                    format!("An update from the server could not be read: {e}"),
                    true,
                ));
            }
            // Edits the server lacks: everything made since the last ack.
            let carried = self.unsent;
            self.unsent = 0;
            let server = self.welcome_vv.clone().unwrap_or_default();
            if self.writable && lacks(editor.replica_version().as_deref(), &server) {
                if let Some(update) = editor.updates_since(&server) {
                    self.send_update(&update, carried.max(1), true);
                }
            } else if !self.writable && carried > 0 {
                self.notice = Some((
                    format!(
                        "You can no longer edit this document; {} not saved.",
                        changes(carried)
                    ),
                    true,
                ));
            }
        }
        self.welcome_vv = None;
        self.phase = Phase::Open;
        self.attempt = 0;
        self.grace_until = None;
        self.check_saved();
    }

    fn anonymous_peer(&mut self) -> u64 {
        // Never writes: any value other than 0 and u64::MAX will do.
        (self.next_random() >> 1).max(1)
    }

    fn report_reset(&mut self) {
        let discarded = match std::mem::take(&mut self.reset_lost) {
            0 => String::new(),
            1 => " 1 unsaved change was discarded.".to_owned(),
            n => format!(" {n} unsaved changes were discarded."),
        };
        let text = match self.rejected.take() {
            Some(why) => format!(
                "The server refused an edit ({why}). The document was reloaded from the \
                 server.{discarded}"
            ),
            None => format!("The document was reloaded from the server.{discarded}"),
        };
        self.notice = Some((text, true));
    }

    fn answered(&mut self, seq: u32) {
        self.inflight.retain(|f| f.seq != seq);
        self.check_saved();
    }

    fn check_saved(&mut self) {
        if self.save_waiting && self.phase == Phase::Open && self.unsaved() == 0 {
            self.save_waiting = false;
            self.notice = Some(("Saved.".into(), false));
        }
    }

    fn nacked(&mut self, editor: &mut Editor, seq: u32, vv: &str) {
        let Some(at) = self.inflight.iter().position(|f| f.seq == seq) else {
            return;
        };
        let frame = self.inflight.remove(at).unwrap_or(Frame {
            seq,
            edits: 0,
            resend: false,
        });
        // A resend sent after this frame covers it.
        if let Some(later) = self.inflight.iter_mut().find(|f| f.resend && f.seq > seq) {
            later.edits += frame.edits;
            return;
        }
        let server = protocol::decode_b64(vv).unwrap_or_default();
        if lacks(editor.replica_version().as_deref(), &server) {
            if let Some(update) = editor.updates_since(&server) {
                self.send_update(&update, frame.edits, true);
                return;
            }
        }
        self.check_saved();
    }

    fn role_changed(&mut self, role: &str, readonly: bool, reason: Option<String>) {
        let was = self.writable;
        self.role = Role::parse(role);
        self.writable = !readonly && self.peer.is_some();
        self.readonly_reason = reason;
        if was && !self.writable {
            let why = self.readonly_reason.as_deref().unwrap_or("role");
            self.notice = Some((readonly_words(why), true));
        } else if !was && self.writable {
            self.notice = Some(("You can edit this document again.".into(), false));
        }
    }

    pub fn socket_closed(&mut self, editor: &mut Editor, serial: u64, code: u16, now: f64) {
        if serial != self.serial || !matches!(self.phase, Phase::Connecting | Phase::Open) {
            return;
        }
        let opened = self.socket_open;
        self.socket_open = false;
        if !opened {
            // A refused upgrade: the browser cannot read why; ask the server.
            self.phase = Phase::Waiting;
            self.retry_at = None;
            self.start_grace(now);
            let path = self
                .target
                .as_ref()
                .map(Target::reason_path)
                .unwrap_or_default();
            self.send(Pending::Reason, Request::new(Method::Get, path));
            return;
        }
        match code {
            close::RESET => self.reset(editor),
            close::INVALID | close::PROTOCOL => self.halt(
                editor,
                "The connection to the server failed. Reload the page.",
            ),
            close::UNAUTHENTICATED => {
                self.sign_in = true;
                self.halt(editor, "Your session ended. Sign in again to keep editing.");
            }
            close::DISABLED => self.halt(editor, "This account is disabled."),
            close::NOT_FOUND => self.halt(editor, &self.access_lost_words()),
            close::TOO_LARGE => self.halt(editor, "A change was too large for the server."),
            close::RATE_LIMITED | close::BUSY => self.lost(now, SLOW_MS),
            _ => self.lost(now, 0.0),
        }
    }

    fn access_lost_words(&self) -> String {
        match self.target {
            Some(Target::Link(_)) => {
                "This link no longer works: it may have expired or been revoked.".into()
            }
            _ => "Your access to this document was removed.".into(),
        }
    }

    fn start_grace(&mut self, now: f64) {
        if self.has_replica && self.grace_until.is_none() {
            self.grace_until = Some(now + self.grace_ms);
        }
    }

    /// The socket is gone for a reason that reconnects.
    fn lost(&mut self, now: f64, least_ms: f64) {
        self.socket_open = false;
        self.awaiting_sync = false;
        self.serial += 1; // events of the old socket are ignored from now on
        let carried: usize = self.inflight.drain(..).map(|f| f.edits).sum();
        self.unsent += carried;
        self.phase = Phase::Waiting;
        self.start_grace(now);
        self.schedule(now, least_ms);
    }

    fn schedule(&mut self, now: f64, least_ms: f64) {
        let base = BACKOFF_S[self.attempt.min(BACKOFF_S.len() - 1)] * 1000.0;
        let varied = base * (0.8 + 0.4 * self.unit());
        self.attempt += 1;
        self.retry_at = Some(now + varied.max(least_ms));
    }

    fn unit(&mut self) -> f64 {
        (self.next_random() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn next_random(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// 4409: discard the replica and its undo history and start again from the
    /// server's state. Unsent changes are not replayed (A15).
    fn reset(&mut self, editor: &mut Editor) {
        let _ = editor;
        self.reset_lost += self.unsaved();
        self.inflight.clear();
        self.unsent = 0;
        self.peer = None;
        self.resetting = true;
        self.socket_open = false;
        self.awaiting_sync = false;
        self.serial += 1;
        self.attempt = 0;
        self.grace_until = None;
        self.phase = Phase::Waiting;
        // At once (08, "Close codes").
        self.retry_at = Some(f64::NEG_INFINITY);
    }

    /// A close that does not reconnect: read-only, with the reason.
    fn halt(&mut self, editor: &mut Editor, why: &str) {
        let _ = editor;
        if self.socket_open {
            self.sockets.push(SocketOp::Close {
                serial: self.serial,
                code: close::NORMAL,
            });
        }
        self.socket_open = false;
        self.serial += 1;
        self.phase = Phase::Stopped;
        self.retry_at = None;
        let unsaved = self.unsaved();
        let text = if unsaved == 1 {
            format!("{why} 1 change could not be saved.")
        } else if unsaved > 1 {
            format!("{why} {unsaved} changes could not be saved.")
        } else {
            why.to_owned()
        };
        self.stopped = Some(text.clone());
        self.notice = Some((text, true));
        self.save_waiting = false;
    }

    // ---- HTTP --------------------------------------------------------------

    fn send(&mut self, what: Pending, mut request: Request) {
        if request.method != Method::Get {
            if let Some(csrf) = &self.csrf {
                request = request.header("X-Diagrove-CSRF", csrf.clone());
            }
        }
        let id = self.next_http;
        self.next_http += 1;
        self.pending.insert(id, (self.epoch, what));
        self.outbox.push((id, request));
    }

    pub fn receive(&mut self, editor: &mut Editor, id: u64, response: Response, now: f64) {
        let Some((epoch, what)) = self.pending.remove(&id) else {
            return;
        };
        if epoch != self.epoch {
            return;
        }
        match what {
            Pending::Probe => {
                if self.phase != Phase::Probing {
                    return;
                }
                let route =
                    response.status == 400 && matches!(Problem::of(&response), Problem::Invalid(_));
                if route {
                    self.connect(now);
                } else {
                    self.phase = Phase::Http;
                }
            }
            Pending::Reason => self.reason(editor, &response, now),
            Pending::List { append } => {
                self.history.loading = false;
                if !response.ok() {
                    self.notice = Some((Problem::of(&response).words(), true));
                    return;
                }
                let list: Vec<Version> = response.parse().unwrap_or_default();
                self.history.more = list.len() >= HISTORY_PAGE;
                if append {
                    self.history.versions.extend(list);
                } else {
                    self.history.versions = list;
                }
            }
            Pending::Name | Pending::Rename => {
                if !response.ok() {
                    self.notice = Some((Problem::of(&response).words(), true));
                    return;
                }
                self.history.name.clear();
                self.history.rename = None;
                self.load_history(false);
            }
            Pending::Restore { from } => {
                if !response.ok() {
                    self.notice = Some((Problem::of(&response).words(), true));
                    return;
                }
                let version = response
                    .parse::<serde_json::Value>()
                    .and_then(|v| v.get("version").and_then(serde_json::Value::as_u64));
                self.notice = Some((
                    match version {
                        Some(v) => format!("Restored version {from} as version {v}."),
                        None => format!("Restored version {from}."),
                    },
                    false,
                ));
                self.load_history(false);
            }
        }
    }

    /// Why an upgrade was refused, from the meta route.
    fn reason(&mut self, editor: &mut Editor, response: &Response, now: f64) {
        if self.phase != Phase::Waiting {
            return;
        }
        if response.ok() {
            self.schedule(now, 0.0);
            return;
        }
        match Problem::of(response) {
            Problem::Unauthenticated => {
                self.sign_in = true;
                self.halt(editor, "Your session ended. Sign in again to keep editing.");
            }
            Problem::Disabled => self.halt(editor, "This account is disabled."),
            Problem::NotFound | Problem::Forbidden => {
                let words = self.access_lost_words();
                self.halt(editor, &words);
            }
            Problem::RateLimited { retry_after } => {
                let wait = retry_after.map_or(0.0, |s| s as f64 * 1000.0);
                self.schedule(now, wait.max(SLOW_MS));
            }
            Problem::Other { status: 503, .. } => {
                let wait = response
                    .header("Retry-After")
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .map_or(0.0, |s| s * 1000.0);
                self.schedule(now, wait.max(SLOW_MS));
            }
            _ => self.schedule(now, 0.0),
        }
    }

    // ---- version history ---------------------------------------------------

    /// History is for editors and owners of a live server document (A13).
    pub fn history_available(&self) -> bool {
        self.is_live()
            && self.phase != Phase::Stopped
            && self
                .target
                .as_ref()
                .is_some_and(|t| t.document_id().is_some())
            && self.role.can_edit()
    }

    pub fn open_history(&mut self) {
        if !self.history_available() {
            return;
        }
        self.history.open = true;
        self.load_history(false);
    }

    pub fn load_history(&mut self, older: bool) {
        let Some(id) = self
            .target
            .as_ref()
            .and_then(Target::document_id)
            .map(str::to_owned)
        else {
            return;
        };
        let mut url = format!(
            "/api/documents/{}/versions?limit={HISTORY_PAGE}",
            segment(&id)
        );
        if older {
            match self.history.versions.last() {
                Some(last) => url.push_str(&format!("&before={}", last.version)),
                None => return,
            }
        }
        self.history.loading = true;
        self.send(
            Pending::List { append: older },
            Request::new(Method::Get, url),
        );
    }

    /// Seals live edits if needed and names the latest version.
    pub fn name_version(&mut self, name: &str) {
        let name = name.trim();
        let Some(id) = self
            .target
            .as_ref()
            .and_then(Target::document_id)
            .map(str::to_owned)
        else {
            return;
        };
        if name.is_empty() {
            return;
        }
        self.send(
            Pending::Name,
            Request::new(
                Method::Post,
                format!("/api/documents/{}/versions", segment(&id)),
            )
            .json(serde_json::json!({ "name": name })),
        );
    }

    /// Renames a version, or removes its name with `None`.
    pub fn rename_version(&mut self, version: u64, name: Option<&str>) {
        let Some(id) = self
            .target
            .as_ref()
            .and_then(Target::document_id)
            .map(str::to_owned)
        else {
            return;
        };
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        self.send(
            Pending::Rename,
            Request::new(
                Method::Patch,
                format!("/api/documents/{}/versions/{version}", segment(&id)),
            )
            .json(serde_json::json!({ "name": name })),
        );
    }

    pub fn restore_version(&mut self, version: u64) {
        let Some(id) = self
            .target
            .as_ref()
            .and_then(Target::document_id)
            .map(str::to_owned)
        else {
            return;
        };
        self.history.confirm_restore = None;
        self.send(
            Pending::Restore { from: version },
            Request::new(
                Method::Post,
                format!("/api/documents/{}/versions/{version}/restore", segment(&id)),
            ),
        );
    }

    // ---- presence ----------------------------------------------------------

    /// What the editor shows now; sent at most 10 times a second when it changes.
    pub fn set_presence(&mut self, presence: LocalPresence) {
        self.wanted = presence;
    }

    /// Follows a participant, or stops following them.
    pub fn follow(&mut self, session: Option<String>) {
        self.following = session;
        self.followed_shown = None;
    }

    /// The person moved the view: follow mode ends.
    pub fn stop_following(&mut self) {
        if self.following.is_some() {
            self.follow(None);
        }
    }

    pub fn followed(&self) -> Option<&Participant> {
        let session = self.following.as_deref()?;
        self.participants.iter().find(|p| p.session == session)
    }

    fn send_presence(&mut self, now: f64) {
        if self.phase != Phase::Open || self.me.is_none() || now - self.presence_at < PRESENCE_MS {
            return;
        }
        let wanted = self.wanted.clone();
        let mut fields: Vec<(&str, serde_json::Value)> = Vec::new();
        let page = wanted.page.clone().unwrap_or_default();
        if wanted.cursor != self.sent.cursor
            || (wanted.cursor.is_some() && wanted.page != self.sent.page)
        {
            fields.push((
                "cursor",
                wanted.cursor.map_or(
                    serde_json::Value::Null,
                    |(x, y)| serde_json::json!({ "page": page, "x": finite(x), "y": finite(y) }),
                ),
            ));
        }
        if wanted.selection != self.sent.selection || wanted.page != self.sent.page {
            let ids: Vec<&String> = wanted.selection.iter().take(1000).collect();
            fields.push((
                "selection",
                if ids.is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::json!({ "page": page, "ids": ids })
                },
            ));
        }
        if wanted.viewport != self.sent.viewport || wanted.page != self.sent.page {
            fields.push((
                "viewport",
                wanted
                    .viewport
                    .map_or(serde_json::Value::Null, |[x, y, w, h]| {
                        serde_json::json!({ "page": page, "x": finite(x), "y": finite(y),
                                        "width": finite(w), "height": finite(h) })
                    }),
            ));
        }
        if self.following != self.sent_following {
            fields.push((
                "following",
                self.following
                    .clone()
                    .map_or(serde_json::Value::Null, serde_json::Value::String),
            ));
        }
        if fields.is_empty() {
            return;
        }
        let text = protocol::presence(&fields);
        self.text(text);
        self.sent = wanted;
        self.sent_following = self.following.clone();
        self.presence_at = now;
    }
}

/// Versions asked for per page of the history list.
pub const HISTORY_PAGE: usize = 50;

fn finite(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// "1 change not saved", "3 changes not saved".
pub fn changes(n: usize) -> String {
    if n == 1 {
        "1 change not saved".into()
    } else {
        format!("{n} changes not saved")
    }
}

fn readonly_words(reason: &str) -> String {
    match reason {
        "quota_exceeded" => "The owner's storage is full: the document is read-only until \
                             space is freed."
            .into(),
        "too_large" => "The document is too large to change: it is read-only until a \
                        restore or a save makes it smaller."
            .into(),
        "token" => "This access only reads the document.".into(),
        _ => "You can now only view this document.".into(),
    }
}

/// True when the replica at `local` has changes a replica at `server` lacks.
/// Unreadable vectors count as lacking, so the resend is tried.
pub fn lacks(local: Option<&[u8]>, server: &[u8]) -> bool {
    let (Some(local), Ok(server)) = (local, loro::VersionVector::decode(server)) else {
        return true;
    };
    let Ok(local) = loro::VersionVector::decode(local) else {
        return true;
    };
    local
        .iter()
        .any(|(peer, counter)| server.get(peer).copied().unwrap_or(0) < *counter)
}

#[cfg(test)]
use crate as app;
#[cfg(test)]
mod standin;
#[cfg(test)]
mod tests;
