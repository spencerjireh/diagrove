//! Optional services (08 `DIAGROVE_S3_*`, `DIAGROVE_REDIS_URL`; D28): images in an S3
//! bucket and rate-limit counters in Valkey. Besides `DIAGROVE_TEST_DATABASE_URL`, set
//! `DIAGROVE_TEST_S3_ENDPOINT`, `DIAGROVE_TEST_S3_BUCKET`, `DIAGROVE_TEST_S3_ACCESS_KEY`,
//! `DIAGROVE_TEST_S3_SECRET_KEY` (SeaweedFS) and `DIAGROVE_TEST_REDIS_URL` (Valkey); tests
//! whose service is not set print a notice and pass without running.

mod common;
use common::*;
use diagrove_store::{S3Config, S3Images};
use reqwest::Method;
use serde_json::Value;

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

fn s3_env() -> Option<[(&'static str, String); 4]> {
    Some([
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
    ])
}

fn bucket(vars: &[(&'static str, String); 4]) -> S3Images {
    S3Images::new(S3Config {
        endpoint: url::Url::parse(&vars[0].1).unwrap(),
        bucket: vars[1].1.clone(),
        region: "us-east-1".into(),
        access_key: vars[2].1.clone(),
        secret_key: vars[3].1.clone(),
    })
    .unwrap()
}

/// A documentation address no other test uses, so per-IP counters in a shared Valkey
/// belong to this test alone.
fn fresh_ip() -> String {
    let b = rand_bytes(2);
    format!("198.51.{}.{}", b[0], b[1].max(1))
}

#[tokio::test]
async fn images_in_the_bucket() {
    let db = require_db!();
    let Some(vars) = s3_env() else {
        eprintln!("DIAGROVE_TEST_S3_* not set: skipping this S3 test");
        return;
    };
    let s = TestServer::start_with(&db, |e| {
        for (k, v) in &vars {
            e.insert(k.to_string(), v.clone());
        }
    })
    .await;
    assert!(s.state.store.images().is_s3());
    let b = bucket(&vars);
    let owner = s.user("s3owner").await;
    let doc = s.create_doc(&owner, "Pics", DOC).await;
    // Unique bytes per run, so a bucket kept between runs does not already hold them.
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(rand_bytes(16));
    let r = s
        .as_browser(
            &owner,
            Method::POST,
            &format!("/api/documents/{doc}/images"),
        )
        .body(png.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 201);
    let hash = r.json::<Value>().await.unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(b.exists(&hash).await.unwrap(), "in the bucket");
    assert!(
        !s.data_dir
            .join("images")
            .join(&hash[..2])
            .join(&hash)
            .exists(),
        "not on disk"
    );
    let r = s
        .as_browser(&owner, Method::GET, &format!("/api/images/{hash}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.bytes().await.unwrap().to_vec(), png);

    // The export zip reads images from the bucket too.
    let r = s
        .as_browser(&owner, Method::POST, "/api/me/export")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let zip = r.bytes().await.unwrap();
    assert!(zip.windows(png.len()).any(|w| w == png.as_slice()));

    // Deleting the only document using it removes the object.
    assert_eq!(
        s.as_browser(&owner, Method::DELETE, &format!("/api/documents/{doc}"))
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert!(!b.exists(&hash).await.unwrap(), "removed from the bucket");
}

#[tokio::test]
async fn bucket_outage_is_a_server_error_not_a_crash() {
    let db = require_db!();
    // A closed port: the store cannot reach S3.
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_S3_ENDPOINT".into(), "http://127.0.0.1:1".into());
        e.insert("DIAGROVE_S3_BUCKET".into(), "diagrove".into());
        e.insert("DIAGROVE_S3_ACCESS_KEY".into(), "k".into());
        e.insert("DIAGROVE_S3_SECRET_KEY".into(), "s".into());
    })
    .await;
    let owner = s.user("s3down").await;
    let doc = s.create_doc(&owner, "Pics", DOC).await;
    let r = s
        .as_browser(
            &owner,
            Method::POST,
            &format!("/api/documents/{doc}/images"),
        )
        .body(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDRdown".to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 500);
    // Documents still work.
    assert_eq!(
        s.as_browser(&owner, Method::GET, &format!("/api/documents/{doc}"))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}

async fn healthz_from(s: &TestServer, ip: &str) -> u16 {
    // `/healthz` is not limited; `/auth/providers` is, per IP.
    s.anon(Method::GET, "/auth/providers")
        .header("x-forwarded-for", ip)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

fn limited(e: &mut std::collections::HashMap<String, String>, redis: Option<&str>) {
    e.insert("DIAGROVE_TRUSTED_PROXIES".into(), "127.0.0.1,::1".into());
    e.insert("DIAGROVE_RATE_IP".into(), "4/3600".into());
    if let Some(r) = redis {
        e.insert("DIAGROVE_REDIS_URL".into(), r.into());
    }
}

#[tokio::test]
async fn counters_in_valkey_are_shared_and_survive_restarts() {
    let db = require_db!();
    let Some(redis) = env("DIAGROVE_TEST_REDIS_URL") else {
        eprintln!("DIAGROVE_TEST_REDIS_URL not set: skipping this Valkey test");
        return;
    };
    let a = TestServer::start_with(&db, |e| limited(e, Some(&redis))).await;
    let b = TestServer::start_with(&db, |e| limited(e, Some(&redis))).await;
    let ip = fresh_ip();
    assert_eq!(healthz_from(&a, &ip).await, 200);
    assert_eq!(healthz_from(&b, &ip).await, 200);
    assert_eq!(healthz_from(&a, &ip).await, 200);
    assert_eq!(healthz_from(&b, &ip).await, 200);
    // The fifth request is over the limit on either server.
    let r = b
        .anon(Method::GET, "/auth/providers")
        .header("x-forwarded-for", &ip)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
    assert!(r.headers().contains_key("retry-after"));
    assert_eq!(healthz_from(&a, &ip).await, 429);
    // A server started later (a restart) sees the same counts.
    let c = TestServer::start_with(&db, |e| limited(e, Some(&redis))).await;
    assert_eq!(healthz_from(&c, &ip).await, 429);
    // Another address is unaffected.
    assert_eq!(healthz_from(&c, &fresh_ip()).await, 200);

    // In memory, the same three servers would each count alone.
    let m1 = TestServer::start_with(&db, |e| limited(e, None)).await;
    let m2 = TestServer::start_with(&db, |e| limited(e, None)).await;
    let ip = fresh_ip();
    for _ in 0..4 {
        assert_eq!(healthz_from(&m1, &ip).await, 200);
    }
    assert_eq!(healthz_from(&m1, &ip).await, 429);
    assert_eq!(healthz_from(&m2, &ip).await, 200);
}

#[tokio::test]
async fn valkey_outage_falls_back_to_memory() {
    let db = require_db!();
    // Nothing listens there: every request is still served, and limited per server.
    let s = TestServer::start_with(&db, |e| limited(e, Some("redis://127.0.0.1:1/0"))).await;
    let ip = fresh_ip();
    for _ in 0..4 {
        assert_eq!(healthz_from(&s, &ip).await, 200);
    }
    assert_eq!(healthz_from(&s, &ip).await, 429);
    // Signing in, documents and the per-user buckets work during the outage.
    let s = TestServer::start_with(&db, |e| {
        e.insert("DIAGROVE_REDIS_URL".into(), "redis://127.0.0.1:1/0".into());
        e.insert("DIAGROVE_RATE_CREATE".into(), "2/3600".into());
    })
    .await;
    let u = s.user("valkeydown").await;
    s.create_doc(&u, "Still works", DOC).await;
    s.create_doc(&u, "Still works", DOC).await;
    let r = s
        .as_browser(&u, Method::POST, "/api/documents")
        .body(DOC)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 429);
}
