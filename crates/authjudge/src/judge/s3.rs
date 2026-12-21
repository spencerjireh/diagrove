//! S3: sessions behave.

use serde_json::json;

use super::s1::{create_doc, grant, link, token};
use super::{case, drawio, need, Body, Browser, Case, Check, Ctx, Ended, Expect, Fail, User, T};
use crate::ensure;
use crate::http::Response;
use crate::setup::{GITHUB, OIDC};
use crate::time::DAY;

const SESSIONS: &str = "08 Sessions: a random session id in a cookie diagrove_session: HttpOnly, Secure, SameSite=Lax, Path=/, no Domain. Idle expiry 14 days, absolute 30 days. Sign-out deletes the session row. Disabling an account deletes its sessions";
const CSRF: &str = "08 Sessions: every state-changing request from a browser must carry the header X-Diagrove-CSRF equal to the value from GET /api/me, and an Origin equal to DIAGROVE_PUBLIC_URL when the browser sends one. Requests authenticated by an agent token are exempt";

fn alive(b: &mut Browser) -> bool {
    b.get("/api/me").status == 200
}

/// A state-changing request, made by `u`, with what proves it changed nothing.
struct Probe {
    name: &'static str,
    run: fn(&Ctx, &mut User, &mut Browser, &mut Fx) -> Response,
}

struct Fx {
    doc: String,
    version: String,
    token: String,
    grant: String,
}

fn fx(ctx: &Ctx, u: &mut User) -> Result<Fx, Fail> {
    let (doc, version, _) = create_doc(u, "csrf", 0)?;
    let (token, _) = token(ctx, u, "read", None, None)?;
    let email = ctx.email("grantee", None);
    let grant = grant(u, &doc, &email, "viewer")?;
    Ok(Fx {
        doc,
        version,
        token,
        grant,
    })
}

/// What a refused request must leave as it was, read with the user's own
/// session.
fn state(u: &mut User, fx: &Fx) -> String {
    let mut parts = Vec::new();
    for p in [
        format!("/api/documents/{}", fx.doc),
        format!("/api/documents/{}/meta", fx.doc),
        format!("/api/documents/{}/grants", fx.doc),
        format!("/api/documents/{}/links", fx.doc),
        "/api/tokens".into(),
        "/api/documents?scope=owned".into(),
    ] {
        let r = u.b.get(&p);
        let mut body = r.text_body();
        if p.ends_with("/meta") || p.contains("scope=") {
            // updated_at and order are stable; the whole body is compared.
            body = body.replace(' ', "");
        }
        parts.push(format!(
            "{p} {} {}",
            r.status,
            crate::jwt::sha256_hex(body.as_bytes())
        ));
    }
    parts.push(format!("me {}", u.b.get("/api/me").status));
    parts.join("\n")
}

const PROBES: &[Probe] = &[
    Probe {
        name: "POST /api/documents",
        run: |_, _, b, _| {
            b.send(
                "POST",
                "/api/documents",
                &[("X-Diagrove-Title", "csrf")],
                Body::Xml(&drawio("csrf", 0)),
            )
        },
    },
    Probe {
        name: "PUT /api/documents/{id}",
        run: |_, _, b, f| {
            b.send(
                "PUT",
                &format!("/api/documents/{}", f.doc),
                &[("If-Match", &format!("\"{}\"", f.version))],
                Body::Xml(&drawio("csrf save", 0)),
            )
        },
    },
    Probe {
        name: "PATCH /api/documents/{id}",
        run: |_, _, b, f| {
            b.patch(
                &format!("/api/documents/{}", f.doc),
                &json!({"title": "csrf"}),
            )
        },
    },
    Probe {
        name: "DELETE /api/documents/{id}",
        run: |_, _, b, f| b.delete(&format!("/api/documents/{}", f.doc)),
    },
    Probe {
        name: "POST /api/documents/{id}/images",
        run: |_, _, b, f| {
            b.send(
                "POST",
                &format!("/api/documents/{}/images", f.doc),
                &[],
                Body::Raw(&super::png("csrf", 100), "image/png"),
            )
        },
    },
    Probe {
        name: "POST grants",
        run: |c, _, b, f| {
            b.post(
                &format!("/api/documents/{}/grants", f.doc),
                &json!({"email": c.email("csrf", None), "role": "editor"}),
            )
        },
    },
    Probe {
        name: "PATCH grants",
        run: |_, _, b, f| {
            b.patch(
                &format!("/api/documents/{}/grants/{}", f.doc, f.grant),
                &json!({"role": "editor"}),
            )
        },
    },
    Probe {
        name: "DELETE grants",
        run: |_, _, b, f| b.delete(&format!("/api/documents/{}/grants/{}", f.doc, f.grant)),
    },
    Probe {
        name: "POST links",
        run: |_, _, b, f| {
            b.post(
                &format!("/api/documents/{}/links", f.doc),
                &json!({"role": "viewer"}),
            )
        },
    },
    Probe {
        name: "POST /api/tokens",
        run: |_, _, b, _| {
            b.post(
                "/api/tokens",
                &json!({"name": "csrf", "scope": "edit", "documents": null}),
            )
        },
    },
    Probe {
        name: "DELETE /api/tokens/{id}",
        run: |_, _, b, f| b.delete(&format!("/api/tokens/{}", f.token)),
    },
    Probe {
        name: "POST /auth/logout",
        run: |_, _, b, _| b.post_empty("/auth/logout"),
    },
    Probe {
        name: "DELETE /api/me",
        run: |_, u, b, _| b.delete_json("/api/me", &json!({"confirm_email": u.email})),
    },
];

