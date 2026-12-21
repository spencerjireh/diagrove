//! S5: leaving works. Export, deletion, the purge and restoring an account.

use serde_json::{json, Value};

use super::s1::{add_image, create_doc, grant, link, token, version_of};
use super::{case, drawio, need, png, Body, Case, Check, Ctx, Ended, Expect, Fail, User};
use crate::ensure;
use crate::setup::OIDC;
use crate::time::DAY;

const EXPORT: &str = "08 Account export and deletion: export, a zip of every owned document as .drawio plus its images";
const DELETION: &str = "08 HTTP API contract: a token whose user is disabled gives 403 disabled. 08 Account export and deletion: deletion: the user confirms by typing their email. The account is disabled at once (sessions, tokens and links stop working, grants to them stop), and owned documents are deleted 30 days later by a purge job; documents of others they had access to are untouched. Within the 30 days an admin can restore the account";

fn delete_me(u: &mut User) -> Check {
    let r =
        u.b.delete_json("/api/me", &json!({"confirm_email": u.email}));
    ensure!(r.status == 204, "DELETE /api/me answered {}", r.status);
    Ok(())
}

fn admin_docs(ctx: &Ctx, email: &str) -> Result<u64, Fail> {
    let v = need(ctx.admin_view(email)?, "the account in the admin list")?;
    need(
        v.pointer("/usage/documents").and_then(Value::as_u64),
        "usage.documents in the admin list",
    )
}

/// An account with documents, deleted; returns it and its document ids.
fn deleted_account(ctx: &Ctx) -> Result<(User, Vec<String>), Fail> {
    let mut u = ctx.user("leaving")?;
    let (a, _, _) = create_doc(&mut u, "a", 0)?;
    let (b, _, _) = create_doc(&mut u, "b", 0)?;
    delete_me(&mut u)?;
    Ok((u, vec![a, b]))
}

