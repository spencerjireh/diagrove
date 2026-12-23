//! The account code against a stub of the HTTP API contract (08), in memory:
//! no network. The stub keeps users, documents with versions, grants, links
//! and tokens, checks the CSRF header and `If-Match`, and answers in the
//! contract's error format.

use super::api::{decode_component, encode_header, query_value, Method, Request, Response, Role};
use super::*;

const SAMPLE: &str = r#"<mxfile><diagram id="p1" name="Page-1"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="A" style="rounded=0;" vertex="1" parent="1"><mxGeometry x="40" y="40" width="120" height="60" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

#[derive(Clone, Debug)]
struct Doc {
    id: String,
    title: String,
    owner: String,
    version: u64,
    text: String,
    grants: Vec<(String, String, Option<String>, Role)>, // id, email, user, role
    links: Vec<(String, Role, Option<String>, bool)>,    // id, role, expires, revoked
}

#[derive(Default)]
struct Stub {
    /// The signed-in user's email, or none.
    session: Option<String>,
    users: Vec<(String, String)>, // id, email
    docs: Vec<Doc>,
    tokens: Vec<serde_json::Value>,
    quota_documents: usize,
    /// Answer every request with 429 and this Retry-After.
    limited: Option<u64>,
    /// Every request seen, for assertions.
    seen: Vec<Request>,
    next: u64,
    disabled: bool,
}

fn error(status: u16, code: &str) -> Response {
    Response::new(
        status,
        serde_json::json!({"error": code, "message": code}).to_string(),
    )
}

fn json(status: u16, value: serde_json::Value) -> Response {
    Response::new(status, value.to_string()).with_header("Content-Type", "application/json")
}

impl Stub {
    fn new() -> Self {
        let mut stub = Stub {
            users: vec![
                ("u1".into(), "ann@example.com".into()),
                ("u2".into(), "bob@example.com".into()),
            ],
            quota_documents: 200,
            next: 100,
            ..Default::default()
        };
        stub.docs.push(Doc {
            id: "d1".into(),
            title: "Ann's plan".into(),
            owner: "u1".into(),
            version: 1,
            text: SAMPLE.into(),
            grants: vec![(
                "g1".into(),
                "bob@example.com".into(),
                Some("u2".into()),
                Role::Viewer,
            )],
            links: vec![("L1".into(), Role::Viewer, None, false)],
        });
        stub.docs.push(Doc {
            id: "d2".into(),
            title: "Bob's notes".into(),
            owner: "u2".into(),
            version: 4,
            text: SAMPLE.into(),
            grants: vec![(
                "g2".into(),
                "ann@example.com".into(),
                Some("u1".into()),
                Role::Editor,
            )],
            links: Vec::new(),
        });
        stub
    }

    fn signed_in(mut self, email: &str) -> Self {
        self.session = Some(email.into());
        self
    }

    fn user(&self) -> Option<(String, String)> {
        let email = self.session.as_ref()?;
        self.users.iter().find(|(_, e)| e == email).cloned()
    }

