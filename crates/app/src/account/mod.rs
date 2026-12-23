//! The editor's side of accounts (TRACKER M3-18): sign-in, documents on the
//! server, sharing, tokens and the account, against the HTTP API contract of
//! docs/specs/08-collaboration-and-server.md.
//!
//! [`Account`] is a state machine with no network of its own. Operations queue
//! [`api::Request`]s; the host sends them (`fetch` in the browser, a stub of the
//! contract in tests) and hands each [`api::Response`] back to
//! [`Account::receive`]. What the editor or the page must then do comes out as
//! [`Effect`]s. Without a server (the providers request fails) every account
//! feature stays hidden and the editor works on local files only.
//!
//! The session is the server's cookie; nothing here is stored in the browser.
//! State-changing requests carry `X-Diagrove-CSRF` from `GET /api/me`.

pub mod api;
pub mod ui;

use std::collections::{BTreeSet, HashMap};

use api::{
    encode_component, query_value, rfc3339, segment, DocumentMeta, Grant, Link, Me, Method,
    Problem, Provider, Request, Response, Role, Token,
};

/// Whether this page has a server behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    /// Not known yet: account features stay hidden.
    Unknown,
    /// No server (a static page, or the server did not answer): local files only.
    Absent,
    Present,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Owned,
    Shared,
}

impl Scope {
    fn as_str(self) -> &'static str {
        match self {
            Scope::Owned => "owned",
            Scope::Shared => "shared",
        }
    }
}

/// The server document open in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: String,
    pub title: String,
    pub role: Role,
    /// The version the editor's copy started from, sent as `If-Match`.
    pub version: String,
    /// Opened through this view link, signed in or not: read-only.
    pub link: Option<String>,
}

impl Opened {
    pub fn can_edit(&self) -> bool {
        self.link.is_none() && self.role.can_edit()
    }
}

/// A save refused because the server has a newer version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub id: String,
    pub title: String,
    /// What the editor tried to save.
    pub text: String,
    pub position: i64,
    pub current_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub error: bool,
    /// When it was first shown (`crate::now_ms`); information goes away by itself.
    pub shown_ms: Option<f64>,
}

/// What the editor or the page has to do after a response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Open these `.drawio` bytes under `name`.
    Open {
        name: String,
        bytes: Vec<u8>,
        read_only: bool,
    },
    /// The editor's document as it was at this edit position is saved.
    MarkSavedAt(i64),
    /// The document's shown name changed.
    Rename(String),
    /// Leave the page for this URL (sign-in at a provider).
    Navigate(String),
    /// Show this path and query in the address bar without loading it.
    SetAddress(String),
    /// Hand a file to the user.
    Download {
        name: String,
        mime: String,
        bytes: Vec<u8>,
    },
    /// Put text on the clipboard.
    Copy(String),
    /// The open server document was just created or saved with `PUT`: edit it
    /// live from here on if the server can and nothing has changed since.
    GoLive,
}

/// How long a link or token lasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Expiry {
    #[default]
    Never,
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl Expiry {
    pub const ALL: [Expiry; 6] = [
        Expiry::Never,
        Expiry::Day,
        Expiry::Week,
        Expiry::Month,
        Expiry::Quarter,
        Expiry::Year,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Expiry::Never => "Never expires",
            Expiry::Day => "1 day",
            Expiry::Week => "7 days",
            Expiry::Month => "30 days",
            Expiry::Quarter => "90 days",
            Expiry::Year => "1 year",
        }
    }

    fn days(self) -> Option<i64> {
        match self {
            Expiry::Never => None,
            Expiry::Day => Some(1),
            Expiry::Week => Some(7),
            Expiry::Month => Some(30),
            Expiry::Quarter => Some(90),
            Expiry::Year => Some(365),
        }
    }

    /// The `expires_at` value for a link or token made at `now` (Unix seconds).
    pub fn at(self, now: i64) -> Option<String> {
        self.days().map(|d| rfc3339(now + d * 86_400))
    }
}

