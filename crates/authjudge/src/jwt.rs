//! RS256 JSON Web Tokens and keys, and random values. Keys are generated when
//! the judge starts and never written anywhere.

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use rsa::traits::PublicKeyParts;
use rsa::{BoxedUint, Pkcs1v15Sign, PrivateKey, PublicKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn b64url(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

pub fn b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    STANDARD.decode(s).ok()
}

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut out = vec![0; n];
    getrandom::fill(&mut out).expect("the operating system's random source");
    out
}

/// A random URL-safe string carrying `bytes` random bytes.
pub fn random_id(bytes: usize) -> String {
    b64url(&random_bytes(bytes))
}

pub fn sha256(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}

pub fn sha256_hex(data: &[u8]) -> String {
    sha256(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// PKCE S256: `BASE64URL(SHA256(verifier))`.
pub fn pkce_challenge(verifier: &str) -> String {
    b64url(&sha256(verifier.as_bytes()))
}

pub struct SigningKey {
    pub kid: String,
    key: PrivateKey,
}

impl SigningKey {
    pub fn generate(kid: &str) -> SigningKey {
        let mut rng = rsa::rand_core::UnwrapErr(getrandom::SysRng);
        SigningKey {
            kid: kid.to_owned(),
            key: PrivateKey::new(&mut rng, 2048).expect("RSA key generation"),
        }
    }

    /// The public key as a JWK.
    pub fn jwk(&self) -> Value {
        let public = self.key.to_public_key();
        json!({
            "kty": "RSA",
            "use": "sig",
            "alg": "RS256",
            "kid": self.kid,
            "n": b64url(&public.n_bytes()),
            "e": b64url(&public.e_bytes()),
        })
    }

    /// Signs `claims` as a compact RS256 JWT.
    pub fn sign(&self, claims: &Value) -> String {
        let header = json!({"alg": "RS256", "typ": "JWT", "kid": self.kid});
        let input = format!(
            "{}.{}",
            b64url(header.to_string().as_bytes()),
            b64url(claims.to_string().as_bytes())
        );
        let digest = Sha256::digest(input.as_bytes());
        let sig = self
            .key
            .sign(Pkcs1v15Sign::new::<Sha256>(), &digest)
            .expect("RS256 signature");
        format!("{input}.{}", b64url(&sig))
    }
}

/// An unsigned token (`alg: none`), as an attacker would send it.
pub fn unsigned(claims: &Value) -> String {
    let header = json!({"alg": "none", "typ": "JWT"});
    format!(
        "{}.{}.",
        b64url(header.to_string().as_bytes()),
        b64url(claims.to_string().as_bytes())
    )
}

/// The claims of a token without checking anything.
pub fn claims(token: &str) -> Option<Value> {
    let mut parts = token.split('.');
    parts.next()?;
    serde_json::from_slice(&b64url_decode(parts.next()?)?).ok()
}

/// Checks an RS256 signature against a JWKS document and returns the claims.
pub fn verify(jwks: &Value, token: &str) -> Result<Value, String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("not a compact JWT".into());
    }
    let header: Value = b64url_decode(parts[0])
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("bad header")?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err("algorithm is not RS256".into());
    }
    let kid = header.get("kid").and_then(Value::as_str);
    let keys = jwks
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("no keys")?;
    let key = keys
        .iter()
        .find(|k| kid.is_none() || k.get("kid").and_then(Value::as_str) == kid)
        .ok_or("no key with that kid")?;
    let n = key
        .get("n")
        .and_then(Value::as_str)
        .and_then(b64url_decode)
        .ok_or("bad n")?;
    let e = key
        .get("e")
        .and_then(Value::as_str)
        .and_then(b64url_decode)
        .ok_or("bad e")?;
    let public = PublicKey::new(
        BoxedUint::from_be_slice_vartime(&n),
        BoxedUint::from_be_slice_vartime(&e),
    )
    .map_err(|e| format!("bad key: {e}"))?;
    let sig = b64url_decode(parts[2]).ok_or("bad signature encoding")?;
    let digest = Sha256::digest(format!("{}.{}", parts[0], parts[1]).as_bytes());
    public
        .verify(Pkcs1v15Sign::new::<Sha256>(), &digest, &sig)
        .map_err(|_| "signature does not verify".to_owned())?;
    claims(token).ok_or_else(|| "bad claims".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_tokens_verify_and_forged_ones_do_not() {
        let key = SigningKey::generate("k1");
        let other = SigningKey::generate("k1");
        let jwks = json!({"keys": [key.jwk()]});
        let t = key.sign(&json!({"sub": "a"}));
        assert_eq!(verify(&jwks, &t).unwrap()["sub"], "a");
        assert!(verify(&jwks, &other.sign(&json!({"sub": "a"}))).is_err());
        assert!(verify(&jwks, &unsigned(&json!({"sub": "a"}))).is_err());
        let mut tampered: Vec<&str> = t.split('.').collect();
        let body = b64url(json!({"sub": "b"}).to_string().as_bytes());
        tampered[1] = &body;
        assert!(verify(&jwks, &tampered.join(".")).is_err());
    }

    #[test]
    fn pkce_matches_rfc_7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