    fn csrf(&self) -> String {
        format!("csrf-{}", self.session.clone().unwrap_or_default())
    }

    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{}", self.next)
    }

    fn role(&self, doc: &Doc, user: &str) -> Option<Role> {
        if doc.owner == user {
            return Some(Role::Owner);
        }
        doc.grants
            .iter()
            .find(|g| g.2.as_deref() == Some(user))
            .map(|g| g.3)
    }

    fn meta(&self, doc: &Doc, role: Role) -> serde_json::Value {
        let owner = self.users.iter().find(|u| u.0 == doc.owner).unwrap();
        serde_json::json!({
            "id": doc.id, "title": doc.title, "owner": {"id": owner.0, "name": owner.1},
            "role": role.as_str(), "version": doc.version, "updated_at": "2026-12-20T10:00:00Z",
            "size": doc.text.len(),
        })
    }

    fn handle(&mut self, request: &Request) -> Response {
        self.seen.push(request.clone());
        if let Some(secs) = self.limited {
            return error(429, "rate_limited").with_header("Retry-After", secs.to_string());
        }
        let (path, query) = request
            .url
            .split_once('?')
            .unwrap_or((request.url.as_str(), ""));
        let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
        let method = request.method;
        // Anyone.
        match (method, parts.as_slice()) {
            (Method::Get, ["auth", "providers"]) => {
                return json(
                    200,
                    serde_json::json!([{"id": "github", "name": "GitHub"},
                                       {"id": "google", "name": "Google"}]),
                );
            }
            (Method::Get, ["api", "links", link, "document"]) => {
                return match self.docs.iter().find(|d| {
                    d.links
                        .iter()
                        .any(|l| l.0 == *link && !l.3 && l.1 == Role::Viewer)
                }) {
                    Some(doc) => Response::new(200, doc.text.clone())
                        .with_header("X-Diagrove-Title", encode_header(&doc.title)),
                    None => error(404, "not_found"),
                };
            }
            _ => {}
        }
        if self.disabled {
            return error(403, "disabled");
        }
        let Some((uid, email)) = self.user() else {
            return error(401, "unauthenticated");
        };
        if method != Method::Get && request.header_value("X-Diagrove-CSRF") != Some(&self.csrf()) {
            return error(403, "csrf");
        }
        match (method, parts.as_slice()) {
            (Method::Get, ["api", "me"]) => {
                let owned = self.docs.iter().filter(|d| d.owner == uid).count();
                json(
                    200,
                    serde_json::json!({
                        "id": uid, "email": email, "name": "Ann Lee", "avatar_url": null,
                        "admin": false, "csrf": self.csrf(),
                        "identities": [{"provider": "github", "email": email}],
                        "usage": {"documents": owned, "bytes": 1000},
                        "quota": {"documents": self.quota_documents, "bytes": 500_000_000},
                    }),
                )
            }
            (Method::Post, ["auth", "logout"]) => {
                self.session = None;
                Response::new(204, "")
            }
            (Method::Post, ["auth", provider, "link", "start"]) => json(
                200,
                serde_json::json!({"url": format!("https://{provider}.example/authorize")}),
            ),
            (Method::Get, ["api", "documents"]) => {
                let owned = query_value(query, "scope").as_deref() == Some("owned");
                let list: Vec<_> = self
                    .docs
                    .iter()
                    .filter_map(|d| {
                        let role = self.role(d, &uid)?;
                        (role.is_owner() == owned).then(|| self.meta(d, role))
                    })
                    .collect();
                json(200, serde_json::Value::Array(list))
            }
            (Method::Post, ["api", "documents"]) => {
                if self.docs.iter().filter(|d| d.owner == uid).count() >= self.quota_documents {
                    return error(413, "quota_exceeded");
                }
                let id = self.id("d");
                self.docs.push(Doc {
                    id: id.clone(),
                    title: decode_component(
                        &request
                            .header_value("X-Diagrove-Title")
                            .unwrap_or("")
                            .replace('+', "%2B"),
                    ),
                    owner: uid,
                    version: 1,
                    text: request.body.clone().unwrap_or_default(),
                    grants: Vec::new(),
                    links: Vec::new(),
                });
                json(201, serde_json::json!({"id": id, "version": 1}))
            }
            (_, ["api", "documents", id, rest @ ..]) => {
                let Some(index) = self.docs.iter().position(|d| d.id == *id) else {
                    return error(404, "not_found");
                };
                let Some(role) = self.role(&self.docs[index], &uid) else {
                    return error(404, "not_found");
                };
                self.document(request, index, role, rest)
            }
            (Method::Get, ["api", "tokens"]) => {
                json(200, serde_json::Value::Array(self.tokens.clone()))
            }
            (Method::Post, ["api", "tokens"]) => {
                let body: serde_json::Value =
                    serde_json::from_str(request.body.as_deref().unwrap_or("{}")).unwrap();
                let id = self.id("t");
                let token = serde_json::json!({
                    "id": id, "name": body["name"], "scope": body["scope"],
                    "documents": body["documents"], "created_at": "2026-12-20T10:00:00Z",
                    "last_used_at": null, "expires_at": body.get("expires_at"),
                });
                self.tokens.push(token.clone());
                let mut created = token;
                created["token"] = format!("dgv_secret{id}").into();
                json(201, created)
            }
            (Method::Delete, ["api", "tokens", id]) => {
                self.tokens.retain(|t| t["id"] != *id);
                Response::new(204, "")
            }
            (Method::Post, ["api", "me", "export"]) => {
                Response::new(200, b"PK\x03\x04zip".to_vec())
                    .with_header("Content-Type", "application/zip")
            }
            (Method::Delete, ["api", "me"]) => {
                let body: serde_json::Value =
                    serde_json::from_str(request.body.as_deref().unwrap_or("{}")).unwrap();
                if body["confirm_email"] != email.as_str() {
                    return error(422, "invalid");
                }
                self.disabled = true;
                self.session = None;
                Response::new(204, "")
            }
            _ => error(404, "not_found"),
        }
    }

    fn document(&mut self, request: &Request, index: usize, role: Role, rest: &[&str]) -> Response {
        let body = || -> serde_json::Value {
            serde_json::from_str(request.body.as_deref().unwrap_or("{}")).unwrap()
        };
        match (request.method, rest) {
            (Method::Get, []) => {
                let doc = &self.docs[index];
                Response::new(200, doc.text.clone())
                    .with_header("ETag", format!("\"{}\"", doc.version))
                    .with_header("X-Diagrove-Role", role.as_str())
                    .with_header("X-Diagrove-Title", encode_header(&doc.title))
            }
            (Method::Put, []) if role.can_edit() => {
                let Some(tag) = request.header_value("If-Match") else {
                    return error(428, "invalid");
                };
                let doc = &mut self.docs[index];
                if request.body.as_deref().is_some_and(|b| b.contains("HUGE")) {
                    return error(413, "too_large");
                }
                if tag.trim_matches('"') != doc.version.to_string() {
                    return json(
                        409,
                        serde_json::json!({"error": "conflict", "message": "stale",
                                           "current_version": doc.version}),
                    );
                }
                doc.version += 1;
                doc.text = request.body.clone().unwrap_or_default();
                json(200, serde_json::json!({"version": doc.version}))
            }
            (Method::Patch, []) if role.can_edit() => {
                self.docs[index].title = body()["title"].as_str().unwrap_or("").into();
                json(200, self.meta(&self.docs[index], role))
            }
            (Method::Delete, []) if role.is_owner() => {
                self.docs.remove(index);
                Response::new(204, "")
            }
            (Method::Get, ["grants"]) if role.can_edit() => {
                let list: Vec<_> = self.docs[index]
                    .grants
                    .iter()
                    .map(|g| self.grant(g))
                    .collect();
                json(200, serde_json::Value::Array(list))
            }
            (Method::Post, ["grants"]) if role.is_owner() => {
                let b = body();
                let email = b["email"].as_str().unwrap_or("").to_owned();
                let owner_email = self
                    .users
                    .iter()
                    .find(|u| u.0 == self.docs[index].owner)
                    .map(|u| u.1.clone());
                if owner_email.as_deref() == Some(email.as_str())
                    || self.docs[index].grants.iter().any(|g| g.1 == email)
                {
                    return error(409, "conflict");
                }
                let user = self
                    .users
                    .iter()
                    .find(|u| u.1 == email)
                    .map(|u| u.0.clone());
                let id = self.id("g");
                let grant = (
                    id,
                    email,
                    user,
                    Role::parse(b["role"].as_str().unwrap_or("")),
                );
                self.docs[index].grants.push(grant.clone());
                json(201, self.grant(&grant))
            }
            (Method::Patch, ["grants", grant]) if role.is_owner() => {
                let new = Role::parse(body()["role"].as_str().unwrap_or(""));
                let Some(g) = self.docs[index].grants.iter_mut().find(|g| g.0 == *grant) else {
                    return error(404, "not_found");
                };
                g.3 = new;
                let g = g.clone();
                json(200, self.grant(&g))
            }
            (Method::Delete, ["grants", grant]) if role.is_owner() => {
                self.docs[index].grants.retain(|g| g.0 != *grant);
                Response::new(204, "")
            }
            (Method::Get, ["links"]) if role.is_owner() => {
                let list: Vec<_> = self.docs[index]
                    .links
                    .iter()
                    .map(|l| {
                        serde_json::json!({"id": l.0, "url": format!("https://t.example/s/{}", l.0),
                                           "role": l.1.as_str(), "expires_at": l.2, "revoked": l.3})
                    })
                    .collect();
                json(200, serde_json::Value::Array(list))
            }
            (Method::Post, ["links"]) if role.is_owner() => {
                let b = body();
                let id = self.id("L");
                let link = (
                    id.clone(),
                    Role::parse(b["role"].as_str().unwrap_or("")),
                    b.get("expires_at")
                        .and_then(|e| e.as_str())
                        .map(str::to_owned),
                    false,
                );
                self.docs[index].links.push(link);
                json(
                    201,
                    serde_json::json!({"id": id, "url": format!("https://t.example/s/{id}"),
                                             "role": b["role"], "expires_at": b.get("expires_at"),
                                             "revoked": false}),
                )
            }
            (Method::Delete, ["links", link]) if role.is_owner() => {
                if let Some(l) = self.docs[index].links.iter_mut().find(|l| l.0 == *link) {
                    l.3 = true;
                }
                Response::new(204, "")
            }
            _ => error(403, "forbidden"),
        }
    }

    fn grant(&self, g: &(String, String, Option<String>, Role)) -> serde_json::Value {
        let user = g.2.as_ref().map(|u| {
            serde_json::json!({"id": u, "name": if u == "u2" { "Bob" } else { "Ann Lee" }, "email": g.1})
        });
        serde_json::json!({"id": g.0, "user": user, "email": g.1, "role": g.3.as_str(),
                           "pending": g.2.is_none()})
    }
}

