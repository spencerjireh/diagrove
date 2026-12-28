//! From bytes to the scene's JSON (07, "Input"): the three forms, found by content,
//! and the envelope with its `bstring` encoding and optional zlib compression.

use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::DecodePaddingMode;
use base64::Engine;
use flate2::{Decompress, FlushDecompress, Status};

use crate::json::{self, JsonError, Value};
use crate::Error;

pub(crate) const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
/// The keyword of the PNG text chunk, and the payload type named in an SVG.
pub(crate) const MIME: &str = "application/vnd.excalidraw+json";
const SVG_MARKER: &str = "payload-type:application/vnd.excalidraw+json";
const PAYLOAD_START: &str = "<!-- payload-start -->";
const PAYLOAD_END: &str = "<!-- payload-end -->";
const VERSION_START: &str = "<!-- payload-version:";
const COMMENT_END: &str = " -->";

/// Decompressed content may be this large (256 MiB).
pub(crate) const MAX_INFLATED: usize = 256 << 20;

/// Base64 with the standard alphabet, padded or not.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

fn err<T>(message: &str) -> Result<T, Error> {
    Err(Error(message.to_owned()))
}

fn parse_json(text: &str) -> Result<Value, Error> {
    json::parse(text).map_err(|e| match e {
        JsonError::Syntax(at) => Error(format!("not valid JSON (at byte {at})")),
        JsonError::TooDeep => Error(format!(
            "JSON nested deeper than {} levels",
            json::MAX_DEPTH
        )),
    })
}

fn utf8(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|_| Error("not valid UTF-8".to_owned()))
}

/// Each byte as one character.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// The scene of an input in any of the three forms, checked to be a scene.
pub(crate) fn scene(bytes: &[u8]) -> Result<Value, Error> {
    let scene = if bytes.starts_with(&PNG_SIGNATURE) {
        let text = latin1(png_text(bytes)?);
        open_envelope(parse_json(&text)?)?
    } else {
        match std::str::from_utf8(bytes) {
            Ok(text) if text.contains(SVG_MARKER) => {
                let payload = svg_payload(text)?;
                open_envelope(parse_json(&payload)?)?
            }
            Ok(text) => parse_json(text)?,
            Err(_) => return err("not valid UTF-8"),
        }
    };
    check_scene(&scene)?;
    Ok(scene)
}

fn check_scene(scene: &Value) -> Result<(), Error> {
    if !scene.is_object() {
        return err("not a scene: the top level is not an object");
    }
    if scene.get("elements").and_then(Value::as_array).is_none() {
        return err("not a scene: no elements array");
    }
    match scene.get("type") {
        None => Ok(()),
        Some(Value::String(t)) if t == "excalidraw" || t == "excalidraw/clipboard" => Ok(()),
        Some(_) => err("not a scene: the type is not excalidraw"),
    }
}

/// The text of the first `tEXt` chunk with the scene's keyword. Every chunk up to it
/// must be whole and carry the right checksum; nothing after it is read.
fn png_text(bytes: &[u8]) -> Result<&[u8], Error> {
    let mut rest = &bytes[PNG_SIGNATURE.len()..];
    while !rest.is_empty() {
        if rest.len() < 12 {
            return err("broken PNG: a chunk is cut short");
        }
        let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if length > rest.len() - 12 {
            return err("broken PNG: a chunk is cut short");
        }
        let kind = &rest[4..8];
        let data = &rest[8..8 + length];
        let sum = &rest[8 + length..12 + length];
        let mut crc = flate2::Crc::new();
        crc.update(&rest[4..8 + length]);
        if crc.sum().to_be_bytes() != sum {
            return err("broken PNG: a chunk has a wrong checksum");
        }
        if kind == b"tEXt" {
            if let Some(nul) = data.iter().position(|&b| b == 0) {
                if &data[..nul] == MIME.as_bytes() {
                    return Ok(&data[nul + 1..]);
                }
            }
        }
        if kind == b"IEND" {
            break;
        }
        rest = &rest[12 + length..];
    }
    err("no Excalidraw scene in the PNG")
}

