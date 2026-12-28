//! The cases of each area: the hand-written ones of the corpus, the fixed ones written
//! here, and the scenes generated from seeds.

use crate::forms::{self, MIME};
use crate::gen::{self, Profile, Rng};
use crate::hand;
use crate::judge::{Area, Case, Check, Input, Mode};
use crate::model::{self, Converted, Ctx};
use serde_json::{json, Value};
use std::path::Path;

fn bytes_of(scene: &Value) -> Vec<u8> {
    serde_json::to_vec(scene).unwrap_or_default()
}

/// What the judge's model gives for a scene.
pub fn expected(scene: &Value) -> Option<Converted> {
    model::convert(scene, &Ctx::expecting()).ok()
}

fn scene_case(a: &'static Area, name: String, scene: &Value, mode: Mode) -> Case {
    Case {
        area: a,
        name,
        file: "scene.excalidraw".to_owned(),
        input: Input::Bytes(bytes_of(scene)),
        check: match expected(scene) {
            Some(want) => Check::Expect { want, mode },
            None => Check::Unreadable { with_o: true },
        },
    }
}

fn unreadable(a: &'static Area, name: &str, file: &str, bytes: Vec<u8>) -> Case {
    Case {
        area: a,
        name: name.to_owned(),
        file: file.to_owned(),
        input: Input::Bytes(bytes),
        check: Check::Unreadable { with_o: true },
    }
}

fn generated(out: &mut Vec<Case>, a: &'static Area, profile: Profile, count: usize) {
    for seed in 0..count as u64 {
        let scene = gen::scene(seed, profile);
        out.push(scene_case(a, format!("gen-{seed:04}"), &scene, Mode::File));
    }
}

fn command(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    let empty = json!({"type": "excalidraw", "version": 2, "elements": []});
    for (name, mode) in [
        ("empty-file", Mode::File),
        ("empty-stdout", Mode::Stdout),
        ("empty-both", Mode::Both),
        ("empty-twice", Mode::Twice),
    ] {
        out.push(scene_case(a, name.to_owned(), &empty, mode));
    }
    // Notes do not change the exit status.
    let noted = json!({"elements": [
        {"id": "a", "type": "hexagon"},
        {"id": "b", "type": "ellipse", "width": 10, "height": 10, "arc": {"start": 0, "end": 1}},
        {"id": "c", "type": "rectangle", "width": 10, "height": 10},
        7
    ]});
    for (name, mode) in [
        ("notes-exit-0-file", Mode::File),
        ("notes-exit-0-stdout", Mode::Stdout),
        ("notes-exit-0-both", Mode::Both),
        ("notes-exit-0-twice", Mode::Twice),
    ] {
        out.push(scene_case(a, name.to_owned(), &noted, mode));
    }
    for seed in 0..n as u64 {
        let scene = gen::scene(
            500 + seed,
            if seed % 2 == 0 {
                Profile::Mixed
            } else {
                Profile::Notes
            },
        );
        let mode = [Mode::Both, Mode::Twice, Mode::Stdout, Mode::File][(seed % 4) as usize];
        out.push(scene_case(
            a,
            format!("gen-{seed:04}-{mode:?}").to_lowercase(),
            &scene,
            mode,
        ));
    }
    let bad: [(&str, &[u8]); 5] = [
        ("not-json", b"{\"elements\": ["),
        ("no-elements", b"{}"),
        ("empty", b""),
        ("words", b"this is not a scene\n"),
        ("binary", &[0xff, 0xfe, 0x00, 0x01, 0x80]),
    ];
    for (name, bytes) in bad {
        for with_o in [true, false] {
            out.push(Case {
                area: a,
                name: format!("fails-{name}-{}", if with_o { "with-o" } else { "stdout" }),
                file: "scene.excalidraw".to_owned(),
                input: Input::Bytes(bytes.to_vec()),
                check: Check::Unreadable { with_o },
            });
        }
    }
    for with_o in [true, false] {
        out.push(Case {
            area: a,
            name: format!(
                "fails-missing-input-{}",
                if with_o { "with-o" } else { "stdout" }
            ),
            file: "not-there.excalidraw".to_owned(),
            input: Input::Missing,
            check: Check::Unreadable { with_o },
        });
    }
}

/// Three scenes every form is tried with: plain, with text beyond ASCII and Latin-1,
/// and with notes, an image and a group.
fn form_scenes() -> Vec<Value> {
    vec![
        json!({"type": "excalidraw", "version": 2, "source": "judge", "elements": [
            {"id": "r", "type": "rectangle", "x": 10, "y": 20, "width": 120, "height": 60, "seed": 11},
            {"id": "t", "type": "text", "x": 20, "y": 30, "width": 80, "height": 25, "text": "plain", "containerId": "r"},
            {"id": "a", "type": "arrow", "x": 130, "y": 50, "points": [[0, 0], [60, 0]], "startBinding": {"elementId": "r"}}
        ], "appState": {"viewBackgroundColor": "#ffffff"}, "files": {}}),
        json!({"type": "excalidraw", "elements": [
            {"id": "caf\u{e9}", "type": "ellipse", "x": 0, "y": 0, "width": 50, "height": 40, "link": "https://example.org/\u{e9}"},
            {"id": "t1", "type": "text", "x": 5, "y": 60, "width": 200, "height": 25, "text": "na\u{ef}ve \u{6f22}\u{5b57} \u{1d11e} \u{ff} \u{100} end"},
            {"id": "t2", "type": "text", "x": 5, "y": 90, "width": 200, "height": 25, "text": "\u{80}\u{9f}\u{a0}\u{fe}"}
        ]}),
        json!({"elements": [
            {"id": "f", "type": "frame", "x": -100, "y": -100, "width": 400, "height": 300, "name": "F"},
            {"id": "i", "type": "image", "x": 0, "y": 0, "width": 16, "height": 16, "fileId": "p", "frameId": "f", "crop": {"x": 0}},
            {"id": "j", "type": "image", "x": 20, "y": 0, "width": 16, "height": 16, "fileId": "missing"},
            {"id": "g1", "type": "diamond", "x": 40, "y": 40, "width": 30, "height": 30, "groupIds": ["g"], "backgroundColor": "blue"},
            {"id": "g2", "type": "line", "x": 80, "y": 40, "points": [[0, 0], [10, 10], [20, 0]], "groupIds": ["g"], "backgroundColor": "#ffc9c9"},
            {"id": "u", "type": "cloud"},
            "stray"
        ], "files": {"p": {"mimeType": "image/png", "dataURL": gen::GOOD_URLS[0]}}}),
    ]
}

fn same_as(a: &'static Area, name: String, file: &str, bytes: Vec<u8>, scene: &Value) -> Case {
    Case {
        area: a,
        name,
        file: file.to_owned(),
        input: Input::Bytes(bytes),
        check: match expected(scene) {
            Some(want) => Check::SameAs {
                plain: bytes_of(scene),
                want,
            },
            None => Check::Unreadable { with_o: true },
        },
    }
}

/// A scene whose JSON is `size` bytes long once decompressed, in a compressed envelope
/// inside an SVG.
fn padded_svg(size: usize) -> Vec<u8> {
    use std::io::Write as _;
    let head = b"{\"elements\":[],\"pad\":\"";
    let tail = b"\"}";
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = e.write_all(head);
    let block = vec![b'a'; 1 << 20];
    let mut left = size.saturating_sub(head.len() + tail.len());
    while left > 0 {
        let n = left.min(block.len());
        let _ = e.write_all(&block[..n]);
        left -= n;
    }
    let _ = e.write_all(tail);
    let packed = e.finish().unwrap_or_default();
    let envelope = json!({"version": "1", "encoding": "bstring", "compressed": true, "encoded": forms::byte_string(&packed)}).to_string();
    forms::svg(&forms::base64(&forms::latin1(&envelope)), Some("2")).into_bytes()
}

