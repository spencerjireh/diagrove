//! Identity providers (08, "Identity"): OpenID Connect by discovery, and GitHub's OAuth
//! with its user and email endpoints. Both use the authorization code flow with PKCE
//! (S256); OIDC also sends a nonce and checks the ID token's signature, issuer,
//! audience, expiry and nonce.

use crate::config::{ProviderConfig, ProviderKind};
use crate::crypto::{b64, unb64};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Allowed clock difference with the provider when checking `exp`.
const LEEWAY_SECONDS: i64 = 60;

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("provider request failed: {0}")]
    Http(String),
    #[error("provider answered badly: {0}")]
    Protocol(String),
    #[error("ID token rejected: {0}")]
    Token(String),
}

/// What a provider says about the person who signed in. `email` is set only when the
/// provider marks it verified.
#[derive(Debug, Clone)]
pub struct ProviderUser {
    pub subject: String,
    pub email: Option<String>,
    pub name: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

#[derive(Default)]
struct Cache {
    discovery: Option<(Discovery, Instant)>,
    /// Keys and when they were fetched, by the server clock (so tests can move it).
    jwks: Option<(Vec<Value>, time::OffsetDateTime)>,
}

/// Provider metadata fetched on demand and cached for an hour.
#[derive(Default)]
pub struct Providers {
    caches: Mutex<HashMap<String, Cache>>,
}

const CACHE_FOR: Duration = Duration::from_secs(3600);
/// Least time between two JWKS fetches forced by a token that does not verify.
const REFETCH_AFTER: Duration = Duration::from_secs(60);

/// PKCE S256 challenge for a verifier.
pub fn pkce_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    b64(&Sha256::digest(verifier.as_bytes()))
}

async fn get_json(
    http: &reqwest::Client,
    url: &str,
    bearer: Option<&str>,
) -> Result<Value, ProviderError> {
    let mut req = http
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", "diagrove-server");
    if let Some(t) = bearer {
        req = req.bearer_auth(t);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| ProviderError::Http(e.without_url().to_string()))?;
    if !resp.status().is_success() {
        return Err(ProviderError::Http(format!(
            "{} answered {}",
            host_of(url),
            resp.status()
        )));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| ProviderError::Protocol(e.without_url().to_string()))
}

fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

impl Providers {
    pub async fn discovery(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
    ) -> Result<Discovery, ProviderError> {
        let ProviderKind::Oidc { issuer } = &p.kind else {
            return Err(ProviderError::Protocol("not an OIDC provider".into()));
        };
        if let Some((d, at)) = self
            .caches
            .lock()
            .unwrap()
            .get(&p.id)
            .and_then(|c| c.discovery.clone())
        {
            if at.elapsed() < CACHE_FOR {
                return Ok(d);
            }
        }
        let url = format!("{issuer}/.well-known/openid-configuration");
        let v = get_json(http, &url, None).await?;
        let d: Discovery =
            serde_json::from_value(v).map_err(|e| ProviderError::Protocol(e.to_string()))?;
        if d.issuer.trim_end_matches('/') != issuer {
            return Err(ProviderError::Protocol(
                "discovery issuer differs from the configured issuer".into(),
            ));
        }
        self.caches
            .lock()
            .unwrap()
            .entry(p.id.clone())
            .or_default()
            .discovery = Some((d.clone(), Instant::now()));
        Ok(d)
    }

