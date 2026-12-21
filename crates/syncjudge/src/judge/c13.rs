//! C13: a document's images follow it (08 "Images (M3-10)"). Images stay
//! content-addressed and outside the CRDT; the set of images a document
//! refers to, which decides who may read an image, is every image uploaded to
//! it and every image a retained version's text refers to, recomputed when
//! versions are thinned and when the document is deleted; images count
//! against the owner's byte quota.

use std::time::{Duration, Instant};

use diagrove_authjudge::judge::browser::Body;
use diagrove_authjudge::judge::{png, User};
use diagrove_replica::{Op, StyleValue};
use serde_json::{json, Value};

use super::c6::owner_doc;
use super::{
    case, docs, ensure, need, page_and_layer, undecided, Case, Check, Ctx, Fail, PATIENCE,
};
use crate::client::Client;

const SET: &str = "08 Images (M3-10): the image set (uploads, retained versions)";
const THIN: &str =
    "08 Images (M3-10): recomputed when versions are thinned; 08 Version history, Retention";
const DELETE: &str = "08 Images (M3-10): recomputed when the document is deleted";
const ACCESS: &str = "08 Documents: GET /api/images/{hash} (viewer of a document that references it), POST /api/documents/{id}/images (editor and up)";
const QUOTA: &str = "08 Images (M3-10): counted against the owner's quota; 08 Limits";

/// Uploads `img` to `doc`; the hash, after checking the answer's shape.
fn upload(
    b: &mut diagrove_authjudge::judge::browser::Browser,
    doc: &str,
    img: &[u8],
) -> Result<String, Fail> {
    let r = b.send(
        "POST",
        &format!("/api/documents/{doc}/images"),
        &[],
        Body::Raw(img, "image/png"),
    );
    ensure!(
        r.status == 201,
        "uploading an image answered {} {}",
        r.status,
        r.text_body()
    );
    let v = need(r.json_body(), "the upload's JSON body")?;
    let h = need(v["hash"].as_str().map(str::to_owned), "the upload's hash")?;
    let want = sha(img);
    ensure!(
        h == want,
        "the upload's hash is {h}, not the SHA-256 of the bytes ({want})"
    );
    ensure!(
        v["url"] == json!(format!("/api/images/{h}")),
        "the upload's url is {}, expected /api/images/{h}",
        v["url"]
    );
    Ok(h)
}

