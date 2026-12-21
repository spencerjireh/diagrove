//! A WebSocket client for the judge: one blocking socket read with a deadline,
//! so a client is driven from one thread. Upgrades can be made with any
//! combination of headers, so the checks before the upgrade can be probed.

use std::io::{self, ErrorKind};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use std::io::{Read, Write};

use tungstenite::handshake::client::generate_key;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::Role;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{Message, WebSocket};

/// How to make an upgrade request.
#[derive(Clone, Debug)]
pub struct Dial {
    /// Host and port written in the request (the server's public address).
    pub host: String,
    pub port: u16,
    /// Where to connect, when not to `host:port` (a fault proxy).
    pub via: Option<SocketAddr>,
    pub target: String,
    pub cookie: Option<String>,
    pub bearer: Option<String>,
    pub origin: Option<String>,
    /// Offered in `Sec-WebSocket-Protocol`; empty offers none.
    pub protocols: Vec<String>,
    pub forwarded_for: Option<String>,
}

/// The status, headers and body of a refused upgrade.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Refusal {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn error_code(&self) -> Option<String> {
        serde_json::from_slice::<serde_json::Value>(&self.body)
            .ok()?
            .get("error")?
            .as_str()
            .map(str::to_owned)
    }
    pub fn describe(&self) -> String {
        format!(
            "{} {}",
            self.status,
            self.error_code()
                .unwrap_or_else(|| "(no error code)".into())
        )
    }
}

pub enum Dialed {
    Open(Box<Ws>),
    Refused(Refusal),
    Failed(String),
}

impl Dialed {
    pub fn describe(&self) -> String {
        match self {
            Dialed::Open(_) => "an open socket".into(),
            Dialed::Refused(r) => format!("refused {}", r.describe()),
            Dialed::Failed(e) => format!("failed: {e}"),
        }
    }
}

/// How a socket ended: the close code (1006 when no close frame came) and
/// reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    pub code: u16,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub enum Event {
    Text(String),
    Binary(Vec<u8>),
    Closed(Closed),
}

pub struct Ws {
    sock: WebSocket<TcpStream>,
    pub protocol: Option<String>,
    pub closed: Option<Closed>,
    /// When anything (a frame, a ping) last arrived.
    pub last_received: Instant,
}

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

fn config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(256 << 20))
        .max_frame_size(Some(256 << 20))
}

pub fn dial(d: &Dial) -> Dialed {
    let addr = match d.via {
        Some(a) => a,
        None => match (d.host.trim_matches(['[', ']']), d.port).to_socket_addrs_first() {
            Some(a) => a,
            None => return Dialed::Failed(format!("cannot resolve {}", d.host)),
        },
    };
    let stream = match TcpStream::connect_timeout(&addr, Duration::from_secs(10)) {
        Ok(s) => s,
        Err(e) => return Dialed::Failed(format!("connect {addr}: {e}")),
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
    // The upgrade by hand, so a refusal's body is read whole.
    let key = generate_key();
    let mut head = format!(
        "GET {} HTTP/1.1\r\nHost: {}:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n",
        d.target, d.host, d.port
    );
    if !d.protocols.is_empty() {
        head.push_str(&format!(
            "Sec-WebSocket-Protocol: {}\r\n",
            d.protocols.join(", ")
        ));
    }
    for (k, v) in [
        ("Cookie", d.cookie.clone()),
        (
            "Authorization",
            d.bearer.as_ref().map(|t| format!("Bearer {t}")),
        ),
        ("Origin", d.origin.clone()),
        ("X-Forwarded-For", d.forwarded_for.clone()),
    ] {
        if let Some(v) = v {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
    }
    head.push_str("\r\n");
    let mut stream = stream;
    if let Err(e) = stream.write_all(head.as_bytes()) {
        return Dialed::Failed(format!("sending the upgrade: {e}"));
    }
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
        if buf.len() > 64 * 1024 {
            return Dialed::Failed("the upgrade response head is over 64 KiB".into());
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Dialed::Failed("the connection closed before a response".into()),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) => return Dialed::Failed(format!("reading the upgrade response: {e}")),
        }
    };
    let text = String::from_utf8_lossy(&buf[..end]).into_owned();
    let mut lines = text.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let get = |k: &str| headers.iter().find(|(h, _)| h == k).map(|(_, v)| v.clone());
    let rest = buf[end..].to_vec();
    if status == 101 {
        if get("sec-websocket-accept").as_deref()
            != Some(derive_accept_key(key.as_bytes()).as_str())
        {
            return Dialed::Failed("101 with a wrong Sec-WebSocket-Accept".into());
        }
        let protocol = get("sec-websocket-protocol");
        let sock = WebSocket::from_partially_read(stream, rest, Role::Client, Some(config()));
        return Dialed::Open(Box::new(Ws {
            sock,
            protocol,
            closed: None,
            last_received: Instant::now(),
        }));
    }
    let mut body = rest;
    match get("content-length").and_then(|v| v.parse::<usize>().ok()) {
        Some(n) => {
            while body.len() < n {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(k) => body.extend_from_slice(&chunk[..k]),
                }
            }
            body.truncate(n);
        }
        None => {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            while let Ok(k) = stream.read(&mut chunk) {
                if k == 0 || body.len() > 1 << 20 {
                    break;
                }
                body.extend_from_slice(&chunk[..k]);
            }
        }
    }
    Dialed::Refused(Refusal {
        status,
        headers,
        body,
    })
}

