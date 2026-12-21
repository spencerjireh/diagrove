//! Test harness: a real Postgres (one fresh database per test), the server on a local
//! port with the test clock on, and a fake OpenID Connect issuer and fake GitHub that
//! the tests control.
//!
//! Set `DIAGROVE_TEST_DATABASE_URL` to a Postgres URL whose user may create databases,
//! for example `postgres://diagrove:diagrove-test@127.0.0.1:55432/postgres` with
//! `docker run -e POSTGRES_USER=diagrove -e POSTGRES_PASSWORD=diagrove-test -p 127.0.0.1:55432:5432 postgres:17`.
//! Without it these tests print a notice and pass without running.

#![allow(dead_code)]

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use diagrove_server::config::Config;
use diagrove_server::{router, AppState};
use diagrove_store::Store;
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub const CLIENT_ID: &str = "diagrove-test-client";
pub const CLIENT_SECRET: &str = "test-client-secret-not-real";

#[macro_export]
macro_rules! require_db {
    () => {
        match std::env::var("DIAGROVE_TEST_DATABASE_URL") {
            Ok(u) if !u.is_empty() => u,
            _ => {
                eprintln!("DIAGROVE_TEST_DATABASE_URL not set: skipping this database test");
                return;
            }
        }
    };
}

fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

#[derive(Clone, Debug)]
pub struct FakeUser {
    pub sub: String,
    pub email: String,
    pub verified: bool,
    pub name: String,
}

impl FakeUser {
    pub fn new(sub: &str, email: &str) -> Self {
        FakeUser {
            sub: sub.into(),
            email: email.into(),
            verified: true,
            name: sub.to_uppercase(),
        }
    }
    pub fn unverified(mut self) -> Self {
        self.verified = false;
        self
    }
}

/// Ways the fake issuer can misbehave, one per ID-token check.
#[derive(Clone, Debug, Default)]
pub struct Faults {
    pub wrong_issuer: bool,
    pub wrong_audience: bool,
    pub expired: bool,
    pub wrong_nonce: bool,
    pub bad_signature: bool,
    pub alg_none: bool,
}

struct Pending {
    user: FakeUser,
    faults: Faults,
    challenge: String,
    nonce: Option<String>,
    redirect_uri: String,
}

struct IdpState {
    url: String,
    key: Vec<u8>,
    other_key: Vec<u8>,
    codes: HashMap<String, Pending>,
    access: HashMap<String, FakeUser>,
    /// The PKCE verifiers the token endpoints received, to check the server sends them.
    pub verifiers_seen: Vec<String>,
    /// Seconds the server's test clock was moved, so ID tokens follow it.
    offset: i64,
}

#[derive(Clone)]
pub struct FakeIdp {
    pub url: String,
    st: Arc<Mutex<IdpState>>,
}

fn keypair(pkcs8: &[u8]) -> EcdsaKeyPair {
    EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        pkcs8,
        &SystemRandom::new(),
    )
    .unwrap()
}

impl FakeIdp {
    /// Signs with a new key published under the same `kid` (a provider reusing a kid).
    pub fn rotate_key_same_kid(&self) {
        let mut st = self.st.lock().unwrap();
        let st = &mut *st;
        std::mem::swap(&mut st.key, &mut st.other_key);
    }

