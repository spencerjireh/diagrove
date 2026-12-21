//! The wire format of 08 "Frames": binary frames behind a one-byte tag and
//! JSON text frames, and the encodings of version vectors and peer ids.

use base64::Engine as _;
use serde_json::Value;

pub const SUBPROTOCOL: &str = "diagrove-sync.1";
pub const TAG_UPDATE: u8 = 0x01;
pub const TAG_SYNC: u8 = 0x02;

/// 08 "Limits (M3-11, A14)".
pub const MAX_BINARY: usize = 4 * 1024 * 1024;
pub const MAX_TEXT: usize = 64 * 1024;
pub const SOCKETS_PER_DOCUMENT: usize = 50;
pub const SOCKETS_PER_USER: usize = 20;
pub const MAX_ELEMENTS: usize = 50_000;
pub const MAX_LABEL: usize = 1024 * 1024;
pub const MAX_TEXT_FIELD: usize = 64 * 1024;
pub const MAX_SEALED: usize = 10 * 1024 * 1024;

/// 08 "Presence": the colours, indexed by the first byte of SHA-256 of the
/// user id (the token id for an agent) modulo 12.
pub const COLOURS: [&str; 12] = [
    "#d1495b", "#edae49", "#00798c", "#30638e", "#6a4c93", "#2a9d8f", "#e76f51", "#8ab17d",
    "#b5838d", "#3d5a80", "#9b5de5", "#f15bb5",
];

pub fn colour_for(id: &str) -> &'static str {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(id.as_bytes());
    COLOURS[(h[0] % 12) as usize]
}

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

/// A client update frame: `01`, `seq` u32, update bytes.
pub fn client_update(seq: u32, update: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + update.len());
    out.push(TAG_UPDATE);
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(update);
    out
}

/// A server update frame: `01`, `log_seq` u64, update bytes.
pub fn server_update(log_seq: u64, update: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(9 + update.len());
    out.push(TAG_UPDATE);
    out.extend_from_slice(&log_seq.to_be_bytes());
    out.extend_from_slice(update);
    out
}

pub fn sync_frame(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + bytes.len());
    out.push(TAG_SYNC);
    out.extend_from_slice(bytes);
    out
}

/// A binary frame from the server, as a client reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerBinary {
    Update {
        log_seq: u64,
        bytes: Vec<u8>,
    },
    Sync(Vec<u8>),
    /// Anything else: an unknown tag or a frame shorter than its header.
    Bad(Vec<u8>),
}

pub fn parse_server_binary(b: &[u8]) -> ServerBinary {
    match b.first() {
        Some(&TAG_UPDATE) if b.len() >= 9 => {
            let mut n = [0u8; 8];
            n.copy_from_slice(&b[1..9]);
            ServerBinary::Update {
                log_seq: u64::from_be_bytes(n),
                bytes: b[9..].to_vec(),
            }
        }
        Some(&TAG_SYNC) => ServerBinary::Sync(b[1..].to_vec()),
        _ => ServerBinary::Bad(b.to_vec()),
    }
}

/// A binary frame from a client, as the server reads it.
pub enum ClientBinary<'a> {
    Update { seq: u32, bytes: &'a [u8] },
    Bad,
}

pub fn parse_client_binary(b: &[u8]) -> ClientBinary<'_> {
    match b.first() {
        Some(&TAG_UPDATE) if b.len() >= 5 => {
            let mut n = [0u8; 4];
            n.copy_from_slice(&b[1..5]);
            ClientBinary::Update {
                seq: u32::from_be_bytes(n),
                bytes: &b[5..],
            }
        }
        _ => ClientBinary::Bad,
    }
}

pub fn hello(vv: Option<&[u8]>, peer: Option<u64>, client: &str) -> Value {
    serde_json::json!({
        "type": "hello",
        "protocol": 1,
        "vv": vv.map(b64),
        "peer": peer.map(|p| p.to_string()),
        "client": client,
    })
}

/// A peer id as 08 writes it: a decimal string.
pub fn parse_peer(v: &Value) -> Option<u64> {
    v.as_str().and_then(|s| s.parse::<u64>().ok())
}

pub fn ty(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

/// 08 "Close codes": the name of each code.
pub fn close_name(code: u16) -> Option<&'static str> {
    Some(match code {
        1000 => "normal",
        1001 => "going_away",
        4400 => "invalid",
        4401 => "unauthenticated",
        4403 => "disabled",
        4404 => "not_found",
        4408 => "timeout",
        4409 => "reset",
        4413 => "too_large",
        4426 => "protocol",
        4429 => "rate_limited",
        4503 => "busy",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let f = server_update(1240, b"abc");
        assert_eq!(
            parse_server_binary(&f),
            ServerBinary::Update {
                log_seq: 1240,
                bytes: b"abc".to_vec()
            }
        );
        let c = client_update(17, b"xy");
        match parse_client_binary(&c) {
            ClientBinary::Update { seq, bytes } => {
                assert_eq!(seq, 17);
                assert_eq!(bytes, b"xy");
            }
            ClientBinary::Bad => panic!("bad"),
        }
        assert!(matches!(parse_client_binary(&[1, 0, 0]), ClientBinary::Bad));
        assert_eq!(parse_server_binary(&[9]), ServerBinary::Bad(vec![9]));
    }

    #[test]
    fn colours_follow_the_rule() {
        // SHA-256("a") starts with 0xca = 202; 202 % 12 = 10.
        assert_eq!(colour_for("a"), COLOURS[10]);
    }
}
