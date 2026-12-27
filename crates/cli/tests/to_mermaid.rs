//! `diagrove to-mermaid` (docs/specs/06-mermaid.md, "Contract (M5, fourth round):
//! export of native shapes", "Command line and crate"). The files here are written
//! for this project.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("diagrove-to-mermaid-{}-{name}", std::process::id()));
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

/// Two pages. The first has a node, a group with a decision and a nested group, two
/// edges that are exported (one with an HTML label, one with a label cell) and three
/// that are not; the second has two nodes and one edge.
const FILE: &str = r#"<mxfile host="diagrove-test">
  <diagram id="p1" name="First">
    <mxGraphModel dx="800" dy="600" grid="1" gridSize="10" page="1" pageWidth="850" pageHeight="1100">
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <mxCell id="start" value="Start" style="rounded=0;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="40" y="40" width="120" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="checks" value="Checks" style="swimlane;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="40" y="160" width="300" height="260" as="geometry"/>
        </mxCell>
        <mxCell id="valid" value="Valid?" style="rhombus;whiteSpace=wrap;html=1;" vertex="1" parent="checks">
          <mxGeometry x="20" y="40" width="80" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="inner" value="" style="rounded=0;container=1;" vertex="1" parent="checks">
          <mxGeometry x="140" y="40" width="140" height="200" as="geometry"/>
        </mxCell>
        <mxCell id="dot" value="" style="ellipse;" vertex="1" parent="inner">
          <mxGeometry x="30" y="30" width="60" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="loose-1" style="endArrow=classic;" edge="1" parent="1" source="start">
          <mxGeometry relative="1" as="geometry"><mxPoint x="400" y="70" as="targetPoint"/></mxGeometry>
        </mxCell>
        <mxCell id="e1" style="endArrow=classic;html=1;" edge="1" parent="1" source="start" target="valid">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="e2" value="no&lt;br&gt;retry" style="dashed=1;html=1;" edge="1" parent="1" source="valid" target="dot">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="e3" style="startArrow=oval;endArrow=none;" edge="1" parent="1" source="start" target="checks">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="e3-label" value="from a &quot;cell&quot;" style="edgeLabel;html=0;" vertex="1" connectable="0" parent="e3">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="loose-2" style="endArrow=classic;" edge="1" parent="1" source="dot" target="e1">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
        <mxCell id="loose-3" style="endArrow=classic;" edge="1" parent="1">
          <mxGeometry relative="1" as="geometry"><mxPoint x="10" y="10" as="sourcePoint"/><mxPoint x="90" y="10" as="targetPoint"/></mxGeometry>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
  <diagram id="p2" name="Second">
    <mxGraphModel dx="800" dy="600" grid="1" gridSize="10" page="1" pageWidth="850" pageHeight="1100">
      <root>
        <mxCell id="0"/>
        <mxCell id="1" parent="0"/>
        <mxCell id="a" value="Store" style="shape=cylinder3;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="40" y="40" width="60" height="80" as="geometry"/>
        </mxCell>
        <mxCell id="b" value="Step" style="rounded=1;whiteSpace=wrap;html=1;" vertex="1" parent="1">
          <mxGeometry x="200" y="40" width="120" height="60" as="geometry"/>
        </mxCell>
        <mxCell id="ab" style="endArrow=cross;startArrow=classic;" edge="1" parent="1" source="a" target="b">
          <mxGeometry relative="1" as="geometry"/>
        </mxCell>
      </root>
    </mxGraphModel>
  </diagram>
</mxfile>
"#;

const FIRST: &str = "flowchart TB\n\
    \x20 n1[\"Start\"]\n\
    \x20 subgraph g1 [\"Checks\"]\n\
    \x20   n2{\"Valid?\"}\n\
    \x20   subgraph g2 [\"g2\"]\n\
    \x20     n3((\"n3\"))\n\
    \x20   end\n\
    \x20 end\n\
    \x20 n1 --> n2\n\
    \x20 n2 -.->|\"no<br/>retry\"| n3\n\
    \x20 g1 --o|\"from a #34;cell#34;\"| n1\n";

const FIRST_LEFT_OUT: &str =
    "left out edge loose-1\nleft out edge loose-2\nleft out edge loose-3\n";

const SECOND: &str = "flowchart TB\n  n1[(\"Store\")]\n  n2(\"Step\")\n  n1 <--x n2\n";

fn file(d: &Path) -> PathBuf {
    let input = d.join("in.drawio");
    fs::write(&input, FILE).unwrap();
    input
}

