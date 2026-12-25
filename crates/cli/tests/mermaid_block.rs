//! `diagrove mermaid --block` and `Detach` through `diagrove apply`
//! (06-mermaid, "File form" and "Detach").

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use diagrove_mermaid::live;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("diagrove-block-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_diagrove"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const SOURCE: &str =
    "flowchart TD\n    A[Start] --> B{Ok?}\n    B -->|yes| C((Done))\n    B -->|no| A\n";

#[test]
fn block_writes_one_live_block_at_its_natural_size() {
    let d = dir("write");
    let (input, block, shapes) = (
        d.join("in.mmd"),
        d.join("block.drawio"),
        d.join("shapes.drawio"),
    );
    fs::write(&input, SOURCE).unwrap();
    let (input, block, shapes) = (
        input.to_str().unwrap(),
        block.to_str().unwrap(),
        shapes.to_str().unwrap(),
    );
    assert_eq!(run(&["mermaid", input, "--block", "-o", block]).0, Some(0));
    assert_eq!(run(&["mermaid", input, "-o", shapes]).0, Some(0));

    let text = fs::read_to_string(block).unwrap();
    let doc = diagrove_compat_drawio::import_str(&text).unwrap().document;
    assert_eq!(doc.pages.len(), 1);
    let page = &doc.pages[0];
    // A root, one layer and the block.
    let ids: Vec<&str> = page.elements().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["0", "1", "block"]);
    let b = page.get("block").unwrap();
    assert!(live::is_block(b));
    assert_eq!(b.label, SOURCE);
    assert_eq!(b.style.to_string(), "fillColor=none;strokeColor=none;");
    let natural = live::check(SOURCE).unwrap();
    let g = b.geometry.as_ref().unwrap();
    assert_eq!(
        (g.x, g.y, g.width, g.height),
        (0.0, 0.0, natural.width, natural.height)
    );
    // The file holds the generated shapes for other editors, and is written the
    // same every time and back as it was.
    assert!(text.contains("mermaid=\"node:A\""));
    assert_eq!(diagrove_compat_drawio::export(&doc), text);
    let again = d.join("again.drawio");
    assert_eq!(
        run(&["mermaid", input, "--block", "-o", again.to_str().unwrap()]).0,
        Some(0)
    );
    assert_eq!(fs::read_to_string(&again).unwrap(), text);

    // The first round's form is unchanged: generated elements without a block.
    let plain = fs::read_to_string(shapes).unwrap();
    assert!(!plain.contains("mermaid-source") && !plain.contains("mermaid=\"block\""));

    // Both draw the same picture.
    let (a, b) = (d.join("a.png"), d.join("b.png"));
    assert_eq!(
        run(&["render", block, "-o", a.to_str().unwrap()]).0,
        Some(0)
    );
    assert_eq!(
        run(&["render", shapes, "-o", b.to_str().unwrap()]).0,
        Some(0)
    );
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());

    // Detached, the file is the block's file form without its two attributes, and
    // the picture stays.
    let (ops, detached) = (d.join("ops.json"), d.join("detached.drawio"));
    fs::write(&ops, r#"[{"Detach":{"page":"x","id":"block"}}]"#).unwrap();
    let (code, _, err) = run(&[
        "apply",
        block,
        "--ops",
        ops.to_str().unwrap(),
        "--page",
        "1",
        "-o",
        detached.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(0), "{err}");
    let start = text.find(" mermaid=\"block\" mermaid-source=\"").unwrap();
    let value = start + " mermaid=\"block\" mermaid-source=\"".len();
    let end = value + text[value..].find('"').unwrap() + 1;
    assert_eq!(
        fs::read_to_string(&detached).unwrap(),
        format!("{}{}", &text[..start], &text[end..])
    );
    let c = d.join("c.png");
    assert_eq!(
        run(&[
            "render",
            detached.to_str().unwrap(),
            "-o",
            c.to_str().unwrap()
        ])
        .0,
        Some(0)
    );
    assert_eq!(fs::read(&a).unwrap(), fs::read(&c).unwrap());
    // A second detach is refused and writes nothing.
    let twice = d.join("twice.drawio");
    let (code, _, err) = run(&[
        "apply",
        detached.to_str().unwrap(),
        "--ops",
        ops.to_str().unwrap(),
        "--page",
        "1",
        "-o",
        twice.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains("Detach") && !twice.exists());
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn block_refuses_a_bad_source_and_needs_an_output() {
    let d = dir("refuse");
    let (input, out) = (d.join("bad.mmd"), d.join("out.drawio"));
    fs::write(&input, "flowchart TD\n    a -->\n").unwrap();
    let (code, _, err) = run(&[
        "mermaid",
        input.to_str().unwrap(),
        "--block",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(2));
    assert!(err.contains("line 2"), "{err}");
    assert!(!out.exists());
    // Too long for a block, though the first round's form takes it.
    let long = format!("flowchart TD\n{}", "    a --> b\n".repeat(9_000));
    fs::write(&input, long).unwrap();
    let (code, _, err) = run(&[
        "mermaid",
        input.to_str().unwrap(),
        "--block",
        "-o",
        out.to_str().unwrap(),
    ]);
    assert_eq!(code, Some(2));
    assert!(err.contains("source too long"), "{err}");
    assert!(!out.exists());
    assert_eq!(
        run(&[
            "mermaid",
            input.to_str().unwrap(),
            "-o",
            out.to_str().unwrap()
        ])
        .0,
        Some(0)
    );
    let (code, _, _) = run(&["mermaid", input.to_str().unwrap(), "--block", "--structure"]);
    assert_ne!(code, Some(0));
    let _ = fs::remove_dir_all(&d);
}
