//! 08's fourth amendment: tokens on public routes are ignored, and which document
//! routes a token may use (09 "Tokens").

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

async fn make_link(s: &TestServer, b: &Browser, doc: &str, role: &str) -> String {
    let r = s
        .as_browser(b, Method::POST, &format!("/api/documents/{doc}/links"))
        .json(&json!({ "role": role }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    r.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Status, `Location` and body of a response, to compare a token's answer with a
/// signed-out caller's.
async fn answer(r: reqwest::RequestBuilder) -> (u16, Option<String>, String) {
    let r = r.send().await.unwrap();
    let status = r.status().as_u16();
    let loc = r
        .headers()
        .get("location")
        .map(|v| v.to_str().unwrap().to_string());
    (status, loc, r.text().await.unwrap())
}

async fn assert_forbidden(r: reqwest::RequestBuilder, what: &str) {
    let r = r.send().await.unwrap();
    assert_eq!(r.status(), 403, "{what}");
    assert_eq!(
        r.json::<Value>().await.unwrap()["error"],
        "forbidden",
        "{what}"
    );
}

/// Every public route answers a token, live or dead, as it answers a signed-out caller.
async fn public_routes_ignore(s: &TestServer, token: &str, view: &str, edit: &str, label: &str) {
    let routes = [
        "/healthz".to_string(),
        "/version.json".to_string(),
        "/auth/providers".to_string(),
        "/auth/oidc/start?return_to=/".to_string(),
        format!("/s/{view}"),
        format!("/s/{edit}"),
        format!("/api/links/{view}/document"),
        format!("/api/links/{edit}/document"),
    ];
    for path in &routes {
        let (ts, tl, tb) = answer(s.as_token(token, Method::GET, path)).await;
        let (as_, al, ab) = answer(s.anon(Method::GET, path)).await;
        assert_eq!(ts, as_, "{label}: {path}");
        assert_ne!(ts, 401, "{label}: {path} answered 401");
        if path.starts_with("/auth/oidc/start") {
            // The provider URL carries a fresh state; compare where it goes.
            let host =
                |l: &Option<String>| l.as_ref().map(|l| l.split('?').next().unwrap().to_string());
            assert_eq!(host(&tl), host(&al), "{label}: {path}");
        } else {
            assert_eq!(tl, al, "{label}: {path}");
            if path != "/version.json" {
                assert_eq!(tb, ab, "{label}: {path}");
            }
        }
    }
}

#[tokio::test]
async fn tokens_on_public_routes_are_ignored() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("pubowner").await;
    let admin = s.admin().await;
    let doc = s.create_doc(&u, "Public", DOC).await;
    let view = make_link(&s, &u, &doc, "viewer").await;
    let edit = make_link(&s, &u, &doc, "editor").await;

    let (_, live) = make_token(&s, &u, json!({"name": "live", "scope": "edit"})).await;
    let (revoked_id, revoked) = make_token(&s, &u, json!({"name": "gone", "scope": "read"})).await;
    assert_eq!(
        s.as_browser(&u, Method::DELETE, &format!("/api/tokens/{revoked_id}"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    let exp = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let (_, expired) = make_token(
        &s,
        &u,
        json!({"name": "short", "scope": "read", "expires_at": exp}),
    )
    .await;
    s.advance(2 * 86400).await;
    // Still dead on an API route.
    for t in [&revoked, &expired, &"dgv_unknown".to_string()] {
        assert_eq!(
            s.as_token(t, Method::GET, "/api/me")
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
    }

    public_routes_ignore(&s, "dgv_unknown", &view, &edit, "unknown").await;
    public_routes_ignore(&s, "not-even-a-token", &view, &edit, "malformed").await;
    public_routes_ignore(&s, &revoked, &view, &edit, "revoked").await;
    public_routes_ignore(&s, &expired, &view, &edit, "expired").await;
    // A live token is ignored too: an edit link sends it to sign in, not 403.
    public_routes_ignore(&s, &live, &view, &edit, "live").await;
    let r = s
        .as_token(&live, Method::GET, &format!("/s/{edit}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 302);
    assert_eq!(
        r.headers()["location"],
        format!("/?signin=1&return_to=/s/{edit}")
    );

    // Public links off: a view link's document is 401 signed out, and with any token.
    s.as_browser(&admin, Method::PUT, "/api/admin/settings")
        .json(&json!({"public_links": false}))
        .send()
        .await
        .unwrap();
    for t in [&live, &revoked, &expired] {
        let r = s
            .as_token(t, Method::GET, &format!("/api/links/{view}/document"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 401);
        assert_eq!(r.json::<Value>().await.unwrap()["error"], "unauthenticated");
    }
    // A session alongside a token still counts there: the token is what is ignored.
    let r = s
        .as_browser(&u, Method::GET, &format!("/api/links/{view}/document"))
        .bearer_auth("dgv_unknown")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    s.as_browser(&admin, Method::PUT, "/api/admin/settings")
        .json(&json!({"public_links": true}))
        .send()
        .await
        .unwrap();

    // A disabled user's token on a public route: also signed out, not 403 disabled.
    s.as_browser(
        &admin,
        Method::POST,
        &format!("/api/admin/users/{}/disable", u.id),
    )
    .send()
    .await
    .unwrap();
    let r = s
        .as_token(&live, Method::GET, "/api/me")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    for path in ["/healthz", "/auth/providers", "/version.json"] {
        assert_eq!(
            s.as_token(&live, Method::GET, path)
                .send()
                .await
                .unwrap()
                .status(),
            200,
            "{path}"
        );
    }
    // The owner is disabled, so the link no longer works, for anyone.
    let (ts, _, _) =
        answer(s.as_token(&live, Method::GET, &format!("/api/links/{view}/document"))).await;
    let (as_, _, _) = answer(s.anon(Method::GET, &format!("/api/links/{view}/document"))).await;
    assert_eq!(ts, as_);
}

#[tokio::test]
async fn token_reach_on_documents() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = s.user("reachowner").await;
    let lender = s.user("reachlender").await;
    let mine = s.create_doc(&u, "Mine", DOC).await;
    let other = s.create_doc(&u, "Other", DOC).await;
    let edited = s.create_doc(&lender, "Edited", DOC).await;
    let viewed = s.create_doc(&lender, "Viewed", DOC).await;
    s.grant(&lender, &edited, &u.email, "editor").await;
    s.grant(&lender, &viewed, &u.email, "viewer").await;

    let (_, all_edit) = make_token(&s, &u, json!({"name": "all", "scope": "edit"})).await;
    let (_, all_read) = make_token(&s, &u, json!({"name": "read", "scope": "read"})).await;
    let (_, one_edit) = make_token(
        &s,
        &u,
        json!({"name": "one", "scope": "edit", "documents": [mine, edited]}),
    )
    .await;
    let (_, one_read) = make_token(
        &s,
        &u,
        json!({"name": "oneread", "scope": "read", "documents": [mine]}),
    )
    .await;

    // Create: only an edit token for all documents.
    let r = s
        .as_token(&all_edit, Method::POST, "/api/documents")
        .header("x-diagrove-title", "By agent")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let created = r.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    for t in [&one_edit, &all_read, &one_read] {
        assert_forbidden(
            s.as_token(t, Method::POST, "/api/documents").body(DOC),
            "create",
        )
        .await;
    }

    // Rename: an edit token on a document it covers and its user may edit.
    let rename = |t: &str, doc: &str, title: &str| {
        s.as_token(t, Method::PATCH, &format!("/api/documents/{doc}"))
            .json(&json!({ "title": title }))
    };
    for (t, doc, title) in [
        (&all_edit, &mine, "Renamed by all"),
        (&all_edit, &edited, "Renamed as editor"),
        (&one_edit, &mine, "Renamed by one"),
        (&one_edit, &edited, "Renamed by one as editor"),
        (&all_edit, &created, "Renamed own"),
    ] {
        let r = rename(t, doc, title).send().await.unwrap();
        assert_eq!(r.status(), 200, "{title}");
        assert_eq!(r.json::<Value>().await.unwrap()["title"], title);
    }
    // Its user only views it.
    assert_forbidden(rename(&all_edit, &viewed, "No"), "rename viewed").await;
    // Read tokens never rename.
    assert_forbidden(rename(&all_read, &mine, "No"), "rename with read").await;
    assert_forbidden(rename(&one_read, &mine, "No"), "rename with one read").await;
    // Outside a token's list: not found, as for reading.
    assert_eq!(
        rename(&one_edit, &other, "No")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    let audit = s.audit_actions().await;
    let renamed = audit
        .iter()
        .filter(|r| r["action"] == "document_renamed" && r["actor_kind"] == "token")
        .count();
    assert_eq!(renamed, 5);

    // Delete: never with a token, whatever its scope or list; the document stays.
    for (t, doc) in [
        (&all_edit, &mine),
        (&all_edit, &created),
        (&one_edit, &mine),
        (&one_edit, &other),
        (&all_read, &mine),
        (&all_edit, &edited),
        (&all_edit, &"missing".to_string()),
    ] {
        assert_forbidden(
            s.as_token(t, Method::DELETE, &format!("/api/documents/{doc}")),
            "delete",
        )
        .await;
    }
    for doc in [&mine, &created] {
        assert_eq!(
            s.as_browser(&u, Method::GET, &format!("/api/documents/{doc}"))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }

    // Grants and links: never read with a token.
    for t in [&all_edit, &one_edit, &all_read] {
        for doc in [&mine, &edited, &other] {
            for what in ["grants", "links"] {
                assert_forbidden(
                    s.as_token(t, Method::GET, &format!("/api/documents/{doc}/{what}")),
                    what,
                )
                .await;
            }
        }
    }
    // A session still reads them, and still deletes.
    for what in ["grants", "links"] {
        assert_eq!(
            s.as_browser(&u, Method::GET, &format!("/api/documents/{mine}/{what}"))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }
    assert_eq!(
        s.as_browser(&u, Method::DELETE, &format!("/api/documents/{created}"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    // No token delete was audited.
    assert!(!s
        .audit_actions()
        .await
        .iter()
        .any(|r| r["action"] == "document_deleted" && r["actor_kind"] == "token"));
}