#[test]
fn the_first_page_goes_to_standard_output_by_default() {
    let d = dir("stdout");
    let input = file(&d);
    assert_eq!(
        run(&["to-mermaid", path(&input)]),
        (Some(0), FIRST.to_owned(), FIRST_LEFT_OUT.to_owned())
    );
    assert_eq!(
        run(&["to-mermaid", path(&input), "--page", "1"]),
        (Some(0), FIRST.to_owned(), FIRST_LEFT_OUT.to_owned())
    );
    // Nothing but the input is in the folder.
    assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn page_picks_the_page_and_standard_error_is_empty_without_edges_left_out() {
    let d = dir("page");
    let input = file(&d);
    assert_eq!(
        run(&["to-mermaid", path(&input), "--page", "2"]),
        (Some(0), SECOND.to_owned(), String::new())
    );
    assert_eq!(
        run(&["to-mermaid", "--page", "2", path(&input)]),
        (Some(0), SECOND.to_owned(), String::new())
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn output_writes_the_file_and_nothing_to_standard_output() {
    let d = dir("output");
    let input = file(&d);
    let out = d.join("out.mmd");
    assert_eq!(
        run(&["to-mermaid", path(&input), "-o", path(&out)]),
        (Some(0), String::new(), FIRST_LEFT_OUT.to_owned())
    );
    assert_eq!(fs::read_to_string(&out).unwrap(), FIRST);
    let second = d.join("second.mmd");
    assert_eq!(
        run(&[
            "to-mermaid",
            path(&input),
            "--page",
            "2",
            "--output",
            path(&second)
        ]),
        (Some(0), String::new(), String::new())
    );
    assert_eq!(fs::read_to_string(&second).unwrap(), SECOND);
    // An existing file is replaced.
    assert_eq!(
        run(&["to-mermaid", path(&input), "-o", path(&second)]).0,
        Some(0)
    );
    assert_eq!(fs::read_to_string(&second).unwrap(), FIRST);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn the_same_file_gives_the_same_bytes_as_the_crate() {
    let d = dir("same");
    let input = file(&d);
    let document = diagrove_compat_drawio::import_str(FILE).unwrap().document;
    for (n, want) in [(1, FIRST), (2, SECOND)] {
        let exported = diagrove_mermaid::export::flowchart(&document.pages[n - 1]);
        assert_eq!(exported.source, want);
        let page = n.to_string();
        let one = run(&["to-mermaid", path(&input), "--page", &page]);
        assert_eq!(one, run(&["to-mermaid", path(&input), "--page", &page]));
        assert_eq!(one.1, exported.source);
        let lines: Vec<String> = exported
            .left_out
            .iter()
            .map(|id| format!("left out edge {id}\n"))
            .collect();
        assert_eq!(one.2, lines.concat());
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn a_page_that_does_not_exist_fails_and_writes_nothing() {
    let d = dir("no-page");
    let input = file(&d);
    let out = d.join("out.mmd");
    for page in ["0", "3", "99"] {
        let (code, stdout, stderr) = run(&["to-mermaid", path(&input), "--page", page]);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "page {page}");
        assert!(!stderr.trim().is_empty(), "page {page}");
        assert!(!stderr.contains("left out edge"), "page {page}");
        let (code, stdout, stderr) =
            run(&["to-mermaid", path(&input), "--page", page, "-o", path(&out)]);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "page {page}");
        assert!(!stderr.trim().is_empty(), "page {page}");
        assert!(!out.exists(), "page {page}");
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn a_file_that_cannot_be_read_fails_and_writes_nothing() {
    let d = dir("unreadable");
    let out = d.join("out.mmd");
    let missing = d.join("missing.drawio");
    let broken = d.join("broken.drawio");
    fs::write(&broken, "<mxfile><diagram><mxGraphModel><root>").unwrap();
    let text = d.join("text.drawio");
    fs::write(&text, "flowchart TB\n  a --> b\n").unwrap();
    for input in [&missing, &broken, &text, &d] {
        let (code, stdout, stderr) = run(&["to-mermaid", path(input)]);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{input:?}");
        assert!(!stderr.trim().is_empty(), "{input:?}");
        let (code, stdout, stderr) = run(&["to-mermaid", path(input), "-o", path(&out)]);
        assert_eq!((code, stdout.as_str()), (Some(1), ""), "{input:?}");
        assert!(!stderr.trim().is_empty(), "{input:?}");
        assert!(!out.exists(), "{input:?}");
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn a_page_without_shapes_gives_the_header_alone() {
    let d = dir("empty");
    let input = d.join("empty.drawio");
    fs::write(
        &input,
        "<mxfile><diagram id=\"p\" name=\"P\"><mxGraphModel><root><mxCell id=\"0\"/>\
         <mxCell id=\"1\" parent=\"0\"/></root></mxGraphModel></diagram></mxfile>",
    )
    .unwrap();
    assert_eq!(
        run(&["to-mermaid", path(&input)]),
        (Some(0), "flowchart TB\n".to_owned(), String::new())
    );
    let _ = fs::remove_dir_all(&d);
}

const SOURCE: &str =
    "flowchart LR\n    A[Start] --> B{Ok?}\n    subgraph one [First part]\n        \
                      B -.->|yes| C((Done))\n        D[(Store)] o--x C\n    end\n    \
                      B -->|no| A\n    C --- one\n";

/// The structure `diagrove mermaid --structure` prints for a source file.
fn structure(file: &Path) -> serde_json::Value {
    let (code, stdout, stderr) = run(&["mermaid", path(file), "--structure"]);
    assert_eq!(code, Some(0), "{stderr}");
    serde_json::from_str(&stdout).unwrap()
}

fn count(structure: &serde_json::Value, key: &str) -> usize {
    structure[key].as_array().unwrap().len()
}

fn labels(structure: &serde_json::Value) -> Vec<String> {
    let mut labels: Vec<String> = structure["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            format!(
                "{} {}",
                n["label"].as_str().unwrap(),
                n["shape"].as_str().unwrap()
            )
        })
        .collect();
    labels.sort();
    labels
}

#[test]
fn a_flowchart_drawn_by_diagrove_exports_to_a_source_with_the_same_structure() {
    let d = dir("round");
    let (input, shapes, back) = (
        d.join("in.mmd"),
        d.join("shapes.drawio"),
        d.join("back.mmd"),
    );
    fs::write(&input, SOURCE).unwrap();
    assert_eq!(
        run(&["mermaid", path(&input), "-o", path(&shapes)]).0,
        Some(0)
    );
    assert_eq!(
        run(&["to-mermaid", path(&shapes), "-o", path(&back)]),
        (Some(0), String::new(), String::new())
    );
    let (before, after) = (structure(&input), structure(&back));
    assert_eq!(after["type"], "flowchart");
    assert_eq!(after["direction"], "TB");
    for key in ["nodes", "edges", "subgraphs"] {
        assert_eq!(count(&after, key), count(&before, key), "{key}");
    }
    assert_eq!(labels(&after), labels(&before));
    assert_eq!(after["subgraphs"][0]["title"], "First part");
    assert_eq!(count(&after["subgraphs"][0], "nodes"), 2);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn a_live_block_is_one_node_and_detached_it_is_a_group_around_its_diagram() {
    let d = dir("block");
    let (input, block, ops, detached, back) = (
        d.join("in.mmd"),
        d.join("block.drawio"),
        d.join("ops.json"),
        d.join("detached.drawio"),
        d.join("back.mmd"),
    );
    fs::write(&input, SOURCE).unwrap();
    assert_eq!(
        run(&["mermaid", path(&input), "--block", "-o", path(&block)]).0,
        Some(0)
    );
    // The block's own source is not exported: it is a node whose text is its ID.
    assert_eq!(
        run(&["to-mermaid", path(&block)]),
        (
            Some(0),
            "flowchart TB\n  n1[\"n1\"]\n".to_owned(),
            String::new()
        )
    );

    fs::write(&ops, r#"[{"Detach":{"page":"x","id":"block"}}]"#).unwrap();
    let (code, _, err) = run(&[
        "apply",
        path(&block),
        "--ops",
        path(&ops),
        "--page",
        "1",
        "-o",
        path(&detached),
    ]);
    assert_eq!(code, Some(0), "{err}");
    assert_eq!(
        run(&["to-mermaid", path(&detached), "-o", path(&back)]),
        (Some(0), String::new(), String::new())
    );
    let (before, after) = (structure(&input), structure(&back));
    assert_eq!(count(&after, "nodes"), count(&before, "nodes"));
    assert_eq!(count(&after, "edges"), count(&before, "edges"));
    assert_eq!(labels(&after), labels(&before));
    // The former block is the first group and holds the rest.
    assert_eq!(count(&after, "subgraphs"), count(&before, "subgraphs") + 1);
    assert_eq!(after["subgraphs"][0]["title"], "g1");
    assert_eq!(after["subgraphs"][0]["subgraphs"][0], "g2");
    assert_eq!(after["subgraphs"][1]["title"], "First part");
    let _ = fs::remove_dir_all(&d);
}