/// JSON nested `depth` levels deep in all: a scene with one element whose `customData`
/// holds the rest of the levels.
pub fn nested(depth: usize) -> Vec<u8> {
    // scene object 1, elements array 2, element object 3, then arrays.
    let inner = depth.saturating_sub(3);
    format!(
        "{{\"elements\":[{{\"id\":\"a\",\"type\":\"rectangle\",\"width\":10,\"height\":10,\"customData\":{}1{}}}]}}",
        "[".repeat(inner),
        "]".repeat(inner)
    )
    .into_bytes()
}

fn forms_area(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    let fixed = form_scenes();
    let generated: Vec<Value> = (0..n as u64)
        .map(|s| gen::scene(700 + s, Profile::Mixed))
        .collect();
    for (i, scene) in fixed.iter().chain(&generated).enumerate() {
        let name = if i < fixed.len() {
            format!("fixed-{i}")
        } else {
            format!("gen-{:04}", i - fixed.len())
        };
        let plain = bytes_of(scene);
        out.push(scene_case(a, format!("{name}-json"), scene, Mode::File));
        out.push(same_as(
            a,
            format!("{name}-svg"),
            "scene.excalidraw.svg",
            forms::svg_v2(&plain).into_bytes(),
            scene,
        ));
        out.push(same_as(
            a,
            format!("{name}-png"),
            "scene.excalidraw.png",
            forms::png(&plain),
            scene,
        ));
        if i >= fixed.len() + 6 {
            continue;
        }
        // The other envelopes and versions.
        let open = forms::envelope(&plain, false);
        let packed = forms::envelope(&plain, true);
        let ascii_scene = forms::ascii_json(&String::from_utf8_lossy(&plain));
        let more: Vec<(&str, &str, Vec<u8>)> = vec![
            ("svg-v2-uncompressed", "s.svg", forms::svg(&forms::base64(&forms::latin1(&open)), Some("2")).into_bytes()),
            ("svg-v1-envelope", "s.svg", forms::svg(&forms::base64(packed.as_bytes()), Some("1")).into_bytes()),
            ("svg-v1-legacy", "s.svg", forms::svg(&forms::base64(&plain), Some("1")).into_bytes()),
            ("svg-no-version", "s.svg", forms::svg(&forms::base64(&plain), None).into_bytes()),
            ("svg-no-version-envelope", "s.svg", forms::svg(&forms::base64(open.as_bytes()), None).into_bytes()),
            ("svg-v3", "s.svg", forms::svg(&forms::base64(&forms::latin1(&packed)), Some("3")).into_bytes()),
            ("svg-v2-legacy-ascii", "s.svg", forms::svg(&forms::base64(ascii_scene.as_bytes()), Some("2")).into_bytes()),
            ("svg-white-space", "s.svg", forms::svg(&format!("\n   {}\t\r\n ", forms::base64(&forms::latin1(&packed))), Some("2")).into_bytes()),
            ("svg-two-payloads", "s.svg", {
                let mut text = forms::svg_v2(&plain);
                text.push_str("<!-- payload-start -->");
                text.push_str(&forms::base64(b"{\"elements\":[{\"id\":\"other\",\"type\":\"ellipse\"}]}"));
                text.push_str("<!-- payload-end -->\n");
                text.into_bytes()
            }),
            ("svg-bare", "s.svg", format!("<!-- payload-type:{MIME} --><!-- payload-version:2 --><!-- payload-start -->{}<!-- payload-end -->", forms::base64(&forms::latin1(&packed))).into_bytes()),
            ("png-uncompressed", "s.png", forms::png_with_after(&[forms::text_chunk(MIME, &forms::latin1(&open))])),
            ("png-escaped-envelope", "s.png", forms::png_with_after(&[forms::text_chunk(MIME, forms::ascii_json(&packed).as_bytes())])),
            ("png-legacy", "s.png", forms::png_with_after(&[forms::text_chunk(MIME, ascii_scene.as_bytes())])),
            ("png-chunk-before-pixels", "s.png", forms::png_with(&[forms::text_chunk(MIME, &forms::latin1(&packed))])),
            ("png-other-text-first", "s.png", forms::png_with(&[
                forms::text_chunk("Software", b"judge"),
                forms::text_chunk("Comment", b"{\"elements\":[]}"),
                forms::text_chunk(MIME, &forms::latin1(&packed)),
            ])),
            ("png-two-scenes", "s.png", forms::png_with_after(&[
                forms::text_chunk(MIME, &forms::latin1(&packed)),
                forms::text_chunk(MIME, b"{\"elements\":[{\"id\":\"other\",\"type\":\"ellipse\"}]}"),
            ])),
            ("png-named-excalidraw", "picture.excalidraw", forms::png(&plain)),
            ("png-named-svg", "picture.svg", forms::png(&plain)),
            ("svg-named-png", "drawing.png", forms::svg_v2(&plain).into_bytes()),
            ("svg-named-json", "drawing.json", forms::svg_v2(&plain).into_bytes()),
            ("json-named-png", "scene.png", plain.clone()),
            ("json-named-svg", "scene.svg", plain.clone()),
            ("json-no-extension", "scene", plain.clone()),
            ("json-white-space", "scene.excalidraw", {
                let mut b = b" \n\t".to_vec();
                b.extend_from_slice(&plain);
                b.extend_from_slice(b"\r\n\n ");
                b
            }),
            ("json-escaped", "scene.excalidraw", ascii_scene.clone().into_bytes()),
        ];
        for (kind, file, bytes) in more {
            out.push(same_as(a, format!("{name}-{kind}"), file, bytes, scene));
        }
    }

    // Scene members.
    let rect = json!({"id": "a", "type": "rectangle", "width": 10, "height": 10});
    for (name, scene) in [
        (
            "type-excalidraw",
            json!({"type": "excalidraw", "elements": [rect]}),
        ),
        (
            "type-clipboard",
            json!({"type": "excalidraw/clipboard", "elements": [rect]}),
        ),
        ("type-absent", json!({"elements": [rect]})),
        (
            "other-members-ignored",
            json!({"elements": [rect], "version": "x", "source": 5, "libraryItems": [1], "appState": {"viewBackgroundColor": "#fff", "zoom": {"value": 2}}, "files": {}}),
        ),
        (
            "files-not-an-object",
            json!({"elements": [rect], "files": [1, 2]}),
        ),
        (
            "app-state-not-an-object",
            json!({"elements": [rect], "appState": "none"}),
        ),
    ] {
        out.push(scene_case(a, name.to_owned(), &scene, Mode::File));
    }
    // Readable inputs whose bytes are written here, with the scene they stand for.
    let one = json!({"elements": [rect]});
    let sound = forms::png(&bytes_of(&one));
    let scene_chunk_end = {
        // signature, IHDR, IDAT, then the scene chunk: length, type, data, CRC.
        let at = 8 + 25 + forms::chunk(b"IDAT", &forms::zlib(&[0, 0xee])).len();
        let len =
            u32::from_be_bytes([sound[at], sound[at + 1], sound[at + 2], sound[at + 3]]) as usize;
        at + 12 + len
    };
    let mut bad_end = sound.clone();
    let n = bad_end.len();
    bad_end[n - 1] ^= 0xff;
    let mut junk_after = sound[..scene_chunk_end].to_vec();
    junk_after.extend_from_slice(&[0, 0, 0xff, 0xff, b'j', b'u', b'n', b'k', 1, 2, 3]);
    let mut headless = forms::PNG_SIGNATURE.to_vec();
    headless.extend_from_slice(
        &sound[scene_chunk_end
            - (scene_chunk_end - (8 + 25 + forms::chunk(b"IDAT", &forms::zlib(&[0, 0xee])).len()))
            ..scene_chunk_end],
    );
    let payload = forms::base64(&forms::latin1(&forms::envelope(&bytes_of(&one), true)));
    let folded: String = payload
        .as_bytes()
        .chunks(20)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("\r\n \t");
    // A payload whose length leaves padding to strip: the scene padded with spaces.
    let unpadded = |extra: usize| {
        let mut b = bytes_of(&one);
        b.extend(std::iter::repeat_n(b' ', extra));
        forms::base64(&b).trim_end_matches('=').to_owned()
    };
    let surrogates = json!({"elements": [
        {"id": "a\u{fffd}", "type": "text", "text": "\u{fffd} x \u{fffd} y \u{1d11e} \u{fffd} z \\ud800 \u{fffd}\u{fffd}"}
    ]});
    let readable: Vec<(&str, &str, Vec<u8>, &Value)> = vec![
        ("depth-120", "s.excalidraw", nested(120), &one),
        ("depth-128", "s.excalidraw", nested(128), &one),
        ("png-wrong-crc-after-scene", "s.png", bad_end, &one),
        ("png-ends-after-scene", "s.png", sound[..scene_chunk_end].to_vec(), &one),
        ("png-junk-after-scene", "s.png", junk_after, &one),
        ("png-without-header", "s.png", headless, &one),
        ("svg-base64-white-space-inside", "s.svg", forms::svg(&folded, Some("2")).into_bytes(), &one),
        ("svg-base64-no-padding-1", "s.svg", forms::svg(&unpadded(0), Some("1")).into_bytes(), &one),
        ("svg-base64-no-padding-2", "s.svg", forms::svg(&unpadded(1), Some("1")).into_bytes(), &one),
        ("svg-base64-no-padding-3", "s.svg", forms::svg(&unpadded(2), Some("1")).into_bytes(), &one),
        ("lone-surrogates", "s.excalidraw", b"{\"elements\":[{\"id\":\"a\\udc00\",\"type\":\"text\",\"text\":\"\\ud800 x \\udfff y \\ud834\\udd1e \\ud834 z \\\\ud800 \\ud800\\ud800\"}]}".to_vec(), &surrogates),
    ];
    for (name, file, bytes, scene) in readable {
        out.push(Case {
            area: a,
            name: name.to_owned(),
            file: file.to_owned(),
            input: Input::Bytes(bytes),
            check: Check::Expect {
                want: expected(scene).unwrap_or_default(),
                mode: Mode::File,
            },
        });
    }

    // Unreadable.
    let ok = b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\"}]}";
    let envelope = |v: Value| v.to_string();
    let in_svg =
        |env: &str| forms::svg(&forms::base64(&forms::latin1(env)), Some("2")).into_bytes();
    let in_png = |env: &str| forms::png_with_after(&[forms::text_chunk(MIME, &forms::latin1(env))]);
    let packed = forms::zlib(ok);
    let cut_checksum = packed[..packed.len() - 4].to_vec();
    let cut_half = packed[..packed.len() / 2].to_vec();
    let mut wrong_checksum = packed.clone();
    let last = wrong_checksum.len() - 1;
    wrong_checksum[last] ^= 0x55;
    let zenv = |body: &[u8]| {
        envelope(
            json!({"version": "1", "encoding": "bstring", "compressed": true, "encoded": forms::byte_string(body)}),
        )
    };
    let mut cut_png = forms::png(ok);
    cut_png.truncate(8 + 25 + 6);
    let mut long_chunk = forms::PNG_SIGNATURE.to_vec();
    long_chunk.extend_from_slice(&[0, 0, 0x40, 0, b'I', b'H', b'D', b'R', 0, 0, 0, 1]);
    let bad: Vec<(&str, &str, Vec<u8>)> = vec![
        ("empty-file", "s.excalidraw", Vec::new()),
        ("white-space-only", "s.excalidraw", b" \n ".to_vec()),
        ("top-array", "s.excalidraw", b"[{\"id\":\"a\",\"type\":\"rectangle\"}]".to_vec()),
        ("top-string", "s.excalidraw", b"\"elements\"".to_vec()),
        ("top-number", "s.excalidraw", b"7".to_vec()),
        ("top-null", "s.excalidraw", b"null".to_vec()),
        ("no-elements", "s.excalidraw", b"{\"type\":\"excalidraw\"}".to_vec()),
        ("elements-object", "s.excalidraw", b"{\"elements\":{\"a\":1}}".to_vec()),
        ("elements-null", "s.excalidraw", b"{\"elements\":null}".to_vec()),
        ("elements-string", "s.excalidraw", b"{\"elements\":\"[]\"}".to_vec()),
        ("type-library", "s.excalidraw", b"{\"type\":\"excalidrawlib\",\"elements\":[]}".to_vec()),
        ("type-other-case", "s.excalidraw", b"{\"type\":\"Excalidraw\",\"elements\":[]}".to_vec()),
        ("type-number", "s.excalidraw", b"{\"type\":7,\"elements\":[]}".to_vec()),
        ("json-cut", "s.excalidraw", b"{\"elements\":[{\"id\":\"a\"".to_vec()),
        ("json-trailing-text", "s.excalidraw", b"{\"elements\":[]} x".to_vec()),
        ("json-two-values", "s.excalidraw", b"{\"elements\":[]}{\"elements\":[]}".to_vec()),
        ("json-single-quotes", "s.excalidraw", b"{'elements':[]}".to_vec()),
        ("json-trailing-comma", "s.excalidraw", b"{\"elements\":[],}".to_vec()),
        ("json-invalid-utf8", "s.excalidraw", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"\xff\xfe\"}]}".to_vec()),
        ("json-utf16", "s.excalidraw", "{\"elements\":[]}".encode_utf16().flat_map(u16::to_le_bytes).collect()),
        ("depth-129", "s.excalidraw", nested(129)),
        ("depth-140", "s.excalidraw", nested(140)),
        ("marker-inside-plain-json", "s.excalidraw", format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"text\",\"text\":\"payload-type:{MIME}\"}}]}}").into_bytes()),
        ("marker-then-plain-json", "s.excalidraw", format!("{{\"note\":\"payload-type:{MIME} <!-- payload-start -->\",\"elements\":[]}}").into_bytes()),
        ("svg-base64-url-safe", "s.svg", forms::svg(&forms::base64(b"{\"elements\":[],\"x\":\"\xfb\xff\xbf>>>???\"}").replace('+', "-").replace('/', "_"), Some("2")).into_bytes()),
        ("svg-base64-other-character", "s.svg", forms::svg(&format!("{}*", forms::base64(ok)), Some("1")).into_bytes()),
        ("png-wrong-crc-on-scene-chunk", "s.png", {
            let mut b = forms::png(ok);
            let at = 8 + 25 + forms::chunk(b"IDAT", &forms::zlib(&[0, 0xee])).len();
            let len = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
            b[at + 8 + len] ^= 0x01;
            b
        }),
        ("png-wrong-crc-before-scene", "s.png", {
            let mut b = forms::png(ok);
            b[8 + 21] ^= 0x80;
            b
        }),
        ("png-scene-chunk-cut", "s.png", {
            let mut b = forms::png(ok);
            let at = 8 + 25 + forms::chunk(b"IDAT", &forms::zlib(&[0, 0xee])).len();
            b.truncate(at + 30);
            b
        }),
        ("depth-2000", "s.excalidraw", nested(2000)),
        ("plain-file-envelope", "s.excalidraw", envelope(json!({"version": "1", "encoding": "bstring", "compressed": false, "encoded": forms::byte_string(ok)})).into_bytes()),
        ("png-signature-only", "s.png", forms::PNG_SIGNATURE.to_vec()),
        ("png-no-chunk", "s.png", forms::png_with(&[])),
        ("png-other-keyword", "s.png", forms::png_with(&[forms::text_chunk("Comment", ok)])),
        ("png-keyword-prefix", "s.png", forms::png_with(&[forms::text_chunk("application/vnd.excalidraw+json2", ok)])),
        ("png-itxt-chunk", "s.png", {
            let mut data = MIME.as_bytes().to_vec();
            data.push(0);
            data.extend_from_slice(ok);
            forms::png_with(&[forms::chunk(b"iTXt", &data)])
        }),
        ("png-ztxt-chunk", "s.png", {
            let mut data = MIME.as_bytes().to_vec();
            data.push(0);
            data.extend_from_slice(ok);
            forms::png_with(&[forms::chunk(b"zTXt", &data)])
        }),
        ("png-text-not-json", "s.png", forms::png_with(&[forms::text_chunk(MIME, b"hello")])),
        ("png-cut-in-header", "s.png", cut_png),
        ("png-chunk-longer-than-file", "s.png", long_chunk),
        ("png-envelope-no-encoding", "s.png", in_png(&envelope(json!({"encoded": forms::byte_string(ok)})))),
        ("png-envelope-other-encoding", "s.png", in_png(&envelope(json!({"encoding": "base64", "encoded": forms::byte_string(ok)})))),
        ("svg-envelope-other-encoding", "s.svg", in_svg(&envelope(json!({"encoding": "utf8", "compressed": false, "encoded": forms::byte_string(ok)})))),
        ("svg-envelope-encoding-number", "s.svg", in_svg(&envelope(json!({"encoding": 1, "encoded": forms::byte_string(ok)})))),
        ("svg-encoded-high-character", "s.svg", forms::svg(&forms::base64(envelope(json!({"encoding": "bstring", "compressed": false, "encoded": format!("{}\u{120}", forms::byte_string(ok))})).as_bytes()), Some("1")).into_bytes()),
        ("png-encoded-high-character", "s.png", forms::png_with(&[forms::text_chunk(MIME, forms::ascii_json(&envelope(json!({"encoding": "bstring", "encoded": format!("\u{2020}{}", forms::byte_string(ok))}))).as_bytes())])),
        ("svg-zlib-cut-before-checksum", "s.svg", in_svg(&zenv(&cut_checksum))),
        ("svg-zlib-cut-in-half", "s.svg", in_svg(&zenv(&cut_half))),
        ("png-zlib-wrong-checksum", "s.png", in_png(&zenv(&wrong_checksum))),
        ("png-zlib-garbage", "s.png", in_png(&zenv(b"\x78\x9c not a stream at all"))),
        ("svg-zlib-empty", "s.svg", in_svg(&zenv(b""))),
        ("svg-compressed-not-zlib", "s.svg", in_svg(&zenv(ok))),
        ("svg-inflated-not-json", "s.svg", in_svg(&zenv(&forms::zlib(b"plain words")))),
        ("svg-inflated-not-utf8", "s.svg", in_svg(&zenv(&forms::zlib(b"{\"elements\":[],\"x\":\"\xc3\x28\"}")))),
        ("svg-inflated-no-elements", "s.svg", in_svg(&zenv(&forms::zlib(b"{\"type\":\"excalidraw\"}")))),
        ("svg-inner-not-a-scene", "s.svg", in_svg(&envelope(json!({"encoding": "bstring", "encoded": "[1,2]"})))),
        ("svg-envelope-array", "s.svg", in_svg("[1,2,3]")),
        ("svg-envelope-not-json", "s.svg", in_svg("not json")),
        ("svg-base64-broken", "s.svg", forms::svg("!!!! not base64 ????", Some("2")).into_bytes()),
        ("svg-base64-empty", "s.svg", forms::svg("", Some("2")).into_bytes()),
        ("svg-v1-not-utf8", "s.svg", forms::svg(&forms::base64(b"{\"elements\":[],\"x\":\"\xff\"}"), Some("1")).into_bytes()),
        ("svg-no-payload-end", "s.svg", format!("<svg><!-- payload-type:{MIME} --><!-- payload-start -->{}</svg>", forms::base64(ok)).into_bytes()),
        ("svg-no-payload-start", "s.svg", format!("<svg><!-- payload-type:{MIME} -->{}<!-- payload-end --></svg>", forms::base64(ok)).into_bytes()),
        ("svg-without-scene", "s.svg", b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"1\" height=\"1\"/></svg>".to_vec()),
    ];
    for (name, file, bytes) in bad {
        out.push(unreadable(a, &format!("unreadable-{name}"), file, bytes));
    }
    out.push(Case {
        area: a,
        name: "unreadable-missing-file".to_owned(),
        file: "not-there.excalidraw.png".to_owned(),
        input: Input::Missing,
        check: Check::Unreadable { with_o: true },
    });

    // The size limit: 16 MiB opens, 300 MiB does not. Last, as the largest.
    out.push(Case {
        area: a,
        name: "inflated-16-mib".to_owned(),
        file: "scene.excalidraw.svg".to_owned(),
        input: Input::Make(Box::new(|| padded_svg(16 << 20))),
        check: Check::Expect {
            want: Converted::default(),
            mode: Mode::File,
        },
    });
    out.push(Case {
        area: a,
        name: "unreadable-inflated-300-mib".to_owned(),
        file: "scene.excalidraw.svg".to_owned(),
        input: Input::Make(Box::new(|| padded_svg(300 << 20))),
        check: Check::Unreadable { with_o: true },
    });
}

