//! The time limit of expansion (06, "Expansion"): a page with 100 blocks of 100,000
//! bytes each expands within 30 s. Run in release (`cargo test --release -p
//! diagrove-mermaid --test live_time -- --ignored`); a debug build is several times
//! slower and is not what the limit is about.

use std::time::Instant;

use diagrove_mermaid::live;
use diagrove_model::{Element, ElementKind, Geometry, Page};
use diagrove_style::Style;

fn element(id: &str, parent: Option<&str>, kind: ElementKind) -> Element {
    Element {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        kind,
        label: String::new(),
        style: Style::default(),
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

/// A source of just under `bytes` bytes; `seed` makes it unlike the others.
fn flowchart(seed: usize, bytes: usize) -> String {
    let mut s = String::from("flowchart TD\n");
    let mut n = 0usize;
    while s.len() + 40 < bytes {
        let line = format!(
            "    n{seed}x{n}[Step {n}] --> n{seed}x{}[Step {}]\n",
            n + 1,
            n + 1
        );
        s.push_str(&line);
        if n % 7 == 3 {
            s.push_str(&format!("    n{seed}x{n} -.-> n{seed}x{}\n", n / 2));
        }
        n += 1;
    }
    s
}

fn sequence(seed: usize, bytes: usize) -> String {
    let mut s = String::from("sequenceDiagram\n");
    let mut n = 0usize;
    while s.len() + 40 < bytes {
        s.push_str(&format!(
            "    P{}->>P{}: message {seed} {n}\n",
            n % 9,
            (n + 1 + n / 9) % 9
        ));
        n += 1;
    }
    s
}

fn page(sources: Vec<String>) -> Page {
    let mut page = Page::new("p".into(), "Page-1".into());
    page.root = Some("0".into());
    page.push(element("0", None, ElementKind::Structural));
    page.push(element("1", Some("0"), ElementKind::Structural));
    for (i, source) in sources.into_iter().enumerate() {
        page.push(Element {
            label: source,
            geometry: Some(Geometry {
                x: 10.0 * i as f64,
                width: 400.0,
                height: 300.0,
                ..Geometry::default()
            }),
            metadata: vec![("mermaid".into(), "block".into())],
            ..element(&format!("b{i}"), Some("1"), ElementKind::Shape)
        });
    }
    page
}

#[test]
#[ignore = "release only: cargo test --release -p diagrove-mermaid --test live_time -- --ignored"]
fn a_page_of_100_blocks_of_100_000_bytes_expands_within_30_s() {
    let sources: Vec<String> = (0..100)
        .map(|i| {
            if i % 2 == 0 {
                flowchart(i, live::MAX_SOURCE)
            } else {
                sequence(i, live::MAX_SOURCE)
            }
        })
        .collect();
    assert!(sources
        .iter()
        .all(|s| s.len() > 99_000 && s.len() <= live::MAX_SOURCE));
    let page = page(sources);
    let start = Instant::now();
    let first = live::expand(&page);
    let cold = start.elapsed();
    let start = Instant::now();
    let second = live::expand(&page);
    let warm = start.elapsed();
    eprintln!(
        "cold {cold:?}, warm {warm:?}, {} elements",
        first.page.elements().len()
    );
    assert_eq!(first.page.elements().len(), second.page.elements().len());
    assert!(cold.as_secs_f64() < 30.0, "cold expansion took {cold:?}");
    assert!(warm < cold, "the second expansion lays nothing out again");
}