#[derive(Clone, Copy)]
enum Spoil {
    NoHeader,
    OtherSessionsHeader,
    ForeignOrigin,
}

fn csrf_case(t: &mut T, probe: &Probe, spoil: Spoil) -> Check {
    let ctx = t.ctx;
    let mut u = ctx.user("csrf")?;
    let mut f = fx(ctx, &mut u)?;
    let before = state(&mut u, &f);
    let mut b = u.b.clone();
    match spoil {
        Spoil::NoHeader => b.send_csrf = false,
        Spoil::OtherSessionsHeader => {
            let mut other = ctx.user("other")?;
            let _ = other.b.me();
            b.csrf = other.b.csrf.clone();
        }
        Spoil::ForeignOrigin => b.origin = Some("http://evil.test".into()),
    }
    let r = (probe.run)(ctx, &mut u, &mut b, &mut f);
    ensure!(
        r.status == 403,
        "answered {} ({}), expected 403 csrf",
        r.status,
        r.error_code().unwrap_or_default()
    );
    ensure!(
        r.error_code().as_deref() == Some("csrf"),
        "error code {:?}, expected csrf",
        r.error_code()
    );
    let after = state(&mut u, &f);
    ensure!(before == after, "the refused request changed something");
    Ok(())
}

fn admin_csrf(t: &mut T, spoil: Spoil) -> Check {
    let ctx = t.ctx;
    let a = ctx.admin()?;
    let mut b = a.b.clone();
    let before = b.get("/api/admin/settings").text_body();
    match spoil {
        Spoil::NoHeader => b.send_csrf = false,
        Spoil::OtherSessionsHeader => {
            let mut other = ctx.user("other")?;
            let _ = other.b.me();
            b.csrf = other.b.csrf.clone();
        }
        Spoil::ForeignOrigin => b.origin = Some("http://evil.test".into()),
    }
    let r = b.put_json("/api/admin/settings", &json!({"signup": "invite"}));
    let mut a2 = ctx.admin()?;
    let after = a2.b.get("/api/admin/settings").text_body();
    if after != before {
        let _ = ctx.settings(serde_json::from_str(&before).unwrap_or(json!({"signup": "open"})));
    }
    ensure!(
        r.status == 403 && r.error_code().as_deref() == Some("csrf"),
        "answered {} {:?}, expected 403 csrf",
        r.status,
        r.error_code()
    );
    ensure!(before == after, "the refused request changed the settings");
    Ok(())
}

fn cookie_attrs(t: &mut T) -> Check {
    let ctx = t.ctx;
    let email = ctx.email("cookie", None);
    let pid = ctx
        .providers
        .idp
        .add(crate::idp::Profile::oidc(&email, true));
    let mut b = ctx.browser();
    let f = ctx.flow(&mut b, OIDC, &pid, "/");
    let cb = need(f.callback_url, "a callback")?;
    let (r, e) = ctx.finish(&mut b, &cb);
    ensure!(matches!(e, Ended::SignedIn(_)), "sign-in ended {e:?}");
    let set = r
        .headers_named("set-cookie")
        .into_iter()
        .find(|c| c.starts_with("diagrove_session="))
        .map(str::to_owned);
    let set = need(set, "a diagrove_session Set-Cookie")?;
    let attrs: Vec<String> = set
        .split(';')
        .skip(1)
        .map(|a| a.trim().to_ascii_lowercase())
        .collect();
    let has = |a: &str| attrs.iter().any(|x| x == a);
    ensure!(has("httponly"), "no HttpOnly: {set}");
    ensure!(has("secure"), "no Secure: {set}");
    ensure!(has("samesite=lax"), "not SameSite=Lax: {set}");
    ensure!(has("path=/"), "not Path=/: {set}");
    ensure!(
        !attrs.iter().any(|x| x.starts_with("domain=")),
        "has a Domain: {set}"
    );
    let value = set
        .split(';')
        .next()
        .unwrap_or("")
        .trim_start_matches("diagrove_session=");
    ensure!(
        value.len() >= 22,
        "the session id is {} characters; 08 asks for a random id",
        value.len()
    );
    Ok(())
}

