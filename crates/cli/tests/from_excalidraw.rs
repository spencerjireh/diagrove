//! `diagrove from-excalidraw` (docs/specs/07-excalidraw.md, "Contract (M6, first
//! round): import", "Command"): exit codes, standard output and standard error. The
//! scenes here are written for this project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "diagrove-from-excalidraw-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Exit status, standard output and standard error.
fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

fn path(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// A frame with a labelled box and a group of two in it, an arrow between the box
/// and an ellipse, a standalone text, and four elements that give notes.
const SCENE: &str = r##"{
  "type": "excalidraw",
  "version": 2,
  "source": "diagrove-test",
  "elements": [
    {"id": "frame", "type": "frame", "x": 0, "y": 0, "width": 600, "height": 400, "name": "Flow"},
    {"id": "box", "type": "rectangle", "x": 40, "y": 40, "width": 160, "height": 80, "seed": 1234,
     "backgroundColor": "#ffec99", "fillStyle": "hachure", "roundness": {"type": 3}, "frameId": "frame"},
    {"id": "box-text", "type": "text", "x": 60, "y": 70, "width": 120, "height": 25, "containerId": "box",
     "text": "Start & go", "originalText": "Start & go", "fontFamily": 5},
    {"id": "round", "type": "ellipse", "x": 360, "y": 40, "width": 120, "height": 80, "seed": 77,
     "arc": {"start": 0, "end": 1}},
    {"id": "arrow", "type": "arrow", "x": 200, "y": 80, "points": [[0, 0], [80, 20], [160, 0]],
     "startBinding": {"elementId": "box"}, "endBinding": {"elementId": "round"}, "endArrowhead": "triangle"},
    {"id": "g1", "type": "diamond", "x": 40, "y": 200, "width": 80, "height": 80, "groupIds": ["g"], "frameId": "frame"},
    {"id": "g2", "type": "diamond", "x": 160, "y": 200, "width": 80, "height": 80, "groupIds": ["g"], "frameId": "frame"},
    {"id": "note", "type": "text", "x": 300, "y": 300, "width": 100, "height": 25, "text": "café <b>"},
    {"id": "picture", "type": "image", "x": 0, "y": 500, "width": 10, "height": 10, "fileId": "missing"},
    {"id": "old", "type": "rectangle", "isDeleted": true},
    {"id": "box", "type": "ellipse"},
    {"id": "what", "type": "hologram"},
    "stray"
  ],
  "appState": {"viewBackgroundColor": "#ffffff"},
  "files": {}
}"##;

const NOTES: &str = "approximated round: ellipse arc drawn as a whole ellipse\n\
                     left out picture: image data missing\n\
                     left out box: duplicate id\n\
                     left out what: unknown element type hologram\n\
                     left out element 13: no id\n";

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out
}