/// Sends every queued request to the stub until none is left.
fn pump(account: &mut Account, stub: &mut Stub) {
    for _ in 0..50 {
        let requests = account.take_requests();
        if requests.is_empty() {
            return;
        }
        for (id, request) in requests {
            let response = stub.handle(&request);
            account.receive(id, response);
        }
    }
    panic!("requests never settled");
}

fn started(stub: &mut Stub, path: &str, query: &str) -> Account {
    let mut account = Account::new();
    account.start(path, query);
    pump(&mut account, stub);
    account
}

fn opened_effect(effects: &[Effect]) -> Option<(String, bool)> {
    effects.iter().find_map(|e| match e {
        Effect::Open {
            name, read_only, ..
        } => Some((name.clone(), *read_only)),
        _ => None,
    })
}

#[test]
fn without_a_server_every_account_feature_is_hidden() {
    let mut account = Account::new();
    account.start("/", "");
    assert!(!account.available());
    for (id, _) in account.take_requests() {
        // A static page: 404 with an HTML body, or no answer at all.
        let response = if id % 2 == 0 {
            Response::unreachable()
        } else {
            Response::new(404, "<html>not here</html>")
        };
        account.receive(id, response);
    }
    assert_eq!(account.server, Server::Absent);
    assert!(!account.available());
    assert!(account.notice.is_none(), "a missing server is not an error");
    // Saving is not the account's business: the caller downloads.
    assert!(!account.save(SAMPLE.into(), 0));
}

