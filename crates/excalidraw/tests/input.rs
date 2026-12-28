//! Reading the input (docs/specs/07-excalidraw.md, "Input"): the three forms found by
//! content, the envelope, and every unreadable case.

mod common;

use common::*;
use diagrove_excalidraw::{import, is_scene, Imported};

const SCENE: &str = r##"{"type":"excalidraw","version":2,"source":"test","elements":[{"id":"a","type":"rectangle","x":1,"y":2,"width":30,"height":40,"seed":7},{"id":"t","type":"text","x":5,"y":50,"width":60,"height":20,"text":"café 漢 😀"}],"appState":{"viewBackgroundColor":"#ffffff"},"files":{}}"##;

fn reference() -> Imported {
    import(SCENE.as_bytes()).unwrap()
}

#[track_caller]
fn unreadable(bytes: &[u8]) -> String {
    let message = import(bytes).expect_err("unreadable").0;
    assert!(!message.is_empty());
    assert!(!message.contains(['\n', '\r']), "{message:?}");
    message
}

#[test]
fn json_form() {
    let r = reference();
    assert_eq!(cells(&r).len(), 2);
    assert!(r.notes.is_empty());
    assert_eq!(cell(&r, "t").label, "caf\u{e9} \u{6f22} \u{1f600}");
    assert!(is_scene(SCENE.as_bytes()));
}

#[test]
fn png_form_compressed_and_not() {
    for compressed in [true, false] {
        let file = png(&envelope(SCENE.as_bytes(), compressed));
        assert_eq!(import(&file).unwrap(), reference());
        assert!(is_scene(&file));
    }
}

#[test]
fn png_with_the_scene_as_the_text_itself() {
    // An envelope without `encoded` is the scene. Its text is one character per
    // byte, so only the ASCII part of a scene survives this way.
    let scene = r##"{"type":"excalidraw","elements":[{"id":"a","type":"ellipse"}]}"##;
    let mut file = SIGNATURE.to_vec();
    file.extend(text_chunk(KEYWORD, scene.as_bytes()));
    let r = import(&file).unwrap();
    assert!(has_cell(&r, "a"));
}

#[test]
fn png_takes_the_first_chunk_with_the_keyword() {
    let other = r##"{"type":"excalidraw","elements":[]}"##;
    let mut file = SIGNATURE.to_vec();
    file.extend(chunk(b"IHDR", &[0; 13]));
    file.extend(text_chunk("Comment", b"not this one"));
    file.extend(chunk(b"zTXt", b"application/vnd.excalidraw+json\0nor this"));
    file.extend(text_chunk(
        KEYWORD,
        &latin1(&envelope(SCENE.as_bytes(), true)),
    ));
    file.extend(text_chunk(KEYWORD, other.as_bytes()));
    file.extend(chunk(b"IEND", &[]));
    assert_eq!(import(&file).unwrap(), reference());
}

