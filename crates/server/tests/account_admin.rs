//! Export, deletion with the 30-day purge, and admin routes (08 "Account export and
//! deletion", "Admin", "Audit"; 12-evals S5, S6).

mod common;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use std::io::Read;

#[tokio::test]
async fn export_is_byte_identical() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("exp").await;
    let other = s.user("exo").await;
    let a = s.create_doc(&u, "First / doc", DOC).await;
    let b = s
        .create_doc(&u, "Second", "<mxGraphModel><root/></mxGraphModel>")
        .await;
    let content_a = format!("<mxfile host=\"x\">{}</mxfile>", "\u{00e9}".repeat(3));
    s.as_browser(&u, Method::PUT, &format!("/api/documents/{a}"))
        .header("if-match", "\"1\"")
        .body(content_a.clone())
        .send()
        .await
        .unwrap();
    let png = b"\x89PNG\r\n\x1a\nexported".to_vec();
    s.as_browser(&u, Method::POST, &format!("/api/documents/{b}/images"))
        .body(png.clone())
        .send()
        .await
        .unwrap();
    let theirs = s.create_doc(&other, "Theirs", DOC).await;
    s.grant(&other, &theirs, &u.email, "editor").await;

    assert_eq!(
        s.http
            .post(s.url("/api/me/export"))
            .header("cookie", &u.cookie)
            .send()
            .await
            .unwrap()
            .status(),
        403,
        "needs CSRF"
    );
    let r = s
        .as_browser(&u, Method::POST, "/api/me/export")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.headers()["content-type"], "application/zip");
    let bytes = r.bytes().await.unwrap().to_vec();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut files = std::collections::HashMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        files.insert(f.name().unwrap().to_string(), v);
    }
    let manifest: Value = serde_json::from_slice(&files["manifest.json"]).unwrap();
    let docs = manifest["documents"].as_array().unwrap();
    assert_eq!(docs.len(), 2, "owned documents only");
    for d in docs {
        let name = d["file"].as_str().unwrap();
        let expected = if d["id"] == a.as_str() {
            content_a.as_bytes().to_vec()
        } else {
            b"<mxGraphModel><root/></mxGraphModel>".to_vec()
        };
        assert_eq!(files[name], expected, "{name}");
    }
    let hash = hex(&<sha2::Sha256 as sha2::Digest>::digest(&png));
    assert_eq!(files[&format!("images/{hash}.png")], png);
    assert!(s
        .audit_actions()
        .await
        .iter()
        .any(|r| r["action"] == "account_exported"));
}