/// Which account windows are open, and what is typed in them.
#[derive(Clone, Debug, Default)]
pub struct Windows {
    pub sign_in: bool,
    pub documents: bool,
    pub documents_tab: Option<Scope>,
    pub share: bool,
    pub tokens: bool,
    pub account: bool,
    /// The rename field, while the rename window is open.
    pub rename: Option<String>,
    /// The title field of "Save to my documents", while that window is open.
    pub save_as: Option<String>,
    /// A document (id, title) the owner asked to delete, awaiting confirmation.
    pub confirm_delete: Option<(String, String)>,
    pub grant_email: String,
    pub grant_role: Option<Role>,
    pub link_role: Option<Role>,
    pub link_expiry: Expiry,
    pub token_name: String,
    pub token_edit: bool,
    pub token_all: bool,
    pub token_documents: BTreeSet<String>,
    pub token_expiry: Expiry,
    pub delete_email: String,
}

/// What a request in flight was for.
#[derive(Clone, Debug)]
enum Pending {
    Providers,
    Me {
        first: bool,
    },
    List(Scope),
    Open {
        id: String,
    },
    OpenLink {
        link: String,
    },
    Create {
        title: String,
        position: i64,
    },
    Save {
        id: String,
        text: String,
        position: i64,
    },
    Rename {
        id: String,
    },
    Delete {
        id: String,
    },
    Grants {
        id: String,
    },
    GrantChange {
        id: String,
    },
    Links {
        id: String,
    },
    LinkChange {
        id: String,
    },
    Tokens,
    TokenCreate,
    TokenRevoke,
    Logout,
    LinkProvider,
    Export,
    DeleteAccount,
}

pub struct Account {
    pub server: Server,
    pub providers: Vec<Provider>,
    pub me: Option<Me>,
    pub owned: Vec<DocumentMeta>,
    pub shared: Vec<DocumentMeta>,
    pub opened: Option<Opened>,
    pub conflict: Option<Conflict>,
    pub grants: Vec<Grant>,
    pub links: Vec<Link>,
    pub tokens: Vec<Token>,
    /// A token just created: shown once, then gone.
    pub new_token: Option<String>,
    /// The id of the token in `new_token`, so revoking it also hides it.
    new_token_id: Option<String>,
    pub notice: Option<Notice>,
    /// Why the last sign-in was refused, in plain words.
    pub refused: Option<String>,
    pub windows: Windows,
    /// The page's path and query, the place to come back to after sign-in.
    path: String,
    outbox: Vec<(u64, Request)>,
    pending: HashMap<u64, Pending>,
    next: u64,
    effects: Vec<Effect>,
}

impl Default for Account {
    fn default() -> Self {
        Self::new()
    }
}

impl Account {
    pub fn new() -> Self {
        Self {
            server: Server::Unknown,
            providers: Vec::new(),
            me: None,
            owned: Vec::new(),
            shared: Vec::new(),
            opened: None,
            conflict: None,
            grants: Vec::new(),
            links: Vec::new(),
            tokens: Vec::new(),
            new_token: None,
            new_token_id: None,
            notice: None,
            refused: None,
            windows: Windows {
                token_all: true,
                ..Windows::default()
            },
            path: "/".to_owned(),
            outbox: Vec::new(),
            pending: HashMap::new(),
            next: 1,
            effects: Vec::new(),
        }
    }

    // ---- the host's side ---------------------------------------------------

