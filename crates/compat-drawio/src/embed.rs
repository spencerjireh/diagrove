// Ported from jgraph/drawio src/main/webapp/js/diagramly/Editor.js
// (Editor.writeGraphModelToPng, Editor.extractGraphModel),
// js/grapheditor/Editor.js (Editor.extractGraphModelFromPng),
// js/grapheditor/EditorUi.js (EditorUi.parsePng) and
// js/diagramly/EditorUi.js (EditorUi.createImageDataUri) at
// 9d42d1cbb3b3043971f8fbebf5b2e932db154897.
// Original work Copyright draw.io Ltd and draw.io AG, Apache License 2.0.
// Modified: translated to Rust and adapted for Diagrove.

//! Diagram data inside PNG and SVG images, draw.io's "editable" images
//! (docs/specs/04-drawio-compat.md, "Editable images").
//!
//! A PNG carries the file XML in a text chunk placed before the first `IDAT`
//! chunk: draw.io's export dialog writes `tEXt` with keyword `mxfile` and the
//! `encodeURIComponent` form of the XML; its export server writes `zTXt` with
//! keyword `mxGraphModel`. An SVG carries it in the `content` attribute of its
//! root element. [`png_diagram`] and [`svg_content`] read every form draw.io
//! reads; [`write_png_diagram`] writes the form the export dialog writes.

use std::io::{Read, Write};

use base64::Engine;

use crate::clipboard::decode_uri;
use crate::export::URI_COMPONENT;

/// The eight bytes every PNG starts with.
pub const PNG_SIGNATURE: [u8; 8] = [137, b'P', b'N', b'G', 13, 10, 26, 10];

/// Keyword of the text chunk draw.io's export dialog writes.
pub const PNG_KEY: &str = "mxfile";

/// Keyword draw.io's export server writes; read as well.
pub const PNG_KEY_MODEL: &str = "mxGraphModel";

/// Upper bound on the inflated size of a compressed text chunk.
const MAX_TEXT_BYTES: u64 = 64 * 1024 * 1024;

/// How the diagram is stored in a PNG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PngChunk {
    /// `tEXt` with the URL-encoded XML, as draw.io's export dialog writes it.
    #[default]
    Text,
    /// `zTXt` with the zlib-compressed URL-encoded XML (compression method 0, as the
    /// PNG specification defines it). Smaller; draw.io reads it.
    Compressed,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EmbedError {
    #[error("not a PNG image")]
    NotPng,
    #[error("the PNG has no IDAT chunk")]
    NoImageData,
    #[error("the PNG's chunks are truncated")]
    Truncated,
    #[error("the embedded diagram is not valid URL-encoded text")]
    BadEncoding,
    #[error("the embedded diagram exceeds the size limit")]
    TooLarge,
}

/// True when `bytes` start with the PNG signature.
pub fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&PNG_SIGNATURE)
}

/// `encodeURIComponent`.
pub fn encode_uri_component(text: &str) -> String {
    percent_encoding::utf8_percent_encode(text, URI_COMPONENT).to_string()
}

/// Adds `xml` (the file XML of the diagram) to `png`, before its first `IDAT`
/// chunk, as `Editor.writeGraphModelToPng(data, 'tEXt', 'mxfile',
/// encodeURIComponent(xml))` does; or as a `zTXt` chunk with [`PngChunk::Compressed`].
pub fn write_png_diagram(png: &[u8], xml: &str, chunk: PngChunk) -> Result<Vec<u8>, EmbedError> {
    let encoded = encode_uri_component(xml);
    let mut data = Vec::with_capacity(PNG_KEY.len() + 2 + encoded.len());
    data.extend_from_slice(PNG_KEY.as_bytes());
    data.push(0);
    match chunk {
        PngChunk::Text => {
            data.extend_from_slice(encoded.as_bytes());
            insert_before_idat(png, b"tEXt", &data)
        }
        PngChunk::Compressed => {
            data.push(0);
            let mut enc = flate2::write::ZlibEncoder::new(data, flate2::Compression::default());
            // Writing to a Vec cannot fail.
            let _ = enc.write_all(encoded.as_bytes());
            let data = enc.finish().unwrap_or_default();
            insert_before_idat(png, b"zTXt", &data)
        }
    }
}

