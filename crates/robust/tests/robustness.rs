//! Property tests and resource-limit tests for the whole pipeline (tracker M1-31).
//!
//! These run on the stable toolchain in `cargo test`. The fuzz targets in `fuzz/`
//! cover the same ground for longer; a finding there becomes a named regression
//! test here or in the crate that was fixed.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use base64::Engine as _;
use diagrove_compat_drawio::{import, import_str, ImportError};
use diagrove_render::{PngOptions, RenderError, MAX_DIMENSION};
use diagrove_robust::{exercise, synth};
use diagrove_style::{Color, ColorValue, Style};
use diagrove_text::Fonts;
use proptest::prelude::*;

/// Largest side rasterised by the property tests, in pixels.
const RASTER_CAP: u32 = 256;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(Fonts::bundled)
}

/// A spread of committed corpus files to mutate: every eighth unit file and the
/// whole feature tier.
fn seeds() -> &'static [Vec<u8>] {
    static SEEDS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    SEEDS.get_or_init(|| {
        let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
        let mut out = Vec::new();
        for (tier, step) in [("unit", 8), ("feature", 1)] {
            let mut paths: Vec<PathBuf> = std::fs::read_dir(corpus.join(tier))
                .expect("corpus tier exists")
                .map(|e| e.unwrap().path())
                .filter(|p| p.extension().is_some_and(|e| e == "drawio"))
                .collect();
            paths.sort();
            out.extend(
                paths
                    .iter()
                    .step_by(step)
                    .map(|p| std::fs::read(p).unwrap()),
            );
        }
        assert!(out.len() >= 20, "only {} seed files found", out.len());
        out
    })
}

