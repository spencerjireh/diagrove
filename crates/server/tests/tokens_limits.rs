//! Agent tokens (09 "Tokens") and limits (08 "Limits"; 12-evals S4, A3).

mod common;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};

async fn make_token(s: &TestServer, b: &Browser, body: Value) -> (String, String) {
    let r = s
        .as_browser(b, Method::POST, "/api/tokens")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let v: Value = r.json().await.unwrap();
    (
        v["id"].as_str().unwrap().to_string(),
        v["token"].as_str().unwrap().to_string(),
    )
}

#[tokio::test]
async fn token_scopes_and_lifecycle() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("agentowner").await;
    let viewer_of = s.user("lender").await;
    let mine = s.create_doc(&u, "Mine", DOC).await;
    let other_mine = s.create_doc(&u, "Other", DOC).await;
    let lent = s.create_doc(&viewer_of, "Lent", DOC).await;
    s.grant(&viewer_of, &lent, &u.email, "viewer").await;

    let (read_id, read) = make_token(
        &s,
        &u,
        json!({"name": "reader", "scope": "read", "documents": null}),
    )
    .await;
    let (_, edit) = make_token(&s, &u, json!({"name": "writer", "scope": "edit"})).await;
    let (_, one) = make_token(
        &s,
        &u,
        json!({"name": "one", "scope": "edit", "documents": [mine]}),
    )
    .await;
    assert!(read.starts_with("dgv_") && read.len() == 4 + 43);

    // Listing never shows the secret.
    let list: Value = s
        .as_browser(&u, Method::GET, "/api/tokens")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert!(!list.to_string().contains("dgv_"));
    for k in [
        "id",
        "name",
        "scope",
        "documents",
        "created_at",
        "last_used_at",
        "expires_at",
    ] {
        assert!(list[0].get(k).is_some(), "{k}");
    }

    let d = format!("/api/documents/{mine}");
    // Read token: reads, never writes; no CSRF needed.
    assert_eq!(
        s.as_token(&read, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let r = s
        .as_token(&read, Method::PUT, &d)
        .header("if-match", "\"1\"")
        .body(doc_v(2))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(
        s.as_token(&read, Method::POST, "/api/documents")
            .body(DOC)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    let me: Value = s
        .as_token(&read, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["id"], u.id.as_str());
    assert_eq!(me["csrf"], Value::Null);
    // Edit token: creates and saves; never beyond the user's role.
    let r = s
        .as_token(&edit, Method::PUT, &d)
        .header("if-match", "\"1\"")
        .body(doc_v(2))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(
        s.as_token(&edit, Method::POST, "/api/documents")
            .body(DOC)
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    let r = s
        .as_token(&edit, Method::PUT, &format!("/api/documents/{lent}"))
        .header("if-match", "\"1\"")
        .body(doc_v(2))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403, "user only views it");
    // Token for chosen documents: others are not found.
    assert_eq!(
        s.as_token(&one, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert_eq!(
        s.as_token(&one, Method::GET, &format!("/api/documents/{other_mine}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let listed: Value = s
        .as_token(&one, Method::GET, "/api/documents")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
    assert_eq!(
        s.as_token(&one, Method::POST, "/api/documents")
            .body(DOC)
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    // Never grants, links, tokens, account or admin.
    let r = s
        .as_token(&edit, Method::POST, &format!("{d}/grants"))
        .json(&json!({"email": "x@example.com", "role": "viewer"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(
        s.as_token(&edit, Method::POST, &format!("{d}/links"))
            .json(&json!({"role": "viewer"}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        s.as_token(&edit, Method::GET, "/api/tokens")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        s.as_token(&edit, Method::POST, "/api/tokens")
            .json(&json!({"name": "x", "scope": "read"}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        s.as_token(&edit, Method::POST, "/api/me/export")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        s.as_token(&edit, Method::DELETE, "/api/me")
            .json(&json!({"confirm_email": u.email}))
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        s.as_token(&edit, Method::GET, "/api/admin/users")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    // Writes with a token are attributed to the user and marked agent-made.
    let actions = s.audit_actions().await;
    let saved = actions
        .iter()
        .find(|r| r["action"] == "document_saved")
        .unwrap();
    assert_eq!(saved["actor_kind"], "token");
    assert_eq!(saved["detail"]["user"], u.id.as_str());
    assert_eq!(saved["detail"]["agent"], true);
    assert!(actions.iter().any(|r| r["action"] == "token_used"));
    assert!(actions.iter().any(|r| r["action"] == "token_created"));
    let all = serde_json::to_string(&actions).unwrap();
    for secret in [&read, &edit, &one] {
        assert!(!all.contains(secret.as_str()), "token in the audit log");
        assert!(!all.contains(&secret[4..]), "token body in the audit log");
    }

    // Revoke: 401 at once.
    assert_eq!(
        s.as_browser(&u, Method::DELETE, &format!("/api/tokens/{read_id}"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        s.as_token(&read, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        s.as_browser(&u, Method::DELETE, &format!("/api/tokens/{read_id}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert!(s
        .audit_actions()
        .await
        .iter()
        .any(|r| r["action"] == "token_revoked"));
    // Unknown token.
    assert_eq!(
        s.as_token("dgv_nope", Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    // Expiry.
    let exp = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (_, short) = make_token(
        &s,
        &u,
        json!({"name": "short", "scope": "read", "expires_at": exp}),
    )
    .await;
    assert_eq!(
        s.as_token(&short, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    s.advance(2 * 86400).await;
    assert_eq!(
        s.as_token(&short, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );

    // Bad requests.
    let r = s
        .as_browser(&u, Method::POST, "/api/tokens")
        .json(&json!({"name": "x", "scope": "admin"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
    let r = s
        .as_browser(&u, Method::POST, "/api/tokens")
        .json(&json!({"name": "x", "scope": "read", "documents": ["nope"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);

    // A disabled user's tokens stop.
    let admin = s.admin().await;
    s.as_browser(
        &admin,
        Method::POST,
        &format!("/api/admin/users/{}/disable", u.id),
    )
    .send()
    .await
    .unwrap();
    let r = s.as_token(&edit, Method::GET, &d).send().await.unwrap();
    assert_eq!(r.status(), 403);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "disabled");
}

#[tokio::test]
async fn quotas_refuse_and_change_nothing() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_DOCUMENTS".into(), "2".into());
        e.insert("DIAGROVE_QUOTA_BYTES".into(), "1000".into());
    })
    .await;
    let u = s.user("q").await;
    let a = s.create_doc(&u, "A", DOC).await;
    s.create_doc(&u, "B", DOC).await;
    let r = s
        .as_browser(&u, Method::POST, "/api/documents")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 413);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "quota_exceeded");
    // Bytes: a save that would exceed is refused, the document unchanged.
    let big = format!("<mxfile><diagram>{}</diagram></mxfile>", "x".repeat(900));
    let r = s
        .as_browser(&u, Method::PUT, &format!("/api/documents/{a}"))
        .header("if-match", "\"1\"")
        .body(big)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 413);
    let m: Value = s
        .as_browser(&u, Method::GET, &format!("/api/documents/{a}/meta"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(m["version"], 1);
    let r = s
        .as_browser(&u, Method::POST, &format!("/api/documents/{a}/images"))
        .body(
            vec![0x89u8; 0]
                .into_iter()
                .chain(b"\x89PNG\r\n\x1a\n".iter().copied())
                .chain(std::iter::repeat_n(0u8, 900))
                .collect::<Vec<u8>>(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 413);
    let me: Value = s
        .as_browser(&u, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["usage"], json!({"documents": 2, "bytes": 2 * DOC.len()}));
}

#[tokio::test]
async fn size_caps() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("big").await;
    let huge = format!("<mxfile>{}</mxfile>", "x".repeat(10 * 1024 * 1024));
    let r = s
        .as_browser(&u, Method::POST, "/api/documents")
        .body(huge)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 413);
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "too_large");
    let me: Value = s
        .as_browser(&u, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["usage"]["documents"], 0);
}

#[tokio::test]
async fn rate_limits_per_user_ip_and_token() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SAVE".into(), "3/60".into());
        e.insert("DIAGROVE_RATE_TOKEN".into(), "4/60".into());
        e.insert("DIAGROVE_RATE_AUTH_START".into(), "50/60".into());
    })
    .await;
    let u = s.user("rl").await;
    let v = s.user("rl2").await;
    let doc = s.create_doc(&u, "R", DOC).await;
    let d = format!("/api/documents/{doc}");
    let mut last = None;
    for i in 1..=4 {
        let r = s
            .as_browser(&u, Method::PUT, &d)
            .header("if-match", format!("\"{i}\""))
            .body(doc_v(i + 1))
            .send()
            .await
            .unwrap();
        last = Some(r);
    }
    let r = last.unwrap();
    assert_eq!(r.status(), 429);
    let retry: u64 = r.headers()["retry-after"]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=60).contains(&retry));
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "rate_limited");
    // Another user is not affected.
    let doc2 = s.create_doc(&v, "R2", DOC).await;
    assert_eq!(
        s.as_browser(&v, Method::PUT, &format!("/api/documents/{doc2}"))
            .header("if-match", "\"1\"")
            .body(doc_v(2))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    // The window passes.
    s.advance(61).await;
    assert_eq!(
        s.as_browser(&u, Method::PUT, &d)
            .header("if-match", "\"4\"")
            .body(doc_v(5))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );

    // Per token.
    let r = s
        .as_browser(&u, Method::POST, "/api/tokens")
        .json(&json!({"name": "t", "scope": "read"}))
        .send()
        .await
        .unwrap();
    let tok = r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let mut statuses = vec![];
    for _ in 0..5 {
        statuses.push(
            s.as_token(&tok, Method::GET, &d)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
        );
    }
    assert_eq!(statuses, vec![200, 200, 200, 200, 429]);
    // The user's browser is separate from the token.
    assert_eq!(
        s.as_browser(&u, Method::GET, &d)
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}

#[tokio::test]
async fn rate_limit_per_ip_and_sign_in() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_IP".into(), "5/60".into());
        e.insert("DIAGROVE_RATE_AUTH_START".into(), "2/60".into());
    })
    .await;
    let mut statuses = vec![];
    for _ in 0..3 {
        statuses.push(
            s.anon(Method::GET, "/auth/oidc/start")
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
        );
    }
    assert_eq!(statuses, vec![302, 302, 429]);
    let mut statuses = vec![];
    for _ in 0..3 {
        statuses.push(
            s.anon(Method::GET, "/auth/providers")
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
        );
    }
    assert_eq!(statuses, vec![200, 200, 429], "per-IP limit across the API");
    // Static files are not limited.
    assert_eq!(s.anon(Method::GET, "/").send().await.unwrap().status(), 200);
}

async fn usage_bytes(s: &TestServer, b: &Browser) -> u64 {
    let me: Value = s
        .as_browser(b, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    me["usage"]["bytes"].as_u64().unwrap()
}

/// A document of exactly `len` bytes whose text differs by `n`.
fn sized_doc(n: u32, len: usize) -> String {
    // An uncompressed page whose root cell's value pads the text to `len` bytes, so
    // saves import (08: a save is written into the live state).
    let head =
        format!("<mxfile><diagram name=\"v{n:05}\"><mxGraphModel><root><mxCell id=\"0\" value=\"");
    let tail = "\"/></root></mxGraphModel></diagram></mxfile>";
    format!("{head}{}{tail}", "x".repeat(len - head.len() - tail.len()))
}

/// DP-12 F1: every stored version counts against the byte quota, so repeated saves
/// cannot grow history past it.
#[tokio::test]
async fn history_counts_against_the_byte_quota() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_BYTES".into(), "1000".into());
    })
    .await;
    let u = s.user("hist").await;
    let doc = s.create_doc(&u, "H", &sized_doc(1, 300)).await;
    let d = format!("/api/documents/{doc}");
    assert_eq!(usage_bytes(&s, &u).await, 300);
    let mut statuses = vec![];
    for v in 1..=3u32 {
        let r = s
            .as_browser(&u, Method::PUT, &d)
            .header("if-match", format!("\"{v}\""))
            .body(sized_doc(v + 1, 300))
            .send()
            .await
            .unwrap();
        statuses.push(r.status().as_u16());
        if r.status() == 413 {
            assert_eq!(r.json::<Value>().await.unwrap()["error"], "quota_exceeded");
        }
    }
    // 300 + 300 + 300 = 900 fits, a fourth copy (1200) does not.
    assert_eq!(statuses, vec![200, 200, 413]);
    assert_eq!(usage_bytes(&s, &u).await, 900);
}

/// DP-12 F1: at most DIAGROVE_HISTORY_VERSIONS versions are kept per document (version 1
/// and the newest), and the quota check credits what a save trims.
#[tokio::test]
async fn history_is_capped_per_document() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_QUOTA_BYTES".into(), "1000".into());
        e.insert("DIAGROVE_HISTORY_VERSIONS".into(), "3".into());
    })
    .await;
    let u = s.user("cap").await;
    let doc = s.create_doc(&u, "C", &sized_doc(1, 300)).await;
    let d = format!("/api/documents/{doc}");
    for v in 1..=10u32 {
        let r = s
            .as_browser(&u, Method::PUT, &d)
            .header("if-match", format!("\"{v}\""))
            .body(sized_doc(v + 1, 300))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200, "save {v}");
    }
    assert_eq!(usage_bytes(&s, &u).await, 900);
    let kept: Vec<(i64,)> = sqlx::query_as(
        "SELECT version FROM document_versions WHERE document_id = $1 ORDER BY version",
    )
    .bind(&doc)
    .fetch_all(s.state.store.pool())
    .await
    .unwrap();
    assert_eq!(kept, vec![(1,), (10,), (11,)]);
    let r = s.as_browser(&u, Method::GET, &d).send().await.unwrap();
    assert_eq!(r.headers()["etag"], "\"11\"");
    assert_eq!(r.text().await.unwrap(), sized_doc(11, 300));
}

/// DP-12 F1: token saves count in the user's save bucket as well as the token's own,
/// so several tokens of one user do not multiply the limit.
#[tokio::test]
async fn token_saves_share_the_users_save_bucket() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_SAVE".into(), "3/60".into());
        e.insert("DIAGROVE_RATE_CREATE".into(), "2/60".into());
    })
    .await;
    let u = s.user("multi").await;
    let doc = s.create_doc(&u, "M", DOC).await;
    let d = format!("/api/documents/{doc}");
    let (_, t1) = make_token(&s, &u, json!({"name": "a", "scope": "edit"})).await;
    let (_, t2) = make_token(&s, &u, json!({"name": "b", "scope": "edit"})).await;
    let mut statuses = vec![];
    for (i, t) in [&t1, &t2, &t1, &t2].into_iter().enumerate() {
        let v = i as u32 + 1;
        statuses.push(
            s.as_token(t, Method::PUT, &d)
                .header("if-match", format!("\"{v}\""))
                .body(doc_v(v + 1))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
        );
    }
    assert_eq!(statuses, vec![200, 200, 200, 429]);
    // Creation too: the browser's create already used one of two.
    let r = s
        .as_token(&t2, Method::POST, "/api/documents")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let r = s
        .as_token(&t1, Method::POST, "/api/documents")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
}

/// DP-12 F2: behind Cloudflare, per-IP limits key on the client in `CF-Connecting-IP`,
/// not on the edge address; without a Cloudflare hop the header is ignored.
#[tokio::test]
async fn per_ip_limits_key_on_the_client_behind_cloudflare() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert(
            "DIAGROVE_TRUSTED_PROXIES".into(),
            "127.0.0.1,cloudflare".into(),
        );
        e.insert("DIAGROVE_RATE_AUTH_START".into(), "1/60".into());
    })
    .await;
    let start = |xff: &'static str, client: &'static str| {
        s.anon(Method::GET, "/auth/oidc/start")
            .header("x-forwarded-for", xff)
            .header("cf-connecting-ip", client)
    };
    let edge = "173.245.48.9";
    let status = |r: reqwest::Response| r.status().as_u16();
    // Two clients behind the same edge address each get their own bucket.
    assert_eq!(
        status(start(edge, "198.51.100.1").send().await.unwrap()),
        302
    );
    assert_eq!(
        status(start(edge, "198.51.100.2").send().await.unwrap()),
        302
    );
    assert_eq!(
        status(start(edge, "198.51.100.1").send().await.unwrap()),
        429
    );
    // Not through Cloudflare: the forwarded address counts, the header does not.
    assert_eq!(
        status(start("203.0.113.5", "198.51.100.3").send().await.unwrap()),
        302
    );
    assert_eq!(
        status(start("203.0.113.5", "198.51.100.4").send().await.unwrap()),
        429
    );
}