fn holds(out: &mut Vec<Case>, a: &'static Area, n: usize) {
    let profiles = [
        Profile::Mixed,
        Profile::Notes,
        Profile::Frames,
        Profile::Text,
        Profile::Edges,
        Profile::Images,
        Profile::Elements,
    ];
    for seed in 0..n as u64 {
        let profile = profiles[(seed % profiles.len() as u64) as usize];
        let scene = gen::scene(300 + seed, profile);
        out.push(Case {
            area: a,
            name: format!("gen-{seed:04}"),
            file: "scene.excalidraw".to_owned(),
            input: Input::Bytes(bytes_of(&scene)),
            check: Check::Holds(scene),
        });
    }
}

fn robust_case(out: &mut Vec<Case>, a: &'static Area, name: String, file: &str, bytes: Vec<u8>) {
    out.push(Case {
        area: a,
        name,
        file: file.to_owned(),
        input: Input::Bytes(bytes),
        check: Check::Robust,
    });
}

fn lazy(
    out: &mut Vec<Case>,
    a: &'static Area,
    name: &str,
    file: &str,
    make: impl Fn() -> Vec<u8> + Send + Sync + 'static,
) {
    out.push(Case {
        area: a,
        name: name.to_owned(),
        file: file.to_owned(),
        input: Input::Make(Box::new(make)),
        check: Check::Robust,
    });
}

