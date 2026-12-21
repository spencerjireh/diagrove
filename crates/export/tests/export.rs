//! Export of the corpus and of generated documents: the picture is the scene's,
//! the copy in an editable image imports to the exported diagram, and hostile
//! images are refused without harm.

use std::path::{Path, PathBuf};

use diagrove_compat_drawio::embed::{self, PngChunk};
use diagrove_compat_drawio::{import, import_str, ImportError, Source};
use diagrove_export::{diagram_copy, Embed, ExportError, Frame, Options};
use diagrove_model::{Document, Element, ElementKind, Geometry, Page};
use diagrove_text::Fonts;
use proptest::prelude::*;

fn corpus_files(tiers: &[&str]) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut files = Vec::new();
    for tier in tiers {
        let Ok(dir) = std::fs::read_dir(root.join(tier)) else {
            continue;
        };
        for entry in dir.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "drawio") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// An element without the source text kept for export (`#` entries), which is
/// written from the fields and may differ in spelling after a conversion.
fn semantic(e: &Element) -> Element {
    let mut e = e.clone();
    e.passthrough.retain(|(k, _)| !k.starts_with('#'));
    e
}

fn same_pages(a: &[Page], b: &[Page]) -> Result<(), String> {
    if a.len() != b.len() {
        return Err(format!("{} vs {} pages", a.len(), b.len()));
    }
    for (pa, pb) in a.iter().zip(b) {
        if pa.id != pb.id || pa.name != pb.name || pa.settings != pb.settings {
            return Err(format!(
                "page {:?} differs in id, name or settings",
                pa.name
            ));
        }
        let ea: Vec<Element> = pa.elements().iter().map(semantic).collect();
        let eb: Vec<Element> = pb.elements().iter().map(semantic).collect();
        if ea != eb {
            let at = ea.iter().zip(&eb).position(|(x, y)| x != y);
            return Err(format!(
                "page {:?}: cells differ ({} vs {}, first at {at:?})",
                pa.name,
                ea.len(),
                eb.len()
            ));
        }
    }
    Ok(())
}

fn editable() -> Options {
    Options {
        embed: Some(Embed::default()),
        ..Options::default()
    }
}

#[test]
fn editable_images_of_the_corpus_import_as_the_diagram() {
    let fonts = Fonts::bundled();
    let files = corpus_files(&["unit", "feature", "real"]);
    assert!(!files.is_empty(), "no corpus files found");
    let mut checked = 0;
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(source) = import(&bytes) else { continue };
        let doc = source.document;
        let options = editable();
        match diagrove_export::png(&doc, 0, &fonts, &options) {
            Ok(png) => {
                let back = import(&png).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                assert_eq!(back.source, Source::Png);
                same_pages(&doc.pages, &back.document.pages)
                    .unwrap_or_else(|e| panic!("{} (PNG): {e}", path.display()));
            }
            Err(ExportError::Empty) => {}
            Err(e) => panic!("{}: {e}", path.display()),
        }
        match diagrove_export::svg(&doc, 0, &fonts, &options) {
            Ok(svg) => {
                let back = import_str(&svg).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                assert_eq!(back.source, Source::Svg);
                same_pages(&doc.pages, &back.document.pages)
                    .unwrap_or_else(|e| panic!("{} (SVG): {e}", path.display()));
                roxmltree::Document::parse_with_options(
                    &svg,
                    roxmltree::ParsingOptions {
                        allow_dtd: true,
                        ..Default::default()
                    },
                )
                .unwrap_or_else(|e| panic!("{}: SVG not well-formed: {e}", path.display()));
            }
            Err(ExportError::Empty) => {}
            Err(e) => panic!("{}: {e}", path.display()),
        }
        checked += 1;
    }
    assert!(checked > 100, "only {checked} files checked");
}

#[test]
fn cli_frame_equals_render_at_default_options() {
    let fonts = Fonts::bundled();
    for path in corpus_files(&["feature", "real"]) {
        let doc = import(&std::fs::read(&path).unwrap()).unwrap().document;
        for (i, page) in doc.pages.iter().enumerate() {
            let scene = diagrove_scene::build(page, &fonts);
            let Ok(expected) = diagrove_render::to_png(&scene, Default::default()) else {
                continue;
            };
            let options = Options {
                frame: Frame::Cli,
                transparent: true,
                ..Options::default()
            };
            let png = diagrove_export::png(&doc, i, &fonts, &options).unwrap();
            assert_eq!(png, expected, "{} page {}", path.display(), i + 1);
        }
    }
}

