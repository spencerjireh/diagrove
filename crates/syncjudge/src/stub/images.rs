//! Images in the stub (08 "Images (M3-10)"): stored content-addressed, outside
//! the CRDT. A document's image set is every image uploaded to it and every
//! image a retained version's text refers to; it decides who may read an
//! image, and is recomputed when versions are thinned and when the document
//! is deleted. Images count against the owner's byte quota.

use std::collections::BTreeSet;

use diagrove_authjudge::http::{Request, Response};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{err, not_found, Doc, Fault, Role, State, Stub};

/// Image upload cap (08 "Limits": image upload 10 MB).
pub(crate) const MAX_IMAGE: usize = 10 * 1024 * 1024;

pub(crate) struct Image {
    pub bytes: Vec<u8>,
    pub kind: &'static str,
}

/// A deleted document's image set left behind with its readers
/// (`no-recompute-on-delete` only).
pub(crate) struct Ghost {
    pub set: BTreeSet<String>,
    pub readers: Vec<String>,
}

pub(crate) fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).contains("<svg") {
        Some("image/svg+xml")
    } else {
        None
    }
}

pub(crate) fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The image hashes a `.drawio` text refers to as `/api/images/<hash>`.
pub(crate) fn refs(text: &[u8]) -> BTreeSet<String> {
    const P: &[u8] = b"/api/images/";
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i + P.len() <= text.len() {
        if &text[i..i + P.len()] == P {
            let h: Vec<u8> = text[i + P.len()..]
                .iter()
                .take(64)
                .copied()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            if h.len() == 64 {
                out.insert(String::from_utf8_lossy(&h).to_ascii_lowercase());
            }
            i += P.len();
        } else {
            i += 1;
        }
    }
    out
}

impl Stub {
    /// The set from scratch: uploads and every retained version's references.
    pub(crate) fn recompute_images(&self, d: &mut Doc) {
        let mut set = d.uploads.clone();
        if self.has(Fault::SetFromUploadsOnly) {
        } else if self.has(Fault::SetFromLatestOnly) {
            set.extend(refs(&d.latest().text));
        } else {
            for v in &d.versions {
                set.extend(refs(&v.text));
            }
        }
        d.image_set = set;
    }

    /// After a version is added (a seal, a save, a restore, a creation);
    /// `thinned` when the cap removed versions in the same step.
    pub(crate) fn images_after_version(&self, d: &mut Doc, thinned: bool) {
        let uploads = d.uploads.clone();
        d.image_set.extend(uploads);
        if self.has(Fault::SetFromLatestOnly) {
            self.recompute_images(d);
            return;
        }
        if !self.has(Fault::SetFromUploadsOnly) {
            let r = refs(&d.latest().text);
            d.image_set.extend(r);
        }
        if thinned && !self.has(Fault::NoRecomputeOnThinning) {
            self.recompute_images(d);
        }
    }

    /// After thinning removed versions.
    pub(crate) fn images_after_thinning(&self, d: &mut Doc) {
        if !self.has(Fault::NoRecomputeOnThinning) {
            self.recompute_images(d);
        }
    }

    /// Before a document is deleted.
    pub(crate) fn images_on_delete(&self, st: &mut State, id: &str) {
        if !self.has(Fault::NoRecomputeOnDelete) {
            return;
        }
        let Some(d) = st.docs.get(id) else { return };
        let set = d.image_set.clone();
        let users: Vec<String> = st.users.keys().cloned().collect();
        let readers = users
            .into_iter()
            .filter(|u| self.role_of(st, id, u).is_some())
            .collect();
        st.ghosts.push(super::images::Ghost { set, readers });
    }

    /// Bytes of images counted for `owner`: each image once per owner.
    pub(crate) fn image_bytes(&self, st: &State, owner: &str) -> u64 {
        if self.has(Fault::ImagesNotCounted) {
            return 0;
        }
        let mut seen = BTreeSet::new();
        let mut bytes = 0;
        for d in st.docs.values().filter(|d| d.owner == owner) {
            bytes += d.extra_counted;
            for h in &d.image_set {
                if seen.insert(h.clone()) {
                    bytes += st.images.get(h).map_or(0, |i| i.bytes.len() as u64);
                }
            }
        }
        bytes
    }

    /// `POST /api/documents/{id}/images`.
    pub(crate) fn upload(
        &self,
        st: &mut State,
        r: &Request,
        id: &str,
        role: Role,
        edit_token: bool,
    ) -> Response {
        if !(role >= Role::Editor && edit_token) && !self.has(Fault::ViewerMayUpload) {
            return err(403, "forbidden", "editors only");
        }
        if r.body.len() > MAX_IMAGE {
            return err(413, "too_large", "over 10 MB");
        }
        let Some(kind) = sniff(&r.body) else {
            return err(422, "invalid", "not an image");
        };
        let h = hash(&r.body);
        let owner = st.docs[id].owner.clone();
        let already = st.docs[id].image_set.contains(&h);
        let (_, used) = super::usage(self, st, &owner);
        let over = !already && used + r.body.len() as u64 > self.setup.quota_bytes;
        if over && !self.has(Fault::RefusedUploadStored) {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        st.images.entry(h.clone()).or_insert(super::images::Image {
            bytes: r.body.clone(),
            kind,
        });
        let dup = self.has(Fault::DuplicateUploadCounted);
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        if dup && d.uploads.contains(&h) {
            d.extra_counted += r.body.len() as u64;
        }
        d.uploads.insert(h.clone());
        if !self.has(Fault::UploadJoinsAtSeal) {
            d.image_set.insert(h.clone());
        }
        if over {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        Response::json(201, &json!({"hash": h, "url": format!("/api/images/{h}")}))
    }

    /// `GET /api/images/{hash}` for a caller with `roles` (document id to
    /// whether the caller may read it) and, for a person, `user`.
    pub(crate) fn read_image(
        &self,
        st: &State,
        h: &str,
        readable: impl Fn(&str) -> bool,
        user: Option<&str>,
    ) -> Response {
        let Some(img) = st.images.get(h) else {
            return not_found();
        };
        let ok = self.has(Fault::ImageReadableByAnyone)
            || st
                .docs
                .values()
                .any(|d| d.image_set.contains(h) && readable(&d.id))
            || user.is_some_and(|u| {
                st.ghosts
                    .iter()
                    .any(|g| g.set.contains(h) && g.readers.iter().any(|x| x == u))
            });
        if !ok {
            return not_found();
        }
        let mut resp = Response::new(200)
            .with("Content-Type", img.kind)
            .body(img.bytes.clone());
        if img.kind == "image/svg+xml" {
            resp = resp.with(
                "Content-Security-Policy",
                "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox",
            );
        }
        resp
    }
}
