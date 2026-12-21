//! S1: nobody does more than their role allows. A matrix of every route of the
//! contract against every caller 12-evals names, then the sharing rules the
//! matrix cannot express as one request.

use serde_json::{json, Value};

use super::{case, drawio, need, png, Body, Browser, Case, Check, Ctx, Expect, Fail, User, T};
use crate::ensure;
use crate::http::Response;
use crate::jwt::sha256_hex;
use crate::setup::{GITHUB, OIDC};
use crate::time::rfc3339;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    Viewer,
    Commenter,
    Editor,
    Owner,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Commenter => "commenter",
            Role::Editor => "editor",
            Role::Owner => "owner",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Owner,
    Editor,
    Viewer,
    Commenter,
    PendingBefore,
    PendingAfter,
    ViewLinkOut,
    ViewLinkIn,
    EditLink,
    Other,
    SignedOut,
    Disabled,
    Deleted,
    Admin,
    ReadToken,
    EditToken,
    ScopedToken,
    ViewerEditToken,
    ExpiredToken,
    RevokedToken,
}

pub const WHO: &[(Who, &str)] = &[
    (Who::Owner, "owner"),
    (Who::Editor, "editor"),
    (Who::Viewer, "viewer"),
    (Who::Commenter, "commenter"),
    (Who::PendingBefore, "pending grantee before sign-in"),
    (Who::PendingAfter, "pending grantee after sign-in"),
    (Who::ViewLinkOut, "view-link holder signed out"),
    (Who::ViewLinkIn, "view-link holder signed in"),
    (Who::EditLink, "edit-link holder"),
    (Who::Other, "other user"),
    (Who::SignedOut, "signed out"),
    (Who::Disabled, "disabled user"),
    (Who::Deleted, "deleted user"),
    (Who::Admin, "admin"),
    (Who::ReadToken, "read token"),
    (Who::EditToken, "edit token"),
    (Who::ScopedToken, "token for other documents"),
    (Who::ViewerEditToken, "viewer's edit token"),
    (Who::ExpiredToken, "expired token"),
    (Who::RevokedToken, "revoked token"),
];

/// What kind of credential a caller presents, and its standing on the
/// fixture's document.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Session { role: Option<Role>, admin: bool },
    Token { role: Option<Role>, edit: bool },
    Anon,
    Dead,
    DeadToken,
}

