//! Sign-in, signup and sessions (08 "Identity", "Signup", "Sessions"; 12-evals S2, S3).

mod common;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};

#[tokio::test]
async fn oidc_and_github_sign_in_and_link_by_verified_email() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let a = s
        .sign_in("oidc", FakeUser::new("alice", "alice@example.com"))
        .await
        .unwrap();
    // The server sent a PKCE verifier matching the S256 challenge (the fake checks it).
    assert!(s.idp.verifiers_seen().iter().all(|v| v.len() >= 43));
    // Same verified email through GitHub: the same account, with two identities.
    let g = s
        .sign_in("github", FakeUser::new("4242", "Alice@Example.com"))
        .await
        .unwrap();
    assert_eq!(a.id, g.id);
    let me: Value = s
        .as_browser(&g, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["identities"].as_array().unwrap().len(), 2);
    assert_eq!(me["admin"], false);
    assert_eq!(me["quota"]["documents"], 200);
    let actions = s.audit_actions().await;
    assert!(actions.iter().any(|r| r["action"] == "account_linked"));
    assert!(actions.iter().filter(|r| r["action"] == "sign_in").count() >= 2);
}

#[tokio::test]
async fn providers_list_and_signin_page() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let v: Value = s
        .anon(Method::GET, "/auth/providers")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        v,
        json!([{"id": "oidc", "name": "Test OIDC"}, {"id": "github", "name": "github"}])
    );
    // The refusal page is the editor's page.
    let r = s
        .anon(Method::GET, "/auth/refused?reason=signup_closed")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.text().await.unwrap().contains("editor"));
    let r = s
        .anon(Method::GET, "/auth/nope/start")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
}

#[tokio::test]
async fn refusals_create_nothing() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_SIGNUP".into(), "invite".into());
    })
    .await;
    // email_unverified, with both providers.
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("u1", "u1@example.com").unverified())
            .await
            .refused(),
        "email_unverified"
    );
    assert_eq!(
        s.sign_in("github", FakeUser::new("77", "u1@example.com").unverified())
            .await
            .refused(),
        "email_unverified"
    );
    // signup_closed: invite mode, no invitation.
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("u2", "u2@example.com"))
            .await
            .refused(),
        "signup_closed"
    );
    assert!(s
        .state
        .store
        .user_by_email("u2@example.com")
        .await
        .unwrap()
        .is_none());
    // The admin list is invited.
    let admin = s.admin().await;
    let me: Value = s
        .as_browser(&admin, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["admin"], true);
    // A pending grant invites, and becomes a user grant at sign-in.
    let doc = s.create_doc(&admin, "Shared", DOC).await;
    let g = s.grant(&admin, &doc, "u2@example.com", "viewer").await;
    assert_eq!(g["pending"], true);
    assert_eq!(g["user"], Value::Null);
    let u2 = s
        .sign_in("oidc", FakeUser::new("u2", "u2@example.com"))
        .await
        .unwrap();
    let r = s
        .as_browser(&u2, Method::GET, &format!("/api/documents/{doc}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let grants: Value = s
        .as_browser(&admin, Method::GET, &format!("/api/documents/{doc}/grants"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(grants[0]["pending"], false);
    assert_eq!(grants[0]["user"]["id"], u2.id.as_str());

    // domain_blocked, for signup and for an existing account (which is also disabled).
    let r = s
        .as_browser(&admin, Method::POST, "/api/admin/blocked-domains")
        .json(&json!({"domain": "blocked.example"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("b1", "b1@blocked.example"))
            .await
            .refused(),
        "domain_blocked"
    );
    let actions = s.audit_actions().await;
    assert!(actions
        .iter()
        .any(|r| r["action"] == "signup_refused" && r["detail"]["reason"] == "domain_blocked"));
    assert!(actions
        .iter()
        .any(|r| r["action"] == "signup_refused" && r["detail"]["reason"] == "email_unverified"));
    assert!(actions
        .iter()
        .any(|r| r["action"] == "signup_refused" && r["detail"]["reason"] == "signup_closed"));
    // A refusal is one audit row, never both kinds.
    assert!(!actions
        .iter()
        .any(|r| r["action"] == "sign_in_failed" && r["detail"]["reason"] == "signup_closed"));

    // disabled.
    let r = s
        .as_browser(
            &admin,
            Method::POST,
            &format!("/api/admin/users/{}/disable", u2.id),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("u2", "u2@example.com"))
            .await
            .refused(),
        "disabled"
    );
    let r = s
        .as_browser(&u2, Method::GET, "/api/me")
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.status(),
        401,
        "a disabled account loses its sessions at once"
    );
}

#[tokio::test]
async fn existing_account_on_newly_blocked_domain_is_disabled() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let admin = s.admin().await;
    let x = s
        .sign_in("oidc", FakeUser::new("x", "x@corp.example"))
        .await
        .unwrap();
    s.as_browser(&admin, Method::POST, "/api/admin/blocked-domains")
        .json(&json!({"domain": "corp.example"}))
        .send()
        .await
        .unwrap();
    assert_eq!(
        s.as_browser(&x, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("x", "x@corp.example"))
            .await
            .refused(),
        "domain_blocked"
    );
    let r = s
        .as_browser(
            &admin,
            Method::DELETE,
            "/api/admin/blocked-domains/corp.example",
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    // Unblocking does not re-enable; an admin does.
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("x", "x@corp.example"))
            .await
            .refused(),
        "disabled"
    );
}

