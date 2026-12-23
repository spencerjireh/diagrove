//! C13: a document's images follow it (08 "Images (M3-10)", with the seventh
//! amendment). Images stay content-addressed and outside the CRDT; the set of
//! images a document refers to, which decides who may read an image, is every
//! image uploaded to it (kept until the document is deleted) and every image
//! a retained version's text refers to, joining when that version is stored
//! and only if one of the people who made the change could read it then. It
//! is recomputed when versions are thinned and when the document is deleted;
//! view-link holders read it through `GET /api/links/{link}/images/{hash}`;
//! each distinct image counts once against its owner's quota.

use std::time::{Duration, Instant};

use diagrove_authjudge::http::Response;
use diagrove_authjudge::judge::browser::{Body, Browser};
use diagrove_authjudge::judge::{png, User};
use diagrove_replica::{Op, StyleValue};
use serde_json::{json, Value};

use super::c6::owner_doc;
use super::{case, docs, ensure, need, page_and_layer, Case, Check, Ctx, Fail, PATIENCE};
use crate::client::Client;

const SET: &str = "08 Images (M3-10): the image set (uploads, retained versions)";
const JOIN: &str = "08 Images (M3-10): a reference joins when the version is stored, not before (seventh amendment)";
const WHO: &str = "08 Images (M3-10): only if one of the people who made the change could read the image (seventh amendment)";
const LINK: &str = "08 Links: GET /api/links/{link}/images/{hash} (seventh amendment)";
const THIN: &str =
    "08 Images (M3-10): recomputed when versions are thinned; 08 Version history, Retention";
const KEPT: &str =
    "08 Images (M3-10): an upload is kept until the document is deleted (seventh amendment)";
const DELETE: &str = "08 Images (M3-10): recomputed when the document is deleted";
const ACCESS: &str = "08 Documents: GET /api/images/{hash} (viewer of a document that references it), POST /api/documents/{id}/images (editor and up)";
const QUOTA: &str = "08 Images (M3-10): counted against the owner's quota; 08 Limits";
const ONCE: &str =
    "08 Images (M3-10): each distinct image counts once, whoever uploaded it (seventh amendment)";

