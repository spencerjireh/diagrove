//! The judge's browser: a cookie jar per host and port, manual redirects, the
//! CSRF header and `Origin` a real browser page would send, and a client
//! address of its own given to the server as `X-Forwarded-For`. Every answer
//! from the server goes past the leak scanner.

use std::sync::Arc;

use serde_json::Value;

use crate::http::{self, Response, Url};
use crate::judge::Recorder;

#[derive(Clone, Debug)]
pub struct Cookie {
    pub key: String,
    pub name: String,
    pub value: String,
    pub path: String,
}

#[derive(Clone)]
pub struct Browser {
    pub server: Url,
    pub ip: String,
    pub jar: Vec<Cookie>,
    /// The `csrf` value from `GET /api/me`, sent on state-changing requests.
    pub csrf: Option<String>,
    pub send_csrf: bool,
    /// The `Origin` sent on state-changing requests; `None` sends none.
    pub origin: Option<String>,
    /// An agent token; when set, cookies are not sent.
    pub bearer: Option<String>,
    rec: Arc<Recorder>,
}

/// A body and its content type.
pub enum Body<'a> {
    None,
    Json(&'a Value),
    Xml(&'a [u8]),
    Raw(&'a [u8], &'a str),
}

impl Browser {
    pub fn new(server: &Url, ip: String, rec: Arc<Recorder>) -> Browser {
        Browser {
            server: server.clone(),
            ip,
            jar: Vec::new(),
            csrf: None,
            send_csrf: true,
            origin: Some(server.origin()),
            bearer: None,
            rec,
        }
    }

    /// A browser that presents only an agent token.
    pub fn agent(server: &Url, ip: String, rec: Arc<Recorder>, token: &str) -> Browser {
        let mut b = Browser::new(server, ip, rec);
        b.bearer = Some(token.to_owned());
        b.origin = None;
        b.send_csrf = false;
        b
    }

    pub fn set_cookie(&mut self, url: &Url, name: &str, value: &str) {
        let key = url.key();
        self.jar.retain(|c| !(c.key == key && c.name == name));
        self.jar.push(Cookie {
            key,
            name: name.to_owned(),
            value: value.to_owned(),
            path: "/".to_owned(),
        });
    }

    pub fn cookie(&self, name: &str) -> Option<String> {
        let key = self.server.key();
        self.jar
            .iter()
            .find(|c| c.key == key && c.name == name)
            .map(|c| c.value.clone())
    }

    pub fn session(&self) -> Option<String> {
        self.cookie("diagrove_session")
    }

    fn store(&mut self, url: &Url, resp: &Response) {
        let key = url.key();
        for raw in resp.headers_named("set-cookie") {
            let mut parts = raw.split(';');
            let Some((name, value)) = parts.next().and_then(|p| p.trim().split_once('=')) else {
                continue;
            };
            let mut path = "/".to_owned();
            let mut remove = value.is_empty();
            for attr in parts {
                let attr = attr.trim();
                let lower = attr.to_ascii_lowercase();
                if let Some(p) = attr
                    .strip_prefix("Path=")
                    .or_else(|| attr.strip_prefix("path="))
                {
                    path = p.to_owned();
                }
                if lower == "max-age=0" || lower.starts_with("max-age=-") {
                    remove = true;
                }
                if lower.starts_with("expires=") && lower.contains("1970") {
                    remove = true;
                }
            }
            self.jar.retain(|c| !(c.key == key && c.name == name));
            if !remove {
                self.jar.push(Cookie {
                    key: key.clone(),
                    name: name.to_owned(),
                    value: value.to_owned(),
                    path,
                });
            }
        }
    }

    fn cookie_header(&self, url: &Url) -> Option<String> {
        let key = url.key();
        let path = url.path();
        let list: Vec<String> = self
            .jar
            .iter()
            .filter(|c| c.key == key && path.starts_with(c.path.trim_end_matches('/')))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect();
        (!list.is_empty()).then(|| list.join("; "))
    }

    /// Sends one request to a path on the server or to an absolute URL.
    pub fn send(
        &mut self,
        method: &str,
        target: &str,
        extra: &[(&str, &str)],
        body: Body,
    ) -> Response {
        let url = if target.starts_with('/') {
            self.server.with_target(target)
        } else {
            match Url::parse(target) {
                Some(u) => u,
                None => return failed(&format!("not a URL the judge can follow: {target}")),
            }
        };
        let to_server = url.key() == self.server.key();
        let mut headers: Vec<(String, String)> = Vec::new();
        if to_server {
            headers.push(("X-Forwarded-For".into(), self.ip.clone()));
        }
        if let Some(t) = &self.bearer {
            if to_server {
                headers.push(("Authorization".into(), format!("Bearer {t}")));
            }
        } else if let Some(c) = self.cookie_header(&url) {
            headers.push(("Cookie".into(), c));
        }
        let changing = !matches!(method, "GET" | "HEAD" | "OPTIONS");
        if to_server && changing && self.bearer.is_none() {
            if let (true, Some(c)) = (self.send_csrf, &self.csrf) {
                headers.push(("X-Diagrove-CSRF".into(), c.clone()));
            }
            if let Some(o) = &self.origin {
                headers.push(("Origin".into(), o.clone()));
            }
        }
        let bytes: Vec<u8> = match body {
            Body::None => Vec::new(),
            Body::Json(v) => {
                headers.push(("Content-Type".into(), "application/json".into()));
                v.to_string().into_bytes()
            }
            Body::Xml(b) => {
                headers.push(("Content-Type".into(), "application/xml".into()));
                b.to_vec()
            }
            Body::Raw(b, t) => {
                headers.push(("Content-Type".into(), t.to_owned()));
                b.to_vec()
            }
        };
        for (k, v) in extra {
            headers.retain(|(h, _)| !h.eq_ignore_ascii_case(k));
            headers.push(((*k).to_owned(), (*v).to_owned()));
        }
        let resp = match http::send(&url, method, &headers, &bytes) {
            Ok(r) => r,
            Err(e) => failed(&format!("{method} {}: {e}", url.to_string_full())),
        };
        if to_server {
            self.rec.scan_response(method, url.path(), &resp);
        }
        if self.bearer.is_none() {
            self.store(&url, &resp);
        }
        resp
    }

    pub fn get(&mut self, target: &str) -> Response {
        self.send("GET", target, &[], Body::None)
    }
    pub fn post(&mut self, target: &str, v: &Value) -> Response {
        self.send("POST", target, &[], Body::Json(v))
    }
    pub fn post_empty(&mut self, target: &str) -> Response {
        self.send("POST", target, &[], Body::None)
    }
    pub fn patch(&mut self, target: &str, v: &Value) -> Response {
        self.send("PATCH", target, &[], Body::Json(v))
    }
    pub fn put_json(&mut self, target: &str, v: &Value) -> Response {
        self.send("PUT", target, &[], Body::Json(v))
    }
    pub fn delete(&mut self, target: &str) -> Response {
        self.send("DELETE", target, &[], Body::None)
    }
    pub fn delete_json(&mut self, target: &str, v: &Value) -> Response {
        self.send("DELETE", target, &[], Body::Json(v))
    }

    /// Reads `/api/me` and keeps its `csrf`. Returns the body when signed in.
    pub fn me(&mut self) -> Option<Value> {
        let r = self.get("/api/me");
        if r.status != 200 {
            return None;
        }
        let v = r.json_body()?;
        if let Some(c) = v.get("csrf").and_then(Value::as_str) {
            self.csrf = Some(c.to_owned());
        }
        Some(v)
    }
}

/// A response standing for a request that got no answer.
pub fn failed(why: &str) -> Response {
    Response {
        status: 0,
        headers: Vec::new(),
        body: why.as_bytes().to_vec(),
    }
}
