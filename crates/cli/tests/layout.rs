//! `diagrove layout`: a file in, the arranged file out.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn demo(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../layout/demo")
        .join(name)
}

fn run(input: &str, out: &str, extra: &[&str]) -> (Option<i32>, PathBuf) {
    let dir = std::env::temp_dir().join(format!("diagrove-layout-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let output = dir.join(out);
    let _ = fs::remove_file(&output);
    let status = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .arg("layout")
        .arg(demo(input))
        .arg("-o")
        .arg(&output)
        .args(extra)
        .status()
        .unwrap();
    (status.code(), output)
}

#[test]
fn writes_the_arranged_file() {
    // The files beside the inputs were made by this command; it still makes them.
    for (input, expected, extra) in [
        (
            "flow.drawio",
            "flow-layered-down.drawio",
            &["--algorithm", "layered"][..],
        ),
        (
            "flow.drawio",
            "flow-layered-right.drawio",
            &["--algorithm", "layered", "--direction", "right"],
        ),
        (
            "org.drawio",
            "org-tree-down.drawio",
            &["--algorithm", "tree"],
        ),
        (
            "mixed.drawio",
            "mixed-grid.drawio",
            &["--algorithm", "grid"],
        ),
    ] {
        let (code, output) = run(input, expected, extra);
        assert_eq!(code, Some(0), "{expected}");
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            fs::read_to_string(demo(expected)).unwrap(),
            "{expected}"
        );
    }
}

#[test]
fn a_refused_layout_writes_nothing() {
    // The flow chart has a cycle, so it is not a forest.
    let (code, output) = run("flow.drawio", "refused.drawio", &["--algorithm", "tree"]);
    assert_eq!(code, Some(2));
    assert!(!output.exists());
    let (code, output) = run(
        "flow.drawio",
        "no-page.drawio",
        &["--algorithm", "grid", "--page", "5"],
    );
    assert_ne!(code, Some(0));
    assert!(!output.exists());
}
