//! Browser glue: starts the shell on a canvas, feeds it files from the picker and
//! from drops, and exposes a small handle to the page's script.
//!
//! The handle's `command`, `state` and measurement methods exist for automated
//! checks of the built page; the interface itself never calls them.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::account::api;
use crate::editor::{Command, Panel, ThemeChoice};
use crate::shell::Shell;

/// Things that arrive from outside a frame and are handled at the start of the next.
enum Incoming {
    File {
        name: String,
        bytes: Vec<u8>,
    },
    Error(String),
    Script(String),
    /// Text as if pasted from the clipboard onto the canvas.
    Paste(String),
    /// The answer to an account request.
    Http {
        id: u64,
        response: api::Response,
    },
    /// The answer to a request of live editing.
    LiveHttp {
        id: u64,
        response: api::Response,
    },
    /// The sync socket with this serial opened.
    SocketOpen(u64),
    SocketText(u64, String),
    SocketBinary(u64, Vec<u8>),
    SocketClosed(u64, u16),
}

thread_local! {
    static INBOX: RefCell<Vec<Incoming>> = const { RefCell::new(Vec::new()) };
    /// The sync socket and the handlers that must live as long as it does.
    static SOCKET: RefCell<Option<Socket>> = const { RefCell::new(None) };
    /// Updates not yet acknowledged: leaving the page asks first (08, "Reconnect").
    static UNSAVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CONTEXT: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

fn deliver(item: Incoming) {
    INBOX.with(|inbox| inbox.borrow_mut().push(item));
    CONTEXT.with(|ctx| {
        if let Some(ctx) = ctx.borrow().as_ref() {
            ctx.request_repaint();
        }
    });
}

fn js_text(value: &JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(value, &"message".into())
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{value:?}"))
}

/// Reads a browser file and delivers it to the inbox.
fn read_file(file: web_sys::File) {
    wasm_bindgen_futures::spawn_local(async move {
        let name = file.name();
        match JsFuture::from(file.array_buffer()).await {
            Ok(buffer) => deliver(Incoming::File {
                name,
                bytes: js_sys::Uint8Array::new(&buffer).to_vec(),
            }),
            Err(e) => deliver(Incoming::Error(format!("{name}: {}", js_text(&e)))),
        }
    });
}

/// Shows the browser's file picker. The input element is created for the occasion
/// and never attached to the page.
fn pick_file() {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let Ok(element) = document.create_element("input") else {
        return;
    };
    let Ok(input) = element.dyn_into::<web_sys::HtmlInputElement>() else {
        return;
    };
    input.set_type("file");
    input.set_accept(crate::text::OPEN_ACCEPT);
    let chosen = input.clone();
    let on_change = Closure::once_into_js(move || {
        if let Some(file) = chosen.files().and_then(|files| files.get(0)) {
            read_file(file);
        }
    });
    input.set_onchange(Some(on_change.unchecked_ref()));
    input.click();
}

/// Fetches a same-origin file by URL and opens it (for automated checks and the
/// `?file=` page parameter).
fn open_url(url: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let outcome = async {
            let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
            let response: web_sys::Response = JsFuture::from(window.fetch_with_str(&url))
                .await?
                .dyn_into()?;
            if !response.ok() {
                return Err(JsValue::from_str(&format!("HTTP {}", response.status())));
            }
            let buffer = JsFuture::from(response.array_buffer()?).await?;
            Ok::<_, JsValue>(js_sys::Uint8Array::new(&buffer).to_vec())
        }
        .await;
        let name = url.rsplit('/').next().unwrap_or(&url).to_owned();
        match outcome {
            Ok(bytes) => deliver(Incoming::File { name, bytes }),
            Err(e) => deliver(Incoming::Error(format!("{url}: {}", js_text(&e)))),
        }
    });
}

/// The response headers the account code reads.
const READ_HEADERS: [&str; 6] = [
    "ETag",
    "X-Diagrove-Role",
    "X-Diagrove-Title",
    "Retry-After",
    "Location",
    "Content-Type",
];

/// Sends an account request with `fetch` and delivers the answer. The session
/// is the server's cookie (same-origin credentials); nothing is stored here.
fn send(id: u64, request: api::Request) {
    wasm_bindgen_futures::spawn_local(async move {
        let response = fetch(&request)
            .await
            .unwrap_or_else(|_| api::Response::unreachable());
        deliver(Incoming::Http { id, response });
    });
}

/// Sends a request of live editing and delivers the answer.
fn send_live(id: u64, request: api::Request) {
    wasm_bindgen_futures::spawn_local(async move {
        let response = fetch(&request)
            .await
            .unwrap_or_else(|_| api::Response::unreachable());
        deliver(Incoming::LiveHttp { id, response });
    });
}