/// One edit to a byte string.
#[derive(Clone, Debug)]
enum Mutation {
    Flip { at: usize, bit: u8 },
    Delete { at: usize, len: usize },
    Insert { at: usize, bytes: Vec<u8> },
    Duplicate { at: usize, len: usize },
    Splice { at: usize, token: &'static str },
}

const TOKENS: &[&str] = &[
    "\"",
    "<",
    ">",
    "/>",
    "&",
    "&#0;",
    "</mxCell>",
    "<mxCell id=\"0\"/>",
    "1e308",
    "-1e308",
    "NaN",
    "Infinity",
    "-",
    "0",
    "parent=\"",
    "source=\"",
    ";",
    "=",
    "edge=\"1\" ",
    "vertex=\"1\" ",
    "relative=\"1\" ",
    "<!DOCTYPE x [<!ENTITY a \"aaaa\">]>",
];

fn mutation() -> impl Strategy<Value = Mutation> {
    let at = any::<usize>();
    prop_oneof![
        (at, 0u8..8).prop_map(|(at, bit)| Mutation::Flip { at, bit }),
        (at, 1usize..64).prop_map(|(at, len)| Mutation::Delete { at, len }),
        (at, proptest::collection::vec(any::<u8>(), 1..8))
            .prop_map(|(at, bytes)| Mutation::Insert { at, bytes }),
        (at, 1usize..200).prop_map(|(at, len)| Mutation::Duplicate { at, len }),
        (at, 0..TOKENS.len()).prop_map(|(at, i)| Mutation::Splice {
            at,
            token: TOKENS[i]
        }),
    ]
}

fn apply(data: &mut Vec<u8>, m: &Mutation) {
    if data.is_empty() {
        return;
    }
    match m {
        Mutation::Flip { at, bit } => {
            let at = at % data.len();
            data[at] ^= 1 << bit;
        }
        Mutation::Delete { at, len } => {
            let at = at % data.len();
            let end = (at + len).min(data.len());
            data.drain(at..end);
        }
        Mutation::Insert { at, bytes } => {
            let at = at % (data.len() + 1);
            data.splice(at..at, bytes.iter().copied());
        }
        Mutation::Duplicate { at, len } => {
            let at = at % data.len();
            let end = (at + len).min(data.len());
            let copy = data[at..end].to_vec();
            data.splice(end..end, copy);
        }
        Mutation::Splice { at, token } => {
            let at = at % (data.len() + 1);
            data.splice(at..at, token.bytes());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn import_never_panics_on_arbitrary_bytes(data in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = import(&data);
    }

    #[test]
    fn import_never_panics_on_xml_like_text(text in "[<>/=\"'&;#!\\[\\]a-zA-Z0-9 \\n-]{0,400}") {
        let _ = import_str(&text);
        let _ = import_str(&format!("<mxfile><diagram>{text}</diagram></mxfile>"));
        let _ = import_str(&format!("<mxGraphModel><root>{text}</root></mxGraphModel>"));
    }

    #[test]
    fn style_parse_and_print_round_trip_exactly(source in any::<String>()) {
        let style = Style::parse(&source);
        prop_assert_eq!(style.to_string(), source);
    }

    #[test]
    fn style_getters_never_panic(source in "[a-zA-Z0-9=;#.,() \u{e9}\u{1F600}%+-]{0,120}", key in "[a-zA-Z=;]{0,8}") {
        let mut style = Style::parse(&source);
        let keys: Vec<String> = style.pairs().map(|(k, _)| k.to_owned()).collect();
        for k in keys.iter().map(String::as_str).chain([key.as_str()]) {
            let _ = (style.get(k), style.f64(k), style.f64_or(k, 0.0), style.flag(k, true));
            if let Some(v) = style.f64(k) {
                prop_assert!(v.is_finite());
            }
            let _ = style.color(k).map(|c| c.resolve(Some(Color::BLACK)));
        }
        let _ = (Color::parse(&source), ColorValue::parse(&source));
        // Setting a key that holds no separator keeps the string consistent.
        if !key.contains([';', '=']) {
            style.set(&key, "v");
            prop_assert_eq!(style.get(&key), Some("v"));
            prop_assert_eq!(Style::parse(&style.to_string()), style);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 192, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn pipeline_never_panics_on_mutated_valid_files(
        seed in 0..seeds().len(),
        mutations in proptest::collection::vec(mutation(), 1..6),
    ) {
        let mut data = seeds()[seed].clone();
        for m in &mutations {
            apply(&mut data, m);
        }
        exercise(&data, fonts(), RASTER_CAP, 2);
    }

    #[test]
    fn pipeline_never_panics_on_hostile_documents(data in proptest::collection::vec(any::<u8>(), 0..600)) {
        let text = synth::from_bytes(&data);
        let outcome = exercise(text.as_bytes(), fonts(), RASTER_CAP, 1);
        prop_assert!(outcome.imported, "generated file was rejected: {}", text);
        prop_assert_eq!(outcome.pages, 1);
    }

    #[test]
    fn png_size_stays_within_the_limit_at_any_scale(
        data in proptest::collection::vec(any::<u8>(), 0..200),
        scale in prop_oneof![Just(0.0), Just(-1.0), Just(f64::NAN), Just(f64::INFINITY), 1e-6..64.0f64, Just(1e300)],
    ) {
        let text = synth::from_bytes(&data);
        let import = import_str(&text).unwrap();
        let scene = diagrove_scene::build(&import.document.pages[0], fonts());
        match diagrove_render::pixel_size(&scene, scale) {
            Ok((w, h)) => {
                prop_assert!((1..=MAX_DIMENSION).contains(&w) && (1..=MAX_DIMENSION).contains(&h));
                if w <= RASTER_CAP && h <= RASTER_CAP {
                    let png = diagrove_render::to_png(&scene, PngOptions { scale, background: None }).unwrap();
                    prop_assert_eq!(diagrove_robust::png_size(&png), Some((w, h)));
                }
            }
            Err(RenderError::Encode(e)) => prop_assert!(false, "encode error: {}", e),
            Err(_) => {
                let options = PngOptions { scale, background: None };
                prop_assert!(diagrove_render::to_png(&scene, options).is_err());
            }
        }
    }
}

// Resource limits and hostile structure. Each case must finish quickly and return
// a value; none may panic, overflow the stack or allocate without bound.

fn model(cells: &str) -> String {
    format!("<mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/>{cells}</root></mxGraphModel>")
}

/// Runs the pipeline with rasterising allowed up to 2048 pixels and checks it took
/// well under `limit`.
fn run(text: &str, limit: Duration) -> diagrove_robust::Exercised {
    let start = Instant::now();
    let outcome = exercise(text.as_bytes(), fonts(), 2048, 4);
    let took = start.elapsed();
    assert!(took < limit, "took {took:?}, limit {limit:?}");
    outcome
}

fn compressed_page(inner: &[u8]) -> String {
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    enc.write_all(inner).unwrap();
    let b64 = base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap());
    format!("<mxfile><diagram id=\"p\" name=\"P\">{b64}</diagram></mxfile>")
}

#[test]
fn decompression_is_capped() {
    // 64 MiB is the cap per page; one byte more must be refused, and the input that
    // asks for it is well under a megabyte.
    let bomb = compressed_page(&vec![b' '; 64 * 1024 * 1024 + 1]);
    assert!(bomb.len() < 1_000_000, "bomb is {} bytes", bomb.len());
    let start = Instant::now();
    assert!(matches!(
        import_str(&bomb),
        Err(ImportError::TooLarge { page: 0 })
    ));
    assert!(start.elapsed() < Duration::from_secs(20));

    // A stream that would inflate to far more than the cap stops at the cap too.
    let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    let chunk = vec![0u8; 1 << 20];
    for _ in 0..512 {
        enc.write_all(&chunk).unwrap();
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(enc.finish().unwrap());
    let file = format!("<mxfile><diagram>{b64}</diagram></mxfile>");
    assert!(matches!(
        import_str(&file),
        Err(ImportError::TooLarge { page: 0 })
    ));
}

#[test]
fn truncated_and_malformed_compressed_pages_are_errors() {
    let good = compressed_page(b"%3CmxGraphModel%3E%3Croot%2F%3E%3C%2FmxGraphModel%3E");
    assert!(import_str(&good).is_ok());
    let payload = good
        .strip_prefix("<mxfile><diagram id=\"p\" name=\"P\">")
        .and_then(|s| s.strip_suffix("</diagram></mxfile>"))
        .unwrap();
    for cut in 0..payload.len() {
        let file = format!("<mxfile><diagram>{}</diagram></mxfile>", &payload[..cut]);
        let _ = import_str(&file);
    }
    for inner in [
        &b"%"[..],
        b"%zz",
        b"%ff%fe",
        b"\xff\xfe",
        b"<svg/>",
        b"%3Cnope%2F%3E",
        b"",
    ] {
        assert!(import_str(&compressed_page(inner)).is_err());
    }
}

#[test]
fn doctype_and_entity_expansion_are_rejected() {
    let laughs = "<?xml version=\"1.0\"?><!DOCTYPE lolz [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\"><!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\">]><mxGraphModel><root><mxCell id=\"0\" value=\"&c;\"/></root></mxGraphModel>";
    assert!(matches!(import_str(laughs), Err(ImportError::Xml(_))));
}

#[test]
fn deeply_nested_xml_does_not_overflow_the_stack() {
    for depth in [1_000usize, 100_000] {
        let text = format!(
            "<mxGraphModel><root>{}{}</root></mxGraphModel>",
            "<a>".repeat(depth),
            "</a>".repeat(depth)
        );
        let _ = import_str(&text);
        let nested_cells = format!(
            "<mxGraphModel><root>{}{}</root></mxGraphModel>",
            "<mxCell id=\"x\">".repeat(depth),
            "</mxCell>".repeat(depth)
        );
        let _ = import_str(&nested_cells);
    }
}

#[test]
fn deep_parent_chains_do_not_overflow_the_stack() {
    let mut cells = String::new();
    for i in 0..20_000 {
        let parent = if i == 0 {
            "1".to_owned()
        } else {
            format!("c{}", i - 1)
        };
        cells.push_str(&format!(
            "<mxCell id=\"c{i}\" value=\"n\" vertex=\"1\" parent=\"{parent}\"><mxGeometry x=\"0.01\" y=\"0.01\" width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>"
        ));
    }
    // An edge between the two ends of the chain resolves terminal positions
    // through every ancestor.
    cells.push_str("<mxCell id=\"e\" edge=\"1\" parent=\"c19999\" source=\"c0\" target=\"c19999\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>");
    let outcome = run(&model(&cells), Duration::from_secs(60));
    assert_eq!(outcome.pages, 1);
}

#[test]
fn self_parented_cells_and_parent_cycles_terminate() {
    let cases = [
        // A cell that is its own parent.
        "<mxCell id=\"a\" vertex=\"1\" parent=\"a\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>",
        // A two-cell cycle that nothing reaches from the root.
        "<mxCell id=\"a\" vertex=\"1\" parent=\"b\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell><mxCell id=\"b\" vertex=\"1\" parent=\"a\"><mxGeometry x=\"5\" width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>",
        // The same cycle with a drawn cell and an edge that depend on it.
        "<mxCell id=\"a\" vertex=\"1\" parent=\"b\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell><mxCell id=\"b\" vertex=\"1\" parent=\"a\"><mxGeometry x=\"5\" width=\"40\" height=\"20\" as=\"geometry\"/></mxCell><mxCell id=\"c\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell><mxCell id=\"e\" edge=\"1\" parent=\"1\" source=\"c\" target=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell><mxCell id=\"f\" edge=\"1\" parent=\"a\" source=\"b\" target=\"a\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>",
        // The layer is parented to itself; the root is parented to the layer.
        "<mxCell id=\"L\" parent=\"L\"/><mxCell id=\"a\" vertex=\"1\" parent=\"L\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>",
    ];
    for cells in cases {
        run(&model(cells), Duration::from_secs(10));
    }
    // Root and layer form a cycle.
    let cyclic_root = "<mxGraphModel><root><mxCell id=\"0\" parent=\"1\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell></root></mxGraphModel>";
    run(cyclic_root, Duration::from_secs(10));
}

#[test]
fn edges_attached_to_edges_and_to_themselves_terminate() {
    let cells = "<mxCell id=\"a\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>\
<mxCell id=\"b\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"200\" y=\"100\" width=\"40\" height=\"20\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e1\" edge=\"1\" parent=\"1\" source=\"a\" target=\"b\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e2\" edge=\"1\" parent=\"1\" source=\"e1\" target=\"e3\" style=\"edgeStyle=orthogonalEdgeStyle;\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e3\" edge=\"1\" parent=\"1\" source=\"e2\" target=\"e2\" style=\"edgeStyle=elbowEdgeStyle;\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e4\" edge=\"1\" parent=\"1\" source=\"e4\" target=\"e4\" style=\"edgeStyle=entityRelationEdgeStyle;\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e5\" edge=\"1\" parent=\"e5\" source=\"a\" target=\"a\" style=\"edgeStyle=orthogonalEdgeStyle;\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e6\" edge=\"1\" parent=\"e1\" source=\"missing\" target=\"0\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>\
<mxCell id=\"v\" vertex=\"1\" parent=\"e2\" value=\"on an edge\"><mxGeometry relative=\"1\" as=\"geometry\"/></mxCell>";
    let outcome = run(&model(cells), Duration::from_secs(10));
    assert_eq!(outcome.pages, 1);
    assert_eq!(outcome.rasterised, 1);
}

/// Found by the `pipeline_cells` fuzz target: a single waypoint lying exactly on a
/// fixed end point emptied the hint list of the segment router, which then indexed
/// it (crates/routing/src/edge_style.rs).
#[test]
fn waypoint_on_a_fixed_end_point_does_not_panic() {
    for style in ["orthogonalEdgeStyle", "segmentEdgeStyle"] {
        for (wx, wy) in [(0, 0), (100, 50)] {
            let cells = format!(
                "<mxCell id=\"e\" edge=\"1\" parent=\"1\" style=\"edgeStyle={style};\"><mxGeometry relative=\"1\" as=\"geometry\"><Array as=\"points\"><mxPoint x=\"{wx}\" y=\"{wy}\"/></Array><mxPoint x=\"0\" y=\"0\" as=\"sourcePoint\"/><mxPoint x=\"100\" y=\"50\" as=\"targetPoint\"/></mxGeometry></mxCell>"
            );
            let outcome = run(&model(&cells), Duration::from_secs(10));
            assert_eq!(outcome.rasterised, 1);
        }
    }
}

#[test]
fn huge_and_non_finite_geometry_never_panics() {
    let numbers = [
        "1e308",
        "-1e308",
        "1.7976931348623157e308",
        "1e300",
        "-1e300",
        "1e18",
        "1e15",
        "NaN",
        "Infinity",
        "-Infinity",
        "5e-324",
        "-0",
        "1e999",
        "16384",
        "16385",
    ];
    for x in numbers {
        for w in numbers {
            let cells = format!(
                "<mxCell id=\"a\" value=\"A\" style=\"rounded=1;rotation={w};strokeWidth={w};arcSize={x};fontSize={w};spacing={x};\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{x}\" y=\"{w}\" width=\"{w}\" height=\"{x}\" as=\"geometry\"/></mxCell>\
<mxCell id=\"b\" style=\"ellipse;perimeterSpacing={w};\" vertex=\"1\" parent=\"a\"><mxGeometry x=\"{w}\" y=\"{x}\" width=\"80\" height=\"40\" relative=\"1\" as=\"geometry\"><mxPoint x=\"{x}\" y=\"{w}\" as=\"offset\"/></mxGeometry></mxCell>\
<mxCell id=\"c\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"80\" height=\"40\" as=\"geometry\"/></mxCell>\
<mxCell id=\"e\" style=\"edgeStyle=orthogonalEdgeStyle;rounded=1;jettySize={w};startSize={x};endSize={w};dashed=1;dashPattern={x} {w};exitX={x};entryY={w};\" edge=\"1\" parent=\"1\" source=\"b\" target=\"c\"><mxGeometry relative=\"1\" as=\"geometry\"><Array as=\"points\"><mxPoint x=\"{x}\" y=\"{w}\"/><mxPoint x=\"{w}\" y=\"{x}\"/></Array></mxGeometry></mxCell>\
<mxCell id=\"f\" style=\"edgeStyle=entityRelationEdgeStyle;curved=1;segment={x};\" edge=\"1\" parent=\"1\"><mxGeometry relative=\"1\" as=\"geometry\"><mxPoint x=\"{x}\" y=\"{w}\" as=\"sourcePoint\"/><mxPoint x=\"{w}\" y=\"{x}\" as=\"targetPoint\"/></mxGeometry></mxCell>"
            );
            run(&model(&cells), Duration::from_secs(10));
        }
    }
}

#[test]
fn oversized_pages_are_refused_not_allocated() {
    let cells = "<mxCell id=\"a\" vertex=\"1\" parent=\"1\"><mxGeometry width=\"16384\" height=\"10\" as=\"geometry\"/></mxCell>";
    let import = import_str(&model(cells)).unwrap();
    let scene = diagrove_scene::build(&import.document.pages[0], fonts());
    assert!(matches!(
        diagrove_render::to_png(&scene, PngOptions::default()),
        Err(RenderError::TooLarge { .. })
    ));
    // The SVG writer has no raster and still works.
    assert!(diagrove_render::to_svg(&scene).starts_with("<svg"));
}

#[test]
fn many_small_cells_with_duplicate_ids_are_handled() {
    let mut cells = String::new();
    for i in 0..5000 {
        cells.push_str(&format!(
            "<mxCell id=\"{}\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"{}\" width=\"4\" height=\"4\" as=\"geometry\"/></mxCell>",
            i % 50,
            i % 200
        ));
    }
    let import = import_str(&model(&cells)).unwrap();
    // Ids 0 and 1 collide with the root and the layer as well.
    assert_eq!(import.document.pages[0].elements().len(), 50);
    assert_eq!(import.warnings.len(), 4952);
    run(&model(&cells), Duration::from_secs(10));
}
