//! `diagrove convert` reads a file and writes it back.

use std::fs;
use std::process::Command;

const INPUT: &str = "<?xml version=\"1.0\"?>\n<mxfile host=\"h\" agent='a'>\n  <diagram id=\"a\" name=\"One\">\n    <mxGraphModel dx=\"1\" grid=\"1\">\n      <root>\n        <mxCell id=\"0\"/>\n        <mxCell id=\"1\" parent=\"0\"/>\n        <!-- kept -->\n        <mxCell id=\"2\" value=\"x &amp; y\" style=\"rounded=0;html=1;\" vertex=\"1\" parent=\"1\">\n          <mxGeometry x=\"10\" y=\"10\" width=\"80\" height=\"40\" as=\"geometry\"/>\n        </mxCell>\n      </root>\n    </mxGraphModel>\n  </diagram>\n</mxfile>\n";

fn convert(name: &str, args: &[&str]) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("diagrove-convert-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.drawio");
    let output = dir.join("out.drawio");
    fs::write(&input, INPUT).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .arg("convert")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .args(args)
        .output()
        .unwrap()
        .status;
    let text = fs::read_to_string(&output).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    (status.success(), text)
}

#[test]
fn default_keeps_the_file_as_it_is() {
    let (ok, text) = convert("default", &[]);
    assert!(ok);
    assert_eq!(text, INPUT);
}

#[test]
fn options_change_encoding_and_layout_only() {
    let (ok, compact) = convert("compact", &["--layout", "compact"]);
    assert!(ok);
    assert!(compact.contains("<root><mxCell id=\"0\"/><mxCell id=\"1\" parent=\"0\"/><!-- kept --><mxCell id=\"2\" value=\"x &amp; y\""));

    let (ok, packed) = convert("packed", &["--pages", "compressed"]);
    assert!(ok);
    assert!(!packed.contains("<mxGraphModel"));
    assert!(packed.contains("<diagram id=\"a\" name=\"One\">"));

    let (ok, pretty) = convert("pretty", &["--layout", "pretty", "--pages", "plain"]);
    assert!(ok);
    assert_eq!(pretty, INPUT);
}

#[test]
fn unreadable_input_fails_without_writing() {
    let dir = std::env::temp_dir().join(format!("diagrove-convert-{}-bad", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let input = dir.join("in.drawio");
    let output = dir.join("out.drawio");
    fs::write(&input, "<svg/>").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .arg("convert")
        .arg(&input)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!output.exists());
    let _ = fs::remove_dir_all(&dir);
}
