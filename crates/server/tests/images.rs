//! A document's image set (08 "Images (M3-10)"): its uploads and every image a retained
//! version's text refers to, recomputed when versions are thinned or capped and when
//! the document is deleted. Run on disk storage, and on S3 when
//! `DIAGROVE_TEST_S3_ENDPOINT`, `DIAGROVE_TEST_S3_BUCKET`, `DIAGROVE_TEST_S3_ACCESS_KEY`
//! and `DIAGROVE_TEST_S3_SECRET_KEY` are set (as in `s3_valkey.rs`).

mod common;
use common::*;
use reqwest::Method;
use serde_json::{json, Value};
use std::collections::HashMap;

macro_rules! require_db {
    () => {
        match std::env::var("DIAGROVE_TEST_DATABASE_URL") {
            Ok(u) if !u.is_empty() => u,
            _ => {
                eprintln!("DIAGROVE_TEST_DATABASE_URL not set: skipping this database test");
                return;
            }
        }
    };
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

#[derive(Clone, Copy, Debug)]
enum Storage {
    Disk,
    S3,
}

/// The server with images on disk or in S3; `None` when S3 is asked for and not set.
async fn server(
    db: &str,
    storage: Storage,
    tweak: impl FnOnce(&mut HashMap<String, String>),
) -> Option<TestServer> {
    let s3 = match storage {
        Storage::Disk => None,
        Storage::S3 => Some([
            ("DIAGROVE_S3_ENDPOINT", env("DIAGROVE_TEST_S3_ENDPOINT")?),
            ("DIAGROVE_S3_BUCKET", env("DIAGROVE_TEST_S3_BUCKET")?),
            (
                "DIAGROVE_S3_ACCESS_KEY",
                env("DIAGROVE_TEST_S3_ACCESS_KEY")?,
            ),
            (
                "DIAGROVE_S3_SECRET_KEY",
                env("DIAGROVE_TEST_S3_SECRET_KEY")?,
            ),
        ]),
    };
    Some(
        TestServer::start_with(db, |e| {
            if let Some(vars) = s3 {
                for (k, v) in vars {
                    e.insert(k.into(), v);
                }
                e.insert("DIAGROVE_S3_REGION".into(), "us-east-1".into());
            }
            tweak(e);
        })
        .await,
    )
}

/// A PNG unique to this run, so S3 runs do not share objects.
fn png() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend_from_slice(&rand_bytes(16));
    b
}

