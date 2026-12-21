//! The compressed-page path of `.drawio` import.
//!
//! libFuzzer cannot find its way through base64 and deflate on its own, so the
//! harness does the wrapping: the input is treated as the page XML, URL-encoded,
//! deflated, base64-encoded and placed in an `<mxfile><diagram>` container. The
//! first byte picks a variant that also damages the wrapping.
#![no_main]

use std::io::Write;

use base64::Engine;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let Ok(xml) = std::str::from_utf8(rest) else {
        return;
    };
    let encoded = if mode & 1 == 0 {
        percent_encoding::utf8_percent_encode(xml, percent_encoding::NON_ALPHANUMERIC).to_string()
    } else {
        // Raw text: stray `%` sequences reach the URL decoder as written.
        xml.to_owned()
    };
    let mut encoder =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    if encoder.write_all(encoded.as_bytes()).is_err() {
        return;
    }
    let Ok(mut deflated) = encoder.finish() else {
        return;
    };
    if mode & 2 != 0 {
        // Truncate the deflate stream.
        deflated.truncate(deflated.len() / 2);
    }
    let mut b64 = base64::engine::general_purpose::STANDARD.encode(&deflated);
    if mode & 4 != 0 {
        b64.insert(b64.len() / 2, '\n');
    }
    let file = format!("<mxfile><diagram id=\"p\" name=\"P\">{b64}</diagram></mxfile>");
    let _ = diagrove_compat_drawio::import_str(&file);
});
