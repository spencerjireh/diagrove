//! Images in S3-compatible storage (08 `DIAGROVE_S3_*`, D28): path-style requests signed
//! with AWS Signature Version 4, using only PUT, GET, HEAD and DELETE of single objects.
//! Objects are keyed `images/<sha256 hex>`.

use ring::hmac;
use sha2::{Digest, Sha256};
use std::io;
use std::time::Duration;
use time::OffsetDateTime;
use url::Url;

/// Where and how to reach the bucket. The secret key is never printed.
#[derive(Clone)]
pub struct S3Config {
    /// `http://host:port` or `https://host`, without the bucket (path-style).
    pub endpoint: Url,
    pub bucket: String,
    pub region: String,
    pub access_key: String,
    pub secret_key: String,
}

impl std::fmt::Debug for S3Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3Config")
            .field("endpoint", &self.endpoint.as_str())
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct S3Images {
    config: S3Config,
    http: reqwest::Client,
}

const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn sha256_hex(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), msg)
        .as_ref()
        .to_vec()
}

/// RFC 3986 unreserved characters pass; everything else is `%XX` (SigV4 URI encoding).
/// `/` passes when `keep_slash`.
fn uri_encode(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || (keep_slash && b == b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The `Host` header value reqwest sends for this URL: the port only when it is not the
/// scheme's default.
fn host_header(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(p) => format!("{host}:{p}"),
        None => host.to_string(),
    }
}

/// What one signed request needs.
struct Signing<'a> {
    method: &'a str,
    /// Already URI-encoded absolute path.
    path: &'a str,
    /// Lower-case names with trimmed values; `host` included. Sorted here.
    headers: Vec<(String, String)>,
    payload_hash: &'a str,
    access_key: &'a str,
    secret_key: &'a str,
    region: &'a str,
    /// `YYYYMMDDTHHMMSSZ`.
    amz_date: &'a str,
}

/// The `Authorization` header value (SigV4, service `s3`, empty query string).
fn authorization(s: Signing<'_>) -> String {
    let mut headers = s.headers;
    headers.sort();
    let canonical_headers: String = headers.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let signed: Vec<&str> = headers.iter().map(|(k, _)| k.as_str()).collect();
    let signed = signed.join(";");
    let canonical = format!(
        "{}\n{}\n\n{}\n{}\n{}",
        s.method, s.path, canonical_headers, signed, s.payload_hash
    );
    let date = &s.amz_date[..8];
    let scope = format!("{date}/{}/s3/aws4_request", s.region);
    let to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{scope}\n{}",
        s.amz_date,
        sha256_hex(canonical.as_bytes())
    );
    let k = hmac_sha256(format!("AWS4{}", s.secret_key).as_bytes(), date.as_bytes());
    let k = hmac_sha256(&k, s.region.as_bytes());
    let k = hmac_sha256(&k, b"s3");
    let k = hmac_sha256(&k, b"aws4_request");
    let sig = hex(&hmac_sha256(&k, to_sign.as_bytes()));
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={sig}",
        s.access_key
    )
}