/// The SHA-256 of `b`, in lowercase hex (images are content-addressed).
fn sha(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn status(b: &mut diagrove_authjudge::judge::browser::Browser, h: &str) -> u16 {
    b.get(&format!("/api/images/{h}")).status
}

/// `b` reads image `h`, with the right bytes.
fn readable(
    b: &mut diagrove_authjudge::judge::browser::Browser,
    h: &str,
    img: &[u8],
    who: &str,
) -> Check {
    let r = b.get(&format!("/api/images/{h}"));
    ensure!(
        r.status == 200,
        "{who} reading the image got {} (expected 200)",
        r.status
    );
    ensure!(r.body == img, "{who} got other bytes for the image");
    Ok(())
}

/// `b` cannot read image `h`: 404, the same as an image that does not exist.
fn hidden(b: &mut diagrove_authjudge::judge::browser::Browser, h: &str, who: &str) -> Check {
    let s = status(b, h);
    ensure!(s == 404, "{who} reading the image got {s} (expected 404)");
    Ok(())
}

/// Sets `image=<url>` on shape `a` live, and waits for the ack.
fn refer(c: &mut Client, url: Option<&str>) -> Check {
    let (page, _) = need(page_and_layer(c), "the page")?;
    let value = match url {
        Some(u) => StyleValue::Value(u.to_owned()),
        None => StyleValue::Unset,
    };
    ensure!(
        c.edit(vec![Op::SetStyle {
            page,
            id: "a".into(),
            key: "image".into(),
            value
        }]),
        "the live style edit failed locally"
    );
    ensure!(
        c.settle(PATIENCE),
        "the live style edit was not acknowledged"
    );
    Ok(())
}

/// A document of another owner holding an uploaded image: (that owner, the
/// document, the image, its hash).
fn elsewhere(ctx: &Ctx, what: &str) -> Result<(User, String, Vec<u8>, String), Fail> {
    let (mut o, d) = owner_doc(ctx, &format!("{what} source"))?;
    let img = png(&format!("{what} {}", ctx.opts.seed), 3000);
    let h = upload(&mut o.b, &d, &img)?;
    Ok((o, d, img, h))
}

fn usage(u: &mut User) -> Result<u64, Fail> {
    let me = need(u.b.me(), "GET /api/me")?;
    need(me["usage"]["bytes"].as_u64(), "usage.bytes in GET /api/me")
}

/// An owner near the byte quota: three documents of about 9 MB, and a small
/// document `b` to work in. Returns (owner, b, usage, quota).
fn near_quota(ctx: &Ctx, what: &str) -> Result<(User, String, u64, u64), Fail> {
    let mut u = ctx.user(what)?;
    let b = ctx.create(&mut u, &docs::base(what))?;
    for fill in ['p', 'q', 'r'] {
        ctx.create(&mut u, &docs::big(9, 1_000_000 - 200, fill))?;
    }
    let used = usage(&mut u)?;
    let quota = ctx.auth.setup.quota_bytes;
    ensure!(
        used < quota && quota - used < 9_000_000,
        "setup: usage {used} of {quota} is not near the quota"
    );
    Ok((u, b, used, quota))
}

/// Moves the test clock past the next hour boundary when it is near, so two
/// versions made next fall in one hour.
fn clear_of_hour(ctx: &Ctx) -> Check {
    let now = ctx.now()?;
    let to_next = 3600 - now.rem_euclid(3600);
    if to_next < 300 {
        ctx.advance(to_next + 5)?;
    }
    Ok(())
}

pub fn cases() -> Vec<Case> {
    vec![
        case("C13", "images", "an uploaded image is readable at once by an open viewer, before any seal", SET, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image at once")?;
            let mut v = ctx.user("image at once viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let mut vs = ctx.connect("viewer", ctx.ep_session(&v, &d))?;
            let img = png(&format!("at once {}", ctx.opts.seed), 2000);
            let h = upload(&mut o.b, &d, &img)?;
            readable(&mut v.b, &h, &img, "the viewer")?;
            vs.pump(Duration::from_millis(50));
            Ok(())
        }),
        case("C13", "images", "an image a live update refers to, once sealed, is readable by the document's viewers", SET, |ctx| {
            let (_src, _sd, img, h) = elsewhere(ctx, "live ref")?;
            let (mut o, d) = owner_doc(ctx, "live ref")?;
            let mut v = ctx.user("live ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let mut vs = ctx.connect("viewer", ctx.ep_session(&v, &d))?;
            let url = format!("/api/images/{h}");
            let t = Instant::now();
            refer(&mut c, Some(&url))?;
            vs.pump(Duration::from_millis(300));
            ensure!(vs.broadcasts.iter().any(|b| b.at >= t), "the viewer's socket got no update for the edit");
            let (_, text) = ctx.read(&mut o, &d)?;
            ensure!(String::from_utf8_lossy(&text).contains(&url), "the sealed text does not hold {url}");
            readable(&mut v.b, &h, &img, "a viewer of the document (no access to the uploading one)")?;
            Ok(())
        }),
        case("C13", "images", "an image a saved version refers to is readable by the document's viewers", SET, |ctx| {
            let (_src, _sd, img, h) = elsewhere(ctx, "saved ref")?;
            let (mut o, d) = owner_doc(ctx, "saved ref")?;
            let mut v = ctx.user("saved ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let (ver, text) = ctx.read(&mut o, &d)?;
            let body = String::from_utf8_lossy(&text).replace("rounded=1;", &format!("rounded=1;image=/api/images/{h};"));
            let r = ctx.put(&mut o, &d, ver, body.as_bytes());
            ensure!(r.status == 200, "the save answered {} {}", r.status, r.text_body());
            readable(&mut v.b, &h, &img, "a viewer of the document")?;
            Ok(())
        }),
        case("C13", "images", "an image referred to only by unsealed live edits", SET, |_| {
            undecided("08 puts in the set images a retained version's text refers to; whether a live edit not yet sealed makes an image readable (or the image read seals) is not said")
        }),
        case("C13", "images", "an image is readable while a retained version refers to it, and not after thinning removes the last version that does", THIN, |ctx| {
            let (_src, _sd, img, h) = elsewhere(ctx, "thinned ref")?;
            let (mut o, d) = owner_doc(ctx, "thinned ref")?;
            let mut v = ctx.user("thinned ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let url = format!("/api/images/{h}");
            clear_of_hour(ctx)?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            // A version that refers to the image, then one that no longer does,
            // in the same hour.
            refer(&mut c, Some(&url))?;
            let (v_ref, text) = ctx.read(&mut o, &d)?;
            ensure!(String::from_utf8_lossy(&text).contains(&url), "setup: version {v_ref} does not hold {url}");
            refer(&mut c, None)?;
            let (v_clean, text) = ctx.read(&mut o, &d)?;
            ensure!(v_clean > v_ref && !String::from_utf8_lossy(&text).contains(&url), "setup: no later version without the reference");
            readable(&mut v.b, &h, &img, "a viewer while an older retained version refers to it")?;
            // The latest version two hours later, so the other two are thinned
            // by their hour once a day old.
            ctx.advance(2 * 3600)?;
            ensure!(super::set_label(&mut c, "b", "later"), "a later edit failed");
            ensure!(c.settle(PATIENCE), "the later edit was not acknowledged");
            let (v_last, _) = ctx.read(&mut o, &d)?;
            c.close();
            ctx.advance(26 * 3600 + 3700)?;
            let list = ctx.versions(&mut o, &d)?;
            let kept: Vec<u64> = list.iter().filter_map(|x| x["version"].as_u64()).collect();
            ensure!(!kept.contains(&v_ref) && kept.contains(&v_clean) && kept.contains(&v_last), "setup: thinning kept {kept:?} (expected {v_ref} gone, {v_clean} and {v_last} kept)");
            hidden(&mut v.b, &h, "a viewer after thinning removed every version referring to it")?;
            Ok(())
        }),
        case("C13", "images", "an upload no retained version refers to, after thinning", THIN, |_| {
            undecided("08 puts every upload in the set and recomputes the set on thinning; whether an upload that no retained version refers to stays after the recomputation is not said")
        }),
        case("C13", "images", "deleting the document takes its images from its readers; another document's readers keep them", DELETE, |ctx| {
            let (mut src, sd, img, h) = elsewhere(ctx, "deleted ref")?;
            let mut keeper = ctx.user("deleted ref keeper")?;
            ctx.grant(&mut src, &sd, &keeper, "viewer")?;
            let (mut o, d) = owner_doc(ctx, "deleted ref")?;
            let mut v = ctx.user("deleted ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let own = png(&format!("deleted own {}", ctx.opts.seed), 2500);
            let h2 = upload(&mut o.b, &d, &own)?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            refer(&mut c, Some(&format!("/api/images/{h}")))?;
            ctx.read(&mut o, &d)?;
            readable(&mut v.b, &h, &img, "the viewer before the deletion")?;
            readable(&mut v.b, &h2, &own, "the viewer before the deletion")?;
            c.close();
            let r = o.b.delete(&format!("/api/documents/{d}"));
            ensure!(r.status == 204, "deleting the document answered {}", r.status);
            hidden(&mut v.b, &h, "the deleted document's viewer (the referred image)")?;
            hidden(&mut v.b, &h2, "the deleted document's viewer (its upload)")?;
            hidden(&mut o.b, &h2, "the deleted document's owner (its upload)")?;
            readable(&mut keeper.b, &h, &img, "a viewer of the uploading document")?;
            Ok(())
        }),
        case("C13", "images", "each role of the document and its tokens may read its images", ACCESS, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image roles")?;
            let img = png(&format!("roles {}", ctx.opts.seed), 2000);
            let h = upload(&mut o.b, &d, &img)?;
            readable(&mut o.b, &h, &img, "the owner")?;
            for role in ["editor", "commenter", "viewer"] {
                let mut u = ctx.user(&format!("image role {role}"))?;
                ctx.grant(&mut o, &d, &u, role)?;
                readable(&mut u.b, &h, &img, &format!("a {role}"))?;
            }
            for scope in ["read", "edit"] {
                let (_, secret) = ctx.token(&mut o, scope, Some(vec![d.clone()]), None)?;
                let mut a = ctx.auth.agent(&secret);
                readable(&mut a, &h, &img, &format!("a {scope} token for the document"))?;
            }
            Ok(())
        }),
        case("C13", "images", "an image is not readable by a user without access, after a grant is removed, or by a token for other documents", ACCESS, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image no access")?;
            let other = ctx.create(&mut o, &docs::base("image no access other"))?;
            let img = png(&format!("no access {}", ctx.opts.seed), 2000);
            let h = upload(&mut o.b, &d, &img)?;
            let mut stranger = ctx.user("image stranger")?;
            hidden(&mut stranger.b, &h, "a user with no access")?;
            let mut was = ctx.user("image was viewer")?;
            let g = ctx.grant(&mut o, &d, &was, "viewer")?;
            readable(&mut was.b, &h, &img, "a viewer")?;
            let r = o.b.delete(&format!("/api/documents/{d}/grants/{g}"));
            ensure!(r.status == 204, "setup: removing the grant answered {}", r.status);
            hidden(&mut was.b, &h, "a user whose grant was removed")?;
            let (_, secret) = ctx.token(&mut o, "read", Some(vec![other]), None)?;
            hidden(&mut ctx.auth.agent(&secret), &h, "a token for another document of the owner")?;
            hidden(&mut stranger.b, &docs::noise(64, 7).to_ascii_lowercase(), "a user asking for a hash that is no image")?;
            Ok(())
        }),
        case("C13", "images", "a view-link holder reading the document's images", ACCESS, |_| {
            undecided("08 lets a view link read the document (GET /api/links/{link}/document, signed out) but gives GET /api/images/{hash} to \"a viewer of a document that references it\" and names no link route for images, so a signed-out link viewer may have no way to load them")
        }),
        case("C13", "images", "viewers, commenters and read tokens may not upload; editors and edit tokens may", ACCESS, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image upload roles")?;
            let mut watcher = ctx.user("image upload watcher")?;
            ctx.grant(&mut o, &d, &watcher, "viewer")?;
            for role in ["viewer", "commenter"] {
                let mut u = ctx.user(&format!("image upload {role}"))?;
                ctx.grant(&mut o, &d, &u, role)?;
                let img = png(&format!("upload {role} {}", ctx.opts.seed), 1500);
                let r = u.b.send("POST", &format!("/api/documents/{d}/images"), &[], Body::Raw(&img, "image/png"));
                ensure!(r.status == 403, "a {role}'s upload answered {} (expected 403)", r.status);
                hidden(&mut watcher.b, &sha(&img), &format!("a viewer, for the {role}'s refused upload"))?;
            }
            let (_, read) = ctx.token(&mut o, "read", Some(vec![d.clone()]), None)?;
            let img = png(&format!("upload read token {}", ctx.opts.seed), 1500);
            let r = ctx.auth.agent(&read).send("POST", &format!("/api/documents/{d}/images"), &[], Body::Raw(&img, "image/png"));
            ensure!(r.status == 403, "a read token's upload answered {} (expected 403)", r.status);
            let mut ed = ctx.user("image upload editor")?;
            ctx.grant(&mut o, &d, &ed, "editor")?;
            let img = png(&format!("upload editor {}", ctx.opts.seed), 1500);
            let h = upload(&mut ed.b, &d, &img)?;
            readable(&mut watcher.b, &h, &img, "a viewer, for the editor's upload")?;
            let (_, edit) = ctx.token(&mut o, "edit", Some(vec![d.clone()]), None)?;
            let img = png(&format!("upload edit token {}", ctx.opts.seed), 1500);
            let h = upload(&mut ctx.auth.agent(&edit), &d, &img)?;
            readable(&mut watcher.b, &h, &img, "a viewer, for the edit token's upload")?;
            Ok(())
        }),
        case("C13", "images", "the same image twice to one document is counted once", QUOTA, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image twice")?;
            let img = png(&format!("twice {}", ctx.opts.seed), 60_000);
            let before = usage(&mut o)?;
            upload(&mut o.b, &d, &img)?;
            let once = usage(&mut o)?;
            ensure!(once >= before + 60_000, "usage.bytes went from {before} to {once} after a 60000-byte image");
            upload(&mut o.b, &d, &img)?;
            let twice = usage(&mut o)?;
            ensure!(twice < once + 60_000, "usage.bytes went from {once} to {twice} when the same image was uploaded again");
            Ok(())
        }),
        case("C13", "images", "an upload over the byte quota is refused, uncounted and readable by no one through the document", QUOTA, |ctx| {
            let (mut o, d, used, quota) = near_quota(ctx, "image over quota")?;
            let mut v = ctx.user("image over quota viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let img = png(&format!("over quota {}", ctx.opts.seed), (quota - used + 1000) as usize);
            let r = o.b.send("POST", &format!("/api/documents/{d}/images"), &[], Body::Raw(&img, "image/png"));
            ensure!(r.status == 413 && r.json_body().is_some_and(|b| b["error"] == "quota_exceeded"), "the upload answered {} {} (expected 413 quota_exceeded)", r.status, r.text_body());
            ensure!(usage(&mut o)? == used, "usage.bytes changed after the refused upload");
            hidden(&mut v.b, &sha(&img), "the document's viewer, for the refused upload")?;
            Ok(())
        }),
        case("C13", "images", "images count at the seal that takes the owner over the quota (read-only, quota_exceeded)", QUOTA, |ctx| {
            let (mut o, d, used, quota) = near_quota(ctx, "image seal quota")?;
            // An image that leaves room for 30 kB, then a live edit of 60 kB.
            let img = png(&format!("seal quota {}", ctx.opts.seed), (quota - used - 30_000) as usize);
            upload(&mut o.b, &d, &img)?;
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            ensure!(super::set_label(&mut c, "b", &docs::noise(60_000, ctx.opts.seed)), "the live edit failed");
            ensure!(c.settle(PATIENCE), "the live edit was not acknowledged");
            ctx.read(&mut o, &d)?;
            let after = usage(&mut o)?;
            ensure!(after > quota, "usage.bytes is {after} after the seal, within the quota {quota}: the image was not counted");
            let n = ctx.connect("new", ctx.ep_session(&o, &d))?;
            let w = n.welcome.clone().unwrap_or(Value::Null);
            ensure!(w["readonly"] == json!(true) && w["readonly_reason"] == json!("quota_exceeded"), "a new socket's welcome has readonly {} reason {} (expected true, quota_exceeded)", w["readonly"], w["readonly_reason"]);
            Ok(())
        }),
        case("C13", "images", "one image in two documents of one owner", QUOTA, |_| {
            undecided("08 counts images against the owner's quota \"as today\" without saying whether an image in the sets of two owned documents (or uploaded by someone else and referred to) counts once, twice or at all")
        }),
    ]
}
