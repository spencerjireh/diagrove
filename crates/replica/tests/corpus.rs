//! Every corpus file goes through the editable model and comes back unchanged: the
//! plain document is equal field for field, and every page renders to the same
//! bytes (docs/specs/12-evals.md, editor stage).

use std::path::{Path, PathBuf};

use diagrove_render::PngOptions;
use diagrove_replica::Replica;
use diagrove_text::Fonts;

fn corpus_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = ["unit", "feature", "real", "judge"]
        .iter()
        .map(|t| root.join(t))
        .collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "drawio") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn every_corpus_file_survives_the_model() {
    let fonts = Fonts::bundled();
    let files = corpus_files();
    assert!(files.len() > 400, "corpus not found: {} files", files.len());
    let (mut pages, mut elements, mut pngs) = (0, 0, 0);
    let (mut imported, mut identical) = (0, 0);
    for (n, path) in files.iter().enumerate() {
        let bytes = std::fs::read(path).unwrap();
        let Ok(import) = diagrove_compat_drawio::import(&bytes) else {
            continue;
        };
        let original = import.document;
        let replica = Replica::from_document(&original, 1).unwrap();
        assert_eq!(replica.document(), &original, "{}", path.display());
        assert_eq!(replica.rebuilt_document(), original, "{}", path.display());
        let loaded = Replica::load(&replica.snapshot(), 2).unwrap();
        assert_eq!(
            loaded.document(),
            &original,
            "snapshot of {}",
            path.display()
        );
        let shallow = Replica::load(&replica.shallow_snapshot(), 3).unwrap();
        assert_eq!(
            shallow.document(),
            &original,
            "shallow snapshot of {}",
            path.display()
        );

        // The exporter reads the plain document: what it writes from a document
        // that went through the model is the file that came in.
        let written = diagrove_compat_drawio::export(loaded.document());
        assert_eq!(
            written,
            diagrove_compat_drawio::export(&original),
            "export of {}",
            path.display()
        );
        if written.as_bytes() == bytes.as_slice() {
            identical += 1;
        }
        imported += 1;

        for (before, after) in original.pages.iter().zip(&loaded.document().pages) {
            pages += 1;
            elements += before.elements().len();
            let a = diagrove_scene::build(before, &fonts);
            let b = diagrove_scene::build(after, &fonts);
            assert_eq!(
                diagrove_render::to_svg(&a),
                diagrove_render::to_svg(&b),
                "SVG of {}",
                path.display()
            );
            // Rasterising every page in a debug build is slow; the SVG check above
            // covers the whole display list, PNG bytes are compared on a sample.
            if n % 8 == 0 {
                let options = || PngOptions {
                    scale: 1.0,
                    background: None,
                };
                let pa = diagrove_render::to_png(&a, options()).ok();
                let pb = diagrove_render::to_png(&b, options()).ok();
                assert_eq!(pa, pb, "PNG of {}", path.display());
                pngs += 1;
            }
        }
    }
    println!(
        "{} files, {imported} imported, {pages} pages, {elements} elements round-tripped; \
         {identical} exported byte-identical to the source file; {pngs} pages compared as PNG",
        files.len()
    );
    assert_eq!(
        identical, imported,
        "export after the model differs from the source file"
    );
}

fn without_source_text(page: &diagrove_model::Page) -> Vec<diagrove_model::Element> {
    page.elements()
        .iter()
        .cloned()
        .map(|mut e| {
            e.passthrough.retain(|(k, _)| !k.starts_with('#'));
            e
        })
        .collect()
}

/// Edits made through the model reach the exported file: every corpus file is
/// edited (move, restyle, relabel, a new shape, a deletion), written with the
/// exporter and read back, and the elements read back are the edited ones.
#[test]
fn edits_survive_export_and_import() {
    use diagrove_geom::{Point, Rect};
    use diagrove_model::ElementKind;
    use diagrove_replica::{ElementInit, Op, Place, StyleValue};

    let (mut edited, mut ops) = (0, 0);
    for path in corpus_files() {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(import) = diagrove_compat_drawio::import(&bytes) else {
            continue;
        };
        let mut replica = Replica::from_document(&import.document, 1).unwrap();
        let Some(key) = replica.page_keys().next().map(str::to_owned) else {
            continue;
        };
        let page = replica.page(&key).unwrap();
        let shapes: Vec<(String, String, Point)> = page
            .elements()
            .iter()
            .filter(|e| e.kind == ElementKind::Shape)
            .filter_map(|e| {
                let g = e.geometry.as_ref().filter(|g| !g.relative)?;
                Some((e.id.clone(), e.parent.clone()?, Point::new(g.x, g.y)))
            })
            .collect();
        let Some((id, parent, at)) = shapes.first().cloned() else {
            continue;
        };
        let mut list = vec![
            Op::Move {
                page: key.clone(),
                id: id.clone(),
                to: Point::new(at.x + 10.0, at.y + 5.0),
            },
            Op::SetStyle {
                page: key.clone(),
                id: id.clone(),
                key: "fillColor".into(),
                value: StyleValue::Value("#ffcc00".into()),
            },
            Op::SetLabel {
                page: key.clone(),
                id: id.clone(),
                text: "edited <b>label</b> & more".into(),
            },
            Op::CreateElement {
                page: key.clone(),
                id: None,
                parent,
                place: Place::Top,
                init: Box::new(ElementInit::shape(
                    "rounded=1;html=1;",
                    "new",
                    Rect::new(5.0, 6.0, 70.0, 30.0),
                )),
            },
        ];
        if let Some((last, _, _)) = shapes.last().filter(|(last, _, _)| *last != id) {
            list.push(Op::DeleteElements {
                page: key.clone(),
                ids: vec![last.clone()],
                include_edges: false,
            });
        }
        for op in list {
            replica
                .apply(op.clone())
                .unwrap_or_else(|e| panic!("{}: {op:?}: {e}", path.display()));
            ops += 1;
        }
        let written = diagrove_compat_drawio::export(replica.document());
        let back = diagrove_compat_drawio::import(written.as_bytes())
            .unwrap_or_else(|e| panic!("{}: edited file does not import: {e:?}", path.display()))
            .document;
        assert_eq!(back.pages.len(), replica.document().pages.len());
        for (a, b) in replica.document().pages.iter().zip(&back.pages) {
            assert_eq!(
                without_source_text(a),
                without_source_text(b),
                "{}",
                path.display()
            );
        }
        edited += 1;
    }
    println!("{edited} files edited with {ops} operations, exported and read back");
    assert!(edited > 400);
}
