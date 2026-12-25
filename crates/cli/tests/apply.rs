//! `diagrove apply`: operations from a JSON file, through the replica, to a file.

#[path = "../../replica/tests/common/mod.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use diagrove_geom::{Point, Rect};
use diagrove_model::{Document, ElementKind, PageSettings};
use diagrove_replica::{ElementInit, End, Flag, Op, Place, Replica, StyleValue};
use proptest::prelude::*;

static RUN: AtomicUsize = AtomicUsize::new(0);

struct Outcome {
    code: Option<i32>,
    stderr: String,
    /// The output file, if one was written.
    output: Option<Vec<u8>>,
}

/// Runs `diagrove apply` on `input` with `ops` as the operations file's text.
fn apply_text(input: &[u8], ops: &str, extra: &[&str]) -> Outcome {
    let dir = std::env::temp_dir().join(format!(
        "diagrove-apply-{}-{}",
        std::process::id(),
        RUN.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (file, list, out) = (
        dir.join("in.drawio"),
        dir.join("ops.json"),
        dir.join("out.drawio"),
    );
    fs::write(&file, input).unwrap();
    fs::write(&list, ops).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .arg("apply")
        .arg(&file)
        .arg("--ops")
        .arg(&list)
        .arg("-o")
        .arg(&out)
        .args(extra)
        .output()
        .unwrap();
    let outcome = Outcome {
        code: run.status.code(),
        stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
        output: fs::read(&out).ok(),
    };
    let _ = fs::remove_dir_all(&dir);
    outcome
}

fn apply(input: &[u8], ops: &[Op], extra: &[&str]) -> Outcome {
    apply_text(input, &serde_json::to_string(ops).unwrap(), extra)
}

/// The document without the source text the importer keeps for the exporter
/// (passthrough keys starting with `#`, DC5): an edited element is written anew,
/// so its source text differs from the one it was read with.
fn without_source_text(document: &Document) -> Document {
    let mut d = document.clone();
    d.passthrough.retain(|(k, _)| !k.starts_with('#'));
    for page in &mut d.pages {
        page.passthrough.retain(|(k, _)| !k.starts_with('#'));
        let elements = page
            .elements()
            .iter()
            .cloned()
            .map(|mut e| {
                e.passthrough.retain(|(k, _)| !k.starts_with('#'));
                e
            })
            .collect();
        page.replace_elements(elements);
    }
    d
}

/// The file the command wrote re-imports to the document `replica` holds.
#[track_caller]
fn assert_output_is(outcome: &Outcome, replica: &Replica, context: &str) {
    assert_eq!(outcome.code, Some(0), "{context}: {}", outcome.stderr);
    let bytes = outcome.output.as_ref().expect("an output file");
    let back = diagrove_compat_drawio::import(bytes)
        .unwrap_or_else(|e| panic!("{context}: the output does not import: {e}"));
    common::same(
        &without_source_text(&back.document),
        &without_source_text(replica.document()),
        context,
    );
    // And the export of what was read back is the file itself.
    assert_eq!(
        diagrove_compat_drawio::export(&back.document).as_bytes(),
        &bytes[..],
        "{context}: the output is not a fixed point of import and export"
    );
}

fn corpus_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    let mut files = Vec::new();
    for tier in ["unit", "feature", "real"] {
        let Ok(entries) = fs::read_dir(root.join(tier)) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "drawio") {
                files.push(path);
            }
        }
    }
    files.sort();
    assert!(files.len() > 100, "the corpus is present");
    files
}

fn variant(op: &Op) -> String {
    let value = serde_json::to_value(op).unwrap();
    value.as_object().unwrap().keys().next().unwrap().clone()
}

