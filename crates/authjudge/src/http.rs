//! A small HTTP/1.1 client and server over `std::net`, enough for the judge,
//! its fake identity providers and the reference stub. Connections are kept
//! alive and reused (one per thread and host), so a run of tens of thousands
//! of requests does not exhaust the loopback's ephemeral ports.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Largest body either side reads; bodies past it are cut and flagged.
pub const MAX_BODY: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    /// Path and query, as sent.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub peer: IpAddr,
}

#[derive(Clone, Debug, Default)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

fn find<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        find(&self.headers, name)
    }
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("")
    }
    pub fn query(&self) -> Vec<(String, String)> {
        self.target
            .split_once('?')
            .map(|(_, q)| parse_form(q))
            .unwrap_or_default()
    }
    pub fn param(&self, name: &str) -> Option<String> {
        self.query()
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }
    pub fn form(&self) -> Vec<(String, String)> {
        parse_form(&String::from_utf8_lossy(&self.body))
    }
    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }
    /// Cookies sent with the request, in order.
    pub fn cookies(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (k, v) in &self.headers {
            if k.eq_ignore_ascii_case("cookie") {
                for part in v.split(';') {
                    if let Some((n, val)) = part.trim().split_once('=') {
                        out.push((n.to_owned(), val.to_owned()));
                    }
                }
            }
        }
        out
    }
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.cookies()
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }
}

impl Response {
    pub fn new(status: u16) -> Self {
        Response {
            status,
            ..Default::default()
        }
    }
    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        Response::new(status)
            .with("Content-Type", "application/json")
            .body(value.to_string().into_bytes())
    }
    pub fn text(status: u16, text: &str) -> Self {
        Response::new(status)
            .with("Content-Type", "text/plain; charset=utf-8")
            .body(text.as_bytes().to_vec())
    }
    pub fn redirect(location: &str) -> Self {
        Response::new(302).with("Location", location)
    }
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }
    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }
    pub fn header(&self, name: &str) -> Option<&str> {
        find(&self.headers, name)
    }
    pub fn headers_named(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }
    pub fn json_body(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(&self.body).ok()
    }
    pub fn text_body(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// The `error` code of an error body, if there is one.
    pub fn error_code(&self) -> Option<String> {
        self.json_body()?.get("error")?.as_str().map(str::to_owned)
    }
    pub fn is_redirect(&self) -> bool {
        matches!(self.status, 301 | 302 | 303 | 307 | 308)
    }
}

const QUERY: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn encode(s: &str) -> String {
    utf8_percent_encode(s, QUERY).to_string()
}

/// Percent-decoding without treating `+` as a space (header values).
pub fn decode_pct(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

pub fn decode(s: &str) -> String {
    percent_decode_str(&s.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

pub fn parse_form(s: &str) -> Vec<(String, String)> {
    s.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (decode(k), decode(v)),
            None => (decode(p), String::new()),
        })
        .collect()
}

pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `http://host:port/path?query`. Only plain HTTP: everything the judge
/// talks to is on a loopback address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    pub target: String,
}

impl Url {
    pub fn parse(s: &str) -> Option<Url> {
        let rest = s.strip_prefix("http://")?;
        let (authority, target) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let (host, port) = if let Some(h) = authority.strip_prefix('[') {
            let (h, p) = h.split_once(']')?;
            (format!("[{h}]"), p.strip_prefix(':').unwrap_or("80"))
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h.to_owned(), p),
                None => (authority.to_owned(), "80"),
            }
        };
        if host.is_empty() {
            return None;
        }
        let target = if target.starts_with('?') {
            format!("/{target}")
        } else {
            target.to_owned()
        };
        Some(Url {
            host,
            port: port.parse().ok()?,
            target,
        })
    }
    pub fn origin(&self) -> String {
        if self.port == 80 {
            format!("http://{}", self.host)
        } else {
            format!("http://{}:{}", self.host, self.port)
        }
    }
    pub fn key(&self) -> String {
        format!("{}:{}", self.host.to_ascii_lowercase(), self.port)
    }
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("/")
    }
    pub fn param(&self, name: &str) -> Option<String> {
        let q = self.target.split_once('?')?.1;
        parse_form(q)
            .into_iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
    }
    pub fn with_target(&self, target: &str) -> Url {
        Url {
            target: target.to_owned(),
            ..self.clone()
        }
    }
    pub fn to_string_full(&self) -> String {
        format!("{}{}", self.origin(), self.target)
    }
    /// Resolves a `Location` against this URL: absolute `http://` URLs and
    /// absolute paths. Anything else (another scheme, `//host`) is `None`.
    pub fn join(&self, location: &str) -> Option<Url> {
        if location.starts_with("http://") {
            Url::parse(location)
        } else if location.starts_with('/') && !location.starts_with("//") {
            Some(self.with_target(location))
        } else {
            None
        }
    }
    pub fn is_loopback(&self) -> bool {
        let h = self.host.trim_start_matches('[').trim_end_matches(']');
        h.eq_ignore_ascii_case("localhost") || h.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }
}

