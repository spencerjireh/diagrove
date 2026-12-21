//! The crash and hang gate must tell a panic, a crash, a timeout and an unreadable
//! file apart from a page that renders, and must keep going after each of them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const PAGE: &str = r#"<mxfile><diagram id="a" name="One"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="2" value="x" style="rounded=0;html=1;" vertex="1" parent="1"><mxGeometry x="10" y="10" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram><diagram id="b" name="Two"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="2" value="y" style="ellipse;html=1;" vertex="1" parent="1"><mxGeometry x="10" y="10" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

fn corpus(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("diagrove-gate-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sub")).unwrap();
    for (file, contents) in files {
        fs::write(dir.join(file), contents).unwrap();
    }
    dir
}

/// Runs the gate and returns its exit code with the rows of its table (header dropped).
fn gate(dir: &Path, fault: Option<&str>) -> (i32, Vec<Vec<String>>) {
    let out = dir.join("gate.tsv");
    let mut command = Command::new(env!("CARGO_BIN_EXE_diagrove"));
    command
        .arg("gate")
        .arg(dir)
        .args(["--timeout", "2", "--jobs", "2", "--output"])
        .arg(&out);
    match fault {
        Some(f) => command.env("DIAGROVE_GATE_FAULT", f),
        None => command.env_remove("DIAGROVE_GATE_FAULT"),
    };
    let status = command.output().unwrap().status;
    let rows = fs::read_to_string(&out)
        .unwrap()
        .lines()
        .skip(1)
        .map(|l| l.split('\t').map(str::to_owned).collect())
        .collect();
    let _ = fs::remove_dir_all(dir);
    (status.code().unwrap(), rows)
}

fn outcomes(rows: &[Vec<String>]) -> Vec<(String, String, String)> {
    rows.iter()
        .map(|r| (r[1].clone(), r[2].clone(), r[0].clone()))
        .collect()
}

fn row(file: &str, page: &str, outcome: &str) -> (String, String, String) {
    (file.to_owned(), page.to_owned(), outcome.to_owned())
}

#[test]
fn clean_files_pass_and_every_page_is_listed() {
    let dir = corpus("clean", &[("a.drawio", PAGE), ("sub/b.drawio", PAGE)]);
    let (code, rows) = gate(&dir, None);
    assert_eq!(code, 0);
    assert_eq!(
        outcomes(&rows),
        [
            row("a.drawio", "1", "ok"),
            row("a.drawio", "2", "ok"),
            row("sub/b.drawio", "1", "ok"),
            row("sub/b.drawio", "2", "ok"),
        ]
    );
}

#[test]
fn unreadable_file_is_an_import_error_and_the_rest_still_runs() {
    let dir = corpus(
        "import",
        &[("a.drawio", PAGE), ("broken.drawio", "<mxfile><diagram>")],
    );
    let (code, rows) = gate(&dir, None);
    assert_eq!(code, 1);
    assert_eq!(
        outcomes(&rows),
        [
            row("a.drawio", "1", "ok"),
            row("a.drawio", "2", "ok"),
            row("broken.drawio", "0", "import-error"),
        ]
    );
}

#[test]
fn panic_abort_and_hang_are_told_apart() {
    for (fault, outcome) in [("panic", "panic"), ("abort", "crash"), ("hang", "timeout")] {
        let dir = corpus(fault, &[("a.drawio", PAGE), ("bad.drawio", PAGE)]);
        let (code, rows) = gate(&dir, Some(&format!("{fault}:bad.drawio")));
        assert_eq!(code, 1, "{fault}");
        assert_eq!(
            outcomes(&rows),
            [
                row("a.drawio", "1", "ok"),
                row("a.drawio", "2", "ok"),
                row("bad.drawio", "1", outcome),
                row("bad.drawio", "2", outcome),
            ],
            "{fault}"
        );
        if fault == "panic" {
            assert!(rows[2][4].contains("injected fault"), "{:?}", rows[2]);
        }
    }
}
