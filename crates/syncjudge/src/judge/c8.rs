//! C8: access changes reach open sockets (08 "Roles during a session").

use std::time::Instant;

use serde_json::json;

use super::c6::owner_doc;
use super::{
    add_shape, case, ensure, expect_close, need, Case, Check, Ctx, Fail, PATIENCE, WITHIN,
};
use crate::client::{Answer, Client};
use crate::proto;

const ROLES: &str = "08 Sync protocol contract, Roles during a session";

/// Waits for a `role` message after `since` and checks it.
fn expect_role(
    c: &mut Client,
    since: Instant,
    role: &str,
    readonly: bool,
    reason: Option<&str>,
) -> Check {
    match c.wait_for(PATIENCE, since, |m| proto::ty(m) == "role") {
        Some((m, at)) => {
            let want = json!({"type": "role", "role": role, "readonly": readonly, "readonly_reason": reason});
            for k in ["role", "readonly", "readonly_reason"] {
                ensure!(
                    m.get(k) == want.get(k),
                    "role message {k} = {:?}, expected {:?}",
                    m.get(k),
                    want.get(k)
                );
            }
            let late = at.saturating_duration_since(since);
            ensure!(
                late <= WITHIN,
                "the role message came after {:.2} s (within 1 s required)",
                late.as_secs_f64()
            );
            Ok(())
        }
        None => Err(Fail::Mismatch(format!(
            "no role message (socket open: {}, closes: {:?})",
            c.is_open(),
            c.last_close()
        ))),
    }
}

fn within(c: &mut Client, code: u16, since: Instant, what: &str) -> Check {
    let d = expect_close(c, code, PATIENCE, what)?;
    let late = since
        .elapsed()
        .saturating_sub(PATIENCE)
        .max(d.min(since.elapsed()));
    let _ = late;
    let closed_at = c.closes.last().map(|x| x.2).unwrap_or_else(Instant::now);
    let after = closed_at.saturating_duration_since(since);
    ensure!(
        after <= WITHIN,
        "{what}: closed after {:.2} s (within 1 s required)",
        after.as_secs_f64()
    );
    Ok(())
}

/// A grantee's socket on an owner's document.
fn grantee(
    ctx: &Ctx,
    what: &str,
    role: &str,
) -> Result<
    (
        diagrove_authjudge::judge::User,
        String,
        diagrove_authjudge::judge::User,
        String,
        Client,
    ),
    Fail,