trait FirstAddr {
    fn to_socket_addrs_first(&self) -> Option<SocketAddr>;
}

impl FirstAddr for (&str, u16) {
    fn to_socket_addrs_first(&self) -> Option<SocketAddr> {
        use std::net::ToSocketAddrs;
        self.to_socket_addrs().ok()?.next()
    }
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

impl Ws {
    /// The next event, waiting at most `wait`; `None` when nothing came.
    pub fn recv(&mut self, wait: Duration) -> Option<Event> {
        if let Some(c) = &self.closed {
            return Some(Event::Closed(c.clone()));
        }
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let _ = self
                .sock
                .get_mut()
                .set_read_timeout(Some(left.max(Duration::from_millis(1))));
            match self.sock.read() {
                Ok(m) => {
                    self.last_received = Instant::now();
                    match m {
                        Message::Text(t) => return Some(Event::Text(t.as_str().to_owned())),
                        Message::Binary(b) => return Some(Event::Binary(b.to_vec())),
                        Message::Close(f) => {
                            let c = match f {
                                Some(f) => Closed {
                                    code: u16::from(f.code),
                                    reason: f.reason.as_str().to_owned(),
                                },
                                None => Closed {
                                    code: 1005,
                                    reason: String::new(),
                                },
                            };
                            // Answer the close so the server sees a clean end.
                            let _ = self.sock.flush();
                            self.closed = Some(c.clone());
                            return Some(Event::Closed(c));
                        }
                        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {
                            let _ = self.sock.flush();
                        }
                    }
                }
                Err(tungstenite::Error::Io(e)) if is_timeout(&e) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                }
                Err(_) => {
                    let c = Closed {
                        code: 1006,
                        reason: String::new(),
                    };
                    self.closed = Some(c.clone());
                    return Some(Event::Closed(c));
                }
            }
        }
    }

    fn write(&mut self, m: Message) -> bool {
        if self.closed.is_some() {
            return false;
        }
        let _ = self
            .sock
            .get_mut()
            .set_write_timeout(Some(Duration::from_secs(30)));
        match self.sock.send(m) {
            Ok(()) => true,
            Err(tungstenite::Error::Io(e)) if is_timeout(&e) => {
                // The frame is queued; it goes with the next write or read.
                true
            }
            Err(_) => false,
        }
    }

    pub fn send_text(&mut self, s: &str) -> bool {
        self.write(Message::text(s.to_owned()))
    }

    pub fn send_json(&mut self, v: &serde_json::Value) -> bool {
        self.send_text(&v.to_string())
    }

    pub fn send_binary(&mut self, b: Vec<u8>) -> bool {
        self.write(Message::binary(b))
    }

    pub fn send_ping(&mut self) -> bool {
        self.write(Message::Ping(Vec::new().into()))
    }

    /// Closes with 1000 `normal` (08: the client closed) and waits briefly
    /// for the answer.
    pub fn close(&mut self) {
        if self.closed.is_some() {
            return;
        }
        let _ = self.sock.close(Some(CloseFrame {
            code: CloseCode::Normal,
            reason: "normal".into(),
        }));
        let _ = self.sock.flush();
        let end = Instant::now() + Duration::from_millis(500);
        while Instant::now() < end {
            if let Some(Event::Closed(_)) = self.recv(Duration::from_millis(100)) {
                break;
            }
        }
        self.closed.get_or_insert(Closed {
            code: 1000,
            reason: "normal".into(),
        });
    }

    /// Drops the connection without a close frame (a network loss).
    pub fn abort(&mut self) {
        let _ = self.sock.get_mut().shutdown(Shutdown::Both);
        self.closed.get_or_insert(Closed {
            code: 1006,
            reason: String::new(),
        });
    }

    pub fn is_closed(&self) -> bool {
        self.closed.is_some()
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        if self.closed.is_none() {
            let _ = self.sock.get_mut().shutdown(Shutdown::Both);
        }
    }
}
