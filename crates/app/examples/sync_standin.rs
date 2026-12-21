//! Serves the built editor (`dist-editor/`, from `scripts/build-app.sh`) with the
//! scripted sync stand-in of `crates/app/src/live/standin.rs` behind a real HTTP
//! and WebSocket port, for the browser checks of live editing
//! (`crates/app/browser-tests/live.mjs`). Not the real server: a stand-in written
//! from 08, with just enough of the HTTP contract to sign in and open document
//! `d1`.
//!
//!   cargo run -p diagrove-app --example sync_standin -- [port]
//!
//! Test routes: `/test/as/<user>` signs in as ann, bob or cat (a cookie) and goes
//! to `/?doc=d1` with the same query; `/test/drop` drops every socket (1006); `/test/down/<0|1>` stops
//! or resumes accepting sockets; `/test/role/<user>/<role>`; `/test/close/<user>/<code>`;
//! `/test/state` gives the server's view as JSON.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::Engine;
use diagrove_app as app;

#[path = "../src/live/standin.rs"]
mod standin;

use app::account::api::{Method, Request, Response};
use standin::{Out, StandIn};

struct Shared {
    server: StandIn,
    /// Connection id -> the socket to write to.
    writers: HashMap<u64, TcpStream>,
    next_client: usize,
}

type State = Arc<Mutex<Shared>>;

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist-editor");
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind");
    println!("listening on http://{}", listener.local_addr().unwrap());
    let state: State = Arc::new(Mutex::new(Shared {
        server: StandIn::new(),
        writers: HashMap::new(),
        next_client: 0,
    }));
    for stream in listener.incoming().flatten() {
        let state = state.clone();
        let root = root.clone();
        std::thread::spawn(move || {
            let _ = serve(stream, &state, &root);
        });
    }
}