struct Socket {
    serial: u64,
    ws: web_sys::WebSocket,
    _handlers: [Closure<dyn FnMut(JsValue)>; 3],
}

/// The sync socket's URL for a same-origin path: `ws:` or `wss:` as the page.
fn socket_url(path: &str) -> Option<String> {
    let location = web_sys::window()?.location();
    let scheme = if location.protocol().ok()? == "https:" {
        "wss:"
    } else {
        "ws:"
    };
    Some(format!("{scheme}//{}{path}", location.host().ok()?))
}

fn close_socket() {
    if let Some(socket) = SOCKET.with(|s| s.borrow_mut().take()) {
        socket.ws.set_onopen(None);
        socket.ws.set_onmessage(None);
        socket.ws.set_onclose(None);
        let _ = socket.ws.close_with_code(1000);
    }
}

fn open_socket(serial: u64, path: &str) {
    close_socket();
    let opened = socket_url(path).and_then(|url| {
        web_sys::WebSocket::new_with_str(&url, crate::live::protocol::SUBPROTOCOL).ok()
    });
    let Some(ws) = opened else {
        deliver(Incoming::SocketClosed(serial, 1006));
        return;
    };
    ws.set_binary_type(web_sys::BinaryType::Arraybuffer);
    let on_open =
        Closure::<dyn FnMut(JsValue)>::new(move |_| deliver(Incoming::SocketOpen(serial)));
    let on_message = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
        let Ok(event) = event.dyn_into::<web_sys::MessageEvent>() else {
            return;
        };
        let data = event.data();
        if let Some(text) = data.as_string() {
            deliver(Incoming::SocketText(serial, text));
        } else if let Ok(buffer) = data.dyn_into::<js_sys::ArrayBuffer>() {
            deliver(Incoming::SocketBinary(
                serial,
                js_sys::Uint8Array::new(&buffer).to_vec(),
            ));
        }
    });
    let on_close = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
        let code = event
            .dyn_into::<web_sys::CloseEvent>()
            .map_or(1006, |e| e.code());
        deliver(Incoming::SocketClosed(serial, code));
    });
    ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
    ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
    SOCKET.with(|s| {
        *s.borrow_mut() = Some(Socket {
            serial,
            ws,
            _handlers: [on_open, on_message, on_close],
        });
    });
}

fn with_socket(serial: u64, f: impl FnOnce(&web_sys::WebSocket)) {
    SOCKET.with(|s| {
        if let Some(socket) = s.borrow().as_ref().filter(|s| s.serial == serial) {
            f(&socket.ws);
        }
    });
}

fn run_socket_op(op: crate::live::SocketOp) {
    use crate::live::SocketOp;
    match op {
        SocketOp::Open { serial, path } => open_socket(serial, &path),
        SocketOp::Text { serial, text } => with_socket(serial, |ws| {
            let _ = ws.send_with_str(&text);
        }),
        SocketOp::Binary { serial, bytes } => with_socket(serial, |ws| {
            let _ = ws.send_with_u8_array(&bytes);
        }),
        SocketOp::Close { serial, code } => {
            let ours = SOCKET.with(|s| s.borrow().as_ref().is_some_and(|s| s.serial == serial));
            if ours {
                if let Some(socket) = SOCKET.with(|s| s.borrow_mut().take()) {
                    socket.ws.set_onopen(None);
                    socket.ws.set_onmessage(None);
                    socket.ws.set_onclose(None);
                    let _ = socket.ws.close_with_code(code);
                }
            }
        }
    }
}

/// Asks before leaving the page while updates are unacknowledged.
fn install_unload_guard() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let guard = Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(
        |event: web_sys::BeforeUnloadEvent| {
            if UNSAVED.with(std::cell::Cell::get) {
                event.prevent_default();
                event.set_return_value("Changes are not saved yet.");
            }
        },
    );
    let _ = window.add_event_listener_with_callback("beforeunload", guard.as_ref().unchecked_ref());
    guard.forget();
}

async fn fetch(request: &api::Request) -> Result<api::Response, JsValue> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let init = web_sys::RequestInit::new();
    init.set_method(request.method.as_str());
    init.set_credentials(web_sys::RequestCredentials::SameOrigin);
    init.set_redirect(web_sys::RequestRedirect::Follow);
    let headers = web_sys::Headers::new()?;
    for (name, value) in &request.headers {
        headers.append(name, value)?;
    }
    init.set_headers(&headers);
    if let Some(body) = &request.body {
        init.set_body(&JsValue::from_str(body));
    }
    let outgoing = web_sys::Request::new_with_str_and_init(&request.url, &init)?;
    let response: web_sys::Response = JsFuture::from(window.fetch_with_request(&outgoing))
        .await?
        .dyn_into()?;
    let mut read = Vec::new();
    for name in READ_HEADERS {
        if let Ok(Some(value)) = response.headers().get(name) {
            read.push((name.to_owned(), value));
        }
    }
    let buffer = JsFuture::from(response.array_buffer()?).await?;
    Ok(api::Response {
        status: response.status(),
        headers: read,
        body: js_sys::Uint8Array::new(&buffer).to_vec(),
    })
}