/// A zlib stream of stored (uncompressed) blocks.
fn zlib_stored(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut blocks = bytes.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        out.push(u8::from(blocks.peek().is_none()));
        let len = block.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// The envelope Excalidraw embeds: the compressed scene, one character per byte,
/// in JSON. The text has only characters below U+0100.
fn envelope(scene: &str) -> String {
    let mut encoded = String::new();
    for b in zlib_stored(scene.as_bytes()) {
        match b {
            b'"' => encoded.push_str("\\\""),
            b'\\' => encoded.push_str("\\\\"),
            0x00..=0x1f => encoded.push_str(&format!("\\u{b:04x}")),
            _ => encoded.push(b as char),
        }
    }
    format!(r#"{{"version":"1","encoding":"bstring","compressed":true,"encoded":"{encoded}"}}"#)
}

fn png(scene: &str) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    out.extend(chunk(b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 0, 0, 0, 0]));
    let mut text = b"application/vnd.excalidraw+json\0".to_vec();
    text.extend(envelope(scene).chars().map(|c| c as u8));
    out.extend(chunk(b"tEXt", &text));
    out.extend(chunk(b"IEND", &[]));
    out
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in bytes.chunks(3) {
        let n = group.iter().fold(0u32, |n, &b| (n << 8) | u32::from(b)) << (8 * (3 - group.len()));
        for i in 0..4 {
            if i <= group.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn svg(scene: &str) -> String {
    let bytes: Vec<u8> = envelope(scene).chars().map(|c| c as u8).collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\">\n<!-- svg-source:excalidraw -->\n<metadata><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 --><!-- payload-start -->{}<!-- payload-end --></metadata>\n</svg>\n",
        base64(&bytes)
    )
}

#[test]
fn writes_the_file_to_standard_output_and_the_notes_to_standard_error() {
    let d = dir("stdout");
    let input = d.join("scene.excalidraw");
    fs::write(&input, SCENE).unwrap();
    let (code, out, err) = run(&["from-excalidraw", path(&input)]);
    assert_eq!(code, Some(0));
    assert_eq!(err, NOTES);
    // One page, written inline.
    assert!(out.starts_with("<mxfile>"), "{out}");
    assert_eq!(out.matches("<diagram ").count(), 1);
    assert!(out.contains(r##"<diagram id="excalidraw" name="Page-1"><mxGraphModel background="#ffffff"><root><mxCell id="0"/><mxCell id="1" parent="0"/>"##), "{out}");
    // The frame first, then what lies in it, then the rest in scene order.
    let order: Vec<&str> = out
        .match_indices("excalidrawId=\"")
        .map(|(i, m)| {
            let rest = &out[i + m.len()..];
            &rest[..rest.find('"').unwrap()]
        })
        .collect();
    assert_eq!(
        order,
        ["frame", "box", "g1", "g2", "round", "arrow", "note"]
    );
    assert!(out.contains(
        r#"<object label="Start &amp;amp; go" excalidrawId="box" excalidrawSeed="1234" id="x2"><mxCell style=""#
    ), "{out}");
    assert!(out.contains(r#"<mxCell id="x3" style="group" vertex="1" connectable="0" parent="x1"><mxGeometry x="40" y="200" width="200" height="80" as="geometry"/></mxCell>"#), "{out}");
    assert!(
        out.contains(r#"edge="1" parent="1" source="x2" target="x6">"#),
        "{out}"
    );
    assert!(
        out.contains(r#"label="café &amp;lt;b&amp;gt;" excalidrawId="note""#),
        "{out}"
    );
    assert!(!out.contains("box-text") && !out.contains("picture") && !out.contains("hologram"));
}

#[test]
fn writes_to_a_file_with_o_and_leaves_standard_output_empty() {
    let d = dir("file");
    let input = d.join("scene.excalidraw");
    fs::write(&input, SCENE).unwrap();
    let (_, to_stdout, _) = run(&["from-excalidraw", path(&input)]);
    for flag in ["-o", "--output"] {
        let output = d.join("out.drawio");
        let (code, out, err) = run(&["from-excalidraw", path(&input), flag, path(&output)]);
        assert_eq!(code, Some(0));
        assert_eq!(out, "");
        assert_eq!(err, NOTES);
        assert_eq!(fs::read_to_string(&output).unwrap(), to_stdout);
    }
}

#[test]
fn a_scene_without_notes_writes_nothing_to_standard_error() {
    let d = dir("quiet");
    let input = d.join("scene.excalidraw");
    fs::write(
        &input,
        r#"{"type":"excalidraw","elements":[{"id":"a","type":"rectangle","width":10,"height":10}]}"#,
    )
    .unwrap();
    let (code, out, err) = run(&["from-excalidraw", path(&input)]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(out.contains("excalidrawId=\"a\""));
    // An empty scene is a file with an empty page.
    fs::write(&input, r#"{"elements":[]}"#).unwrap();
    let (code, out, err) = run(&["from-excalidraw", path(&input)]);
    assert_eq!((code, err.as_str()), (Some(0), ""));
    assert!(
        out.contains(r#"<root><mxCell id="0"/><mxCell id="1" parent="0"/></root>"#),
        "{out}"
    );
}

#[test]
fn the_three_forms_give_the_same_bytes_whatever_the_file_name() {
    let d = dir("forms");
    let json = d.join("scene.excalidraw");
    fs::write(&json, SCENE).unwrap();
    let (code, want, notes) = run(&["from-excalidraw", path(&json)]);
    assert_eq!(code, Some(0));
    // The form is found from the content: the names say nothing true.
    let as_png = d.join("picture.txt");
    fs::write(&as_png, png(SCENE)).unwrap();
    let as_svg = d.join("drawing.excalidraw.png");
    fs::write(&as_svg, svg(SCENE)).unwrap();
    for file in [&as_png, &as_svg] {
        let (code, out, err) = run(&["from-excalidraw", path(file)]);
        assert_eq!(code, Some(0), "{err}");
        assert_eq!(out, want);
        assert_eq!(err, notes);
    }
    // And the same bytes again on a second run.
    let (_, again, _) = run(&["from-excalidraw", path(&json)]);
    assert_eq!(again, want);
}

#[test]
fn unreadable_input_exits_1_with_one_line_and_no_output() {
    let d = dir("unreadable");
    let deep = format!(r#"{{"elements":[{}{}]}}"#, "[".repeat(200), "]".repeat(200));
    let mut cut_png = png(SCENE);
    cut_png.truncate(80);
    let mut no_chunk = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    no_chunk.extend(chunk(b"IEND", &[]));
    let bad_base64 = "<svg><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->***<!-- payload-end --></svg>";
    let bad_zlib = r#"<svg><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->eyJlbmNvZGluZyI6ImJzdHJpbmciLCJjb21wcmVzc2VkIjp0cnVlLCJlbmNvZGVkIjoibm90IHpsaWIifQ==<!-- payload-end --></svg>"#;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", Vec::new()),
        ("not-json", b"hello".to_vec()),
        ("cut-json", SCENE.as_bytes()[..SCENE.len() / 2].to_vec()),
        ("not-utf8", vec![b'{', 0xff, b'}']),
        ("array", b"[]".to_vec()),
        ("no-elements", b"{\"type\":\"excalidraw\"}".to_vec()),
        ("elements-object", b"{\"elements\":{}}".to_vec()),
        (
            "library",
            b"{\"type\":\"excalidrawlib\",\"elements\":[]}".to_vec(),
        ),
        ("deep", deep.into_bytes()),
        ("cut-png", cut_png),
        ("png-without-scene", no_chunk),
        ("bad-base64", bad_base64.as_bytes().to_vec()),
        ("bad-zlib", bad_zlib.as_bytes().to_vec()),
        (
            "drawio",
            b"<mxfile><diagram><mxGraphModel/></diagram></mxfile>".to_vec(),
        ),
    ];
    for (name, bytes) in cases {
        let input = d.join(name);
        fs::write(&input, bytes).unwrap();
        let (code, out, err) = run(&["from-excalidraw", path(&input)]);
        assert_eq!(code, Some(1), "{name}");
        assert_eq!(out, "", "{name}");
        assert_eq!(err.lines().count(), 1, "{name}: {err:?}");
        assert!(err.ends_with('\n') && err.len() > 1, "{name}: {err:?}");

        let output = d.join(format!("{name}.drawio"));
        let (code, out, err) = run(&["from-excalidraw", path(&input), "-o", path(&output)]);
        assert_eq!(code, Some(1), "{name}");
        assert_eq!(out, "", "{name}");
        assert_eq!(err.lines().count(), 1, "{name}: {err:?}");
        assert!(!output.exists(), "{name}: an output file was written");
    }
}

#[test]
fn a_file_that_is_not_there_exits_1_with_one_line() {
    let d = dir("missing");
    let output = d.join("out.drawio");
    let (code, out, err) = run(&[
        "from-excalidraw",
        path(&d.join("nothing.excalidraw")),
        "-o",
        path(&output),
    ]);
    assert_eq!(code, Some(1));
    assert_eq!(out, "");
    assert_eq!(err.lines().count(), 1, "{err:?}");
    assert!(!output.exists());
    // A directory is not a file either.
    let (code, out, err) = run(&["from-excalidraw", path(&d)]);
    assert_eq!((code, out.as_str()), (Some(1), ""));
    assert_eq!(err.lines().count(), 1, "{err:?}");
}

#[test]
fn info_and_convert_accept_the_output() {
    let d = dir("readback");
    let input = d.join("scene.excalidraw");
    fs::write(&input, SCENE).unwrap();
    let output = d.join("out.drawio");
    let (code, _, _) = run(&["from-excalidraw", path(&input), "-o", path(&output)]);
    assert_eq!(code, Some(0));

    let (code, out, err) = run(&["info", path(&output)]);
    assert_eq!(code, Some(0), "{err}");
    // The root, the layer, seven cells from elements and one group cell.
    assert!(out.contains("page 1: \"Page-1\""), "{out}");
    assert!(out.contains("10 cells, 1 layers"), "{out}");
    assert!(!out.contains("warning"), "{out}");

    let converted = d.join("converted.drawio");
    let (code, _, err) = run(&["convert", path(&output), "-o", path(&converted)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        fs::read_to_string(&converted).unwrap(),
        fs::read_to_string(&output).unwrap()
    );
    // Compressed pages and back again give the same cells.
    let packed = d.join("packed.drawio");
    let (code, _, err) = run(&[
        "convert",
        path(&output),
        "-o",
        path(&packed),
        "--pages",
        "compressed",
    ]);
    assert_eq!(code, Some(0), "{err}");
    let (code, packed_info, _) = run(&["info", path(&packed)]);
    assert_eq!(code, Some(0));
    assert_eq!(packed_info, out);
}

#[test]
fn odd_ids_and_text_still_read_back() {
    let d = dir("odd");
    let input = d.join("scene.excalidraw");
    fs::write(
        &input,
        r#"{"elements":[
            {"id":"a\u0001\"<&>'\n\tb","type":"rectangle","link":"https://example.com/?q=\"<&>\u0002"},
            {"id":"t","type":"text","text":"x\u0000y￿ \"q\" <i> &amp; 'z'\r\nline"},
            {"id":"","type":"ellipse"},
            {"id":"dup\nline","type":"nothing\nat all"}
        ]}"#,
    )
    .unwrap();
    let output = d.join("out.drawio");
    let (code, _, err) = run(&["from-excalidraw", path(&input), "-o", path(&output)]);
    assert_eq!(code, Some(0));
    assert_eq!(
        err,
        "left out dup?line: unknown element type nothing?at all\n"
    );
    let (code, out, err) = run(&["info", path(&output)]);
    assert_eq!(code, Some(0), "{err}");
    assert!(out.contains("5 cells"), "{out}");
    let converted = d.join("converted.drawio");
    let (code, _, err) = run(&["convert", path(&output), "-o", path(&converted)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        fs::read_to_string(&converted).unwrap(),
        fs::read_to_string(&output).unwrap()
    );
}
