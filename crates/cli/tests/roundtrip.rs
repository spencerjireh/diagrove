//! `diagrove roundtrip` end to end with stand-in converters: a copy passes, a
//! converter that loses an attribute is flagged and named, and the scorecard shows
//! the round-trip row when a converter is given.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const FILE: &str = r#"<mxfile host="test"><diagram id="p" name="P"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="a" value="kept" style="rounded=0;html=1;futureKey=1;" vertex="1" parent="1" note="unknown"><mxGeometry x="10" y="10" width="80" height="40" as="geometry"/></mxCell></root></mxGraphModel></diagram></mxfile>"#;

fn corpus(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("diagrove-rt-cli-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("corpus/judge/roundtrip")).unwrap();
    fs::create_dir_all(dir.join("corpus/unit")).unwrap();
    fs::write(dir.join("corpus/judge/roundtrip/one.drawio"), FILE).unwrap();
    fs::write(
        dir.join("corpus/judge/roundtrip/two.drawio"),
        FILE.replace(" note=\"unknown\"", ""),
    )
    .unwrap();
    fs::write(dir.join("corpus/unit/u.drawio"), FILE).unwrap();
    dir
}

fn diagrove(dir: &Path, args: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

#[test]
fn a_copy_passes_every_check() {
    let dir = corpus("copy");
    let (code, out) = diagrove(
        &dir,
        &[
            "roundtrip",
            "corpus/judge/roundtrip",
            "--converter",
            "cp {in} {out}",
            "--out",
            "out",
        ],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("2 of 2 files pass every check that ran"),
        "{out}"
    );
    assert!(out.contains("xml            2 / 2"), "{out}");
    assert!(out.contains("diagrove       2 / 2"), "{out}");
    assert!(out.contains("drawio       not run"), "{out}");
    let summary = fs::read_to_string(dir.join("out/summary.json")).unwrap();
    assert!(summary.contains("\"clean\": 2"));
    assert!(dir.join("out/report.html").is_file());
    assert!(dir.join("out/converted/one.drawio").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lossy_converter_is_flagged_with_the_loss_named() {
    let dir = corpus("lossy");
    // Called as `lossy.sh <in> -o <out>`, the form of `diagrove convert`.
    let script = dir.join("lossy.sh");
    fs::write(
        &script,
        "#!/bin/sh\nsed 's/ note=\"unknown\"//' \"$1\" > \"$3\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let (code, out) = diagrove(
        &dir,
        &[
            "roundtrip",
            "corpus/judge/roundtrip",
            "--converter",
            &script.to_string_lossy(),
            "--out",
            "out",
        ],
    );
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("1 of 2 files pass every check that ran"),
        "{out}"
    );
    assert!(
        out.contains("differences: 0 core in 0 file(s), 1 passthrough in 1 file(s)"),
        "{out}"
    );
    let summary = fs::read_to_string(dir.join("out/summary.json")).unwrap();
    assert!(
        summary.contains("\"kind\": \"attribute missing\""),
        "{summary}"
    );
    assert!(summary.contains("mxCell[id=a]/@note"), "{summary}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failing_converter_fails_every_check() {
    let dir = corpus("failing");
    let (code, out) = diagrove(
        &dir,
        &[
            "roundtrip",
            "corpus/judge/roundtrip",
            "--converter",
            "false",
            "--out",
            "out",
        ],
    );
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("files: 2 (2 could not be converted)"), "{out}");
    assert!(
        out.contains("0 of 2 files pass every check that ran"),
        "{out}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_scorecard_shows_the_round_trip_row() {
    let dir = corpus("scorecard");
    let (code, out) = diagrove(
        &dir,
        &[
            "scorecard",
            "--corpus",
            "corpus",
            "--eval",
            "eval",
            "--out",
            "out",
            "--no-history",
            "--roundtrip-converter",
            "cp {in} {out}",
        ],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("round trip: 2 of 2 files pass every check that ran; xml 2 / 2; drawio not run; diagrove 2 / 2; idempotent 2 / 2"),
        "{out}"
    );
    let json = fs::read_to_string(dir.join("out/scorecard.json")).unwrap();
    assert!(
        json.contains(
            "\"roundtrip\": {\"converter\": \"cp {in} {out}\", \"files\": 2, \"clean\": 2"
        ),
        "{json}"
    );
    assert!(fs::read_to_string(dir.join("out/scorecard.html"))
        .unwrap()
        .contains("roundtrip/report.html"));
    let _ = fs::remove_dir_all(dir);
}