    pub async fn start() -> FakeIdp {
        let rng = SystemRandom::new();
        let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let other = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let st = Arc::new(Mutex::new(IdpState {
            url: url.clone(),
            key: key.as_ref().to_vec(),
            other_key: other.as_ref().to_vec(),
            codes: HashMap::new(),
            access: HashMap::new(),
            verifiers_seen: Vec::new(),
            offset: 0,
        }));
        let app = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/jwks", get(jwks))
            .route("/token", post(oidc_token))
            .route("/login/oauth/access_token", post(github_token))
            .route("/user", get(github_user))
            .route("/user/emails", get(github_emails))
            .with_state(st.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        FakeIdp { url, st }
    }

    /// Plays the provider's authorization page: takes the URL the server redirected
    /// to, "signs in" `user`, and returns the callback URL path with code and state.
    pub fn authorize(&self, location: &str, user: FakeUser, faults: Faults) -> String {
        let u = url::Url::parse(location).unwrap();
        let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(q.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(q.get("client_id").map(String::as_str), Some(CLIENT_ID));
        assert_eq!(
            q.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        let code = format!("code-{}", b64(&rand_bytes(12)));
        let redirect_uri = q["redirect_uri"].clone();
        self.st.lock().unwrap().codes.insert(
            code.clone(),
            Pending {
                user,
                faults,
                challenge: q["code_challenge"].clone(),
                nonce: q.get("nonce").cloned(),
                redirect_uri: redirect_uri.clone(),
            },
        );
        let cb = url::Url::parse(&redirect_uri).unwrap();
        let state: String = url::form_urlencoded::byte_serialize(q["state"].as_bytes()).collect();
        format!("{}?code={code}&state={state}", cb.path())
    }

    pub fn verifiers_seen(&self) -> Vec<String> {
        self.st.lock().unwrap().verifiers_seen.clone()
    }
}

pub fn rand_bytes(n: usize) -> Vec<u8> {
    use ring::rand::SecureRandom;
    let mut v = vec![0; n];
    SystemRandom::new().fill(&mut v).unwrap();
    v
}

async fn discovery(State(st): State<Arc<Mutex<IdpState>>>) -> Json<Value> {
    let url = st.lock().unwrap().url.clone();
    Json(json!({
        "issuer": url,
        "authorization_endpoint": format!("{url}/authorize"),
        "token_endpoint": format!("{url}/token"),
        "jwks_uri": format!("{url}/jwks"),
        "token_endpoint_auth_methods_supported": ["client_secret_basic"],
    }))
}

async fn jwks(State(st): State<Arc<Mutex<IdpState>>>) -> Json<Value> {
    let kp = keypair(&st.lock().unwrap().key);
    let p = kp.public_key().as_ref();
    Json(
        json!({"keys": [{"kty": "EC", "crv": "P-256", "kid": "k1", "alg": "ES256", "use": "sig",
        "x": b64(&p[1..33]), "y": b64(&p[33..65])}]}),
    )
}

fn check_pkce(p: &Pending, verifier: &str) -> bool {
    b64(&Sha256::digest(verifier.as_bytes())) == p.challenge
}

async fn oidc_token(
    State(st): State<Arc<Mutex<IdpState>>>,
    headers: HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let expected = format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}"))
    );
    if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "invalid_client"})),
        )
            .into_response();
    }
    let mut s = st.lock().unwrap();
    let verifier = f.get("code_verifier").cloned().unwrap_or_default();
    s.verifiers_seen.push(verifier.clone());
    let Some(p) = f.get("code").and_then(|c| s.codes.remove(c)) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response();
    };
    if !check_pkce(&p, &verifier) || f.get("redirect_uri") != Some(&p.redirect_uri) {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response();
    }
    let now = time::OffsetDateTime::now_utc().unix_timestamp() + s.offset;
    let claims = json!({
        "iss": if p.faults.wrong_issuer { "http://evil.example".to_string() } else { s.url.clone() },
        "aud": if p.faults.wrong_audience { "someone-else" } else { CLIENT_ID },
        "sub": p.user.sub,
        "email": p.user.email,
        "email_verified": p.user.verified,
        "name": p.user.name,
        "iat": now,
        "exp": if p.faults.expired { now - 3600 } else { now + 300 },
        "nonce": if p.faults.wrong_nonce { "not-the-nonce".to_string() } else { p.nonce.clone().unwrap_or_default() },
    });
    let alg = if p.faults.alg_none { "none" } else { "ES256" };
    let header = b64(json!({"alg": alg, "kid": "k1", "typ": "JWT"})
        .to_string()
        .as_bytes());
    let body = b64(claims.to_string().as_bytes());
    let msg = format!("{header}.{body}");
    let key = if p.faults.bad_signature {
        &s.other_key
    } else {
        &s.key
    };
    let sig = if p.faults.alg_none {
        String::new()
    } else {
        b64(keypair(key)
            .sign(&SystemRandom::new(), msg.as_bytes())
            .unwrap()
            .as_ref())
    };
    Json(json!({"access_token": "at", "token_type": "Bearer", "id_token": format!("{msg}.{sig}")}))
        .into_response()
}