#[test]
fn png_text_is_one_character_per_byte() {
    // The byte 0xE9 in the chunk is the character U+00E9, not broken UTF-8.
    let mut text =
        br##"{"type":"excalidraw","elements":[{"id":"t","type":"text","text":"caf"##.to_vec();
    text.push(0xe9);
    text.extend_from_slice(br##""}]}"##);
    let mut file = SIGNATURE.to_vec();
    file.extend(text_chunk(KEYWORD, &text));
    let r = import(&file).unwrap();
    assert_eq!(cell(&r, "t").label, "caf\u{e9}");
}

#[test]
fn png_without_the_chunk_or_broken() {
    let mut none = SIGNATURE.to_vec();
    none.extend(chunk(b"IHDR", &[0; 13]));
    none.extend(text_chunk("Comment", b"hello"));
    none.extend(chunk(b"IEND", &[]));
    unreadable(&none);
    assert!(!is_scene(&none));
    unreadable(&SIGNATURE);

    let whole = png(&envelope(SCENE.as_bytes(), true));
    // Cut anywhere before the end of the text chunk: unreadable.
    let text_end = whole.len() - 24;
    for cut in [9, 12, 20, 33, 34, 40, 60, text_end - 5, text_end - 1] {
        unreadable(&whole[..cut]);
    }
    // A wrong checksum on the text chunk, or on a chunk before it.
    let mut bad = whole.clone();
    bad[text_end - 1] ^= 0xff;
    unreadable(&bad);
    let mut bad = whole.clone();
    bad[8 + 8 + 13] ^= 0xff;
    unreadable(&bad);
    // A chunk length that points past the end of the file.
    let mut bad = whole.clone();
    bad[8] = 0x7f;
    unreadable(&bad);
    // The scene after the end chunk is not looked for.
    let mut late = SIGNATURE.to_vec();
    late.extend(chunk(b"IEND", &[]));
    late.extend(text_chunk(KEYWORD, SCENE.as_bytes()));
    unreadable(&late);
}

#[test]
fn svg_form_in_each_version() {
    let env = envelope(SCENE.as_bytes(), true);
    for version in [None, Some("1"), Some("2"), Some("3")] {
        let file = svg(&env, version);
        assert_eq!(import(file.as_bytes()).unwrap(), reference(), "{version:?}");
        assert!(is_scene(file.as_bytes()));
    }
    let plain = svg(&envelope(SCENE.as_bytes(), false), Some("2"));
    assert_eq!(import(plain.as_bytes()).unwrap(), reference());
}

#[test]
fn svg_with_the_scene_as_the_payload() {
    // Version 1 payloads are UTF-8, and an envelope without `encoded` is the scene.
    let file = svg(SCENE, None);
    assert_eq!(import(file.as_bytes()).unwrap(), reference());
}

#[test]
fn svg_takes_the_first_payload_and_trims_it() {
    use base64::Engine;
    let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let other = r##"{"type":"excalidraw","elements":[]}"##;
    let file = format!(
        "<svg><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start --> \n\t{}\r\n <!-- payload-end --><!-- payload-start -->{}<!-- payload-end --></svg>",
        b64(SCENE),
        b64(other)
    );
    assert_eq!(import(file.as_bytes()).unwrap(), reference());
    // ASCII white space inside the payload is ignored.
    let encoded = b64(SCENE);
    let (head, tail) = encoded.split_at(40);
    let spaced = format!(
        "<!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->\n{}\r\n \t{}\n<!-- payload-end -->",
        head, tail
    );
    assert_eq!(import(spaced.as_bytes()).unwrap(), reference());
    // Without padding the payload is still base64.
    let unpadded = format!(
        "<!-- payload-type:application/vnd.excalidraw+json --><!-- payload-start -->{}<!-- payload-end -->",
        b64(r##"{"elements":[] }"##).trim_end_matches('=')
    );
    assert!(import(unpadded.as_bytes()).is_ok());
}

#[test]
fn svg_broken() {
    let marker = "<!-- payload-type:application/vnd.excalidraw+json -->";
    for file in [
        format!("<svg>{marker}</svg>"),
        format!("<svg>{marker}<!-- payload-start -->e30=</svg>"),
        format!("<svg>{marker}<!-- payload-end -->e30=<!-- payload-start --></svg>"),
        format!("<svg>{marker}<!-- payload-start -->!!!!<!-- payload-end --></svg>"),
        format!("<svg>{marker}<!-- payload-start -->e30=e30=<!-- payload-end --></svg>"),
        format!("<svg>{marker}<!-- payload-start -->e3\u{a0}0=<!-- payload-end --></svg>"),
        // The marker alone makes it an SVG form, even around what would be a scene.
        format!("{{\"elements\":[],\"note\":\"{marker}\"}}"),
        format!("<svg>{marker}<!-- payload-start --><!-- payload-end --></svg>"),
        // Base64 of the bytes FF FE: not UTF-8 in version 1.
        format!("<svg>{marker}<!-- payload-start -->//4=<!-- payload-end --></svg>"),
        // Base64 of `{}`: JSON, but no scene.
        format!("<svg>{marker}<!-- payload-start -->e30=<!-- payload-end --></svg>"),
    ] {
        unreadable(file.as_bytes());
    }
    // An SVG without the marker is read as JSON, which it is not.
    unreadable(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    assert!(!is_scene(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
}

fn in_svg(envelope: &str) -> Vec<u8> {
    svg(envelope, None).into_bytes()
}

#[test]
fn envelope_rules() {
    let scene = r##"{"elements":[{"id":"a","type":"rectangle"}]}"##;
    let ok = |env: serde_json::Value| import(&in_svg(&env.to_string())).unwrap();
    let bad = |env: serde_json::Value| unreadable(&in_svg(&env.to_string()));
    use serde_json::json;

    // Not compressed: `compressed` false, missing, or anything but true.
    for compressed in [json!(false), json!(null), json!("true"), json!(1)] {
        let r = ok(json!({"encoding": "bstring", "compressed": compressed, "encoded": scene}));
        assert!(has_cell(&r, "a"));
    }
    let r = ok(json!({"encoding": "bstring", "encoded": scene}));
    assert!(has_cell(&r, "a"));

    // `encoded` needs the bstring encoding.
    bad(json!({"encoded": scene}));
    bad(json!({"encoding": "base64", "encoded": scene}));
    bad(json!({"encoding": 1, "encoded": scene}));
    // A character above U+00FF is not a byte.
    bad(json!({"encoding": "bstring", "encoded": format!("{scene}\u{100}")}));
    // Bytes that are not UTF-8.
    bad(json!({"encoding": "bstring", "encoded": "{\"elements\":[\"\u{ff}\"]}"}));
    // Marked compressed, but not a zlib stream.
    bad(json!({"encoding": "bstring", "compressed": true, "encoded": scene}));
    // `encoded` that is not a string: the envelope is the scene, and it is none.
    bad(json!({"encoding": "bstring", "encoded": 5}));
    // With an `elements` array it is one.
    let r = ok(json!({"encoded": 5, "elements": [{"id": "a", "type": "rectangle"}]}));
    assert!(has_cell(&r, "a"));
    // The content of the envelope is the scene, not another envelope.
    let inner = envelope(scene.as_bytes(), false);
    bad(json!({"encoding": "bstring", "encoded": inner}));
}

#[test]
fn zlib_streams() {
    let scene = r##"{"elements":[{"id":"a","type":"rectangle"}]}"##;
    let stream = zlib(scene.as_bytes());
    let env = |bytes: &[u8]| {
        let encoded: String = bytes.iter().map(|&b| b as char).collect();
        in_svg(
            &serde_json::json!({"encoding": "bstring", "compressed": true, "encoded": encoded})
                .to_string(),
        )
    };
    assert!(import(&env(&stream)).is_ok());
    // Bytes after the end of the stream are not read.
    let mut more = stream.clone();
    more.extend_from_slice(b"trailing");
    assert!(import(&env(&more)).is_ok());
    // Cut short anywhere, damaged, or empty.
    for cut in 0..stream.len() {
        unreadable(&env(&stream[..cut]));
    }
    let mut damaged = stream.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 0x55;
    unreadable(&env(&damaged));
    let mut damaged = stream.clone();
    damaged[0] = 0;
    unreadable(&env(&damaged));
    // Raw deflate without the zlib header is not a zlib stream.
    unreadable(&env(&stream[2..stream.len() - 4]));
}

#[test]
fn decompressed_content_has_a_limit() {
    // 256 MiB of spaces and a scene: at the limit it is read, one byte above not.
    let scene = br##"{"elements":[]}"##;
    let limit = 256 << 20;
    for (extra, readable) in [(0, true), (1, false)] {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let block = vec![b' '; 1 << 20];
        let mut left = limit + extra - scene.len();
        use std::io::Write;
        while left > 0 {
            let n = left.min(block.len());
            enc.write_all(&block[..n]).unwrap();
            left -= n;
        }
        enc.write_all(scene).unwrap();
        let stream = enc.finish().unwrap();
        let encoded: String = stream.iter().map(|&b| b as char).collect();
        let file = in_svg(
            &serde_json::json!({"encoding": "bstring", "compressed": true, "encoded": encoded})
                .to_string(),
        );
        assert_eq!(import(&file).is_ok(), readable, "{extra} above the limit");
    }
}

#[test]
fn what_a_scene_is() {
    for ok in [
        r##"{"elements":[]}"##,
        r##"{"type":"excalidraw","elements":[]}"##,
        r##"{"type":"excalidraw/clipboard","elements":[]}"##,
        r##"{"elements":[],"files":null,"appState":5,"other":{"a":[1]}}"##,
        "  \n{\"elements\" : [ ] }\r\n",
        r##"{"elements":{},"elements":[]}"##,
    ] {
        let r = import(ok.as_bytes()).unwrap_or_else(|e| panic!("{ok}: {e}"));
        assert_eq!(r.document.pages.len(), 1);
        assert_eq!(r.document.pages[0].name, "Page-1");
        assert_eq!(r.document.pages[0].elements().len(), 2);
        assert!(is_scene(ok.as_bytes()));
    }
    for bad in [
        "",
        "null",
        "[]",
        "5",
        "\"elements\"",
        "{}",
        r##"{"elements":{}}"##,
        r##"{"elements":null}"##,
        r##"{"elements":[]"##,
        r##"{"elements":[],}"##,
        r##"{"elements":[]} x"##,
        r##"{"type":"excalidrawlib","elements":[]}"##,
        r##"{"type":"Excalidraw","elements":[]}"##,
        r##"{"type":null,"elements":[]}"##,
        r##"{"type":5,"elements":[]}"##,
        r##"[{"elements":[]}]"##,
        // An envelope is only looked for inside a PNG or an SVG.
        r##"{"encoding":"bstring","encoded":"{\"elements\":[]}"}"##,
        "\u{feff}{\"elements\":[]}",
    ] {
        unreadable(bad.as_bytes());
        assert!(!is_scene(bad.as_bytes()), "{bad}");
    }
    // Not UTF-8.
    unreadable(b"{\"elements\":[\"\xff\"]}");
    assert!(!is_scene(b"{\"elements\":[\"\xff\"]}"));
    unreadable(&[0xff, 0xfe, 0x00]);
}

#[test]
fn nesting_has_a_limit() {
    // The scene is level 1, `elements` level 2: 126 more arrays reach level 128.
    let nested = |n: usize| format!(r##"{{"elements":[{}{}]}}"##, "[".repeat(n), "]".repeat(n));
    let r = import(nested(126).as_bytes()).unwrap();
    assert_eq!(r.notes, ["left out element 1: no id"]);
    let message = unreadable(nested(127).as_bytes());
    assert!(message.contains("128"), "{message}");
    unreadable(nested(100_000).as_bytes());
    // The same inside an envelope.
    let deep = envelope(nested(127).as_bytes(), true);
    unreadable(&png(&deep));
    let fine = envelope(nested(126).as_bytes(), true);
    assert!(import(&png(&fine)).is_ok());
}

#[test]
fn the_three_forms_give_the_same_result_with_notes() {
    let scene = r##"{"type":"excalidraw","elements":[
        {"id":"a","type":"rectangle","x":0.5,"y":0,"width":100,"height":50,"strokeColor":"blue","groupIds":["g"]},
        {"id":"b","type":"ellipse","x":200,"y":0,"width":50,"height":50,"arc":{},"groupIds":["g"]},
        {"id":"c","type":"arrow","points":[[0,0],[10,10]],"startBinding":{"elementId":"a"}},
        {"id":"d","type":"image","fileId":"f","width":10,"height":10},
        {"type":"line"},
        {"id":"z","type":"zzz"}
    ],"appState":{"viewBackgroundColor":"#abc"},
    "files":{"f":{"dataURL":"data:image/png;base64,AAAA"}}}"##;
    let json = import(scene.as_bytes()).unwrap();
    assert_eq!(json.notes.len(), 4);
    let env = envelope(scene.as_bytes(), true);
    assert_eq!(import(&png(&env)).unwrap(), json);
    assert_eq!(import(svg(&env, Some("2")).as_bytes()).unwrap(), json);
    assert_eq!(drawio(&import(&png(&env)).unwrap()), drawio(&json));
}