#[tokio::test]
async fn allowlist_mode() {
    let db = require_db!();
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_SIGNUP".into(), "allowlist".into());
        e.insert(
            "DIAGROVE_SIGNUP_ALLOW".into(),
            "solo@else.example,@good.example".into(),
        );
    })
    .await;
    s.sign_in("oidc", FakeUser::new("a", "a@good.example"))
        .await
        .unwrap();
    s.sign_in("oidc", FakeUser::new("b", "solo@else.example"))
        .await
        .unwrap();
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("c", "c@else.example"))
            .await
            .refused(),
        "signup_closed"
    );
    // Admin changes win over the environment.
    let admin = s.admin().await;
    let r = s
        .as_browser(&admin, Method::PUT, "/api/admin/settings")
        .json(&json!({"signup": "open"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    s.sign_in("oidc", FakeUser::new("c", "c@else.example"))
        .await
        .unwrap();
}

#[tokio::test]
async fn id_token_checks() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let u = || FakeUser::new("t", "t@example.com");
    for (name, f) in [
        (
            "wrong issuer",
            Faults {
                wrong_issuer: true,
                ..Default::default()
            },
        ),
        (
            "wrong audience",
            Faults {
                wrong_audience: true,
                ..Default::default()
            },
        ),
        (
            "expired",
            Faults {
                expired: true,
                ..Default::default()
            },
        ),
        (
            "wrong nonce",
            Faults {
                wrong_nonce: true,
                ..Default::default()
            },
        ),
        (
            "bad signature",
            Faults {
                bad_signature: true,
                ..Default::default()
            },
        ),
        (
            "alg none",
            Faults {
                alg_none: true,
                ..Default::default()
            },
        ),
    ] {
        assert_eq!(
            s.sign_in_with("oidc", u(), f).await.refused(),
            "provider_error",
            "{name}"
        );
    }
    assert!(s
        .state
        .store
        .user_by_email("t@example.com")
        .await
        .unwrap()
        .is_none());
    s.sign_in("oidc", u()).await.unwrap();
}

#[tokio::test]
async fn state_checks() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let user = FakeUser::new("st", "st@example.com");
    // Missing flow cookie.
    let (loc, _flow) = s.start_sign_in("oidc", "/").await;
    let cb = s.idp.authorize(&loc, user.clone(), Faults::default());
    assert_eq!(
        s.finish(s.callback(&cb, None).await).await.refused(),
        "state_invalid"
    );
    // A flow cookie from another sign-in (foreign state).
    let (loc1, _) = s.start_sign_in("oidc", "/").await;
    let (_, flow2) = s.start_sign_in("oidc", "/").await;
    let cb = s.idp.authorize(&loc1, user.clone(), Faults::default());
    assert_eq!(
        s.finish(s.callback(&cb, Some(&flow2)).await)
            .await
            .refused(),
        "state_invalid"
    );
    // A tampered cookie.
    let (loc, flow) = s.start_sign_in("oidc", "/").await;
    let cb = s.idp.authorize(&loc, user.clone(), Faults::default());
    let tampered = format!("{}x", flow);
    assert_eq!(
        s.finish(s.callback(&cb, Some(&tampered)).await)
            .await
            .refused(),
        "state_invalid"
    );
    // Reuse: a state works once.
    let (loc, flow) = s.start_sign_in("oidc", "/").await;
    let cb = s.idp.authorize(&loc, user.clone(), Faults::default());
    s.finish(s.callback(&cb, Some(&flow)).await).await.unwrap();
    assert_eq!(
        s.finish(s.callback(&cb, Some(&flow)).await).await.refused(),
        "state_invalid"
    );
    // Expired flow (10 minutes).
    let (loc, flow) = s.start_sign_in("oidc", "/").await;
    s.advance(601).await;
    let cb = s.idp.authorize(&loc, user.clone(), Faults::default());
    assert_eq!(
        s.finish(s.callback(&cb, Some(&flow)).await).await.refused(),
        "state_invalid"
    );
    // Provider error parameter.
    let (_, flow) = s.start_sign_in("oidc", "/").await;
    let r = s
        .callback("/auth/oidc/callback?error=access_denied", Some(&flow))
        .await;
    let reason = s.finish(r).await.refused();
    assert!(reason == "state_invalid" || reason == "provider_error");
}

