//! M5 judged from the inside: the judge's own implementation of the export
//! (`stub/export.rs`) gives what the hand-written files and tables say, and upstream
//! Mermaid reads every expected source as "What holds" describes.

use diagrove_mermaidjudge::judge::export::{
    contract, hand, oracle, pages, upstream_reads_otherwise, write_sources,
};
use diagrove_mermaidjudge::judge::exportpages::{hand_link, ARROWS, SHAPES, TEXTS};
use diagrove_mermaidjudge::structure::Diagram;
use std::path::PathBuf;

fn corpus() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/judge/mermaid")
}

#[test]
fn the_hand_written_pages_are_what_the_implementation_gives() {
    let all = hand(&corpus()).expect("the hand-written pages load");
    assert!(all.len() >= 36, "{} hand-written pages", all.len());
    for p in &all {
        let ours = contract(&p.drawio, 1).expect("the page reads");
        assert_eq!(ours.source, p.expected.source, "{}: the source", p.name);
        assert_eq!(
            ours.left_out, p.expected.left_out,
            "{}: the edges left out",
            p.name
        );
    }
}

#[test]
fn the_tables_are_what_the_implementation_gives() {
    let all = pages(&corpus()).expect("the pages load");
    let mut by_hand = 0;
    for p in &all {
        let ours = contract(&p.drawio, 1).expect("the page reads");
        assert_eq!(ours.source, p.expected.source, "{}", p.name);
        if [
            "shape-",
            "first-match-",
            "links-",
            "link-",
            "escape-",
            "html-",
            "space-",
        ]
        .iter()
        .any(|prefix| p.name.starts_with(prefix))
        {
            by_hand += 1;
        }
    }
    assert!(by_hand >= SHAPES.len() + TEXTS.len() + 3 * ARROWS.len());
    // The table of links has every form the contract's table has.
    let mut forms: Vec<&str> = Vec::new();
    for dotted in [false, true] {
        for s in ARROWS {
            for e in ARROWS {
                forms.push(hand_link(dotted, *s, *e).1);
            }
        }
    }
    forms.sort_unstable();
    forms.dedup();
    assert_eq!(forms.len(), 26, "{forms:?}");
    assert!(!forms.contains(&"?"));
}

#[test]
fn upstream_reads_the_expected_sources_as_the_contract_says() {
    let dir = corpus();
    write_sources(&dir, true).expect("export/sources.json is what the pages give");
    let o = oracle(&dir).expect("the oracle's files load");
    let all = pages(&dir).expect("the pages load");
    assert_eq!(o.upstream.len(), all.len());
    let mut otherwise = 0;
    for p in &all {
        let theirs = o
            .upstream
            .get(&p.name)
            .unwrap_or_else(|| panic!("{}: not run", p.name));
        let same = serde_json::from_value::<Diagram>(theirs.clone())
            .map(|d| d == Diagram::Flowchart(p.expected.structure.clone()))
            .unwrap_or(false);
        if upstream_reads_otherwise(&p.expected) {
            otherwise += 1;
            assert!(
                !same,
                "{}: upstream reads two different marks after all",
                p.name
            );
        } else {
            assert!(same, "{}: upstream reads {theirs}", p.name);
        }
    }
    assert!(
        otherwise < all.len() / 10,
        "{otherwise} pages without upstream"
    );
}