async fn upload(s: &TestServer, b: &Browser, doc: &str, bytes: &[u8]) -> String {
    let r = s
        .as_browser(b, Method::POST, &format!("/api/documents/{doc}/images"))
        .body(bytes.to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    r.json::<Value>().await.unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A one-page document whose shape shows `/api/images/<hash>` (or nothing).
fn doc_with(image: Option<&str>, n: u32) -> String {
    let style = image.map_or(String::from("rounded=1;"), |h| {
        format!("shape=image;image=/api/images/{h};")
    });
    format!(
        "<mxfile><diagram id=\"p\" name=\"v{n}\"><mxGraphModel><root><mxCell id=\"0\"/>\
         <mxCell id=\"1\" parent=\"0\"/><mxCell id=\"s\" style=\"{style}\" vertex=\"1\" parent=\"1\">\
         <mxGeometry width=\"10\" height=\"10\" as=\"geometry\"/></mxCell></root></mxGraphModel>\
         </diagram></mxfile>"
    )
}

async fn image_status(s: &TestServer, b: &Browser, hash: &str) -> u16 {
    s.as_browser(b, Method::GET, &format!("/api/images/{hash}"))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

async fn save(s: &TestServer, b: &Browser, doc: &str, base: i64, text: String) {
    let r = s
        .as_browser(b, Method::PUT, &format!("/api/documents/{doc}"))
        .header("if-match", format!("\"{base}\""))
        .body(text)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
}

async fn usage(s: &TestServer, b: &Browser) -> i64 {
    let me: Value = s
        .as_browser(b, Method::GET, "/api/me")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    me["usage"]["bytes"].as_i64().unwrap()
}

/// A version's text grants its readers the images it refers to, the image counts
/// against the owner's quota, and thinning takes it away again; an image no document
/// refers to any more leaves storage.
async fn image_set(storage: Storage) {
    let db = require_db!();
    let Some(s) = server(&db, storage, |_| {}).await else {
        eprintln!("S3 test services not set: skipping {storage:?}");
        return;
    };
    let alice = s.user("alice").await;
    let bob = s.user("bob").await;
    let viewer = s.user("viewer").await;
    // Alice uploads an image to her document A.
    let a = s.create_doc(&alice, "A", &doc_with(None, 1)).await;
    let bytes = png();
    let hash = upload(&s, &alice, &a, &bytes).await;
    // Bob's document B refers to it in a save, Bob being able to read it through A;
    // B's viewer may then read it.
    s.grant(&alice, &a, &bob.email, "viewer").await;
    let b = s.create_doc(&bob, "B", &doc_with(None, 1)).await;
    s.grant(&bob, &b, &viewer.email, "viewer").await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 404);
    let before = usage(&s, &bob).await;
    save(&s, &bob, &b, 1, doc_with(Some(&hash), 2)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
    let text_bytes = doc_with(Some(&hash), 2).len() as i64;
    assert_eq!(
        usage(&s, &bob).await,
        before + text_bytes + bytes.len() as i64,
        "the image counts against Bob's quota"
    );
    // Version 3 drops the reference; version 2 is still retained, so it still counts.
    save(&s, &bob, &b, 2, doc_with(None, 3)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
    // Alice deletes A: the image stays, B's version 2 refers to it.
    let r = s
        .as_browser(&alice, Method::DELETE, &format!("/api/documents/{a}"))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert!(s.state.store.read_image(&hash).await.is_ok());
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
    // Version 4 an hour later; three days on, version 2 is thinned (version 3 is the
    // latest of its hour), and with it the reference: the image leaves storage.
    s.advance(3600).await;
    save(&s, &bob, &b, 3, doc_with(None, 4)).await;
    s.advance(3 * 86_400).await;
    let r = s
        .as_browser(&bob, Method::GET, &format!("/api/documents/{b}/versions/2"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 404, "version 2 was thinned");
    assert_eq!(image_status(&s, &viewer, &hash).await, 404);
    assert!(s.state.store.image(&hash).await.unwrap().is_none());
    assert!(
        s.state.store.read_image(&hash).await.is_err(),
        "removed from storage"
    );
}

#[tokio::test]
async fn image_set_on_disk() {
    image_set(Storage::Disk).await;
}

#[tokio::test]
async fn image_set_on_s3() {
    image_set(Storage::S3).await;
}

/// Uploads stay in the set for the document's life; the history cap recomputes it;
/// deleting the document removes images only it had.
async fn uploads_cap_and_deletion(storage: Storage) {
    let db = require_db!();
    let Some(s) = server(&db, storage, |e| {
        e.insert("DIAGROVE_HISTORY_VERSIONS".into(), "2".into());
    })
    .await
    else {
        eprintln!("S3 test services not set: skipping {storage:?}");
        return;
    };
    let owner = s.user("owner").await;
    let viewer = s.user("viewer").await;
    let d = s.create_doc(&owner, "D", &doc_with(None, 1)).await;
    s.grant(&owner, &d, &viewer.email, "viewer").await;
    // An upload is readable at once, also by a live document's other readers, and stays
    // when no version refers to it.
    let uploaded = upload(&s, &owner, &d, &png()).await;
    assert_eq!(image_status(&s, &viewer, &uploaded).await, 200);
    // An image of another document of the owner, referred to only by version 2.
    let other = s.create_doc(&owner, "O", &doc_with(None, 1)).await;
    let referred = upload(&s, &owner, &other, &png()).await;
    let r = s
        .as_browser(&owner, Method::DELETE, &format!("/api/documents/{other}"))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    // Deleting "other" left the image unreferenced: gone.
    assert!(s.state.store.image(&referred).await.unwrap().is_none());
    let referred = upload(&s, &owner, &d, &png()).await;
    // Version 2 refers to a second image; with a cap of 2, version 3 removes version 2,
    // but the upload keeps both in the set.
    save(&s, &owner, &d, 1, doc_with(Some(&referred), 2)).await;
    save(&s, &owner, &d, 2, doc_with(None, 3)).await;
    assert_eq!(image_status(&s, &viewer, &uploaded).await, 200);
    assert_eq!(image_status(&s, &viewer, &referred).await, 200);
    // Deleting the document removes its images from storage.
    let r = s
        .as_browser(&owner, Method::DELETE, &format!("/api/documents/{d}"))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    for h in [&uploaded, &referred] {
        assert!(s.state.store.image(h).await.unwrap().is_none());
        assert!(s.state.store.read_image(h).await.is_err());
    }
}

#[tokio::test]
async fn uploads_cap_and_deletion_on_disk() {
    uploads_cap_and_deletion(Storage::Disk).await;
}

#[tokio::test]
async fn uploads_cap_and_deletion_on_s3() {
    uploads_cap_and_deletion(Storage::S3).await;
}

/// The cap removing the only version that refers to an image takes it out of the set.
#[tokio::test]
async fn the_cap_recomputes_the_set() {
    let db = require_db!();
    let s = server(&db, Storage::Disk, |e| {
        e.insert("DIAGROVE_HISTORY_VERSIONS".into(), "2".into());
    })
    .await
    .unwrap();
    let owner = s.user("owner").await;
    let other = s.user("other").await;
    let viewer = s.user("viewer").await;
    let a = s.create_doc(&other, "A", &doc_with(None, 1)).await;
    let hash = upload(&s, &other, &a, &png()).await;
    s.grant(&other, &a, &owner.email, "viewer").await;
    let d = s.create_doc(&owner, "D", &doc_with(None, 1)).await;
    s.grant(&owner, &d, &viewer.email, "viewer").await;
    save(&s, &owner, &d, 1, doc_with(Some(&hash), 2)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
    save(&s, &owner, &d, 2, doc_with(None, 3)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 404);
    // A document created with a reference has it from version 1, kept for life.
    let c = s.create_doc(&owner, "C", &doc_with(Some(&hash), 1)).await;
    s.grant(&owner, &c, &viewer.email, "viewer").await;
    save(&s, &owner, &c, 1, doc_with(None, 2)).await;
    save(&s, &owner, &c, 2, doc_with(None, 3)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
}

async fn text_of(s: &TestServer, b: &Browser, doc: &str) -> String {
    let r = s
        .as_browser(b, Method::GET, &format!("/api/documents/{doc}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    r.text().await.unwrap()
}

async fn make_token(s: &TestServer, b: &Browser, body: Value) -> String {
    let r = s
        .as_browser(b, Method::POST, "/api/tokens")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    r.json::<Value>().await.unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// 08 "Images (M3-10)", seventh amendment: an image a version refers to joins the set
/// only if one of the people who made the change could read it, through another
/// document's set they can view or because they uploaded it; a token counts as its
/// user within its documents. Knowing a hash grants nothing; the reference stays.
#[tokio::test]
async fn a_reference_joins_the_set_only_if_its_author_could_read_it() {
    let db = require_db!();
    let s = server(&db, Storage::Disk, |_| {}).await.unwrap();
    let alice = s.user("alice").await;
    let mallory = s.user("mallory").await;
    let viewer = s.user("viewer").await;
    let a = s.create_doc(&alice, "A", &doc_with(None, 1)).await;
    let hash = upload(&s, &alice, &a, &png()).await;

    // Mallory knows the hash and cannot read the image: a save, a create and a link
    // add nothing, and the reference stays in the text.
    assert_eq!(image_status(&s, &mallory, &hash).await, 404);
    let m = s.create_doc(&mallory, "M", &doc_with(None, 1)).await;
    s.grant(&mallory, &m, &viewer.email, "viewer").await;
    save(&s, &mallory, &m, 1, doc_with(Some(&hash), 2)).await;
    assert!(text_of(&s, &mallory, &m).await.contains(&hash));
    assert_eq!(image_status(&s, &mallory, &hash).await, 404);
    assert_eq!(image_status(&s, &viewer, &hash).await, 404);
    let c = s.create_doc(&mallory, "C", &doc_with(Some(&hash), 1)).await;
    assert!(text_of(&s, &mallory, &c).await.contains(&hash));
    assert_eq!(image_status(&s, &mallory, &hash).await, 404);
    // A hash the server does not hold adds nothing either.
    let unknown = "0".repeat(64);
    save(&s, &mallory, &m, 2, doc_with(Some(&unknown), 3)).await;
    assert!(s
        .state
        .store
        .document_image(&m, &unknown)
        .await
        .unwrap()
        .is_none());

    // Granted a view of A, Mallory's next save brings the image in.
    let g = s.grant(&alice, &a, &mallory.email, "viewer").await;
    save(&s, &mallory, &m, 3, doc_with(Some(&hash), 4)).await;
    assert_eq!(image_status(&s, &viewer, &hash).await, 200);
    // Each version records only what was admitted when it was stored; a later grant
    // or its removal changes none of them.
    let r = s
        .as_browser(
            &alice,
            Method::DELETE,
            &format!("/api/documents/{a}/grants/{}", g["id"].as_str().unwrap()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    let versions: Vec<(i64, Vec<String>)> = sqlx::query_as(
        "SELECT version, images FROM document_versions WHERE document_id = $1 ORDER BY version",
    )
    .bind(&m)
    .fetch_all(s.state.store.pool())
    .await
    .unwrap();
    assert_eq!(
        versions,
        vec![
            (1, vec![]),
            (2, vec![]),
            (3, vec![]),
            (4, vec![hash.clone()])
        ]
    );
}

/// The uploader keeps the right to bring an image in after losing the document they
/// uploaded it to; a token counts only within its documents.
#[tokio::test]
async fn uploaders_and_tokens() {
    let db = require_db!();
    let s = server(&db, Storage::Disk, |_| {}).await.unwrap();
    let carol = s.user("carol").await;
    let alice = s.user("alice").await;
    let viewer = s.user("viewer").await;
    // Alice uploads to Carol's document, then loses her grant.
    let c = s.create_doc(&carol, "C", &doc_with(None, 1)).await;
    let g = s.grant(&carol, &c, &alice.email, "editor").await;
    let hash = upload(&s, &alice, &c, &png()).await;
    let r = s
        .as_browser(
            &carol,
            Method::DELETE,
            &format!("/api/documents/{c}/grants/{}", g["id"].as_str().unwrap()),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 204);
    assert_eq!(image_status(&s, &alice, &hash).await, 404);
    let b = s.create_doc(&alice, "B", &doc_with(None, 1)).await;
    s.grant(&alice, &b, &viewer.email, "viewer").await;
    save(&s, &alice, &b, 1, doc_with(Some(&hash), 2)).await;
    assert_eq!(
        image_status(&s, &viewer, &hash).await,
        200,
        "she uploaded it"
    );

    // Bob may view Carol's document; a token limited to his document D does not reach
    // C's set, an all-documents token does.
    let bob = s.user("bob").await;
    s.grant(&carol, &c, &bob.email, "viewer").await;
    let d = s.create_doc(&bob, "D", &doc_with(None, 1)).await;
    let e = s.create_doc(&bob, "E", &doc_with(None, 1)).await;
    s.grant(&bob, &d, &viewer.email, "viewer").await;
    s.grant(&bob, &e, &viewer.email, "viewer").await;
    let scoped = make_token(
        &s,
        &bob,
        json!({"name": "d", "scope": "edit", "documents": [d.clone()]}),
    )
    .await;
    let all = make_token(&s, &bob, json!({"name": "all", "scope": "edit"})).await;
    let put = |token: String, doc: String, base: i64| {
        let s = &s;
        let text = doc_with(Some(&hash), 2);
        async move {
            let r = s
                .as_token(&token, Method::PUT, &format!("/api/documents/{doc}"))
                .header("if-match", format!("\"{base}\""))
                .body(text)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 200);
        }
    };
    put(scoped, d.clone(), 1).await;
    assert!(s
        .state
        .store
        .document_image(&d, &hash)
        .await
        .unwrap()
        .is_none());
    put(all, e.clone(), 1).await;
    assert!(s
        .state
        .store
        .document_image(&e, &hash)
        .await
        .unwrap()
        .is_some());
}

/// `GET /api/links/{link}/images/{hash}` (seventh amendment): a live view link reads
/// the images in its document's set, with the headers of `GET /api/images/{hash}`.
#[tokio::test]
async fn view_links_read_the_set() {
    let db = require_db!();
    let s = server(&db, Storage::Disk, |_| {}).await.unwrap();
    let owner = s.user("owner").await;
    let d = s.create_doc(&owner, "D", &doc_with(None, 1)).await;
    let bytes = png();
    let hash = upload(&s, &owner, &d, &bytes).await;
    let svg = upload(
        &s,
        &owner,
        &d,
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- {} --></svg>",
            hex(&rand_bytes(8))
        )
        .as_bytes(),
    )
    .await;
    let other = s.create_doc(&owner, "O", &doc_with(None, 1)).await;
    let elsewhere = upload(&s, &owner, &other, &png()).await;
    let link = |role: &str, exp: Option<String>| {
        let s = &s;
        let owner = &owner;
        let d = d.clone();
        let mut body = json!({ "role": role });
        if let Some(e) = exp {
            body["expires_at"] = json!(e);
        }
        async move {
            let r = s
                .as_browser(owner, Method::POST, &format!("/api/documents/{d}/links"))
                .json(&body)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 201);
            r.json::<Value>().await.unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let get = |l: String, h: String| {
        let s = &s;
        async move {
            s.anon(Method::GET, &format!("/api/links/{l}/images/{h}"))
                .send()
                .await
                .unwrap()
        }
    };
    let view = link("viewer", None).await;
    let r = get(view.clone(), hash.clone()).await;
    assert_eq!(r.status(), 200);
    let direct = s
        .as_browser(&owner, Method::GET, &format!("/api/images/{hash}"))
        .send()
        .await
        .unwrap();
    for h in ["content-type", "cache-control", "content-security-policy"] {
        assert_eq!(r.headers().get(h), direct.headers().get(h), "{h}");
    }
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(r.bytes().await.unwrap().to_vec(), bytes);
    let r = get(view.clone(), svg.clone()).await;
    assert_eq!(r.status(), 200);
    let direct = s
        .as_browser(&owner, Method::GET, &format!("/api/images/{svg}"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.headers()["content-security-policy"],
        direct.headers()["content-security-policy"]
    );
    // A hash outside the set, or unknown: 404.
    assert_eq!(get(view.clone(), elsewhere).await.status(), 404);
    assert_eq!(get(view.clone(), "0".repeat(64)).await.status(), 404);
    // Edit, unknown, revoked and expired links: 404.
    let edit = link("editor", None).await;
    assert_eq!(get(edit, hash.clone()).await.status(), 404);
    assert_eq!(get("nope".into(), hash.clone()).await.status(), 404);
    let revoked = link("viewer", None).await;
    let r = s
        .as_browser(
            &owner,
            Method::DELETE,
            &format!("/api/documents/{d}/links/{revoked}"),
        )
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert_eq!(get(revoked, hash.clone()).await.status(), 404);
    let exp = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let expiring = link("viewer", Some(exp)).await;
    assert_eq!(get(expiring.clone(), hash.clone()).await.status(), 200);
    s.advance(2 * 86_400).await;
    assert_eq!(get(expiring, hash.clone()).await.status(), 404);
    assert_eq!(get(view, hash).await.status(), 200);
}
