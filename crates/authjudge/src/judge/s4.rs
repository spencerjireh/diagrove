//! S4: limits hold. Quotas, size caps, the body cap and rate limits.

use serde_json::{json, Value};

use super::s1::{create_doc, token, version_of};
use super::{case, drawio, need, png, Body, Browser, Case, Check, Ctx, Fail, User};
use crate::ensure;
use crate::http::Response;
use crate::setup::OIDC;

const QUOTAS: &str = "08 Limits: quotas per user: owned documents and total bytes (document text plus images). Exceeding either refuses the request with quota_exceeded and changes nothing";
const SIZES: &str = "08 Limits: maximum .drawio size per save: 10 MB; image upload 10 MB; beyond either, 413 too_large. Request body size is capped before parsing";
const RATES: &str = "08 Limits: rate limits per user and per client IP, with separate buckets for sign-in starts and callbacks, document creation, saves, uploads, share changes and token use. A limited request gets 429 with Retry-After";

/// Over every reading of "10 MB" (10^7 and 2^20 * 10).
const OVER_CAP: usize = 10 * 1024 * 1024 + 1;
/// Under every reading of "10 MB".
const UNDER_CAP: usize = 9_000_000;

fn usage(u: &mut User) -> Result<(u64, u64, u64, u64), Fail> {
    let v = need(u.b.me(), "/api/me")?;
    let n = |p: &str| v.pointer(p).and_then(Value::as_u64);
    Ok((
        need(n("/usage/documents"), "usage.documents in /api/me")?,
        need(n("/usage/bytes"), "usage.bytes in /api/me")?,
        need(n("/quota/documents"), "quota.documents in /api/me")?,
        need(n("/quota/bytes"), "quota.bytes in /api/me")?,
    ))
}

fn owned(u: &mut User) -> usize {
    u.b.get("/api/documents?scope=owned")
        .json_body()
        .and_then(|v| v.as_array().map(Vec::len))
        .unwrap_or(usize::MAX)
}

fn quota_refusal(r: &Response) -> Check {
    ensure!(
        r.status == 413 && r.error_code().as_deref() == Some("quota_exceeded"),
        "answered {} {:?}, expected 413 quota_exceeded",
        r.status,
        r.error_code()
    );
    Ok(())
}

/// The two caps 08 names (a save, an image upload): 413 `too_large`.
fn too_large(r: &Response) -> Check {
    ensure!(
        r.status == 413 && r.error_code().as_deref() == Some("too_large"),
        "an over-size request answered {} {:?}, expected 413 too_large",
        r.status,
        r.error_code()
    );
    Ok(())
}

/// Other over-size bodies (a new document, a JSON body), whose answer 08
/// does not fix: any refusal.
fn too_big(r: &Response) -> Check {
    ensure!(
        matches!(r.status, 400 | 413 | 422),
        "an over-size request answered {}, expected 400, 413 or 422",
        r.status
    );
    Ok(())
}

fn post(u: &mut User, text: &[u8]) -> Response {
    u.b.send(
        "POST",
        "/api/documents",
        &[("X-Diagrove-Title", "quota")],
        Body::Xml(text),
    )
}

fn put(b: &mut Browser, doc: &str, version: &str, text: &[u8]) -> Response {
    b.send(
        "PUT",
        &format!("/api/documents/{doc}"),
        &[("If-Match", &format!("\"{version}\""))],
        Body::Xml(text),
    )
}

/// Sends `request` until a 429 or the attempt limit, then checks it.
fn until_limited(
    ctx: &Ctx,
    mut request: impl FnMut(u32) -> Response,
) -> Result<(u32, Response), Fail> {
    for i in 0..ctx.rate_attempts {
        let r = request(i);
        if r.status == 429 {
            let ra = r.header("retry-after").map(str::trim).map(str::to_owned);
            let ok = ra
                .as_deref()
                .is_some_and(|v| v.parse::<u64>().is_ok_and(|n| n >= 1) || v.contains("GMT"));
            ensure!(
                ok,
                "429 after {i} requests without a usable Retry-After ({ra:?})"
            );
            ensure!(
                r.error_code().as_deref() == Some("rate_limited"),
                "429 with error code {:?}",
                r.error_code()
            );
            return Ok((i, r));
        }
        ensure!(
            r.status < 500 && r.status != 0,
            "request {i} answered {} before any 429: {}",
            r.status,
            r.text_body().chars().take(100).collect::<String>()
        );
    }
    Err(Fail::Mismatch(format!(
        "no 429 within {} requests (raise --rate-attempts if the server's limit is higher)",
        ctx.rate_attempts
    )))
}