#[test]
fn signed_out_shows_providers_and_signs_in_back_to_this_page() {
    let mut stub = Stub::new();
    let account = started(&mut stub, "/", "doc=d1");
    assert_eq!(account.server, Server::Present);
    assert!(!account.signed_in());
    assert_eq!(account.providers.len(), 2);
    // The document needs sign-in: the sign-in window opens, in plain words.
    assert!(account.windows.sign_in);
    assert_eq!(
        account.sign_in_url("github"),
        "/auth/github/start?return_to=%2F%3Fdoc%3Dd1"
    );
    let mut account = account;
    account.take_effects();
    account.sign_in("google");
    assert_eq!(
        account.take_effects(),
        vec![Effect::Navigate(
            "/auth/google/start?return_to=%2F%3Fdoc%3Dd1".into()
        )]
    );
}

#[test]
fn the_refusal_page_says_why_in_plain_words() {
    let mut stub = Stub::new();
    let mut account = started(&mut stub, "/auth/refused", "?reason=domain_blocked");
    assert_eq!(
        account.refused.as_deref(),
        Some(api::refusal_words("domain_blocked").as_str())
    );
    assert!(account
        .take_effects()
        .contains(&Effect::SetAddress("/".into())));
}

#[test]
fn signed_in_lists_documents_and_quota() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    let me = account.me.clone().expect("signed in");
    assert_eq!(me.email, "ann@example.com");
    assert_eq!(me.quota.documents, 200);
    account.show_documents();
    pump(&mut account, &mut stub);
    assert_eq!(account.owned.len(), 1);
    assert_eq!(account.owned[0].title, "Ann's plan");
    assert_eq!(account.shared.len(), 1);
    assert_eq!(account.shared[0].role, Role::Editor);
    // GET requests carry no CSRF header; the stub would refuse others without it.
    assert!(stub
        .seen
        .iter()
        .filter(|r| r.method == Method::Get)
        .all(|r| r.header_value("X-Diagrove-CSRF").is_none()));
}

#[test]
fn open_save_and_version_flow() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.open_document("d1");
    pump(&mut account, &mut stub);
    let effects = account.take_effects();
    assert_eq!(opened_effect(&effects), Some(("Ann's plan".into(), false)));
    assert!(effects.contains(&Effect::SetAddress("/?doc=d1".into())));
    let opened = account.opened.clone().unwrap();
    assert_eq!((opened.role, opened.version.as_str()), (Role::Owner, "1"));

    assert!(account.save(SAMPLE.replace("A", "B"), 3));
    pump(&mut account, &mut stub);
    let put = stub.seen.iter().find(|r| r.method == Method::Put).unwrap();
    assert_eq!(put.header_value("If-Match"), Some("\"1\""));
    assert_eq!(
        put.header_value("X-Diagrove-CSRF"),
        Some("csrf-ann@example.com")
    );
    assert_eq!(put.header_value("Content-Type"), Some("application/xml"));
    assert_eq!(account.opened.as_ref().unwrap().version, "2");
    // A `PUT` save marks the position saved, then offers live editing.
    let effects = account.take_effects();
    let saved = effects.iter().position(|e| *e == Effect::MarkSavedAt(3));
    let live = effects.iter().position(|e| *e == Effect::GoLive);
    assert!(saved.is_some() && saved < live, "{effects:?}");
    assert!(stub.docs[0].text.contains("value=\"B\""));
}