/// The envelope text embedded in an SVG.
fn svg_payload(text: &str) -> Result<String, Error> {
    let Some(start) = text.find(PAYLOAD_START) else {
        return err("no Excalidraw payload in the SVG");
    };
    let after = &text[start + PAYLOAD_START.len()..];
    let Some(end) = after.find(PAYLOAD_END) else {
        return err("no Excalidraw payload in the SVG");
    };
    // ASCII white space in the payload is not part of the base64.
    let payload: String = after[..end]
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect();
    let Ok(decoded) = BASE64.decode(payload) else {
        return err("broken base64 in the SVG payload");
    };
    // Version 1, or none named: the bytes are UTF-8. Any other: one byte, one character.
    let version = text.find(VERSION_START).and_then(|at| {
        let rest = &text[at + VERSION_START.len()..];
        rest.find(COMMENT_END).map(|end| &rest[..end])
    });
    match version {
        None | Some("1") => Ok(utf8(&decoded)?.to_owned()),
        Some(_) => Ok(latin1(&decoded)),
    }
}

/// The scene inside an envelope, or the envelope itself when it has no `encoded`.
fn open_envelope(envelope: Value) -> Result<Value, Error> {
    let Some(encoded) = envelope.get("encoded").and_then(Value::as_str) else {
        return Ok(envelope);
    };
    if envelope.get("encoding").and_then(Value::as_str) != Some("bstring") {
        return err("the embedded scene has an encoding other than bstring");
    }
    let mut bytes = Vec::with_capacity(encoded.len());
    for c in encoded.chars() {
        match u8::try_from(u32::from(c)) {
            Ok(b) => bytes.push(b),
            Err(_) => return err("the embedded scene has a character that is not a byte"),
        }
    }
    if envelope.get("compressed") == Some(&Value::Bool(true)) {
        bytes = inflate(&bytes, MAX_INFLATED)?;
    }
    parse_json(utf8(&bytes)?)
}

/// The content of a zlib stream, refused above `limit` bytes. What follows the
/// stream is not read.
pub(crate) fn inflate(input: &[u8], limit: usize) -> Result<Vec<u8>, Error> {
    let mut stream = Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    loop {
        if out.len() == out.capacity() {
            if out.len() > limit {
                return err("the embedded scene is larger than 256 MiB");
            }
            // One byte past the limit can be held, to tell "at" from "above".
            let room = limit + 1 - out.len();
            out.reserve_exact(room.min(out.len().clamp(64 << 10, 16 << 20)));
        }
        let consumed = stream.total_in() as usize;
        let produced = stream.total_out();
        let status = stream
            .decompress_vec(&input[consumed..], &mut out, FlushDecompress::None)
            .map_err(|_| Error("broken zlib stream in the embedded scene".to_owned()))?;
        if out.len() > limit {
            return err("the embedded scene is larger than 256 MiB");
        }
        match status {
            Status::StreamEnd => break,
            Status::Ok | Status::BufError => {
                let stuck =
                    stream.total_in() as usize == consumed && stream.total_out() == produced;
                if stuck && out.len() < out.capacity() {
                    return err("broken zlib stream in the embedded scene: cut short");
                }
            }
        }
    }
    Ok(out)
}

/// See `crate::is_scene`.
pub(crate) fn is_scene(bytes: &[u8]) -> bool {
    if bytes.starts_with(&PNG_SIGNATURE) {
        let mut needle = b"tEXt".to_vec();
        needle.extend_from_slice(MIME.as_bytes());
        needle.push(0);
        return bytes.windows(needle.len()).any(|w| w == needle);
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    if text.contains(SVG_MARKER) {
        return true;
    }
    // A scene is an object: anything else is told apart without reading it all.
    if !text
        .trim_start_matches([' ', '\t', '\n', '\r'])
        .starts_with('{')
    {
        return false;
    }
    json::parse(text).is_ok_and(|v| check_scene(&v).is_ok())
}