fn robust(out: &mut Vec<Case>, a: &'static Area, quick: bool) {
    let per = if quick { 6 } else { 40 };
    let mut rng = Rng::new(77);
    for seed in 0..3u64 {
        let scene = gen::scene(900 + seed, Profile::Mixed);
        let plain = bytes_of(&scene);
        let bases: [(&str, &str, Vec<u8>); 4] = [
            ("json", "s.excalidraw", plain.clone()),
            (
                "svg",
                "s.excalidraw.svg",
                forms::svg_v2(&plain).into_bytes(),
            ),
            ("png", "s.excalidraw.png", forms::png(&plain)),
            (
                "png-open",
                "s.excalidraw.png",
                forms::png_with(&[forms::text_chunk(
                    MIME,
                    &forms::latin1(&forms::envelope(&plain, false)),
                )]),
            ),
        ];
        for (kind, file, bytes) in &bases {
            let len = bytes.len();
            let mut cuts: Vec<usize> = (0..per).map(|i| i * len / per).collect();
            cuts.extend([
                1,
                8,
                9,
                len - 1,
                len.saturating_sub(4),
                len.saturating_sub(12),
            ]);
            cuts.sort_unstable();
            cuts.dedup();
            for cut in cuts {
                robust_case(
                    out,
                    a,
                    format!("cut-{kind}-{seed}-at-{cut}"),
                    file,
                    bytes[..cut.min(len)].to_vec(),
                );
            }
            for i in 0..per * 2 {
                let at = rng.below(len);
                let mut b = bytes.clone();
                b[at] = match rng.below(8) {
                    0 => 0,
                    1 => 0xff,
                    2 => b'"',
                    3 => b'[',
                    4 => b'\\',
                    5 => b'}',
                    _ => b[at] ^ (1 << rng.below(8)),
                };
                robust_case(out, a, format!("flip-{kind}-{seed}-{i}-at-{at}"), file, b);
            }
            for i in 0..per / 2 {
                // A run of bytes removed, doubled or zeroed.
                let at = rng.below(len);
                let run = 1 + rng.below(64.min(len - at));
                let mut b = bytes.clone();
                match i % 3 {
                    0 => {
                        b.drain(at..at + run);
                    }
                    1 => {
                        let piece = b[at..at + run].to_vec();
                        b.splice(at..at, piece);
                    }
                    _ => b[at..at + run].fill(0),
                }
                robust_case(out, a, format!("run-{kind}-{seed}-{i}-at-{at}"), file, b);
            }
        }
        // The zlib stream inside a sound PNG and SVG.
        let packed = forms::zlib(&plain);
        for i in 0..per {
            let mut body = packed.clone();
            match i % 4 {
                0 => body.truncate(i * body.len() / per),
                1 => {
                    let at = rng.below(body.len());
                    body[at] ^= 1 << rng.below(8);
                }
                2 => {
                    let at = rng.below(body.len());
                    let n = 1 + rng.below(32.min(body.len() - at));
                    body[at..at + n].fill(0xaa);
                }
                _ => body.extend_from_slice(&packed[..rng.below(packed.len())]),
            }
            let env = json!({"version": "1", "encoding": "bstring", "compressed": true, "encoded": forms::byte_string(&body)}).to_string();
            if i % 2 == 0 {
                robust_case(
                    out,
                    a,
                    format!("zlib-png-{seed}-{i}"),
                    "s.png",
                    forms::png_with_after(&[forms::text_chunk(MIME, &forms::latin1(&env))]),
                );
            } else {
                robust_case(
                    out,
                    a,
                    format!("zlib-svg-{seed}-{i}"),
                    "s.svg",
                    forms::svg(&forms::base64(&forms::latin1(&env)), Some("2")).into_bytes(),
                );
            }
        }
        // The base64 payload of an SVG.
        let payload = forms::base64(&forms::latin1(&forms::envelope(&plain, true)));
        for i in 0..per / 2 {
            let mut p = payload.clone().into_bytes();
            match i % 5 {
                0 => p.truncate(rng.below(p.len())),
                1 => {
                    let at = rng.below(p.len());
                    p[at] = b'!';
                }
                2 => {
                    let at = rng.below(p.len());
                    p.insert(at, b'=');
                }
                3 => {
                    let at = rng.below(p.len());
                    p.insert(at, b'\n');
                }
                _ => p.push(b'A'),
            }
            robust_case(
                out,
                a,
                format!("base64-{seed}-{i}"),
                "s.svg",
                forms::svg(&String::from_utf8_lossy(&p), Some("2")).into_bytes(),
            );
        }
        // PNG chunk lengths and checksums.
        let png = forms::png(&plain);
        for (i, len) in [
            0u32,
            1,
            0x7fff_ffff,
            0xffff_ffff,
            0x8000_0000,
            13 + 1,
            12,
            0x0100_0000,
        ]
        .iter()
        .enumerate()
        {
            let mut b = png.clone();
            b[8..12].copy_from_slice(&len.to_be_bytes());
            robust_case(out, a, format!("png-header-length-{seed}-{i}"), "s.png", b);
            // The length of the chunk after the pixels: the scene's own.
            let at = 8 + 25 + forms::chunk(b"IDAT", &forms::zlib(&[0, 0xee])).len();
            let mut b = png.clone();
            b[at..at + 4].copy_from_slice(&len.to_be_bytes());
            robust_case(out, a, format!("png-text-length-{seed}-{i}"), "s.png", b);
        }
    }

    // JSON at its limits.
    let big = if quick { 12_000 } else { 20_000 };
    let specials: Vec<(&str, Vec<u8>)> = vec![
        ("deep-arrays-129", suite_nested_arrays(129)),
        ("deep-arrays-1000", suite_nested_arrays(1000)),
        ("deep-arrays-200000", suite_nested_arrays(200_000)),
        ("deep-objects-5000", {
            let mut s = String::from("{\"elements\":[],\"a\":");
            s.push_str(&"{\"a\":".repeat(5000));
            s.push('1');
            s.push_str(&"}".repeat(5001));
            s.into_bytes()
        }),
        ("deep-unclosed-arrays", format!("{{\"elements\":{}", "[".repeat(100_000)).into_bytes()),
        ("deep-unclosed-objects", "{\"elements\":".repeat(50_000).into_bytes()),
        ("deep-in-element", nested(3000)),
        ("deep-points", format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"line\",\"points\":{}0{}}}]}}", "[".repeat(500), "]".repeat(500)).into_bytes()),
        ("deep-group-ids", format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"rectangle\",\"groupIds\":{}\"g\"{}}}]}}", "[".repeat(125), "]".repeat(125)).into_bytes()),
        ("number-1e308", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":1e308,\"y\":-1e308,\"width\":1.7976931348623157e308,\"height\":5e-324}]}".to_vec()),
        ("number-1e309", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":1e309}]}".to_vec()),
        ("number-e9999", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":1e9999,\"y\":-1e9999,\"width\":1e-9999}]}".to_vec()),
        ("number-big-integer", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":123456789012345678901234567890,\"seed\":18446744073709551616,\"width\":-9223372036854775809}]}".to_vec()),
        ("number-seed-limits", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"seed\":18446744073709551615},{\"id\":\"b\",\"type\":\"rectangle\",\"seed\":-9223372036854775808},{\"id\":\"c\",\"type\":\"rectangle\",\"seed\":1e30}]}".to_vec()),
        ("number-long-digits", format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"rectangle\",\"x\":{},\"y\":0.{}1}}]}}", "9".repeat(100_000), "0".repeat(100_000)).into_bytes()),
        ("number-forms", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":-0,\"y\":-0.0,\"width\":1E2,\"height\":1e+2,\"angle\":0e0}]}".to_vec()),
        ("number-not-json", b"{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"x\":NaN,\"y\":Infinity,\"width\":0x10,\"height\":.5}]}".to_vec()),
        ("points-overflow", b"{\"elements\":[{\"id\":\"a\",\"type\":\"arrow\",\"x\":1e9,\"y\":-1e9,\"angle\":1,\"points\":[[1e308,1e308],[-1e308,-1e308],[1e308,-1e308]]},{\"id\":\"b\",\"type\":\"freedraw\",\"x\":0,\"y\":0,\"angle\":3,\"points\":[[1.7976931348623157e308,0],[0,1.7976931348623157e308]],\"groupIds\":[\"g\"]},{\"id\":\"c\",\"type\":\"rectangle\",\"groupIds\":[\"g\"],\"x\":1e9,\"width\":1e9}]}".to_vec()),
        ("sizes-at-the-limit", b"{\"elements\":[{\"id\":\"f\",\"type\":\"frame\",\"x\":-1e9,\"y\":-1e9,\"width\":1e9,\"height\":1e9},{\"id\":\"a\",\"type\":\"rectangle\",\"x\":1e9,\"y\":1e9,\"width\":-1e9,\"height\":1e9,\"frameId\":\"f\",\"angle\":1e9,\"opacity\":-1e9,\"strokeWidth\":1e9,\"roughness\":-1e9,\"roundness\":{\"type\":3,\"value\":1e300}},{\"id\":\"t\",\"type\":\"text\",\"fontSize\":1e9,\"fontFamily\":1e9,\"text\":\"x\"}]}".to_vec()),
        ("unicode-lone-surrogates", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"\\ud800 x \\udfff\"}]}".to_vec()),
        ("unicode-surrogate-pair", b"{\"elements\":[{\"id\":\"\\ud834\\udd1e\",\"type\":\"text\",\"text\":\"\\ud834\\udd1e\"}]}".to_vec()),
        ("unicode-nul-escapes", b"{\"elements\":[{\"id\":\"a\\u0000b\",\"type\":\"text\",\"text\":\"x\\u0000y\\u0001\",\"link\":\"https://x.test/\\u0000\"},{\"id\":\"\\u0000\",\"type\":\"\\u0000\"}]}".to_vec()),
        ("unicode-noncharacters", "{\"elements\":[{\"id\":\"a\u{fffe}\",\"type\":\"text\",\"text\":\"\u{ffff}\u{fffe}\u{fdd0}\u{10ffff}\"},{\"id\":\"b\",\"type\":\"frame\",\"name\":\"\u{feff}\u{2028}\u{2029}\u{85}\"}]}".as_bytes().to_vec()),
        ("unicode-bom", "\u{feff}{\"elements\":[]}".as_bytes().to_vec()),
        ("unicode-raw-nul", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"x\0y\"}]}".to_vec()),
        ("unicode-nul-file", vec![0u8; 4096]),
        ("unicode-overlong", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"\xc0\xaf\xe0\x80\xaf\"}]}".to_vec()),
        ("unicode-cut-sequence", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"\xe6\xbc\"}]}".to_vec()),
        ("unicode-latin1-file", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"caf\xe9\"}]}".to_vec()),
        ("unicode-utf16-be", "{\"elements\":[]}".encode_utf16().flat_map(u16::to_be_bytes).collect()),
        ("unicode-keys", "{\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"\u{0}\":1,\"\":2,\"\u{1d11e}\":3,\"id\":\"b\"}],\"elements \":1}".as_bytes().to_vec()),
        ("duplicate-keys", b"{\"elements\":[1],\"elements\":[{\"id\":\"a\",\"type\":\"rectangle\",\"type\":\"ellipse\",\"id\":\"c\"}],\"type\":\"x\",\"type\":\"excalidraw\"}".to_vec()),
        ("self-references", b"{\"elements\":[{\"id\":\"a\",\"type\":\"text\",\"containerId\":\"a\",\"frameId\":\"a\",\"groupIds\":[\"a\"]},{\"id\":\"f\",\"type\":\"frame\",\"frameId\":\"f\",\"groupIds\":[\"a\"]},{\"id\":\"l\",\"type\":\"arrow\",\"points\":[[0,0]],\"startBinding\":{\"elementId\":\"l\"},\"endBinding\":{\"elementId\":\"l\"},\"containerId\":\"l\",\"frameId\":\"l\"},{\"id\":\"f2\",\"type\":\"frame\",\"frameId\":\"f\"},{\"id\":\"t\",\"type\":\"text\",\"containerId\":\"l\",\"frameId\":\"f2\"}]}".to_vec()),
        ("svg-marker-only", format!("payload-type:{MIME}").into_bytes()),
        ("svg-markers-reversed", format!("<!-- payload-end -->payload-type:{MIME}<!-- payload-start -->").into_bytes()),
        ("svg-empty-version", format!("<!-- payload-type:{MIME} --><!-- payload-version: --><!-- payload-start -->e30=<!-- payload-end -->").into_bytes()),
        ("svg-huge-version", format!("<!-- payload-type:{MIME} --><!-- payload-version:{} --><!-- payload-start -->e30=<!-- payload-end -->", "9".repeat(10_000)).into_bytes()),
        ("png-then-json", {
            let mut b = forms::PNG_SIGNATURE.to_vec();
            b.extend_from_slice(b"{\"elements\":[]}");
            b
        }),
        ("png-zero-length-text", forms::png_with(&[forms::chunk(b"tEXt", &[])])),
        ("png-text-without-separator", forms::png_with(&[forms::chunk(b"tEXt", MIME.as_bytes())])),
        ("png-empty-text", forms::png_with(&[forms::text_chunk(MIME, b"")])),
        ("png-envelope-in-envelope", {
            let inner = forms::envelope(b"{\"elements\":[]}", true);
            let outer = forms::envelope(inner.as_bytes(), true);
            forms::png_with(&[forms::text_chunk(MIME, &forms::latin1(&outer))])
        }),
        ("envelope-odd-members", forms::png_with(&[forms::text_chunk(MIME, b"{\"encoded\":\"{}\",\"encoding\":\"bstring\",\"compressed\":\"yes\",\"version\":[]}")])),
        ("envelope-encoded-number", forms::png_with(&[forms::text_chunk(MIME, b"{\"encoded\":5,\"encoding\":\"bstring\",\"elements\":[]}")])),
    ];
    for (name, bytes) in specials {
        robust_case(out, a, name.to_owned(), "s.excalidraw", bytes);
    }

    // Very long arrays and texts.
    lazy(out, a, "long-elements", "s.excalidraw", move || {
        let mut s = String::from("{\"elements\":[");
        for i in 0..big {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"id\":\"e{i}\",\"type\":\"rectangle\",\"x\":{i},\"width\":10,\"height\":10}}"
            ));
        }
        s.push_str("]}");
        s.into_bytes()
    });
    lazy(out, a, "long-same-id", "s.excalidraw", move || {
        format!(
            "{{\"elements\":[{}{{\"id\":\"same\",\"type\":\"ellipse\"}}]}}",
            "{\"id\":\"same\",\"type\":\"ellipse\"},".repeat(big)
        )
        .into_bytes()
    });
    lazy(out, a, "long-no-ids", "s.excalidraw", move || {
        format!("{{\"elements\":[{}0]}}", "0,".repeat(big * 2)).into_bytes()
    });
    lazy(out, a, "long-one-group", "s.excalidraw", move || {
        let mut s = String::from(
            "{\"elements\":[{\"id\":\"f\",\"type\":\"frame\",\"width\":100,\"height\":100}",
        );
        for i in 0..big {
            s.push_str(&format!(",{{\"id\":\"e{i}\",\"type\":\"ellipse\",\"x\":{i},\"width\":5,\"height\":5,\"groupIds\":[\"g\"],\"frameId\":\"f\"}}"));
        }
        s.push_str("]}");
        s.into_bytes()
    });
    lazy(
        out,
        a,
        "long-many-groups-and-frames",
        "s.excalidraw",
        move || {
            let n = big / 10;
            let mut s = String::from("{\"elements\":[0");
            for i in 0..n {
                s.push_str(&format!(",{{\"id\":\"f{i}\",\"type\":\"frame\",\"x\":{i},\"width\":100,\"height\":100}},{{\"id\":\"a{i}\",\"type\":\"rectangle\",\"groupIds\":[\"g{i}\"],\"frameId\":\"f{i}\"}},{{\"id\":\"b{i}\",\"type\":\"text\",\"text\":\"t\",\"groupIds\":[\"g{i}\"],\"containerId\":\"a{}\"}},{{\"id\":\"c{i}\",\"type\":\"arrow\",\"points\":[[0,0],[1,1]],\"groupIds\":[\"g{i}\"],\"startBinding\":{{\"elementId\":\"a{}\"}}}}", (i + 1) % n, (i + 7) % n));
            }
            s.push_str("]}");
            s.into_bytes()
        },
    );
    lazy(out, a, "long-points", "s.excalidraw", move || {
        format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"freedraw\",\"angle\":1,\"points\":[{}[0,0]]}}]}}", "[1.5,-2.25],".repeat(big * 5)).into_bytes()
    });
    lazy(out, a, "long-group-ids", "s.excalidraw", move || {
        format!("{{\"elements\":[{{\"id\":\"a\",\"type\":\"rectangle\",\"groupIds\":[{}\"g\"]}},{{\"id\":\"b\",\"type\":\"rectangle\",\"groupIds\":[\"g\"]}}]}}", "\"x\",".repeat(big * 5)).into_bytes()
    });
    lazy(out, a, "long-label", "s.excalidraw", move || {
        format!(
            "{{\"elements\":[{{\"id\":\"a\",\"type\":\"text\",\"text\":\"{}\"}}]}}",
            "<&>\\n".repeat(big * 10)
        )
        .into_bytes()
    });
    lazy(out, a, "long-id-and-type", "s.excalidraw", move || {
        let long = "k".repeat(big * 20);
        format!("{{\"elements\":[{{\"id\":\"{long}\",\"type\":\"{long}\"}},{{\"id\":\"{long}\",\"type\":\"rectangle\",\"link\":\"https://{long}\"}},{{\"id\":\"{long}\"}}]}}").into_bytes()
    });
    lazy(out, a, "long-files", "s.excalidraw", move || {
        let data = "A".repeat(big * 50);
        format!("{{\"elements\":[{{\"id\":\"i\",\"type\":\"image\",\"fileId\":\"p\",\"width\":1,\"height\":1}}],\"files\":{{\"p\":{{\"dataURL\":\"data:image/png;base64,{data}\"}}}}}}").into_bytes()
    });
    lazy(out, a, "long-white-space", "s.excalidraw", move || {
        format!("{}{{\"elements\":[]}}", " ".repeat(big * 100)).into_bytes()
    });

    // Compressed payloads that grow.
    let bomb = if quick { 40usize << 20 } else { 300usize << 20 };
    lazy(out, a, "bomb-zeros", "s.excalidraw.svg", move || {
        use std::io::Write as _;
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        let block = vec![0u8; 1 << 20];
        for _ in 0..bomb >> 20 {
            let _ = e.write_all(&block);
        }
        let packed = e.finish().unwrap_or_default();
        let env = json!({"encoding": "bstring", "compressed": true, "encoded": forms::byte_string(&packed)}).to_string();
        forms::svg(&forms::base64(&forms::latin1(&env)), Some("2")).into_bytes()
    });
    lazy(out, a, "bomb-padded-scene", "s.excalidraw.svg", move || {
        padded_svg(bomb)
    });
    lazy(out, a, "bomb-white-space", "s.excalidraw.png", move || {
        use std::io::Write as _;
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        let block = vec![b' '; 1 << 20];
        for _ in 0..bomb >> 20 {
            let _ = e.write_all(&block);
        }
        let _ = e.write_all(b"{\"elements\":[]}");
        let packed = e.finish().unwrap_or_default();
        let env = json!({"encoding": "bstring", "compressed": true, "encoded": forms::byte_string(&packed)}).to_string();
        forms::png_with(&[forms::text_chunk(MIME, &forms::latin1(&env))])
    });
    lazy(out, a, "bomb-deep", "s.excalidraw.png", move || {
        // Small when packed, a hundred thousand levels deep when not.
        let deep = suite_nested_arrays(100_000);
        let env = forms::envelope(&deep, true);
        forms::png_with(&[forms::text_chunk(MIME, &forms::latin1(&env))])
    });

    // Bytes without any form.
    let random = if quick { 20 } else { 200 };
    for i in 0..random {
        let len = rng.below(2000);
        let mut b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let (kind, file) = match i % 4 {
            0 => ("bytes", "s.excalidraw"),
            1 => {
                b.splice(0..0, forms::PNG_SIGNATURE);
                ("png", "s.png")
            }
            2 => {
                let tokens = b" \t\n{}[]\":,0123456789.-+eEtrufalsn\\abc";
                b = b
                    .iter()
                    .map(|x| tokens[*x as usize % tokens.len()])
                    .collect();
                ("tokens", "s.excalidraw")
            }
            _ => {
                let text: String = b.iter().map(|x| (b'a' + x % 26) as char).collect();
                b = format!("<svg><!-- payload-type:{MIME} --><!-- payload-start -->{text}<!-- payload-end --></svg>").into_bytes();
                ("svg", "s.svg")
            }
        };
        robust_case(out, a, format!("random-{kind}-{i}"), file, b);
    }
    // Scenes whose members hold anything at all.
    let wild = if quick { 60 } else { 600 };
    for seed in 0..wild {
        let scene = wild_scene(seed);
        robust_case(
            out,
            a,
            format!("wild-{seed:04}"),
            "s.excalidraw",
            bytes_of(&scene),
        );
    }
}