fn shape(id: &str, parent: &str, x: f64, y: f64, label: &str) -> Element {
    Element {
        id: id.into(),
        parent: Some(parent.into()),
        kind: ElementKind::Shape,
        label: label.into(),
        style: diagrove_style::Style::parse("rounded=0;whiteSpace=wrap;html=1;"),
        geometry: Some(Geometry {
            x,
            y,
            width: 120.0,
            height: 60.0,
            ..Geometry::default()
        }),
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

fn structural(id: &str, parent: Option<&str>) -> Element {
    Element {
        id: id.into(),
        parent: parent.map(Into::into),
        kind: ElementKind::Structural,
        label: String::new(),
        style: diagrove_style::Style::parse(""),
        geometry: None,
        source: None,
        target: None,
        visible: true,
        connectable: true,
        collapsed: false,
        metadata: Vec::new(),
        passthrough: Vec::new(),
    }
}

/// Two pages; page 1 holds `labels` as shapes in a row plus a group with a child.
fn document(labels: &[String]) -> Document {
    let mut doc = Document::default();
    let mut p1 = Page::new("p1".into(), "First page".into());
    p1.root = Some("0".into());
    p1.push(structural("0", None));
    p1.push(structural("1", Some("0")));
    for (i, label) in labels.iter().enumerate() {
        p1.push(shape(
            &format!("s{i}"),
            "1",
            20.0 + 150.0 * i as f64,
            40.0,
            label,
        ));
    }
    p1.push(shape("g", "1", 40.0, 200.0, "group"));
    p1.push(shape("c", "g", 10.0, 10.0, "child"));
    let mut p2 = Page::new("p2".into(), "Second".into());
    p2.root = Some("0".into());
    p2.push(structural("0", None));
    p2.push(structural("1", Some("0")));
    p2.push(shape("t", "1", 0.0, 0.0, "two"));
    doc.pages = vec![p1, p2];
    doc
}

#[test]
fn copy_attributes_follow_draw_io() {
    let mut doc = document(&["a".into()]);
    doc.passthrough = vec![
        ("host".into(), "Electron".into()),
        ("modified".into(), "2026-01-01".into()),
        ("agent".into(), "x".into()),
        ("version".into(), "29".into()),
        ("etag".into(), "e".into()),
        ("pages".into(), "7".into()),
        ("type".into(), "device".into()),
        ("scale".into(), "4".into()),
    ];
    let options = Options {
        scale: 1.5,
        border: 10.0,
        ..editable()
    };
    let xml = diagram_copy(&doc, 0, &options).unwrap();
    let tree = roxmltree::Document::parse(&xml).unwrap();
    let root = tree.root_element();
    let attrs: Vec<(&str, &str)> = root.attributes().map(|a| (a.name(), a.value())).collect();
    assert_eq!(
        attrs,
        vec![
            ("host", "diagrove"),
            ("agent", "x"),
            ("scale", "1.5"),
            ("pages", "2"),
            ("border", "10"),
        ]
    );
    assert_eq!(
        diagrove_export::file_properties(&import_str(&xml).unwrap().document),
        (1.5, 10.0)
    );
    // Every page is inline.
    assert_eq!(
        root.children()
            .filter(|n| n.has_tag_name("diagram"))
            .count(),
        2
    );
    assert!(root
        .descendants()
        .filter(|n| n.has_tag_name("diagram"))
        .all(|d| d.children().any(|c| c.has_tag_name("mxGraphModel"))));
}

#[test]
fn current_page_and_selection_copies() {
    let fonts = Fonts::bundled();
    let doc = document(&["a".into(), "b".into()]);
    let one = Options {
        embed: Some(Embed {
            all_pages: false,
            ..Embed::default()
        }),
        ..Options::default()
    };
    let png = diagrove_export::png(&doc, 1, &fonts, &one).unwrap();
    let back = import(&png).unwrap().document;
    same_pages(&doc.pages[1..], &back.pages).unwrap();

    let sel = Options {
        selection: Some(vec!["s1".into(), "g".into(), "c".into()]),
        ..editable()
    };
    let svg = diagrove_export::svg(&doc, 0, &fonts, &sel).unwrap();
    let back = import_str(&svg).unwrap().document;
    assert_eq!(back.pages.len(), 1);
    let page = &back.pages[0];
    assert_eq!(page.name, "Page-1");
    assert_eq!(page.id.len(), 20);
    // Root, layer, then s1, g and c (c below g, copied once) with new IDs.
    let labels: Vec<&str> = page.elements().iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["", "", "b", "group", "child"]);
    let child = &page.elements()[4];
    assert_eq!(
        child.parent.as_deref(),
        Some(page.elements()[3].id.as_str())
    );

    // The picture is cropped to the selection.
    let all = diagrove_export::png(&doc, 0, &fonts, &Options::default()).unwrap();
    let cropped = diagrove_export::png(
        &doc,
        0,
        &fonts,
        &Options {
            selection: Some(vec!["s1".into()]),
            ..Options::default()
        },
    )
    .unwrap();
    let size = |png: &[u8]| {
        image::load_from_memory(png)
            .unwrap()
            .into_rgba8()
            .dimensions()
    };
    // The shape's stroke grows it by half a pixel each side, and draw.io adds the
    // half-pixel offset odd strokes are drawn with.
    assert_eq!(size(&cropped), (122, 62));
    assert!(size(&all).0 > 122);
    let uncropped = diagrove_export::png(
        &doc,
        0,
        &fonts,
        &Options {
            selection: Some(vec!["s1".into()]),
            crop: false,
            ..Options::default()
        },
    )
    .unwrap();
    // The diagram's bounds; only the painted cells add their stroke offset.
    let (uw, uh) = size(&uncropped);
    let (aw, ah) = size(&all);
    assert!(
        aw - uw <= 1 && ah - uh <= 1 && uw > 122,
        "{uw}x{uh} vs {aw}x{ah}"
    );

    assert_eq!(
        diagrove_export::png(
            &doc,
            0,
            &fonts,
            &Options {
                selection: Some(vec!["nope".into()]),
                ..Options::default()
            }
        ),
        Err(ExportError::UnknownCell("nope".into()))
    );
    assert_eq!(
        diagrove_export::png(&doc, 5, &fonts, &Options::default()),
        Err(ExportError::NoPage { page: 6, count: 2 })
    );
}

#[test]
fn background_border_shadow_grid() {
    let fonts = Fonts::bundled();
    let doc = document(&["a".into()]);
    let png = |o: Options| {
        image::load_from_memory(&diagrove_export::png(&doc, 1, &fonts, &o).unwrap())
            .unwrap()
            .into_rgba8()
    };
    // Page 2: one 120 x 60 shape at the origin, stroke 1.
    let plain = png(Options::default());
    assert_eq!(plain.dimensions(), (122, 62));
    assert_eq!(plain.get_pixel(0, 61).0, [255, 255, 255, 255]);
    let clear = png(Options {
        transparent: true,
        ..Options::default()
    });
    assert_eq!(clear.get_pixel(121, 0).0[3], 0);
    let bordered = png(Options {
        border: 10.0,
        scale: 2.0,
        ..Options::default()
    });
    assert_eq!(bordered.dimensions(), (284, 164));
    let shadowed = png(Options {
        shadow: Some(true),
        ..Options::default()
    });
    assert_eq!(shadowed.dimensions(), (133, 73));
    // The shadow falls right and below the shape, in its colour.
    let p = shadowed.get_pixel(122, 30).0;
    assert!(p[2] > p[0] && p[0] < 250, "{p:?}");
    let grid = png(Options {
        grid: true,
        border: 20.0,
        ..Options::default()
    });
    // Page x = 0 is pixel 20, where a major grid line runs; between lines the
    // background shows.
    assert_ne!(grid.get_pixel(20, 5).0, [255, 255, 255, 255]);
    assert_eq!(grid.get_pixel(25, 5).0, [255, 255, 255, 255]);
    let svg = diagrove_export::svg(
        &doc,
        1,
        &fonts,
        &Options {
            grid: true,
            shadow: Some(true),
            ..Options::default()
        },
    )
    .unwrap();
    assert!(svg.contains("drop-shadow(3px 3px 1.7px"));
    assert!(svg.contains("-grid\" patternUnits=\"userSpaceOnUse\" width=\"40\""));
    assert!(svg.contains("width=\"128px\" height=\"68px\""));
}

#[test]
fn every_page_in_one_svg() {
    let fonts = Fonts::bundled();
    let doc = document(&["a".into()]);
    let svg = diagrove_export::svg(
        &doc,
        1,
        &fonts,
        &Options {
            all_pages: true,
            ..editable()
        },
    )
    .unwrap();
    let tree = roxmltree::Document::parse_with_options(
        &svg,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .unwrap();
    let views: Vec<&str> = tree
        .descendants()
        .filter(|n| n.has_tag_name("view"))
        .filter_map(|n| n.attribute("id"))
        .collect();
    assert_eq!(views, ["First-page", "p1", "Second", "p2"]);
    let pages: Vec<&str> = tree
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("svg"))
        .filter_map(|n| n.attribute("class"))
        .collect();
    assert_eq!(pages, ["gePage0", "gePage1"]);
    assert!(svg.contains(">svg:not(.gePage1){display:none;}"));
    same_pages(&doc.pages, &import_str(&svg).unwrap().document.pages).unwrap();
}

#[test]
fn images_without_a_diagram_are_refused() {
    let fonts = Fonts::bundled();
    let doc = document(&["a".into()]);
    let png = diagrove_export::png(&doc, 0, &fonts, &Options::default()).unwrap();
    assert!(matches!(import(&png), Err(ImportError::NoDiagram)));
    let svg = diagrove_export::svg(&doc, 0, &fonts, &Options::default()).unwrap();
    assert!(matches!(import_str(&svg), Err(ImportError::NoDiagram)));
    // An SVG whose document type has an internal subset is not read as a diagram.
    let hostile = "<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY a \"aaaa\">]>\
         <svg content=\"&a;\"/>";
    assert!(import_str(hostile).is_err());
    // A deflate bomb in a zTXt chunk stops at the limit.
    let zeros = vec![b'a'; 80 * 1024 * 1024];
    let mut data = b"mxfile\0\0".to_vec();
    {
        use std::io::Write;
        let mut z = flate2_zlib(&zeros);
        data.append(&mut z);
        let _ = std::io::sink().write_all(&data);
    }
    let bomb = insert_chunk(&png, b"zTXt", &data);
    assert!(matches!(
        import(&bomb),
        Err(ImportError::Embedded(embed::EmbedError::TooLarge))
    ));
}

fn flate2_zlib(bytes: &[u8]) -> Vec<u8> {
    // The export crate does not depend on flate2; a stored zlib stream is enough:
    // header, then stored blocks of at most 65535 bytes, then Adler-32.
    let mut out = vec![0x78, 0x01];
    let mut chunks = bytes.chunks(65_535).peekable();
    while let Some(chunk) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        let len = chunk.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in bytes {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

/// `png` with a chunk added right after IHDR (CRC left zero; readers ignore it).
fn insert_chunk(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let at = 8 + 25;
    let mut out = png[..at].to_vec();
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&png[at..]);
    out
}

/// Right-to-left labels with spaces render and survive both image forms.
/// Regression: the minimal input `"\u{10eab} 0"` (Yezidi, right to left) made
/// the text painter slice a word backwards and panic.
#[test]
fn right_to_left_labels_render() {
    let labels: Vec<String> = [
        "\u{10eab} 0",
        "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}",
        "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{628}\u{627}\u{644}\u{639}\u{627}\u{644}\u{645}",
        "abc \u{5e9}\u{5dc}\u{5d5}\u{5dd} 12 def",
        "\u{5d0}\u{5b8} \u{5d1}",
    ]
    .map(str::to_owned)
    .to_vec();
    let fonts = Fonts::bundled();
    let doc = document(&labels);
    let options = Options {
        embed: Some(Embed::default()),
        ..Options::default()
    };
    let png = diagrove_export::png(&doc, 0, &fonts, &options).unwrap();
    let original = import_str(&diagram_copy(&doc, 0, &options).unwrap())
        .unwrap()
        .document;
    let back = import(&png).unwrap().document;
    assert_eq!(same_pages(&original.pages, &back.pages), Ok(()));
    let svg = diagrove_export::svg(&doc, 0, &fonts, &options).unwrap();
    let back = import_str(&svg).unwrap().document;
    assert_eq!(same_pages(&original.pages, &back.pages), Ok(()));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any labels survive the trip through either image form.
    #[test]
    fn labels_survive_editable_images(
        labels in proptest::collection::vec("\\PC{0,12}|[<>&\"'%+ \\n\\t]{0,6}", 1..4),
        compressed in any::<bool>(),
    ) {
        let fonts = Fonts::bundled();
        let doc = document(&labels);
        let options = Options {
            embed: Some(Embed {
                chunk: if compressed { PngChunk::Compressed } else { PngChunk::Text },
                ..Embed::default()
            }),
            ..Options::default()
        };
        let png = diagrove_export::png(&doc, 0, &fonts, &options).unwrap();
        let back = import(&png).unwrap().document;
        let original = import_str(&diagram_copy(&doc, 0, &options).unwrap()).unwrap().document;
        prop_assert_eq!(same_pages(&original.pages, &back.pages), Ok(()));
        let svg = diagrove_export::svg(&doc, 0, &fonts, &options).unwrap();
        let back = import_str(&svg).unwrap().document;
        prop_assert_eq!(same_pages(&original.pages, &back.pages), Ok(()));
    }

    /// Text written into a PNG chunk reads back, in both chunk kinds.
    #[test]
    fn chunk_text_round_trips(rest in "\\PC{0,200}", compressed in any::<bool>()) {
        // File XML starts with '<': draw.io URL-decodes only text that then
        // starts with '%'.
        let text = format!("<{rest}");
        let fonts = Fonts::bundled();
        let png = diagrove_export::png(&document(&[]), 1, &fonts, &Options::default()).unwrap();
        let kind = if compressed { PngChunk::Compressed } else { PngChunk::Text };
        let with = embed::write_png_diagram(&png, &text, kind).unwrap();
        let read = embed::png_diagram(&with).unwrap();
        prop_assert_eq!(read.as_deref(), Some(text.as_str()));
        // The image still decodes to the same pixels.
        let a = image::load_from_memory(&png).unwrap().into_rgba8();
        let b = image::load_from_memory(&with).unwrap().into_rgba8();
        prop_assert_eq!(a, b);
    }

    /// Damaged and random images never panic.
    #[test]
    fn damaged_images_do_not_panic(
        cut in 0usize..400,
        flip in proptest::collection::vec((0usize..400, any::<u8>()), 0..8),
        random in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let fonts = Fonts::bundled();
        let png = diagrove_export::png(&document(&["x".into()]), 0, &fonts, &editable()).unwrap();
        let mut bad = png.clone();
        for (at, v) in flip {
            if let Some(b) = bad.get_mut(at) {
                *b = v;
            }
        }
        bad.truncate(cut.min(bad.len()));
        let _ = import(&bad);
        let _ = embed::png_diagram(&bad);
        let mut fake = embed::PNG_SIGNATURE.to_vec();
        fake.extend(random);
        let _ = import(&fake);
    }

    /// The frame never panics and stays within limits for any finite option.
    #[test]
    fn options_are_checked(scale in -2.0f64..8.0, border in -5.0f64..50.0, dialog in any::<bool>()) {
        let fonts = Fonts::bundled();
        let doc = document(&["x".into()]);
        let options = Options {
            scale,
            border,
            frame: if dialog { Frame::Dialog } else { Frame::Cli },
            ..Options::default()
        };
        match diagrove_export::png(&doc, 0, &fonts, &options) {
            Ok(png) => prop_assert!(scale > 0.0 && border >= 0.0 && embed::is_png(&png)),
            Err(ExportError::BadScale) => prop_assert!(scale <= 0.0),
            Err(ExportError::BadBorder) => prop_assert!(border < 0.0),
            Err(e) => prop_assert!(false, "{}", e),
        }
    }
}