async fn github_token(
    State(st): State<Arc<Mutex<IdpState>>>,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let mut s = st.lock().unwrap();
    if f.get("client_id").map(String::as_str) != Some(CLIENT_ID)
        || f.get("client_secret").map(String::as_str) != Some(CLIENT_SECRET)
    {
        return Json(json!({"error": "incorrect_client_credentials"})).into_response();
    }
    let verifier = f.get("code_verifier").cloned().unwrap_or_default();
    s.verifiers_seen.push(verifier.clone());
    let Some(p) = f.get("code").and_then(|c| s.codes.remove(c)) else {
        return Json(json!({"error": "bad_verification_code"})).into_response();
    };
    if !check_pkce(&p, &verifier) {
        return Json(json!({"error": "bad_verification_code"})).into_response();
    }
    let token = format!("gho_{}", b64(&rand_bytes(12)));
    s.access.insert(token.clone(), p.user);
    Json(json!({"access_token": token, "token_type": "bearer", "scope": "read:user,user:email"}))
        .into_response()
}

fn github_lookup(st: &Arc<Mutex<IdpState>>, headers: &HeaderMap) -> Option<FakeUser> {
    let t = headers
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?
        .to_string();
    st.lock().unwrap().access.get(&t).cloned()
}

async fn github_user(State(st): State<Arc<Mutex<IdpState>>>, headers: HeaderMap) -> Response {
    match github_lookup(&st, &headers) {
        Some(u) => Json(json!({"id": u.sub.parse::<i64>().unwrap_or(1), "login": u.sub, "name": u.name, "avatar_url": "https://avatars.example/x.png"})).into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn github_emails(State(st): State<Arc<Mutex<IdpState>>>, headers: HeaderMap) -> Response {
    match github_lookup(&st, &headers) {
        Some(u) => Json(json!([
            {"email": "secondary@other.example", "primary": false, "verified": true},
            {"email": u.email, "primary": true, "verified": u.verified},
        ]))
        .into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

/// A signed-in browser.
#[derive(Clone, Debug)]
pub struct Browser {
    pub cookie: String,
    pub csrf: String,
    pub id: String,
    pub email: String,
}

pub enum SignIn {
    Ok(Browser),
    Refused(String),
}

impl SignIn {
    pub fn unwrap(self) -> Browser {
        match self {
            SignIn::Ok(b) => b,
            SignIn::Refused(r) => panic!("sign-in refused: {r}"),
        }
    }
    pub fn refused(self) -> String {
        match self {
            SignIn::Ok(b) => panic!("sign-in unexpectedly succeeded for {}", b.email),
            SignIn::Refused(r) => r,
        }
    }
}

pub struct TestServer {
    pub base: String,
    pub public: String,
    pub http: reqwest::Client,
    pub idp: FakeIdp,
    pub state: AppState,
    pub static_dir: PathBuf,
    pub data_dir: PathBuf,
}

pub fn set_cookie_value<'a>(resp: &'a reqwest::Response, name: &str) -> Option<&'a str> {
    resp.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
}

pub fn cookie_pair(set_cookie: &str) -> String {
    set_cookie.split(';').next().unwrap().to_string()
}

impl TestServer {
    pub async fn start(db_admin_url: &str) -> TestServer {
        Self::start_with(db_admin_url, |_| {}).await
    }

    pub async fn start_with(
        db_admin_url: &str,
        tweak: impl FnOnce(&mut HashMap<String, String>),
    ) -> TestServer {
        diagrove_server::install_crypto();
        // A fresh database.
        let name = format!("diagrove_test_{}", hex(&rand_bytes(6)));
        let admin = sqlx::PgPool::connect(db_admin_url)
            .await
            .expect("connect to DIAGROVE_TEST_DATABASE_URL");
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
        let mut db_url = url::Url::parse(db_admin_url).unwrap();
        db_url.set_path(&format!("/{name}"));

        let root = std::env::temp_dir().join(format!("diagrove-test-{}", hex(&rand_bytes(6))));
        let static_dir = root.join("static");
        let data_dir = root.join("data");
        std::fs::create_dir_all(static_dir.join("viewer")).unwrap();
        std::fs::write(
            static_dir.join("index.html"),
            "<!doctype html><html><head><title>editor</title></head><body>editor</body></html>",
        )
        .unwrap();
        std::fs::write(
            static_dir.join("viewer/index.html"),
            "<!doctype html><html><head><title>viewer</title></head><body>viewer</body></html>",
        )
        .unwrap();

        let idp = FakeIdp::start().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let public = format!("http://localhost:{port}");
        // A fresh random secret per server, so none is kept in the repository.
        let mut secret = [0u8; 32];
        ring::rand::SecureRandom::fill(&SystemRandom::new(), &mut secret).unwrap();
        let session_secret = base64::engine::general_purpose::STANDARD.encode(secret);
        let mut env: HashMap<String, String> = [
            ("DIAGROVE_PUBLIC_URL", public.as_str()),
            ("DIAGROVE_DATABASE_URL", db_url.as_str()),
            ("DIAGROVE_DATA_DIR", data_dir.to_str().unwrap()),
            ("DIAGROVE_STATIC_DIR", static_dir.to_str().unwrap()),
            ("DIAGROVE_SESSION_SECRET", session_secret.as_str()),
            ("DIAGROVE_SIGNUP", "open"),
            ("DIAGROVE_ADMIN_EMAILS", "admin@example.com"),
            ("DIAGROVE_PROVIDERS", "oidc,github"),
            ("DIAGROVE_PROVIDER_OIDC_KIND", "oidc"),
            ("DIAGROVE_PROVIDER_OIDC_ISSUER", idp.url.as_str()),
            ("DIAGROVE_PROVIDER_OIDC_CLIENT_ID", CLIENT_ID),
            ("DIAGROVE_PROVIDER_OIDC_CLIENT_SECRET", CLIENT_SECRET),
            ("DIAGROVE_PROVIDER_OIDC_NAME", "Test OIDC"),
            ("DIAGROVE_PROVIDER_GITHUB_KIND", "github"),
            ("DIAGROVE_PROVIDER_GITHUB_AUTH_URL", idp.url.as_str()),
            ("DIAGROVE_PROVIDER_GITHUB_API_URL", idp.url.as_str()),
            ("DIAGROVE_PROVIDER_GITHUB_CLIENT_ID", CLIENT_ID),
            ("DIAGROVE_PROVIDER_GITHUB_CLIENT_SECRET", CLIENT_SECRET),
            ("DIAGROVE_TEST_CLOCK", "1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        tweak(&mut env);
        let config = Config::from_map(&env).expect("config");
        let store = Store::connect_with(&config.database_url, &config.data_dir, config.s3.clone())
            .await
            .expect("store");
        let state = AppState::new(config, store);
        let app = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        TestServer {
            base: format!("http://127.0.0.1:{port}"),
            public,
            http: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
            idp,
            state,
            static_dir,
            data_dir,
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    /// Starts sign-in and returns (provider location, flow cookie pair).
    pub async fn start_sign_in(&self, provider: &str, return_to: &str) -> (String, String) {
        let r = self
            .http
            .get(self.url(&format!("/auth/{provider}/start?return_to={return_to}")))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 302, "start answered {}", r.status());
        let loc = r.headers()["location"].to_str().unwrap().to_string();
        let flow = cookie_pair(set_cookie_value(&r, "diagrove_oauth").expect("flow cookie"));
        (loc, flow)
    }

    /// Runs the callback; returns the response.
    pub async fn callback(&self, path: &str, flow_cookie: Option<&str>) -> reqwest::Response {
        let mut req = self.http.get(self.url(path));
        if let Some(c) = flow_cookie {
            req = req.header("cookie", c);
        }
        req.send().await.unwrap()
    }

    pub async fn finish(&self, r: reqwest::Response) -> SignIn {
        assert_eq!(r.status(), 302, "callback answered {}", r.status());
        let loc = r.headers()["location"].to_str().unwrap().to_string();
        if let Some(reason) = loc.strip_prefix("/auth/refused?reason=") {
            assert!(
                set_cookie_value(&r, "diagrove_session").is_none(),
                "a refusal must not set a session"
            );
            return SignIn::Refused(reason.to_string());
        }
        let cookie = cookie_pair(set_cookie_value(&r, "diagrove_session").expect("session cookie"));
        let me: Value = self
            .http
            .get(self.url("/api/me"))
            .header("cookie", &cookie)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        SignIn::Ok(Browser {
            cookie,
            csrf: me["csrf"].as_str().unwrap().to_string(),
            id: me["id"].as_str().unwrap().to_string(),
            email: me["email"].as_str().unwrap().to_string(),
        })
    }

    pub async fn sign_in_with(&self, provider: &str, user: FakeUser, faults: Faults) -> SignIn {
        let (loc, flow) = self.start_sign_in(provider, "/").await;
        let cb = self.idp.authorize(&loc, user, faults);
        let r = self.callback(&cb, Some(&flow)).await;
        self.finish(r).await
    }

    pub async fn sign_in(&self, provider: &str, user: FakeUser) -> SignIn {
        self.sign_in_with(provider, user, Faults::default()).await
    }

    /// Signs in a new person with the OIDC provider.
    pub async fn user(&self, name: &str) -> Browser {
        self.sign_in("oidc", FakeUser::new(name, &format!("{name}@example.com")))
            .await
            .unwrap()
    }

    pub async fn admin(&self) -> Browser {
        self.sign_in("oidc", FakeUser::new("admin", "admin@example.com"))
            .await
            .unwrap()
    }

    /// A request as a signed-in browser: cookie plus the CSRF header.
    pub fn as_browser(
        &self,
        b: &Browser,
        method: reqwest::Method,
        path: &str,
    ) -> reqwest::RequestBuilder {
        self.http
            .request(method, self.url(path))
            .header("cookie", &b.cookie)
            .header("x-diagrove-csrf", &b.csrf)
            .header("origin", &self.public)
    }

    pub fn as_token(
        &self,
        token: &str,
        method: reqwest::Method,
        path: &str,
    ) -> reqwest::RequestBuilder {
        self.http.request(method, self.url(path)).bearer_auth(token)
    }

    pub fn anon(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http.request(method, self.url(path))
    }

    pub async fn create_doc(&self, b: &Browser, title: &str, content: &str) -> String {
        let r = self
            .as_browser(b, reqwest::Method::POST, "/api/documents")
            .header("x-diagrove-title", title)
            .header("content-type", "application/xml")
            .body(content.to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 201);
        let v: Value = r.json().await.unwrap();
        v["id"].as_str().unwrap().to_string()
    }

    pub async fn grant(&self, owner: &Browser, doc: &str, email: &str, role: &str) -> Value {
        let r = self
            .as_browser(
                owner,
                reqwest::Method::POST,
                &format!("/api/documents/{doc}/grants"),
            )
            .json(&json!({"email": email, "role": role}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 201);
        r.json().await.unwrap()
    }

    pub async fn advance(&self, seconds: i64) {
        let r = self
            .anon(reqwest::Method::POST, "/api/test/clock")
            .json(&json!({"advance_seconds": seconds}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let v: Value = r.json().await.unwrap();
        assert!(v["now"].is_string());
        self.idp.st.lock().unwrap().offset += seconds;
    }

    pub async fn audit_actions(&self) -> Vec<Value> {
        self.state.store.audit_rows(10_000).await.unwrap().into_iter()
            .map(|r| json!({"action": r.action, "actor_kind": r.actor_kind, "actor_id": r.actor_id, "target": r.target, "detail": r.detail}))
            .collect()
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub const DOC: &str = "<mxfile><diagram id=\"p1\" name=\"Page-1\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>";

pub fn doc_v(n: u32) -> String {
    format!("<mxfile><diagram id=\"p1\" name=\"v{n}\"><mxGraphModel><root><mxCell id=\"0\"/></root></mxGraphModel></diagram></mxfile>")
}