fn suite_nested_arrays(depth: usize) -> Vec<u8> {
    format!(
        "{{\"elements\":[],\"x\":{}{}}}",
        "[".repeat(depth),
        "]".repeat(depth)
    )
    .into_bytes()
}

const MEMBERS: [&str; 44] = [
    "id",
    "type",
    "x",
    "y",
    "width",
    "height",
    "angle",
    "strokeColor",
    "backgroundColor",
    "fillStyle",
    "strokeWidth",
    "strokeStyle",
    "roughness",
    "opacity",
    "roundness",
    "strokeSharpness",
    "groupIds",
    "frameId",
    "points",
    "fontSize",
    "fontFamily",
    "text",
    "originalText",
    "autoResize",
    "startArrowhead",
    "endArrowhead",
    "startBinding",
    "endBinding",
    "containerId",
    "textAlign",
    "verticalAlign",
    "fileId",
    "scale",
    "crop",
    "name",
    "link",
    "seed",
    "isDeleted",
    "elbowed",
    "arc",
    "locked",
    "index",
    "version",
    "customData",
];
const TYPES: [&str; 14] = [
    "rectangle",
    "ellipse",
    "diamond",
    "stickynote",
    "text",
    "line",
    "arrow",
    "freedraw",
    "image",
    "frame",
    "magicframe",
    "embeddable",
    "iframe",
    "selection",
];

