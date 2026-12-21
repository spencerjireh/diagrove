//! A document's image set (08 "Images (M3-10)"): its uploads and every image a retained
//! version's text refers to, recomputed when versions are thinned or capped and when
//! the document is deleted. Run on disk storage, and on S3 when
//! `DIAGROVE_TEST_S3_ENDPOINT`, `DIAGROVE_TEST_S3_BUCKET`, `DIAGROVE_TEST_S3_ACCESS_KEY`
//! and `DIAGROVE_TEST_S3_SECRET_KEY` are set (as in `s3_valkey.rs`).

mod common;
use common::*;
use reqwest::Method;
use serde_json::Value;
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
    // Bob's document B refers to it in a save; B's viewer may then read it.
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
