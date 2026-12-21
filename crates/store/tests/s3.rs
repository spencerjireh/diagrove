//! Images in S3-compatible storage, against a real bucket. Set
//! `DIAGROVE_TEST_S3_ENDPOINT`, `DIAGROVE_TEST_S3_BUCKET`, `DIAGROVE_TEST_S3_ACCESS_KEY` and
//! `DIAGROVE_TEST_S3_SECRET_KEY` (a SeaweedFS container as in `docker-compose.yml`);
//! without them these tests print a notice and pass without running.

use diagrove_store::{ImageDir, ImageStore, S3Config, S3Images};
use sha2::{Digest, Sha256};
use std::io;

fn config() -> Option<S3Config> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let endpoint = get("DIAGROVE_TEST_S3_ENDPOINT")?;
    Some(S3Config {
        endpoint: url::Url::parse(&endpoint).unwrap(),
        bucket: get("DIAGROVE_TEST_S3_BUCKET")?,
        region: "us-east-1".into(),
        access_key: get("DIAGROVE_TEST_S3_ACCESS_KEY")?,
        secret_key: get("DIAGROVE_TEST_S3_SECRET_KEY")?,
    })
}

macro_rules! require_s3 {
    () => {
        match config() {
            Some(c) => c,
            None => {
                eprintln!("DIAGROVE_TEST_S3_* not set: skipping this S3 test");
                return;
            }
        }
    };
}

fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

fn unique_bytes(tag: &str) -> Vec<u8> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{tag} {nanos} {}", std::process::id()).into_bytes()
}

async fn temp_dir() -> ImageDir {
    let root = std::env::temp_dir().join(format!(
        "diagrove-s3-test-{}",
        &hash(&unique_bytes("dir"))[..12]
    ));
    ImageDir::open(root).await.unwrap()
}

#[tokio::test]
async fn put_get_head_delete() {
    let c = require_s3!();
    let s3 = S3Images::new(c).unwrap();
    let bytes = unique_bytes("object");
    let h = hash(&bytes);
    assert!(!s3.exists(&h).await.unwrap());
    assert_eq!(
        s3.read(&h).await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    s3.write(&h, &bytes).await.unwrap();
    assert!(s3.exists(&h).await.unwrap());
    assert_eq!(s3.read(&h).await.unwrap(), bytes);
    // A second write of the same content is a no-op.
    s3.write(&h, &bytes).await.unwrap();
    s3.remove(&h).await.unwrap();
    assert!(!s3.exists(&h).await.unwrap());
    // Removing what is gone is fine.
    s3.remove(&h).await.unwrap();
}

#[tokio::test]
async fn wrong_secret_is_refused() {
    let mut c = require_s3!();
    c.secret_key.push('x');
    let s3 = S3Images::new(c).unwrap();
    let bytes = unique_bytes("refused");
    let e = s3.write(&hash(&bytes), &bytes).await.unwrap_err();
    assert_ne!(e.kind(), io::ErrorKind::NotFound);
    let shown = e.to_string();
    assert!(shown.contains("S3"), "{shown}");
}

#[tokio::test]
async fn images_on_disk_from_before_move_to_the_bucket() {
    let c = require_s3!();
    let dir = temp_dir().await;
    let disk = ImageStore::Dir(dir.clone());
    let bytes = unique_bytes("legacy");
    let h = hash(&bytes);
    disk.write(&h, &bytes).await.unwrap();

    let store = ImageStore::S3 {
        bucket: S3Images::new(c.clone()).unwrap(),
        dir: dir.clone(),
    };
    let s3 = S3Images::new(c).unwrap();
    assert!(!s3.exists(&h).await.unwrap());
    assert_eq!(store.read(&h).await.unwrap(), bytes);
    // Copied up and the disk copy removed.
    assert!(s3.exists(&h).await.unwrap());
    assert_eq!(
        dir.read(&h).await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(store.read(&h).await.unwrap(), bytes);

    // New images go only to the bucket; removal removes them.
    let fresh = unique_bytes("fresh");
    let fh = hash(&fresh);
    store.write(&fh, &fresh).await.unwrap();
    assert!(s3.exists(&fh).await.unwrap());
    assert_eq!(
        dir.read(&fh).await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    store.remove(&fh).await.unwrap();
    store.remove(&h).await.unwrap();
    assert!(!s3.exists(&fh).await.unwrap() && !s3.exists(&h).await.unwrap());
    // Unknown everywhere: not found. Bad hashes never reach the bucket.
    assert_eq!(
        store.read(&fh).await.unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(
        store.read("../etc").await.unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
}