struct Http {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Http {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn user(&self) -> Option<String> {
        let cookies = self.header("Cookie")?;
        cookies
            .split(';')
            .filter_map(|c| c.trim().strip_prefix("user="))
            .next()
            .filter(|u| !u.is_empty())
            .map(str::to_owned)
    }
}

fn read_request(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<Http>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or("/").to_owned();
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        reader.read_line(&mut h)?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((n, v)) = h.split_once(':') {
            headers.push((n.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let mut request = Http {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    let length: usize = request
        .header("Content-Length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    request.body = vec![0; length];
    reader.read_exact(&mut request.body)?;
    Ok(Some(request))
}

fn respond(stream: &mut TcpStream, response: &Response) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\n",
        response.status,
        response.body.len()
    );
    for (n, v) in &response.headers {
        head.push_str(&format!("{n}: {v}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)
}

fn json(value: serde_json::Value) -> Response {
    Response::new(200, value.to_string()).with_header("Content-Type", "application/json")
}

fn serve(stream: TcpStream, state: &State, root: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    while let Some(request) = read_request(&mut reader)? {
        let upgrade = request
            .header("Upgrade")
            .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
        if upgrade {
            return websocket(reader, writer, &request, state);
        }
        let response = route(&request, state, root);
        respond(&mut writer, &response)?;
    }
    Ok(())
}

fn route(request: &Http, state: &State, root: &Path) -> Response {
    let user = request.user();
    let path = request.path.split('?').next().unwrap_or("/").to_owned();
    let mut shared = state.lock().unwrap();
    let test = |shared: &mut Shared, f: &dyn Fn(&mut StandIn)| {
        f(&mut shared.server);
        flush(shared);
        json(serde_json::json!({"ok": true}))
    };
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), segments.as_slice()) {
        ("GET", ["test", "as", who]) => Response::new(302, "")
            .with_header("Set-Cookie", format!("user={who}; Path=/"))
            .with_header(
                "Location",
                match request.path.split_once('?') {
                    Some((_, q)) => format!("/?doc=d1&{q}"),
                    None => "/?doc=d1".to_owned(),
                },
            ),
        ("GET", ["test", "drop"]) => test(&mut shared, &|s| s.drop_all()),
        ("GET", ["test", "down", on]) => {
            let on = *on == "1";
            test(&mut shared, &move |s| s.down = on)
        }
        ("GET", ["test", "role", who, role]) => {
            let (who, role) = (who.to_string(), role.to_string());
            test(&mut shared, &move |s| s.set_role(&who, &role))
        }
        ("GET", ["test", "close", who, code]) => {
            let (who, code) = (who.to_string(), code.parse().unwrap_or(1000));
            test(&mut shared, &move |s| s.close_user(&who, code))
        }
        ("GET", ["test", "state"]) => {
            let s = &shared.server;
            let key = s.doc.page_keys().next().unwrap().to_owned();
            let x = |id: &str| {
                s.doc
                    .page(&key)
                    .and_then(|p| p.get(id))
                    .and_then(|e| e.geometry.as_ref())
                    .map(|g| g.x)
            };
            json(
                serde_json::json!({"a": x("a"), "b": x("b"), "log_seq": s.log_seq,
                "sockets": s.conns.len(), "hellos": s.hellos}),
            )
        }
        ("GET", ["auth", "providers"]) => json(serde_json::json!([{"id": "fake", "name": "Fake"}])),
        ("GET", ["api", "me"]) => match user {
            Some(u) => json(
                serde_json::json!({"id": u, "email": format!("{u}@example.com"),
                "name": format!("{u} name"), "admin": false, "csrf": format!("csrf-{u}"),
                "identities": [], "usage": {"documents": 1, "bytes": 1}, "quota": {"documents": 100, "bytes": 1000000}}),
            ),
            None => standin::error(401, "unauthenticated"),
        },
        ("GET", ["api", "documents", "d1"]) => {
            let role = user
                .as_ref()
                .and_then(|u| shared.server.roles.get(u))
                .cloned();
            match role {
                Some(role) => {
                    let text = diagrove_compat_drawio::export(shared.server.doc.document());
                    Response::new(200, text)
                        .with_header("ETag", format!("\"{}\"", shared.server.version))
                        .with_header("X-Diagrove-Role", role)
                        .with_header("X-Diagrove-Title", "Plan")
                }
                None => standin::error(404, "not_found"),
            }
        }
        (_, ["api", ..]) => {
            let method = match request.method.as_str() {
                "POST" => Method::Post,
                "PUT" => Method::Put,
                "PATCH" => Method::Patch,
                "DELETE" => Method::Delete,
                _ => Method::Get,
            };
            let mut r = Request::new(method, request.path.clone());
            r.headers = request.headers.clone();
            if !request.body.is_empty() {
                r.body = Some(String::from_utf8_lossy(&request.body).into_owned());
            }
            let response = shared.server.http(user.as_deref(), &r);
            flush(&mut shared);
            if response.status == 0 {
                standin::error(503, "busy")
            } else {
                response
            }
        }
        ("GET", _) => {
            drop(shared);
            let file: PathBuf = if path == "/" {
                root.join("index.html")
            } else {
                root.join(path.trim_start_matches('/'))
            };
            match std::fs::read(&file) {
                Ok(bytes) => {
                    let mime = match file.extension().and_then(|e| e.to_str()) {
                        Some("html") => "text/html",
                        Some("js") => "text/javascript",
                        Some("wasm") => "application/wasm",
                        _ => "application/octet-stream",
                    };
                    Response::new(200, bytes).with_header("Content-Type", mime)
                }
                Err(_) => Response::new(404, "not found"),
            }
        }
        _ => standin::error(404, "not_found"),
    }
}

/// Runs the stand-in and writes what it says to the sockets.
fn flush(shared: &mut Shared) {
    shared.server.process();
    let mut ids: Vec<u64> = shared.server.conns.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let out = shared
            .server
            .conns
            .get_mut(&id)
            .map(|c| std::mem::take(&mut c.out))
            .unwrap_or_default();
        for o in out {
            let Some(w) = shared.writers.get_mut(&id) else {
                break;
            };
            match o {
                Out::Text(t) => {
                    let _ = w.write_all(&frame(1, t.as_bytes()));
                }
                Out::Binary(b) => {
                    let _ = w.write_all(&frame(2, &b));
                }
                Out::Close(code) => {
                    if code != 1006 {
                        let mut payload = code.to_be_bytes().to_vec();
                        payload.extend_from_slice(b"closed");
                        let _ = w.write_all(&frame(8, &payload));
                    }
                    let _ = w.shutdown(std::net::Shutdown::Both);
                    shared.writers.remove(&id);
                    shared.server.gone(id);
                    break;
                }
            }
        }
    }
}

fn websocket(
    mut reader: BufReader<TcpStream>,
    mut writer: TcpStream,
    request: &Http,
    state: &State,
) -> std::io::Result<()> {
    let refuse = {
        let shared = state.lock().unwrap();
        shared.server.down || !request.path.starts_with("/api/")
    };
    let offered = request.header("Sec-WebSocket-Protocol").is_some_and(|p| {
        p.split(',')
            .any(|p| p.trim() == app::live::protocol::SUBPROTOCOL)
    });
    if refuse || !offered || request.user().is_none() && !request.path.starts_with("/api/links/") {
        return respond(&mut writer, &standin::error(503, "busy"));
    }
    let key = request.header("Sec-WebSocket-Key").unwrap_or_default();
    let accept = base64::engine::general_purpose::STANDARD.encode(sha1(
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    ));
    write!(
        writer,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: {}\r\n\r\n",
        app::live::protocol::SUBPROTOCOL
    )?;
    let id = {
        let mut shared = state.lock().unwrap();
        let client = shared.next_client;
        shared.next_client += 1;
        let id = shared.server.accept(client, request.user());
        shared.writers.insert(id, writer.try_clone()?);
        id
    };
    while let Ok((opcode, payload)) = read_frame(&mut reader) {
        let mut shared = state.lock().unwrap();
        if !shared.server.conns.contains_key(&id) {
            break;
        }
        match opcode {
            1 => {
                let text = String::from_utf8_lossy(&payload).into_owned();
                shared
                    .server
                    .conns
                    .get_mut(&id)
                    .unwrap()
                    .inbox
                    .push_back(Ok(text));
            }
            2 => shared
                .server
                .conns
                .get_mut(&id)
                .unwrap()
                .inbox
                .push_back(Err(payload)),
            8 => break,
            9 => {
                let _ = writer.write_all(&frame(10, &payload));
            }
            _ => {}
        }
        flush(&mut shared);
    }
    let mut shared = state.lock().unwrap();
    shared.writers.remove(&id);
    shared.server.gone(id);
    flush(&mut shared);
    Ok(())
}

fn read_frame(reader: &mut BufReader<TcpStream>) -> std::io::Result<(u8, Vec<u8>)> {
    let mut opcode = 0;
    let mut message = Vec::new();
    loop {
        let mut h = [0u8; 2];
        reader.read_exact(&mut h)?;
        let fin = h[0] & 0x80 != 0;
        if h[0] & 0x0f != 0 {
            opcode = h[0] & 0x0f;
        }
        let masked = h[1] & 0x80 != 0;
        let mut len = u64::from(h[1] & 0x7f);
        if len == 126 {
            let mut b = [0u8; 2];
            reader.read_exact(&mut b)?;
            len = u64::from(u16::from_be_bytes(b));
        } else if len == 127 {
            let mut b = [0u8; 8];
            reader.read_exact(&mut b)?;
            len = u64::from_be_bytes(b);
        }
        let mut mask = [0u8; 4];
        if masked {
            reader.read_exact(&mut mask)?;
        }
        let mut payload = vec![0u8; len as usize];
        reader.read_exact(&mut payload)?;
        if masked {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        message.extend_from_slice(&payload);
        if fin {
            return Ok((opcode, message));
        }
    }
}

fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => f.push(n as u8),
        n if n < 65536 => {
            f.push(126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(payload);
    f
}

/// SHA-1, only for the WebSocket handshake's accept key (RFC 6455).
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut message = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bits.to_be_bytes());
    for chunk in message.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}