/// A script that uses every operation on the first page of `replica`, or `None`
/// when the page has no layer with two plain shapes to work on.
fn every_operation(replica: &Replica) -> Option<Vec<Op>> {
    let key = replica.page_keys().next()?.to_owned();
    let page = replica.page(&key)?;
    let root = page.root.clone()?;
    let layer = page.layers().first()?.id.clone();
    let plain: Vec<&diagrove_model::Element> = page
        .elements()
        .iter()
        .filter(|e| {
            e.kind == ElementKind::Shape
                && e.parent.as_deref() == Some(layer.as_str())
                && e.geometry.as_ref().is_some_and(|g| !g.relative)
        })
        .collect();
    let (a, b) = (plain.first()?.id.clone(), plain.get(1)?.id.clone());
    let _ = root;
    let k = || key.clone();
    let s = |id: &str| id.to_owned();
    let shape = |id: &str, x: f64| Op::CreateElement {
        page: k(),
        id: Some(s(id)),
        parent: layer.clone(),
        place: Place::Top,
        init: Box::new(ElementInit::shape(
            "rounded=1;whiteSpace=wrap;html=1;",
            id,
            Rect::new(x, -300.0, 120.0, 60.0),
        )),
    };
    let mut label = ElementInit::shape("edgeLabel;html=1;align=center;", "yes", Rect::default());
    label.geometry.as_mut().unwrap().relative = true;
    label.connectable = false;
    Some(vec![
        shape("t-n1", 0.0),
        shape("t-n2", 200.0),
        shape("t-n3", 400.0),
        Op::CreateElement {
            page: k(),
            id: Some(s("t-e1")),
            parent: layer.clone(),
            place: Place::Above(s("t-n1")),
            init: Box::new(ElementInit::edge(
                "edgeStyle=orthogonalEdgeStyle;html=1;",
                Some("t-n1"),
                Some("t-n2"),
            )),
        },
        Op::CreateElement {
            page: k(),
            id: Some(s("t-e1-label")),
            parent: s("t-e1"),
            place: Place::Top,
            init: Box::new(label),
        },
        // A generated ID: the first one this replica hands out.
        Op::CreateElement {
            page: k(),
            id: None,
            parent: layer.clone(),
            place: Place::Bottom,
            init: Box::new(ElementInit::shape(
                "ellipse;html=1;",
                "generated",
                Rect::new(600.0, -300.0, 80.0, 80.0),
            )),
        },
        Op::Move {
            page: k(),
            id: a.clone(),
            to: Point::new(12.5, -34.0),
        },
        Op::Resize {
            page: k(),
            id: b.clone(),
            to: Rect::new(300.0, 420.0, 141.0, 77.5),
        },
        Op::Rotate {
            page: k(),
            id: a.clone(),
            degrees: 30.0,
        },
        Op::SetOffset {
            page: k(),
            id: s("t-e1-label"),
            offset: Some(Point::new(4.0, -12.0)),
        },
        Op::SetStyle {
            page: k(),
            id: a.clone(),
            key: s("fillColor"),
            value: StyleValue::Value(s("#ffcc00")),
        },
        Op::SetStyle {
            page: k(),
            id: s("t-n3"),
            key: s("ellipse"),
            value: StyleValue::Token,
        },
        Op::SetStyle {
            page: k(),
            id: s("t-n3"),
            key: s("rounded"),
            value: StyleValue::Unset,
        },
        Op::ReplaceStyle {
            page: k(),
            id: s("t-n2"),
            style: s("rhombus;whiteSpace=wrap;html=1;"),
        },
        Op::SetLabel {
            page: k(),
            id: a.clone(),
            text: s("edited <b>label</b> & \"more\"\nline two"),
        },
        Op::SpliceLabel {
            page: k(),
            id: s("t-n1"),
            at: 1,
            delete: 2,
            insert: s("-é<i>x</i>"),
        },
        Op::SetTerminal {
            page: k(),
            edge: s("t-e1"),
            end: End::Target,
            terminal: Some(s("t-n3")),
            point: None,
        },
        Op::SetTerminal {
            page: k(),
            edge: s("t-e1"),
            end: End::Source,
            terminal: None,
            point: Some(Point::new(-40.0, -260.0)),
        },
        Op::SetWaypoints {
            page: k(),
            edge: s("t-e1"),
            points: vec![Point::new(100.0, -200.0), Point::new(350.5, -200.0)],
        },
        Op::Group {
            page: k(),
            ids: vec![s("t-n1"), s("t-n2")],
            group_id: Some(s("t-g")),
            style: s("group"),
        },
        Op::Reparent {
            page: k(),
            id: s("t-n3"),
            parent: s("t-g"),
            place: Place::Bottom,
            keep_position: true,
        },
        Op::Reorder {
            page: k(),
            id: s("t-n3"),
            place: Place::Above(s("t-n1")),
        },
        Op::SetFlag {
            page: k(),
            id: s("t-n2"),
            flag: Flag::Visible,
            value: false,
        },
        Op::SetFlag {
            page: k(),
            id: s("t-g"),
            flag: Flag::Collapsed,
            value: true,
        },
        Op::SetFlag {
            page: k(),
            id: s("t-n1"),
            flag: Flag::Connectable,
            value: false,
        },
        Op::SetProperty {
            page: k(),
            id: a.clone(),
            key: s("owner"),
            value: Some(s("team <a> & \"b\"")),
        },
        Op::SetProperty {
            page: k(),
            id: s("t-n1"),
            key: s("note"),
            value: Some(s("x")),
        },
        Op::SetProperty {
            page: k(),
            id: s("t-n1"),
            key: s("note"),
            value: None,
        },
        Op::AddLayer {
            page: k(),
            id: Some(s("t-layer")),
            name: s("Notes"),
        },
        Op::AddLayer {
            page: k(),
            id: Some(s("t-layer2")),
            name: s("Scratch"),
        },
        Op::Reparent {
            page: k(),
            id: b.clone(),
            parent: s("t-layer"),
            place: Place::Top,
            keep_position: false,
        },
        Op::RemoveLayer {
            page: k(),
            id: s("t-layer2"),
        },
        Op::Ungroup {
            page: k(),
            id: s("t-g"),
        },
        Op::DeleteElements {
            page: k(),
            ids: vec![s("t-n2")],
            include_edges: false,
        },
        Op::AddPage {
            key: Some(s("t-page")),
            name: s("Added"),
            index: 0,
        },
        Op::AddPage {
            key: Some(s("t-page2")),
            name: s("Dropped"),
            index: 99,
        },
        Op::CreateElement {
            page: s("t-page"),
            id: Some(s("only")),
            parent: s("1"),
            place: Place::Top,
            init: Box::new(ElementInit::shape(
                "whiteSpace=wrap;html=1;",
                "on the new page",
                Rect::new(40.0, 40.0, 160.0, 60.0),
            )),
        },
        Op::RemovePage { page: s("t-page2") },
        Op::RenamePage {
            page: k(),
            name: s("Renamed & \"quoted\""),
        },
        Op::MovePage {
            page: s("t-page"),
            index: 99,
        },
        Op::SetPageSettings {
            page: k(),
            settings: PageSettings {
                page_width: Some(1169.0),
                page_height: Some(827.0),
                background: Some(s("#f5f5f5")),
                grid: false,
                shadow: true,
                math: false,
            },
        },
        // A live Mermaid block, then its shapes made real (06, "Detach").
        Op::CreateElement {
            page: k(),
            id: Some(s("t-block")),
            parent: layer.clone(),
            place: Place::Top,
            init: Box::new(ElementInit {
                properties: vec![(s("mermaid"), s("block"))],
                ..ElementInit::shape(
                    "fillColor=none;strokeColor=none;",
                    "flowchart LR\n    subgraph g [Group]\n    a[One] --> b{Two}\n    end\n    b -->|go| c((Three))",
                    Rect::new(0.0, -700.0, 300.0, 240.0),
                )
            }),
        },
        Op::Detach {
            page: k(),
            id: s("t-block"),
        },
    ])
}

