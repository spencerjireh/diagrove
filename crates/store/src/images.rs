//! Images stored content-addressed (SHA-256, hex) under `DIAGROVE_DATA_DIR/images`, in
//! two-character fan-out directories: `images/ab/ab12...`.

use std::io;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct ImageDir {
    root: PathBuf,
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ImageDir {
    pub async fn open(root: PathBuf) -> io::Result<Self> {
        tokio::fs::create_dir_all(&root).await?;
        Ok(ImageDir { root })
    }

    pub(crate) fn path(&self, hash: &str) -> io::Result<PathBuf> {
        if !valid_hash(hash) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a SHA-256 hash",
            ));
        }
        Ok(self.root.join(&hash[..2]).join(hash))
    }

    /// Writes the bytes unless a file with this hash exists. Writes to a temporary file
    /// first, so a crash never leaves a partial image under its hash.
    pub async fn write(&self, hash: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(hash)?;
        if tokio::fs::try_exists(&path).await? {
            return Ok(());
        }
        let dir = path.parent().expect("hash path has a parent");
        tokio::fs::create_dir_all(dir).await?;
        // A random name per write, so two uploads of the same bytes never share a
        // temporary file (DP-12 F11).
        let mut nonce = [0u8; 8];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce)
            .map_err(|_| io::Error::other("no randomness"))?;
        let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let tmp = dir.join(format!(".{hash}.{nonce}.tmp"));
        if let Err(e) = tokio::fs::write(&tmp, bytes).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
        tokio::fs::rename(&tmp, &path).await
    }

    pub async fn read(&self, hash: &str) -> io::Result<Vec<u8>> {
        tokio::fs::read(self.path(hash)?).await
    }

    pub async fn remove(&self, hash: &str) -> io::Result<()> {
        match tokio::fs::remove_file(self.path(hash)?).await {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
}

/// Where images live: a directory, or an S3 bucket (08 `DIAGROVE_S3_*`). With S3, the
/// directory is still read for images written before S3 was configured: such an image
/// is served from disk and copied to the bucket on first read, and removing an image
/// removes both copies.
#[derive(Clone, Debug)]
pub enum ImageStore {
    Dir(ImageDir),
    S3 {
        bucket: crate::s3::S3Images,
        dir: ImageDir,
    },
}

impl ImageStore {
    pub fn is_s3(&self) -> bool {
        matches!(self, ImageStore::S3 { .. })
    }

    pub async fn write(&self, hash: &str, bytes: &[u8]) -> io::Result<()> {
        match self {
            ImageStore::Dir(d) => d.write(hash, bytes).await,
            ImageStore::S3 { bucket, dir } => {
                dir.path(hash)?;
                bucket.write(hash, bytes).await
            }
        }
    }

    pub async fn read(&self, hash: &str) -> io::Result<Vec<u8>> {
        match self {
            ImageStore::Dir(d) => d.read(hash).await,
            ImageStore::S3 { bucket, dir } => {
                dir.path(hash)?;
                match bucket.read(hash).await {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        let bytes = dir.read(hash).await?;
                        // Best effort: the disk copy still serves if the upload fails.
                        if bucket.write(hash, &bytes).await.is_ok() {
                            let _ = dir.remove(hash).await;
                        }
                        Ok(bytes)
                    }
                    other => other,
                }
            }
        }
    }

    pub async fn remove(&self, hash: &str) -> io::Result<()> {
        match self {
            ImageStore::Dir(d) => d.remove(hash).await,
            ImageStore::S3 { bucket, dir } => {
                dir.path(hash)?;
                bucket.remove(hash).await?;
                dir.remove(hash).await
            }
        }
    }
}
