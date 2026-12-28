//! Helpers shared by the tests of the Excalidraw import. Every scene in these tests
//! is written for this project.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::io::Write;

use base64::Engine;
use diagrove_excalidraw::Imported;
use diagrove_model::Element;

/// Imports a scene given as JSON text; the scene must be readable.
pub fn import(scene: &str) -> Imported {
    diagrove_excalidraw::import(scene.as_bytes()).unwrap_or_else(|e| panic!("{e}: {scene}"))
}

/// Imports a scene made of these elements (JSON, without the brackets).
pub fn elements(list: &str) -> Imported {
    import(&format!(r#"{{"type":"excalidraw","elements":[{list}]}}"#))
}

/// The cells after the root and the layer.
pub fn cells(imported: &Imported) -> &[Element] {
    &imported.document.pages[0].elements()[2..]
}

pub fn excalidraw_id(cell: &Element) -> Option<&str> {
    cell.metadata
        .iter()
        .find(|(k, _)| k == "excalidrawId")
        .map(|(_, v)| v.as_str())
}

/// The cell made from the element `id`.
pub fn cell<'a>(imported: &'a Imported, id: &str) -> &'a Element {
    cells(imported)
        .iter()
        .find(|c| excalidraw_id(c) == Some(id))
        .unwrap_or_else(|| panic!("no cell for {id}"))
}

pub fn has_cell(imported: &Imported, id: &str) -> bool {
    cells(imported).iter().any(|c| excalidraw_id(c) == Some(id))
}

/// The tokens and keys of a style string, without regard to order.
pub fn keys(style: &str) -> BTreeSet<String> {
    style
        .split(';')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn style_of(cell: &Element) -> BTreeSet<String> {
    keys(&cell.style.to_string())
}

/// Asserts that the cell's style holds exactly these tokens and keys.
#[track_caller]
pub fn assert_style(cell: &Element, want: &str) {
    let have = style_of(cell);
    let want = keys(want);
    assert_eq!(
        have,
        want,
        "extra: {:?}, missing: {:?}",
        have.difference(&want).collect::<Vec<_>>(),
        want.difference(&have).collect::<Vec<_>>()
    );
}

/// The file the command writes for this result.
pub fn drawio(imported: &Imported) -> String {
    diagrove_compat_drawio::export_with(
        &imported.document,
        &diagrove_compat_drawio::ExportOptions {
            pages: diagrove_compat_drawio::PageEncoding::Plain,
            ..Default::default()
        },
    )
}

pub fn zlib(bytes: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(bytes).unwrap();
    enc.finish().unwrap()
}

/// The envelope of a scene, as Excalidraw writes it: the bytes (compressed or not)
/// as a string with one character per byte.
pub fn envelope(scene: &[u8], compressed: bool) -> String {
    let bytes = if compressed {
        zlib(scene)
    } else {
        scene.to_vec()
    };
    let encoded: String = bytes.iter().map(|&b| b as char).collect();
    serde_json::json!({
        "version": "1",
        "encoding": "bstring",
        "compressed": compressed,
        "encoded": encoded,
    })
    .to_string()
}

/// Text whose characters are all below U+0100, as one byte each.
pub fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).expect("a character that is one byte"))
        .collect()
}

pub fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.sum().to_be_bytes());
    out
}

pub const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
pub const KEYWORD: &str = "application/vnd.excalidraw+json";

pub fn text_chunk(keyword: &str, text: &[u8]) -> Vec<u8> {
    let mut data = keyword.as_bytes().to_vec();
    data.push(0);
    data.extend_from_slice(text);
    chunk(b"tEXt", &data)
}

/// A PNG (header, the text chunk, one empty image data chunk, end) holding the
/// envelope text.
pub fn png(envelope: &str) -> Vec<u8> {
    let mut out = SIGNATURE.to_vec();
    out.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]));
    out.extend(text_chunk(KEYWORD, &latin1(envelope)));
    out.extend(chunk(b"IDAT", &[]));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// An SVG holding the envelope text. Version 1 (or none) carries it as UTF-8, any
/// other version as one byte per character.
pub fn svg(envelope: &str, version: Option<&str>) -> String {
    let bytes = match version {
        None | Some("1") => envelope.as_bytes().to_vec(),
        Some(_) => latin1(envelope),
    };
    let payload = base64::engine::general_purpose::STANDARD.encode(bytes);
    let version = version.map_or(String::new(), |v| format!("<!-- payload-version:{v} -->"));
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\">\n  <!-- svg-source:excalidraw -->\n  <metadata><!-- payload-type:application/vnd.excalidraw+json -->{version}<!-- payload-start -->\n{payload}\n<!-- payload-end --></metadata>\n  <rect width=\"10\" height=\"10\"/>\n</svg>\n"
    )
}