fn read_head<R: BufRead>(r: &mut R) -> io::Result<Vec<String>> {
    let mut lines = Vec::new();
    let mut total = 0;
    loop {
        let mut line = String::new();
        let n = r.read_line(&mut line)?;
        if n == 0 {
            if lines.is_empty() {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "no request"));
            }
            break;
        }
        total += n;
        if total > 256 * 1024 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "head too long"));
        }
        let line = line.trim_end_matches(['\r', '\n']).to_owned();
        if line.is_empty() {
            if lines.is_empty() {
                continue;
            }
            break;
        }
        lines.push(line);
    }
    Ok(lines)
}

fn parse_headers(lines: &[String]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect()
}

/// Largest chunk-size line or trailer section accepted in a chunked body.
const MAX_CHUNK_META: usize = 64 * 1024;

/// Reads one line (up to and including LF) of at most `limit` bytes; `None`
/// at end of stream.
fn read_line_bytes<R: BufRead>(r: &mut R, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = r.take(limit as u64 + 1).read_until(b'\n', &mut line)?;
    if n == 0 {
        return Ok(None);
    }
    if line.len() > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    if line.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "stream ended inside a line",
        ));
    }
    Ok(Some(line))
}

fn eof(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, what.to_owned())
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Decodes a chunked body (RFC 9112, 7.1):
///
/// ```text
/// chunked-body = *chunk last-chunk trailer-section CRLF
/// chunk        = chunk-size [ chunk-ext ] CRLF chunk-data CRLF
/// last-chunk   = 1*("0") [ chunk-ext ] CRLF
/// ```
///
/// Trailer fields are read and dropped. The decoder stops right after the
/// final CRLF, so a kept-alive connection is left at the next message; a
/// bare LF is accepted for CRLF, as 9112 allows recipients to.
fn read_chunked<R: BufRead>(r: &mut R) -> io::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line = read_line_bytes(r, MAX_CHUNK_META)?.ok_or_else(|| eof("no chunk size"))?;
        let line = std::str::from_utf8(&line).map_err(|_| bad("bad chunk size"))?;
        let digits = line
            .split(';')
            .next()
            .unwrap_or("")
            .trim_matches([' ', '\t', '\r', '\n']);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad("bad chunk size"));
        }
        let size = usize::from_str_radix(digits, 16).map_err(|_| bad("bad chunk size"))?;
        if size == 0 {
            break;
        }
        if body.len().saturating_add(size) > MAX_BODY {
            return Err(bad("body too large"));
        }
        let start = body.len();
        body.resize(start + size, 0);
        r.read_exact(&mut body[start..])
            .map_err(|e| match e.kind() {
                io::ErrorKind::UnexpectedEof => eof("stream ended inside a chunk"),
                _ => e,
            })?;
        match read_line_bytes(r, 2)?.as_deref() {
            Some(b"\r\n" | b"\n") => {}
            Some(_) => return Err(bad("chunk data not followed by CRLF")),
            None => return Err(eof("stream ended after a chunk")),
        }
    }
    // trailer-section CRLF: zero or more field lines, then an empty line.
    let mut trailers = 0;
    loop {
        let line = read_line_bytes(r, MAX_CHUNK_META)?
            .ok_or_else(|| eof("stream ended before the end of the chunked body"))?;
        if line == b"\r\n" || line == b"\n" {
            return Ok(body);
        }
        trailers += line.len();
        if trailers > MAX_CHUNK_META {
            return Err(bad("trailer section too long"));
        }
        if !line.contains(&b':') {
            return Err(bad("bad trailer field"));
        }
    }
}

