//! Reading an input file as 07 "Input" says: the form from the content, then the
//! envelope, then the scene as JSON. The judge's own reader: it is the stand-in's,
//! and it opens the files real Excalidraw exported (`corpus/judge/excalidraw/reference`).

use crate::fault::Faulty;
use crate::forms::{MIME, PNG_SIGNATURE};
use base64::Engine as _;
use serde_json::Value;
use std::io::Read as _;

/// Decompressed content may not be larger.
pub const LIMIT: u64 = 256 * 1024 * 1024;

pub struct Unreadable(pub String);

fn no(why: &str) -> Unreadable {
    Unreadable(why.to_owned())
}

/// Hooks for the faults that end the process.
fn abort_if(fault: Faulty, name: &str) {
    if fault.on(name) {
        std::process::abort();
    }
}

fn json(bytes: &[u8], fault: Faulty) -> Result<Value, Unreadable> {
    let owned;
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) if fault.on("invalid-utf8-lossy") => {
            owned = String::from_utf8_lossy(bytes).into_owned();
            &owned
        }
        Err(_) => {
            if fault.on("robust-exit-101-utf8") {
                std::process::exit(101);
            }
            return Err(no("not UTF-8"));
        }
    };
    json_text(text, fault)
}

/// The deepest nesting of arrays and objects in a JSON text.
fn depth(text: &str) -> usize {
    let (mut now, mut most, mut in_string, mut escaped) = (0usize, 0usize, false, false);
    for b in text.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' | b'{' => {
                now += 1;
                most = most.max(now);
            }
            b']' | b'}' => now = now.saturating_sub(1),
            _ => {}
        }
    }
    most
}

/// Four hex digits at `at`, as a UTF-16 unit.
fn unit(bytes: &[u8], at: usize) -> Option<u16> {
    let hex = bytes.get(at..at + 4)?;
    u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
}

