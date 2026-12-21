//! A fake OpenID Connect provider for local development and manual testing only.
//!
//! It approves every sign-in at once, with no page: `/authorize` redirects straight back
//! to the client with a code. The person is chosen by query parameters on the
//! authorization URL (`email`, `sub`, `name`, `verified=false`) or defaults to
//! `FAKE_PROVIDER_EMAIL` (default `dev@example.com`). It accepts any client id and
//! secret, checks PKCE, and signs ID tokens with an ES256 key made at start.
//!
//! ```text
//! cargo run -p diagrove-server --example fake_provider        # listens on 127.0.0.1:9010
//! ```
//!
//! Never point a real instance at it.

use axum::extract::{Form, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct Code {
    claims: Value,
    challenge: String,
}

struct St {
    issuer: String,
    key: Vec<u8>,
    codes: Mutex<HashMap<String, Code>>,
}

fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

fn random(n: usize) -> String {
    let mut v = vec![0; n];
    SystemRandom::new().fill(&mut v).unwrap();
    b64(&v)
}

#[tokio::main]
async fn main() {
    let addr = std::env::var("FAKE_PROVIDER_ADDR").unwrap_or_else(|_| "127.0.0.1:9010".into());
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
        .unwrap()
        .as_ref()
        .to_vec();
    let st = Arc::new(St {
        issuer: issuer.clone(),
        key,
        codes: Mutex::new(HashMap::new()),
    });
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/jwks", get(jwks))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .with_state(st);
    eprintln!("fake provider: issuer {issuer} (development only)");
    axum::serve(listener, app).await.unwrap();
}

fn keypair(st: &St) -> EcdsaKeyPair {
    EcdsaKeyPair::from_pkcs8(
        &ECDSA_P256_SHA256_FIXED_SIGNING,
        &st.key,
        &SystemRandom::new(),
    )
    .unwrap()
}

async fn discovery(State(st): State<Arc<St>>) -> Json<Value> {
    let i = &st.issuer;
    Json(json!({
        "issuer": i,
        "authorization_endpoint": format!("{i}/authorize"),
        "token_endpoint": format!("{i}/token"),
        "jwks_uri": format!("{i}/jwks"),
        "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
    }))
}

async fn jwks(State(st): State<Arc<St>>) -> Json<Value> {
    let kp = keypair(&st);
    let p = kp.public_key().as_ref();
    Json(
        json!({"keys": [{"kty": "EC", "crv": "P-256", "kid": "dev", "alg": "ES256",
        "x": b64(&p[1..33]), "y": b64(&p[33..65])}]}),
    )
}

async fn authorize(
    State(st): State<Arc<St>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let (Some(redirect), Some(state), Some(challenge)) = (
        q.get("redirect_uri"),
        q.get("state"),
        q.get("code_challenge"),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            "redirect_uri, state and code_challenge are required",
        )
            .into_response();
    };
    let email = q.get("email").cloned().unwrap_or_else(|| {
        std::env::var("FAKE_PROVIDER_EMAIL").unwrap_or_else(|_| "dev@example.com".into())
    });
    let sub = q
        .get("sub")
        .cloned()
        .unwrap_or_else(|| format!("sub-{email}"));
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = json!({
        "iss": st.issuer,
        "aud": q.get("client_id").cloned().unwrap_or_default(),
        "sub": sub,
        "email": email,
        "email_verified": q.get("verified").map(|v| v != "false").unwrap_or(true),
        "name": q.get("name").cloned().unwrap_or_else(|| email.split('@').next().unwrap_or("dev").to_string()),
        "iat": now,
        "exp": now + 300,
        "nonce": q.get("nonce").cloned().unwrap_or_default(),
    });
    let code = random(16);
    st.codes.lock().unwrap().insert(
        code.clone(),
        Code {
            claims,
            challenge: challenge.clone(),
        },
    );
    let mut url = url::Url::parse(redirect).unwrap();
    url.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", state);
    (StatusCode::FOUND, [(header::LOCATION, url.to_string())]).into_response()
}

async fn token(State(st): State<Arc<St>>, Form(f): Form<HashMap<String, String>>) -> Response {
    let Some(c) = f
        .get("code")
        .and_then(|c| st.codes.lock().unwrap().remove(c))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response();
    };
    let verifier = f.get("code_verifier").cloned().unwrap_or_default();
    if b64(&Sha256::digest(verifier.as_bytes())) != c.challenge {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant", "error_description": "PKCE"})),
        )
            .into_response();
    }
    let header = b64(json!({"alg": "ES256", "kid": "dev", "typ": "JWT"})
        .to_string()
        .as_bytes());
    let msg = format!("{header}.{}", b64(c.claims.to_string().as_bytes()));
    let sig = keypair(&st)
        .sign(&SystemRandom::new(), msg.as_bytes())
        .unwrap();
    Json(json!({"access_token": random(16), "token_type": "Bearer", "id_token": format!("{msg}.{}", b64(sig.as_ref()))}))
        .into_response()
}
