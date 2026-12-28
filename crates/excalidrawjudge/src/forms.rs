//! The three input forms, written by the judge: a scene as plain JSON, inside an SVG
//! comment payload, and inside a PNG `tEXt` chunk, with the envelopes Excalidraw's
//! `encode.ts` and `image.ts` describe.

use base64::Engine as _;
use std::io::Write as _;

pub const MIME: &str = "application/vnd.excalidraw+json";
pub const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

pub fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(bytes);
    e.finish().unwrap_or_default()
}

/// Bytes as a string with one character per byte.
pub fn byte_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

/// The envelope JSON around a scene: `{"version":"1","encoding":"bstring",...}`.
pub fn envelope(scene: &[u8], compressed: bool) -> String {
    let body = if compressed {
        zlib(scene)
    } else {
        scene.to_vec()
    };
    serde_json::json!({
        "version": "1",
        "encoding": "bstring",
        "compressed": compressed,
        "encoded": byte_string(&body),
    })
    .to_string()
}

/// A JSON text with every character above ASCII written as a `\u` escape.
pub fn ascii_json(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                out.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    out
}

/// A text whose characters are all below U+0100, as one byte each.
pub fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| c as u32 as u8).collect()
}

pub fn base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// An SVG file around a payload. `version`: the payload-version comment, when any.
pub fn svg(payload: &str, version: Option<&str>) -> String {
    let version = version.map_or_else(String::new, |v| format!("<!-- payload-version:{v} -->"));
    format!(
        "<svg version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 30\" width=\"40\" height=\"30\">\n  <!-- svg-source:excalidraw -->\n  <metadata><!-- payload-type:{MIME} -->{version}<!-- payload-start -->{payload}<!-- payload-end --></metadata>\n  <rect x=\"0\" y=\"0\" width=\"40\" height=\"30\" fill=\"#ffffff\"></rect>\n</svg>\n"
    )
}

/// The SVG form as Excalidraw writes it now: version 2, a compressed envelope, one
/// byte per character.
pub fn svg_v2(scene: &[u8]) -> String {
    svg(&base64(&latin1(&envelope(scene, true))), Some("2"))
}

pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out
}

pub fn text_chunk(keyword: &str, text: &[u8]) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(text);
    chunk(b"tEXt", &data)
}

fn header() -> Vec<u8> {
    // 1 x 1, eight-bit grey.
    chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0])
}

fn pixels() -> Vec<u8> {
    chunk(b"IDAT", &zlib(&[0, 0xee]))
}

/// A one-pixel PNG with the given chunks between the header and the pixels.
pub fn png_with(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = PNG_SIGNATURE.to_vec();
    out.extend(header());
    for c in chunks {
        out.extend_from_slice(c);
    }
    out.extend(pixels());
    out.extend(chunk(b"IEND", &[]));
    out
}

/// A one-pixel PNG with the chunks after the pixels, where Excalidraw puts its own.
pub fn png_with_after(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut out = PNG_SIGNATURE.to_vec();
    out.extend(header());
    out.extend(pixels());
    for c in chunks {
        out.extend_from_slice(c);
    }
    out.extend(chunk(b"IEND", &[]));
    out
}

/// The PNG form as Excalidraw writes it: a compressed envelope in a `tEXt` chunk.
pub fn png(scene: &[u8]) -> Vec<u8> {
    png_with_after(&[text_chunk(MIME, &latin1(&envelope(scene, true)))])
}