fn wild_value(rng: &mut Rng, depth: usize) -> Value {
    match rng.below(if depth > 2 { 22 } else { 27 }) {
        0 => Value::Null,
        1 => json!(true),
        2 => json!(false),
        3 => json!(0),
        4 => json!(-1),
        5 => json!(1e9),
        6 => json!(1e10),
        7 => json!(1e308),
        8 => json!(-1e308),
        9 => json!(5e-324),
        10 => json!(0.1),
        11 => json!(9_007_199_254_740_993u64),
        12 => json!(rng.below(1000) as f64 / 8.0 - 50.0),
        13 => json!(""),
        14 => json!(*rng.pick(&TYPES)),
        15 => json!(format!("e{}", rng.below(6))),
        16 => json!(*rng.pick(&[
            "#fff",
            "transparent",
            "red",
            "#12345678",
            "solid",
            "dashed",
            "round",
            "left",
            "top",
            "arrow",
            "dot",
            "p",
            "g"
        ])),
        17 => json!("\u{0}\u{1}\u{ffff}"),
        18 => json!("a & <b> \"c\"\r\n\u{1d11e}"),
        19 => json!(*rng.pick(&gen::GOOD_URLS)),
        20 => json!("https://example.org/"),
        21 => json!(rng.next() as i64),
        22 | 23 => {
            let n = rng.below(5);
            Value::Array((0..n).map(|_| wild_value(rng, depth + 1)).collect())
        }
        24 => json!([wild_value(rng, depth + 1), wild_value(rng, depth + 1)]),
        _ => {
            let mut m = serde_json::Map::new();
            for _ in 0..rng.below(4) {
                let key = *rng.pick(&[
                    "type",
                    "value",
                    "elementId",
                    "dataURL",
                    "x",
                    "start",
                    "viewBackgroundColor",
                    "p",
                ]);
                m.insert(key.to_owned(), wild_value(rng, depth + 1));
            }
            Value::Object(m)
        }
    }
}