#[test]
fn a_created_document_offers_live_editing_after_it_is_marked_saved() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.save_as_new("New plan", SAMPLE.to_owned(), 5);
    pump(&mut account, &mut stub);
    let effects = account.take_effects();
    let saved = effects.iter().position(|e| *e == Effect::MarkSavedAt(5));
    let live = effects.iter().position(|e| *e == Effect::GoLive);
    assert!(saved.is_some() && saved < live, "{effects:?}");
}

#[test]
fn a_viewer_opens_read_only_and_cannot_save() {
    let mut stub = Stub::new().signed_in("bob@example.com");
    let mut account = started(&mut stub, "/", "?doc=d1");
    let effects = account.take_effects();
    assert_eq!(opened_effect(&effects), Some(("Ann's plan".into(), true)));
    assert!(!account.opened.as_ref().unwrap().can_edit());
    assert!(account.save(SAMPLE.into(), 1), "handled, as a refusal");
    assert!(account.notice.as_ref().unwrap().error);
    assert!(account.take_requests().is_empty(), "nothing sent");
    // A viewer cannot see who has access.
    account.show_share();
    assert!(!account.windows.share);
}

#[test]
fn a_stale_save_offers_reload_or_a_copy() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.open_document("d1");
    pump(&mut account, &mut stub);
    // Someone else saves in between.
    stub.docs[0].version = 5;
    account.take_effects();
    account.save("mine".into(), 7);
    pump(&mut account, &mut stub);
    let conflict = account.conflict.clone().expect("conflict");
    assert_eq!(conflict.current_version.as_deref(), Some("5"));
    assert_eq!(conflict.text, "mine");
    assert!(!account
        .take_effects()
        .iter()
        .any(|e| matches!(e, Effect::MarkSavedAt(_))));

    // Save mine as a copy: a new document owned by me, the editor marked saved.
    account.save_mine_as_copy();
    pump(&mut account, &mut stub);
    let copy = stub.docs.last().unwrap();
    assert_eq!(copy.title, "Ann's plan (copy)");
    assert_eq!(copy.text, "mine");
    assert_eq!(stub.docs[0].version, 5, "theirs untouched");
    let effects = account.take_effects();
    assert!(effects.contains(&Effect::MarkSavedAt(7)));
    assert!(effects.contains(&Effect::Rename("Ann's plan (copy)".into())));
    assert_eq!(account.opened.as_ref().unwrap().id, copy.id);

    // Reload theirs instead, on a second conflict.
    account.open_document("d1");
    pump(&mut account, &mut stub);
    stub.docs[0].version = 6;
    account.save("again".into(), 8);
    pump(&mut account, &mut stub);
    assert!(account.conflict.is_some());
    account.take_effects();
    account.reload_theirs();
    pump(&mut account, &mut stub);
    assert!(account.conflict.is_none());
    assert!(opened_effect(&account.take_effects()).is_some());
    assert_eq!(account.opened.as_ref().unwrap().version, "6");
}

#[test]
fn quota_and_rate_limits_are_explained() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    stub.quota_documents = 1;
    let mut account = started(&mut stub, "/", "");
    let count = stub.docs.len();
    account.save_as_new("New", SAMPLE.into(), 0);
    pump(&mut account, &mut stub);
    assert_eq!(stub.docs.len(), count, "nothing created");
    let notice = account.notice.clone().unwrap();
    assert!(notice.error);
    assert!(notice.text.contains("limit"), "{}", notice.text);
    assert!(account.opened.is_none());

    stub.limited = Some(30);
    account.refresh_documents();
    pump(&mut account, &mut stub);
    assert_eq!(
        account.notice.as_ref().unwrap().text,
        "Too many requests. Try again in 30 seconds."
    );
}

#[test]
fn an_ended_session_asks_for_sign_in_and_keeps_the_document() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.open_document("d1");
    pump(&mut account, &mut stub);
    stub.session = None;
    account.save("x".into(), 1);
    pump(&mut account, &mut stub);
    assert!(!account.signed_in());
    assert!(account.windows.sign_in);
    assert!(account.opened.is_some(), "still the server document");
    assert_eq!(
        account.notice.as_ref().unwrap().text,
        Problem::Unauthenticated.words()
    );
}