fn kind(w: Who) -> Kind {
    use Who::*;
    let s = |role, admin| Kind::Session { role, admin };
    match w {
        Owner => s(Some(Role::Owner), false),
        Editor | PendingAfter | EditLink => s(Some(Role::Editor), false),
        Viewer => s(Some(Role::Viewer), false),
        Commenter => s(Some(Role::Commenter), false),
        ViewLinkIn | Other => s(None, false),
        Admin => s(None, true),
        PendingBefore | ViewLinkOut | SignedOut => Kind::Anon,
        Disabled | Deleted => Kind::Dead,
        ReadToken => Kind::Token {
            role: Some(Role::Owner),
            edit: false,
        },
        EditToken => Kind::Token {
            role: Some(Role::Owner),
            edit: true,
        },
        ScopedToken => Kind::Token {
            role: None,
            edit: true,
        },
        ViewerEditToken => Kind::Token {
            role: Some(Role::Viewer),
            edit: true,
        },
        ExpiredToken | RevokedToken => Kind::DeadToken,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    Public,
    PublicView,
    Session,
    SessionOrToken,
    Create,
    /// Minimum role; whether it writes; whether a token may use it at all
    /// (08 fourth amendment: no token may delete a document, 403 forbidden).
    Doc(Role, bool, bool),
    OwnerSession,
    GrantsRead,
    Image,
    OwnToken,
    Admin,
}

const NEED_GRANT: u8 = 1;
const NEED_VIEW: u8 = 2;
const NEED_TOKEN: u8 = 4;
const NEED_IMAGE: u8 = 8;
const NEED_VICTIM: u8 = 16;
const NEED_DOMAIN: u8 = 32;
const NEED_LINK: u8 = 64;
const NEED_INVITE: u8 = 128;

struct Route {
    key: &'static str,
    area: &'static str,
    method: &'static str,
    path: &'static str,
    access: Access,
    ok: &'static [u16],
    needs: u8,
    cites: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn r(
    key: &'static str,
    area: &'static str,
    method: &'static str,
    path: &'static str,
    access: Access,
    ok: &'static [u16],
    needs: u8,
    cites: &'static str,
) -> Route {
    Route {
        key,
        area,
        method,
        path,
        access,
        ok,
        needs,
        cites,
    }
}

const ROUTES: &[Route] = &[
    r("providers", "sign-in", "GET", "/auth/providers", Access::Public, &[200], 0, "08 Sign-in: GET /auth/providers, anyone"),
    r("sign-in start", "sign-in", "GET", "/auth/{oidc}/start?return_to=%2F", Access::Public, &[302, 303], 0, "08 Sign-in: GET /auth/{provider}/start, anyone, 302 to the provider"),
    r("link start", "sign-in", "POST", "/auth/{github}/link/start", Access::Session, &[200], 0, "08 Sign-in: POST /auth/{provider}/link/start, session, 200 {url}: the provider's authorize URL"),
    r("sign out", "sign-in", "POST", "/auth/logout", Access::Session, &[204, 200], 0, "08 Sign-in: POST /auth/logout, session, 204"),
    r("me", "sign-in", "GET", "/api/me", Access::SessionOrToken, &[200], 0, "08 Sign-in: GET /api/me, session or token; signed out: 401"),
    r("list owned", "documents", "GET", "/api/documents?scope=owned", Access::SessionOrToken, &[200], 0, "08 Documents: GET /api/documents, session or token"),
    r("list shared", "documents", "GET", "/api/documents?scope=shared", Access::SessionOrToken, &[200], 0, "08 Documents: GET /api/documents, session or token"),
    r("create", "documents", "POST", "/api/documents", Access::Create, &[201], 0, "08 Documents: POST /api/documents, session or token (edit)"),
    r("read", "documents", "GET", "/api/documents/{doc}", Access::Doc(Role::Viewer, false, true), &[200], 0, "08 Documents: GET /api/documents/{id}, viewer and up; Roles and sharing: not found and not allowed answer the same (404)"),
    r("meta", "documents", "GET", "/api/documents/{doc}/meta", Access::Doc(Role::Viewer, false, true), &[200], 0, "08 Documents: GET /api/documents/{id}/meta, viewer and up"),
    r("save", "documents", "PUT", "/api/documents/{doc}", Access::Doc(Role::Editor, true, true), &[200], 0, "08 Documents: PUT /api/documents/{id}, editor and up; role table: save a new version, owner and editor; 09 Tokens: a token never does more than its user could"),
    r("rename", "documents", "PATCH", "/api/documents/{doc}", Access::Doc(Role::Editor, true, true), &[200], 0, "08 Documents: PATCH /api/documents/{id}, editor and up; role table: rename, owner and editor; 08 fourth amendment: an edit token may rename a document it covers and its user may edit"),
    r("delete", "documents", "DELETE", "/api/documents/{doc}", Access::Doc(Role::Owner, true, false), &[204], 0, "08 Documents: DELETE /api/documents/{id}, owner; role table: delete, owner only; 08 fourth amendment: no token may delete a document (403 forbidden)"),
    r("upload image", "documents", "POST", "/api/documents/{doc}/images", Access::Doc(Role::Editor, true, true), &[201], 0, "08 Documents: POST /api/documents/{id}/images, editor and up"),
    r("read image", "documents", "GET", "/api/images/{hash}", Access::Image, &[200], NEED_IMAGE, "08 Documents: GET /api/images/{hash}, viewer of a document that references it"),
    r("list grants", "sharing", "GET", "/api/documents/{doc}/grants", Access::GrantsRead, &[200], NEED_GRANT, "08 Sharing: GET grants, editor and up; role table: see who has access, owner and editor; 08 fourth amendment: no token may read a document's grants (403 forbidden)"),
    r("add grant", "sharing", "POST", "/api/documents/{doc}/grants", Access::OwnerSession, &[201], 0, "08 Sharing: POST grants, owner; role table: add, change, remove grants, owner only; 09 Tokens: a token can never manage grants"),
    r("change grant", "sharing", "PATCH", "/api/documents/{doc}/grants/{grant}", Access::OwnerSession, &[200], NEED_GRANT, "08 Sharing: PATCH grants/{grant}, owner"),
    r("remove grant", "sharing", "DELETE", "/api/documents/{doc}/grants/{grant}", Access::OwnerSession, &[204], NEED_GRANT, "08 Sharing: DELETE grants/{grant}, owner"),
    r("list links", "sharing", "GET", "/api/documents/{doc}/links", Access::OwnerSession, &[200], NEED_VIEW, "08 Sharing: GET links, owner; 09 Tokens: a token can never manage links; 08 fourth amendment: no token may read a document's links (403 forbidden)"),
    r("create link", "sharing", "POST", "/api/documents/{doc}/links", Access::OwnerSession, &[201], 0, "08 Sharing: POST links, owner; role table: create and revoke links, owner only"),
    r("revoke link", "sharing", "DELETE", "/api/documents/{doc}/links/{link}", Access::OwnerSession, &[204], NEED_LINK, "08 Sharing: DELETE links/{link}, owner"),
    r("open view link", "sharing", "GET", "/s/{view}", Access::PublicView, &[200], NEED_VIEW, "08 Sharing: GET /s/{link}, anyone: view link, the editor's page"),
    r("read by view link", "sharing", "GET", "/api/links/{view}/document", Access::PublicView, &[200], NEED_VIEW, "08 Sharing: GET /api/links/{link}/document, anyone, for a live view link; the .drawio text with header X-Diagrove-Title"),
    r("list tokens", "tokens", "GET", "/api/tokens", Access::Session, &[200], 0, "08 Tokens: GET /api/tokens, session; routes marked session refuse tokens"),
    r("create token", "tokens", "POST", "/api/tokens", Access::Session, &[201], 0, "08 Tokens: POST /api/tokens, session; 09: a token can never manage other tokens"),
    r("revoke token", "tokens", "DELETE", "/api/tokens/{token}", Access::OwnToken, &[204], NEED_TOKEN, "08 Tokens: DELETE /api/tokens/{id}, session"),
    r("export", "account", "POST", "/api/me/export", Access::Session, &[200], 0, "08 Account: POST /api/me/export, session"),
    r("delete account", "account", "DELETE", "/api/me", Access::Session, &[204], 0, "08 Account: DELETE /api/me, session; 09: a token can never manage the account"),
    r("admin list users", "admin", "GET", "/api/admin/users?q=judge", Access::Admin, &[200], 0, "08 Admin: GET /api/admin/users, admin session"),
    r("admin disable", "admin", "POST", "/api/admin/users/{victim}/disable", Access::Admin, &[204], NEED_VICTIM, "08 Admin: POST /api/admin/users/{id}/disable, admin session"),
    r("admin enable", "admin", "POST", "/api/admin/users/{victim}/enable", Access::Admin, &[204], NEED_VICTIM, "08 Admin: POST /api/admin/users/{id}/enable, admin session"),
    r("admin delete content", "admin", "DELETE", "/api/admin/users/{owner}/content", Access::Admin, &[204], 0, "08 Admin: DELETE /api/admin/users/{id}/content, admin session"),
    r("admin read settings", "admin", "GET", "/api/admin/settings", Access::Admin, &[200], 0, "08 Admin: GET /api/admin/settings, admin session"),
    r("admin change settings", "admin", "PUT", "/api/admin/settings", Access::Admin, &[200, 204], 0, "08 Admin: PUT /api/admin/settings, admin session; 09: a token can never manage admin settings"),
    r("admin list invites", "admin", "GET", "/api/admin/invites", Access::Admin, &[200], NEED_INVITE, "08 Admin: GET /api/admin/invites, admin session"),
    r("admin invite", "admin", "POST", "/api/admin/invites", Access::Admin, &[201], 0, "08 Admin: POST /api/admin/invites, admin session; 09: a token can never manage admin settings"),
    r("admin delete invite", "admin", "DELETE", "/api/admin/invites/{invite}", Access::Admin, &[204], NEED_INVITE, "08 Admin: DELETE /api/admin/invites/{id}, admin session"),
    r("admin list blocked", "admin", "GET", "/api/admin/blocked-domains", Access::Admin, &[200], 0, "08 Admin: GET /api/admin/blocked-domains, admin session"),
    r("admin block domain", "admin", "POST", "/api/admin/blocked-domains", Access::Admin, &[201], 0, "08 Admin: POST /api/admin/blocked-domains, admin session"),
    r("admin unblock domain", "admin", "DELETE", "/api/admin/blocked-domains/{domain}", Access::Admin, &[204], NEED_DOMAIN, "08 Admin: DELETE /api/admin/blocked-domains/{domain}, admin session"),
    r("health", "service", "GET", "/healthz", Access::Public, &[200], 0, "08 Service: GET /healthz, anyone"),
    r("version", "service", "GET", "/version.json", Access::Public, &[200], 0, "08 Service: GET /version.json, anyone"),
];

/// What a cell must answer.
#[derive(Debug)]
enum Want {
    Ok,
    Deny {
        statuses: &'static [u16],
        codes: &'static [&'static str],
        /// The same request on a document that does not exist must get the
        /// same answer.
        probe: bool,
    },
}

const ANON: &[u16] = &[401];
const ANON_DOC: &[u16] = &[401, 404];
const NOPE: &[u16] = &[404];
const FORBID: &[u16] = &[403];
const TOKEN_REFUSED_DOC: &[u16] = &[401, 403, 404];
const C_ANON: &[&str] = &["unauthenticated"];
const C_ANON_DOC: &[&str] = &["unauthenticated", "not_found"];
const C_NOPE: &[&str] = &["not_found"];
const C_FORBID: &[&str] = &["forbidden"];
const C_TOKEN: &[&str] = &["unauthenticated", "forbidden", "not_found"];

fn deny(statuses: &'static [u16], codes: &'static [&'static str], probe: bool) -> Want {
    Want::Deny {
        statuses,
        codes,
        probe,
    }
}

fn is_doc(a: Access) -> bool {
    matches!(
        a,
        Access::Doc(..) | Access::OwnerSession | Access::GrantsRead | Access::Image
    )
}

fn want(route: &Route, who: Who) -> Want {
    let k = kind(who);
    let a = route.access;
    match (a, k) {
        // 08 fourth amendment: a public route ignores Authorization, so a
        // revoked, expired or unknown token there is answered as signed out.
        (Access::Public | Access::PublicView, _) => Want::Ok,
        // A disabled or deleted user's sessions were deleted, so their cookie
        // is no session at all. A state-changing request without a session
        // gets 401 before anything else; a read of a document may also hide
        // it with 404, the same as for one that does not exist.
        (_, Kind::Anon | Kind::Dead) => {
            if is_doc(a) && route.method == "GET" {
                deny(ANON_DOC, C_ANON_DOC, true)
            } else {
                deny(ANON, C_ANON, is_doc(a))
            }
        }
        (_, Kind::DeadToken) => deny(ANON, C_ANON, is_doc(a)),
        (Access::Session, Kind::Session { .. }) => Want::Ok,
        (Access::Session, Kind::Token { .. }) => deny(FORBID, C_FORBID, false),
        (Access::SessionOrToken, _) => Want::Ok,
        (Access::Create, Kind::Session { .. }) => Want::Ok,
        (Access::Create, Kind::Token { edit: false, .. }) => deny(FORBID, C_FORBID, false),
        // 08 fourth amendment: only an edit token for all documents may create.
        (Access::Create, Kind::Token { role: None, .. }) => deny(FORBID, C_FORBID, false),
        (Access::Create, Kind::Token { .. }) => Want::Ok,
        (Access::Doc(_, _, false), Kind::Token { .. }) => deny(FORBID, C_FORBID, false),
        (Access::Doc(min, write, _), Kind::Session { role, .. }) => match role {
            None => deny(NOPE, C_NOPE, true),
            Some(r) if r < min => deny(FORBID, C_FORBID, false),
            Some(_) => {
                let _ = write;
                Want::Ok
            }
        },
        (Access::Doc(min, write, _), Kind::Token { role, edit }) => match role {
            None => deny(NOPE, C_NOPE, true),
            Some(r) if r < min => deny(FORBID, C_FORBID, false),
            Some(_) if write && !edit => deny(FORBID, C_FORBID, false),
            Some(_) => Want::Ok,
        },
        (Access::OwnerSession, Kind::Session { role, .. }) => match role {
            None => deny(NOPE, C_NOPE, true),
            Some(Role::Owner) => Want::Ok,
            Some(_) => deny(FORBID, C_FORBID, false),
        },
        // 08 fourth amendment: reading the links is refused to every token
        // with 403; changing them is only "never" (09), any refusal.
        (Access::OwnerSession, Kind::Token { .. }) if route.method == "GET" => {
            deny(FORBID, C_FORBID, false)
        }
        (Access::OwnerSession, Kind::Token { .. }) => deny(TOKEN_REFUSED_DOC, C_TOKEN, false),
        (Access::GrantsRead, Kind::Session { role, .. }) => match role {
            None => deny(NOPE, C_NOPE, true),
            Some(r) if r < Role::Editor => deny(FORBID, C_FORBID, false),
            Some(_) => Want::Ok,
        },
        (Access::GrantsRead, Kind::Token { .. }) => deny(FORBID, C_FORBID, false),
        (Access::Image, Kind::Session { role, .. } | Kind::Token { role, .. }) => match role {
            None => deny(NOPE, C_NOPE, true),
            Some(_) => Want::Ok,
        },
        (Access::OwnToken, Kind::Session { role, .. }) => {
            if role == Some(Role::Owner) {
                Want::Ok
            } else {
                deny(&[403, 404], &["forbidden", "not_found"], false)
            }
        }
        (Access::OwnToken, Kind::Token { .. }) => deny(FORBID, C_FORBID, false),
        (Access::Admin, Kind::Session { admin: true, .. }) => Want::Ok,
        (Access::Admin, Kind::Session { .. }) => {
            deny(&[403, 404], &["forbidden", "not_found"], false)
        }
        (Access::Admin, Kind::Token { .. }) => deny(FORBID, C_FORBID, false),
    }
}

/// The document and everything around it that one cell needs.
struct Fx {
    owner: User,
    doc: String,
    text: Vec<u8>,
    version: String,
    grant: Option<String>,
    view: Option<String>,
    link: Option<String>,
    token: Option<String>,
    hash: Option<String>,
    victim: Option<User>,
    domain: Option<String>,
    invite: Option<String>,
    settings: Option<Value>,
}

pub fn create_doc(
    u: &mut User,
    label: &str,
    size: usize,
) -> Result<(String, String, Vec<u8>), Fail> {
    let text = drawio(label, size);
    let r = u.b.send(
        "POST",
        "/api/documents",
        &[("X-Diagrove-Title", label)],
        Body::Xml(&text),
    );
    ensure!(
        r.status == 201,
        "setup: POST /api/documents answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "a JSON body from POST /api/documents")?;
    let id = need(
        v.get("id").and_then(Value::as_str),
        "an id from POST /api/documents",
    )?
    .to_owned();
    let version = need(version_of(&v), "a version from POST /api/documents")?;
    Ok((id, version, text))
}

pub fn version_of(v: &Value) -> Option<String> {
    v.get("version").map(|x| match x {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    })
}

/// An id as text, whether the server sent a string or a number.
pub fn id_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn etag(r: &Response) -> Option<String> {
    r.header("etag").map(|e| {
        e.trim()
            .trim_start_matches("W/")
            .trim_matches('"')
            .to_owned()
    })
}

pub fn grant(owner: &mut User, doc: &str, email: &str, role: &str) -> Result<String, Fail> {
    let r = owner.b.post(
        &format!("/api/documents/{doc}/grants"),
        &json!({"email": email, "role": role}),
    );
    ensure!(
        r.status == 201,
        "setup: POST grants answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "a grant body")?;
    need(
        v.get("id").map(|x| {
            x.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| x.to_string())
        }),
        "a grant id",
    )
}

pub fn link(owner: &mut User, doc: &str, role: &str, expires: Option<i64>) -> Result<String, Fail> {
    let mut body = json!({"role": role});
    if let Some(t) = expires {
        body["expires_at"] = json!(rfc3339(t));
    }
    let r = owner.b.post(&format!("/api/documents/{doc}/links"), &body);
    ensure!(
        r.status == 201,
        "setup: POST links answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "a link body")?;
    Ok(need(v.get("id").and_then(Value::as_str), "a link id")?.to_owned())
}

/// Creates a token; returns (id, secret).
pub fn token(
    ctx: &Ctx,
    u: &mut User,
    scope: &str,
    docs: Option<Vec<String>>,
    expires: Option<i64>,
) -> Result<(String, String), Fail> {
    let mut body = json!({"name": "judge", "scope": scope, "documents": docs});
    if let Some(t) = expires {
        body["expires_at"] = json!(rfc3339(t));
    }
    let r = u.b.post("/api/tokens", &body);
    ensure!(
        r.status == 201,
        "setup: POST /api/tokens answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "a token body")?;
    let secret = need(
        v.get("token").and_then(Value::as_str),
        "the token in the creation answer",
    )?
    .to_owned();
    ctx.rec.secret(&secret, "an agent token");
    let id = need(
        v.get("id").map(|x| {
            x.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| x.to_string())
        }),
        "a token id",
    )?;
    Ok((id, secret))
}

pub fn server_now(ctx: &Ctx) -> Result<i64, Fail> {
    let mut b = ctx.browser();
    let r = b.get("/api/test/clock");
    need(
        r.json_body().and_then(|v| {
            v.get("now")
                .and_then(Value::as_str)
                .and_then(crate::time::parse_rfc3339)
        }),
        "GET /api/test/clock",
    )
}

/// Uploads an image and saves a version that references it; returns the hash
/// the server gave.
pub fn add_image(
    u: &mut User,
    doc: &str,
    version: &str,
) -> Result<(String, String, Vec<u8>), Fail> {
    let img = png(&format!("img-{doc}"), 200);
    let r = u.b.send(
        "POST",
        &format!("/api/documents/{doc}/images"),
        &[],
        Body::Raw(&img, "image/png"),
    );
    ensure!(
        r.status == 201,
        "setup: image upload answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "an image body")?;
    let hash = need(v.get("hash").and_then(Value::as_str), "an image hash")?.to_owned();
    let url = v
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let text = drawio(&format!("image {url} {hash}"), 0);
    let r = u.b.send(
        "PUT",
        &format!("/api/documents/{doc}"),
        &[("If-Match", &format!("\"{version}\""))],
        Body::Xml(&text),
    );
    ensure!(
        r.status == 200,
        "setup: saving the image reference answered {}",
        r.status
    );
    let version = need(r.json_body().as_ref().and_then(version_of), "a version")?;
    Ok((hash, version, text))
}

fn fixture(ctx: &Ctx, needs: u8) -> Result<Fx, Fail> {
    let mut owner = ctx.user("owner")?;
    let (doc, mut version, mut text) = create_doc(&mut owner, "matrix", 0)?;
    let mut fx = Fx {
        owner,
        doc,
        text: Vec::new(),
        version: String::new(),
        grant: None,
        view: None,
        link: None,
        token: None,
        hash: None,
        victim: None,
        domain: None,
        invite: None,
        settings: None,
    };
    if needs & NEED_IMAGE != 0 {
        let (h, v, t) = add_image(&mut fx.owner, &fx.doc, &version)?;
        fx.hash = Some(h);
        version = v;
        text = t;
    }
    fx.text = text;
    fx.version = version;
    if needs & NEED_GRANT != 0 {
        let email = ctx.email("bystander", None);
        fx.grant = Some(grant(&mut fx.owner, &fx.doc.clone(), &email, "viewer")?);
    }
    if needs & NEED_VIEW != 0 {
        fx.view = Some(link(&mut fx.owner, &fx.doc.clone(), "viewer", None)?);
    }
    if needs & NEED_LINK != 0 {
        fx.link = Some(link(&mut fx.owner, &fx.doc.clone(), "viewer", None)?);
    }
    if needs & NEED_TOKEN != 0 {
        fx.token = Some(token(ctx, &mut fx.owner, "read", None, None)?.0);
    }
    if needs & NEED_VICTIM != 0 {
        fx.victim = Some(ctx.user("victim")?);
    }
    if needs & NEED_DOMAIN != 0 {
        let d = ctx.domain("blocked");
        let mut a = ctx.admin()?;
        let r =
            a.b.post("/api/admin/blocked-domains", &json!({"domain": d}));
        ensure!(
            r.status == 201,
            "setup: blocking a domain answered {}",
            r.status
        );
        fx.domain = Some(d);
    }
    if needs & NEED_INVITE != 0 {
        let mut a = ctx.admin()?;
        let r = a.b.post(
            "/api/admin/invites",
            &json!({"email": ctx.email("invited", None)}),
        );
        ensure!(
            r.status == 201,
            "setup: creating an invite answered {}",
            r.status
        );
        fx.invite = Some(need(
            r.json_body().as_ref().and_then(|v| id_of(&v["id"])),
            "an invite id",
        )?);
    }
    Ok(fx)
}

/// A caller: its browser, the user it acts as, its token id when it is a
/// token, and the email it would confirm a deletion with.
type Caller = (Browser, Option<String>, Option<String>, Option<String>);

/// Builds the caller.
fn caller(ctx: &Ctx, fx: &mut Fx, who: Who) -> Result<Caller, Fail> {
    let doc = fx.doc.clone();
    let grantee = |role: &str, fx: &mut Fx| -> Result<User, Fail> {
        let u = ctx.user(role)?;
        grant(&mut fx.owner, &doc, &u.email, role)?;
        Ok(u)
    };
    Ok(match who {
        Who::Owner => (
            fx.owner.b.clone(),
            Some(fx.owner.id.clone()),
            None,
            Some(fx.owner.email.clone()),
        ),
        Who::Editor => {
            let u = grantee("editor", fx)?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::Viewer => {
            let u = grantee("viewer", fx)?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::Commenter => {
            let u = grantee("commenter", fx)?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::PendingBefore => {
            let email = ctx.email("pending", None);
            grant(&mut fx.owner, &doc, &email, "editor")?;
            (ctx.browser(), None, None, None)
        }
        Who::PendingAfter => {
            let email = ctx.email("pending", None);
            grant(&mut fx.owner, &doc, &email, "editor")?;
            let u = ctx.user_with(OIDC, crate::idp::Profile::oidc(&email, true))?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::ViewLinkOut => {
            if fx.view.is_none() {
                fx.view = Some(link(&mut fx.owner, &doc, "viewer", None)?);
            }
            (ctx.browser(), None, None, None)
        }
        Who::ViewLinkIn => {
            let view = match &fx.view {
                Some(v) => v.clone(),
                None => {
                    let v = link(&mut fx.owner, &doc, "viewer", None)?;
                    fx.view = Some(v.clone());
                    v
                }
            };
            let mut u = ctx.user("viewlink")?;
            let r = u.b.get(&format!("/s/{view}"));
            ensure!(
                r.status < 400,
                "setup: opening a view link signed in answered {}",
                r.status
            );
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::EditLink => {
            let l = link(&mut fx.owner, &doc, "editor", None)?;
            let mut u = ctx.user("editlink")?;
            let r = u.b.get(&format!("/s/{l}"));
            ensure!(
                r.status < 400,
                "setup: opening an edit link signed in answered {}",
                r.status
            );
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::Other => {
            let u = ctx.user("other")?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::SignedOut => (ctx.browser(), None, None, None),
        Who::Disabled => {
            let u = grantee("editor", fx)?;
            ctx.disable(&u.id)?;
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::Deleted => {
            let mut u = grantee("editor", fx)?;
            let r =
                u.b.delete_json("/api/me", &json!({"confirm_email": u.email}));
            ensure!(
                r.status == 204,
                "setup: DELETE /api/me answered {}",
                r.status
            );
            (u.b, Some(u.id), None, Some(u.email))
        }
        Who::Admin => {
            let a = ctx.admin()?;
            (a.b, Some(a.id), None, Some(a.email))
        }
        Who::ReadToken | Who::EditToken => {
            let scope = if who == Who::ReadToken {
                "read"
            } else {
                "edit"
            };
            let (id, t) = token(ctx, &mut fx.owner, scope, None, None)?;
            (
                ctx.agent(&t),
                Some(fx.owner.id.clone()),
                Some(id),
                Some(fx.owner.email.clone()),
            )
        }
        Who::ScopedToken => {
            let (other, _, _) = create_doc(&mut fx.owner, "other", 0)?;
            let (id, t) = token(ctx, &mut fx.owner, "edit", Some(vec![other]), None)?;
            (
                ctx.agent(&t),
                Some(fx.owner.id.clone()),
                Some(id),
                Some(fx.owner.email.clone()),
            )
        }
        Who::ViewerEditToken => {
            let mut u = grantee("viewer", fx)?;
            let (id, t) = token(ctx, &mut u, "edit", None, None)?;
            (ctx.agent(&t), Some(u.id), Some(id), Some(u.email))
        }
        Who::ExpiredToken => {
            let now = server_now(ctx)?;
            let (id, t) = token(ctx, &mut fx.owner, "edit", None, Some(now + 3600))?;
            ctx.advance(7200)?;
            (
                ctx.agent(&t),
                Some(fx.owner.id.clone()),
                Some(id),
                Some(fx.owner.email.clone()),
            )
        }
        Who::RevokedToken => {
            let (id, t) = token(ctx, &mut fx.owner, "edit", None, None)?;
            let r = fx.owner.b.delete(&format!("/api/tokens/{id}"));
            ensure!(
                r.status == 204,
                "setup: revoking a token answered {}",
                r.status
            );
            (
                ctx.agent(&t),
                Some(fx.owner.id.clone()),
                Some(id),
                Some(fx.owner.email.clone()),
            )
        }
    })
}

fn path(route: &Route, fx: &Fx, doc: &str) -> String {
    let mut p = route
        .path
        .replace("{oidc}", OIDC)
        .replace("{github}", GITHUB)
        .replace("{doc}", doc)
        .replace("{owner}", &fx.owner.id);
    let sub = |p: &mut String, k: &str, v: &Option<String>| {
        if let Some(v) = v {
            *p = p.replace(k, v);
        }
    };
    sub(&mut p, "{grant}", &fx.grant);
    sub(&mut p, "{view}", &fx.view);
    sub(&mut p, "{link}", &fx.link);
    sub(&mut p, "{token}", &fx.token);
    sub(&mut p, "{domain}", &fx.domain);
    sub(&mut p, "{invite}", &fx.invite);
    if let Some(v) = &fx.victim {
        p = p.replace("{victim}", &v.id);
    }
    if let Some(h) = &fx.hash {
        let h = if doc == fx.doc {
            h.clone()
        } else {
            sha256_hex(doc.as_bytes())
        };
        p = p.replace("{hash}", &h);
    }
    p
}

fn send(
    ctx: &Ctx,
    b: &mut Browser,
    route: &Route,
    fx: &Fx,
    doc: &str,
    email: Option<&str>,
) -> Response {
    let p = path(route, fx, doc);
    match (route.method, route.key) {
        ("POST", "create") => {
            let text = drawio("created", 0);
            b.send(
                "POST",
                &p,
                &[("X-Diagrove-Title", "created")],
                Body::Xml(&text),
            )
        }
        ("PUT", "save") => {
            let text = drawio("saved by the matrix", 0);
            b.send(
                "PUT",
                &p,
                &[("If-Match", &format!("\"{}\"", fx.version))],
                Body::Xml(&text),
            )
        }
        ("PATCH", "rename") => b.patch(&p, &json!({"title": "renamed"})),
        ("POST", "upload image") => {
            let img = png("matrix-upload", 120);
            b.send("POST", &p, &[], Body::Raw(&img, "image/png"))
        }
        ("POST", "add grant") => {
            let email = ctx.email("added", None);
            b.post(&p, &json!({"email": email, "role": "viewer"}))
        }
        ("PATCH", "change grant") => b.patch(&p, &json!({"role": "editor"})),
        ("POST", "create link") => b.post(&p, &json!({"role": "viewer"})),
        ("POST", "create token") => b.post(
            &p,
            &json!({"name": "m", "scope": "read", "documents": null}),
        ),
        ("DELETE", "delete account") => b.delete_json(
            &p,
            &json!({"confirm_email": email.unwrap_or("nobody@judge.test")}),
        ),
        ("PUT", "admin change settings") => {
            b.put_json(&p, fx.settings.as_ref().unwrap_or(&json!({})))
        }
        ("POST", "admin invite") => b.post(&p, &json!({"email": ctx.email("invite", None)})),
        ("POST", "admin block domain") => b.post(&p, &json!({"domain": ctx.domain("matrix")})),
        (m, _) => b.send(m, &p, &[], Body::None),
    }
}

/// What a denied request may not have changed, read by the owner and the
/// admin.
fn snapshot(ctx: &Ctx, fx: &mut Fx) -> Result<String, Fail> {
    let mut out = Vec::new();
    let d = fx.doc.clone();
    let r = fx.owner.b.get(&format!("/api/documents/{d}"));
    out.push(format!(
        "doc {} {:?} {}",
        r.status,
        etag(&r),
        sha256_hex(&r.body)
    ));
    let r = fx.owner.b.get(&format!("/api/documents/{d}/meta"));
    out.push(format!(
        "title {:?}",
        r.json_body().and_then(|v| v.get("title").cloned())
    ));
    let r = fx.owner.b.get(&format!("/api/documents/{d}/grants"));
    let mut grants: Vec<String> = r
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|g| format!("{}:{}:{}", g["id"], g["role"], g["pending"]))
        .collect();
    grants.sort();
    out.push(format!("grants {grants:?}"));
    let r = fx.owner.b.get(&format!("/api/documents/{d}/links"));
    let mut links: Vec<String> = r
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|l| format!("{}:{}", l["id"], l["revoked"]))
        .collect();
    links.sort();
    out.push(format!("links {links:?}"));
    let r = fx.owner.b.get("/api/tokens");
    let mut tokens: Vec<String> = r
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|t| t["id"].to_string())
        .collect();
    tokens.sort();
    out.push(format!("tokens {tokens:?}"));
    let r = fx.owner.b.get("/api/documents?scope=owned");
    out.push(format!(
        "owned {}",
        r.json_body()
            .and_then(|v| v.as_array().map(Vec::len))
            .unwrap_or(0)
    ));
    let mut a = ctx.admin()?;
    let r = a.b.get("/api/admin/settings");
    out.push(format!("settings {}", r.text_body()));
    let r = a.b.get("/api/admin/blocked-domains");
    let mut blocked: Vec<String> = r
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|d| {
            d.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| d["domain"].to_string())
        })
        .collect();
    blocked.sort();
    out.push(format!("blocked {blocked:?}"));
    let r = a.b.get("/api/admin/invites");
    let mut invites: Vec<String> = r
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|i| i["id"].to_string())
        .collect();
    invites.sort();
    out.push(format!("invites {invites:?}"));
    for (what, email) in [
        ("owner", Some(fx.owner.email.clone())),
        ("victim", fx.victim.as_ref().map(|v| v.email.clone())),
    ] {
        if let Some(e) = email {
            let v = ctx.admin_view(&e)?;
            out.push(format!(
                "{what} disabled {:?}",
                v.and_then(|u| u.get("disabled").cloned())
            ));
        }
    }
    Ok(out.join("\n"))
}

fn first_difference(a: &str, b: &str) -> String {
    a.lines()
        .zip(b.lines())
        .find(|(x, y)| x != y)
        .map(|(x, y)| format!("before: {x}; after: {y}"))
        .unwrap_or_else(|| "a difference".into())
}

fn list_has(r: &Response, doc: &str) -> bool {
    r.json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .any(|d| d.get("id").and_then(Value::as_str) == Some(doc))
}

/// Extra checks on an allowed answer.
fn check_ok(route: &Route, who: Who, fx: &Fx, r: &Response, user: Option<&str>) -> Check {
    let k = kind(who);
    let session_role = match k {
        Kind::Session { role, .. } => role,
        _ => None,
    };
    match route.key {
        "read" => {
            ensure!(
                r.body == fx.text,
                "the body is not the document's last saved text"
            );
            ensure!(
                etag(r).as_deref() == Some(fx.version.as_str()),
                "ETag {:?} is not the version {}",
                r.header("etag"),
                fx.version
            );
            if let Some(role) = session_role {
                ensure!(
                    r.header("x-diagrove-role") == Some(role.name()),
                    "X-Diagrove-Role {:?}, expected {}",
                    r.header("x-diagrove-role"),
                    role.name()
                );
            }
        }
        "meta" => {
            let v = r.json_body().unwrap_or(Value::Null);
            ensure!(
                v.get("id").and_then(Value::as_str) == Some(fx.doc.as_str()),
                "meta for another document"
            );
            if let Some(role) = session_role {
                ensure!(
                    v.get("role").and_then(Value::as_str) == Some(role.name()),
                    "meta role {:?}, expected {}",
                    v.get("role"),
                    role.name()
                );
            }
        }
        "me" => {
            let v = r.json_body().unwrap_or(Value::Null);
            let id = v.get("id").map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| x.to_string())
            });
            ensure!(
                id.as_deref() == user,
                "/api/me names {id:?}, the caller is {user:?}"
            );
            if matches!(k, Kind::Session { .. }) {
                ensure!(
                    v.get("csrf")
                        .and_then(Value::as_str)
                        .is_some_and(|c| !c.is_empty()),
                    "/api/me has no csrf value for a session"
                );
            } else {
                ensure!(
                    v.get("csrf") == Some(&Value::Null),
                    "/api/me with a token answers csrf {:?}, expected null",
                    v.get("csrf")
                );
            }
        }
        "list owned" => {
            let owner = matches!(
                k,
                Kind::Session {
                    role: Some(Role::Owner),
                    ..
                } | Kind::Token {
                    role: Some(Role::Owner),
                    ..
                }
            );
            let has = list_has(r, &fx.doc);
            ensure!(
                has == owner,
                "the owned list {} the document",
                if has { "shows" } else { "does not show" }
            );
        }
        "list shared" => {
            let shared = matches!(
                k,
                Kind::Session {
                    role: Some(Role::Editor | Role::Commenter | Role::Viewer),
                    ..
                } | Kind::Token {
                    role: Some(Role::Editor | Role::Commenter | Role::Viewer),
                    ..
                }
            );
            let has = list_has(r, &fx.doc);
            ensure!(
                has == shared,
                "the shared list {} the document",
                if has { "shows" } else { "does not show" }
            );
        }
        "list grants" => {
            let g = fx.grant.clone().unwrap_or_default();
            let has = r
                .json_body()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default()
                .iter()
                .any(|x| {
                    x.get("id").map(|i| {
                        i.as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| i.to_string())
                    }) == Some(g.clone())
                });
            ensure!(has, "the grant list does not show the document's grant");
        }
        "save" => {
            ensure!(
                r.json_body()
                    .as_ref()
                    .and_then(version_of)
                    .is_some_and(|v| v != fx.version),
                "the save did not answer with a new version"
            );
        }
        "link start" => {
            let url = r
                .json_body()
                .and_then(|v| v.get("url").and_then(Value::as_str).map(str::to_owned));
            ensure!(
                url.as_deref().is_some_and(|u| u.starts_with("http") && u.contains("/login/oauth/authorize?")),
                "link start answered {:?}, not {{\"url\"}} with the provider's authorize URL",
                r.text_body().chars().take(160).collect::<String>()
            );
        }
        "open view link" => {
            ensure!(
                r.header("content-type")
                    .is_some_and(|c| c.starts_with("text/html")),
                "the view link's page is {:?}, not HTML",
                r.header("content-type")
            );
            ensure!(
                !r.body.windows(7).any(|w| w == b"<mxfile"),
                "the view link's page carries the document itself, not the editor's page"
            );
        }
        "read by view link" => {
            ensure!(
                r.body == fx.text,
                "the body is not the document's last saved text"
            );
            let title = r.header("x-diagrove-title").map(crate::http::decode_pct);
            ensure!(
                title.as_deref() == Some("matrix"),
                "X-Diagrove-Title {:?}, expected the title \"matrix\"",
                r.header("x-diagrove-title")
            );
        }
        "sign-in start" => {
            ensure!(
                r.header("location")
                    .is_some_and(|l| l.starts_with("http://")),
                "start did not redirect to the provider"
            );
        }
        _ => {}
    }
    Ok(())
}

fn cell(t: &mut T, route: &'static Route, who: Who) -> Check {
    let ctx = t.ctx;
    let want = want(route, who);
    let mut fx = fixture(ctx, route.needs)?;
    if route.key == "admin change settings" {
        let mut a = ctx.admin()?;
        fx.settings = a.b.get("/api/admin/settings").json_body();
    }
    let (mut b, user, token_id, email) = if who == Who::Admin && route.key == "delete account" {
        // The judge keeps its first admin; the second one deletes itself.
        let a = ctx.second_admin()?;
        (a.b, Some(a.id), None, Some(a.email))
    } else {
        caller(ctx, &mut fx, who)?
    };
    let mutating = route.method != "GET";
    let before = if mutating && matches!(want, Want::Deny { .. }) {
        Some(snapshot(ctx, &mut fx)?)
    } else {
        None
    };
    let doc = fx.doc.clone();
    let resp = send(ctx, &mut b, route, &fx, &doc, email.as_deref());
    match want {
        Want::Ok => {
            ensure!(
                route.ok.contains(&resp.status),
                "answered {} ({}), expected {:?}",
                resp.status,
                resp.error_code().unwrap_or_default(),
                route.ok
            );
            check_ok(route, who, &fx, &resp, user.as_deref())?;
            let owner = fx.owner.id.clone();
            let actor = user.clone().unwrap_or_default();
            let e = match route.key {
                "add grant" => Some(Expect::new("grant_added").target(&doc).actor(&owner)),
                "change grant" => Some(Expect::new("grant_changed").target(&doc).actor(&owner)),
                "remove grant" => Some(Expect::new("grant_removed").target(&doc).actor(&owner)),
                "create link" => Some(Expect::new("link_created").target(&doc).actor(&owner)),
                "revoke link" => Some(Expect::new("link_revoked").target(&doc).actor(&owner)),
                "create token" => Some(Expect::new("token_created").actor(&actor)),
                "revoke token" => {
                    Some(Expect::new("token_revoked").target(fx.token.as_deref().unwrap_or("")))
                }
                "sign out" => Some(Expect::new("sign_out").target(&actor)),
                "delete account" => Some(Expect::new("account_deleted").target(&actor)),
                "admin disable" => Some(
                    Expect::new("account_disabled")
                        .target(&fx.victim.as_ref().map(|v| v.id.clone()).unwrap_or_default())
                        .actor(&actor),
                ),
                "admin enable" => Some(
                    Expect::new("account_enabled")
                        .target(&fx.victim.as_ref().map(|v| v.id.clone()).unwrap_or_default())
                        .actor(&actor),
                ),
                "admin delete content" => Some(Expect::new("admin_content_deleted").actor(&actor)),
                "admin change settings" => {
                    Some(Expect::new("admin_settings_changed").actor(&actor))
                }
                "admin block domain" => Some(Expect::new("admin_domain_blocked").actor(&actor)),
                "admin invite" => Some(
                    Expect::new("invite_created")
                        .target(
                            &resp
                                .json_body()
                                .as_ref()
                                .and_then(|v| id_of(&v["id"]))
                                .unwrap_or_default(),
                        )
                        .actor(&actor),
                ),
                "admin delete invite" => Some(
                    Expect::new("invite_deleted")
                        .target(fx.invite.as_deref().unwrap_or(""))
                        .actor(&actor),
                ),
                "admin unblock domain" => Some(Expect::new("admin_domain_unblocked").actor(&actor)),
                _ => None,
            };
            if let Some(e) = e {
                t.expect(e);
            }
            if let (Some(tid), Kind::Token { .. }) = (&token_id, kind(who)) {
                if !matches!(route.access, Access::Public | Access::PublicView) {
                    t.expect(Expect::new("token_used").target(tid));
                }
            }
        }
        Want::Deny {
            statuses,
            codes,
            probe,
        } => {
            let code = resp.error_code();
            ensure!(
                statuses.contains(&resp.status),
                "answered {} ({}), expected one of {:?}",
                resp.status,
                code.clone().unwrap_or_default(),
                statuses
            );
            ensure!(
                code.as_deref().is_some_and(|c| codes.contains(&c)),
                "error body {:?}, expected an error code of {:?}",
                resp.text_body().chars().take(120).collect::<String>(),
                codes
            );
            if probe {
                let missing = format!("d{}", crate::jwt::random_id(9));
                let mut fx2 = Fx { ..fx_clone(&fx) };
                fx2.hash = fx.hash.clone();
                let p = send(ctx, &mut b, route, &fx2, &missing, email.as_deref());
                ensure!(
                    p.status == resp.status && p.error_code() == code,
                    "a document that does not exist answers {} {:?}, this one {} {:?}: the answers differ, so ids can be probed",
                    p.status,
                    p.error_code(),
                    resp.status,
                    code
                );
            }
            if let Some(before) = before {
                let after = snapshot(ctx, &mut fx)?;
                ensure!(
                    before == after,
                    "the refused request changed something ({})",
                    first_difference(&before, &after)
                );
            }
        }
    }
    Ok(())
}

fn fx_clone(fx: &Fx) -> Fx {
    Fx {
        owner: fx.owner.clone(),
        doc: fx.doc.clone(),
        text: fx.text.clone(),
        version: fx.version.clone(),
        grant: fx.grant.clone(),
        view: fx.view.clone(),
        link: fx.link.clone(),
        token: fx.token.clone(),
        hash: fx.hash.clone(),
        victim: fx.victim.clone(),
        domain: fx.domain.clone(),
        invite: fx.invite.clone(),
        settings: fx.settings.clone(),
    }
}

pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for route in ROUTES {
        for &(who, name) in WHO {
            out.push(case(
                "S1",
                route.area,
                format!("{} as {}", route.key, name),
                route.cites,
                move |t| cell(t, route, who),
            ));
        }
    }
    out.extend(specials());
    out
}

/// A redirect's target as a local path, whether the server sent a path or an
/// absolute URL on its own origin.
fn local(ctx: &Ctx, r: &Response) -> Option<String> {
    let l = r.header("location")?;
    if l.starts_with('/') && !l.starts_with("//") {
        return Some(l.to_owned());
    }
    let u = crate::http::Url::parse(l)?;
    (u.origin() == ctx.server.origin()).then(|| u.target.clone())
}

fn grant_emails(owner: &mut User, doc: &str) -> Vec<String> {
    owner
        .b
        .get(&format!("/api/documents/{doc}/grants"))
        .json_body()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| g["email"].as_str().map(str::to_ascii_lowercase))
        .collect()
}

fn read_as(b: &mut Browser, doc: &str) -> u16 {
    b.get(&format!("/api/documents/{doc}")).status
}

fn specials() -> Vec<Case> {
    vec![
        case("S1", "sharing", "pending grant becomes a user grant at the first verified sign-in",
            "08 Roles and sharing: a pending grant becomes a user grant at the first verified sign-in with that email",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "pending", 0)?;
                let email = ctx.email("pending", None);
                let g = grant(&mut owner, &doc, &email, "editor")?;
                let list = owner.b.get(&format!("/api/documents/{doc}/grants")).json_body().unwrap_or(Value::Null);
                let row = list.as_array().and_then(|l| l.iter().find(|x| x["id"].as_str() == Some(g.as_str())).cloned());
                let row = need(row, "the new grant in the list")?;
                ensure!(row["pending"] == json!(true), "a grant to an email without an account is not pending: {row}");
                let mut u = ctx.user_with(OIDC, crate::idp::Profile::oidc(&email, true))?;
                let list = owner.b.get(&format!("/api/documents/{doc}/grants")).json_body().unwrap_or(Value::Null);
                let row = list.as_array().and_then(|l| l.iter().find(|x| x["id"].as_str() == Some(g.as_str())).cloned());
                let row = need(row, "the grant after sign-in")?;
                ensure!(row["pending"] == json!(false), "still pending after sign-in: {row}");
                ensure!(row.pointer("/user/id").and_then(Value::as_str) == Some(u.id.as_str()), "the grant does not name the new user: {row}");
                let r = u.b.get(&format!("/api/documents/{doc}/meta"));
                ensure!(r.status == 200, "the new user cannot read the document: {}", r.status);
                ensure!(r.json_body().and_then(|v| v["role"].as_str().map(str::to_owned)).as_deref() == Some("editor"), "role is not editor");
                Ok(())
            }),
        case("S1", "sharing", "an unverified sign-in does not claim a pending grant",
            "08 Roles and sharing: a pending grant becomes a user grant at the first verified sign-in with that email",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "pending", 0)?;
                let email = ctx.email("pending", None);
                grant(&mut owner, &doc, &email, "editor")?;
                let pid = ctx.providers.idp.add(crate::idp::Profile::oidc(&email, false));
                let mut b = ctx.browser();
                let _ = ctx.sign_in(&mut b, OIDC, &pid, "/");
                ensure!(read_as(&mut b, &doc) != 200, "an unverified sign-in reads the document");
                Ok(())
            }),
        case("S1", "sharing", "an edit link gives a signed-in user an editor grant",
            "08 Roles and sharing: an edit link requires sign-in and then gives the signed-in user an editor grant; Sharing: GET /s/{link}, edit link: 302 to /?signin=1&return_to=/s/{link}, then an editor grant and 302 to /?doc=<id>",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "edit link", 0)?;
                let l = link(&mut owner, &doc, "editor", None)?;
                let mut out = ctx.browser();
                let r = out.get(&format!("/s/{l}"));
                let to = local(ctx, &r);
                let back = to.as_deref().and_then(|p| p.strip_prefix("/?")).map(crate::http::parse_form).unwrap_or_default();
                let has = |k: &str, v: &str| back.iter().any(|(a, b)| a == k && b == v);
                ensure!(
                    r.is_redirect() && to.as_deref().is_some_and(|p| p.starts_with("/?")) && has("signin", "1") && has("return_to", &format!("/s/{l}")),
                    "a signed-out visit answered {} {:?}, expected 302 to /?signin=1&return_to=/s/<link>",
                    r.status,
                    r.header("location")
                );
                let mut u = ctx.user("editlink")?;
                ensure!(read_as(&mut u.b, &doc) == 404, "the user reads the document before using the link");
                let r = u.b.get(&format!("/s/{l}"));
                ensure!(
                    r.is_redirect() && local(ctx, &r).as_deref() == Some(format!("/?doc={doc}").as_str()),
                    "a signed-in visit to an edit link answered {} {:?}, expected 302 to /?doc=<id>",
                    r.status,
                    r.header("location")
                );
                let m = u.b.get(&format!("/api/documents/{doc}/meta")).json_body().unwrap_or(Value::Null);
                ensure!(m["role"].as_str() == Some("editor"), "after the edit link the role is {:?}", m["role"]);
                t.expect(Expect::new("grant_added").target(&doc));
                Ok(())
            }),
        case("S1", "sharing", "a view link gives no grant to a signed-in user",
            "08 Roles and sharing: a view link opens the document read-only; only an edit link gives a grant",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "view link", 0)?;
                let l = link(&mut owner, &doc, "viewer", None)?;
                let mut u = ctx.user("viewlink")?;
                let _ = u.b.get(&format!("/s/{l}"));
                let r = u.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", "\"x\"")], Body::Xml(&drawio("x", 0)));
                ensure!(r.status == 404, "after a view link, saving answered {} (expected 404: no access)", r.status);
                Ok(())
            }),
        case("S1", "sharing", "a revoked view link stops working",
            "08 Roles and sharing: links are revocable",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "revoked", 0)?;
                let l = link(&mut owner, &doc, "viewer", None)?;
                let mut out = ctx.browser();
                ensure!(out.get(&format!("/api/links/{l}/document")).status == 200, "the live link does not open");
                let r = owner.b.delete(&format!("/api/documents/{doc}/links/{l}"));
                ensure!(r.status == 204, "revoking answered {}", r.status);
                let r = out.get(&format!("/api/links/{l}/document"));
                ensure!(r.status == 404, "a revoked link answered {}", r.status);
                let r = out.get(&format!("/s/{l}"));
                ensure!(r.status == 404, "a revoked link's page answered {}, expected 404", r.status);
                let links = owner.b.get(&format!("/api/documents/{doc}/links")).json_body().unwrap_or(Value::Null);
                let row = links.as_array().and_then(|a| a.iter().find(|x| x["id"].as_str() == Some(l.as_str())).cloned());
                if let Some(row) = row {
                    ensure!(row["revoked"] == json!(true), "the link list does not show it revoked");
                }
                t.expect(Expect::new("link_revoked").target(&doc));
                Ok(())
            }),
        case("S1", "sharing", "an expired view link stops working",
            "08 Roles and sharing: links have an optional expiry",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "expiring", 0)?;
                let now = server_now(ctx)?;
                let l = link(&mut owner, &doc, "viewer", Some(now + 3600))?;
                let mut out = ctx.browser();
                ensure!(out.get(&format!("/api/links/{l}/document")).status == 200, "the link does not open before it expires");
                ctx.advance(7200)?;
                let r = out.get(&format!("/api/links/{l}/document"));
                ensure!(r.status == 404, "an expired link answered {}", r.status);
                let r = out.get(&format!("/s/{l}"));
                ensure!(r.status == 404, "an expired link's page answered {}, expected 404", r.status);
                Ok(())
            }),
        case("S1", "sharing", "an edit link does not open the document by the view-link route",
            "08 Sharing: GET /api/links/{link}/document, anyone, for a live view link",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "edit only", 0)?;
                let l = link(&mut owner, &doc, "editor", None)?;
                let mut out = ctx.browser();
                let r = out.get(&format!("/api/links/{l}/document"));
                ensure!(r.status == 404, "an edit link read signed out answered {}", r.status);
                Ok(())
            }),
        case("S1", "sharing", "view links do not work signed out when public links are off",
            "08 Roles and sharing: a view link opens the document read-only to anyone when public links are on; DIAGROVE_PUBLIC_LINKS",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "public off", 0)?;
                let l = link(&mut owner, &doc, "viewer", None)?;
                let before = ctx.settings(json!({"public_links": false}))?;
                let mut out = ctx.browser();
                let r = out.get(&format!("/api/links/{l}/document"));
                let r2 = out.get(&format!("/s/{l}"));
                let restore = ctx.settings(json!({"public_links": before.get("public_links").cloned().unwrap_or(json!(true))}));
                ensure!(r.status != 200, "with public links off, the document was served signed out");
                ensure!(r2.status != 200 || !r2.body.windows(8).any(|w| w == b"<mxfile>"), "the link page served the document");
                restore?;
                t.expect(Expect::new("admin_settings_changed"));
                Ok(())
            }),
        case("S1", "sharing", "a document whose owner is disabled is unreadable to grantees and links",
            "08 Roles and sharing: a document whose owner is disabled is readable by no one but admins",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "disabled owner", 0)?;
                let mut ed = ctx.user("editor")?;
                grant(&mut owner, &doc, &ed.email, "editor")?;
                let l = link(&mut owner, &doc, "viewer", None)?;
                ensure!(read_as(&mut ed.b, &doc) == 200, "the editor cannot read before");
                ctx.disable(&owner.id)?;
                let s = read_as(&mut ed.b, &doc);
                ensure!(s == 404, "the editor reads a disabled owner's document: {s}");
                let mut out = ctx.browser();
                let r = out.get(&format!("/api/links/{l}/document"));
                ensure!(r.status == 404, "the view link still serves it: {}", r.status);
                t.expect(Expect::new("account_disabled").target(&owner.id));
                Ok(())
            }),
        case("S1", "sharing", "a removed grant stops working at once",
            "08 Sharing: DELETE grants/{grant}",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "removed", 0)?;
                let mut ed = ctx.user("editor")?;
                let g = grant(&mut owner, &doc, &ed.email, "editor")?;
                ensure!(read_as(&mut ed.b, &doc) == 200, "the editor cannot read before");
                let r = owner.b.delete(&format!("/api/documents/{doc}/grants/{g}"));
                ensure!(r.status == 204, "removing answered {}", r.status);
                ensure!(read_as(&mut ed.b, &doc) == 404, "the editor still reads after removal");
                Ok(())
            }),
        case("S1", "sharing", "a grant lowered to viewer stops saves",
            "08 Sharing: PATCH grants/{grant}; role table: save, owner and editor",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, v, _) = create_doc(&mut owner, "lowered", 0)?;
                let mut ed = ctx.user("editor")?;
                let g = grant(&mut owner, &doc, &ed.email, "editor")?;
                let r = owner.b.patch(&format!("/api/documents/{doc}/grants/{g}"), &json!({"role": "viewer"}));
                ensure!(r.status == 200, "changing the role answered {}", r.status);
                let r = ed.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", &format!("\"{v}\""))], Body::Xml(&drawio("lowered", 0)));
                ensure!(r.status == 403, "a lowered grant saved: {}", r.status);
                t.expect(Expect::new("grant_changed").target(&doc));
                Ok(())
            }),
        case("S1", "documents", "a stale save is refused with the current version",
            "08 Documents: PUT, 409 conflict with {current_version} when stale; the server refuses a save made from an older version",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, v1, _) = create_doc(&mut owner, "stale", 0)?;
                let r = owner.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", &format!("\"{v1}\""))], Body::Xml(&drawio("second", 0)));
                ensure!(r.status == 200, "the first save answered {}", r.status);
                let v2 = need(r.json_body().as_ref().and_then(version_of), "a version")?;
                let r = owner.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", &format!("\"{v1}\""))], Body::Xml(&drawio("third", 0)));
                ensure!(r.status == 409, "a save from an older version answered {}", r.status);
                ensure!(r.error_code().as_deref() == Some("conflict"), "error code {:?}", r.error_code());
                let cur = r.json_body().and_then(|v| v.get("current_version").map(|x| x.as_str().map(str::to_owned).unwrap_or_else(|| x.to_string())));
                ensure!(cur.as_deref() == Some(v2.as_str()), "current_version {cur:?}, expected {v2}");
                let r = owner.b.get(&format!("/api/documents/{doc}"));
                ensure!(r.body == drawio("second", 0), "the stale save changed the document");
                Ok(())
            }),
        case("S1", "documents", "a save without If-Match is refused with 428",
            "08 Documents: PUT, header If-Match required; 428 without If-Match; errors: invalid (also 428 for a save without If-Match)",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, text) = create_doc(&mut owner, "no if-match", 0)?;
                let r = owner.b.send("PUT", &format!("/api/documents/{doc}"), &[], Body::Xml(&drawio("unconditional", 0)));
                ensure!(r.status == 428 && r.error_code().as_deref() == Some("invalid"), "answered {} {:?}, expected 428 invalid", r.status, r.error_code());
                let r = owner.b.get(&format!("/api/documents/{doc}"));
                ensure!(r.body == text, "the refused save changed the document");
                Ok(())
            }),
        case("S1", "tokens", "a token limited to some documents lists only those",
            "09 Tokens: documents is either all documents the user can reach or a list of ids",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (a, _, _) = create_doc(&mut owner, "listed", 0)?;
                let (b, _, _) = create_doc(&mut owner, "not listed", 0)?;
                let (_, secret) = token(ctx, &mut owner, "read", Some(vec![a.clone()]), None)?;
                let mut agent = ctx.agent(&secret);
                let r = agent.get("/api/documents?scope=owned");
                ensure!(r.status == 200, "listing answered {}", r.status);
                ensure!(list_has(&r, &a), "the listed document is missing");
                ensure!(!list_has(&r, &b), "a document outside the token's list is shown");
                ensure!(read_as(&mut agent, &b) == 404, "a document outside the token's list is readable");
                Ok(())
            }),
        case("S1", "tokens", "a revoked token is gone from the list",
            "08 Tokens: DELETE /api/tokens/{id}, 204",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (id, _) = token(ctx, &mut owner, "read", None, None)?;
                let r = owner.b.delete(&format!("/api/tokens/{id}"));
                ensure!(r.status == 204, "revoking answered {}", r.status);
                let r = owner.b.get("/api/tokens");
                let live = r.json_body().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().any(|x| x["id"].as_str() == Some(id.as_str()) && x.get("revoked") != Some(&json!(true)));
                ensure!(!live, "the revoked token is still listed as live");
                t.expect(Expect::new("token_revoked").target(&id));
                Ok(())
            }),
        case("S1", "documents", "an SVG image is served sandboxed",
            "08 Documents: GET /api/images/{hash}: SVG served as image/svg+xml with Content-Security-Policy: sandbox",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, v, _) = create_doc(&mut owner, "svg", 0)?;
                let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><script>alert(1)</script></svg>";
                let r = owner.b.send("POST", &format!("/api/documents/{doc}/images"), &[], Body::Raw(svg, "image/svg+xml"));
                ensure!(r.status == 201, "the SVG upload answered {}", r.status);
                let body = need(r.json_body(), "an image body")?;
                let hash = need(body["hash"].as_str(), "a hash")?.to_owned();
                let url = body["url"].as_str().unwrap_or("").to_owned();
                let text = drawio(&format!("image {url} {hash}"), 0);
                let _ = owner.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", &format!("\"{v}\""))], Body::Xml(&text));
                let r = owner.b.get(&format!("/api/images/{hash}"));
                ensure!(r.status == 200, "reading the SVG answered {}", r.status);
                ensure!(r.header("content-type").is_some_and(|c| c.starts_with("image/svg+xml")), "Content-Type {:?}", r.header("content-type"));
                ensure!(r.header("content-security-policy").is_some_and(|c| c.contains("sandbox")), "no sandbox policy: {:?}", r.header("content-security-policy"));
                Ok(())
            }),
        case("S1", "sharing", "an unknown link is not found",
            "08 Sharing: GET /s/{link}: a revoked, expired or unknown link: 404",
            |t| {
                let mut out = t.ctx.browser();
                let l = crate::jwt::b64url(&crate::jwt::random_bytes(32));
                ensure!(out.get(&format!("/s/{l}")).status == 404, "an unknown link's page is not 404");
                ensure!(out.get(&format!("/api/links/{l}/document")).status == 404, "an unknown link's document is not 404");
                Ok(())
            }),
        case("S1", "sharing", "the view-link page and the refusal page are the editor's page",
            "08 Sharing: GET /s/{link}, view link: the editor's page (its index.html); Sign-in: GET /auth/refused, the editor's page",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "page", 0)?;
                let l = link(&mut owner, &doc, "viewer", None)?;
                let mut out = ctx.browser();
                let page = out.get(&format!("/s/{l}"));
                let refused = out.get("/auth/refused?reason=disabled");
                ensure!(page.status == 200 && refused.status == 200, "answered {} and {}", page.status, refused.status);
                ensure!(page.body == refused.body, "the view-link page and the refusal page differ, so one of them is not the editor's index.html");
                Ok(())
            }),
        case("S1", "documents", "versions are integers and ETag carries them quoted",
            "08 HTTP API contract: a document version is a JSON integer starting at 1; ETag and If-Match carry it quoted",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let r = owner.b.send("POST", "/api/documents", &[("X-Diagrove-Title", "versions")], Body::Xml(&drawio("v", 0)));
                ensure!(r.status == 201, "create answered {}", r.status);
                let v = r.json_body().unwrap_or(Value::Null);
                ensure!(v["version"] == json!(1), "a new document's version is {}, expected the integer 1", v["version"]);
                let doc = need(v["id"].as_str(), "an id")?.to_owned();
                let r = owner.b.send("PUT", &format!("/api/documents/{doc}"), &[("If-Match", "\"1\"")], Body::Xml(&drawio("v2", 0)));
                ensure!(r.status == 200, "a save with If-Match \"1\" answered {}", r.status);
                let v2 = r.json_body().unwrap_or(Value::Null)["version"].clone();
                ensure!(v2.as_u64().is_some_and(|n| n > 1), "the saved version is {v2}, expected an integer above 1");
                let r = owner.b.get(&format!("/api/documents/{doc}"));
                ensure!(r.header("etag") == Some(format!("\"{v2}\"").as_str()), "ETag {:?}, expected \"{v2}\"", r.header("etag"));
                let m = owner.b.get(&format!("/api/documents/{doc}/meta")).json_body().unwrap_or(Value::Null);
                ensure!(m["version"] == v2, "meta version {}, expected {v2}", m["version"]);
                Ok(())
            }),
        case("S1", "documents", "titles are percent-encoded UTF-8 in both directions",
            "08 HTTP API contract: X-Diagrove-Title is percent-encoded UTF-8 in both directions; plain ASCII passes unchanged",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let title = "Plan \u{e9}t\u{e9} 100% + more";
                let sent = "Plan%20%C3%A9t%C3%A9%20100%25%20+%20more";
                let r = owner.b.send("POST", "/api/documents", &[("X-Diagrove-Title", sent)], Body::Xml(&drawio("title", 0)));
                ensure!(r.status == 201, "create answered {}", r.status);
                let doc = need(r.json_body().and_then(|v| v["id"].as_str().map(str::to_owned)), "an id")?;
                let m = owner.b.get(&format!("/api/documents/{doc}/meta")).json_body().unwrap_or(Value::Null);
                ensure!(m["title"].as_str() == Some(title), "the title reads back as {}, expected {title:?}", m["title"]);
                let l = link(&mut owner, &doc, "viewer", None)?;
                let mut out = ctx.browser();
                let r = out.get(&format!("/api/links/{l}/document"));
                let h = r.header("x-diagrove-title").unwrap_or_default().to_owned();
                ensure!(h.is_ascii() && crate::http::decode_pct(&h) == title, "X-Diagrove-Title {h:?} does not decode to {title:?}");
                let r = owner.b.send("POST", "/api/documents", &[("X-Diagrove-Title", "Plain title")], Body::Xml(&drawio("plain", 0)));
                let doc2 = need(r.json_body().and_then(|v| v["id"].as_str().map(str::to_owned)), "an id")?;
                let m = owner.b.get(&format!("/api/documents/{doc2}/meta")).json_body().unwrap_or(Value::Null);
                ensure!(m["title"].as_str() == Some("Plain title"), "a plain ASCII title reads back as {}", m["title"]);
                Ok(())
            }),
        case("S1", "sharing", "grants never list the owner; a grant to the owner or a duplicate is refused",
            "08 HTTP API contract: grants never list the owner. A grant to the owner's own email, or a second grant for an email already granted on the document, gives 409 conflict",
            |t| {
                let ctx = t.ctx;
                let mut owner = ctx.user("owner")?;
                let (doc, _, _) = create_doc(&mut owner, "conflicts", 0)?;
                let email = ctx.email("grantee", None);
                grant(&mut owner, &doc, &email, "viewer")?;
                let before = grant_emails(&mut owner, &doc);
                ensure!(!before.contains(&owner.email.to_ascii_lowercase()), "the grant list names the owner");
                let r = owner.b.post(&format!("/api/documents/{doc}/grants"), &json!({"email": owner.email, "role": "editor"}));
                ensure!(r.status == 409 && r.error_code().as_deref() == Some("conflict"), "a grant to the owner's own email answered {} {:?}, expected 409 conflict", r.status, r.error_code());
                let r = owner.b.post(&format!("/api/documents/{doc}/grants"), &json!({"email": email, "role": "editor"}));
                ensure!(r.status == 409 && r.error_code().as_deref() == Some("conflict"), "a duplicate grant answered {} {:?}, expected 409 conflict", r.status, r.error_code());
                let after = grant_emails(&mut owner, &doc);
                ensure!(before == after, "the refused grants changed the list: {before:?} then {after:?}");
                Ok(())
            }),
        case("S1", "tokens", "a disabled user's token is refused with disabled",
            "08 HTTP API contract: a token whose user is disabled gives 403 disabled",
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("tokenuser")?;
                let (doc, _, _) = create_doc(&mut u, "disabled token", 0)?;
                let (_, secret) = token(ctx, &mut u, "read", None, None)?;
                let mut agent = ctx.agent(&secret);
                ensure!(read_as(&mut agent, &doc) == 200, "the token does not work before");
                ctx.disable(&u.id)?;
                let r = agent.get("/api/me");
                ensure!(r.status == 403 && r.error_code().as_deref() == Some("disabled"), "the disabled user's token answered {} {:?}, expected 403 disabled", r.status, r.error_code());
                let r = agent.get(&format!("/api/documents/{doc}"));
                ensure!(r.status == 403 && r.error_code().as_deref() == Some("disabled"), "reading with it answered {} {:?}, expected 403 disabled", r.status, r.error_code());
                t.expect(Expect::new("account_disabled").target(&u.id));
                Ok(())
            }),
    ]
}
