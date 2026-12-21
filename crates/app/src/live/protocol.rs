//! The frames and messages of 08 "Sync protocol contract" and "Presence", as the
//! editor sends and reads them. No network here.

use base64::Engine;
use serde::{Deserialize, Serialize};

/// The WebSocket subprotocol.
pub const SUBPROTOCOL: &str = "diagrove-sync.1";
/// The `protocol` number of `hello`.
pub const PROTOCOL: u32 = 1;
/// The schema this editor reads (`welcome.schema`).
pub const SCHEMA: i64 = 1;

pub const TAG_UPDATE: u8 = 0x01;
pub const TAG_SYNC: u8 = 0x02;

/// A version vector or other bytes as standard base64 with padding.
pub fn encode_b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode_b64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/// A client update frame: `01`, `seq` u32 big-endian, the update bytes.
pub fn update_frame(seq: u32, update: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(5 + update.len());
    frame.push(TAG_UPDATE);
    frame.extend_from_slice(&seq.to_be_bytes());
    frame.extend_from_slice(update);
    frame
}

/// A binary frame from the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerBinary<'a> {
    /// Another participant's accepted update, with its place in the log.
    Update { log_seq: u64, bytes: &'a [u8] },
    /// The catch-up after `welcome`.
    Sync(&'a [u8]),
}

/// Reads a binary frame from the server; `None` for an unknown tag or a frame
/// shorter than its header.
pub fn read_server_binary(frame: &[u8]) -> Option<ServerBinary<'_>> {
    match *frame.first()? {
        TAG_UPDATE if frame.len() >= 9 => {
            let mut n = [0u8; 8];
            n.copy_from_slice(&frame[1..9]);
            Some(ServerBinary::Update {
                log_seq: u64::from_be_bytes(n),
                bytes: &frame[9..],
            })
        }
        TAG_SYNC => Some(ServerBinary::Sync(&frame[1..])),
        _ => None,
    }
}

/// Reads a client update frame (for the stand-in server in the tests).
pub fn read_client_update(frame: &[u8]) -> Option<(u32, &[u8])> {
    if frame.len() < 5 || frame[0] != TAG_UPDATE {
        return None;
    }
    let mut n = [0u8; 4];
    n.copy_from_slice(&frame[1..5]);
    Some((u32::from_be_bytes(n), &frame[5..]))
}

/// A server update frame (for the stand-in server in the tests).
pub fn server_update_frame(log_seq: u64, update: &[u8]) -> Vec<u8> {
    let mut frame = vec![TAG_UPDATE];
    frame.extend_from_slice(&log_seq.to_be_bytes());
    frame.extend_from_slice(update);
    frame
}

/// A server sync frame (for the stand-in server in the tests).
pub fn server_sync_frame(bytes: &[u8]) -> Vec<u8> {
    let mut frame = vec![TAG_SYNC];
    frame.extend_from_slice(bytes);
    frame
}