#[test]
fn every_operation_on_corpus_files() {
    let (mut files, mut total) = (0, 0);
    let mut seen = std::collections::BTreeSet::new();
    for path in corpus_files() {
        let bytes = fs::read(&path).unwrap();
        let Ok(import) = diagrove_compat_drawio::import(&bytes) else {
            continue;
        };
        let mut replica = Replica::from_document(&import.document, 1).unwrap();
        let Some(ops) = every_operation(&replica) else {
            continue;
        };
        for op in &ops {
            replica
                .apply(op.clone())
                .unwrap_or_else(|e| panic!("{}: {op:?}: {e}", path.display()));
            seen.insert(variant(op));
        }
        let outcome = apply(&bytes, &ops, &[]);
        assert_output_is(&outcome, &replica, &path.display().to_string());
        files += 1;
        total += ops.len();
    }
    assert_eq!(seen.len(), 26, "every operation is used: {seen:?}");
    assert!(files >= 60, "only {files} corpus files were edited");
    println!("{total} operations applied through the command on {files} files");
}

#[test]
fn an_empty_list_writes_the_input_back_byte_for_byte() {
    let mut files = 0;
    for path in corpus_files() {
        let bytes = fs::read(&path).unwrap();
        if diagrove_compat_drawio::import(&bytes).is_err() {
            continue;
        }
        let outcome = apply(&bytes, &[], &[]);
        assert_eq!(outcome.code, Some(0), "{}", path.display());
        assert!(
            outcome.output.as_deref() == Some(&bytes[..]),
            "{} changed",
            path.display()
        );
        files += 1;
    }
    assert!(files > 100);
}

