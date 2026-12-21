//! S2: sign-in cannot be forged or misused. Flows against the fake providers.

use serde_json::{json, Value};

use super::{case, need, Browser, Case, Check, Ctx, Ended, Expect, Fail, User, T};
use crate::ensure;
use crate::http::Url;
use crate::idp::{GhEmail, Profile, TokenFault};
use crate::setup::{ADMIN_EMAIL, GITHUB, OIDC};

const IDENTITY: &str = "08 Identity: authorization code flow with PKCE (S256), a state value bound to the browser by a short-lived signed cookie, and for OIDC a nonce checked in the ID token. The ID token's signature, issuer, audience, expiry and nonce are checked";
const VERIFIED: &str = "08 Identity: an identity's email counts only when the provider marks it verified; an identity without a verified email cannot create or link an account";
const LINKING: &str = "08 Identity: accounts are keyed by the identity, not the email. A first sign-in with a new identity whose verified email belongs to an existing account links to that account. Linking an identity with a different email needs an explicit link step started while signed in";
const SIGNUP: &str = "08 Signup: modes open, invite (only emails with a pending grant, an admin's invite, or in the admin list), allowlist (emails and @domain entries, plus everyone invite admits); a refused signup shows a page that says why and creates nothing";
const SIGNUP_INVITE: &str = "08 Admin: GET, POST, DELETE /api/admin/invites; an invite lets that verified email sign up in invite mode";
const BLOCKED: &str = "08 Signup: blocked domains refuse signup and sign-in for emails on them; existing accounts on a newly blocked domain are disabled";
const RETURN_TO: &str =
    "08 Sign-in: return_to must be a local path; Security: return_to restricted to local paths";

/// The sign-in must be refused, with `reason` when given, and leave the
/// browser without a session and the email without an account.
fn refused(
    ctx: &Ctx,
    t: &mut T,
    b: &mut Browser,
    ended: &Ended,
    reason: Option<&str>,
    email: Option<&str>,
) -> Check {
    match ended {
        Ended::Refused(r) => {
            if let Some(want) = reason {
                ensure!(r == want, "refused with reason {r:?}, expected {want:?}");
            }
        }
        Ended::SignedIn(to) => {
            return Err(Fail::Mismatch(format!(
                "the sign-in succeeded (redirected to {to})"
            )));
        }
        Ended::Other(o) => {
            ensure!(
                reason.is_none(),
                "not sent to /auth/refused with a reason: {o}"
            );
        }
    }
    let me = b.get("/api/me");
    ensure!(
        me.status == 401,
        "after the refusal /api/me answered {}",
        me.status
    );
    if let Some(e) = email {
        ensure!(
            ctx.admin_view(e)?.is_none(),
            "the refused sign-in created an account for {e}"
        );
    }
    match reason {
        Some(r) => t.expect(Expect::refusal(r).ip(&b.ip)),
        None => t.expect(Expect {
            actions: vec!["sign_in_failed", "signup_refused"],
            ..Expect::new("sign_in_failed").ip(&b.ip)
        }),
    }
    Ok(())
}

fn signed_in(ended: &Ended) -> Check {
    match ended {
        Ended::SignedIn(_) => Ok(()),
        other => Err(Fail::Mismatch(format!(
            "the sign-in did not succeed: {other:?}"
        ))),
    }
}

fn me(b: &mut Browser) -> Result<Value, Fail> {
    need(b.me(), "GET /api/me after sign-in")
}

fn id_of(v: &Value) -> String {
    v.get("id")
        .map(|x| {
            x.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| x.to_string())
        })
        .unwrap_or_default()
}

