//! `diagrove to-excalidraw` (docs/specs/07-excalidraw.md, "Contract (M6, third
//! round): export", "Command"): exit codes, standard output and standard error. The
//! files here are written for this project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "diagrove-to-excalidraw-{}-{name}",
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

/// Two pages. The first has a frame with a labelled box and a group of two in it,
/// an arrow from the box to an ellipse outside, a cloud, a text without text, an
/// edge without ends and a hidden box. The second has one diamond.
const FILE: &str = r##"<mxfile>
  <diagram id="one" name="Page-1">
    <mxGraphModel background="#FFEC99">
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <mxCell id="frame" value="Flow" style="container=1;html=1" vertex="1" parent="1">
          <mxGeometry x="0" y="0" width="600" height="400" as="geometry"/>
        </mxCell>
        <mxCell id="box" value="Start &amp;amp; &lt;b&gt;go&lt;/b&gt;" style="rounded=1;whiteSpace=wrap;html=1;fillColor=#dae8fc;strokeColor=#6c8ebf" vertex="1" parent="frame">
          <mxGeometry x="40" y="40" width="160" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="pair" style="group" vertex="1" parent="frame">
          <mxGeometry x="40" y="200" width="200" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="left" style="ellipse" vertex="1" parent="pair">
          <mxGeometry width="60" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="right" style="rhombus" vertex="1" parent="pair">
          <mxGeometry x="140" width="60" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="round" style="ellipse;fillColor=tomato" vertex="1" parent="1">
          <mxGeometry x="700" y="40" width="120" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="arrow" value="next" style="edgeStyle=orthogonalEdgeStyle;endArrow=block" edge="1" parent="1" source="box" target="round">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="sky" style="shape=cloud" vertex="1" parent="1">
          <mxGeometry x="700" y="200" width="120" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="blank" style="text" vertex="1" parent="1">
          <mxGeometry x="700" y="300" width="40" height="20" as="geometry"/>
        </mxCell>
        <mxCell id="loose" edge="1" parent="1">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="unseen" style="shape=cloud" vertex="1" parent="1" visible="0">
          <mxGeometry x="0" y="500" width="40" height="20" as="geometry"/>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
  <diagram id="two" name="Page-2">
    <mxGraphModel>
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <mxCell id="only" style="rhombus" vertex="1" parent="1">
          <mxGeometry x="10" y="10" width="80" height="80" as="geometry"/>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
</mxfile>
"##;

const NOTES: &str = "approximated box: label formatting is not kept\n\
approximated round: colour not understood\n\
approximated arrow: route drawn straight\n\
approximated sky: shape cloud drawn as a rectangle\n\
left out blank: empty text\n\
left out loose: no points\n";