    /// Requests to send, each with the id to pass back to `receive`.
    pub fn take_requests(&mut self) -> Vec<(u64, Request)> {
        std::mem::take(&mut self.outbox)
    }

    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// True while any request is in flight.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.outbox.is_empty()
    }

    /// Account features are shown only when a server answered.
    pub fn available(&self) -> bool {
        self.server == Server::Present
    }

    pub fn signed_in(&self) -> bool {
        self.me.is_some()
    }

    fn send(&mut self, what: Pending, mut request: Request) {
        if request.method != Method::Get {
            if let Some(me) = &self.me {
                request = request.header("X-Diagrove-CSRF", me.csrf.clone());
            }
        }
        let id = self.next;
        self.next += 1;
        self.pending.insert(id, what);
        self.outbox.push((id, request));
    }

    fn tell(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            error: false,
            shown_ms: None,
        });
    }

    fn warn(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            error: true,
            shown_ms: None,
        });
    }

    /// Starts with the page's location: asks for the providers and who is
    /// signed in, and acts on the paths the editor is served at
    /// (`/auth/refused?reason=`, `/s/{link}`, `?doc=<id>`).
    pub fn start(&mut self, path: &str, query: &str) {
        let query = query.trim_start_matches('?');
        self.path = if query.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{query}")
        };
        self.send(
            Pending::Providers,
            Request::new(Method::Get, "/auth/providers"),
        );
        self.send(
            Pending::Me { first: true },
            Request::new(Method::Get, "/api/me"),
        );
        if path == "/auth/refused" {
            let reason = query_value(query, "reason").unwrap_or_default();
            self.refused = Some(api::refusal_words(&reason));
            self.path = "/".to_owned();
            self.effects.push(Effect::SetAddress("/".to_owned()));
        } else if let Some(link) = path.strip_prefix("/s/").filter(|l| !l.is_empty()) {
            let link = link.trim_end_matches('/').to_owned();
            self.open_link(&link);
        } else if let Some(id) = query_value(query, "doc").filter(|d| !d.is_empty()) {
            self.open_document(&id);
        } else if query_value(query, "signin").as_deref() == Some("1") {
            // A signed-out visitor of an edit link: sign in, then back to the link.
            self.windows.sign_in = true;
            self.path = query_value(query, "return_to")
                .filter(|p| is_local_path(p))
                .unwrap_or_else(|| "/".to_owned());
            self.effects.push(Effect::SetAddress("/".to_owned()));
        }
    }

    /// The sign-in address for a provider, coming back to this page.
    pub fn sign_in_url(&self, provider: &str) -> String {
        format!(
            "/auth/{}/start?return_to={}",
            segment(provider),
            encode_component(&self.path)
        )
    }

    pub fn sign_in(&mut self, provider: &str) {
        let url = self.sign_in_url(provider);
        self.effects.push(Effect::Navigate(url));
    }

    pub fn sign_out(&mut self) {
        self.send(Pending::Logout, Request::new(Method::Post, "/auth/logout"));
    }

    /// Starts linking another provider's identity to this account, coming back
    /// to this page (and the document open on it) afterwards.
    pub fn link_provider(&mut self, provider: &str) {
        self.send(
            Pending::LinkProvider,
            Request::new(
                Method::Post,
                format!(
                    "/auth/{}/link/start?return_to={}",
                    segment(provider),
                    encode_component(&self.path)
                ),
            ),
        );
    }

    pub fn refresh_me(&mut self) {
        self.send(
            Pending::Me { first: false },
            Request::new(Method::Get, "/api/me"),
        );
    }

    pub fn refresh_documents(&mut self) {
        for scope in [Scope::Owned, Scope::Shared] {
            self.send(
                Pending::List(scope),
                Request::new(
                    Method::Get,
                    format!("/api/documents?scope={}", scope.as_str()),
                ),
            );
        }
    }

    pub fn show_documents(&mut self) {
        self.windows.documents = true;
        self.refresh_documents();
        self.refresh_me();
    }

    pub fn open_document(&mut self, id: &str) {
        self.send(
            Pending::Open { id: id.to_owned() },
            Request::new(Method::Get, format!("/api/documents/{}", segment(id))),
        );
    }

    pub fn open_link(&mut self, link: &str) {
        self.send(
            Pending::OpenLink {
                link: link.to_owned(),
            },
            Request::new(
                Method::Get,
                format!("/api/links/{}/document", segment(link)),
            ),
        );
    }

    /// The editor opened something that is not a server document.
    pub fn forget_opened(&mut self) {
        if self.opened.take().is_some() {
            self.conflict = None;
            self.windows.share = false;
            self.path = "/".to_owned();
            self.effects.push(Effect::SetAddress("/".to_owned()));
        }
    }

    /// Saves the editor's document to the server document it came from.
    /// Returns false when the document is not a server document (the caller
    /// then saves locally).
    pub fn save(&mut self, text: String, position: i64) -> bool {
        let Some(opened) = self.opened.clone() else {
            return false;
        };
        if !opened.can_edit() {
            self.warn(
                "You can view this document but not change it. Use \"Download a copy\", \
                 or \"Save to my documents\" when signed in, to keep your own copy.",
            );
            return true;
        }
        let request = Request::new(
            Method::Put,
            format!("/api/documents/{}", segment(&opened.id)),
        )
        .header("If-Match", format!("\"{}\"", opened.version))
        .drawio(text.clone());
        self.send(
            Pending::Save {
                id: opened.id,
                text,
                position,
            },
            request,
        );
        true
    }

    /// Saves the editor's document as a new document of the signed-in user.
    pub fn save_as_new(&mut self, title: &str, text: String, position: i64) {
        let title = title.trim();
        let title = if title.is_empty() { "Untitled" } else { title };
        let header = api::encode_header(title);
        self.send(
            Pending::Create {
                title: title.to_owned(),
                position,
            },
            Request::new(Method::Post, "/api/documents")
                .header("X-Diagrove-Title", header)
                .drawio(text),
        );
    }

    pub fn rename(&mut self, title: &str) {
        let Some(opened) = &self.opened else {
            return;
        };
        let id = opened.id.clone();
        self.send(
            Pending::Rename { id: id.clone() },
            Request::new(Method::Patch, format!("/api/documents/{}", segment(&id)))
                .json(serde_json::json!({ "title": title.trim() })),
        );
    }

    pub fn delete_document(&mut self, id: &str) {
        self.send(
            Pending::Delete { id: id.to_owned() },
            Request::new(Method::Delete, format!("/api/documents/{}", segment(id))),
        );
    }

    /// The conflict dialog: load the server's version, dropping the editor's.
    pub fn reload_theirs(&mut self) {
        if let Some(conflict) = self.conflict.take() {
            self.open_document(&conflict.id);
        }
    }

    /// The conflict dialog: keep the editor's version as a new document.
    pub fn save_mine_as_copy(&mut self) {
        if let Some(conflict) = self.conflict.take() {
            let title = format!("{} (copy)", conflict.title);
            self.save_as_new(&title, conflict.text, conflict.position);
        }
    }

    // ---- sharing -----------------------------------------------------------

    /// Opens the share dialog for the open document: who has access, and for
    /// the owner the links.
    pub fn show_share(&mut self) {
        let Some(opened) = self.opened.clone() else {
            return;
        };
        if !opened.can_edit() {
            return;
        }
        self.windows.share = true;
        self.grants.clear();
        self.links.clear();
        self.load_grants(&opened.id);
        if opened.role.is_owner() {
            self.load_links(&opened.id);
        }
    }

    fn load_grants(&mut self, id: &str) {
        self.send(
            Pending::Grants { id: id.to_owned() },
            Request::new(
                Method::Get,
                format!("/api/documents/{}/grants", segment(id)),
            ),
        );
    }

    fn load_links(&mut self, id: &str) {
        self.send(
            Pending::Links { id: id.to_owned() },
            Request::new(Method::Get, format!("/api/documents/{}/links", segment(id))),
        );
    }

    fn opened_id(&self) -> Option<String> {
        self.opened.as_ref().map(|o| o.id.clone())
    }

    pub fn add_grant(&mut self, email: &str, role: Role) {
        let Some(id) = self.opened_id() else { return };
        let email = email.trim();
        if !email.contains('@') {
            self.warn("Enter an email address.");
            return;
        }
        self.send(
            Pending::GrantChange { id: id.clone() },
            Request::new(
                Method::Post,
                format!("/api/documents/{}/grants", segment(&id)),
            )
            .json(serde_json::json!({ "email": email, "role": role.as_str() })),
        );
    }

    pub fn change_grant(&mut self, grant: &str, role: Role) {
        let Some(id) = self.opened_id() else { return };
        self.send(
            Pending::GrantChange { id: id.clone() },
            Request::new(
                Method::Patch,
                format!("/api/documents/{}/grants/{}", segment(&id), segment(grant)),
            )
            .json(serde_json::json!({ "role": role.as_str() })),
        );
    }

    pub fn remove_grant(&mut self, grant: &str) {
        let Some(id) = self.opened_id() else { return };
        self.send(
            Pending::GrantChange { id: id.clone() },
            Request::new(
                Method::Delete,
                format!("/api/documents/{}/grants/{}", segment(&id), segment(grant)),
            ),
        );
    }

    pub fn create_link(&mut self, role: Role, expiry: Expiry, now: i64) {
        let Some(id) = self.opened_id() else { return };
        let mut body = serde_json::json!({ "role": role.as_str() });
        if let Some(at) = expiry.at(now) {
            body["expires_at"] = at.into();
        }
        self.send(
            Pending::LinkChange { id: id.clone() },
            Request::new(
                Method::Post,
                format!("/api/documents/{}/links", segment(&id)),
            )
            .json(body),
        );
    }

    pub fn revoke_link(&mut self, link: &str) {
        let Some(id) = self.opened_id() else { return };
        self.send(
            Pending::LinkChange { id: id.clone() },
            Request::new(
                Method::Delete,
                format!("/api/documents/{}/links/{}", segment(&id), segment(link)),
            ),
        );
    }

    pub fn copy(&mut self, text: &str) {
        self.effects.push(Effect::Copy(text.to_owned()));
        self.tell("Copied to the clipboard.");
    }

    // ---- tokens and the account -------------------------------------------

    pub fn show_tokens(&mut self) {
        self.windows.tokens = true;
        self.new_token = None;
        self.send(Pending::Tokens, Request::new(Method::Get, "/api/tokens"));
        self.refresh_documents();
    }

    /// Creates a token; `documents` empty means all documents.
    pub fn create_token(
        &mut self,
        name: &str,
        edit: bool,
        documents: Option<Vec<String>>,
        expiry: Expiry,
        now: i64,
    ) {
        let name = name.trim();
        if name.is_empty() {
            self.warn("Give the token a name, so you know later what it is for.");
            return;
        }
        if documents.as_ref().is_some_and(Vec::is_empty) {
            self.warn("Choose at least one document, or allow all documents.");
            return;
        }
        let mut body = serde_json::json!({
            "name": name,
            "scope": if edit { "edit" } else { "read" },
            "documents": documents,
        });
        if let Some(at) = expiry.at(now) {
            body["expires_at"] = at.into();
        }
        self.send(
            Pending::TokenCreate,
            Request::new(Method::Post, "/api/tokens").json(body),
        );
    }

    pub fn revoke_token(&mut self, id: &str) {
        // A revoked token's secret is no use to anyone: stop showing it.
        if self.new_token_id.as_deref() == Some(id) {
            self.new_token = None;
            self.new_token_id = None;
        }
        self.send(
            Pending::TokenRevoke,
            Request::new(Method::Delete, format!("/api/tokens/{}", segment(id))),
        );
    }

    pub fn show_account(&mut self) {
        self.windows.account = true;
        self.windows.delete_email.clear();
        self.refresh_me();
    }

    pub fn export(&mut self) {
        self.send(
            Pending::Export,
            Request::new(Method::Post, "/api/me/export"),
        );
        self.tell("Preparing your export...");
    }

    /// True when `typed` confirms deleting the signed-in account.
    pub fn deletion_confirmed(&self, typed: &str) -> bool {
        self.me
            .as_ref()
            .is_some_and(|me| !me.email.is_empty() && typed.trim().eq_ignore_ascii_case(&me.email))
    }

    pub fn delete_account(&mut self, typed: &str) {
        if !self.deletion_confirmed(typed) {
            self.warn("Type your email address exactly to confirm.");
            return;
        }
        self.send(
            Pending::DeleteAccount,
            Request::new(Method::Delete, "/api/me")
                .json(serde_json::json!({ "confirm_email": typed.trim() })),
        );
    }

    // ---- responses ---------------------------------------------------------

    /// Handles the answer to request `id`.
    pub fn receive(&mut self, id: u64, response: Response) {
        let Some(what) = self.pending.remove(&id) else {
            return;
        };
        if !response.ok() {
            self.failed(what, &response);
            return;
        }
        match what {
            Pending::Providers => match response.parse::<Vec<Provider>>() {
                Some(providers) => {
                    self.server = Server::Present;
                    self.providers = providers;
                }
                None => self.server = Server::Absent,
            },
            Pending::Me { .. } => match response.parse::<Me>() {
                Some(me) => {
                    self.server = Server::Present;
                    self.me = Some(me);
                    if self.windows.sign_in {
                        self.windows.sign_in = false;
                    }
                }
                None => self.me = None,
            },
            Pending::List(scope) => {
                let list = response.parse::<Vec<DocumentMeta>>().unwrap_or_default();
                match scope {
                    Scope::Owned => self.owned = list,
                    Scope::Shared => self.shared = list,
                }
            }
            Pending::Open { id } => {
                let role = response
                    .header("X-Diagrove-Role")
                    .map_or(Role::Viewer, Role::parse);
                let title = response
                    .header("X-Diagrove-Title")
                    .map(header_text)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Untitled".to_owned());
                let version = response.header("ETag").map(etag).unwrap_or_default();
                self.opened = Some(Opened {
                    id: id.clone(),
                    title: title.clone(),
                    role,
                    version,
                    link: None,
                });
                self.conflict = None;
                self.windows.documents = false;
                self.path = format!("/?doc={}", encode_component(&id));
                self.effects.push(Effect::Open {
                    name: title,
                    bytes: response.body,
                    read_only: !role.can_edit(),
                });
                self.effects.push(Effect::SetAddress(self.path.clone()));
                if !role.can_edit() {
                    self.tell("You can view this document but not change it.");
                }
            }
            Pending::OpenLink { link } => {
                let title = response
                    .header("X-Diagrove-Title")
                    .map(header_text)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Shared diagram".to_owned());
                self.opened = Some(Opened {
                    id: String::new(),
                    title: title.clone(),
                    role: Role::Viewer,
                    version: String::new(),
                    link: Some(link),
                });
                self.effects.push(Effect::Open {
                    name: title,
                    bytes: response.body,
                    read_only: true,
                });
            }
            Pending::Create { title, position } => {
                let Some(created) = response.parse::<api::Created>() else {
                    self.warn("The server's answer could not be read.");
                    return;
                };
                self.opened = Some(Opened {
                    id: created.id.clone(),
                    title: title.clone(),
                    role: Role::Owner,
                    version: created.version,
                    link: None,
                });
                self.windows.save_as = None;
                self.path = format!("/?doc={}", encode_component(&created.id));
                self.effects.push(Effect::Rename(title.clone()));
                self.effects.push(Effect::MarkSavedAt(position));
                self.effects.push(Effect::SetAddress(self.path.clone()));
                self.effects.push(Effect::GoLive);
                self.tell(format!("Saved \"{title}\" to your documents."));
                self.refresh_me();
            }
            Pending::Save { id, position, .. } => {
                let Some(saved) = response.parse::<api::Saved>() else {
                    self.warn("The server's answer could not be read.");
                    return;
                };
                if let Some(opened) = self.opened.as_mut().filter(|o| o.id == id) {
                    opened.version = saved.version;
                    self.effects.push(Effect::MarkSavedAt(position));
                    self.effects.push(Effect::GoLive);
                    self.tell("Saved.");
                }
                self.refresh_me();
            }
            Pending::Rename { id } => {
                let title = response
                    .parse::<DocumentMeta>()
                    .map(|m| m.title)
                    .or_else(|| self.windows.rename.clone())
                    .unwrap_or_default();
                if let Some(opened) = self.opened.as_mut().filter(|o| o.id == id) {
                    opened.title = title.clone();
                    self.effects.push(Effect::Rename(title));
                }
                self.windows.rename = None;
            }
            Pending::Delete { id } => {
                self.windows.confirm_delete = None;
                self.owned.retain(|d| d.id != id);
                if self.opened.as_ref().is_some_and(|o| o.id == id) {
                    self.forget_opened();
                    self.tell(
                        "The document was deleted from the server. It is still open \
                         here; use \"Download a copy\" to keep it.",
                    );
                } else {
                    self.tell("The document was deleted.");
                }
                self.refresh_me();
            }
            Pending::Grants { id } => {
                if self.opened_id().as_deref() == Some(&id) {
                    self.grants = response.parse().unwrap_or_default();
                }
            }
            Pending::GrantChange { id } => {
                if let Some(grant) = response.parse::<Grant>() {
                    if grant.pending {
                        self.tell(format!(
                            "{} has no account here yet. They get access when they \
                             first sign in with that email.",
                            grant.who()
                        ));
                    }
                }
                self.windows.grant_email.clear();
                self.load_grants(&id);
            }
            Pending::Links { id } => {
                if self.opened_id().as_deref() == Some(&id) {
                    self.links = response.parse().unwrap_or_default();
                }
            }
            Pending::LinkChange { id } => self.load_links(&id),
            Pending::Tokens => self.tokens = response.parse().unwrap_or_default(),
            Pending::TokenCreate => {
                if let Some(token) = response.parse::<Token>() {
                    self.new_token = token.token.clone();
                    self.new_token_id = Some(token.id.clone());
                }
                self.windows.token_name.clear();
                self.windows.token_documents.clear();
                self.send(Pending::Tokens, Request::new(Method::Get, "/api/tokens"));
            }
            Pending::TokenRevoke => {
                self.send(Pending::Tokens, Request::new(Method::Get, "/api/tokens"));
            }
            Pending::Logout => self.signed_out(true),
            Pending::LinkProvider => {
                // Proposed contract change: the answer names the provider's URL,
                // since a fetch cannot follow the 302 itself.
                let url = response
                    .parse::<serde_json::Value>()
                    .and_then(|v| v.get("url").and_then(|u| u.as_str()).map(str::to_owned))
                    .or_else(|| response.header("Location").map(str::to_owned));
                match url {
                    Some(url) => self.effects.push(Effect::Navigate(url)),
                    None => self.warn("The server did not say where to sign in."),
                }
            }
            Pending::Export => {
                self.notice = None;
                self.effects.push(Effect::Download {
                    name: "diagrove-export.zip".to_owned(),
                    mime: "application/zip".to_owned(),
                    bytes: response.body,
                });
            }
            Pending::DeleteAccount => {
                self.signed_out(true);
                self.windows.account = false;
                self.tell(
                    "Your account is closed and you are signed out. Your documents will \
                     be deleted in 30 days.",
                );
            }
        }
    }

    /// Forgets the signed-in user. With `leave`, a server document that is open
    /// stays open only as a local copy; without (the session ran out), it keeps
    /// its origin so that saving again after signing in still works.
    fn signed_out(&mut self, leave: bool) {
        self.me = None;
        self.owned.clear();
        self.shared.clear();
        self.tokens.clear();
        self.grants.clear();
        self.links.clear();
        self.new_token = None;
        let windows = &mut self.windows;
        windows.documents = false;
        windows.share = false;
        windows.tokens = false;
        windows.account = false;
        // A server document stays open, but only as a local copy.
        if leave && self.opened.as_ref().is_some_and(|o| o.link.is_none()) {
            self.forget_opened();
        }
    }

    fn failed(&mut self, what: Pending, response: &Response) {
        let problem = Problem::of(response);
        match (&what, &problem) {
            // Without a server, every account feature stays hidden.
            (Pending::Providers, _) => {
                self.server = Server::Absent;
                return;
            }
            // Signed out is the normal answer for most visitors.
            (Pending::Me { first: true }, Problem::Unauthenticated) => {
                self.me = None;
                return;
            }
            (Pending::Me { .. }, Problem::Unreachable) => return,
            (Pending::Save { id, text, position }, Problem::Conflict { current_version }) => {
                let title = self
                    .opened
                    .as_ref()
                    .map(|o| o.title.clone())
                    .unwrap_or_default();
                self.notice = None;
                self.conflict = Some(Conflict {
                    id: id.clone(),
                    title,
                    text: text.clone(),
                    position: *position,
                    current_version: current_version.clone(),
                });
                return;
            }
            (Pending::Open { .. }, Problem::Unauthenticated) => {
                self.windows.sign_in = true;
                self.warn("This document needs you to sign in.");
                return;
            }
            (Pending::GrantChange { .. }, Problem::Conflict { .. }) => {
                self.warn("That person already has access to this document, or is its owner.");
                return;
            }
            (Pending::OpenLink { .. }, Problem::NotFound) => {
                self.warn("This link does not work: it may have expired or been revoked.");
                return;
            }
            _ => {}
        }
        if problem == Problem::Unauthenticated {
            self.signed_out(false);
            if self.available() {
                self.windows.sign_in = true;
            }
        }
        if problem == Problem::Disabled {
            self.signed_out(true);
        }
        self.warn(problem.words());
    }
}

/// True for a path on this site: `/x`, not `//host` or `/\\host`.
fn is_local_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.starts_with("/\\")
        && !path.chars().any(char::is_control)
}

/// The version inside an `ETag` value: `"7"` and `W/"7"` give `7`.
fn etag(value: &str) -> String {
    value
        .trim()
        .trim_start_matches("W/")
        .trim_matches('"')
        .to_owned()
}

/// A title header's text: percent-encoded UTF-8 (08, "Conventions"); a `+` is
/// a plus, not a space.
fn header_text(value: &str) -> String {
    api::decode_component(&value.replace('+', "%2B"))
}

#[cfg(test)]
mod tests;