#[test]
fn rename_and_delete() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "?doc=d1");
    account.take_effects();
    account.rename("  Better name ");
    pump(&mut account, &mut stub);
    assert_eq!(stub.docs[0].title, "Better name");
    assert_eq!(account.opened.as_ref().unwrap().title, "Better name");
    assert!(account
        .take_effects()
        .contains(&Effect::Rename("Better name".into())));

    account.delete_document("d1");
    pump(&mut account, &mut stub);
    assert!(stub.docs.iter().all(|d| d.id != "d1"));
    assert!(account.opened.is_none(), "now only a local copy");
    assert!(account
        .take_effects()
        .contains(&Effect::SetAddress("/".into())));

    // An editor cannot delete: the server says forbidden, shown in words.
    account.delete_document("d2");
    pump(&mut account, &mut stub);
    assert_eq!(
        account.notice.as_ref().unwrap().text,
        Problem::Forbidden.words()
    );
    assert_eq!(stub.docs.len(), 1);
}

#[test]
fn sharing_people_and_links() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "?doc=d1");
    account.show_share();
    pump(&mut account, &mut stub);
    assert!(account.windows.share);
    assert_eq!(account.grants.len(), 1);
    assert_eq!(account.links.len(), 1);

    account.add_grant("carol@example.com", Role::Editor);
    pump(&mut account, &mut stub);
    let carol = account
        .grants
        .iter()
        .find(|g| g.who() == "carol@example.com")
        .unwrap();
    assert!(carol.pending);
    assert_eq!(carol.role, Role::Editor);
    assert!(account.notice.as_ref().unwrap().text.contains("no account"));
    let carol = carol.id.clone();

    account.change_grant(&carol, Role::Viewer);
    pump(&mut account, &mut stub);
    assert_eq!(
        account.grants.iter().find(|g| g.id == carol).unwrap().role,
        Role::Viewer
    );
    account.remove_grant(&carol);
    pump(&mut account, &mut stub);
    assert_eq!(account.grants.len(), 1);

    account.add_grant("not an email", Role::Viewer);
    assert!(account.take_requests().is_empty());

    account.create_link(Role::Viewer, Expiry::Week, 0);
    pump(&mut account, &mut stub);
    assert_eq!(account.links.len(), 2);
    let made = account.links.last().unwrap().clone();
    assert_eq!(made.expires_at.as_deref(), Some("1970-01-08T00:00:00Z"));
    account.revoke_link(&made.id);
    pump(&mut account, &mut stub);
    assert!(
        account
            .links
            .iter()
            .find(|l| l.id == made.id)
            .unwrap()
            .revoked
    );
    account.take_effects();
    account.copy(&made.url);
    assert_eq!(account.take_effects(), vec![Effect::Copy(made.url.clone())]);
}

#[test]
fn an_editor_sees_who_has_access_but_no_links() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "?doc=d2");
    assert_eq!(account.opened.as_ref().unwrap().role, Role::Editor);
    stub.seen.clear();
    account.show_share();
    pump(&mut account, &mut stub);
    assert!(account.windows.share);
    assert_eq!(account.grants.len(), 1);
    assert!(stub.seen.iter().all(|r| !r.url.ends_with("/links")));
}

#[test]
fn a_view_link_opens_read_only_signed_out() {
    let mut stub = Stub::new();
    let mut account = started(&mut stub, "/s/L1", "");
    let effects = account.take_effects();
    assert_eq!(opened_effect(&effects), Some(("Ann's plan".into(), true)));
    let opened = account.opened.clone().unwrap();
    assert_eq!(opened.link.as_deref(), Some("L1"));
    assert!(!opened.can_edit());
    // A revoked or unknown link says so.
    let mut account = started(&mut stub, "/s/nope", "");
    assert!(account.opened.is_none());
    assert!(account.notice.take().unwrap().text.contains("link"));
}

#[test]
fn tokens_are_shown_once_and_revocable() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.show_tokens();
    pump(&mut account, &mut stub);
    assert!(account.tokens.is_empty());

    account.create_token("", true, None, Expiry::Never, 0);
    assert!(account.take_requests().is_empty(), "a name is needed");
    account.create_token("ci", true, Some(Vec::new()), Expiry::Never, 0);
    assert!(account.take_requests().is_empty(), "documents are needed");

    account.create_token("ci", false, Some(vec!["d1".into()]), Expiry::Month, 0);
    pump(&mut account, &mut stub);
    let post = stub
        .seen
        .iter()
        .find(|r| r.url == "/api/tokens" && r.method == Method::Post)
        .unwrap();
    let body: serde_json::Value = serde_json::from_str(post.body.as_deref().unwrap()).unwrap();
    assert_eq!(body["scope"], "read");
    assert_eq!(body["documents"], serde_json::json!(["d1"]));
    assert_eq!(body["expires_at"], "1970-01-31T00:00:00Z");
    assert!(account.new_token.as_deref().unwrap().starts_with("dgv_"));
    assert_eq!(account.tokens.len(), 1);
    // The list never has the secret.
    assert!(account.tokens[0].token.is_none());

    account.create_token("all", true, None, Expiry::Never, 0);
    pump(&mut account, &mut stub);
    let last = stub
        .seen
        .iter()
        .rev()
        .find(|r| r.method == Method::Post)
        .unwrap();
    let body: serde_json::Value = serde_json::from_str(last.body.as_deref().unwrap()).unwrap();
    assert!(body["documents"].is_null());
    assert!(body.get("expires_at").is_none());

    let id = account.tokens[0].id.clone();
    account.revoke_token(&id);
    pump(&mut account, &mut stub);
    assert_eq!(account.tokens.len(), 1);
    // Revoking another token keeps the new one on screen; revoking the new one
    // hides its secret.
    assert!(account.new_token.is_some());
    let id = account.tokens[0].id.clone();
    account.revoke_token(&id);
    pump(&mut account, &mut stub);
    assert!(account.tokens.is_empty());
    assert!(account.new_token.is_none());
}