> {
    let (mut o, d) = owner_doc(ctx, what)?;
    let p = ctx.user(&format!("{what} grantee"))?;
    let g = ctx.grant(&mut o, &d, &p, role)?;
    let c = ctx.connect("grantee", ctx.ep_session(&p, &d))?;
    Ok((o, d, p, g, c))
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C8", "roles", "a grant lowered to viewer sends role (read-only, reason role); a later update is rejected forbidden", ROLES, |ctx| {
            let (mut o, d, _, g, mut c) = grantee(ctx, "lowered", "editor")?;
            let t = Instant::now();
            ctx.change_grant(&mut o, &d, &g, "viewer")?;
            expect_role(&mut c, t, "viewer", true, Some("role"))?;
            let f = need(super::hostile::Forge::of(&c, None), "forge")?;
            need(f.layer().and_then(|l| f.new_node(Some(l), "after-lower", 1)), "forge")?;
            let i = c.send_update(f.finish(), true, false);
            c.settle(PATIENCE);
            ensure!(matches!(&c.sent[i].answer, Some((Answer::Reject(code, _), _)) if code == "forbidden"), "the update after lowering was answered {:?}", c.sent[i].answer.as_ref().map(|a| &a.0));
            Ok(())
        }),
        case("C8", "roles", "a grant raised to editor sends role (writable); a later update is acknowledged", ROLES, |ctx| {
            let (mut o, d, _, g, mut c) = grantee(ctx, "raised", "viewer")?;
            let t = Instant::now();
            ctx.change_grant(&mut o, &d, &g, "editor")?;
            expect_role(&mut c, t, "editor", false, None)?;
            if let Some(w) = c.welcome.as_mut() {
                w["readonly"] = json!(false);
            }
            ensure!(add_shape(&mut c, None, "after raise"), "a local edit failed");
            ensure!(c.settle(PATIENCE), "no answer");
            ensure!(matches!(c.sent.last().and_then(|s| s.answer.clone()), Some((Answer::Ack(Some(_)), _))), "the update after raising was not acknowledged");
            Ok(())
        }),
        case("C8", "roles", "a removed grant closes 4404", ROLES, |ctx| {
            let (mut o, d, _, g, mut c) = grantee(ctx, "removed", "editor")?;
            let t = Instant::now();
            let r = o.b.delete(&format!("/api/documents/{d}/grants/{g}"));
            ensure!(r.status == 204, "setup: removing the grant answered {}", r.status);
            within(&mut c, 4404, t, "after the grant was removed")
        }),
        case("C8", "roles", "a removed grant closes its user's token socket 4404", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "token grant removed")?;
            let mut p = ctx.user("token grantee")?;
            let g = ctx.grant(&mut o, &d, &p, "editor")?;
            let (_, secret) = ctx.token(&mut p, "edit", None, None)?;
            let mut c = ctx.connect("agent", ctx.ep_token(&secret, &d))?;
            let t = Instant::now();
            let r = o.b.delete(&format!("/api/documents/{d}/grants/{g}"));
            ensure!(r.status == 204, "setup: removing the grant answered {}", r.status);
            within(&mut c, 4404, t, "after the grant was removed")
        }),
        case("C8", "roles", "a revoked link closes its sockets 4404", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "link revoked")?;
            let l = ctx.link(&mut o, &d, "viewer", None)?;
            let mut c = ctx.connect("reader", ctx.ep_link(&l))?;
            let t = Instant::now();
            let r = o.b.delete(&format!("/api/documents/{d}/links/{l}"));
            ensure!(r.status == 204, "setup: revoking answered {}", r.status);
            within(&mut c, 4404, t, "after the link was revoked")
        }),
        case("C8", "roles", "a link passing its expiry closes its sockets 4404", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "link expired")?;
            let l = ctx.link(&mut o, &d, "viewer", Some(3600))?;
            let mut c = ctx.connect("reader", ctx.ep_link(&l))?;
            let t = Instant::now();
            ctx.advance(3700)?;
            within(&mut c, 4404, t, "after the link expired")
        }),
        case("C8", "roles", "a revoked token closes 4401", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "token revoked")?;
            let (id, secret) = ctx.token(&mut o, "edit", None, None)?;
            let mut c = ctx.connect("agent", ctx.ep_token(&secret, &d))?;
            let t = Instant::now();
            let r = o.b.delete(&format!("/api/tokens/{id}"));
            ensure!(r.status == 204, "setup: revoking answered {}", r.status);
            within(&mut c, 4401, t, "after the token was revoked")
        }),
        case("C8", "roles", "an expired token closes 4401", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "token expired")?;
            let (_, secret) = ctx.token(&mut o, "edit", None, Some(3600))?;
            let mut c = ctx.connect("agent", ctx.ep_token(&secret, &d))?;
            let t = Instant::now();
            ctx.advance(3700)?;
            within(&mut c, 4401, t, "after the token expired")
        }),
        case("C8", "roles", "signing out closes the session's sockets 4401", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "sign out")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let t = Instant::now();
            let r = o.b.post_empty("/auth/logout");
            ensure!(r.status == 204, "setup: logout answered {}", r.status);
            within(&mut c, 4401, t, "after sign-out")
        }),
        case("C8", "roles", "idle expiry closes the session's sockets 4401", ROLES, |ctx| {
            let (o, d) = owner_doc(ctx, "idle")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let t = Instant::now();
            ctx.advance(15 * 86_400)?;
            within(&mut c, 4401, t, "after idle expiry")
        }),
        case("C8", "roles", "a disabled account's sockets close 4403", ROLES, |ctx| {
            let (o, d) = owner_doc(ctx, "disabled")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let t = Instant::now();
            ctx.auth.disable(&o.id)?;
            within(&mut c, 4403, t, "after the account was disabled")
        }),
        case("C8", "roles", "a deleted account's sockets close 4403", ROLES, |ctx| {
            let (mut o, d) = owner_doc(ctx, "deleted")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let (_, secret) = ctx.token(&mut o, "edit", None, None)?;
            let mut a = ctx.connect("agent", ctx.ep_token(&secret, &d))?;
            let t = Instant::now();
            let email = o.email.clone();
            let r = o.b.delete_json("/api/me", &json!({"confirm_email": email}));
            ensure!(r.status == 204, "setup: DELETE /api/me answered {}", r.status);
            within(&mut a, 4403, t, "the token socket after the account was deleted")?;
            let closed = c.wait_close(PATIENCE).map(|x| x.0.code);
            ensure!(matches!(closed, Some(4403) | Some(4401)), "the session socket closed {closed:?}, expected 4403");
            ensure!(closed == Some(4403), "the session socket closed 4401; an account deleted is 4403");
            Ok(())
        }),
        case("C8", "roles", "a deleted document closes its sockets 4404", ROLES, |ctx| {
            let (mut o, d, _, _, mut c) = grantee(ctx, "doc deleted", "editor")?;
            let t = Instant::now();
            let r = o.b.delete(&format!("/api/documents/{d}"));
            ensure!(r.status == 204, "setup: deleting answered {}", r.status);
            within(&mut c, 4404, t, "after the document was deleted")
        }),
        case("C8", "roles", "a disabled owner closes others' sockets 4404", ROLES, |ctx| {
            let (o, _d, _, _, mut c) = grantee(ctx, "owner disabled", "editor")?;
            let t = Instant::now();
            ctx.auth.disable(&o.id)?;
            within(&mut c, 4404, t, "after the owner was disabled")
        }),
        case("C8", "roles", "an admin deleting the owner's content closes sockets 4404", ROLES, |ctx| {
            let (o, _d, _, _, mut c) = grantee(ctx, "content deleted", "editor")?;
            let mut admin = ctx.admin()?;
            let t = Instant::now();
            let r = admin.b.delete(&format!("/api/admin/users/{}/content", o.id));
            ensure!(r.status == 204, "setup: deleting content answered {}", r.status);
            within(&mut c, 4404, t, "after the content was deleted")
        }),
    ]
}