/// Adds a `pHYs` chunk giving `dpi` dots per inch in both directions, as draw.io
/// does for a PNG exported at a DPI other than 100
/// (`writeGraphModelToPng(data, 'pHYs', 'dpi', dpi)`).
pub fn write_png_dpi(png: &[u8], dpi: f64) -> Result<Vec<u8>, EmbedError> {
    // One inch is exactly 0.0254 metres. JavaScript's Math.round rounds halves up.
    let dpm = (dpi / 0.0254 + 0.5).floor().clamp(0.0, f64::from(u32::MAX)) as u32;
    let mut data = Vec::with_capacity(9);
    data.extend_from_slice(&dpm.to_be_bytes());
    data.extend_from_slice(&dpm.to_be_bytes());
    data.push(1);
    insert_before_idat(png, b"pHYs", &data)
}

/// The chunks of `png` with a new chunk inserted before the first `IDAT`.
fn insert_before_idat(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Result<Vec<u8>, EmbedError> {
    if !is_png(png) {
        return Err(EmbedError::NotPng);
    }
    if png.get(12..16) != Some(b"IHDR".as_slice()) {
        return Err(EmbedError::NotPng);
    }
    let len = u32::try_from(data.len()).map_err(|_| EmbedError::TooLarge)?;
    let mut pos = 8;
    while pos + 8 <= png.len() {
        let n = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        let kind_here = &png[pos + 4..pos + 8];
        if kind_here == b"IDAT" {
            let mut out = Vec::with_capacity(png.len() + data.len() + 12);
            out.extend_from_slice(&png[..pos]);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut crc = Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend_from_slice(&crc.finish().to_be_bytes());
            out.extend_from_slice(&png[pos..]);
            return Ok(out);
        }
        pos = pos
            .checked_add(12)
            .and_then(|p| p.checked_add(n))
            .ok_or(EmbedError::Truncated)?;
    }
    Err(EmbedError::NoImageData)
}

/// The diagram XML embedded in a PNG, read as draw.io reads it
/// (`Editor.extractGraphModelFromPng`): the first `zTXt` or `tEXt` chunk before
/// `IDAT` whose keyword is `mxfile` or `mxGraphModel`. `zTXt` data is inflated as
/// zlib, or as a raw deflate stream (an older writer), read as UTF-8, and `+` is
/// read as a space; `tEXt` data is read as Latin-1. Text that starts with `%` is
/// URL-decoded, twice if it still does. `Ok(None)` when there is no such chunk,
/// including for anything that is not a PNG.
pub fn png_diagram(png: &[u8]) -> Result<Option<String>, EmbedError> {
    let Some(raw) = png_text(png)? else {
        return Ok(None);
    };
    let mut text = raw;
    for _ in 0..2 {
        if text.starts_with('%') {
            text = decode_uri(&text).ok_or(EmbedError::BadEncoding)?;
        }
    }
    Ok(Some(text))
}

/// The undecoded text of the first diagram chunk, following `EditorUi.parsePng`:
/// chunk CRCs are not checked, and a chunk of length 0 ends the walk.
fn png_text(png: &[u8]) -> Result<Option<String>, EmbedError> {
    if !is_png(png) || png.get(12..16) != Some(b"IHDR".as_slice()) {
        return Ok(None);
    }
    // Signature, then IHDR: length, type, 13 bytes of data and the CRC.
    let mut pos = 8 + 8 + 17;
    loop {
        let Some(head) = png.get(pos..pos + 8) else {
            return Ok(None);
        };
        let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = &head[4..8];
        let start = pos + 8;
        // A short read takes what is there, as substring does.
        let end = start.saturating_add(n).min(png.len());
        let value = &png[start.min(end)..end];
        match kind {
            b"zTXt" => {
                if let Some(idx) = value.iter().position(|b| *b == 0) {
                    let keyword = &value[..idx];
                    if keyword == PNG_KEY.as_bytes() || keyword == PNG_KEY_MODEL.as_bytes() {
                        let payload = value.get(idx + 2..).unwrap_or_default();
                        if let Some(text) = inflate_text(payload)? {
                            let text = text.replace('+', " ");
                            if !text.is_empty() {
                                return Ok(Some(text));
                            }
                        }
                    }
                }
            }
            b"tEXt" => {
                let mut parts = value.split(|b| *b == 0);
                let keyword = parts.next().unwrap_or_default();
                if let Some(text) = parts.next() {
                    if keyword == PNG_KEY.as_bytes() || keyword == PNG_KEY_MODEL.as_bytes() {
                        return Ok(Some(text.iter().map(|b| char::from(*b)).collect()));
                    }
                }
            }
            b"IDAT" | b"IEND" => return Ok(None),
            _ => {}
        }
        if n == 0 {
            return Ok(None);
        }
        pos = start.saturating_add(n).saturating_add(4);
    }
}

/// Inflates a `zTXt` payload: zlib first, then a raw deflate stream. `None` when
/// neither works (draw.io ignores the chunk then).
fn inflate_text(payload: &[u8]) -> Result<Option<String>, EmbedError> {
    fn run<R: Read>(reader: R) -> Result<Option<Vec<u8>>, EmbedError> {
        let mut out = Vec::new();
        match reader.take(MAX_TEXT_BYTES + 1).read_to_end(&mut out) {
            Ok(_) if out.len() as u64 > MAX_TEXT_BYTES => Err(EmbedError::TooLarge),
            Ok(_) => Ok(Some(out)),
            Err(_) => Ok(None),
        }
    }
    let bytes = match run(flate2::read::ZlibDecoder::new(payload))? {
        Some(bytes) => Some(bytes),
        None => run(flate2::read::DeflateDecoder::new(payload))?,
    };
    Ok(bytes.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// The file XML held by the `content` attribute of an SVG's root element, decoded
/// as `Editor.extractGraphModel` decodes it: text starting with `<` is the XML,
/// text starting with `%` is URL-encoded, anything else is base64 of text whose
/// `%XX` and `%uXXXX` escapes are then undone (`unescape(atob(...))`). `None` for
/// an empty attribute or text that does not decode.
pub fn svg_content(content: &str) -> Option<String> {
    let mut text = content.to_owned();
    if !text.starts_with('<') && !text.starts_with('%') && !text.is_empty() {
        // atob ignores ASCII whitespace.
        let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .ok()?;
        text = unescape(&bytes.iter().map(|b| char::from(*b)).collect::<String>());
    }
    if text.starts_with('%') {
        text = decode_uri(&text)?;
    }
    (!text.is_empty()).then_some(text)
}

/// JavaScript's `unescape`: `%XX` and `%uXXXX` become the code unit they name;
/// anything else stays.
fn unescape(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let hex = |s: &[u16]| -> Option<u16> {
        let s = String::from_utf16(s).ok()?;
        u16::from_str_radix(&s, 16).ok()
    };
    let is_hex = |u: &u16| char::from_u32(u32::from(*u)).is_some_and(|c| c.is_ascii_hexdigit());
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        if units[i] == u16::from(b'%') {
            if units.get(i + 1) == Some(&u16::from(b'u'))
                && units
                    .get(i + 2..i + 6)
                    .is_some_and(|s| s.iter().all(is_hex))
            {
                if let Some(v) = hex(&units[i + 2..i + 6]) {
                    out.push(v);
                    i += 6;
                    continue;
                }
            }
            if units
                .get(i + 1..i + 3)
                .is_some_and(|s| s.iter().all(is_hex))
            {
                if let Some(v) = hex(&units[i + 1..i + 3]) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(units[i]);
        i += 1;
    }
    String::from_utf16_lossy(&out)
}

/// CRC-32 as PNG defines it (ISO 3309, polynomial 0xedb88320).
struct Crc(u32);

impl Crc {
    fn new() -> Self {
        Crc(0xffff_ffff)
    }

    fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            let mut c = (self.0 ^ u32::from(b)) & 0xff;
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            self.0 = (self.0 >> 8) ^ c;
        }
    }

    fn finish(&self) -> u32 {
        self.0 ^ 0xffff_ffff
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1x1 transparent PNG: signature, IHDR, IDAT, IEND.
    fn tiny_png() -> Vec<u8> {
        let mut png = PNG_SIGNATURE.to_vec();
        let chunk = |png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
            png.extend_from_slice(&(data.len() as u32).to_be_bytes());
            png.extend_from_slice(kind);
            png.extend_from_slice(data);
            let mut crc = Crc::new();
            crc.update(kind);
            crc.update(data);
            png.extend_from_slice(&crc.finish().to_be_bytes());
        };
        chunk(&mut png, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&[0, 0, 0, 0, 0]).unwrap();
        chunk(&mut png, b"IDAT", &z.finish().unwrap());
        chunk(&mut png, b"IEND", &[]);
        png
    }

    #[test]
    fn crc_matches_the_png_specification() {
        // CRC of the IEND chunk type, as in every PNG.
        let mut crc = Crc::new();
        crc.update(b"IEND");
        assert_eq!(crc.finish(), 0xae42_6082);
    }

    #[test]
    fn text_chunk_is_written_as_draw_io_writes_it() {
        let xml = "<mxfile><diagram name=\"a b\">é</diagram></mxfile>";
        let png = write_png_diagram(&tiny_png(), xml, PngChunk::Text).unwrap();
        let at = png.windows(4).position(|w| w == b"tEXt").unwrap();
        let idat = png.windows(4).position(|w| w == b"IDAT").unwrap();
        assert!(at < idat);
        let len = u32::from_be_bytes(png[at - 4..at].try_into().unwrap()) as usize;
        let data = &png[at + 4..at + 4 + len];
        let expected = format!("mxfile\0{}", encode_uri_component(xml));
        assert_eq!(data, expected.as_bytes());
        assert!(data.is_ascii());
        assert_eq!(png_diagram(&png).unwrap().as_deref(), Some(xml));
        // The image itself still decodes.
        assert!(png.ends_with(&tiny_png()[tiny_png().len() - 12..]));
    }

    #[test]
    fn compressed_chunk_reads_back() {
        let xml = "<mxfile>a+b c</mxfile>";
        let png = write_png_diagram(&tiny_png(), xml, PngChunk::Compressed).unwrap();
        assert!(png.windows(4).any(|w| w == b"zTXt"));
        // encodeURIComponent escapes '+', so the '+' to space rule does not touch it.
        assert_eq!(png_diagram(&png).unwrap().as_deref(), Some(xml));
    }

    #[test]
    fn export_server_form_is_read() {
        // zTXt, keyword mxGraphModel, raw deflate (not zlib) of the encoded XML.
        let xml = "<mxGraphModel><root/></mxGraphModel>";
        let mut data = b"mxGraphModel\0\0".to_vec();
        let mut d = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        d.write_all(encode_uri_component(xml).as_bytes()).unwrap();
        data.extend(d.finish().unwrap());
        let png = insert_before_idat(&tiny_png(), b"zTXt", &data).unwrap();
        assert_eq!(png_diagram(&png).unwrap().as_deref(), Some(xml));
    }

    #[test]
    fn other_chunks_and_plain_pngs_have_no_diagram() {
        assert_eq!(png_diagram(&tiny_png()), Ok(None));
        let png = insert_before_idat(&tiny_png(), b"tEXt", b"Software\0x").unwrap();
        assert_eq!(png_diagram(&png), Ok(None));
        assert_eq!(png_diagram(b"not a png"), Ok(None));
        // After IDAT is not looked at.
        let mut late = tiny_png();
        let iend = late.len() - 12;
        let tail = late.split_off(iend);
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&11u32.to_be_bytes());
        chunk.extend_from_slice(b"tEXtmxfile\0<a/>");
        chunk.extend_from_slice(&[0; 4]);
        late.extend(chunk);
        late.extend(tail);
        assert_eq!(png_diagram(&late), Ok(None));
    }

    #[test]
    fn double_encoded_text_and_bad_escapes() {
        let once = encode_uri_component("<a/>");
        let twice = encode_uri_component(&once);
        let png = insert_before_idat(&tiny_png(), b"tEXt", format!("mxfile\0{twice}").as_bytes())
            .unwrap();
        assert_eq!(png_diagram(&png).unwrap().as_deref(), Some("<a/>"));
        let png = insert_before_idat(&tiny_png(), b"tEXt", b"mxfile\0%zz").unwrap();
        assert_eq!(png_diagram(&png), Err(EmbedError::BadEncoding));
    }

    #[test]
    fn dpi_chunk() {
        let png = write_png_dpi(&tiny_png(), 200.0).unwrap();
        let at = png.windows(4).position(|w| w == b"pHYs").unwrap();
        assert_eq!(&png[at + 4..at + 8], &7874u32.to_be_bytes());
        assert_eq!(png[at + 12], 1);
    }

    #[test]
    fn writing_needs_a_png_with_image_data() {
        assert_eq!(
            write_png_diagram(b"nope", "<a/>", PngChunk::Text),
            Err(EmbedError::NotPng)
        );
        let png = tiny_png();
        let no_idat: Vec<u8> = [&png[..33], &png[png.len() - 12..]].concat();
        assert_eq!(
            write_png_diagram(&no_idat, "<a/>", PngChunk::Text),
            Err(EmbedError::NoImageData)
        );
    }

    #[test]
    fn svg_content_forms() {
        assert_eq!(svg_content("<mxfile/>").as_deref(), Some("<mxfile/>"));
        assert_eq!(
            svg_content(&encode_uri_component("<mxfile/>")).as_deref(),
            Some("<mxfile/>")
        );
        let b64 = base64::engine::general_purpose::STANDARD.encode("%3Cmxfile%u00e9/%3E");
        assert_eq!(svg_content(&b64).as_deref(), Some("<mxfile\u{e9}/>"));
        assert_eq!(svg_content(""), None);
        assert_eq!(svg_content("%zz"), None);
    }
}