pub fn cases() -> Vec<Case> {
    vec![
        case(
            "S4",
            "quota",
            "the document-count quota refuses and changes nothing",
            QUOTAS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("docquota")?;
                let (_, _, qd, _) = usage(&mut u)?;
                ensure!(qd <= 50, "quota.documents is {qd}; the judge needs it small (DIAGROVE_QUOTA_DOCUMENTS={})", ctx.setup.quota_documents);
                for i in 0..qd {
                    let r = post(&mut u, &drawio(&format!("doc {i}"), 0));
                    ensure!(
                        r.status == 201,
                        "document {} of {qd} answered {}",
                        i + 1,
                        r.status
                    );
                }
                let (docs, bytes, _, _) = usage(&mut u)?;
                ensure!(docs == qd, "usage.documents is {docs} after {qd} documents");
                let r = post(&mut u, &drawio("one too many", 0));
                quota_refusal(&r)?;
                ensure!(
                    owned(&mut u) == qd as usize,
                    "the refused document was created anyway"
                );
                let (docs2, bytes2, _, _) = usage(&mut u)?;
                ensure!(
                    (docs2, bytes2) == (docs, bytes),
                    "usage changed after the refusal"
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "quota",
            "the byte quota refuses a new document and changes nothing",
            QUOTAS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("bytequota")?;
                let (_, _, _, qb) = usage(&mut u)?;
                let size = (qb as f64 * 0.3) as usize;
                ensure!(size + 1000 < 10_000_000, "quota.bytes is {qb}: too large for the judge to reach with documents under 9 MB (DIAGROVE_QUOTA_BYTES={})", ctx.setup.quota_bytes);
                for i in 0..3 {
                    let r = post(&mut u, &drawio(&format!("big {i}"), size));
                    ensure!(
                        r.status == 201,
                        "document {} at 30% of the byte quota answered {}",
                        i + 1,
                        r.status
                    );
                }
                let before = usage(&mut u)?;
                ensure!(
                    before.1 >= 3 * size as u64,
                    "usage.bytes {} is less than the {} bytes saved",
                    before.1,
                    3 * size
                );
                let r = post(&mut u, &drawio("over", size));
                quota_refusal(&r)?;
                ensure!(
                    owned(&mut u) == 3,
                    "the refused document was created anyway"
                );
                ensure!(usage(&mut u)? == before, "usage changed after the refusal");
                Ok(())
            },
        ),
        case(
            "S4",
            "quota",
            "the byte quota refuses a save and keeps the version",
            QUOTAS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("savequota")?;
                let (_, _, _, qb) = usage(&mut u)?;
                let size = (qb as f64 * 0.3) as usize;
                let (small, v, text) = create_doc(&mut u, "small", 0)?;
                for i in 0..3 {
                    let r = post(&mut u, &drawio(&format!("big {i}"), size));
                    ensure!(
                        r.status == 201,
                        "setup document {} answered {}",
                        i + 1,
                        r.status
                    );
                }
                let grow = (qb as f64 * 0.2) as usize;
                let r = put(&mut u.b, &small, &v, &drawio("grown", grow));
                quota_refusal(&r)?;
                let r = u.b.get(&format!("/api/documents/{small}"));
                ensure!(r.body == text, "the refused save changed the document");
                ensure!(
                    super::s1::etag(&r).as_deref() == Some(v.as_str()),
                    "the refused save changed the version"
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "quota",
            "images count against the byte quota",
            QUOTAS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("imgquota")?;
                let (_, _, _, qb) = usage(&mut u)?;
                let size = (qb as f64 * 0.3) as usize;
                let (doc, _, _) = create_doc(&mut u, "image holder", 0)?;
                for i in 0..3 {
                    let r = post(&mut u, &drawio(&format!("big {i}"), size));
                    ensure!(
                        r.status == 201,
                        "setup document {} answered {}",
                        i + 1,
                        r.status
                    );
                }
                let before = usage(&mut u)?;
                let img = png("quota", (qb as f64 * 0.2) as usize);
                let r = u.b.send(
                    "POST",
                    &format!("/api/documents/{doc}/images"),
                    &[],
                    Body::Raw(&img, "image/png"),
                );
                quota_refusal(&r)?;
                ensure!(
                    usage(&mut u)? == before,
                    "usage changed after the refused upload"
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "quota",
            "a small image is counted in usage",
            QUOTAS,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("imgusage")?;
                let (doc, _, _) = create_doc(&mut u, "image", 0)?;
                let before = usage(&mut u)?.1;
                let img = png("usage", 50_000);
                let r = u.b.send(
                    "POST",
                    &format!("/api/documents/{doc}/images"),
                    &[],
                    Body::Raw(&img, "image/png"),
                );
                ensure!(r.status == 201, "upload answered {}", r.status);
                let after = usage(&mut u)?.1;
                ensure!(
                    after >= before + 50_000,
                    "usage.bytes went from {before} to {after} after a 50000-byte image"
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "size",
            "a save over 10 MB is refused and keeps the version",
            SIZES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("bigsave")?;
                let (doc, v, text) = create_doc(&mut u, "cap", 0)?;
                let r = put(&mut u.b, &doc, &v, &drawio("too big", OVER_CAP));
                too_large(&r)?;
                let r = u.b.get(&format!("/api/documents/{doc}"));
                ensure!(r.body == text, "the refused save changed the document");
                Ok(())
            },
        ),
        case(
            "S4",
            "size",
            "a save just under 9 MB is accepted",
            SIZES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("nearcap")?;
                let (doc, v, _) = create_doc(&mut u, "cap", 0)?;
                let r = put(&mut u.b, &doc, &v, &drawio("large", UNDER_CAP));
                ensure!(
                    r.status == 200,
                    "a {UNDER_CAP}-byte save answered {}",
                    r.status
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "size",
            "a new document over 10 MB is refused and not created",
            SIZES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("bigcreate")?;
                let r = post(&mut u, &drawio("too big", OVER_CAP));
                too_big(&r)?;
                ensure!(owned(&mut u) == 0, "the refused document exists");
                Ok(())
            },
        ),
        case("S4", "size", "an image over 10 MB is refused", SIZES, |t| {
            let ctx = t.ctx;
            let mut u = ctx.user("bigimage")?;
            let (doc, _, _) = create_doc(&mut u, "image cap", 0)?;
            let before = usage(&mut u)?.1;
            let img = png("big", OVER_CAP);
            let r = u.b.send(
                "POST",
                &format!("/api/documents/{doc}/images"),
                &[],
                Body::Raw(&img, "image/png"),
            );
            too_large(&r)?;
            ensure!(usage(&mut u)?.1 == before, "the refused image was counted");
            Ok(())
        }),
        case(
            "S4",
            "size",
            "an oversized JSON body is refused before parsing",
            SIZES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("bigjson")?;
                let (doc, _, _) = create_doc(&mut u, "title", 0)?;
                let title = "x".repeat(OVER_CAP);
                let r =
                    u.b.patch(&format!("/api/documents/{doc}"), &json!({"title": title}));
                too_big(&r)?;
                let m =
                    u.b.get(&format!("/api/documents/{doc}/meta"))
                        .json_body()
                        .unwrap_or(Value::Null);
                ensure!(
                    m["title"].as_str() == Some("title"),
                    "the refused rename changed the title"
                );
                Ok(())
            },
        ),
        case(
            "S4",
            "rate",
            "sign-in starts are limited per client IP",
            RATES,
            |t| {
                let ctx = t.ctx;
                let mut b = ctx.browser();
                let path = format!("/auth/{OIDC}/start?return_to=%2F");
                until_limited(ctx, |_| b.get(&path))?;
                let mut other = ctx.browser();
                let r = other.get(&path);
                ensure!(r.is_redirect(), "another IP is limited too: {}", r.status);
                Ok(())
            },
        ),
        case(
            "S4",
            "rate",
            "callbacks are limited per client IP",
            RATES,
            |t| {
                let ctx = t.ctx;
                let mut b = ctx.browser();
                let path = format!("/auth/{OIDC}/callback?code=x&state=y");
                until_limited(ctx, |_| b.get(&path))?;
                let mut other = ctx.browser();
                let r = other.get(&path);
                ensure!(r.status != 429, "another IP is limited too");
                Ok(())
            },
        ),
        case(
            "S4",
            "rate",
            "saves are limited per user, and a limited save changes nothing",
            RATES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("saver")?;
                let (doc, mut v, _) = create_doc(&mut u, "rate", 0)?;
                let mut last = Vec::new();
                let (_, _) = until_limited(ctx, |i| {
                    u.b.ip = ctx.ip();
                    let text = drawio(&format!("save {i}"), 0);
                    let r = put(&mut u.b, &doc, &v, &text);
                    if r.status == 200 {
                        if let Some(n) = r.json_body().as_ref().and_then(version_of) {
                            v = n;
                        }
                        last = text;
                    }
                    r
                })?;
                let r = u.b.get(&format!("/api/documents/{doc}"));
                ensure!(r.body == last, "the limited save changed the document");
                let mut w = ctx.user("other-saver")?;
                w.b.ip = u.b.ip.clone();
                let (d2, v2, _) = create_doc(&mut w, "other", 0)?;
                let r = put(&mut w.b, &d2, &v2, &drawio("other", 0));
                ensure!(
                    r.status == 200,
                    "another user's save from the same IP answered {}",
                    r.status
                );
                Ok(())
            },
        ),
        case("S4", "rate", "uploads are limited per user", RATES, |t| {
            let ctx = t.ctx;
            let mut u = ctx.user("uploader")?;
            let (doc, _, _) = create_doc(&mut u, "uploads", 0)?;
            until_limited(ctx, |i| {
                u.b.ip = ctx.ip();
                let img = png(&format!("rate {i}"), 64);
                u.b.send(
                    "POST",
                    &format!("/api/documents/{doc}/images"),
                    &[],
                    Body::Raw(&img, "image/png"),
                )
            })?;
            Ok(())
        }),
        case(
            "S4",
            "rate",
            "share changes are limited per user",
            RATES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("sharer")?;
                let (doc, _, _) = create_doc(&mut u, "shares", 0)?;
                until_limited(ctx, |_| {
                    u.b.ip = ctx.ip();
                    let email = ctx.email("share", None);
                    u.b.post(
                        &format!("/api/documents/{doc}/grants"),
                        &json!({"email": email, "role": "viewer"}),
                    )
                })?;
                Ok(())
            },
        ),
        case(
            "S4",
            "rate",
            "token use is limited per token, apart from the user's browser",
            RATES,
            |t| {
                let ctx = t.ctx;
                let mut u = ctx.user("agent")?;
                let (doc, _, _) = create_doc(&mut u, "token rate", 0)?;
                let (_, s1) = token(ctx, &mut u, "read", None, None)?;
                let (_, s2) = token(ctx, &mut u, "read", None, None)?;
                let mut a = ctx.agent(&s1);
                until_limited(ctx, |_| {
                    a.ip = ctx.ip();
                    a.get(&format!("/api/documents/{doc}"))
                })?;
                let mut b = ctx.agent(&s2);
                b.ip = a.ip.clone();
                ensure!(
                    b.get(&format!("/api/documents/{doc}")).status == 200,
                    "another token of the same user is limited too"
                );
                ensure!(
                    u.b.get(&format!("/api/documents/{doc}")).status == 200,
                    "the user's browser is limited by the token's use"
                );
                Ok(())
            },
        ),
    ]
}
