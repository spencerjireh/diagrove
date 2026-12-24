//! The stub's listener: plain HTTP/1.1 requests (one per connection) and the
//! sync route, which passes the checks before the upgrade and then becomes a
//! WebSocket.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use diagrove_authjudge::http::{Request, Response};
use diagrove_syncjudge::proto;
use tungstenite::handshake::derive_accept_key;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::WebSocket;

use super::Stub;

pub(crate) fn serve(stub: Arc<Stub>, listener: TcpListener) -> Result<(), String> {
    std::thread::Builder::new()
        .name("agent-stub-accept".into())
        .spawn(move || {
            for conn in listener.incoming() {
                if stub.is_down() {
                    return;
                }
                let Ok(stream) = conn else { continue };
                let stub = stub.clone();
                let _ = std::thread::Builder::new()
                    .name("agent-stub-conn".into())
                    .spawn(move || one(stub, stream));
            }
        })
        .map(|_| ())
        .map_err(|e| format!("cannot start the stub: {e}"))
}

fn one(stub: Arc<Stub>, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let peer = stream
        .peer_addr()
        .map(|a| a.ip())
        .unwrap_or(std::net::IpAddr::from([127, 0, 0, 1]));
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
    let mut lines = Vec::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let l = line.trim_end_matches(['\r', '\n']).to_owned();
        if l.is_empty() {
            break;
        }
        lines.push(l);
        if lines.len() > 200 {
            return;
        }
    }
    let Some(first) = lines.first() else { return };
    let mut parts = first.split(' ');
    let method = parts.next().unwrap_or("").to_owned();
    let target = parts.next().unwrap_or("/").to_owned();
    let headers: Vec<(String, String)> = lines[1..]
        .iter()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect();
    let len = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    if len > 64 * 1024 * 1024 {
        return;
    }
    let mut body = vec![0u8; len];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let req = Request {
        method,
        target,
        headers,
        body,
        peer,
    };
    let mut stream = stream;
    if req.method == "GET" && req.path().ends_with("/sync") {
        match stub.admit(&req) {
            Err(resp) => write(&mut stream, &resp),
            Ok(admit) => {
                let key = req.header("sec-websocket-key").unwrap_or("").to_owned();
                let head = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\nSec-WebSocket-Protocol: {}\r\n\r\n",
                    derive_accept_key(key.as_bytes()),
                    proto::SUBPROTOCOL
                );
                if stream.write_all(head.as_bytes()).is_err() {
                    return;
                }
                let leftover = reader.buffer().to_vec();
                let config = WebSocketConfig::default()
                    .max_message_size(Some(64 << 20))
                    .max_frame_size(Some(64 << 20));
                let mut ws =
                    WebSocket::from_partially_read(stream, leftover, Role::Server, Some(config));
                stub.run_socket(&mut ws, admit);
            }
        }
        return;
    }
    let resp = stub.handle(&req);
    write(&mut stream, &resp);
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        _ => "Status",
    }
}

fn write(stream: &mut TcpStream, resp: &Response) {
    let mut head = format!("HTTP/1.1 {} {}\r\n", resp.status, reason(resp.status));
    for (k, v) in &resp.headers {
        if k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("connection") {
            continue;
        }
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        resp.body.len()
    ));
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&resp.body);
    let _ = stream.flush();
}