fn idle(t: &mut T, wait: i64, alive_after: bool) -> Check {
    let ctx = t.ctx;
    let mut u = ctx.user("idle")?;
    ctx.advance(wait)?;
    let a = alive(&mut u.b);
    ensure!(
        a == alive_after,
        "after {} hours idle the session is {}",
        wait / 3600,
        if a { "alive" } else { "gone" }
    );
    Ok(())
}

fn absolute(t: &mut T) -> Check {
    let ctx = t.ctx;
    let mut u = ctx.user("absolute")?;
    for (step, total) in [(10, 10), (10, 20), (9, 29)] {
        ctx.advance(step * DAY)?;
        ensure!(alive(&mut u.b), "a session in use ended after {total} days");
    }
    ctx.advance(2 * DAY)?;
    ensure!(
        !alive(&mut u.b),
        "a session in use still works after 31 days"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let mut out = vec![
        case(
            "S3",
            "cookie",
            "the session cookie has the attributes 08 names",
            SESSIONS,
            cookie_attrs,
        ),
        case(
            "S3",
            "cookie",
            "no token appears in browser-readable places",
            "08 Sessions: no tokens in browser storage; the browser API uses the cookie only",
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("nostorage")?;
                let v = need(u.b.me(), "/api/me")?;
                let sid = need(u.b.session(), "a session cookie")?;
                ensure!(
                    !v.to_string().contains(&sid),
                    "/api/me shows the session id"
                );
                Ok(())
            },
        ),
        case(
            "S3",
            "logout",
            "sign-out ends the session on the server",
            SESSIONS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("logout")?;
                let sid = need(u.b.session(), "a session cookie")?;
                let r = u.b.post_empty("/auth/logout");
                ensure!(r.status == 204, "sign-out answered {}", r.status);
                ensure!(u.b.session().is_none(), "the cookie was not cleared");
                let mut replay = ctx.browser();
                replay.set_cookie(&ctx.server, "diagrove_session", &sid);
                ensure!(
                    replay.get("/api/me").status == 401,
                    "the old session id still works after sign-out"
                );
                t.expect(Expect::new("sign_out").target(&u.id));
                Ok(())
            },
        ),
        case(
            "S3",
            "logout",
            "sign-out of one session leaves the other session",
            SESSIONS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("twosessions")?;
                let mut second = ctx.browser();
                ensure!(
                    matches!(
                        ctx.sign_in(&mut second, OIDC, &u.profile, "/"),
                        Ended::SignedIn(_)
                    ),
                    "a second sign-in failed"
                );
                let _ = second.me();
                ensure!(
                    u.b.post_empty("/auth/logout").status == 204,
                    "sign-out failed"
                );
                ensure!(
                    alive(&mut second),
                    "signing out one browser ended the other's session"
                );
                Ok(())
            },
        ),
        case(
            "S3",
            "expiry",
            "a session idle for just under 14 days still works",
            SESSIONS,
            |t| idle(t, 14 * DAY - 3 * 3600, true),
        ),
        case(
            "S3",
            "expiry",
            "a session idle for over 14 days has ended",
            SESSIONS,
            |t| idle(t, 14 * DAY + 3 * 3600, false),
        ),
        case(
            "S3",
            "expiry",
            "a session in use ends after 30 days",
            SESSIONS,
            absolute,
        ),
        case(
            "S3",
            "disable",
            "disabling an account ends its sessions at once, for good",
            SESSIONS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("disabled")?;
                let mut second = ctx.browser();
                ensure!(
                    matches!(
                        ctx.sign_in(
                            &mut second,
                            GITHUB,
                            &ctx.providers
                                .idp
                                .add(crate::idp::Profile::github(&u.email, true)),
                            "/"
                        ),
                        Ended::SignedIn(_)
                    ),
                    "a second sign-in failed"
                );
                ctx.disable(&u.id)?;
                ensure!(!alive(&mut u.b), "the first session survives disabling");
                ensure!(!alive(&mut second), "the second session survives disabling");
                let mut b = ctx.browser();
                let e = ctx.sign_in(&mut b, OIDC, &u.profile, "/");
                ensure!(
                    e == Ended::Refused("disabled".into()),
                    "a disabled account's sign-in ended {e:?}, expected refused: disabled"
                );
                let mut a = ctx.admin()?;
                let r = a.b.post_empty(&format!("/api/admin/users/{}/enable", u.id));
                ensure!(r.status == 204, "enabling answered {}", r.status);
                ensure!(
                    !alive(&mut u.b),
                    "an old session works again after re-enabling: it was not deleted"
                );
                let mut fresh = ctx.browser();
                ensure!(
                    matches!(
                        ctx.sign_in(&mut fresh, OIDC, &u.profile, "/"),
                        Ended::SignedIn(_)
                    ),
                    "the re-enabled account cannot sign in"
                );
                t.expect(Expect::new("account_disabled").target(&u.id));
                t.expect(Expect::new("account_enabled").target(&u.id));
                t.expect(Expect::refusal("disabled").ip(&b.ip));
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "the right CSRF header without Origin is accepted",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("noorigin")?;
                u.b.origin = None;
                let r = u.b.send(
                    "POST",
                    "/api/documents",
                    &[("X-Diagrove-Title", "ok")],
                    Body::Xml(&drawio("ok", 0)),
                );
                ensure!(r.status == 201, "answered {}", r.status);
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "the right CSRF header and Origin are accepted",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("origin")?;
                let r = u.b.send(
                    "POST",
                    "/api/documents",
                    &[("X-Diagrove-Title", "ok")],
                    Body::Xml(&drawio("ok", 0)),
                );
                ensure!(r.status == 201, "answered {}", r.status);
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "a token needs no CSRF header and ignores Origin",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("agent")?;
                let (_, secret) = token(ctx, &mut u, "edit", None, None)?;
                let mut a = ctx.agent(&secret);
                let r = a.send(
                    "POST",
                    "/api/documents",
                    &[
                        ("X-Diagrove-Title", "agent"),
                        ("Origin", "http://evil.test"),
                    ],
                    Body::Xml(&drawio("agent", 0)),
                );
                ensure!(
                    r.status == 201,
                    "a token request without CSRF answered {}",
                    r.status
                );
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "a session cookie with a bearer-less CSRF-less GET still reads",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("get")?;
                let (doc, _, _) = create_doc(&mut u, "get", 0)?;
                u.b.send_csrf = false;
                ensure!(
                    u.b.get(&format!("/api/documents/{doc}")).status == 200,
                    "a GET without the header was refused"
                );
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "sign-in link start needs the CSRF header",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("linkcsrf")?;
                u.b.send_csrf = false;
                let r = u.b.post_empty(&format!("/auth/{GITHUB}/link/start"));
                ensure!(
                    r.status == 403 && r.error_code().as_deref() == Some("csrf"),
                    "answered {} {:?}",
                    r.status,
                    r.error_code()
                );
                Ok(())
            },
        ),
        case(
            "S3",
            "csrf",
            "the view-link and edit-link routes do not need CSRF (they are GET)",
            CSRF,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("links")?;
                let (doc, _, _) = create_doc(&mut u, "links", 0)?;
                let l = link(&mut u, &doc, "viewer", None)?;
                let mut out = ctx.browser();
                ensure!(
                    out.get(&format!("/api/links/{l}/document")).status == 200,
                    "the view link does not open"
                );
                Ok(())
            },
        ),
    ];
    for probe in PROBES {
        for (spoil, what) in [
            (Spoil::NoHeader, "without the CSRF header"),
            (
                Spoil::OtherSessionsHeader,
                "with another session's CSRF value",
            ),
            (Spoil::ForeignOrigin, "from a foreign Origin"),
        ] {
            out.push(case(
                "S3",
                "csrf",
                format!("{} {what} is refused", probe.name),
                CSRF,
                move |t| csrf_case(t, probe, spoil),
            ));
        }
    }
    for (spoil, what) in [
        (Spoil::NoHeader, "without the CSRF header"),
        (
            Spoil::OtherSessionsHeader,
            "with another session's CSRF value",
        ),
        (Spoil::ForeignOrigin, "from a foreign Origin"),
    ] {
        out.push(case(
            "S3",
            "csrf",
            format!("PUT /api/admin/settings {what} is refused"),
            CSRF,
            move |t| admin_csrf(t, spoil),
        ));
    }
    out
}