#[test]
fn account_export_link_and_deletion() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    account.export();
    pump(&mut account, &mut stub);
    let effects = account.take_effects();
    assert!(effects.iter().any(|e| matches!(e,
        Effect::Download { name, mime, bytes }
            if name.ends_with(".zip") && mime == "application/zip" && bytes.starts_with(b"PK"))));

    account.link_provider("google");
    pump(&mut account, &mut stub);
    assert_eq!(
        account.take_effects(),
        vec![Effect::Navigate("https://google.example/authorize".into())]
    );
    // Linking comes back to this page.
    let start = stub
        .seen
        .iter()
        .rev()
        .find(|r| r.url.contains("/link/start"))
        .unwrap();
    assert_eq!(start.url, "/auth/google/link/start?return_to=%2F");

    assert!(!account.deletion_confirmed("someone@example.com"));
    account.delete_account("someone@example.com");
    assert!(account.take_requests().is_empty());
    assert!(account.deletion_confirmed(" ANN@example.com "));
    account.delete_account("ann@example.com");
    pump(&mut account, &mut stub);
    assert!(!account.signed_in());
    assert!(stub.disabled);
    assert!(account.notice.as_ref().unwrap().text.contains("30 days"));
}

#[test]
fn sign_out_leaves_a_local_copy() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "?doc=d1");
    account.sign_out();
    pump(&mut account, &mut stub);
    assert!(!account.signed_in());
    assert!(account.opened.is_none());
    let logout = stub.seen.iter().find(|r| r.url == "/auth/logout").unwrap();
    assert_eq!(
        logout.header_value("X-Diagrove-CSRF"),
        Some("csrf-ann@example.com")
    );
}

#[test]
fn a_disabled_account_is_signed_out_with_words() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "");
    stub.disabled = true;
    account.refresh_documents();
    pump(&mut account, &mut stub);
    assert!(!account.signed_in());
    assert_eq!(
        account.notice.as_ref().unwrap().text,
        Problem::Disabled.words()
    );
}

// ---- the shell: save follows the document's origin, read-only holds -----------

mod shell {
    use super::*;
    use crate::editor::Command;
    use crate::shell::Shell;

    fn pump_shell(shell: &mut Shell, stub: &mut Stub) {
        pump(&mut shell.account, stub);
        // Effects are applied at the start of a frame; do what that does.
        let ctx = egui::Context::default();
        shell.account_effects(&ctx);
        pump(&mut shell.account, stub);
        // Live editing asks whether the server has the sync route; this stub
        // has not, so saves stay `PUT`s.
        for _ in 0..5 {
            for (id, request) in shell.live.take_requests() {
                let response = stub.handle(&request);
                shell
                    .live
                    .receive(&mut shell.editor, id, response, crate::now_ms());
            }
            shell.live_frame(&ctx, crate::now_ms());
        }
    }

    #[test]
    fn save_follows_the_origin() {
        // A local file: a download.
        let mut shell = Shell::new();
        shell.open_local("local.drawio".into(), SAMPLE.as_bytes().to_vec());
        shell.save();
        assert!(shell.requests.save.take().is_some());
        assert!(shell.account.take_requests().is_empty());

        // A server document: a PUT, and no download.
        let mut stub = Stub::new().signed_in("ann@example.com");
        shell.account.start("/", "?doc=d1");
        pump_shell(&mut shell, &mut stub);
        assert_eq!(shell.editor.document_name(), Some("Ann's plan"));
        assert!(!shell.editor.is_read_only());
        shell.editor.apply(Command::SelectAll);
        shell.editor.apply(Command::Delete {
            include_edges: true,
        });
        assert!(shell.editor.is_dirty());
        shell.requests = Default::default();
        shell.save();
        assert!(shell.requests.save.is_none());
        pump_shell(&mut shell, &mut stub);
        assert!(
            !shell.editor.is_dirty(),
            "marked saved once the server said so"
        );
        assert_eq!(stub.docs[0].version, 2);

        // Download a copy leaves the server copy's state alone.
        shell.editor.apply(Command::Undo);
        shell.download();
        assert!(shell.requests.save.is_some());
        assert!(shell.editor.is_dirty());

        // Opening a local file forgets the server origin.
        shell.open_local("other.drawio".into(), SAMPLE.as_bytes().to_vec());
        assert!(shell.account.opened.is_none());
    }