/// Uploads `img` to `doc`; the hash, after checking the answer's shape.
fn upload(b: &mut Browser, doc: &str, img: &[u8]) -> Result<String, Fail> {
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

fn status(b: &mut Browser, h: &str) -> u16 {
    b.get(&format!("/api/images/{h}")).status
}

/// `b` reads image `h`, with the right bytes.
fn readable(b: &mut Browser, h: &str, img: &[u8], who: &str) -> Check {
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
fn hidden(b: &mut Browser, h: &str, who: &str) -> Check {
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
/// document, the image, its hash). `reader`, when given, is made a viewer of
/// it, so they can read the image and bring it into their own documents.
fn elsewhere(
    ctx: &Ctx,
    what: &str,
    reader: Option<&User>,
) -> Result<(User, String, Vec<u8>, String), Fail> {
    let (mut o, d) = owner_doc(ctx, &format!("{what} source"))?;
    let img = png(&format!("{what} {}", ctx.opts.seed), 3000);
    let h = upload(&mut o.b, &d, &img)?;
    if let Some(r) = reader {
        ctx.grant(&mut o, &d, r, "viewer")?;
    }
    Ok((o, d, img, h))
}

/// `PUT /api/documents/{id}` by any caller (a token's agent).
fn put_as(b: &mut Browser, doc: &str, version: u64, text: &[u8]) -> Response {
    b.send(
        "PUT",
        &format!("/api/documents/{doc}"),
        &[("If-Match", &format!("\"{version}\""))],
        Body::Xml(text),
    )
}

/// The document's text with `image=<url>;` added to shape `a`'s style.
fn with_image(text: &[u8], h: &str) -> Result<String, Fail> {
    let t = String::from_utf8_lossy(text);
    ensure!(
        t.contains("rounded=1;"),
        "setup: shape a's style is not in the text"
    );
    Ok(t.replacen(
        "rounded=1;",
        &format!("rounded=1;image=/api/images/{h};"),
        1,
    ))
}

/// Saves `text` with image `h` on shape `a`, as `u`; the save must succeed
/// and the reference stay in the text (08: the reference stays even when it
/// adds nothing).
fn save_with_image(ctx: &Ctx, u: &mut User, d: &str, h: &str) -> Check {
    let (ver, text) = ctx.read(u, d)?;
    let body = with_image(&text, h)?;
    let r = ctx.put(u, d, ver, body.as_bytes());
    ensure!(
        r.status == 200,
        "the save answered {} {} (08: a save is never refused for an image it refers to)",
        r.status,
        r.text_body()
    );
    let (_, back) = ctx.read(u, d)?;
    ensure!(
        String::from_utf8_lossy(&back).contains(&format!("/api/images/{h}")),
        "the saved text lost the reference to {h}"
    );
    Ok(())
}

/// Makes a version referring to `url`, then one that does not, then has
/// thinning remove the first; `mid` runs between the second version and
/// the thinning.
fn thin_away(ctx: &Ctx, o: &mut User, d: &str, url: &str, mut mid: impl FnMut() -> Check) -> Check {
    clear_of_hour(ctx)?;
    let mut c = ctx.connect("owner", ctx.ep_session(o, d))?;
    // A version that refers to the image, then one that no longer does,
    // in the same hour.
    refer(&mut c, Some(url))?;
    let (v_ref, text) = ctx.read(o, d)?;
    ensure!(
        String::from_utf8_lossy(&text).contains(url),
        "setup: version {v_ref} does not hold {url}"
    );
    refer(&mut c, None)?;
    let (v_clean, text) = ctx.read(o, d)?;
    ensure!(
        v_clean > v_ref && !String::from_utf8_lossy(&text).contains(url),
        "setup: no later version without the reference"
    );
    mid()?;
    // The latest version two hours later, so the other two are thinned by
    // their hour once a day old.
    ctx.advance(2 * 3600)?;
    ensure!(
        super::set_label(&mut c, "b", "later"),
        "a later edit failed"
    );
    ensure!(c.settle(PATIENCE), "the later edit was not acknowledged");
    let (v_last, _) = ctx.read(o, d)?;
    c.close();
    ctx.advance(26 * 3600 + 3700)?;
    let list = ctx.versions(o, d)?;
    let kept: Vec<u64> = list.iter().filter_map(|x| x["version"].as_u64()).collect();
    ensure!(
        !kept.contains(&v_ref) && kept.contains(&v_clean) && kept.contains(&v_last),
        "setup: thinning kept {kept:?} (expected {v_ref} gone, {v_clean} and {v_last} kept)"
    );
    Ok(())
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
            let (mut o, d) = owner_doc(ctx, "live ref")?;
            let (_src, _sd, img, h) = elsewhere(ctx, "live ref", Some(&o))?;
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
            let (mut o, d) = owner_doc(ctx, "saved ref")?;
            let (_src, _sd, img, h) = elsewhere(ctx, "saved ref", Some(&o))?;
            let mut v = ctx.user("saved ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            save_with_image(ctx, &mut o, &d, &h)?;
            readable(&mut v.b, &h, &img, "a viewer of the document")?;
            Ok(())
        }),
        case("C13", "images", "an image named only in unsealed live edits is not in the set until the seal", JOIN, |ctx| {
            let (mut o, d) = owner_doc(ctx, "unsealed ref")?;
            let (_src, _sd, img, h) = elsewhere(ctx, "unsealed ref", Some(&o))?;
            let mut v = ctx.user("unsealed ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            // Both sockets stay open, so the last one closing does not seal.
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            let mut vs = ctx.connect("viewer", ctx.ep_session(&v, &d))?;
            refer(&mut c, Some(&format!("/api/images/{h}")))?;
            vs.pump(Duration::from_millis(100));
            let st = ctx.storage(&d)?;
            ensure!(st["unsealed"] == json!(true), "setup: the storage route shows no unsealed update after the live edit ({st})");
            hidden(&mut v.b, &h, "a viewer while the reference is only in unsealed live edits")?;
            ctx.read(&mut o, &d)?;
            readable(&mut v.b, &h, &img, "a viewer once the reference is sealed")?;
            c.close();
            Ok(())
        }),
        case("C13", "images", "an image is readable while a retained version refers to it, and not after thinning removes the last version that does", THIN, |ctx| {
            let (mut o, d) = owner_doc(ctx, "thinned ref")?;
            let (_src, _sd, img, h) = elsewhere(ctx, "thinned ref", Some(&o))?;
            let mut v = ctx.user("thinned ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let url = format!("/api/images/{h}");
            let mut vb = v.b.clone();
            thin_away(ctx, &mut o, &d, &url, || readable(&mut vb, &h, &img, "a viewer while an older retained version refers to it"))?;
            hidden(&mut v.b, &h, "a viewer after thinning removed every version referring to it")?;
            Ok(())
        }),
        case("C13", "images", "an upload stays in the set after thinning removes every version referring to it", KEPT, |ctx| {
            let (mut o, d) = owner_doc(ctx, "kept upload")?;
            let mut v = ctx.user("kept upload viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let img = png(&format!("kept upload {}", ctx.opts.seed), 2500);
            let h = upload(&mut o.b, &d, &img)?;
            thin_away(ctx, &mut o, &d, &format!("/api/images/{h}"), || Ok(()))?;
            readable(&mut v.b, &h, &img, "a viewer after thinning removed every version referring to the upload")?;
            let r = o.b.delete(&format!("/api/documents/{d}"));
            ensure!(r.status == 204, "deleting the document answered {}", r.status);
            hidden(&mut v.b, &h, "the deleted document's viewer (its upload)")?;
            Ok(())
        }),
        case("C13", "images", "deleting the document takes its images from its readers; another document's readers keep them", DELETE, |ctx| {
            let (mut o, d) = owner_doc(ctx, "deleted ref")?;
            let (mut src, sd, img, h) = elsewhere(ctx, "deleted ref", Some(&o))?;
            let mut keeper = ctx.user("deleted ref keeper")?;
            ctx.grant(&mut src, &sd, &keeper, "viewer")?;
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
        case("C13", "images", "a view link reads its document's images; edit, revoked, expired and unknown links and hashes outside the set get 404", LINK, |ctx| {
            let (mut o, d) = owner_doc(ctx, "link images")?;
            let img = png(&format!("link images {}", ctx.opts.seed), 2000);
            let h = upload(&mut o.b, &d, &img)?;
            let (_src, _sd, ref_img, rh) = elsewhere(ctx, "link images", Some(&o))?;
            save_with_image(ctx, &mut o, &d, &rh)?;
            let other = ctx.create(&mut o, &docs::base("link images other"))?;
            let out_img = png(&format!("link images out {}", ctx.opts.seed), 2000);
            let out = upload(&mut o.b, &other, &out_img)?;
            let mut anon = ctx.auth.browser();
            let at = |l: &str, h: &str| format!("/api/links/{l}/images/{h}");
            let view = ctx.link(&mut o, &d, "viewer", None)?;
            for (hash, bytes, what) in [(&h, &img, "an upload"), (&rh, &ref_img, "an image a saved version refers to")] {
                let r = anon.get(&at(&view, hash));
                ensure!(r.status == 200 && r.body == *bytes, "a signed-out view-link holder reading {what} got {} (expected 200 with its bytes)", r.status);
                let direct = o.b.get(&format!("/api/images/{hash}"));
                ensure!(r.header("content-type") == direct.header("content-type"), "the link route's Content-Type {:?} is not GET /api/images's {:?}", r.header("content-type"), direct.header("content-type"));
            }
            let s = anon.get(&at(&view, &out)).status;
            ensure!(s == 404, "a view link reading an image of another document got {s} (expected 404)");
            let edit = ctx.link(&mut o, &d, "editor", None)?;
            let s = anon.get(&at(&edit, &h)).status;
            ensure!(s == 404, "an edit link reading the document's image got {s} (expected 404)");
            let revoked = ctx.link(&mut o, &d, "viewer", None)?;
            ensure!(anon.get(&at(&revoked, &h)).status == 200, "setup: a second view link cannot read the image");
            let r = o.b.delete(&format!("/api/documents/{d}/links/{revoked}"));
            ensure!(r.status == 204, "setup: revoking the link answered {}", r.status);
            let s = anon.get(&at(&revoked, &h)).status;
            ensure!(s == 404, "a revoked view link reading the image got {s} (expected 404)");
            let expiring = ctx.link(&mut o, &d, "viewer", Some(120))?;
            ensure!(anon.get(&at(&expiring, &h)).status == 200, "setup: an unexpired view link cannot read the image");
            ctx.advance(240)?;
            let s = anon.get(&at(&expiring, &h)).status;
            ensure!(s == 404, "an expired view link reading the image got {s} (expected 404)");
            let unknown = docs::noise(43, ctx.opts.seed).chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
            let s = anon.get(&at(&unknown, &h)).status;
            ensure!(s == 404, "an unknown link reading the image got {s} (expected 404)");
            Ok(())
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
            if !c.settle(PATIENCE) {
                // Seen twice in CI and never here (the answer takes 50 ms):
                // say what the server did instead.
                let w = c.welcome.clone().unwrap_or(Value::Null);
                let close = format!("{:?}", c.last_close());
                let tail: Vec<String> = c.received.iter().rev().take(3).map(|r| r.msg.to_string()).collect();
                let now = usage(&mut o)?;
                ensure!(false, "the live edit was not acknowledged: welcome readonly {} ({}), socket open {}, last close {close}, last messages {tail:?}, usage {now} of {quota} (was {used} before a {} byte image)", w["readonly"], w["readonly_reason"], c.is_open(), img.len());
            }
            ctx.read(&mut o, &d)?;
            let after = usage(&mut o)?;
            ensure!(after > quota, "usage.bytes is {after} after the seal, within the quota {quota}: the image was not counted");
            let n = ctx.connect("new", ctx.ep_session(&o, &d))?;
            let w = n.welcome.clone().unwrap_or(Value::Null);
            ensure!(w["readonly"] == json!(true) && w["readonly_reason"] == json!("quota_exceeded"), "a new socket's welcome has readonly {} reason {} (expected true, quota_exceeded)", w["readonly"], w["readonly_reason"]);
            Ok(())
        }),
        case("C13", "images", "one image in two documents of one owner counts once", ONCE, |ctx| {
            let (mut o, d1) = owner_doc(ctx, "image two docs")?;
            let d2 = ctx.create(&mut o, &docs::base("image two docs second"))?;
            let img = png(&format!("two docs {}", ctx.opts.seed), 60_000);
            upload(&mut o.b, &d1, &img)?;
            let before = usage(&mut o)?;
            save_with_image(ctx, &mut o, &d2, &sha(&img))?;
            let after = usage(&mut o)?;
            ensure!(after < before + 60_000, "usage.bytes went from {before} to {after} when a second owned document referred to a 60000-byte image already counted");
            Ok(())
        }),
        case("C13", "images", "an image counts against the document's owner, whoever uploaded it", ONCE, |ctx| {
            let (mut o, d) = owner_doc(ctx, "image uploader")?;
            let mut e = ctx.user("image uploader editor")?;
            ctx.grant(&mut o, &d, &e, "editor")?;
            let (o0, e0) = (usage(&mut o)?, usage(&mut e)?);
            let img = png(&format!("uploader {}", ctx.opts.seed), 60_000);
            upload(&mut e.b, &d, &img)?;
            let (o1, e1) = (usage(&mut o)?, usage(&mut e)?);
            ensure!(o1 >= o0 + 60_000, "the owner's usage.bytes went from {o0} to {o1} after an editor uploaded a 60000-byte image to their document");
            ensure!(e1 == e0, "the uploading editor's usage.bytes went from {e0} to {e1} (they own no document holding it)");
            Ok(())
        }),
        case("C13", "images", "a hash written by someone who could not read that image grants nothing", WHO, |ctx| {
            let (mut o, d) = owner_doc(ctx, "unread hash")?;
            let mut v = ctx.user("unread hash viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            // Live, then sealed: the reference stays in the text, adding nothing.
            let (_s1, _d1, _i1, h1) = elsewhere(ctx, "unread hash live", None)?;
            let url = format!("/api/images/{h1}");
            let mut c = ctx.connect("owner", ctx.ep_session(&o, &d))?;
            refer(&mut c, Some(&url))?;
            let (_, text) = ctx.read(&mut o, &d)?;
            ensure!(String::from_utf8_lossy(&text).contains(&url), "the sealed text lost the reference {url}");
            c.close();
            hidden(&mut v.b, &h1, "a viewer, for a hash sealed from a writer who could not read it")?;
            hidden(&mut o.b, &h1, "the writer, for a hash they could not read")?;
            // In a save, with a hash the server does not hold as well.
            let (_s2, _d2, _i2, h2) = elsewhere(ctx, "unread hash saved", None)?;
            save_with_image(ctx, &mut o, &d, &h2)?;
            hidden(&mut v.b, &h2, "a viewer, for a hash saved by a writer who could not read it")?;
            let absent = sha(format!("absent {}", ctx.opts.seed).as_bytes());
            save_with_image(ctx, &mut o, &d, &absent)?;
            hidden(&mut v.b, &absent, "a viewer, for a hash the server does not hold")?;
            Ok(())
        }),
        case("C13", "images", "an image its writer could read only because they uploaded it joins at the seal", WHO, |ctx| {
            let (mut s, sd) = owner_doc(ctx, "uploaded source")?;
            let (mut e, d) = owner_doc(ctx, "uploaded ref")?;
            let g = ctx.grant(&mut s, &sd, &e, "editor")?;
            let img = png(&format!("uploaded ref {}", ctx.opts.seed), 2500);
            let h = upload(&mut e.b, &sd, &img)?;
            let r = s.b.delete(&format!("/api/documents/{sd}/grants/{g}"));
            ensure!(r.status == 204, "setup: removing the grant answered {}", r.status);
            hidden(&mut e.b, &h, "the uploader after losing the grant (setup)")?;
            let mut v = ctx.user("uploaded ref viewer")?;
            ctx.grant(&mut e, &d, &v, "viewer")?;
            let mut c = ctx.connect("owner", ctx.ep_session(&e, &d))?;
            refer(&mut c, Some(&format!("/api/images/{h}")))?;
            ctx.read(&mut e, &d)?;
            c.close();
            readable(&mut v.b, &h, &img, "a viewer, for an image its writer uploaded elsewhere")?;
            Ok(())
        }),
        case("C13", "images", "a token's change counts as its user's within the token's documents only", WHO, |ctx| {
            let (mut o, d) = owner_doc(ctx, "token ref")?;
            let (_src, sd, img, h) = elsewhere(ctx, "token ref", Some(&o))?;
            let mut v = ctx.user("token ref viewer")?;
            ctx.grant(&mut o, &d, &v, "viewer")?;
            let (_, narrow) = ctx.token(&mut o, "edit", Some(vec![d.clone()]), None)?;
            let mut a = ctx.auth.agent(&narrow);
            let (ver, text) = ctx.read(&mut o, &d)?;
            let body = with_image(&text, &h)?;
            let r = put_as(&mut a, &d, ver, body.as_bytes());
            ensure!(r.status == 200, "the save with a token for the document answered {} {}", r.status, r.text_body());
            hidden(&mut v.b, &h, "a viewer, for an image saved by a token whose documents do not let it read the image")?;
            let (_, wide) = ctx.token(&mut o, "edit", Some(vec![d.clone(), sd]), None)?;
            let mut a = ctx.auth.agent(&wide);
            let (ver, text) = ctx.read(&mut o, &d)?;
            let body = String::from_utf8_lossy(&text).replacen("rounded=1;", "rounded=1;shadow=1;", 1);
            let r = put_as(&mut a, &d, ver, body.as_bytes());
            ensure!(r.status == 200, "the save with a token for both documents answered {} {}", r.status, r.text_body());
            readable(&mut v.b, &h, &img, "a viewer, for an image saved by a token whose documents include the image's")?;
            Ok(())
        }),
    ]
}