    async fn jwks(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
        d: &Discovery,
        refresh: bool,
        now: time::OffsetDateTime,
    ) -> Result<Vec<Value>, ProviderError> {
        if !refresh {
            if let Some((k, at)) = self
                .caches
                .lock()
                .unwrap()
                .get(&p.id)
                .and_then(|c| c.jwks.clone())
            {
                if now - at < CACHE_FOR {
                    return Ok(k);
                }
            }
        }
        let v = get_json(http, &d.jwks_uri, None).await?;
        let keys = v
            .get("keys")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| ProviderError::Protocol("JWKS without keys".into()))?;
        self.caches
            .lock()
            .unwrap()
            .entry(p.id.clone())
            .or_default()
            .jwks = Some((keys.clone(), now));
        Ok(keys)
    }

    fn jwks_fetched_within(&self, provider: &str, d: Duration, now: time::OffsetDateTime) -> bool {
        self.caches
            .lock()
            .unwrap()
            .get(provider)
            .and_then(|c| c.jwks.as_ref())
            .is_some_and(|(_, at)| now - *at < d)
    }

    /// The URL to send the browser to.
    pub async fn authorize_url(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
        redirect_uri: &str,
        state: &str,
        verifier: &str,
        nonce: &str,
    ) -> Result<String, ProviderError> {
        let challenge = pkce_challenge(verifier);
        let (base, scope, nonce) = match &p.kind {
            ProviderKind::Oidc { .. } => {
                let d = self.discovery(http, p).await?;
                (
                    d.authorization_endpoint,
                    "openid email profile",
                    Some(nonce),
                )
            }
            ProviderKind::Github { auth_url, .. } => (
                format!("{auth_url}/login/oauth/authorize"),
                "read:user user:email",
                None,
            ),
        };
        let mut url = url::Url::parse(&base).map_err(|e| ProviderError::Protocol(e.to_string()))?;
        {
            let mut q = url.query_pairs_mut();
            q.append_pair("response_type", "code")
                .append_pair("client_id", &p.client_id)
                .append_pair("redirect_uri", redirect_uri)
                .append_pair("scope", scope)
                .append_pair("state", state)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            if let Some(n) = nonce {
                q.append_pair("nonce", n);
            }
        }
        Ok(url.into())
    }

    /// Exchanges the code and returns the verified user.
    #[allow(clippy::too_many_arguments)]
    pub async fn complete(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
        nonce: &str,
        now: time::OffsetDateTime,
    ) -> Result<ProviderUser, ProviderError> {
        match &p.kind {
            ProviderKind::Oidc { .. } => {
                self.complete_oidc(http, p, code, redirect_uri, verifier, nonce, now)
                    .await
            }
            ProviderKind::Github { auth_url, api_url } => {
                complete_github(http, p, auth_url, api_url, code, redirect_uri, verifier).await
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_oidc(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
        code: &str,
        redirect_uri: &str,
        verifier: &str,
        nonce: &str,
        now: time::OffsetDateTime,
    ) -> Result<ProviderUser, ProviderError> {
        let d = self.discovery(http, p).await?;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
        ];
        // client_secret_basic is the OIDC default; use client_secret_post only when the
        // provider lists it and not basic.
        let use_post = d
            .token_endpoint_auth_methods_supported
            .as_ref()
            .is_some_and(|m| {
                m.iter().any(|x| x == "client_secret_post")
                    && !m.iter().any(|x| x == "client_secret_basic")
            });
        let mut req = http
            .post(&d.token_endpoint)
            .header("Accept", "application/json");
        if use_post {
            let mut f: Vec<(&str, &str)> = form.to_vec();
            f.push(("client_id", &p.client_id));
            f.push(("client_secret", &p.client_secret));
            req = req.form(&f);
        } else {
            // RFC 6749 2.3.1: form-encode the id and secret before Basic auth.
            let enc =
                |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
            req = req
                .basic_auth(enc(&p.client_id), Some(enc(&p.client_secret)))
                .form(&form);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.without_url().to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::Http(format!(
                "token endpoint answered {}",
                resp.status()
            )));
        }
        let tokens: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::Protocol(e.without_url().to_string()))?;
        let id_token = tokens
            .get("id_token")
            .and_then(Value::as_str)
            .ok_or_else(|| ProviderError::Protocol("no id_token in the token response".into()))?;
        let claims = self
            .verify_id_token(http, p, &d, id_token, nonce, now)
            .await?;
        let subject = claims
            .get("sub")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Token("no sub".into()))?
            .to_string();

        let mut source = claims.clone();
        if source.get("email").is_none() {
            if let (Some(ui), Some(at)) = (
                &d.userinfo_endpoint,
                tokens.get("access_token").and_then(Value::as_str),
            ) {
                let info = get_json(http, ui, Some(at)).await?;
                if info.get("sub").and_then(Value::as_str) != Some(subject.as_str()) {
                    return Err(ProviderError::Protocol(
                        "userinfo subject differs from the ID token".into(),
                    ));
                }
                source = info;
            }
        }
        let verified = match source.get("email_verified") {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s == "true",
            _ => false,
        };
        let email = source
            .get("email")
            .and_then(Value::as_str)
            .filter(|_| verified)
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| valid_email(e));
        Ok(ProviderUser {
            subject,
            email,
            name: source
                .get("name")
                .or_else(|| claims.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            avatar_url: source
                .get("picture")
                .and_then(Value::as_str)
                .map(str::to_string),
        })
    }

    async fn verify_id_token(
        &self,
        http: &reqwest::Client,
        p: &ProviderConfig,
        d: &Discovery,
        token: &str,
        nonce: &str,
        now: time::OffsetDateTime,
    ) -> Result<Value, ProviderError> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err(ProviderError::Token("not a JWS compact token".into()));
        }
        let header: Value = unb64(parts[0])
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| ProviderError::Token("bad header".into()))?;
        let alg = header.get("alg").and_then(Value::as_str).unwrap_or("");
        let kid = header.get("kid").and_then(Value::as_str);
        let signature =
            unb64(parts[2]).ok_or_else(|| ProviderError::Token("bad signature encoding".into()))?;
        let message = format!("{}.{}", parts[0], parts[1]);

        let mut verified = false;
        for refresh in [false, true] {
            let keys = self.jwks(http, p, d, refresh, now).await?;
            let candidates: Vec<&Value> = keys
                .iter()
                .filter(|k| match kid {
                    Some(kid) => k.get("kid").and_then(Value::as_str) == Some(kid),
                    None => true,
                })
                .collect();
            if candidates
                .iter()
                .any(|k| verify_signature(alg, k, message.as_bytes(), &signature))
            {
                verified = true;
                break;
            }
            // Refetch once when the key is unknown or does not verify (a provider may
            // reuse a kid for a new key), at most once a minute per provider.
            if refresh || self.jwks_fetched_within(&p.id, REFETCH_AFTER, now) {
                break;
            }
        }
        if !verified {
            return Err(ProviderError::Token("signature does not verify".into()));
        }

        let claims: Value = unb64(parts[1])
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or_else(|| ProviderError::Token("bad claims".into()))?;
        if claims.get("iss").and_then(Value::as_str) != Some(d.issuer.as_str()) {
            return Err(ProviderError::Token("wrong issuer".into()));
        }
        let aud_ok = match claims.get("aud") {
            Some(Value::String(a)) => a == &p.client_id,
            Some(Value::Array(a)) => {
                a.iter().any(|x| x.as_str() == Some(&p.client_id))
                    && (a.len() == 1
                        || claims.get("azp").and_then(Value::as_str) == Some(&p.client_id))
            }
            _ => false,
        };
        if !aud_ok {
            return Err(ProviderError::Token("wrong audience".into()));
        }
        let exp = claims
            .get("exp")
            .and_then(Value::as_f64)
            .ok_or_else(|| ProviderError::Token("no exp".into()))?;
        if (exp as i64) + LEEWAY_SECONDS < now.unix_timestamp() {
            return Err(ProviderError::Token("expired".into()));
        }
        if let Some(iat) = claims.get("iat").and_then(Value::as_f64) {
            if (iat as i64) > now.unix_timestamp() + LEEWAY_SECONDS {
                return Err(ProviderError::Token("issued in the future".into()));
            }
        }
        let token_nonce = claims.get("nonce").and_then(Value::as_str).unwrap_or("");
        if !crate::crypto::ct_eq(token_nonce.as_bytes(), nonce.as_bytes()) || nonce.is_empty() {
            return Err(ProviderError::Token("wrong nonce".into()));
        }
        Ok(claims)
    }
}