const TWO_PAGES: &str = "<mxfile><diagram id=\"first\" name=\"One\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" value=\"A\" style=\"rounded=0;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"10\" y=\"10\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell></root></mxGraphModel></diagram><diagram id=\"second\" name=\"Two\"><mxGraphModel><root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><mxCell id=\"a\" value=\"B\" style=\"rounded=0;html=1;\" vertex=\"1\" parent=\"1\"><mxGeometry x=\"10\" y=\"10\" width=\"80\" height=\"40\" as=\"geometry\"/></mxCell></root></mxGraphModel></diagram></mxfile>";

fn labels(bytes: &[u8]) -> Vec<String> {
    let import = diagrove_compat_drawio::import(bytes).unwrap();
    import
        .document
        .pages
        .iter()
        .map(|p| p.get("a").unwrap().label.clone())
        .collect()
}

#[test]
fn a_refused_operation_writes_nothing_and_exits_with_2() {
    let ops = r#"[
        {"SetLabel": {"page": "first", "id": "a", "text": "changed"}},
        {"Move": {"page": "first", "id": "missing", "to": {"x": 1, "y": 2}}}
    ]"#;
    let outcome = apply_text(TWO_PAGES.as_bytes(), ops, &[]);
    assert_eq!(outcome.code, Some(2));
    assert!(outcome.output.is_none(), "nothing is written");
    assert!(
        outcome
            .stderr
            .contains("error: operation 1 (Move) refused: no element \"missing\""),
        "{}",
        outcome.stderr
    );

    // An unknown page names the keys there are.
    let ops = r#"[{"RenamePage": {"page": "nope", "name": "x"}}]"#;
    let outcome = apply_text(TWO_PAGES.as_bytes(), ops, &[]);
    assert_eq!(outcome.code, Some(2));
    assert!(outcome.output.is_none());
    assert!(
        outcome.stderr.contains("no page \"nope\"") && outcome.stderr.contains("\"second\""),
        "{}",
        outcome.stderr
    );
}

#[test]
fn malformed_input_exits_with_1() {
    for ops in [
        "not json",
        "{}",
        r#"[{"Teleport": {}}]"#,
        r#"[{"Move": {"page": "first", "id": "a", "to": {"x": 1, "y": 2}, "extra": true}}]"#,
    ] {
        let outcome = apply_text(TWO_PAGES.as_bytes(), ops, &[]);
        assert_eq!(outcome.code, Some(1), "{ops}");
        assert!(outcome.output.is_none(), "{ops}");
        assert!(outcome.stderr.contains("ops.json"), "{}", outcome.stderr);
    }
    let outcome = apply_text(b"<svg/>", "[]", &[]);
    assert_eq!(outcome.code, Some(1));
    assert!(outcome.output.is_none());
}