/// A peer id travels as a decimal string.
pub fn peer_text(peer: u64) -> String {
    peer.to_string()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Cursor {
    pub page: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Selection {
    pub page: String,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Area {
    pub page: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A participant's presence (08, "Presence"). Absent fields are unknown.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Presence {
    #[serde(default)]
    pub cursor: Option<Cursor>,
    #[serde(default)]
    pub selection: Option<Selection>,
    #[serde(default)]
    pub viewport: Option<Area>,
    #[serde(default)]
    pub following: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Participant {
    pub session: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub user: Named,
    #[serde(default)]
    pub token: Option<Named>,
    #[serde(default)]
    pub colour: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub presence: Option<Presence>,
}

impl Participant {
    pub fn is_agent(&self) -> bool {
        self.kind == "agent"
    }

    /// One or two letters for the participant's badge.
    pub fn initials(&self) -> String {
        let mut letters: String = self
            .user
            .name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect();
        if letters.is_empty() {
            letters = "?".into();
        }
        letters.to_uppercase()
    }

    /// The badge's colour from `#rrggbb`; grey if the server sent something else.
    pub fn rgb(&self) -> [u8; 3] {
        let hex = self.colour.trim_start_matches('#');
        let byte =
            |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128);
        if hex.len() == 6 {
            [byte(0), byte(2), byte(4)]
        } else {
            [128, 128, 128]
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Limits {
    #[serde(default)]
    pub update_bytes: Option<u64>,
    #[serde(default)]
    pub grace_seconds: Option<f64>,
}

/// What the server sends in text frames. Unknown types are ignored, so later
/// servers can add messages.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ServerMessage {
    Welcome {
        protocol: u32,
        #[serde(default)]
        schema: i64,
        #[serde(default)]
        peer: Option<String>,
        role: String,
        #[serde(default)]
        readonly: bool,
        #[serde(default)]
        readonly_reason: Option<String>,
        #[serde(default)]
        version: Option<serde_json::Value>,
        #[serde(default)]
        vv: String,
        #[serde(default)]
        me: Option<Participant>,
        #[serde(default)]
        participants: Vec<Participant>,
        #[serde(default)]
        limits: Option<Limits>,
    },
    Ack {
        seq: u32,
        #[serde(default)]
        log_seq: Option<u64>,
    },
    Nack {
        seq: u32,
        code: String,
        #[serde(default)]
        vv: String,
    },
    Reject {
        seq: u32,
        code: String,
        #[serde(default)]
        message: String,
    },
    Role {
        role: String,
        #[serde(default)]
        readonly: bool,
        #[serde(default)]
        readonly_reason: Option<String>,
    },
    Pong {
        #[serde(default)]
        id: Option<serde_json::Value>,
    },
    Presence {
        session: String,
        #[serde(default)]
        presence: Option<Presence>,
    },
    Join {
        participant: Participant,
    },
    Leave {
        session: String,
    },
    #[serde(other)]
    Unknown,
}

pub fn read_server_text(text: &str) -> Option<ServerMessage> {
    serde_json::from_str(text).ok()
}

pub fn hello(vv: Option<&[u8]>, peer: Option<u64>, client: &str) -> String {
    serde_json::json!({
        "type": "hello",
        "protocol": PROTOCOL,
        "vv": vv.map(encode_b64),
        "peer": peer.map(peer_text),
        "client": client,
    })
    .to_string()
}

pub fn ping(id: u64) -> String {
    serde_json::json!({ "type": "ping", "id": id }).to_string()
}

/// A `presence` message with the fields that changed; `None` leaves a field out,
/// `Some(Value::Null)` clears it.
pub fn presence(fields: &[(&str, serde_json::Value)]) -> String {
    let mut object = serde_json::Map::new();
    object.insert("type".into(), "presence".into());
    for (k, v) in fields {
        object.insert((*k).into(), v.clone());
    }
    serde_json::Value::Object(object).to_string()
}

/// Close codes of 08 "Close codes".
pub mod close {
    pub const NORMAL: u16 = 1000;
    pub const GOING_AWAY: u16 = 1001;
    pub const ABNORMAL: u16 = 1006;
    pub const INVALID: u16 = 4400;
    pub const UNAUTHENTICATED: u16 = 4401;
    pub const DISABLED: u16 = 4403;
    pub const NOT_FOUND: u16 = 4404;
    pub const TIMEOUT: u16 = 4408;
    pub const RESET: u16 = 4409;
    pub const TOO_LARGE: u16 = 4413;
    pub const PROTOCOL: u16 = 4426;
    pub const RATE_LIMITED: u16 = 4429;
    pub const BUSY: u16 = 4503;
}

/// A version in the history list (08, fifth amendment).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Version {
    pub version: u64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub restored_from: Option<u64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub authors: Vec<Author>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Author {
    #[serde(default)]
    pub user: Option<Named>,
    #[serde(default)]
    pub token: Option<Named>,
    #[serde(default)]
    pub agent: bool,
}

impl Author {
    pub fn words(&self) -> String {
        let user = self
            .user
            .as_ref()
            .map_or_else(|| "deleted account".to_owned(), |u| u.name.clone());
        match (&self.token, self.agent) {
            (Some(token), true) => format!("{} (agent: {})", user, token.name),
            (Some(token), false) => format!("{} (token: {})", user, token.name),
            _ => user,
        }
    }
}

impl Version {
    pub fn kind_words(&self) -> String {
        match (self.kind.as_str(), self.restored_from) {
            ("create", _) => "Created".into(),
            ("save", _) => "Saved".into(),
            ("restore", Some(from)) => format!("Restored from {from}"),
            ("restore", None) => "Restored".into(),
            ("auto", _) => "Automatic".into(),
            (other, _) => other.to_owned(),
        }
    }
}