/// Hands bytes to the user as a file download.
fn download_bytes(name: &str, mime: &str, bytes: &[u8]) -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&array);
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let anchor: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    web_sys::Url::revoke_object_url(&url)
}

/// Hands `text` to the user as a file download named `name`.
fn download(name: &str, text: &str) -> Result<(), JsValue> {
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let parts = js_sys::Array::of1(&JsValue::from_str(text));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/xml");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let anchor: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    web_sys::Url::revoke_object_url(&url)
}

struct WebApp {
    shell: Shell,
    /// The latest frame capture, if one was asked for.
    capture: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

impl WebApp {
    fn script(&mut self, ctx: &egui::Context, line: &str) {
        let mut words = line.split_whitespace();
        let (Some(verb), arg) = (words.next(), words.next()) else {
            return;
        };
        let number = arg.and_then(|a| a.parse::<f64>().ok());
        let editor = &mut self.shell.editor;
        match (verb, arg) {
            ("open-url", Some(url)) => open_url(url.to_owned()),
            ("synth", _) => {
                let cells = number.unwrap_or(100.0).clamp(1.0, 50_000.0) as usize;
                editor.apply(Command::Open {
                    name: format!("synthetic-{cells}.drawio"),
                    bytes: diagrove_robust::synth::diagram(cells).into_bytes(),
                });
            }
            ("page", _) => editor.apply(Command::SetPage(number.unwrap_or(1.0) as usize - 1)),
            ("zoom", _) => editor.apply(Command::SetZoom(number.unwrap_or(1.0))),
            ("fit", _) => editor.apply(Command::Fit),
            ("reset", _) => editor.apply(Command::ResetView),
            ("select-all", _) => editor.apply(Command::SelectAll),
            ("select", Some(_)) => editor.apply(Command::SelectElements(
                line.split_whitespace().skip(1).map(str::to_owned).collect(),
            )),
            ("undo", _) => editor.apply(Command::Undo),
            ("redo", _) => editor.apply(Command::Redo),
            ("save", _) => self.shell.save(),
            ("select-none", _) => editor.apply(Command::SelectNone),
            ("zoom-selection", _) => editor.apply(Command::ZoomToSelection),
            ("theme", Some("dark")) => editor.apply(Command::SetTheme(ThemeChoice::Dark)),
            ("theme", Some("light")) => editor.apply(Command::SetTheme(ThemeChoice::Light)),
            ("grid", Some(state)) => {
                if editor.grid != (state == "on") {
                    editor.apply(Command::ToggleGrid);
                }
            }
            ("panels", Some(state)) => {
                let want = state == "on";
                if editor.show_shapes != want {
                    editor.apply(Command::TogglePanel(Panel::Shapes));
                }
                if editor.show_format != want {
                    editor.apply(Command::TogglePanel(Panel::Format));
                }
                if !want && editor.show_notes {
                    editor.apply(Command::TogglePanel(Panel::Notes));
                }
            }
            ("notes", _) => editor.apply(Command::TogglePanel(Panel::Notes)),
            ("dismiss-error", _) => editor.apply(Command::DismissError),
            ("bench", Some(kind)) => self.shell.start_bench(kind),
            // Live Mermaid blocks, for the browser checks.
            ("mermaid", Some(what)) => match (what, words.next()) {
                ("insert", _) => editor.apply(Command::InsertMermaid),
                ("open", Some(id)) => {
                    editor.apply(Command::SelectElements(vec![id.to_owned()]));
                    editor.apply(Command::OpenSource);
                }
                ("close", _) => editor.apply(Command::CloseSource),
                ("detach", _) => editor.apply(Command::Detach),
                _ => {}
            },
            // Live editing, for the browser checks.
            ("live", Some(what)) => {
                let live = &mut self.shell.live;
                let rest = line
                    .split_whitespace()
                    .skip(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                match what {
                    "history" => live.open_history(),
                    "name" => live.name_version(&rest),
                    "restore" => {
                        if let Ok(v) = rest.parse() {
                            live.restore_version(v);
                        }
                    }
                    "follow" => live.follow(Some(rest)),
                    "unfollow" => live.follow(None),
                    _ => {}
                }
            }
            // Account windows, for the browser checks and their screenshots.
            ("account", Some(what)) => {
                let account = &mut self.shell.account;
                let rest = line
                    .split_whitespace()
                    .skip(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                match what {
                    "sign-in" => account.windows.sign_in = true,
                    "documents" => {
                        account.windows.documents_tab = Some(crate::account::Scope::Owned);
                        account.show_documents();
                    }
                    "shared" => {
                        account.windows.documents_tab = Some(crate::account::Scope::Shared);
                        account.show_documents();
                    }
                    "open" => account.open_document(&rest),
                    "share" => account.show_share(),
                    "tokens" => account.show_tokens(),
                    "account" => account.show_account(),
                    "save-as" => {
                        if let Some(text) = editor.export() {
                            let position = editor.save_position();
                            account.save_as_new(&rest, text, position);
                        }
                    }
                    "rename" => account.rename(&rest),
                    "sign-in-with" => account.sign_in(&rest),
                    "sign-out" => account.sign_out(),
                    "reload-theirs" => account.reload_theirs(),
                    "save-copy" => account.save_mine_as_copy(),
                    "grant" => {
                        if let Some((email, role)) = rest.split_once(' ') {
                            account.add_grant(email, crate::account::api::Role::parse(role));
                        }
                    }
                    "link" => account.create_link(
                        crate::account::api::Role::parse(&rest),
                        crate::account::Expiry::Week,
                        crate::unix_now(),
                    ),
                    "token" => account.create_token(
                        &rest,
                        false,
                        None,
                        crate::account::Expiry::Month,
                        crate::unix_now(),
                    ),
                    "delete-email" => account.windows.delete_email = rest,
                    "delete-account" => {
                        let typed = account.windows.delete_email.clone();
                        account.delete_account(&typed);
                    }
                    "delete-document" => account.delete_document(&rest),
                    "revoke-token" => account.revoke_token(&rest),
                    "link-provider" => account.link_provider(&rest),
                    "revoke-link" => account.revoke_link(&rest),
                    "remove-grant" => account.remove_grant(&rest),
                    "change-grant" => {
                        if let Some((grant, role)) = rest.split_once(' ') {
                            account.change_grant(grant, crate::account::api::Role::parse(role));
                        }
                    }
                    "token-edit" => account.create_token(
                        &rest,
                        true,
                        None,
                        crate::account::Expiry::Month,
                        crate::unix_now(),
                    ),
                    "export" => account.export(),
                    "close" => {
                        let w = &mut account.windows;
                        (w.documents, w.share, w.tokens, w.account, w.sign_in) =
                            (false, false, false, false, false);
                    }
                    "dismiss" => account.notice = None,
                    _ => {}
                }
            }
            ("capture", _) => {
                let slot = self.capture.clone();
                let repaint = ctx.clone();
                if let Ok(mut held) = slot.lock() {
                    *held = None;
                }
                ctx.request_screenshot(move |image| {
                    if let Ok(mut held) = slot.lock() {
                        *held = Some(image);
                    }
                    repaint.request_repaint();
                });
            }
            _ => {}
        }
        // The effect of a script line shows in the next frame, so ask for one.
        ctx.request_repaint();
    }

    /// The part of the captured frame that shows the page's image, as PNG, with
    /// the position of that part inside the image: `(x, y, png)`.
    fn captured_image(&self) -> Option<(u32, u32, Vec<u8>)> {
        let frame = self.capture.lock().ok()?.clone()?;
        let stats = self.shell.canvas_stats();
        let [ix, iy, iw, ih] = stats.image_px?;
        let [cx, cy, cw, ch] = stats.canvas_px;
        let x0 = ix.max(cx).round().max(0.0);
        let y0 = iy.max(cy).round().max(0.0);
        let x1 = (ix + iw)
            .min(cx + cw)
            .min(frame.resolution()[0] as f64)
            .round();
        let y1 = (iy + ih)
            .min(cy + ch)
            .min(frame.resolution()[1] as f64)
            .round();
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut data = Vec::with_capacity(w * h * 4);
        for row in 0..h {
            let start = (y0 as usize + row) * frame.resolution()[0] + x0 as usize;
            for pixel in &frame.pixels()[start..start + w] {
                data.extend_from_slice(&pixel.to_array());
            }
        }
        let png = diagrove_render::Raster {
            width: w as u32,
            height: h as u32,
            data,
        }
        .encode_png()
        .ok()?;
        Some(((x0 - ix.round()) as u32, (y0 - iy.round()) as u32, png))
    }

    /// The account's state as JSON, for the browser checks.
    fn account_state(&self) -> String {
        let account = &self.shell.account;
        let opened = account.opened.as_ref().map(|o| {
            serde_json::json!({
                "id": o.id, "title": o.title, "role": o.role.as_str(),
                "version": o.version, "link": o.link,
            })
        });
        serde_json::json!({
            "server": format!("{:?}", account.server),
            "signed_in": account.me.as_ref().map(|m| m.email.clone()),
            "opened": opened,
            "conflict": account.conflict.is_some(),
            "notice": account.notice.as_ref().map(|n| n.text.clone()),
            "refused": account.refused,
            "owned": account.owned.len(),
            "shared": account.shared.len(),
            "grants": account.grants.iter().map(|g| serde_json::json!({
                "id": g.id, "who": g.who(), "role": g.role.as_str(), "pending": g.pending,
            })).collect::<Vec<_>>(),
            "links": account.links.len(),
            "link_list": account.links.iter().map(|l| serde_json::json!({
                "id": l.id, "url": l.url, "role": l.role.as_str(), "revoked": l.revoked,
            })).collect::<Vec<_>>(),
            "tokens": account.tokens.len(),
            "token_ids": account.tokens.iter().map(|t| t.id.clone()).collect::<Vec<_>>(),
            "owned_ids": account.owned.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
            "shared_ids": account.shared.iter().map(|d| d.id.clone()).collect::<Vec<_>>(),
            "identities": account.me.as_ref().map(|m| m.identities.len()),
            "new_token": account.new_token.is_some(),
            // Shown on screen once after creation; the browser checks use it to
            // call the API with the token and must not print it.
            "new_token_value": account.new_token.clone(),
            "read_only": self.shell.editor.is_read_only(),
            "sign_in_window": account.windows.sign_in,
            "busy": account.busy() || self.shell.live.busy(),
            "live": self.live_state(),
        })
        .to_string()
    }

    /// Live editing's state as JSON, for the browser checks.
    fn live_state(&self) -> serde_json::Value {
        let live = &self.shell.live;
        let now = crate::now_ms();
        serde_json::json!({
            "phase": format!("{:?}", live.phase()),
            "status": live.status(now).map(|s| format!("{s:?}")),
            // What the status bar says about the connection, word for word.
            "status_notice": live.status_text(now).map(|(text, _)| text),
            "unsaved": live.unsaved(),
            "peer": live.peer().map(|p| p.to_string()),
            "role": live.role.as_str(),
            "participants": live.participants.iter().map(|p| serde_json::json!({
                "session": p.session, "name": p.user.name, "kind": p.kind,
                "presence": p.presence.as_ref().map(|_| true),
            })).collect::<Vec<_>>(),
            "following": live.following,
            "stopped": live.stopped,
            "history": live.history.versions.iter().map(|v| serde_json::json!({
                "version": v.version, "kind": v.kind, "name": v.name,
            })).collect::<Vec<_>>(),
            "history_open": live.history.open,
        })
    }

    fn state(&mut self) -> String {
        let stats = self.shell.canvas_stats();
        let frames = self.shell.frames();
        let backend = self.shell.backend.clone();
        let bench_running = self.shell.bench.is_some();
        let account = self.account_state();
        let editor = &mut self.shell.editor;
        let quote = |s: &str| {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push('"');
            out
        };
        let list = |items: Vec<String>| format!("[{}]", items.join(","));
        let rect = |r: Option<[f64; 4]>| {
            r.map_or_else(
                || "null".to_owned(),
                |r| format!("[{},{},{},{}]", r[0], r[1], r[2], r[3]),
            )
        };
        let notes = editor.view().map_or(0, |v| v.scene.notes.len());
        // What the Notes panel lists about the opened file and pasted drawings.
        let warnings = list(editor.import_warnings().iter().map(|w| quote(w)).collect());
        // What the Notes panel says of the last Excalidraw export of the document.
        let exported = editor.export_notes().map_or("null".to_owned(), |notes| {
            format!(
                "{{\"message\":{},\"notes\":{}}}",
                quote(crate::text::EXCALIDRAW_NOT_LOSSLESS),
                list(notes.iter().map(|n| quote(n)).collect()),
            )
        });
        // Hover arrows and the handles of the selected edge, as page rectangles and
        // points, for the browser checks.
        let arrows = list(
            editor
                .hover_state()
                .arrows
                .iter()
                .flat_map(|(_, a)| a.iter())
                .map(|(_, r)| rect(Some([r.x, r.y, r.width, r.height])))
                .collect(),
        );
        let bends = list(
            editor
                .edge_handles()
                .map(|h| {
                    h.bends
                        .iter()
                        .map(|(p, _)| format!("[{},{}]", p.x, p.y))
                        .collect()
                })
                .unwrap_or_default(),
        );
        let bounds = editor.view().map(|v| v.bounds);
        // The source panel of a live Mermaid block (06-mermaid, "Editor").
        let panel = editor.source_panel();
        let mermaid = format!(
            "{{\"block\":{},\"open\":{},\"error\":{}}}",
            panel.as_ref().map_or("null".to_owned(), |p| quote(p.id)),
            panel.is_some(),
            panel
                .as_ref()
                .and_then(|p| p.error)
                .map_or("null".to_owned(), quote),
        );
        let badges = list(editor.stale_blocks().iter().map(|s| quote(s)).collect());
        // Where the entries of the open menus and the controls of the source panel
        // are, in points from the page's corner.
        let places = &self.shell.source.places;
        let targets = list(
            self.shell
                .targets
                .iter()
                .map(|(name, r)| (name.as_str(), *r))
                .chain(
                    [
                        ("source:editor", places.editor),
                        ("source:close", places.close),
                        ("source:save", places.save),
                    ]
                    .into_iter()
                    .filter_map(|(name, r)| Some((name, r?))),
                )
                .map(|(name, r)| {
                    format!(
                        "[{},{},{},{},{}]",
                        quote(name),
                        r.min.x,
                        r.min.y,
                        r.width(),
                        r.height()
                    )
                })
                .collect(),
        );
        let ppp = CONTEXT.with(|ctx| {
            ctx.borrow()
                .as_ref()
                .map_or(1.0, |c| f64::from(c.pixels_per_point()))
        });
        format!(
            "{{\"dirty\":{},\"can_undo\":{},\"can_redo\":{},\"stale\":{},\"dragging\":{},\"ppp\":{},\"document\":{},\"pages\":{},\"page\":{},\"zoom\":{},\"origin\":[{},{}],\
             \"selection\":{},\"hover\":{},\"error\":{},\"notes\":{},\"bounds\":{},\
             \"image_px\":{},\"canvas_px\":{},\"scale\":{},\"tiles\":{},\"missing\":{},\
             \"background\":{},\"frames\":{},\"backend\":{},\"bench_running\":{},\
             \"captured\":{},\"grid\":{},\"panels\":[{},{},{}],\"arrows\":{},\"bends\":{},\"mermaid\":{},\"badges\":{},\"targets\":{},\"account\":{},\"warnings\":{},\"excalidraw_export\":{}}}",
            editor.is_dirty(),
            editor.can_undo(),
            editor.can_redo(),
            stats.stale,
            editor.is_editing(),
            ppp,
            editor.document_name().map_or("null".to_owned(), quote),
            list(editor.page_names().iter().map(|n| quote(n)).collect()),
            editor.page_index() + 1,
            editor.viewport.zoom,
            editor.viewport.origin.x,
            editor.viewport.origin.y,
            list(editor.selection().iter().map(|s| quote(s)).collect()),
            editor.hover().map_or("null".to_owned(), quote),
            editor.error().map_or("null".to_owned(), quote),
            notes,
            rect(bounds.map(|b| [b.x, b.y, b.width, b.height])),
            rect(stats.image_px),
            rect(Some(stats.canvas_px)),
            stats.scale,
            stats.tiles,
            stats.update.missing,
            stats.update.background,
            frames,
            quote(&backend),
            bench_running,
            self.capture.lock().is_ok_and(|c| c.is_some()),
            editor.grid,
            editor.show_shapes,
            editor.show_format,
            editor.show_notes,
            arrows,
            bends,
            mermaid,
            badges,
            targets,
            account,
            warnings,
            exported,
        )
    }
}

impl eframe::App for WebApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        for item in INBOX.with(|inbox| std::mem::take(&mut *inbox.borrow_mut())) {
            match item {
                Incoming::File { name, bytes } => self.shell.open_local(name, bytes),
                Incoming::Http { id, response } => self.shell.account.receive(id, response),
                Incoming::LiveHttp { id, response } => {
                    let shell = &mut self.shell;
                    shell
                        .live
                        .receive(&mut shell.editor, id, response, crate::now_ms());
                }
                Incoming::SocketOpen(serial) => {
                    let shell = &mut self.shell;
                    shell
                        .live
                        .socket_opened(&shell.editor, serial, crate::now_ms());
                }
                Incoming::SocketText(serial, text) => {
                    let shell = &mut self.shell;
                    shell
                        .live
                        .socket_text(&mut shell.editor, serial, &text, crate::now_ms());
                }
                Incoming::SocketBinary(serial, bytes) => {
                    let shell = &mut self.shell;
                    shell
                        .live
                        .socket_binary(&mut shell.editor, serial, &bytes, crate::now_ms());
                }
                Incoming::SocketClosed(serial, code) => {
                    let shell = &mut self.shell;
                    shell
                        .live
                        .socket_closed(&mut shell.editor, serial, code, crate::now_ms());
                }
                Incoming::Error(message) => {
                    // An unreadable file is reported the same way as a malformed one.
                    self.shell.editor.apply(Command::Open {
                        name: message,
                        bytes: Vec::new(),
                    });
                }
                Incoming::Script(line) => self.script(&ctx, &line),
                Incoming::Paste(text) => self.shell.paste_text(text),
            }
        }
        self.shell.ui(ui);
        let requests = std::mem::take(&mut self.shell.requests);
        if requests.open_file {
            pick_file();
        }
        if let Some((name, text)) = &requests.save {
            if let Err(e) = download(name, text) {
                web_sys::console::error_1(&e);
            }
        }
        if let Some(file) = requests.dropped.as_ref().and_then(|f| f.web_file()) {
            read_file(file.clone());
        }
        if let Some((name, mime, bytes)) = &requests.download {
            if let Err(e) = download_bytes(name, mime, bytes) {
                web_sys::console::error_1(&e);
            }
        }
        if let Some(window) = web_sys::window() {
            if let Some(path) = &requests.address {
                if let Ok(history) = window.history() {
                    let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(path));
                }
            }
            if let Some(url) = &requests.navigate {
                let _ = window.location().assign(url);
            }
        }
        for (id, request) in self.shell.account.take_requests() {
            send(id, request);
        }
        // Answers that arrived this frame may have queued socket writes.
        self.shell.live_frame(&ctx, crate::now_ms());
        for (id, request) in self.shell.live.take_requests() {
            send_live(id, request);
        }
        for op in self.shell.live.take_socket_ops() {
            run_socket_op(op);
        }
        UNSAVED.with(|u| u.set(self.shell.live.is_live() && self.shell.live.unsaved() > 0));
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// The page's handle on the running editor.
#[wasm_bindgen]
pub struct WebHandle {
    runner: eframe::WebRunner,
}

impl Default for WebHandle {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WebHandle {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            runner: eframe::WebRunner::new(),
        }
    }

