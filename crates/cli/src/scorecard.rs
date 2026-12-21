//! `diagrove scorecard`: runs the corpus tiers present, applies the coverage rule
//! and writes the scorecard (docs/specs/12-evals.md).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use diagrove_model::{ElementKind, Page};
use diagrove_parity::scorecard::{
    self, FeatureKey, PageUse, Scorecard, TierSummary, HISTORY_HEADER,
};
use diagrove_parity::{Report, Status};

use crate::measure;

/// Tiers in the order they are reported.
const TIERS: [&str; 6] = ["unit", "feature", "real", "judge", "external", "private"];

/// The features one page's cells use, with the number of cells using each.
///
/// Names are the ones written in the file: a `shape=` value or a bare style token
/// for shapes, the style keys themselves, and the values of `edgeStyle`,
/// `perimeter`, `startArrow` and `endArrow`. A vertex that names no shape is a
/// `rectangle`, an edge that names none a `connector`, and an edge without
/// `endArrow` ends in draw.io's default `classic` marker.
pub fn page_features(page: &Page) -> BTreeMap<FeatureKey, u64> {
    let mut out: BTreeMap<FeatureKey, u64> = BTreeMap::new();
    for element in page.elements() {
        let style = &element.style;
        let mut used: Vec<FeatureKey> = Vec::new();
        let mut add = |kind: &str, name: &str| {
            let key = (kind.to_owned(), name.to_owned());
            if !name.is_empty() && !used.contains(&key) {
                used.push(key);
            }
        };
        let (default_shape, is_edge) = match element.kind {
            ElementKind::Structural => continue,
            ElementKind::Shape => ("rectangle", false),
            ElementKind::Edge => ("connector", true),
        };
        match style.get("shape") {
            Some(shape) if !shape.is_empty() => add("shape", shape),
            _ => match style.tokens().next() {
                Some(token) => add("shape", token),
                None => add("shape", default_shape),
            },
        }
        for (key, value) in style.pairs() {
            add("style-key", key);
            match key {
                "edgeStyle" if value != "none" => add("edge-style", value),
                "perimeter" if value != "none" => add("perimeter", value),
                "startArrow" | "endArrow" if value != "none" => add("marker", value),
                _ => {}
            }
        }
        if is_edge && style.get("endArrow").is_none() {
            add("marker", "classic");
        }
        for key in used {
            *out.entry(key).or_default() += 1;
        }
    }
    out
}

/// Every page of every measured file in a tier, with its features and verdict.
fn page_uses(tier: &str, dir: &Path, report: &Report) -> Vec<PageUse> {
    let mut by_file: BTreeMap<&str, Vec<&diagrove_parity::CaseResult>> = BTreeMap::new();
    for case in &report.cases {
        by_file.entry(case.file.as_str()).or_default().push(case);
    }
    let mut out = Vec::new();
    for (file, cases) in by_file {
        let Ok(import) = crate::load(&dir.join(file)) else {
            continue;
        };
        for case in cases {
            let Some(page) = case
                .page
                .checked_sub(1)
                .and_then(|i| import.document.pages.get(i))
            else {
                continue;
            };
            out.push(PageUse {
                tier: tier.to_owned(),
                file: file.to_owned(),
                pass: case.status == Status::Pass,
                features: page_features(page),
            });
        }
    }
    out
}

fn has_diagrams(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.filter_map(Result::ok).any(|e| {
        let path = e.path();
        if path.is_dir() {
            has_diagrams(&path)
        } else {
            path.extension().is_some_and(|x| x == "drawio")
        }
    })
}

/// Today's date in UTC as `YYYY-MM-DD`.
fn today() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    civil_date((seconds / 86_400) as i64)
}

/// The calendar date `days` after 1970-01-01 (proleptic Gregorian).
fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The commit being measured, with `-dirty` when tracked files have changes.
fn commit() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    match git(&["rev-parse", "--short", "HEAD"]) {
        Some(hash) if !hash.is_empty() => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
                .is_some_and(|s| !s.is_empty());
            if dirty {
                format!("{hash}-dirty")
            } else {
                hash
            }
        }
        _ => "unknown".to_owned(),
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    if !path.exists() {
        return Ok(None);
    }
    fs::read_to_string(path)
        .map(Some)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    fs::write(path, contents).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The round-trip row: measured when a converter is named or this build has a
