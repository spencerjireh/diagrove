//! RFC 6455 framing over `std::net`, both ends: the server side for the scripted
//! server, the client side for its tests.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use base64::Engine as _;
use sha1::{Digest, Sha1};

pub const TEXT: u8 = 0x1;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const PING: u8 = 0x9;
pub const PONG: u8 = 0xA;

/// Largest message read: a 4 MiB update with its header, and some slack so a
/// frame just over the limit is still read and can be refused as such.
pub const MAX_MESSAGE: usize = 4 * 1024 * 1024 + 64 * 1024;

/// The `Sec-WebSocket-Accept` value for a key.
pub fn accept_key(key: &str) -> String {
    let mut sha = Sha1::new();
    sha.update(key.trim().as_bytes());
    sha.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64::engine::general_purpose::STANDARD.encode(sha.finalize())
}

#[derive(Debug)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong,
    /// A close frame with its code (1005 when it had none).
    Close(u16),
    /// A message over [`MAX_MESSAGE`]; its bytes were skipped.
    TooLarge(usize),
}

fn read_header(stream: &mut impl Read) -> io::Result<(bool, u8, usize, Option<[u8; 4]>)> {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head)?;
    let fin = head[0] & 0x80 != 0;
    let opcode = head[0] & 0x0F;
    let masked = head[1] & 0x80 != 0;
    let mut len = (head[1] & 0x7F) as usize;
    if len == 126 {
        let mut b = [0u8; 2];
        stream.read_exact(&mut b)?;
        len = u16::from_be_bytes(b) as usize;
    } else if len == 127 {
        let mut b = [0u8; 8];
        stream.read_exact(&mut b)?;
        len = u64::from_be_bytes(b) as usize;
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        stream.read_exact(&mut m)?;
        Some(m)
    } else {
        None
    };
    Ok((fin, opcode, len, mask))
}

/// Reads one whole message, joining continuation frames.
pub fn read_message(stream: &mut impl Read) -> io::Result<Message> {
    let mut data = Vec::new();
    let mut first = None;
    let mut skipped = 0usize;
    loop {
        let (fin, opcode, len, mask) = read_header(stream)?;
        if opcode >= 0x8 {
            let mut payload = vec![0u8; len];
            stream.read_exact(&mut payload)?;
            unmask(&mut payload, mask);
            match opcode {
                CLOSE => {
                    let code = if payload.len() >= 2 {
                        u16::from_be_bytes([payload[0], payload[1]])
                    } else {
                        1005
                    };
                    return Ok(Message::Close(code));
                }
                PING => return Ok(Message::Ping(payload)),
                _ => return Ok(Message::Pong),
            }
        }
        if first.is_none() {
            first = Some(opcode);
        }
        if data.len() + len > MAX_MESSAGE || skipped > 0 {
            skipped += len;
            io::copy(&mut stream.take(len as u64), &mut io::sink())?;
        } else {
            let start = data.len();
            data.resize(start + len, 0);
            stream.read_exact(&mut data[start..])?;
            unmask(&mut data[start..], mask);
        }
        if fin {
            break;
        }
    }
    if skipped > 0 {
        return Ok(Message::TooLarge(data.len() + skipped));
    }
    Ok(match first {
        Some(TEXT) => Message::Text(String::from_utf8_lossy(&data).into_owned()),
        _ => Message::Binary(data),
    })
}

fn unmask(data: &mut [u8], mask: Option<[u8; 4]>) {
    if let Some(m) = mask {
        for (i, b) in data.iter_mut().enumerate() {
            *b ^= m[i % 4];
        }
    }
}

/// Writes one frame; a client (`masked`) masks it as RFC 6455 requires.
pub fn write_frame(
    stream: &mut TcpStream,
    opcode: u8,
    payload: &[u8],
    masked: bool,
) -> io::Result<()> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x80 | opcode);
    let bit = if masked { 0x80 } else { 0 };
    if payload.len() < 126 {
        out.push(bit | payload.len() as u8);
    } else if payload.len() <= u16::MAX as usize {
        out.push(bit | 126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(bit | 127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    if masked {
        let m = [0x5a, 0x17, 0xc3, 0x81];
        out.extend_from_slice(&m);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ m[i % 4]));
    } else {
        out.extend_from_slice(payload);
    }
    stream.write_all(&out)?;
    stream.flush()
}

/// A close frame with a code and its name as the reason.
pub fn close_payload(code: u16, reason: &str) -> Vec<u8> {
    let mut p = code.to_be_bytes().to_vec();
    p.extend_from_slice(reason.as_bytes());
    p
}