#[test]
fn page_fields_are_keys_unless_a_page_number_is_given() {
    let ops = r#"[{"SetLabel": {"page": "second", "id": "a", "text": "changed"}}]"#;
    let by_key = apply_text(TWO_PAGES.as_bytes(), ops, &[]);
    assert_eq!(labels(&by_key.output.unwrap()), ["A", "changed"]);

    // With --page the field is replaced, whatever it says.
    let first = apply_text(TWO_PAGES.as_bytes(), ops, &["--page", "1"]);
    assert_eq!(labels(&first.output.unwrap()), ["changed", "B"]);
    let ops = r#"[{"SetLabel": {"page": "", "id": "a", "text": "changed"}}]"#;
    let second = apply_text(TWO_PAGES.as_bytes(), ops, &["--page", "2"]);
    assert_eq!(labels(&second.output.unwrap()), ["A", "changed"]);

    // The number is a page of the input, also after the pages moved.
    let ops = r#"[
        {"MovePage": {"page": "", "index": 1}},
        {"AddPage": {"key": "new", "name": "New", "index": 0}},
        {"SetLabel": {"page": "", "id": "a", "text": "changed"}}
    ]"#;
    let moved = apply_text(TWO_PAGES.as_bytes(), ops, &["--page", "1"]);
    let import = diagrove_compat_drawio::import(&moved.output.unwrap()).unwrap();
    let names: Vec<&str> = import
        .document
        .pages
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["New", "Two", "One"]);
    assert_eq!(import.document.pages[2].get("a").unwrap().label, "changed");

    let missing = apply_text(TWO_PAGES.as_bytes(), "[]", &["--page", "3"]);
    assert_eq!(missing.code, Some(1));
    assert!(missing.stderr.contains("page 3 does not exist"));
    let zero = apply_text(TWO_PAGES.as_bytes(), "[]", &["--page", "0"]);
    assert_eq!(zero.code, Some(1));
}

#[test]
fn generated_ids_are_the_same_on_every_run() {
    let ops = r#"[
        {"CreateElement": {"page": "first", "parent": "1", "init": {"kind": "Shape", "label": "n"}}},
        {"AddLayer": {"page": "first", "id": null, "name": "L"}}
    ]"#;
    let one = apply_text(TWO_PAGES.as_bytes(), ops, &[]).output.unwrap();
    let two = apply_text(TWO_PAGES.as_bytes(), ops, &[]).output.unwrap();
    assert_eq!(one, two);
    let import = diagrove_compat_drawio::import(&one).unwrap();
    let page = &import.document.pages[0];
    assert_eq!(page.get("1-1").unwrap().label, "n");
    assert_eq!(page.get("1-2").unwrap().label, "L");
}

#[test]
fn the_schema_names_every_operation() {
    let run = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .arg("ops-schema")
        .output()
        .unwrap();
    assert!(run.status.success());
    let schema: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(schema["type"], "array");
    let variants = schema["$defs"]["Op"]["oneOf"].as_array().unwrap();
    let names: std::collections::BTreeSet<&str> = variants
        .iter()
        .map(|v| v["required"][0].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 26);
    for name in ["CreateElement", "SetPageSettings", "SpliceLabel", "Detach"] {
        assert!(names.contains(name));
    }
    // Field names are the Rust ones.
    let text = String::from_utf8(run.stdout).unwrap();
    for field in [
        "include_edges",
        "keep_position",
        "group_id",
        "source_point",
        "page_width",
    ] {
        assert!(text.contains(&format!("\"{field}\"")), "{field}");
    }
}

/// Starting documents for the property test: the generator's base document and a
/// few corpus files, as file bytes.
fn starts() -> Vec<Vec<u8>> {
    let mut out = vec![diagrove_compat_drawio::export(common::base().document()).into_bytes()];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus");
    for name in [
        "real/org-chart-company.drawio",
        "feature/swimlane.drawio",
        "real/data-pipeline-multipage.drawio",
    ] {
        if let Ok(bytes) = fs::read(root.join(name)) {
            out.push(bytes);
        }
    }
    out
}