/// `convert` command, otherwise absent.
fn roundtrip_summary(
    corpus: &Path,
    out: &Path,
    converter: Option<&str>,
    drawio: bool,
) -> Result<Option<scorecard::RoundtripSummary>, String> {
    let dir = corpus.join(crate::roundtrip::CORPUS);
    if !has_diagrams(&dir) {
        return Ok(None);
    }
    let Some(converter) =
        crate::roundtrip::converter(converter, std::time::Duration::from_secs(60))?
    else {
        return Ok(None);
    };
    eprintln!("measuring the round trip");
    let script = Path::new("scripts/reference/render.sh");
    let run = crate::roundtrip::measure(
        &dir,
        &out.join("roundtrip"),
        &converter,
        drawio.then_some(script),
    )?;
    Ok(Some(scorecard::RoundtripSummary::of(&run)))
}

/// The edited-document row: measured when an editor command is named or this
/// build has an `apply` command, otherwise absent.
fn edits_summary(
    corpus: &Path,
    out: &Path,
    editor: Option<&str>,
    drawio: bool,
) -> Result<Option<scorecard::EditsSummary>, String> {
    let dir = corpus.join(crate::edits::CORPUS);
    if !dir.join("manifest.tsv").is_file() {
        return Ok(None);
    }
    let Some(editor) = crate::edits::editor(editor, std::time::Duration::from_secs(60))? else {
        return Ok(None);
    };
    eprintln!("measuring the edited-document round trip");
    let script = Path::new("scripts/reference/render.sh");
    let run = crate::edits::measure(&dir, &out.join("edits"), &editor, drawio.then_some(script))?;
    Ok(Some(scorecard::EditsSummary::of(&run)))
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    corpus: &Path,
    eval: &Path,
    out: &Path,
    record: bool,
    roundtrip_converter: Option<&str>,
    roundtrip_drawio: bool,
    edits_editor: Option<&str>,
    edits_drawio: bool,
) -> Result<ExitCode, String> {
    if !corpus.is_dir() {
        return Err(format!("{} is not a directory", corpus.display()));
    }
    fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let known = measure::read_known(&eval.join("known-failures.tsv"))?;

    let mut tiers = Vec::new();
    let mut pages = Vec::new();
    let mut isolates = Vec::new();
    for tier in TIERS {
        let dir = corpus.join(tier);
        if !has_diagrams(&dir) {
            continue;
        }
        eprintln!("measuring tier {tier}");
        let report = measure::run_tier(&dir, &out.join(tier))?;
        let gated = scorecard::GATED_TIERS.contains(&tier);
        let check = if gated {
            known.check(tier, &report)
        } else {
            Default::default()
        };
        tiers.push(TierSummary {
            name: tier.to_owned(),
            files: report.files(),
            measured: report.measured(),
            pass: report.count(&Status::Pass),
            legacy_pass: report.legacy_pass(),
            fail: report.count(&Status::Fail),
            error: report.count(&Status::Error),
            no_reference: report.count(&Status::NoReference),
            mean_score: report.mean_score(),
            gated,
            known_failures: if gated { known.count(tier) } else { 0 },
            regressions: check.regressions.len(),
            fixed: check.fixed.len(),
        });
        pages.extend(page_uses(tier, &dir, &report));
        if let Some(text) = read_optional(&dir.join("isolates.tsv"))? {
            let stated = scorecard::parse_isolates(&text)
                .map_err(|e| format!("{}: {e}", dir.join("isolates.tsv").display()))?;
            isolates.extend(
                stated
                    .into_iter()
                    .map(|(key, file)| (tier.to_owned(), key, file)),
            );
        }
    }
    if tiers.is_empty() {
        return Err(format!(
            "no tier with .drawio files under {}",
            corpus.display()
        ));
    }

    let features_path = eval.join("features.tsv");
    let inventory = read_optional(&features_path)?
        .map(|text| {
            scorecard::parse_features(&text)
                .map_err(|e| format!("{}: {e}", features_path.display()))
        })
        .transpose()?;
    let census_path = eval.join("census.tsv");
    let census = read_optional(&census_path)?
        .map(|text| {
            scorecard::parse_census(&text).map_err(|e| format!("{}: {e}", census_path.display()))
        })
        .transpose()?;
    let coverage = scorecard::coverage(inventory.as_deref(), census.as_ref(), &pages, &isolates);

    let card = Scorecard {
        date: today(),
        commit: commit(),
        tiers,
        coverage,
        roundtrip: roundtrip_summary(corpus, out, roundtrip_converter, roundtrip_drawio)?,
        edits: edits_summary(corpus, out, edits_editor, edits_drawio)?,
    };

    let history_path = eval.join("history.tsv");
    let mut history_text =
        read_optional(&history_path)?.unwrap_or_else(|| format!("{HISTORY_HEADER}\n"));
    if !history_text.ends_with('\n') {
        history_text.push('\n');
    }
    history_text.push_str(&scorecard::history_rows(&card));
    if record {
        write(&history_path, &history_text)?;
    }
    let history = scorecard::parse_history(&history_text);

    let json = scorecard::to_json(&card);
    let dated: PathBuf = out.join(format!("scorecard-{}.json", card.date));
    write(&dated, &json)?;
    write(&out.join("scorecard.json"), &json)?;
    write(
        &out.join("scorecard.html"),
        &scorecard::to_html(&card, &history),
    )?;

    println!("tier       pages  strict  tolerant  score   known failures");
    for t in &card.tiers {
        println!(
            "{:9} {:6} {:7} {:9}  {:6}  {}",
            t.name,
            t.measured,
            t.pass,
            t.legacy_pass,
            t.mean_score.map_or("n/a".to_owned(), |s| format!("{s:.4}")),
            if t.gated {
                format!(
                    "{} listed, {} new, {} fixed",
                    t.known_failures, t.regressions, t.fixed
                )
            } else {
                "not gated".to_owned()
            },
        );
    }
    let c = &card.coverage;
    let percent = |v: Option<f64>| v.map_or("n/a".to_owned(), |v| format!("{:.1}%", v * 100.0));
    println!(
        "coverage: {} of {} features ({}), weighted {}{}{}",
        c.covered(),
        c.total(),
        percent(c.fraction()),
        percent(c.weighted_fraction()),
        if c.has_inventory {
            ""
        } else {
            "; no eval/features.tsv, so only features seen in the corpus are counted"
        },
        if c.has_census {
            ""
        } else {
            "; no eval/census.tsv, so weights come from this run's real and external pages"
        },
    );
    match &card.roundtrip {
        Some(r) => println!("round trip: {}", r.line()),
        None => println!(
            "round trip: not measurable yet (needs {})",
            scorecard::ROUNDTRIP_PENDING.needs
        ),
    }
    match &card.edits {
        Some(e) => println!("edited documents: {}", e.line()),
        None => println!(
            "edited documents: not measurable yet (needs {})",
            scorecard::EDITS_PENDING.needs
        ),
    }
    println!("scorecard: {}", out.join("scorecard.html").display());
    println!("result: {}", dated.display());
    if record {
        println!("history: {}", history_path.display());
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_day_counts() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(59), "1970-03-01");
        assert_eq!(civil_date(11_016), "2000-02-29");
        assert_eq!(civil_date(20_802), "2026-12-15");
    }

    #[test]
    fn features_of_a_page() {
        let xml = r#"<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>
<mxCell id="a" value="" style="ellipse;whiteSpace=wrap;html=1;perimeter=ellipsePerimeter;" vertex="1" parent="1"><mxGeometry x="0" y="0" width="80" height="40" as="geometry"/></mxCell>
<mxCell id="b" value="" style="shape=cylinder3;whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="0" y="80" width="80" height="40" as="geometry"/></mxCell>
<mxCell id="c" value="" style="whiteSpace=wrap;html=1;" vertex="1" parent="1"><mxGeometry x="0" y="160" width="80" height="40" as="geometry"/></mxCell>
<mxCell id="e" style="edgeStyle=orthogonalEdgeStyle;html=1;startArrow=oval;" edge="1" parent="1" source="a" target="b"><mxGeometry relative="1" as="geometry"/></mxCell>
<mxCell id="f" style="html=1;endArrow=none;" edge="1" parent="1" source="b" target="c"><mxGeometry relative="1" as="geometry"/></mxCell>
</root></mxGraphModel>"#;
        let import = diagrove_compat_drawio::import(xml.as_bytes()).unwrap();
        let features = page_features(&import.document.pages[0]);
        let count = |kind: &str, name: &str| {
            features
                .get(&(kind.to_owned(), name.to_owned()))
                .copied()
                .unwrap_or(0)
        };
        assert_eq!(count("shape", "ellipse"), 1);
        assert_eq!(count("shape", "cylinder3"), 1);
        assert_eq!(count("shape", "rectangle"), 1);
        assert_eq!(count("shape", "connector"), 2);
        assert_eq!(count("style-key", "html"), 5);
        assert_eq!(count("style-key", "whiteSpace"), 3);
        assert_eq!(count("edge-style", "orthogonalEdgeStyle"), 1);
        assert_eq!(count("perimeter", "ellipsePerimeter"), 1);
        assert_eq!(count("marker", "oval"), 1);
        // The first edge has no endArrow and gets the default; the second has none.
        assert_eq!(count("marker", "classic"), 1);
        assert_eq!(count("marker", "none"), 0);
    }
}