/// A JSON text in which every `\u` escape that is half of a surrogate pair on its own
/// is written `�` (or, under a fault, removed).
fn lone_surrogates(text: &str, replacement: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut copied, mut in_string) = (0, 0, false);
    while i < b.len() {
        if !in_string {
            in_string = b[i] == b'"';
            i += 1;
            continue;
        }
        match b[i] {
            b'"' => {
                in_string = false;
                i += 1;
            }
            b'\\' if b.get(i + 1) == Some(&b'u') => match unit(b, i + 2) {
                Some(high) if (0xd800..0xdc00).contains(&high) => {
                    let low = (b.get(i + 6) == Some(&b'\\') && b.get(i + 7) == Some(&b'u'))
                        .then(|| unit(b, i + 8))
                        .flatten();
                    if low.is_some_and(|l| (0xdc00..0xe000).contains(&l)) {
                        i += 12;
                    } else {
                        out.push_str(&text[copied..i]);
                        out.push_str(replacement);
                        i += 6;
                        copied = i;
                    }
                }
                Some(low) if (0xdc00..0xe000).contains(&low) => {
                    out.push_str(&text[copied..i]);
                    out.push_str(replacement);
                    i += 6;
                    copied = i;
                }
                _ => i += 2,
            },
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    out
}

fn json_text(text: &str, fault: Faulty) -> Result<Value, Unreadable> {
    if fault.on("robust-abort-nul") && text.contains('\0') {
        std::process::abort();
    }
    if fault.on("robust-abort-surrogate") && text.contains("\\ud8") {
        std::process::abort();
    }
    if fault.on("robust-exit-3-exponent") && text.contains("e9999") {
        std::process::exit(3);
    }
    let deep = depth(text);
    let limit = if fault.on("depth-64") {
        64
    } else if fault.on("depth-127") {
        127
    } else if fault.on("depth-129") {
        129
    } else {
        128
    };
    if deep > limit {
        abort_if(fault, "robust-abort-deep");
        if fault.on("depth-unlimited") {
            return Ok(serde_json::json!({"elements": []}));
        }
        return Err(no("nested deeper than 128 levels"));
    }
    let fixed;
    let text = if fault.on("surrogate-refused") || !text.contains("\\u") {
        text
    } else {
        fixed = lone_surrogates(
            text,
            if fault.on("surrogate-dropped") {
                ""
            } else {
                "\\ufffd"
            },
        );
        &fixed
    };
    // The levels were counted above, so serde_json's own limit (127) is not needed.
    let mut de = serde_json::Deserializer::from_str(text);
    de.disable_recursion_limit();
    let value: Value = serde::Deserialize::deserialize(&mut de)
        .map_err(|e| Unreadable(format!("not JSON ({e})")))?;
    if de.end().is_err() && !fault.on("trailing-garbage-accepted") {
        return Err(no("text after the JSON value"));
    }
    Ok(value)
}

fn inflate(bytes: &[u8], fault: Faulty) -> Result<Vec<u8>, Unreadable> {
    let limit = if fault.on("bomb-limit-small") {
        1024 * 1024
    } else {
        LIMIT
    };
    let mut out = Vec::new();
    let mut reader = flate2::read::ZlibDecoder::new(bytes).take(limit + 1);
    match reader.read_to_end(&mut out) {
        Ok(_) => {}
        Err(_) if fault.on("truncated-zlib-accepted") => {}
        Err(_) => {
            if fault.on("robust-hang-zlib") {
                std::thread::sleep(std::time::Duration::from_secs(120));
            }
            return Err(no("a broken zlib stream"));
        }
    }
    if out.len() as u64 > limit {
        if fault.on("bomb-unlimited") {
            return Ok(b"{\"elements\":[]}".to_vec());
        }
        return Err(no("decompressed content above 256 MiB"));
    }
    Ok(out)
}

/// The scene inside an envelope.
fn envelope(text: &str, fault: Faulty) -> Result<Value, Unreadable> {
    let value = json_text(text, fault)?;
    let Some(encoded) = value.get("encoded").and_then(Value::as_str) else {
        if fault.on("legacy-envelope-refused") {
            return Err(no("no `encoded`"));
        }
        return Ok(value);
    };
    if value.get("encoding").and_then(Value::as_str) != Some("bstring")
        && !fault.on("envelope-encoding-unchecked")
    {
        return Err(no("`encoding` is not bstring"));
    }
    let mut bytes = Vec::with_capacity(encoded.len());
    for c in encoded.chars() {
        let n = c as u32;
        if n > 0xff && !fault.on("high-char-low-byte") {
            return Err(no("a character above U+00FF in `encoded`"));
        }
        bytes.push(n as u8);
    }
    let compressed = (value.get("compressed") == Some(&Value::Bool(true))
        || fault.on("compressed-flag-ignored"))
        && !fault.on("never-inflated");
    let scene = if compressed {
        inflate(&bytes, fault)?
    } else {
        bytes
    };
    json(&scene, fault)
}

fn byte_text(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

fn from_png(bytes: &[u8], fault: Faulty) -> Result<Value, Unreadable> {
    let mut at = PNG_SIGNATURE.len();
    let mut found: Option<&[u8]> = None;
    let mut first = true;
    let mut ended = false;
    // Chunks are walked until the scene chunk; one that runs past the end of the file
    // or has a wrong CRC on the way makes the file unreadable. Nothing after is read.
    while at < bytes.len() {
        let broken = || {
            abort_if(fault, "robust-abort-png");
            no("a broken PNG")
        };
        if at + 8 > bytes.len() {
            if found.is_some() {
                break;
            }
            return Err(broken());
        }
        let len =
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let kind = &bytes[at + 4..at + 8];
        let end = at + 8 + len;
        let whole = end + 4 <= bytes.len();
        let sound = whole
            && (fault.on("png-crc-unchecked")
                || crate::forms::crc32(&bytes[at + 4..end]).to_be_bytes() == bytes[end..end + 4]);
        if !sound {
            if found.is_some() && !fault.on("png-checks-after-scene") {
                break;
            }
            if found.is_some() && !whole && !fault.on("png-checks-after-scene") {
                break;
            }
            return Err(broken());
        }
        if first && kind != b"IHDR" && fault.on("png-needs-ihdr") {
            return Err(no("a PNG without IHDR"));
        }
        first = false;
        ended |= kind == b"IEND";
        let data = &bytes[at + 8..end];
        let texty =
            kind == b"tEXt" || (fault.on("png-ztxt") && (kind == b"zTXt" || kind == b"iTXt"));
        if texty && (found.is_none() || fault.on("png-last-chunk")) {
            if let Some(zero) = data.iter().position(|b| *b == 0) {
                if &data[..zero] == MIME.as_bytes() || fault.on("png-any-text-chunk") {
                    found = Some(&data[zero + 1..]);
                }
            }
        }
        at = end + 4;
        let goes_on = fault.on("png-last-chunk")
            || fault.on("png-checks-after-scene")
            || fault.on("png-needs-iend");
        if found.is_some() && !goes_on {
            break;
        }
    }
    let Some(text) = found else {
        if fault.on("png-no-chunk-empty") {
            return Ok(serde_json::json!({"elements": []}));
        }
        return Err(no("a PNG without an Excalidraw scene"));
    };
    if fault.on("png-needs-iend") && !ended {
        return Err(no("a PNG without IEND"));
    }
    if fault.on("png-utf8-text") {
        return envelope(&String::from_utf8_lossy(text), fault);
    }
    envelope(&byte_text(text), fault)
}

fn from_svg(text: &str, marker: usize, fault: Faulty) -> Result<Value, Unreadable> {
    const START: &str = "<!-- payload-start -->";
    const END: &str = "<!-- payload-end -->";
    let after = &text[marker..];
    let start = if fault.on("svg-last-payload") {
        after.rfind(START)
    } else {
        after.find(START)
    }
    .ok_or_else(|| no("no payload"))?;
    let rest = &after[start + START.len()..];
    let end = rest.find(END).ok_or_else(|| no("no payload end"))?;
    // ASCII white space in the payload is ignored and padding may be missing.
    let mut payload: String = if fault.on("svg-no-trim") {
        rest[..end].to_owned()
    } else if fault.on("base64-inner-space-refused") {
        rest[..end].trim().to_owned()
    } else {
        rest[..end]
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect()
    };
    if fault.on("base64-urlsafe-accepted") {
        payload = payload.replace('-', "+").replace('_', "/");
    }
    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(
            if fault.on("base64-padding-required") {
                base64::engine::DecodePaddingMode::RequireCanonical
            } else {
                base64::engine::DecodePaddingMode::Indifferent
            },
        ),
    );
    let decoded = engine.decode(payload.as_bytes()).map_err(|_| {
        if fault.on("robust-flood") {
            for line in 0..12 {
                eprintln!("  at frame {line}");
            }
        }
        no("broken base64")
    })?;
    const VERSION: &str = "<!-- payload-version:";
    let version = text.find(VERSION).and_then(|at| {
        let rest = &text[at + VERSION.len()..];
        rest.find("-->").map(|e| rest[..e].trim())
    });
    let version = match version {
        None if fault.on("svg-no-version-v2") => Some("2"),
        v => v,
    };
    if fault.on("svg-v3-refused") && !matches!(version, None | Some("1" | "2")) {
        return Err(no("an unknown payload version"));
    }
    let utf8 = (matches!(version, None | Some("1")) && !fault.on("svg-v1-bytes"))
        || (fault.on("svg-v2-utf8") && version == Some("2"));
    if utf8 {
        let text = String::from_utf8(decoded).map_err(|_| no("the payload is not UTF-8"))?;
        envelope(&text, fault)
    } else {
        envelope(&byte_text(&decoded), fault)
    }
}

/// The scene of an input file. `name`: the file's name, read only under a fault.
pub fn scene(bytes: &[u8], name: &str, fault: Faulty) -> Result<Value, Unreadable> {
    let marker = format!("payload-type:{MIME}");
    let text = std::str::from_utf8(bytes).ok();
    let (png, svg) = if fault.on("form-by-extension") {
        (name.ends_with(".png"), name.ends_with(".svg").then_some(0))
    } else {
        let png = bytes.starts_with(&PNG_SIGNATURE);
        (
            png,
            if png {
                None
            } else {
                text.and_then(|t| t.find(&marker))
            },
        )
    };
    if png {
        return from_png(bytes, fault);
    }
    if let Some(at) = svg {
        let text = text.ok_or_else(|| no("not UTF-8"))?;
        match from_svg(text, at, fault) {
            Err(e) if fault.on("svg-marker-fallback-json") && e.0.starts_with("no payload") => {}
            other => return other,
        }
    }
    let value = json(bytes, fault)?;
    if fault.on("plain-envelope-accepted") && value.get("encoded").is_some() {
        return envelope(text.unwrap_or(""), fault);
    }
    Ok(value)
}