#[tokio::test]
async fn deletion_disables_now_and_purges_after_30_days() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("leaver").await;
    let friend = s.user("friend").await;
    let admin = s.admin().await;
    let mine = s.create_doc(&u, "Mine", DOC).await;
    let png = b"\x89PNG\r\n\x1a\npurgeme".to_vec();
    s.as_browser(&u, Method::POST, &format!("/api/documents/{mine}/images"))
        .body(png.clone())
        .send()
        .await
        .unwrap();
    s.grant(&u, &mine, &friend.email, "viewer").await;
    let link: Value = s
        .as_browser(&u, Method::POST, &format!("/api/documents/{mine}/links"))
        .json(&json!({"role": "viewer"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let lid = link["id"].as_str().unwrap().to_string();
    let tok: Value = s
        .as_browser(&u, Method::POST, "/api/tokens")
        .json(&json!({"name": "t", "scope": "edit"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tok = tok["token"].as_str().unwrap().to_string();
    let theirs = s.create_doc(&friend, "Theirs", DOC).await;
    s.grant(&friend, &theirs, &u.email, "editor").await;

    // Wrong confirmation changes nothing.
    let r = s
        .as_browser(&u, Method::DELETE, "/api/me")
        .json(&json!({"confirm_email": "nope@example.com"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
    assert_eq!(
        s.as_browser(&u, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let r = s
        .as_browser(&u, Method::DELETE, "/api/me")
        .json(&json!({"confirm_email": u.email.to_uppercase()}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);

    // Disabled at once: sessions, tokens, links, grants to the owner's documents.
    assert_eq!(
        s.as_browser(&u, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    // A token of the deleted account answers 403 disabled until the purge.
    let token_status = |s: &TestServer| {
        let r = s.as_token(&tok, Method::GET, "/api/me");
        async move {
            let r = r.send().await.unwrap();
            let st = r.status().as_u16();
            (st, r.json::<Value>().await.unwrap()["error"].clone())
        }
    };
    assert_eq!(token_status(&s).await, (403, json!("disabled")));
    assert_eq!(
        s.anon(Method::GET, &format!("/api/links/{lid}/document"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        s.as_browser(&friend, Method::GET, &format!("/api/documents/{mine}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("leaver", "leaver@example.com"))
            .await
            .refused(),
        "disabled"
    );
    // Others' documents are untouched.
    assert_eq!(
        s.as_browser(&friend, Method::GET, &format!("/api/documents/{theirs}"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let grants: Value = s
        .as_browser(
            &friend,
            Method::GET,
            &format!("/api/documents/{theirs}/grants"),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(grants.as_array().unwrap().len(), 1);

    // Day 29: still there; an admin could restore.
    s.advance(29 * 86400).await;
    let purge = s
        .anon(Method::POST, "/api/test/purge")
        .send()
        .await
        .unwrap();
    assert_eq!(purge.status(), 204);
    assert!(s.state.store.document(&mine).await.unwrap().is_some());
    assert_eq!(token_status(&s).await, (403, json!("disabled")));
    // Day 31: purged, with its images, by the time the clock advance answers.
    s.advance(2 * 86400).await;
    assert!(s.state.store.document(&mine).await.unwrap().is_none());
    assert_eq!(token_status(&s).await, (401, json!("unauthenticated")));
    let hash = hex(&<sha2::Sha256 as sha2::Digest>::digest(&png));
    assert!(!s
        .data_dir
        .join("images")
        .join(&hash[..2])
        .join(&hash)
        .exists());
    assert!(s.state.store.document(&theirs).await.unwrap().is_some());
    let _ = admin;
    let actions = s.audit_actions().await;
    assert!(actions.iter().any(|r| r["action"] == "account_deleted"));
    assert!(actions.iter().any(|r| r["action"] == "account_disabled"));
}

#[tokio::test]
async fn admin_restores_within_grace_period() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("back").await;
    let admin = s.admin().await;
    let doc = s.create_doc(&u, "Keep", DOC).await;
    s.as_browser(&u, Method::DELETE, "/api/me")
        .json(&json!({"confirm_email": u.email}))
        .send()
        .await
        .unwrap();
    s.advance(10 * 86400).await;
    let users: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/users?q=back")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(users[0]["disabled"], true);
    assert_eq!(
        s.as_browser(
            &admin,
            Method::POST,
            &format!("/api/admin/users/{}/enable", u.id)
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    s.advance(30 * 86400).await;
    s.anon(Method::POST, "/api/test/purge")
        .send()
        .await
        .unwrap();
    let again = s
        .sign_in("oidc", FakeUser::new("back", "back@example.com"))
        .await
        .unwrap();
    assert_eq!(
        s.as_browser(&again, Method::GET, &format!("/api/documents/{doc}"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}

#[tokio::test]
async fn admin_routes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let admin = s.admin().await;
    let u = s.user("plain").await;
    let doc = s.create_doc(&u, "Private", DOC).await;
    // Non-admins and signed-out callers.
    for path in [
        "/api/admin/users",
        "/api/admin/settings",
        "/api/admin/blocked-domains",
        "/api/admin/invites",
    ] {
        assert_eq!(
            s.as_browser(&u, Method::GET, path)
                .send()
                .await
                .unwrap()
                .status(),
            403,
            "{path}"
        );
        assert_eq!(
            s.anon(Method::GET, path).send().await.unwrap().status(),
            401,
            "{path}"
        );
    }
    assert_eq!(
        s.as_browser(
            &u,
            Method::POST,
            &format!("/api/admin/users/{}/disable", admin.id)
        )
        .send()
        .await
        .unwrap()
        .status(),
        403
    );
    // Admins cannot read private documents.
    assert_eq!(
        s.as_browser(&admin, Method::GET, &format!("/api/documents/{doc}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    // Users and usage.
    let users: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/users?q=plain")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(users.as_array().unwrap().len(), 1);
    assert_eq!(users[0]["usage"]["documents"], 1);
    for k in [
        "id",
        "email",
        "name",
        "admin",
        "disabled",
        "created_at",
        "usage",
    ] {
        assert!(users[0].get(k).is_some(), "{k}");
    }
    let all: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/users")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(all.as_array().unwrap().len(), 2);
    // Delete content.
    assert_eq!(
        s.as_browser(
            &admin,
            Method::DELETE,
            &format!("/api/admin/users/{}/content", u.id)
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    assert_eq!(
        s.as_browser(&u, Method::GET, &format!("/api/documents/{doc}"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        s.as_browser(&admin, Method::POST, "/api/admin/users/nobody/disable")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    // Settings.
    let v: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/settings")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        v,
        json!({"signup": "open", "signup_allow": [], "public_links": true})
    );
    let r = s
        .as_browser(&admin, Method::PUT, "/api/admin/settings")
        .json(
            &json!({"signup": "allowlist", "signup_allow": ["@Ok.example"], "public_links": false}),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.json::<Value>().await.unwrap(),
        json!({"signup": "allowlist", "signup_allow": ["@ok.example"], "public_links": false})
    );
    assert_eq!(
        s.as_browser(&admin, Method::PUT, "/api/admin/settings")
            .json(&json!({"signup": "closed"}))
            .send()
            .await
            .unwrap()
            .status(),
        422
    );
    // Blocked domains.
    assert_eq!(
        s.as_browser(&admin, Method::POST, "/api/admin/blocked-domains")
            .json(&json!({"domain": "spam.example"}))
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    assert_eq!(
        s.as_browser(&admin, Method::POST, "/api/admin/blocked-domains")
            .json(&json!({"domain": "spam.example"}))
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    let list: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/blocked-domains")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(list[0]["domain"], "spam.example");
    assert_eq!(
        s.as_browser(
            &admin,
            Method::DELETE,
            "/api/admin/blocked-domains/spam.example"
        )
        .send()
        .await
        .unwrap()
        .status(),
        204
    );
    assert_eq!(
        s.as_browser(
            &admin,
            Method::DELETE,
            "/api/admin/blocked-domains/spam.example"
        )
        .send()
        .await
        .unwrap()
        .status(),
        404
    );
    // Audit, readable by admins, with no secrets in it.
    let audit: Value = s
        .anon(Method::GET, "/api/test/audit?after=0")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rows = audit["rows"].as_array().unwrap();
    let seqs: Vec<i64> = rows.iter().map(|r| r["seq"].as_i64().unwrap()).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "ascending seq");
    let later: Value = s
        .anon(Method::GET, &format!("/api/test/audit?after={}", seqs[2]))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(later["rows"][0]["seq"].as_i64().unwrap(), seqs[3]);
    for k in ["seq", "time", "actor", "ip", "action", "target", "detail"] {
        assert!(rows[0].get(k).is_some(), "{k}");
    }
    assert_eq!(rows[0]["actor"]["kind"], "user");
    let actions: Vec<&str> = audit["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["action"].as_str().unwrap())
        .collect();
    for a in [
        "admin_content_deleted",
        "admin_settings_changed",
        "admin_domain_blocked",
        "admin_domain_unblocked",
        "sign_in",
    ] {
        assert!(actions.contains(&a), "{a}");
    }
    let text = audit.to_string();
    for secret in [
        CLIENT_SECRET,
        &admin.csrf,
        admin.cookie.split('=').nth(1).unwrap(),
    ] {
        assert!(!text.contains(secret));
    }
}

#[tokio::test]
async fn admin_invites_admit_in_invite_mode() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_SIGNUP".into(), "invite".into());
    })
    .await;
    let admin = s.admin().await;
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("inv", "inv@example.com"))
            .await
            .refused(),
        "signup_closed"
    );
    let r = s
        .as_browser(&admin, Method::POST, "/api/admin/invites")
        .json(&json!({"email": "Inv@Example.com"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let inv: Value = r.json().await.unwrap();
    assert_eq!(inv["email"], "inv@example.com");
    assert_eq!(inv["used_at"], Value::Null);
    let r = s
        .as_browser(&admin, Method::POST, "/api/admin/invites")
        .json(&json!({"email": "inv@example.com"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 409);
    s.sign_in("oidc", FakeUser::new("inv", "inv@example.com"))
        .await
        .unwrap();
    let list: Value = s
        .as_browser(&admin, Method::GET, "/api/admin/invites")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(list[0]["used_at"].is_string());
    for k in ["id", "email", "created_at", "used_at"] {
        assert!(list[0].get(k).is_some(), "{k}");
    }
    let id = inv["id"].as_str().unwrap();
    let path = format!("/api/admin/invites/{id}");
    assert_eq!(
        s.as_browser(&admin, Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        s.as_browser(&admin, Method::DELETE, &path)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let actions = s.audit_actions().await;
    for a in ["invite_created", "invite_deleted"] {
        assert!(actions.iter().any(|r| r["action"] == a), "{a}");
    }
}

#[tokio::test]
async fn test_routes() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let v: Value = s
        .anon(Method::GET, "/api/test/clock")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let before = v["now"].as_str().unwrap().to_string();
    s.advance(86400).await;
    let after: Value = s
        .anon(Method::GET, "/api/test/clock")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(after["now"].as_str().unwrap() > before.as_str());
    // Advancing through the token-use day boundary records a new token_used.
    let u = s.user("clock").await;
    let tok: Value = s
        .as_browser(&u, Method::POST, "/api/tokens")
        .json(&json!({"name": "t", "scope": "read"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tok = tok["token"].as_str().unwrap();
    let tid = tok_id(&s, &u).await;
    for _ in 0..2 {
        s.as_token(tok, Method::GET, "/api/me")
            .send()
            .await
            .unwrap();
    }
    let used = |rows: &Value| {
        rows["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["action"] == "token_used")
            .count()
    };
    let rows: Value = s
        .anon(Method::GET, "/api/test/audit")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(used(&rows), 1);
    let row = rows["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["action"] == "token_used")
        .unwrap()
        .clone();
    assert_eq!(row["actor"], json!({"kind": "token", "id": tid}));
    assert_eq!(row["target"], tid.as_str());
    s.advance(86400).await;
    s.as_token(tok, Method::GET, "/api/me")
        .send()
        .await
        .unwrap();
    let rows: Value = s
        .anon(Method::GET, "/api/test/audit?after=0")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(used(&rows), 2);
    assert_eq!(
        s.anon(Method::GET, "/api/test/audit?after=x")
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
}

async fn tok_id(s: &TestServer, u: &Browser) -> String {
    let list: Value = s
        .as_browser(u, Method::GET, "/api/tokens")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    list[0]["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn test_routes_absent_without_the_switch() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.remove("DIAGROVE_TEST_CLOCK");
    })
    .await;
    for (m, p) in [
        (Method::GET, "/api/test/clock"),
        (Method::POST, "/api/test/clock"),
        (Method::POST, "/api/test/purge"),
        (Method::GET, "/api/test/audit"),
    ] {
        assert_eq!(s.anon(m, p).send().await.unwrap().status(), 404, "{p}");
    }
}

#[tokio::test]
async fn audit_ip_from_trusted_proxy_only() {
    let db = require_db!();
    let last_ip = |rows: &Value| {
        rows["rows"].as_array().unwrap().last().unwrap()["ip"]
            .as_str()
            .unwrap()
            .to_string()
    };
    for (trusted, expected) in [(true, "203.0.113.7"), (false, "127.0.0.1")] {
        let s = TestServer::start_with(&db, |e| {
            if trusted {
                e.insert("DIAGROVE_TRUSTED_PROXIES".into(), "127.0.0.1,::1".into());
            }
        })
        .await;
        let u = s.user("proxied").await;
        s.as_browser(&u, Method::POST, "/auth/logout")
            .header("x-forwarded-for", "203.0.113.7")
            .send()
            .await
            .unwrap();
        let rows: Value = s
            .anon(Method::GET, "/api/test/audit")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            rows["rows"].as_array().unwrap().last().unwrap()["action"],
            "sign_out"
        );
        assert_eq!(last_ip(&rows), expected, "trusted proxies: {trusted}");
    }
}

/// DP-12 F4: the export is streamed (no length known up front, entries read back whole)
/// and limited per user by the `EXPORT` bucket.
#[tokio::test]
async fn export_streams_and_is_rate_limited() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_RATE_EXPORT".into(), "2/60".into());
    })
    .await;
    let u = s.user("streamer").await;
    let other = s.user("streamer2").await;
    let big: Vec<String> = (0..3)
        .map(|i| format!("<mxfile n=\"{i}\">{}</mxfile>", "y".repeat(2 * 1024 * 1024)))
        .collect();
    for (i, text) in big.iter().enumerate() {
        s.create_doc(&u, &format!("Big {i}"), text).await;
    }
    for _ in 0..2 {
        let r = s
            .as_browser(&u, Method::POST, "/api/me/export")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        // Streamed with its length known before any entry is read.
        let length: usize = r.headers()["content-length"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        let bytes = r.bytes().await.unwrap().to_vec();
        assert_eq!(bytes.len(), length);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut found = 0;
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut v = Vec::new();
            f.read_to_end(&mut v).unwrap();
            if big.iter().any(|t| t.as_bytes() == v.as_slice()) {
                found += 1;
            }
        }
        assert_eq!(found, 3);
    }
    let r = s
        .as_browser(&u, Method::POST, "/api/me/export")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
    assert!(r.headers().contains_key("retry-after"));
    assert_eq!(r.json::<Value>().await.unwrap()["error"], "rate_limited");
    // Per user: another account still exports.
    let r = s
        .as_browser(&other, Method::POST, "/api/me/export")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    // The window passes.
    s.advance(61).await;
    let r = s
        .as_browser(&u, Method::POST, "/api/me/export")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
}