    #[test]
    fn a_read_only_document_refuses_edits() {
        let mut stub = Stub::new().signed_in("bob@example.com");
        let mut shell = Shell::new();
        shell.account.start("/", "?doc=d1");
        pump_shell(&mut shell, &mut stub);
        assert!(shell.editor.is_read_only());
        shell.editor.apply(Command::SelectAll);
        assert!(
            !shell.editor.selection().is_empty(),
            "selecting still works"
        );
        shell.editor.apply(Command::Delete {
            include_edges: true,
        });
        shell.editor.apply(Command::Nudge {
            dx: 10.0,
            dy: 0.0,
            now_ms: 0.0,
        });
        assert!(!shell.editor.is_dirty());
        assert!(!shell.editor.can_undo());
        // A press on a shape selects it; dragging it moves nothing.
        let frame = shell.editor.view().unwrap().hit.bounds_of("a").unwrap();
        let at = frame.center();
        let mods = crate::edit::Mods::default();
        shell.editor.apply(Command::SelectNone);
        shell.editor.apply(Command::PointerDown { point: at, mods });
        assert_eq!(shell.editor.selection(), ["a".to_owned()]);
        let moved = diagrove_geom::Point::new(at.x + 80.0, at.y + 40.0);
        shell
            .editor
            .apply(Command::PointerMove { point: moved, mods });
        shell
            .editor
            .apply(Command::PointerUp { point: moved, mods });
        assert!(!shell.editor.is_dirty());
        assert!(shell.editor.edge_handles().is_none());
        // Opening a local file afterwards is editable again.
        shell.open_local("local.drawio".into(), SAMPLE.as_bytes().to_vec());
        assert!(!shell.editor.is_read_only());
    }
}

#[test]
fn an_edit_link_signs_in_and_returns_to_the_link() {
    let mut stub = Stub::new();
    let mut account = started(&mut stub, "/", "?signin=1&return_to=%2Fs%2FE9");
    assert!(account.windows.sign_in);
    assert!(account
        .take_effects()
        .contains(&Effect::SetAddress("/".into())));
    assert_eq!(
        account.sign_in_url("github"),
        "/auth/github/start?return_to=%2Fs%2FE9"
    );
    // Only a local path is a place to return to.
    let account = started(&mut stub, "/", "?signin=1&return_to=%2F%2Fevil.example");
    assert_eq!(
        account.sign_in_url("github"),
        "/auth/github/start?return_to=%2F"
    );
}

#[test]
fn titles_travel_percent_encoded() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    stub.docs[0].title = "Café plan, 50% done +1".into();
    let mut account = started(&mut stub, "/", "?doc=d1");
    assert_eq!(
        account.opened.as_ref().unwrap().title,
        "Café plan, 50% done +1"
    );
    account.save_as_new("Ünïcode + more", SAMPLE.into(), 0);
    pump(&mut account, &mut stub);
    let post = stub.seen.iter().find(|r| r.method == Method::Post).unwrap();
    assert_eq!(
        post.header_value("X-Diagrove-Title"),
        Some("%C3%9Cn%C3%AFcode + more")
    );
    assert_eq!(stub.docs.last().unwrap().title, "Ünïcode + more");
}

#[test]
fn too_large_and_duplicate_grants_have_their_own_words() {
    let mut stub = Stub::new().signed_in("ann@example.com");
    let mut account = started(&mut stub, "/", "?doc=d1");
    account.save("HUGE".into(), 1);
    pump(&mut account, &mut stub);
    assert_eq!(
        account.notice.as_ref().unwrap().text,
        Problem::TooLarge.words()
    );
    assert_eq!(stub.docs[0].version, 1);
    account.show_share();
    pump(&mut account, &mut stub);
    account.add_grant("bob@example.com", Role::Editor);
    pump(&mut account, &mut stub);
    assert!(account
        .notice
        .as_ref()
        .unwrap()
        .text
        .contains("already has access"));
    account.add_grant("ann@example.com", Role::Editor);
    pump(&mut account, &mut stub);
    assert!(account.notice.as_ref().unwrap().text.contains("owner"));
}
