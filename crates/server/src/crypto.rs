//! Randomness, hashing and signing helpers.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::rand::{SecureRandom, SystemRandom};

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut v)
        .expect("system random generator failed");
    v
}

/// A random base64url string of `n` bytes.
pub fn random_b64(n: usize) -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(n))
}

/// An opaque id for rows (16 random bytes).
pub fn new_id() -> String {
    random_b64(16)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    diagrove_store::sha256_hex(bytes)
}

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')).ok()
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Values signed with HMAC-SHA256 under the session secret, as `payload.signature`.
#[derive(Clone)]
pub struct Signer {
    key: ring::hmac::Key,
}

impl Signer {
    pub fn new(secret: &[u8]) -> Self {
        Signer {
            key: ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret),
        }
    }

    pub fn sign(&self, payload: &[u8]) -> String {
        let tag = ring::hmac::sign(&self.key, payload);
        format!("{}.{}", b64(payload), b64(tag.as_ref()))
    }

    pub fn verify(&self, value: &str) -> Option<Vec<u8>> {
        let (p, t) = value.split_once('.')?;
        let payload = unb64(p)?;
        let tag = unb64(t)?;
        ring::hmac::verify(&self.key, &payload, &tag).ok()?;
        Some(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signer_round_trip_and_tamper() {
        let s = Signer::new(&[7u8; 32]);
        let v = s.sign(b"hello");
        assert_eq!(s.verify(&v).unwrap(), b"hello");
        let mut bad = v.clone();
        bad.insert(0, 'A');
        assert!(s.verify(&bad).is_none());
        assert!(Signer::new(&[8u8; 32]).verify(&v).is_none());
    }

    #[test]
    fn ids_are_random() {
        assert_ne!(new_id(), new_id());
        assert_eq!(random_b64(32).len(), 43);
    }
}