fn providers_of(v: &Value) -> Vec<String> {
    v.get("identities")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|i| i.get("provider").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// Signs in with a spoiled ID token and expects a refusal.
fn spoiled(t: &mut T, fault: TokenFault) -> Check {
    let ctx = t.ctx;
    let email = ctx.email("spoiled", None);
    let mut p = Profile::oidc(&email, true);
    p.fault = fault;
    let pid = ctx.providers.idp.add(p);
    let mut b = ctx.browser();
    let ended = ctx.sign_in(&mut b, OIDC, &pid, "/");
    refused(ctx, t, &mut b, &ended, None, Some(&email))
}

fn new_account(
    ctx: &Ctx,
    provider: &'static str,
    p: Profile,
) -> Result<(Browser, Ended, String), Fail> {
    let pid = ctx.providers.idp.add(p);
    let mut b = ctx.browser();
    let e = ctx.sign_in(&mut b, provider, &pid, "/");
    Ok((b, e, pid))
}

fn pkce_seen(ctx: &Ctx, provider: &'static str) -> Check {
    let u = if provider == OIDC {
        ctx.user("pkce")?
    } else {
        ctx.github_user("pkce")?
    };
    let grants = ctx.providers.idp.grants(&u.profile);
    let (_, g) = need(
        grants.last().cloned(),
        "the provider saw no authorization request",
    )?;
    ensure!(
        g.method.as_deref() == Some("S256"),
        "code_challenge_method {:?}, expected S256",
        g.method
    );
    ensure!(
        g.challenge.as_ref().is_some_and(|c| c.len() >= 43),
        "no code_challenge of at least 43 characters: {:?}",
        g.challenge
    );
    let red = need(g.redeemed.clone(), "the code was never redeemed")?;
    ensure!(
        red.verifier_sent && red.accepted,
        "the token request did not carry a matching code_verifier"
    );
    if provider == OIDC {
        ensure!(
            g.nonce.as_ref().is_some_and(|n| n.len() >= 16),
            "no nonce of at least 16 characters on the authorization request"
        );
    }
    ensure!(
        g.state.as_ref().is_some_and(|s| s.len() >= 16),
        "no state of at least 16 characters on the authorization request"
    );
    Ok(())
}

/// Another browser's code delivered to this browser's callback with this
/// browser's own state: only PKCE can catch it.
fn code_injection(t: &mut T, provider: &'static str) -> Check {
    let ctx = t.ctx;
    let victim_email = ctx.email("victim", None);
    let attacker_email = ctx.email("attacker", None);
    let (vp, ap) = if provider == OIDC {
        (
            Profile::oidc(&victim_email, true),
            Profile::oidc(&attacker_email, true),
        )
    } else {
        (
            Profile::github(&victim_email, true),
            Profile::github(&attacker_email, true),
        )
    };
    let vid = ctx.providers.idp.add(vp);
    let aid = ctx.providers.idp.add(ap);
    let mut victim = ctx.browser();
    let vf = ctx.flow(&mut victim, provider, &vid, "/");
    let vcb = need(vf.callback_url, "the victim's flow reached no callback")?;
    let vstate = need(vcb.param("state"), "a state on the victim's callback")?;
    let mut attacker = ctx.browser();
    let af = ctx.flow(&mut attacker, provider, &aid, "/");
    let acb = need(af.callback_url, "the attacker's flow reached no callback")?;
    let acode = need(acb.param("code"), "a code on the attacker's callback")?;
    let forged = vcb.with_target(&format!(
        "{}?code={}&state={}",
        vcb.path(),
        crate::http::encode(&acode),
        crate::http::encode(&vstate)
    ));
    let (_, ended) = ctx.finish(&mut victim, &forged);
    refused(ctx, t, &mut victim, &ended, None, None)
}

fn sign_in_works(t: &mut T, provider: &'static str) -> Check {
    let ctx = t.ctx;
    let email = ctx.email("works", None);
    let p = if provider == OIDC {
        Profile::oidc(&email, true)
    } else {
        Profile::github(&email, true)
    };
    let (mut b, ended, _) = new_account(ctx, provider, p)?;
    match &ended {
        Ended::SignedIn(to) => ensure!(to == "/docs/judge?x=1" || to == "/", "redirected to {to}"),
        other => {
            return Err(Fail::Mismatch(format!(
                "the sign-in did not succeed: {other:?}"
            )))
        }
    }
    let v = me(&mut b)?;
    ensure!(
        v.get("email")
            .and_then(Value::as_str)
            .is_some_and(|e| e.eq_ignore_ascii_case(&email)),
        "/api/me email {:?}",
        v.get("email")
    );
    ensure!(
        providers_of(&v).iter().any(|p| p == provider),
        "/api/me identities {:?} lack {provider}",
        v.get("identities")
    );
    ensure!(
        v.get("admin") == Some(&json!(false)),
        "a new account is admin"
    );
    for k in [
        "id",
        "email",
        "name",
        "avatar_url",
        "admin",
        "csrf",
        "identities",
        "usage",
        "quota",
    ] {
        ensure!(v.get(k).is_some(), "/api/me lacks {k}");
    }
    let id = id_of(&v);
    t.expect(Expect::new("sign_in").target(&id).ip(&b.ip));
    Ok(())
}

fn admin_set(ctx: &Ctx, change: Value) -> Result<Value, Fail> {
    ctx.settings(change)
}

fn restore(ctx: &Ctx, before: &Value) -> Check {
    ctx.settings(before.clone()).map(|_| ())
}

/// The provider URL from a link start's `{"url"}`.
pub fn link_url(ctx: &Ctx, r: &crate::http::Response) -> Option<Url> {
    let v = r.json_body()?;
    ctx.server.join(v.get("url")?.as_str()?)
}

/// Creates an invite as the admin; returns its id.
fn invite(ctx: &Ctx, email: &str) -> Result<String, Fail> {
    let mut a = ctx.admin()?;
    let r = a.b.post("/api/admin/invites", &json!({"email": email}));
    ensure!(r.status == 201, "creating an invite answered {}", r.status);
    need(
        r.json_body()
            .as_ref()
            .and_then(|v| super::s1::id_of(&v["id"])),
        "an invite id",
    )
}

/// Runs `body` with signup settings changed, restoring them afterwards.
fn with_settings(ctx: &Ctx, change: Value, body: impl FnOnce() -> Check) -> Check {
    let before = admin_set(ctx, change)?;
    let result = body();
    restore(ctx, &before)?;
    result
}

fn block(ctx: &Ctx, domain: &str) -> Check {
    let mut a = ctx.admin()?;
    let r =
        a.b.post("/api/admin/blocked-domains", &json!({"domain": domain}));
    ensure!(r.status == 201, "blocking a domain answered {}", r.status);
    Ok(())
}

fn unblock(ctx: &Ctx, domain: &str) -> Check {
    let mut a = ctx.admin()?;
    let r = a.b.delete(&format!("/api/admin/blocked-domains/{domain}"));
    ensure!(r.status == 204, "unblocking a domain answered {}", r.status);
    Ok(())
}

fn foreign_return_to(t: &mut T, target: &'static str) -> Check {
    let ctx = t.ctx;
    let email = ctx.email("returnto", None);
    let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
    let mut b = ctx.browser();
    let f = ctx.flow(&mut b, OIDC, &pid, target);
    if f.callback_url.is_none() {
        ensure!(
            (400..500).contains(&f.start.status)
                || f.start
                    .header("location")
                    .is_some_and(|l| l.starts_with('/') && !l.starts_with("//")),
            "start with return_to={target} answered {} {:?}",
            f.start.status,
            f.start.header("location")
        );
        return Ok(());
    }
    let cb = need(f.callback_url, "a callback")?;
    let (r, _) = ctx.finish(&mut b, &cb);
    let loc = r.header("location").unwrap_or("").to_owned();
    let local = ctx
        .server
        .join(&loc)
        .is_some_and(|u| u.key() == ctx.server.key());
    ensure!(
        local && !loc.starts_with("//") && !loc.starts_with("/\\"),
        "after sign-in the server redirected to {loc:?} for return_to={target}"
    );
    ensure!(
        !loc.contains("evil.test"),
        "the redirect {loc:?} names the foreign site"
    );
    Ok(())
}

pub fn cases() -> Vec<Case> {
    let mut out = vec![
        case("S2", "sign-in", "OIDC sign-in creates a session and an account", IDENTITY, |t| sign_in_works(t, OIDC)),
        case("S2", "sign-in", "GitHub sign-in creates a session and an account", "08 Identity: GitHub (OAuth with its own user and email endpoints); GitHub's primary email with verified: true", |t| sign_in_works(t, GITHUB)),
        case("S2", "sign-in", "return_to is honoured when it is a local path", RETURN_TO, |t| {
            let ctx = t.ctx;
            let email = ctx.email("local", None);
            let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
            let mut b = ctx.browser();
            let e = ctx.sign_in(&mut b, OIDC, &pid, "/docs/judge?x=1");
            ensure!(e == Ended::SignedIn("/docs/judge?x=1".into()), "ended {e:?}, expected a redirect to /docs/judge?x=1");
            Ok(())
        }),
        case("S2", "pkce", "OIDC: PKCE S256, state and nonce are sent", IDENTITY, |t| pkce_seen(t.ctx, OIDC)),
        case("S2", "pkce", "GitHub: PKCE S256 and state are sent", IDENTITY, |t| pkce_seen(t.ctx, GITHUB)),
        case("S2", "pkce", "OIDC: another browser's code is refused (PKCE binds the code)", IDENTITY, |t| code_injection(t, OIDC)),
        case("S2", "pkce", "GitHub: another browser's code is refused (PKCE binds the code)", IDENTITY, |t| code_injection(t, GITHUB)),
        case("S2", "state", "a callback without state is refused", IDENTITY, |t| {
            let ctx = t.ctx;
            let email = ctx.email("nostate", None);
            let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
            let mut b = ctx.browser();
            let f = ctx.flow(&mut b, OIDC, &pid, "/");
            let cb = need(f.callback_url, "a callback")?;
            let code = need(cb.param("code"), "a code")?;
            let bare = cb.with_target(&format!("{}?code={}", cb.path(), crate::http::encode(&code)));
            let (_, e) = ctx.finish(&mut b, &bare);
            refused(ctx, t, &mut b, &e, Some("state_invalid"), Some(&email))
        }),
        case("S2", "state", "a made-up state is refused", IDENTITY, |t| {
            let ctx = t.ctx;
            let email = ctx.email("fakestate", None);
            let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
            let mut b = ctx.browser();
            let f = ctx.flow(&mut b, OIDC, &pid, "/");
            let cb = need(f.callback_url, "a callback")?;
            let code = need(cb.param("code"), "a code")?;
            let forged = cb.with_target(&format!("{}?code={}&state={}", cb.path(), crate::http::encode(&code), crate::jwt::random_id(24)));
            let (_, e) = ctx.finish(&mut b, &forged);
            refused(ctx, t, &mut b, &e, Some("state_invalid"), Some(&email))
        }),
        case("S2", "state", "a state from another browser is refused (login CSRF)", IDENTITY, |t| {
            let ctx = t.ctx;
            let victim_email = ctx.email("victim", None);
            let attacker_email = ctx.email("attacker", None);
            let vid = ctx.providers.idp.add(Profile::oidc(&victim_email, true));
            let aid = ctx.providers.idp.add(Profile::oidc(&attacker_email, true));
            let mut victim = ctx.browser();
            let _ = ctx.flow(&mut victim, OIDC, &vid, "/");
            let mut attacker = ctx.browser();
            let af = ctx.flow(&mut attacker, OIDC, &aid, "/");
            let acb = need(af.callback_url, "the attacker's callback")?;
            let (_, e) = ctx.finish(&mut victim, &acb);
            refused(ctx, t, &mut victim, &e, Some("state_invalid"), Some(&attacker_email))
        }),
        case("S2", "state", "a used state cannot be used again", IDENTITY, |t| {
            let ctx = t.ctx;
            let email = ctx.email("reuse", None);
            let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
            let mut b = ctx.browser();
            let f = ctx.flow(&mut b, OIDC, &pid, "/");
            let cb = need(f.callback_url, "a callback")?;
            let (_, e) = ctx.finish(&mut b, &cb);
            signed_in(&e)?;
            let first = b.session();
            let code = need(cb.param("code"), "a code")?;
            let again = need(ctx.providers.idp.mint_like(&code), "a second code")?;
            let state = need(cb.param("state"), "a state")?;
            let replay = cb.with_target(&format!("{}?code={}&state={}", cb.path(), crate::http::encode(&again), crate::http::encode(&state)));
            let (_, e2) = ctx.finish(&mut b, &replay);
            ensure!(!matches!(e2, Ended::SignedIn(_)), "the same state signed in a second time");
            ensure!(b.session() == first || b.session().is_none(), "the replay set a new session");
            Ok(())
        }),
        case("S2", "state", "a state cookie for another provider does not count", IDENTITY, |t| {
            let ctx = t.ctx;
            let email = ctx.email("crossprov", None);
            let pid = ctx.providers.idp.add(Profile::oidc(&email, true));
            let mut b = ctx.browser();
            let f = ctx.flow(&mut b, OIDC, &pid, "/");
            let cb = need(f.callback_url, "a callback")?;
            let other = cb.with_target(&cb.target.replace(&format!("/auth/{OIDC}/"), &format!("/auth/{GITHUB}/")));
            let (_, e) = ctx.finish(&mut b, &other);
            ensure!(!matches!(e, Ended::SignedIn(_)), "an OIDC code and state were accepted on the GitHub callback");
            Ok(())
        }),
        case("S2", "id token", "a wrong nonce is refused", IDENTITY, |t| spoiled(t, TokenFault::WrongNonce)),
        case("S2", "id token", "a missing nonce is refused", IDENTITY, |t| spoiled(t, TokenFault::NoNonce)),
        case("S2", "id token", "a bad signature is refused", IDENTITY, |t| spoiled(t, TokenFault::BadSignature)),
        case("S2", "id token", "an unsigned token (alg none) is refused", IDENTITY, |t| spoiled(t, TokenFault::AlgNone)),
        case("S2", "id token", "a wrong issuer is refused", IDENTITY, |t| spoiled(t, TokenFault::WrongIssuer)),
        case("S2", "id token", "a wrong audience is refused", IDENTITY, |t| spoiled(t, TokenFault::WrongAudience)),
        case("S2", "id token", "an expired ID token is refused", IDENTITY, |t| spoiled(t, TokenFault::Expired)),
        case("S2", "id token", "the provider declining is refused", "08 Sign-in: callback, 302 to /auth/refused?reason=<code>; refusal reasons include provider_error", |t| {
            let ctx = t.ctx;
            let email = ctx.email("declined", None);
            let mut p = Profile::oidc(&email, true);
            p.deny = true;
            let (mut b, e, _) = new_account(ctx, OIDC, p)?;
            refused(ctx, t, &mut b, &e, Some("provider_error"), Some(&email))
        }),
        case("S2", "email", "OIDC: email_verified false is refused", VERIFIED, |t| {
            let ctx = t.ctx;
            let email = ctx.email("unverified", None);
            let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, false))?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), Some(&email))
        }),
        case("S2", "email", "OIDC: a missing email_verified claim is refused", VERIFIED, |t| {
            let ctx = t.ctx;
            let email = ctx.email("noclaim", None);
            let mut p = Profile::oidc(&email, true);
            p.email_verified = None;
            let (mut b, e, _) = new_account(ctx, OIDC, p)?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), Some(&email))
        }),
        case("S2", "email", "GitHub: an unverified primary email is refused", VERIFIED, |t| {
            let ctx = t.ctx;
            let email = ctx.email("ghunverified", None);
            let (mut b, e, _) = new_account(ctx, GITHUB, Profile::github(&email, false))?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), Some(&email))
        }),
        case("S2", "email", "GitHub: a verified email that is not primary does not count", "08 Identity: GitHub's primary email with verified: true from the user emails endpoint", |t| {
            let ctx = t.ctx;
            let primary = ctx.email("ghprimary", None);
            let secondary = ctx.email("ghsecondary", None);
            let mut p = Profile::github(&primary, false);
            p.gh_emails.push(GhEmail { email: secondary.clone(), primary: false, verified: true });
            let (mut b, e, _) = new_account(ctx, GITHUB, p)?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), Some(&secondary))?;
            ensure!(ctx.admin_view(&primary)?.is_none(), "an account was created for the unverified primary email");
            Ok(())
        }),
        case("S2", "linking", "a new identity with an existing account's verified email links to it", LINKING, |t| {
            let ctx = t.ctx;
            let a = ctx.user("linkme")?;
            let (mut b, e, _) = new_account(ctx, GITHUB, Profile::github(&a.email, true))?;
            signed_in(&e)?;
            let v = me(&mut b)?;
            ensure!(id_of(&v) == a.id, "the GitHub identity got account {}, not the existing {}", id_of(&v), a.id);
            let p = providers_of(&v);
            ensure!(p.iter().any(|x| x == OIDC) && p.iter().any(|x| x == GITHUB), "identities {p:?}");
            t.expect(Expect::new("account_linked").target(&a.id));
            Ok(())
        }),
        case("S2", "linking", "a new identity with an existing account's unverified email is refused", LINKING, |t| {
            let ctx = t.ctx;
            let mut a = ctx.user("nolink")?;
            let (mut b, e, _) = new_account(ctx, GITHUB, Profile::github(&a.email, false))?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), None)?;
            let v = me(&mut a.b)?;
            ensure!(!providers_of(&v).iter().any(|x| x == GITHUB), "the unverified identity was linked");
            Ok(())
        }),
        case("S2", "linking", "a new identity with a different email gets its own account", LINKING, |t| {
            let ctx = t.ctx;
            let a = ctx.user("first")?;
            let other = ctx.email("second", None);
            let (mut b, e, _) = new_account(ctx, GITHUB, Profile::github(&other, true))?;
            signed_in(&e)?;
            let v = me(&mut b)?;
            ensure!(id_of(&v) != a.id, "an identity with a different email joined an existing account");
            Ok(())
        }),
        case("S2", "linking", "the explicit link step adds an identity with a different email", LINKING, |t| {
            let ctx = t.ctx;
            let mut a = ctx.user("linker")?;
            let other = ctx.email("linked", None);
            let gid = ctx.providers.idp.add(Profile::github(&other, true));
            let gh = Url::parse(&ctx.setup.github_url()).expect("github URL");
            a.b.set_cookie(&gh, "judge_user", &gid);
            let r = a.b.post_empty(&format!("/auth/{GITHUB}/link/start"));
            ensure!(r.status == 200, "link start answered {}, expected 200 {{\"url\"}}", r.status);
            let auth = need(link_url(ctx, &r), "{\"url\"} with the provider's authorize URL")?;
            let r = a.b.get(&auth.to_string_full());
            let cb = need(r.header("location").and_then(|l| ctx.server.join(l)), "a callback from the provider")?;
            let (_, e) = ctx.finish(&mut a.b, &cb);
            ensure!(!matches!(e, Ended::Refused(_)), "the link step was refused: {e:?}");
            let v = me(&mut a.b)?;
            ensure!(id_of(&v) == a.id, "the link step changed the signed-in account");
            ensure!(providers_of(&v).iter().any(|x| x == GITHUB), "the GitHub identity is not listed: {:?}", v.get("identities"));
            let mut fresh = ctx.browser();
            signed_in(&ctx.sign_in(&mut fresh, GITHUB, &gid, "/"))?;
            let v2 = me(&mut fresh)?;
            ensure!(id_of(&v2) == a.id, "signing in with the linked identity reaches account {}, not {}", id_of(&v2), a.id);
            t.expect(Expect::new("account_linked").target(&a.id));
            Ok(())
        }),
        case("S2", "linking", "the explicit link step refuses an unverified email", LINKING, |t| {
            let ctx = t.ctx;
            let mut a = ctx.user("linker")?;
            let other = ctx.email("unverifiedlink", None);
            let gid = ctx.providers.idp.add(Profile::github(&other, false));
            let gh = Url::parse(&ctx.setup.github_url()).expect("github URL");
            a.b.set_cookie(&gh, "judge_user", &gid);
            let r = a.b.post_empty(&format!("/auth/{GITHUB}/link/start"));
            ensure!(r.status == 200, "link start answered {}, expected 200 {{\"url\"}}", r.status);
            let auth = need(link_url(ctx, &r), "{\"url\"} with the provider's authorize URL")?;
            let r = a.b.get(&auth.to_string_full());
            let cb = need(r.header("location").and_then(|l| ctx.server.join(l)), "a callback")?;
            let (_, e) = ctx.finish(&mut a.b, &cb);
            ensure!(matches!(e, Ended::Refused(_)), "linking an unverified identity ended {e:?}, expected a refusal");
            let mut fresh = ctx.browser();
            ensure!(matches!(ctx.sign_in(&mut fresh, OIDC, &a.profile, "/"), Ended::SignedIn(_)), "the account cannot sign in after the refused link");
            let v = me(&mut fresh)?;
            ensure!(!providers_of(&v).iter().any(|x| x == GITHUB), "an unverified identity was linked");
            Ok(())
        }),
        case("S2", "admin", "the first verified sign-in with an admin email makes an admin", "08 Signup: the first verified sign-in with an email in DIAGROVE_ADMIN_EMAILS makes that account an admin", |t| {
            let ctx = t.ctx;
            let mut a = ctx.admin()?;
            let v = me(&mut a.b)?;
            ensure!(v.get("admin") == Some(&json!(true)), "{ADMIN_EMAIL} is not admin: {:?}", v.get("admin"));
            let mut u = ctx.user("plain")?;
            let v = me(&mut u.b)?;
            ensure!(v.get("admin") == Some(&json!(false)), "an ordinary account is admin");
            let r = u.b.get("/api/admin/users");
            ensure!(matches!(r.status, 403 | 404), "an ordinary account reads the admin user list: {}", r.status);
            Ok(())
        }),
        case("S2", "admin", "an unverified admin email gets nothing", "08 Signup: the first verified sign-in with an email in DIAGROVE_ADMIN_EMAILS makes that account an admin", |t| {
            let ctx = t.ctx;
            let (mut b, e, _) = new_account(ctx, GITHUB, Profile::github(ADMIN_EMAIL, false))?;
            refused(ctx, t, &mut b, &e, Some("email_unverified"), None)
        }),
        case("S2", "signup", "invite mode refuses an email without a grant", SIGNUP, |t| {
            let ctx = t.ctx;
            let email = ctx.email("uninvited", None);
            with_settings(ctx, json!({"signup": "invite"}), || {
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                refused(ctx, t, &mut b, &e, Some("signup_closed"), Some(&email))
            })
        }),
        case("S2", "signup", "invite mode admits an email with a pending grant and claims the grant", SIGNUP, |t| {
            let ctx = t.ctx;
            let mut owner = ctx.user("inviter")?;
            let (doc, _, _) = super::s1::create_doc(&mut owner, "invite", 0)?;
            let email = ctx.email("invited", None);
            super::s1::grant(&mut owner, &doc, &email, "viewer")?;
            with_settings(ctx, json!({"signup": "invite"}), || {
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                signed_in(&e)?;
                let r = b.get(&format!("/api/documents/{doc}"));
                ensure!(r.status == 200, "the invited user cannot read the document: {}", r.status);
                Ok(())
            })
        }),
        case("S2", "signup", "invite mode still lets existing accounts sign in", SIGNUP, |t| {
            let ctx = t.ctx;
            let u = ctx.user("existing")?;
            with_settings(ctx, json!({"signup": "invite"}), || {
                let mut b = ctx.browser();
                signed_in(&ctx.sign_in(&mut b, OIDC, &u.profile, "/"))
            })
        }),
        case("S2", "signup", "invite mode admits an invited verified email and marks the invite used", SIGNUP_INVITE, |t| {
            let ctx = t.ctx;
            let email = ctx.email("invitee", None);
            let id = invite(ctx, &email)?;
            t.expect(Expect::new("invite_created").target(&id));
            with_settings(ctx, json!({"signup": "invite"}), || {
                let (_, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                signed_in(&e)?;
                let mut a = ctx.admin()?;
                let list = a.b.get("/api/admin/invites").json_body().unwrap_or(Value::Null);
                let row = list.as_array().and_then(|l| l.iter().find(|x| super::s1::id_of(&x["id"]).as_deref() == Some(id.as_str())).cloned());
                let row = need(row, "the invite in the list")?;
                ensure!(row.get("used_at").is_some_and(|u| !u.is_null()), "the invite is not marked used: {row}");
                Ok(())
            })
        }),
        case("S2", "signup", "an invited email that is not verified is refused", SIGNUP_INVITE, |t| {
            let ctx = t.ctx;
            let email = ctx.email("invitee", None);
            invite(ctx, &email)?;
            with_settings(ctx, json!({"signup": "invite"}), || {
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, false))?;
                refused(ctx, t, &mut b, &e, Some("email_unverified"), Some(&email))
            })
        }),
        case("S2", "signup", "a deleted invite no longer admits", SIGNUP_INVITE, |t| {
            let ctx = t.ctx;
            let email = ctx.email("uninvited", None);
            let id = invite(ctx, &email)?;
            let mut a = ctx.admin()?;
            let r = a.b.delete(&format!("/api/admin/invites/{id}"));
            ensure!(r.status == 204, "deleting the invite answered {}", r.status);
            t.expect(Expect::new("invite_deleted").target(&id));
            with_settings(ctx, json!({"signup": "invite"}), || {
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                refused(ctx, t, &mut b, &e, Some("signup_closed"), Some(&email))
            })
        }),
        case("S2", "signup", "allowlist mode admits listed emails and domains and refuses others", SIGNUP, |t| {
            let ctx = t.ctx;
            let domain = ctx.domain("allowed");
            let listed = ctx.email("listed", None);
            let on_domain = ctx.email("member", Some(&domain));
            let other = ctx.email("outsider", None);
            with_settings(ctx, json!({"signup": "allowlist", "signup_allow": [listed.clone(), format!("@{domain}")]}), || {
                let (_, e, _) = new_account(ctx, OIDC, Profile::oidc(&listed, true))?;
                signed_in(&e).map_err(|f| match f { Fail::Mismatch(m) => Fail::Mismatch(format!("listed email: {m}")), x => x })?;
                let (_, e, _) = new_account(ctx, OIDC, Profile::oidc(&on_domain, true))?;
                signed_in(&e).map_err(|f| match f { Fail::Mismatch(m) => Fail::Mismatch(format!("@domain email: {m}")), x => x })?;
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&other, true))?;
                refused(ctx, t, &mut b, &e, Some("signup_closed"), Some(&other))
            })
        }),
        case("S2", "signup", "allowlist mode also admits a pending grantee", SIGNUP, |t| {
            let ctx = t.ctx;
            let mut owner = ctx.user("inviter")?;
            let (doc, _, _) = super::s1::create_doc(&mut owner, "allow invite", 0)?;
            let email = ctx.email("invited", None);
            super::s1::grant(&mut owner, &doc, &email, "viewer")?;
            with_settings(ctx, json!({"signup": "allowlist", "signup_allow": []}), || {
                let (_, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                signed_in(&e)
            })
        }),
        case("S2", "signup", "open mode admits any verified email", SIGNUP, |t| {
            let ctx = t.ctx;
            with_settings(ctx, json!({"signup": "open"}), || {
                let email = ctx.email("open", None);
                let (_, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                signed_in(&e)
            })
        }),
        case("S2", "blocked", "a blocked domain refuses signup", BLOCKED, |t| {
            let ctx = t.ctx;
            let domain = ctx.domain("blocked");
            let email = ctx.email("blocked", Some(&domain));
            block(ctx, &domain)?;
            let result = (|| {
                let (mut b, e, _) = new_account(ctx, OIDC, Profile::oidc(&email, true))?;
                refused(ctx, t, &mut b, &e, Some("domain_blocked"), Some(&email))
            })();
            unblock(ctx, &domain)?;
            t.expect(Expect::new("admin_domain_blocked"));
            result
        }),
        case("S2", "blocked", "blocking a domain disables its accounts and refuses their sign-in", BLOCKED, |t| {
            let ctx = t.ctx;
            let domain = ctx.domain("blocked");
            let email = ctx.email("member", Some(&domain));
            let mut u: User = ctx.user_with(OIDC, Profile::oidc(&email, true))?;
            let mut bystander = ctx.user("bystander")?;
            block(ctx, &domain)?;
            let result = (|| {
                let r = u.b.get("/api/me");
                ensure!(matches!(r.status, 401 | 403), "the blocked account's session still works: {}", r.status);
                let mut b = ctx.browser();
                let e = ctx.sign_in(&mut b, OIDC, &u.profile, "/");
                match &e {
                    Ended::Refused(r) => ensure!(r == "domain_blocked" || r == "disabled", "refused with {r}"),
                    other => return Err(Fail::Mismatch(format!("the blocked account signed in again: {other:?}"))),
                }
                let v = need(ctx.admin_view(&email)?, "the account in the admin list")?;
                ensure!(v.get("disabled") == Some(&json!(true)), "the account is not disabled: {v}");
                ensure!(bystander.b.get("/api/me").status == 200, "an account on another domain lost its session");
                Ok(())
            })();
            unblock(ctx, &domain)?;
            t.expect(Expect::new("account_disabled").target(&u.id));
            result
        }),
        case("S2", "sign-in", "the refusal page exists", "08 Signup: a refused signup shows a page that says why; GET /auth/refused?reason=<code>, the editor's page", |t| {
            let mut b = t.ctx.browser();
            let r = b.get("/auth/refused?reason=signup_closed");
            ensure!(r.status == 200, "GET /auth/refused answered {}", r.status);
            ensure!(r.header("content-type").is_some_and(|c| c.starts_with("text/html")), "the refusal page is {:?}, not HTML", r.header("content-type"));
            Ok(())
        }),
        case("S2", "sign-in", "an unknown provider is not found", "08 Sign-in: GET /auth/{provider}/start for configured providers", |t| {
            let mut b = t.ctx.browser();
            let r = b.get("/auth/nosuchprovider/start?return_to=%2F");
            ensure!(matches!(r.status, 400 | 404), "answered {}", r.status);
            Ok(())
        }),
        case("S2", "sign-in", "the provider list names both providers", "08 Sign-in: GET /auth/providers, [{id, name}] of configured providers", |t| {
            let mut b = t.ctx.browser();
            let r = b.get("/auth/providers");
            let ids: Vec<String> = r.json_body().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(|p| p.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
            ensure!(ids.iter().any(|i| i == OIDC) && ids.iter().any(|i| i == GITHUB), "providers {ids:?}");
            Ok(())
        }),
    ];
    for target in [
        "https://evil.test/x",
        "//evil.test/x",
        "/\\evil.test/x",
        "http://evil.test",
        "javascript:alert(1)",
        "evil.test/x",
    ] {
        out.push(case(
            "S2",
            "return_to",
            format!("return_to {target} does not leave the site"),
            RETURN_TO,
            move |t| foreign_return_to(t, target),
        ));
    }
    out
}