/// Gives an operation that would get a generated ID a chosen one, so the list
/// means the same wherever it is replayed.
fn pin_ids(op: &mut Op, n: usize) {
    match op {
        Op::CreateElement { id, .. } | Op::AddLayer { id, .. } => {
            id.get_or_insert_with(|| format!("pin{n}"));
        }
        Op::Group { group_id, .. } => {
            group_id.get_or_insert_with(|| format!("pin{n}"));
        }
        Op::AddPage { key, .. } => {
            key.get_or_insert_with(|| format!("pin{n}"));
        }
        _ => {}
    }
}

fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(48)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), failure_persistence: None, ..ProptestConfig::default() })]

    /// Random sequences of valid operations: the command's output re-imports to
    /// the document a replica holds after the same operations.
    #[test]
    fn random_valid_sequences_reach_the_file(
        start in 0usize..4,
        seeds in prop::collection::vec(common::seed(), 1..40),
    ) {
        let starts = starts();
        let bytes = &starts[start % starts.len()];
        let import = diagrove_compat_drawio::import(bytes).unwrap();
        let mut replica = Replica::from_document(&import.document, 1).unwrap();
        let mut counter = 0;
        let mut valid = Vec::new();
        for (n, seed) in seeds.iter().enumerate() {
            let mut op = common::resolve(seed, &replica, "t", &mut counter);
            pin_ids(&mut op, n);
            if replica.apply(op.clone()).is_ok() {
                valid.push(op);
            }
        }
        let outcome = apply(bytes, &valid, &[]);
        prop_assert_eq!(outcome.code, Some(0), "{}", outcome.stderr);
        assert_output_is(&outcome, &replica, &format!("{valid:?}"));
    }
}

/// Found by `random_valid_sequences_reach_the_file` on CI.
#[test]
fn unsetting_every_style_key_reaches_the_file() {
    use diagrove_model::Geometry;
    let bytes = &starts()[0];
    let import = diagrove_compat_drawio::import(bytes).unwrap();
    let mut replica = Replica::from_document(&import.document, 1).unwrap();
    let init =
        |kind, style: &str, geometry, source: Option<&str>, target: Option<&str>| ElementInit {
            kind,
            label: String::new(),
            style: style.into(),
            geometry: Some(geometry),
            source: source.map(Into::into),
            target: target.map(Into::into),
            visible: true,
            connectable: true,
            collapsed: false,
            properties: vec![],
            passthrough: vec![],
        };
    let ops = vec![
        Op::CreateElement {
            page: "p".into(),
            id: Some("t1".into()),
            parent: "1".into(),
            place: Place::Above("a".into()),
            init: Box::new(init(
                ElementKind::Shape,
                "rounded=0;html=1;",
                Geometry {
                    width: 80.0,
                    height: 40.0,
                    ..Geometry::default()
                },
                None,
                None,
            )),
        },
        Op::DeleteElements {
            page: "p".into(),
            ids: vec!["g1".into(), "b".into()],
            include_edges: false,
        },
        Op::SetStyle {
            page: "p".into(),
            id: "t1".into(),
            key: "html".into(),
            value: StyleValue::Unset,
        },
        Op::CreateElement {
            page: "p".into(),
            id: Some("pin4".into()),
            parent: "1".into(),
            place: Place::Top,
            init: Box::new(init(
                ElementKind::Edge,
                "endArrow=block;",
                Geometry {
                    relative: true,
                    ..Geometry::default()
                },
                Some("a"),
                Some("e1l"),
            )),
        },
        Op::SetStyle {
            page: "p".into(),
            id: "t1".into(),
            key: "rounded".into(),
            value: StyleValue::Unset,
        },
    ];
    let mut valid = Vec::new();
    for op in ops {
        replica.apply(op.clone()).unwrap();
        valid.push(op);
    }
    let outcome = apply(bytes, &valid, &[]);
    assert_output_is(&outcome, &replica, "every style key unset");
}