    /// Starts the editor on `canvas`. `renderer` may be `"webgl2"` to skip WebGPU
    /// even where it is available; anything else takes WebGPU when the browser has
    /// it and WebGL2 otherwise.
    pub async fn start(
        &self,
        canvas: web_sys::HtmlCanvasElement,
        renderer: Option<String>,
    ) -> Result<(), JsValue> {
        // Dithering adds noise to texture colours; the page must be shown as drawn.
        let mut options = eframe::WebOptions {
            dithering: false,
            ..Default::default()
        };
        if renderer.as_deref() == Some("webgl2") {
            if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) =
                &mut options.wgpu_options.wgpu_setup
            {
                setup.instance_descriptor.backends = wgpu::Backends::GL;
            }
        }
        self.runner
            .start(
                canvas,
                options,
                Box::new(|cc| {
                    crate::theme::install(&cc.egui_ctx);
                    CONTEXT.with(|ctx| *ctx.borrow_mut() = Some(cc.egui_ctx.clone()));
                    install_unload_guard();
                    let mut shell = Shell::new();
                    if let Some(location) = web_sys::window().map(|w| w.location()) {
                        let path = location.pathname().unwrap_or_else(|_| "/".into());
                        let query = location.search().unwrap_or_default();
                        shell.account.start(&path, &query);
                    }
                    if let Some(state) = &cc.wgpu_render_state {
                        let info = state.adapter.get_info();
                        shell.backend = match info.backend {
                            wgpu::Backend::BrowserWebGpu => "WebGPU".to_owned(),
                            wgpu::Backend::Gl => "WebGL2".to_owned(),
                            other => format!("{other:?}"),
                        };
                    }
                    Ok(Box::new(WebApp {
                        shell,
                        capture: Arc::new(Mutex::new(None)),
                    }))
                }),
            )
            .await
    }