fn read_body<R: BufRead>(
    r: &mut R,
    headers: &[(String, String)],
    until_eof: bool,
) -> io::Result<Vec<u8>> {
    if find(headers, "transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        return read_chunked(r);
    }
    if let Some(len) = find(headers, "content-length") {
        let len: usize = len
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad length"))?;
        if len > MAX_BODY {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body)?;
        return Ok(body);
    }
    let mut body = Vec::new();
    if until_eof {
        r.take(MAX_BODY as u64).read_to_end(&mut body)?;
    }
    Ok(body)
}

fn write_response(
    stream: &mut TcpStream,
    resp: &Response,
    head_only: bool,
    keep: bool,
) -> io::Result<()> {
    let reason = match resp.status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {} {reason}\r\n", resp.status);
    for (k, v) in &resp.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str(&format!(
        "Content-Length: {}\r\nConnection: {}\r\n\r\n",
        resp.body.len(),
        if keep { "keep-alive" } else { "close" }
    ));
    stream.write_all(head.as_bytes())?;
    if !head_only {
        stream.write_all(&resp.body)?;
    }
    stream.flush()
}

pub type Handler = Arc<dyn Fn(Request) -> Response + Send + Sync>;

/// A running server. Dropping it stops the accept loop.
pub struct Server {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Server {
    /// Binds `addr` (port 0 for any free port) and serves `handler`, one thread
    /// per connection.
    pub fn start(addr: &str, handler: Handler) -> io::Result<Server> {
        Server::serve(TcpListener::bind(addr)?, handler)
    }

    /// Serves `handler` on a listener already bound, so a caller can bind
    /// port 0 first and learn the port without letting go of it.
    pub fn serve(listener: TcpListener, handler: Handler) -> io::Result<Server> {
        let local = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::spawn(move || {
            for conn in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = conn else { continue };
                let handler = handler.clone();
                thread::spawn(move || {
                    let _ = serve_one(stream, &handler);
                });
            }
        });
        Ok(Server { addr: local, stop })
    }
    pub fn base(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(200));
    }
}

fn serve_one(mut stream: TcpStream, handler: &Handler) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.set_nodelay(true)?;
    let peer = stream.peer_addr()?.ip();
    let mut reader = BufReader::new(stream.try_clone()?);
    while let Ok(head) = read_head(&mut reader) {
        let mut first = head[0].split_whitespace();
        let method = first.next().unwrap_or("").to_owned();
        let target = first.next().unwrap_or("/").to_owned();
        let headers = parse_headers(&head[1..]);
        let mut keep =
            !find(&headers, "connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
        let resp = match read_body(&mut reader, &headers, false) {
            Ok(body) => handler(Request {
                method: method.clone(),
                target,
                headers,
                body,
                peer,
            }),
            Err(_) => {
                keep = false;
                Response::json(
                    413,
                    &serde_json::json!({"error": "invalid", "message": "body too large or malformed"}),
                )
            }
        };
        write_response(&mut stream, &resp, method == "HEAD", keep)?;
        if !keep {
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Write);
    Ok(())
}

/// How long the client waits for a whole answer, head and body, before the
/// request fails as timed out. A server that stops sending, or trickles bytes
/// forever, fails the case that sent the request instead of stalling the run.
pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);

/// A stream read under a deadline: each read waits at most until `until`,
/// and a read past it fails with `TimedOut` (also where the platform reports
/// an expired socket timeout as `WouldBlock`).
struct Deadline {
    stream: TcpStream,
    until: Instant,
    limit: Duration,
}

impl Read for Deadline {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(timed_out(self.limit));
        }
        // Setting the timeout fails once the socket can neither send nor
        // receive (macOS answers EINVAL), as after a server answers early and
        // closes while the body is still being written; the answer may still
        // be waiting to be read, so read it under the timeout set before.
        let _ = self.stream.set_read_timeout(Some(left));
        match self.stream.read(buf) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                Err(timed_out(self.limit))
            }
            other => other,
        }
    }
}

fn timed_out(limit: Duration) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("no complete answer within {:?}", limit),
    )
}

thread_local! {
    static POOL: RefCell<HashMap<String, TcpStream>> = RefCell::new(HashMap::new());
}