/// Verifies a JWS signature with one JWK. Symmetric algorithms and `none` are never
/// accepted.
fn verify_signature(alg: &str, jwk: &Value, msg: &[u8], sig: &[u8]) -> bool {
    use ring::signature::{self as s, RsaPublicKeyComponents, UnparsedPublicKey};
    let field = |k: &str| jwk.get(k).and_then(Value::as_str).and_then(unb64);
    if let Some(kalg) = jwk.get("alg").and_then(Value::as_str) {
        if kalg != alg {
            return false;
        }
    }
    let kty = jwk.get("kty").and_then(Value::as_str).unwrap_or("");
    match (alg, kty) {
        ("RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512", "RSA") => {
            let (Some(n), Some(e)) = (field("n"), field("e")) else {
                return false;
            };
            let params: &s::RsaParameters = match alg {
                "RS256" => &s::RSA_PKCS1_2048_8192_SHA256,
                "RS384" => &s::RSA_PKCS1_2048_8192_SHA384,
                "RS512" => &s::RSA_PKCS1_2048_8192_SHA512,
                "PS256" => &s::RSA_PSS_2048_8192_SHA256,
                "PS384" => &s::RSA_PSS_2048_8192_SHA384,
                _ => &s::RSA_PSS_2048_8192_SHA512,
            };
            RsaPublicKeyComponents { n: &n, e: &e }
                .verify(params, msg, sig)
                .is_ok()
        }
        ("ES256" | "ES384", "EC") => {
            let crv = jwk.get("crv").and_then(Value::as_str).unwrap_or("");
            let (Some(x), Some(y)) = (field("x"), field("y")) else {
                return false;
            };
            let algo: &s::EcdsaVerificationAlgorithm = match (alg, crv) {
                ("ES256", "P-256") => &s::ECDSA_P256_SHA256_FIXED,
                ("ES384", "P-384") => &s::ECDSA_P384_SHA384_FIXED,
                _ => return false,
            };
            let mut point = vec![4u8];
            point.extend_from_slice(&x);
            point.extend_from_slice(&y);
            UnparsedPublicKey::new(algo, point).verify(msg, sig).is_ok()
        }
        ("EdDSA", "OKP") => {
            if jwk.get("crv").and_then(Value::as_str) != Some("Ed25519") {
                return false;
            }
            let Some(x) = field("x") else { return false };
            UnparsedPublicKey::new(&s::ED25519, x)
                .verify(msg, sig)
                .is_ok()
        }
        _ => false,
    }
}