/// A scene whose members hold values of any type.
pub fn wild_scene(seed: u64) -> Value {
    let mut rng = Rng::new(seed ^ 0xabcd_ef01);
    let mut elements = Vec::new();
    for _ in 0..rng.below(14) {
        if rng.chance(6) {
            elements.push(wild_value(&mut rng, 0));
            continue;
        }
        let mut m = serde_json::Map::new();
        if rng.chance(90) {
            m.insert("id".into(), json!(format!("e{}", rng.below(6))));
        }
        if rng.chance(90) {
            m.insert("type".into(), json!(*rng.pick(&TYPES)));
        }
        if rng.chance(50) {
            let n = rng.below(5);
            let pts: Vec<Value> = (0..n)
                .map(|_| json!([wild_value(&mut rng, 3), wild_value(&mut rng, 3)]))
                .collect();
            m.insert("points".into(), Value::Array(pts));
        }
        for _ in 0..rng.below(16) {
            let key = *rng.pick(&MEMBERS);
            m.insert(key.to_owned(), wild_value(&mut rng, 0));
        }
        elements.push(Value::Object(m));
    }
    let mut top = serde_json::Map::new();
    top.insert(
        "elements".into(),
        if rng.chance(3) {
            wild_value(&mut rng, 0)
        } else {
            Value::Array(elements)
        },
    );
    if rng.chance(50) {
        top.insert("files".into(), wild_value(&mut rng, 0));
    }
    if rng.chance(50) {
        top.insert("appState".into(), wild_value(&mut rng, 0));
    }
    if rng.chance(10) {
        top.insert("type".into(), wild_value(&mut rng, 1));
    }
    Value::Object(top)
}