fn amz_date(now: OffsetDateTime) -> String {
    let now = now.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

fn other(msg: String) -> io::Error {
    io::Error::other(msg)
}

impl S3Images {
    pub fn new(config: S3Config) -> io::Result<Self> {
        if !matches!(config.endpoint.scheme(), "http" | "https")
            || config.endpoint.host_str().is_none()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the S3 endpoint must be an http or https URL",
            ));
        }
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| other(format!("S3 client: {e}")))?;
        Ok(S3Images { config, http })
    }

    /// Encoded path `/<bucket>/images/<hash>` (the hash is checked by the caller).
    fn path(&self, hash: &str) -> String {
        let base = self.config.endpoint.path().trim_end_matches('/');
        format!(
            "{}/{}/images/{hash}",
            uri_encode(base, true),
            uri_encode(&self.config.bucket, false)
        )
    }

    async fn send(
        &self,
        method: reqwest::Method,
        hash: &str,
        body: Option<&[u8]>,
    ) -> io::Result<reqwest::Response> {
        let path = self.path(hash);
        let mut url = self.config.endpoint.clone();
        url.set_path(&path);
        url.set_query(None);
        let payload_hash = match body {
            Some(b) => sha256_hex(b),
            None => EMPTY_SHA256.to_string(),
        };
        let date = amz_date(OffsetDateTime::now_utc());
        let host = host_header(&url);
        let auth = authorization(Signing {
            method: method.as_str(),
            path: &path,
            headers: vec![
                ("host".into(), host),
                ("x-amz-content-sha256".into(), payload_hash.clone()),
                ("x-amz-date".into(), date.clone()),
            ],
            payload_hash: &payload_hash,
            access_key: &self.config.access_key,
            secret_key: &self.config.secret_key,
            region: &self.config.region,
            amz_date: &date,
        });
        let mut req = self
            .http
            .request(method.clone(), url)
            .header("x-amz-content-sha256", payload_hash)
            .header("x-amz-date", date)
            .header("authorization", auth);
        if let Some(b) = body {
            req = req
                .header("content-type", "application/octet-stream")
                .body(b.to_vec());
        }
        req.send()
            .await
            .map_err(|e| other(format!("S3 {method}: {}", e.without_url())))
    }

    async fn failed(what: &str, r: reqwest::Response) -> io::Error {
        let status = r.status();
        // S3 error bodies are small XML documents naming the code; keep the start only.
        let body = r.text().await.unwrap_or_default();
        let code = body
            .split("<Code>")
            .nth(1)
            .and_then(|s| s.split("</Code>").next())
            .unwrap_or("");
        other(format!("S3 {what}: {status} {code}"))
    }

    /// True when the object exists.
    pub async fn exists(&self, hash: &str) -> io::Result<bool> {
        let r = self.send(reqwest::Method::HEAD, hash, None).await?;
        match r.status().as_u16() {
            200 => Ok(true),
            404 => Ok(false),
            _ => Err(Self::failed("HEAD", r).await),
        }
    }

    /// Stores the bytes unless an object with this hash exists.
    pub async fn write(&self, hash: &str, bytes: &[u8]) -> io::Result<()> {
        if self.exists(hash).await? {
            return Ok(());
        }
        let r = self.send(reqwest::Method::PUT, hash, Some(bytes)).await?;
        if r.status().is_success() {
            Ok(())
        } else {
            Err(Self::failed("PUT", r).await)
        }
    }

    /// The bytes, or an error of kind `NotFound` when there is no such object.
    pub async fn read(&self, hash: &str) -> io::Result<Vec<u8>> {
        let r = self.send(reqwest::Method::GET, hash, None).await?;
        match r.status().as_u16() {
            200 => Ok(r
                .bytes()
                .await
                .map_err(|e| other(format!("S3 GET: {}", e.without_url())))?
                .to_vec()),
            404 => Err(io::Error::new(io::ErrorKind::NotFound, "no such image")),
            _ => Err(Self::failed("GET", r).await),
        }
    }

    /// Deletes the object; a missing object is not an error.
    pub async fn remove(&self, hash: &str) -> io::Result<()> {
        let r = self.send(reqwest::Method::DELETE, hash, None).await?;
        match r.status().as_u16() {
            200 | 204 | 404 => Ok(()),
            _ => Err(Self::failed("DELETE", r).await),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The "GET Object" example of the AWS SigV4 documentation for S3 ("Signature
    /// Calculations for the Authorization Header: Transferring Payload in a Single
    /// Chunk"), with its published signature.
    #[test]
    fn signs_the_aws_example() {
        let auth = authorization(Signing {
            method: "GET",
            path: "/test.txt",
            headers: vec![
                ("host".into(), "examplebucket.s3.amazonaws.com".into()),
                ("range".into(), "bytes=0-9".into()),
                ("x-amz-content-sha256".into(), EMPTY_SHA256.into()),
                ("x-amz-date".into(), "20130524T000000Z".into()),
            ],
            payload_hash: EMPTY_SHA256,
            access_key: "AKIAIOSFODNN7EXAMPLE",
            secret_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            region: "us-east-1",
            amz_date: "20130524T000000Z",
        });
        assert_eq!(
            auth,
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
             SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
             Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
        );
    }

    #[test]
    fn dates_hosts_and_paths() {
        assert_eq!(
            amz_date(time::macros::datetime!(2026-12-21 3:04:05 UTC)),
            "20261221T030405Z"
        );
        let u = Url::parse("http://seaweedfs:8333").unwrap();
        assert_eq!(host_header(&u), "seaweedfs:8333");
        let u = Url::parse("https://s3.example.com:443/").unwrap();
        assert_eq!(host_header(&u), "s3.example.com");
        assert_eq!(uri_encode("a b/c~", true), "a%20b/c~");
        assert_eq!(uri_encode("a/b", false), "a%2Fb");
        let s = S3Images::new(S3Config {
            endpoint: Url::parse("http://127.0.0.1:8333").unwrap(),
            bucket: "diagrove".into(),
            region: "us-east-1".into(),
            access_key: "k".into(),
            secret_key: "s".into(),
        })
        .unwrap();
        assert_eq!(s.path("ab"), "/diagrove/images/ab");
        assert!(!format!("{:?}", s).contains("\"s\""));
    }
}