    /// True if the editor stopped on a panic; `panic_message` says why.
    pub fn has_panicked(&self) -> bool {
        self.runner.has_panicked()
    }

    pub fn panic_message(&self) -> Option<String> {
        self.runner.panic_summary().map(|s| s.message())
    }

    /// Opens the bytes of a file under its name, as the open dialog and a drop
    /// do: a `.drawio` file or an Excalidraw scene.
    pub fn open(&self, name: String, bytes: Vec<u8>) {
        deliver(Incoming::File { name, bytes });
    }

    /// Pastes text onto the canvas, as a paste from the clipboard does while no
    /// text field has the keyboard.
    pub fn paste(&self, text: String) {
        deliver(Incoming::Paste(text));
    }

    /// The file types the open dialog offers.
    #[wasm_bindgen(js_name = openAccept)]
    pub fn open_accept(&self) -> String {
        crate::text::OPEN_ACCEPT.to_owned()
    }

    /// Runs one line of the check script (see `WebApp::script`).
    pub fn command(&self, line: String) {
        deliver(Incoming::Script(line));
    }

    /// The editor's state as JSON.
    pub fn state(&self) -> Option<String> {
        self.runner.app_mut::<WebApp>().map(|mut app| app.state())
    }

    /// The document as `.drawio` text, as Save would write it.
    pub fn export(&self) -> Option<String> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.shell.editor.export())
    }

    /// The page shown as a Mermaid flowchart source, as "Export structure as
    /// Mermaid" would write it.
    #[wasm_bindgen(js_name = mermaidExport)]
    pub fn mermaid_export(&self) -> Option<String> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.shell.mermaid_export())
            .map(|(_, text)| text)
    }

    /// What "Export as Excalidraw" would give for the page shown, as JSON:
    /// `{"name", "scene", "notes"}`, the scene being the file's text. Nothing is
    /// downloaded and nothing is shown.
    #[wasm_bindgen(js_name = excalidrawExport)]
    pub fn excalidraw_export(&self) -> Option<String> {
        let (name, exported) = self
            .runner
            .app_mut::<WebApp>()
            .and_then(|app| app.shell.excalidraw_export())?;
        Some(
            serde_json::json!({"name": name, "scene": exported.scene, "notes": exported.notes})
                .to_string(),
        )
    }

    /// What the last Save wrote.
    #[wasm_bindgen(js_name = lastSaved)]
    pub fn last_saved(&self) -> Option<String> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.shell.last_saved.clone())
    }

    /// Where an element is: `[x, y, width, height, rotation]`, the unrotated
    /// rectangle in page units and the rotation in degrees (for an edge, its
    /// bounding box and 0). The page's script turns that into a pointer position
    /// with `origin`, `zoom` and `canvas_px` of `state`.
    pub fn frame(&self, id: String) -> Option<Vec<f64>> {
        let mut app = self.runner.app_mut::<WebApp>()?;
        let view = app.shell.editor.view()?;
        let outline = view.hit.outline(&id)?;
        let (r, degrees) = outline.frame.unwrap_or((outline.bounds, 0.0));
        Some(vec![r.x, r.y, r.width, r.height, degrees])
    }

    /// The label of an element of the current page, as the document holds it (for
    /// a live Mermaid block, its source).
    pub fn label(&self, id: String) -> Option<String> {
        let app = self.runner.app_mut::<WebApp>()?;
        Some(app.shell.editor.page()?.get(&id)?.label.clone())
    }

    /// The shapes and edges of the current page as JSON, for the page's script to
    /// choose what to act on: `[{"id", "kind", "parent", "children", "edges",
    /// "frame": [x, y, w, h, rotation]}]`. Elements that paint nothing are left out.
    pub fn cells(&self) -> Option<String> {
        let mut app = self.runner.app_mut::<WebApp>()?;
        let view = app.shell.editor.view()?;
        let page = app.shell.editor.page()?;
        let mut out = Vec::new();
        for e in page.elements() {
            let Some(outline) = view.hit.outline(&e.id) else {
                continue;
            };
            let (r, degrees) = outline.frame.unwrap_or((outline.bounds, 0.0));
            let text = |s: &str| format!("{s:?}");
            out.push(format!(
                "{{\"id\":{},\"kind\":\"{}\",\"parent\":{},\"children\":{},\"edges\":{},\"frame\":[{},{},{},{},{}]}}",
                text(&e.id),
                if e.kind == diagrove_model::ElementKind::Edge { "edge" } else { "shape" },
                text(e.parent.as_deref().unwrap_or("")),
                view.index.children(&e.id).len(),
                view.index.edges(&e.id).len(),
                r.x,
                r.y,
                r.width,
                r.height,
                degrees
            ));
        }
        Some(format!("[{}]", out.join(",")))
    }

    /// The result of the last finished measurement as JSON.
    #[wasm_bindgen(js_name = benchResult)]
    pub fn bench_result(&self) -> Option<String> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.shell.bench_result.clone())
    }

    /// PNG of the page image as captured from the rendered frame by `capture`.
    #[wasm_bindgen(js_name = capturedPng)]
    pub fn captured_png(&self) -> Option<Vec<u8>> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.captured_image())
            .map(|(_, _, png)| png)
    }

    /// Where the captured part sits inside the page image: `[x, y]` in pixels.
    #[wasm_bindgen(js_name = capturedOffset)]
    pub fn captured_offset(&self) -> Option<Vec<u32>> {
        self.runner
            .app_mut::<WebApp>()
            .and_then(|app| app.captured_image())
            .map(|(x, y, _)| vec![x, y])
    }
}
