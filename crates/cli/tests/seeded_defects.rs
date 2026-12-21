//! Seeded-defect suite (docs/specs/12-evals.md, "Seeded defects").
//!
//! `eval/seeded/` holds one diagram, `base.drawio`, and one copy of it per deliberate
//! defect, each rendered by real draw.io. The strict diff must flag every defect and
//! must pass every pair that has none. The suite judges the diff, not the renderer:
//! both sides of each pair come from the same rasteriser.
//!
//! Run with `--nocapture` to print the detection table; set `SEEDED_TABLE` to a path
//! to also write it as tab-separated text.

use std::fs;
use std::path::{Path, PathBuf};

use diagrove_parity::{diff, strict_diff, DiffOptions, StrictOptions, StrictResult, TextMask};
use diagrove_render::PngOptions;
use diagrove_text::Fonts;
use image::RgbaImage;

/// Defects the strict diff is known not to catch. The test fails if one of these
/// starts being caught (take it off the list) or if any other defect is missed.
const KNOWN_UNDETECTED: &[&str] = &["label-one-letter"];

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../eval/seeded")
}

fn decode(bytes: &[u8]) -> RgbaImage {
    image::load_from_memory(bytes)
        .expect("a readable PNG")
        .to_rgba8()
}

fn reference(name: &str) -> RgbaImage {
    let path = dir().join(format!("{name}.ref.png"));
    decode(&fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// Diagrove's render of a seeded file and where it drew label glyphs.
fn diagrove(fonts: &Fonts, name: &str) -> (RgbaImage, TextMask) {
    let path = dir().join(format!("{name}.drawio"));
    let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let import = diagrove_compat_drawio::import(&bytes).expect("the seeded file imports");
    let scene = diagrove_scene::build(&import.document.pages[0], fonts);
    let png = diagrove_render::to_png(&scene, PngOptions::default()).expect("the page renders");
    let labels = diagrove_render::to_png(&scene.labels_only(), PngOptions::default())
        .expect("the labels render");
    (decode(&png), TextMask::from_label_render(&decode(&labels)))
}

struct Defect {
    name: String,
    category: String,
    what: String,
}

fn manifest() -> Vec<Defect> {
    let text = fs::read_to_string(dir().join("manifest.tsv")).expect("eval/seeded/manifest.tsv");
    text.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            assert_eq!(f.len(), 4, "manifest line {line:?}");
            Defect {
                name: f[0].to_owned(),
                category: f[1].to_owned(),
                what: f[3].to_owned(),
            }
        })
        .collect()
}

fn text(result: &StrictResult) -> String {
    result
        .text_score
        .map_or("-".to_owned(), |s| format!("{s:.4}"))
}

#[test]
fn unmodified_pairs_pass() {
    let fonts = Fonts::bundled();
    let (ours, mask) = diagrove(&fonts, "base");
    let base = reference("base");
    let options = StrictOptions::default();

    let same = strict_diff(&base, &base, Some(&mask), options);
    assert!(same.pass, "a reference against itself: {:?}", same.reason);
    assert_eq!(same.score, 1.0);
    let same = strict_diff(&base, &base, None, options);
    assert!(same.pass && same.score == 1.0);

    // A second Diagrove render of the same file.
    let (again, _) = diagrove(&fonts, "base");
    let twice = strict_diff(&ours, &again, Some(&mask), options);
    assert!(twice.pass, "Diagrove against Diagrove: {:?}", twice.reason);
    assert_eq!(twice.score, 1.0);
}

#[test]
fn every_seeded_defect_is_flagged() {
    let fonts = Fonts::bundled();
    let options = StrictOptions::default();
    let base_ref = reference("base");
    let (base_ours, _) = diagrove(&fonts, "base");
    let defects = manifest();
    assert!(defects.len() >= 20, "the manifest lost entries");

    let mut table = String::from(
        "defect\tcategory\twhat\tdrawio pair\tscore\tshapes\ttext\ttolerant diff\tdiagrove pair\treason\n",
    );
    let mut wrong = Vec::new();
    for d in &defects {
        // The defective render plays the renderer under test, so text is where it
        // put its glyphs.
        let (defect_ours, mask) = diagrove(&fonts, &d.name);
        let defect_ref = reference(&d.name);
        let on_drawio = strict_diff(&base_ref, &defect_ref, Some(&mask), options);
        let tolerant = diff(&base_ref, &defect_ref, DiffOptions::default());
        // The same defect seeded into Diagrove's own output, where Diagrove can
        // express it at all.
        let on_diagrove = if defect_ours == base_ours {
            None
        } else {
            Some(strict_diff(&base_ours, &defect_ours, Some(&mask), options))
        };
        let caught = !on_drawio.pass;
        let expected_caught = !KNOWN_UNDETECTED.contains(&d.name.as_str());
        if caught != expected_caught {
            wrong.push(format!(
                "{}: {} (score {:.4})",
                d.name,
                if caught {
                    "is caught now; remove it from KNOWN_UNDETECTED"
                } else {
                    "was not flagged"
                },
                on_drawio.score
            ));
        }
        if let Some(t) = &on_diagrove {
            if t.pass && expected_caught {
                wrong.push(format!("{}: not flagged on Diagrove's own renders", d.name));
            }
        }
        table.push_str(&format!(
            "{}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{}\t{}\t{}\t{}\n",
            d.name,
            d.category,
            d.what,
            if caught { "caught" } else { "MISSED" },
            on_drawio.score,
            on_drawio.shape_score,
            text(&on_drawio),
            if tolerant.pass { "missed" } else { "caught" },
            match &on_diagrove {
                None => "not expressible".to_owned(),
                Some(t) if t.pass => "MISSED".to_owned(),
                Some(_) => "caught".to_owned(),
            },
            on_drawio.reason.as_deref().unwrap_or("-"),
        ));
    }
    println!("{table}");
    if let Ok(path) = std::env::var("SEEDED_TABLE") {
        fs::write(&path, &table).expect("SEEDED_TABLE is writable");
    }
    assert!(wrong.is_empty(), "seeded defects: {wrong:#?}");
}