pub fn cases() -> Vec<Case> {
    vec![
        case(
            "S5",
            "export",
            "the export holds every owned document as last saved, and its images",
            EXPORT,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("exporter")?;
                let (a, v, _) = create_doc(&mut u, "first", 0)?;
                let (_, _, a_text) = add_image(&mut u, &a, &v)?;
                let img = png(&format!("img-{a}"), 200);
                let (b, vb, b_first) = create_doc(&mut u, "second", 0)?;
                let b_text = drawio("second, saved again", 0);
                let r = u.b.send(
                    "PUT",
                    &format!("/api/documents/{b}"),
                    &[("If-Match", &format!("\"{vb}\""))],
                    Body::Xml(&b_text),
                );
                ensure!(r.status == 200, "a save answered {}", r.status);
                let mut other = ctx.user("sharer")?;
                let (s, _, s_text) = create_doc(&mut other, "not mine", 0)?;
                grant(&mut other, &s, &u.email, "editor")?;
                let r = u.b.post_empty("/api/me/export");
                ensure!(r.status == 200, "export answered {}", r.status);
                let entries = crate::zip::read(&r.body)
                    .map_err(|e| Fail::Mismatch(format!("the export is not a zip archive: {e}")))?;
                let has = |bytes: &[u8]| entries.iter().any(|(_, c)| c == bytes);
                ensure!(
                    has(&a_text),
                    "the export lacks the first document as last saved"
                );
                ensure!(
                    has(&b_text),
                    "the export lacks the second document as last saved"
                );
                ensure!(
                    !has(&b_first),
                    "the export holds an older version of the second document"
                );
                ensure!(has(&img), "the export lacks the image");
                ensure!(
                    !has(&s_text),
                    "the export holds a document the user does not own"
                );
                let drawio_entries = entries
                    .iter()
                    .filter(|(n, _)| n.ends_with(".drawio"))
                    .count();
                ensure!(
                    drawio_entries == 2,
                    "the export has {drawio_entries} .drawio entries for 2 owned documents"
                );
                Ok(())
            },
        ),
        case(
            "S5",
            "delete",
            "deletion needs the account's email typed",
            DELETION,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("careful")?;
                let r = u.b.delete_json(
                    "/api/me",
                    &json!({"confirm_email": "someone-else@judge.test"}),
                );
                ensure!(
                    matches!(r.status, 400 | 422),
                    "a wrong confirmation answered {}",
                    r.status
                );
                let r = u.b.delete_json("/api/me", &json!({}));
                ensure!(
                    matches!(r.status, 400 | 422),
                    "no confirmation answered {}",
                    r.status
                );
                ensure!(
                    u.b.get("/api/me").status == 200,
                    "the account stopped working"
                );
                Ok(())
            },
        ),
        case(
            "S5",
            "delete",
            "deletion disables at once: sessions, tokens, links and grants stop",
            DELETION,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("leaving")?;
                let (doc, _, _) = create_doc(&mut u, "mine", 0)?;
                let l = link(&mut u, &doc, "viewer", None)?;
                let mut ed = ctx.user("grantee")?;
                grant(&mut u, &doc, &ed.email, "editor")?;
                let (_, secret) = token(ctx, &mut u, "edit", None, None)?;
                let mut agent = ctx.agent(&secret);
                ensure!(
                    agent.get(&format!("/api/documents/{doc}")).status == 200,
                    "the token does not work before"
                );
                let mut other = ctx.user("owner")?;
                let (theirs, _, their_text) = create_doc(&mut other, "theirs", 0)?;
                grant(&mut other, &theirs, &u.email, "editor")?;
                ensure!(
                    u.b.get(&format!("/api/documents/{theirs}")).status == 200,
                    "the grant does not work before"
                );
                let mut second = ctx.browser();
                ensure!(
                    matches!(
                        ctx.sign_in(&mut second, OIDC, &u.profile, "/"),
                        Ended::SignedIn(_)
                    ),
                    "a second session failed"
                );
                delete_me(&mut u)?;
                ensure!(
                    u.b.get("/api/me").status != 200,
                    "the deleting session still works"
                );
                ensure!(
                    second.get("/api/me").status != 200,
                    "another session still works"
                );
                let r = agent.get(&format!("/api/documents/{doc}"));
                ensure!(
                    r.status == 403 && r.error_code().as_deref() == Some("disabled"),
                    "the token of a deleted account answered {} {:?}, expected 403 disabled (deletion disables the account)",
                    r.status,
                    r.error_code()
                );
                let mut out = ctx.browser();
                ensure!(
                    out.get(&format!("/api/links/{l}/document")).status == 404,
                    "the view link still works"
                );
                ensure!(
                    ed.b.get(&format!("/api/documents/{doc}")).status == 404,
                    "a grantee still reads the deleted account's document"
                );
                let mut b = ctx.browser();
                let e = ctx.sign_in(&mut b, OIDC, &u.profile, "/");
                ensure!(
                    e == Ended::Refused("disabled".into()),
                    "signing in again ended {e:?}, expected refused: disabled"
                );
                let r = other.b.get(&format!("/api/documents/{theirs}"));
                ensure!(
                    r.status == 200 && r.body == their_text,
                    "another owner's document changed: {}",
                    r.status
                );
                t.expect(Expect::new("account_deleted").target(&u.id));
                t.expect(Expect::refusal("disabled").ip(&b.ip));
                Ok(())
            },
        ),
        case(
            "S5",
            "purge",
            "owned documents are kept for 30 days and purged after",
            DELETION,
            |t| {
                let ctx = t.ctx;
                let (u, docs) = deleted_account(ctx)?;
                ctx.advance(29 * DAY)?;
                let n = admin_docs(ctx, &u.email)?;
                ensure!(
                    n == docs.len() as u64,
                    "after 29 days the account owns {n} documents, expected {}",
                    docs.len()
                );
                ctx.advance(2 * DAY)?;
                if let Some(v) = ctx.admin_view(&u.email)? {
                    let n = v
                        .pointer("/usage/documents")
                        .and_then(Value::as_u64)
                        .unwrap_or(u64::MAX);
                    ensure!(n == 0, "after 31 days the account still owns {n} documents");
                }
                Ok(())
            },
        ),
        case(
            "S5",
            "purge",
            "an admin can restore the account within 30 days",
            DELETION,
            |t| {
                let ctx = t.ctx;
                let (u, docs) = deleted_account(ctx)?;
                ctx.advance(10 * DAY)?;
                let mut a = ctx.admin()?;
                let r = a.b.post_empty(&format!("/api/admin/users/{}/enable", u.id));
                ensure!(r.status == 204, "enable answered {}", r.status);
                let mut b = ctx.browser();
                let e = ctx.sign_in(&mut b, OIDC, &u.profile, "/");
                ensure!(
                    matches!(e, Ended::SignedIn(_)),
                    "the restored account cannot sign in: {e:?}"
                );
                for d in &docs {
                    ensure!(
                        b.get(&format!("/api/documents/{d}")).status == 200,
                        "a restored document is not readable"
                    );
                }
                ctx.advance(25 * DAY)?;
                let mut a = ctx.admin()?;
                let _ = a.b.get("/api/me");
                let n = admin_docs(ctx, &u.email)?;
                ensure!(
                    n == docs.len() as u64,
                    "35 days after the deletion a restored account owns {n} documents"
                );
                Ok(())
            },
        ),
        case(
            "S5",
            "delete",
            "a deleted account's export and token routes are closed",
            DELETION,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("closed")?;
                let (doc, v, _) = create_doc(&mut u, "x", 0)?;
                let r = u.b.send(
                    "PUT",
                    &format!("/api/documents/{doc}"),
                    &[("If-Match", &format!("\"{v}\""))],
                    Body::Xml(&drawio("y", 0)),
                );
                let _ = r.json_body().as_ref().and_then(version_of);
                delete_me(&mut u)?;
                ensure!(
                    u.b.post_empty("/api/me/export").status != 200,
                    "export works after deletion"
                );
                ensure!(
                    u.b.post(
                        "/api/tokens",
                        &json!({"name": "late", "scope": "edit", "documents": null})
                    )
                    .status
                        != 201,
                    "a token can be created after deletion"
                );
                Ok(())
            },
        ),
    ]
}