/// Sends one request and reads the whole response, within
/// [`RESPONSE_TIMEOUT`].
pub fn send(
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> io::Result<Response> {
    send_within(url, method, headers, body, RESPONSE_TIMEOUT)
}

/// [`send`] with its own limit on how long the answer may take.
pub fn send_within(
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> io::Result<Response> {
    let key = url.key();
    if let Some(stream) = POOL.with(|p| p.borrow_mut().remove(&key)) {
        match exchange(stream, url, method, headers, body, timeout) {
            Ok((resp, keep)) => {
                if let Some(s) = keep {
                    POOL.with(|p| p.borrow_mut().insert(key, s));
                }
                return Ok(resp);
            }
            // A kept connection the server has closed: no answer was read, so
            // the request was not taken. Send it again on a new connection.
            Err(e) if e.kind() != io::ErrorKind::TimedOut => {}
            Err(e) => return Err(e),
        }
    }
    let host = url.host.trim_start_matches('[').trim_end_matches(']');
    let stream = TcpStream::connect((host, url.port))?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_nodelay(true)?;
    let (resp, keep) = exchange(stream, url, method, headers, body, timeout)?;
    if let Some(s) = keep {
        POOL.with(|p| p.borrow_mut().insert(key, s));
    }
    Ok(resp)
}

/// One request and its answer on `stream`; returns the stream when it can be
/// used again.
fn exchange(
    mut stream: TcpStream,
    url: &Url,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> io::Result<(Response, Option<TcpStream>)> {
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {}:{}\r\n",
        url.target, url.host, url.port
    );
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || !matches!(method, "GET" | "HEAD") {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    // A server may answer and close before reading a large body; the answer is
    // what counts, so a failed write is not an error by itself.
    let wrote = stream.write_all(body);
    let mut reader = BufReader::new(Deadline {
        stream: stream.try_clone()?,
        until: Instant::now() + timeout,
        limit: timeout,
    });
    let lines = match read_head(&mut reader) {
        Ok(l) => l,
        Err(e) => {
            wrote?;
            return Err(e);
        }
    };
    let status = lines[0]
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad status line"))?;
    let headers = parse_headers(&lines[1..]);
    let framed = method == "HEAD"
        || status == 204
        || status == 304
        || find(&headers, "content-length").is_some()
        || find(&headers, "transfer-encoding").is_some();
    let body = if method == "HEAD" || status == 204 || status == 304 {
        Vec::new()
    } else {
        read_body(&mut reader, &headers, true)?
    };
    let close = find(&headers, "connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    // Bytes already buffered past this answer would belong to no request.
    let keep = (framed && !close && wrote.is_ok() && reader.buffer().is_empty()).then_some(stream);
    Ok((
        Response {
            status,
            headers,
            body,
        },
        keep,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_parse_and_join() {
        let u = Url::parse("http://127.0.0.1:8080/a/b?x=1&y=a%20b").unwrap();
        assert_eq!(u.port, 8080);
        assert_eq!(u.path(), "/a/b");
        assert_eq!(u.param("y").as_deref(), Some("a b"));
        assert_eq!(u.join("/c").unwrap().target, "/c");
        assert!(u.join("//evil.test/x").is_none());
        assert_eq!(Url::parse("http://[::1]:9/").unwrap().host, "[::1]");
        assert!(Url::parse("http://localhost:1").unwrap().is_loopback());
    }

    #[test]
    fn a_round_trip_over_loopback() {
        let server = Server::start(
            "127.0.0.1:0",
            Arc::new(|r: Request| Response::text(200, &format!("{} {}", r.method, r.body.len()))),
        )
        .unwrap();
        let url = Url::parse(&format!("{}/x", server.base())).unwrap();
        let resp = send(&url, "POST", &[], b"hello").unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.text_body(), "POST 5");
    }

    fn decode(raw: &[u8]) -> io::Result<(Vec<u8>, Vec<u8>)> {
        let mut r = io::Cursor::new(raw);
        let body = read_chunked(&mut r)?;
        let rest = raw[r.position() as usize..].to_vec();
        Ok((body, rest))
    }

    #[test]
    fn chunked_without_trailers_stops_after_the_final_crlf() {
        let (body, rest) = decode(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\nNEXT").unwrap();
        assert_eq!(body, b"hello world");
        assert_eq!(rest, b"NEXT");
    }

    #[test]
    fn chunked_with_trailers_drops_them_and_stops_after_the_final_crlf() {
        let raw = b"4\r\nwiki\r\n0\r\nDigest: sha-256=abc\r\nX-Other:  y \r\n\r\nNEXT";
        let (body, rest) = decode(raw).unwrap();
        assert_eq!(body, b"wiki");
        assert_eq!(rest, b"NEXT");
    }

    #[test]
    fn chunked_accepts_extensions_upper_hex_leading_zeros_and_bare_lf() {
        let raw = b"A;name=\"v\"\r\n0123456789\r\n00c\n hello world\n000;x=1\n\nNEXT";
        let (body, rest) = decode(raw).unwrap();
        assert_eq!(body, b"0123456789 hello world");
        assert_eq!(rest, b"NEXT");
    }

    #[test]
    fn an_empty_chunked_body() {
        let (body, rest) = decode(b"0\r\n\r\n").unwrap();
        assert!(body.is_empty());
        assert!(rest.is_empty());
    }

    #[test]
    fn malformed_or_cut_chunked_bodies_are_errors() {
        for raw in [
            &b"zz\r\nhello\r\n0\r\n\r\n"[..],
            b"\r\nhello\r\n0\r\n\r\n",
            b"-1\r\n\r\n",
            b"5\r\nhelloXX0\r\n\r\n",
            b"5\r\nhel",
            b"5\r\nhello\r\n",
            b"0\r\n",
            b"0\r\nTrailer: x\r\n",
            b"0\r\nnot a field\r\n\r\n",
            b"ffffffffffffffffffff\r\n",
        ] {
            assert!(
                decode(raw).is_err(),
                "accepted {:?}",
                String::from_utf8_lossy(raw)
            );
        }
        let huge = format!("{:x}\r\n", MAX_BODY + 1);
        assert!(decode(huge.as_bytes()).is_err());
    }

    /// A raw server that answers each request on a connection with the next
    /// of `answers`, keeping the connection open afterwards; it counts the
    /// connections it accepts.
    fn raw_server(answers: Vec<&'static [u8]>) -> (Url, Arc<std::sync::atomic::AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/x", listener.local_addr().unwrap())).unwrap();
        let conns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = conns.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                count.fetch_add(1, Ordering::SeqCst);
                let answers = answers.clone();
                thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    for answer in answers {
                        if read_head(&mut reader).is_err() {
                            return;
                        }
                        if stream.write_all(answer).is_err() {
                            return;
                        }
                    }
                    // Hold the connection open, as a keep-alive server does.
                    thread::sleep(Duration::from_secs(30));
                });
            }
        });
        (url, conns)
    }

    #[test]
    fn a_kept_alive_chunked_answer_returns_and_the_connection_is_reused() {
        let (url, conns) = raw_server(vec![
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-T: 1\r\n\r\n",
        ]);
        let t = Duration::from_secs(5);
        let first = send_within(&url, "GET", &[], b"", t).unwrap();
        assert_eq!(first.text_body(), "hello");
        let second = send_within(&url, "GET", &[], b"", t).unwrap();
        assert_eq!(second.text_body(), "abc");
        assert_eq!(conns.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_server_that_stops_mid_answer_times_out() {
        let (url, _) = raw_server(vec![
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n",
        ]);
        let started = Instant::now();
        let err = send_within(&url, "GET", &[], b"", Duration::from_millis(500)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn an_answer_sent_before_the_body_is_read_is_still_read() {
        // The server refuses on the head, answers 413 and closes without
        // reading the body, so the client's write of the body fails; the
        // answer must still be read (S4 "an oversized JSON body is refused
        // before parsing").
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/x", listener.local_addr().unwrap())).unwrap();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                if read_head(&mut reader).is_err() {
                    continue;
                }
                let body = br#"{"error":"too_large"}"#;
                let _ = write!(
                    stream,
                    "HTTP/1.1 413 Payload Too Large\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
                let _ = stream.shutdown(Shutdown::Write);
                // Close a moment later with the body unread: the reset
                // reaches the client after the answer has.
                thread::sleep(Duration::from_millis(100));
                drop(reader);
                drop(stream);
            }
        });
        let big = vec![b'{'; 8 * 1024 * 1024];
        for _ in 0..5 {
            let resp = send_within(&url, "POST", &[], &big, Duration::from_secs(5)).unwrap();
            assert_eq!(resp.status, 413);
            assert_eq!(resp.error_code().as_deref(), Some("too_large"));
        }
    }

    #[test]
    fn a_server_that_never_answers_times_out() {
        let (url, _) = raw_server(vec![]);
        let err = send_within(&url, "GET", &[], b"", Duration::from_millis(300)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }
}