fn ids(scene: &Value) -> Vec<&str> {
    scene["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect()
}

#[test]
fn a_page_is_written_to_standard_output_with_its_notes_on_standard_error() {
    let d = dir("stdout");
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    let (code, out, err) = run(&["to-excalidraw", path(&input)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(err, NOTES);
    let scene: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(scene["type"], "excalidraw");
    assert_eq!(scene["version"], 2);
    assert_eq!(scene["source"], "diagrove");
    assert_eq!(scene["appState"]["viewBackgroundColor"], "#ffec99");
    assert_eq!(
        ids(&scene),
        [
            "box",
            "box-label",
            "left",
            "right",
            "frame",
            "round",
            "arrow",
            "arrow-label",
            "sky"
        ]
    );
    let element = |id: &str| {
        scene["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap()
    };
    assert_eq!(element("box-label")["text"], "Start & go");
    assert_eq!(element("box")["frameId"], "frame");
    assert_eq!(element("left")["groupIds"], serde_json::json!(["pair"]));
    assert_eq!(element("left")["x"], 40);
    assert_eq!(element("left")["y"], 200);
    assert_eq!(element("frame")["name"], "Flow");
    assert_eq!(element("arrow")["type"], "arrow");
    assert_eq!(element("arrow")["startBinding"]["elementId"], "box");
    assert_eq!(element("arrow")["endBinding"]["elementId"], "round");
    // From the right side of the box to the left side of the ellipse's box.
    assert_eq!(element("arrow")["x"], 200);
    assert_eq!(element("arrow")["y"], 80);
    assert_eq!(
        element("arrow")["points"],
        serde_json::json!([[0, 0], [500, 0]])
    );

    // The same file and page give the same bytes.
    let (_, again, _) = run(&["to-excalidraw", path(&input), "--page", "1"]);
    assert_eq!(again, out);
}

#[test]
fn with_an_output_file_standard_output_is_empty() {
    let d = dir("file");
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    let output = d.join("out.excalidraw");
    let (code, out, err) = run(&["to-excalidraw", path(&input), "-o", path(&output)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(out, "");
    assert_eq!(err, NOTES);
    let (_, direct, _) = run(&["to-excalidraw", path(&input)]);
    assert_eq!(fs::read_to_string(&output).unwrap(), direct);
}

#[test]
fn another_page_is_chosen_by_its_number() {
    let d = dir("page");
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    let (code, out, err) = run(&["to-excalidraw", path(&input), "--page", "2"]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(err, "");
    let scene: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(ids(&scene), ["only"]);
    assert_eq!(scene["elements"][0]["type"], "diamond");
    assert_eq!(scene["appState"]["viewBackgroundColor"], "#ffffff");
}

#[test]
fn a_page_that_does_not_exist_or_a_file_that_cannot_be_read_is_exit_1() {
    let d = dir("errors");
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    let broken = d.join("broken.drawio");
    fs::write(&broken, "<mxfile><diagram").unwrap();
    let text = d.join("text.drawio");
    fs::write(&text, "not a diagram").unwrap();
    let missing = d.join("missing.drawio");
    for args in [
        vec!["to-excalidraw", path(&input), "--page", "3"],
        vec!["to-excalidraw", path(&input), "--page", "0"],
        vec!["to-excalidraw", path(&broken)],
        vec!["to-excalidraw", path(&text)],
        vec!["to-excalidraw", path(&missing)],
    ] {
        let output = d.join("never.excalidraw");
        let mut with_output = args.clone();
        with_output.extend(["-o", path(&output)]);
        for args in [args, with_output] {
            let (code, out, err) = run(&args);
            assert_eq!(code, Some(1), "{args:?}");
            assert_eq!(out, "", "{args:?}");
            assert_eq!(err.lines().count(), 1, "{args:?}: {err:?}");
            assert!(err.ends_with('\n'), "{args:?}");
            assert!(!output.exists(), "{args:?}");
        }
    }
}

#[test]
fn the_scene_reads_back_and_exports_to_the_same_elements() {
    let d = dir("back");
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    let scene = d.join("out.excalidraw");
    let (code, _, _) = run(&["to-excalidraw", path(&input), "-o", path(&scene)]);
    assert_eq!(code, Some(0));
    let back = d.join("back.drawio");
    let (code, out, err) = run(&["from-excalidraw", path(&scene), "-o", path(&back)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!((out.as_str(), err.as_str()), ("", ""));
    let (code, again, err) = run(&["to-excalidraw", path(&back)]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(err, "");

    // The same elements under the same ids; the ids of groups are new, and a shape
    // without a fill takes the fill style of its sketch key.
    let first: Value = serde_json::from_str(&fs::read_to_string(&scene).unwrap()).unwrap();
    let again: Value = serde_json::from_str(&again).unwrap();
    let settled = |scene: &Value| {
        let mut elements: Vec<Value> = scene["elements"].as_array().unwrap().clone();
        for e in &mut elements {
            let e = e.as_object_mut().unwrap();
            let grouped = !e["groupIds"].as_array().unwrap().is_empty();
            e.insert("groupIds".to_owned(), Value::Bool(grouped));
            if e["backgroundColor"] == "transparent" {
                e.remove("fillStyle");
            }
        }
        elements.sort_by_key(|e| e["id"].as_str().unwrap().to_owned());
        elements
    };
    assert_eq!(settled(&first), settled(&again));
    assert_eq!(first["appState"], again["appState"]);
    assert_eq!(first["files"], again["files"]);
}
