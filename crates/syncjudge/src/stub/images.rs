//! Images in the stub (08 "Images (M3-10)"): stored content-addressed, outside
//! the CRDT. A document's image set is every image uploaded to it (kept until
//! the document is deleted) and every image a retained version's text brought
//! in: a reference joins when the version is stored, if the server holds the
//! image and one of the version's authors could read it then (seventh
//! amendment). The set decides who may read an image, also through a view
//! link, and is recomputed when versions are thinned and when the document is
//! deleted. Each distinct image in the sets of a user's owned documents counts
//! once against their byte quota.

use std::collections::BTreeSet;

use diagrove_authjudge::http::{Request, Response};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::{err, not_found, Author, Doc, Fault, Role, State, Stub};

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
    /// The set from scratch: uploads (kept until the document is deleted)
    /// and the images every retained version brought in.
    pub(crate) fn recompute_images(&self, d: &mut Doc) {
        let mut set = if self.has(Fault::UploadDroppedOnThinning) {
            let referred: BTreeSet<String> =
                d.versions.iter().flat_map(|v| refs(&v.text)).collect();
            d.uploads.intersection(&referred).cloned().collect()
        } else {
            d.uploads.clone()
        };
        if self.has(Fault::SetFromUploadsOnly) {
        } else if self.has(Fault::SetFromLatestOnly) {
            set.extend(d.latest().images.iter().cloned());
        } else {
            for v in &d.versions {
                set.extend(v.images.iter().cloned());
            }
        }
        d.image_set = set;
    }

    /// Whether `a` could read image `h` while document `doc` gets a version
    /// (08 "Images (M3-10)"): through the set of a document they can view
    /// (a token: within its documents), or because they uploaded it.
    fn could_read(&self, st: &State, a: &Author, h: &str) -> bool {
        let Some(user) = &a.user else { return false };
        let token = a
            .token
            .as_ref()
            .and_then(|t| st.tokens.iter().position(|k| &k.id == t));
        let uploaded = st.uploaders.get(h).is_some_and(|u| u.contains(user));
        if uploaded && !self.has(Fault::UploaderNotAdmitted) {
            return true;
        }
        st.docs.values().any(|d| {
            d.image_set.contains(h)
                && match token {
                    Some(i) if !self.has(Fault::TokenReadsBeyondScope) => {
                        self.token_role(st, i, &d.id).is_some()
                    }
                    _ => self.role_of(st, &d.id, user).is_some(),
                }
        })
    }

    /// After a version is added to `id` (a seal, a save, a restore, a
    /// creation); `thinned` when the cap removed versions in the same step.
    /// The references of the new version join only when held and readable
    /// by one of its authors.
    pub(crate) fn images_after_version(&self, st: &mut State, id: &str, thinned: bool) {
        let Some(d) = st.docs.get(id) else { return };
        let v = d.latest();
        let admitted: BTreeSet<String> = refs(&v.text)
            .into_iter()
            .filter(|h| st.images.contains_key(h))
            .filter(|h| {
                self.has(Fault::HashGrantsImage)
                    || v.authors.iter().any(|a| self.could_read(st, a, h))
            })
            .collect();
        let d = st.docs.get_mut(id).unwrap_or_else(|| unreachable!());
        if let Some(v) = d.versions.last_mut() {
            v.images = admitted.clone();
        }
        let uploads = d.uploads.clone();
        d.image_set.extend(uploads);
        if self.has(Fault::SetFromLatestOnly) {
            self.recompute_images(d);
            return;
        }
        if !self.has(Fault::SetFromUploadsOnly) {
            d.image_set.extend(admitted);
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

    /// Bytes of images counted for `owner`: each distinct image in the sets
    /// of the documents they own, once, whoever uploaded it.
    pub(crate) fn image_bytes(&self, st: &State, owner: &str) -> u64 {
        if self.has(Fault::ImagesNotCounted) {
            return 0;
        }
        let size = |h: &String| st.images.get(h).map_or(0, |i| i.bytes.len() as u64);
        if self.has(Fault::ImageCountedForUploader) {
            let held: BTreeSet<&String> =
                st.docs.values().flat_map(|d| d.image_set.iter()).collect();
            return held
                .into_iter()
                .filter(|h| st.uploaders.get(*h).is_some_and(|u| u.contains(owner)))
                .map(size)
                .sum();
        }
        let mut seen = BTreeSet::new();
        let mut bytes = 0;
        for d in st.docs.values().filter(|d| d.owner == owner) {
            bytes += d.extra_counted;
            if self.has(Fault::ImageCountedPerDocument) {
                seen.clear();
            }
            for h in &d.image_set {
                if seen.insert(h.clone()) {
                    bytes += size(h);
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
        uploader: Option<&str>,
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
        if let Some(u) = uploader {
            st.uploaders
                .entry(h.clone())
                .or_default()
                .insert(u.to_owned());
        }
        if !self.has(Fault::UploadJoinsAtSeal) {
            d.image_set.insert(h.clone());
        }
        if over {
            return err(413, "quota_exceeded", "quota exceeded");
        }
        Response::json(201, &json!({"hash": h, "url": format!("/api/images/{h}")}))
    }

    /// `GET /api/links/{link}/images/{hash}`: a live view link reads an image
    /// in its document's set (seventh amendment).
    pub(crate) fn link_image(&self, st: &State, link: &str, h: &str, now: i64) -> Response {
        let l = if self.has(Fault::DeadLinkReadsImages) {
            st.links.get(link)
        } else {
            self.live_link(st, link, now)
        };
        let Some(l) = l else { return not_found() };
        if l.role != Role::Viewer && !self.has(Fault::EditLinkReadsImages) {
            return not_found();
        }
        let in_set = st.docs.get(&l.doc).is_some_and(|d| d.image_set.contains(h));
        if !in_set && !self.has(Fault::LinkImageAnyHash) {
            return not_found();
        }
        match st.images.get(h) {
            Some(img) => image_response(img),
            None => not_found(),
        }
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
        image_response(img)
    }
}

fn image_response(img: &Image) -> Response {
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