#[tokio::test]
async fn return_to_must_be_local() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    for bad in [
        "https://evil.example/",
        "//evil.example/x",
        "/\\evil.example",
        "evil",
    ] {
        let enc: String = url::form_urlencoded::byte_serialize(bad.as_bytes()).collect();
        let r = s
            .anon(Method::GET, &format!("/auth/oidc/start?return_to={enc}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 400, "{bad}");
    }
    let (loc, flow) = s.start_sign_in("oidc", "%2Fs%2Fabc%3Fx%3D1").await;
    let cb = s
        .idp
        .authorize(&loc, FakeUser::new("r", "r@example.com"), Faults::default());
    let r = s.callback(&cb, Some(&flow)).await;
    assert_eq!(r.headers()["location"], "/s/abc?x=1");
}

#[tokio::test]
async fn session_cookie_logout_and_csrf() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let (loc, flow) = s.start_sign_in("oidc", "/").await;
    let cb = s
        .idp
        .authorize(&loc, FakeUser::new("c", "c@example.com"), Faults::default());
    let r = s.callback(&cb, Some(&flow)).await;
    let sc = set_cookie_value(&r, "diagrove_session")
        .unwrap()
        .to_string();
    for attr in ["HttpOnly", "Secure", "SameSite=Lax", "Path=/"] {
        assert!(sc.split("; ").any(|a| a == attr), "{attr} missing in {sc}");
    }
    assert!(!sc.contains("Domain"));
    let b = s.finish(r).await.unwrap();

    // State-changing requests need the CSRF header and a matching Origin.
    let no_csrf = s
        .http
        .post(s.url("/api/documents"))
        .header("cookie", &b.cookie)
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(no_csrf.status(), 403);
    assert_eq!(no_csrf.json::<Value>().await.unwrap()["error"], "csrf");
    let wrong = s
        .http
        .post(s.url("/api/documents"))
        .header("cookie", &b.cookie)
        .header("x-diagrove-csrf", "nope")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), 403);
    let foreign = s
        .http
        .post(s.url("/api/documents"))
        .header("cookie", &b.cookie)
        .header("x-diagrove-csrf", &b.csrf)
        .header("origin", "https://evil.example")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);
    let no_origin = s
        .http
        .post(s.url("/api/documents"))
        .header("cookie", &b.cookie)
        .header("x-diagrove-csrf", &b.csrf)
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(no_origin.status(), 201);
    // Signed out.
    assert_eq!(
        s.anon(Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    // Logout deletes the session server-side.
    let r = s
        .as_browser(&b, Method::POST, "/auth/logout")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    assert!(set_cookie_value(&r, "diagrove_session")
        .unwrap()
        .contains("Max-Age=0"));
    assert_eq!(
        s.as_browser(&b, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert!(s
        .audit_actions()
        .await
        .iter()
        .any(|r| r["action"] == "sign_out"));
}

#[tokio::test]
async fn idle_and_absolute_expiry() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let b = s.user("idle").await;
    s.advance(13 * 86400).await;
    assert_eq!(
        s.as_browser(&b, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    s.advance(13 * 86400).await;
    assert_eq!(
        s.as_browser(&b, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        200,
        "used within 14 days"
    );
    s.advance(15 * 86400).await;
    assert_eq!(
        s.as_browser(&b, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status(),
        401,
        "idle over 14 days"
    );

    let c = s.user("abs").await;
    for _ in 0..3 {
        s.advance(10 * 86400).await;
        let st = s
            .as_browser(&c, Method::GET, "/api/me")
            .send()
            .await
            .unwrap()
            .status();
        if st == 401 {
            return;
        }
    }
    panic!("session lived past 30 days");
}

#[tokio::test]
async fn link_account_step() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    let a = s.user("linker").await;
    // Linking an identity with a different email, started while signed in.
    let r = s
        .as_browser(&a, Method::POST, "/auth/github/link/start")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let flow = cookie_pair(set_cookie_value(&r, "diagrove_oauth").unwrap());
    let loc = r.json::<Value>().await.unwrap()["url"]
        .as_str()
        .unwrap()
        .to_string();
    let cb = s.idp.authorize(
        &loc,
        FakeUser::new("9001", "other-address@example.org"),
        Faults::default(),
    );
    let r = s.callback(&cb, Some(&flow)).await;
    assert_eq!(r.status(), 302);
    assert_eq!(r.headers()["location"], "/");
    let me: Value = s
        .as_browser(&a, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(me["identities"].as_array().unwrap().len(), 2);
    // That identity now signs in to the same account.
    let again = s
        .sign_in("github", FakeUser::new("9001", "other-address@example.org"))
        .await
        .unwrap();
    assert_eq!(again.id, a.id);
    // Without the CSRF header the link start is refused; signed out, 401.
    let r = s
        .http
        .post(s.url("/auth/github/link/start"))
        .header("cookie", &a.cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let r = s
        .anon(Method::POST, "/auth/github/link/start")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 401);
    assert!(s
        .audit_actions()
        .await
        .iter()
        .any(|r| r["action"] == "account_linked"));
}

#[tokio::test]
async fn jwks_refetched_when_a_reused_kid_fails_at_most_once_a_minute() {
    let db = require_db!();
    let s = TestServer::start(&db).await;
    s.sign_in("oidc", FakeUser::new("rot", "rot@example.com"))
        .await
        .unwrap();
    s.idp.rotate_key_same_kid();
    // Keys were fetched under a minute ago: no refetch, so the new key is unknown.
    assert_eq!(
        s.sign_in("oidc", FakeUser::new("rot", "rot@example.com"))
            .await
            .refused(),
        "provider_error"
    );
    // A minute later the failing signature forces one refetch, and sign-in works.
    s.advance(61).await;
    s.sign_in("oidc", FakeUser::new("rot", "rot@example.com"))
        .await
        .unwrap();
}