async fn complete_github(
    http: &reqwest::Client,
    p: &ProviderConfig,
    auth_url: &str,
    api_url: &str,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<ProviderUser, ProviderError> {
    let resp = http
        .post(format!("{auth_url}/login/oauth/access_token"))
        .header("Accept", "application/json")
        .header("User-Agent", "diagrove-server")
        .form(&[
            ("client_id", p.client_id.as_str()),
            ("client_secret", p.client_secret.as_str()),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| ProviderError::Http(e.without_url().to_string()))?;
    if !resp.status().is_success() {
        return Err(ProviderError::Http(format!(
            "token endpoint answered {}",
            resp.status()
        )));
    }
    let tokens: Value = resp
        .json()
        .await
        .map_err(|e| ProviderError::Protocol(e.without_url().to_string()))?;
    let access = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| ProviderError::Protocol("no access_token".into()))?;
    let user = get_json(http, &format!("{api_url}/user"), Some(access)).await?;
    let subject = match user.get("id") {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => return Err(ProviderError::Protocol("GitHub user without id".into())),
    };
    let emails = get_json(http, &format!("{api_url}/user/emails"), Some(access)).await?;
    let email = emails
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| e.get("primary").and_then(Value::as_bool) == Some(true))
        .filter(|e| e.get("verified").and_then(Value::as_bool) == Some(true))
        .and_then(|e| e.get("email").and_then(Value::as_str))
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| valid_email(e));
    let name = user
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| user.get("login").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    Ok(ProviderUser {
        subject,
        email,
        name,
        avatar_url: user
            .get("avatar_url")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// A plausible address: one `@`, something before it, a dotted or local domain after.
pub fn valid_email(e: &str) -> bool {
    let Some((local, domain)) = e.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && e.len() <= 320
        && !e.chars().any(|c| c.is_whitespace() || c.is_control())
}

pub fn email_domain(e: &str) -> &str {
    e.rsplit_once('@').map(|(_, d)| d).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_matches_rfc7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn emails() {
        assert!(valid_email("a@b.c"));
        assert!(!valid_email("ab.c"));
        assert!(!valid_email("a@b@c"));
        assert_eq!(email_domain("x@Example.com"), "Example.com");
    }

    #[test]
    fn es256_signature_verifies_and_rejects_others() {
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let pubkey = kp.public_key().as_ref();
        let jwk = serde_json::json!({"kty":"EC","crv":"P-256","x": b64(&pubkey[1..33]), "y": b64(&pubkey[33..65])});
        let sig = kp.sign(&rng, b"msg").unwrap();
        assert!(verify_signature("ES256", &jwk, b"msg", sig.as_ref()));
        assert!(!verify_signature("ES256", &jwk, b"other", sig.as_ref()));
        assert!(!verify_signature("HS256", &jwk, b"msg", sig.as_ref()));
        assert!(!verify_signature("none", &jwk, b"msg", b""));
    }
}