/// How many generated scenes an area has.
fn count(key: &str, quick: bool) -> usize {
    let full = match key {
        "command" => 60,
        "forms" => 120,
        "elements" => 450,
        "shapes" => 400,
        "style" => 500,
        "text" => 450,
        "edges" => 550,
        "images" => 250,
        "frames" => 550,
        "order" => 450,
        "notes" => 350,
        "holds" => 350,
        _ => 0,
    };
    if quick {
        (full / 8).max(12)
    } else {
        full
    }
}

/// The cases of one area.
pub fn cases(a: &'static Area, corpus: &Path, quick: bool) -> Result<Vec<Case>, String> {
    let mut out = Vec::new();
    for h in hand::load(corpus, a.key)? {
        out.push(Case {
            area: a,
            name: format!("hand-{}", h.name),
            file: "scene.excalidraw".to_owned(),
            input: Input::Bytes(bytes_of(&h.scene)),
            check: match h.want {
                Some(want) => Check::Expect {
                    want,
                    mode: Mode::File,
                },
                None => Check::Unreadable { with_o: true },
            },
        });
    }
    let n = count(a.key, quick);
    match a.key {
        "command" => command(&mut out, a, n),
        "forms" => {
            forms_area(&mut out, a, n);
            reference(&mut out, a, corpus)?;
        }
        "elements" => generated(&mut out, a, Profile::Elements, n),
        "shapes" => generated(&mut out, a, Profile::Shapes, n),
        "style" => generated(&mut out, a, Profile::Style, n),
        "text" => generated(&mut out, a, Profile::Text, n),
        "edges" => generated(&mut out, a, Profile::Edges, n),
        "images" => generated(&mut out, a, Profile::Images, n),
        "frames" => generated(&mut out, a, Profile::Frames, n),
        "order" => generated(&mut out, a, Profile::Order, n),
        "notes" => generated(&mut out, a, Profile::Notes, n),
        "holds" => holds(&mut out, a, n),
        "robust" => robust(&mut out, a, quick),
        _ => {}
    }
    Ok(out)
}

/// The files real Excalidraw exported from the judge's own scenes
/// (`scripts/reference/excalidraw`): each must give what the judge's model gives for
/// the scene the judge's own reader finds inside.
fn reference(out: &mut Vec<Case>, a: &'static Area, corpus: &Path) -> Result<(), String> {
    let dir = corpus.join("reference");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Ok(());
    };
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !(name.ends_with(".excalidraw.svg") || name.ends_with(".excalidraw.png")) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let scene =
            crate::input::scene(&bytes, &name, crate::fault::Faulty(None)).map_err(|e| {
                format!(
                    "{}: the judge's reader finds no scene: {}",
                    path.display(),
                    e.0
                )
            })?;
        // Excalidraw's own JSON form of the same scene lies beside it: the expected
        // result comes from that file, and the judge's reader must find the same scene.
        let base = name.trim_end_matches(".svg").trim_end_matches(".png");
        let plain = std::fs::read(dir.join(base))
            .map_err(|e| format!("{}: {e}", dir.join(base).display()))?;
        let plain: Value = serde_json::from_slice(&plain)
            .map_err(|e| format!("{}: {e}", dir.join(base).display()))?;
        // The export adds editor state (grid settings) to the embedded copy; what the
        // import reads must be the same.
        let read = |v: &Value| {
            (
                v.get("elements").cloned(),
                v.get("files").cloned(),
                v.pointer("/appState/viewBackgroundColor").cloned(),
            )
        };
        if read(&plain) != read(&scene) {
            return Err(format!(
                "{}: the judge's reader finds another scene than {base} holds",
                path.display()
            ));
        }
        out.push(same_as(
            a,
            format!("reference-{name}"),
            &name,
            bytes,
            &plain,
        ));
        let _ = scene;
    }
    Ok(())
}
